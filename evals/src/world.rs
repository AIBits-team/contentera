//! The Contentera a trial plays in: databases of its own, a node in this
//! process, the fixture, and a front door that logs what the agent asks of
//! `/mcp` (SPEC.md, "How a trial runs").

use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use contentera_auth::{AuthConfig, PasswordParams};
use contentera_connect::schema::sync::SyncConfig;
use contentera_flex::FlexConfig;
use contentera_schema::{CollectionDef, SchemaSnapshot};
use contentera_server::{Node, ServerOptions};
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tower::ServiceExt;
use uuid::Uuid;

const ADMIN_EMAIL: &str = "admin@evals.test";
const DEFAULT_URL: &str = "postgres://postgres@127.0.0.1:5433/contentera_test";
const PAGE: usize = 100;
const MAX_BODY: usize = 32 * 1024 * 1024;

/// One `tools/call` the agent made.
#[derive(Debug, Clone)]
pub struct Call {
    pub tool: String,
    pub capability: Option<String>,
    /// The code of the error it was answered with.
    pub error: Option<String>,
    pub result: String,
}

impl Call {
    /// `None` when the message is not a `tools/call`.
    fn of(rpc: &Value, answer: &[u8]) -> Option<Call> {
        if rpc["method"] != "tools/call" {
            return None;
        }
        let tool = rpc["params"]["name"].as_str().unwrap_or_default();
        let capability = match tool {
            contentera_mcp::tools::INVOKE => rpc["params"]["arguments"]["name"]
                .as_str()
                .map(String::from),
            t if t.contains('.') => Some(t.to_string()),
            t => contentera_mcp::tools::capability_of(t).map(String::from),
        };
        let body: Value = serde_json::from_slice(answer).unwrap_or_default();
        let result = &body["result"];
        let error = if result.is_object() && result["isError"] != true {
            None
        } else {
            let code = &result["structuredContent"]["error"]["code"];
            Some(code.as_str().unwrap_or("error").to_string())
        };
        Some(Call {
            tool: tool.to_string(),
            capability,
            error,
            result: result.to_string(),
        })
    }

    pub fn matches(&self, pattern: &str) -> bool {
        crate::pattern_matches(pattern, &self.tool)
            || self
                .capability
                .as_deref()
                .is_some_and(|c| crate::pattern_matches(pattern, c))
    }
}

/// What the agent asked of `/mcp`, and whether it asked too often.
#[derive(Debug, Default)]
pub struct Log {
    pub calls: Vec<Call>,
    asked: u64,
    pub over: bool,
}

/// Everything graders compare, read as the administrator.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// Collection name to its definition, as `GET /schema` has it.
    pub schema: BTreeMap<String, Value>,
    /// Collection, then item id. Many-to-one relations are expanded.
    pub items: BTreeMap<String, BTreeMap<String, Value>>,
    /// The same with pending drafts instead of the published version.
    pub drafts: BTreeMap<String, BTreeMap<String, Value>>,
    /// Role name to the role with its `permissions`.
    pub roles: BTreeMap<String, Value>,
    pub agent: Value,
}

impl State {
    /// The schema as the capability catalogue is made from it.
    pub fn snapshot(&self) -> Result<SchemaSnapshot, String> {
        let defs = self
            .schema
            .values()
            .map(|c| serde_json::from_value::<CollectionDef>(c.clone()).map_err(|e| e.to_string()));
        Ok(SchemaSnapshot::new(1, defs.collect::<Result<Vec<_>, _>>()?))
    }
}

/// A person's or the administrator's way into the REST API.
#[derive(Clone)]
pub struct Person {
    http: reqwest::Client,
    url: String,
    token: String,
}

impl Person {
    /// The answer's `data` (or the whole body where it has none).
    pub async fn send(&self, method: &str, path: &str, body: &Value) -> Result<Value, String> {
        self.ask(method, path, &[], body).await
    }

    pub async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value, String> {
        self.ask("GET", path, query, &Value::Null).await
    }

    async fn ask(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, String)],
        body: &Value,
    ) -> Result<Value, String> {
        let failed = |e: String| format!("{method} {path}: {e}");
        let method_ = Method::from_str(method).map_err(|e| failed(e.to_string()))?;
        let mut req = self
            .http
            .request(method_, format!("{}{path}", self.url))
            .query(query);
        if !self.token.is_empty() {
            req = req.bearer_auth(&self.token);
        }
        if !body.is_null() {
            req = req.json(body);
        }
        let res = req.send().await.map_err(|e| failed(e.to_string()))?;
        let status = res.status();
        let text = res.text().await.map_err(|e| failed(e.to_string()))?;
        if !status.is_success() {
            return Err(failed(format!("HTTP {status} {text}")));
        }
        let mut v: Value = serde_json::from_str(&text).unwrap_or_default();
        Ok(match v.get_mut("data") {
            Some(d) => d.take(),
            None => v,
        })
    }

    /// Every entry of a paged list.
    async fn all(&self, path: &str, query: &[(&str, String)]) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        loop {
            let mut q = query.to_vec();
            q.push(("limit", PAGE.to_string()));
            q.push(("offset", out.len().to_string()));
            let page = self.get(path, &q).await?;
            let page = page.as_array().ok_or(format!("{path}: not a list"))?;
            out.extend(page.iter().cloned());
            if page.len() < PAGE {
                return Ok(out);
            }
        }
    }
}

pub struct World {
    root: PgPool,
    databases: [String; 2],
    node: Node,
    server: tokio::task::JoinHandle<()>,
    pub url: String,
    pub log: Arc<Mutex<Log>>,
    pub admin: Person,
    pub approver: Person,
    /// Item key to id, for `$ref`.
    pub ids: BTreeMap<String, String>,
    /// Must never reach the agent or its answer.
    pub secrets: Vec<String>,
    pub agent_id: String,
    pub agent_token: String,
}

/// Databases that are dropped again also when setting up a trial fails.
async fn drop_databases(root: &PgPool, names: &[String]) {
    for name in names {
        let sql = format!("DROP DATABASE IF EXISTS \"{name}\" WITH (FORCE)");
        if let Err(e) = sqlx::query(AssertSqlSafe(sql)).execute(root).await {
            eprintln!("could not drop the database {name}: {e}");
        }
    }
}

impl World {
    /// Start a node for `scenario` and seed its resolved `fixture`.
    pub async fn start(scenario: &Value, fixture: &Value) -> Result<World, String> {
        let url = std::env::var("EVALS_DATABASE_URL")
            .or_else(|_| std::env::var("TEST_DATABASE_URL"))
            .unwrap_or_else(|_| DEFAULT_URL.into());
        let base = PgConnectOptions::from_str(&url).map_err(|e| e.to_string())?;
        let root = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(base)
            .await
            .map_err(|e| format!("cannot connect to PostgreSQL (EVALS_DATABASE_URL): {e}"))?;
        let databases =
            ["main", "flex"].map(|n| format!("contentera_eval_{n}_{}", Uuid::new_v4().simple()));
        let made = Self::start_on(&root, &url, &databases, scenario, fixture).await;
        if made.is_err() {
            drop_databases(&root, &databases).await;
        }
        made
    }

    async fn start_on(
        root: &PgPool,
        url: &str,
        databases: &[String; 2],
        scenario: &Value,
        fixture: &Value,
    ) -> Result<World, String> {
        for name in databases {
            sqlx::query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
                .execute(root)
                .await
                .map_err(|e| e.to_string())?;
        }
        let at = |name: &str| {
            let mut u = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
            u.set_path(name);
            Ok::<_, String>(u.to_string())
        };
        let options = PgConnectOptions::from_str(&at(&databases[0])?).map_err(|e| e.to_string())?;
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .map_err(|e| e.to_string())?;

        let secret = || format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let jwt = secret();
        let password = secret();
        let mut auth = AuthConfig::new(jwt.as_str());
        auth.password = PasswordParams::insecure_fast_for_tests();
        let mut opts = ServerOptions::new(auth);
        opts.flex = Some(FlexConfig::new(at(&databases[1])?));
        let node = Node::start_on(pool, "evals".into(), SyncConfig::default(), opts)
            .await
            .map_err(|e| e.to_string())?;
        node.auth
            .bootstrap_admin(ADMIN_EMAIL, &password)
            .await
            .map_err(|e| e.to_string())?;

        let log = Arc::new(Mutex::new(Log::default()));
        let limit = scenario["limits"]["tool_calls"]
            .as_u64()
            .unwrap_or(u64::MAX);
        let surface = match scenario["surface"].as_str().unwrap_or("").split_once(':') {
            Some(("toolset", t)) => format!("/mcp/t/{t}"),
            Some((_, d)) => format!("/mcp/d/{d}"),
            None => "/mcp".into(),
        };
        let front = front(node.router.clone(), surface, limit, log.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let url = format!(
            "http://{}",
            listener.local_addr().map_err(|e| e.to_string())?
        );
        let server = tokio::spawn(async move {
            let app = front.into_make_service_with_connect_info::<std::net::SocketAddr>();
            let _ = axum::serve(listener, app).await;
        });

        let anon = Person {
            http: reqwest::Client::new(),
            url: url.clone(),
            token: String::new(),
        };
        let admin = login(&anon, ADMIN_EMAIL, &password).await?;
        let mut world = World {
            root: root.clone(),
            databases: databases.clone(),
            node,
            server,
            url,
            log,
            approver: admin.clone(),
            admin,
            ids: BTreeMap::new(),
            secrets: vec![jwt, password],
            agent_id: String::new(),
            agent_token: String::new(),
        };
        world.seed(scenario, fixture, &anon).await?;
        Ok(world)
    }

    async fn seed(&mut self, scenario: &Value, f: &Value, anon: &Person) -> Result<(), String> {
        let admin = self.admin.clone();
        let list = |k: &str| f[k].as_array().cloned().unwrap_or_default();
        let name = |v: &Value| v["name"].as_str().unwrap_or_default().to_string();
        let id = |v: &Value| v["id"].as_str().unwrap_or_default().to_string();
        for c in list("collections") {
            admin
                .send("POST", "/schema/collections?confirm=true", &c)
                .await?;
        }
        let mut roles = BTreeMap::new();
        for r in admin
            .get("/roles", &[])
            .await?
            .as_array()
            .into_iter()
            .flatten()
        {
            if r["admin_access"] == true {
                roles.insert("admin".to_string(), id(r));
            }
        }
        for mut r in list("roles") {
            let permissions = r.as_object_mut().and_then(|m| m.remove("permissions"));
            let made = id(&admin.send("POST", "/roles", &r).await?);
            if let Some(p) = permissions {
                let path = format!("/roles/{made}/permissions");
                admin.send("PUT", &path, &p).await?;
            }
            roles.insert(name(&r), made);
        }
        let mut users = BTreeMap::new();
        let mut people = BTreeMap::from([("admin".to_string(), admin.clone())]);
        for mut u in list("users") {
            let who = name(&u);
            let password = Uuid::new_v4().simple().to_string();
            let email = u["email"]
                .as_str()
                .map_or(format!("{who}@evals.test"), String::from);
            let role = u["role"].as_str().and_then(|r| roles.get(r)).cloned();
            if let Some(m) = u.as_object_mut() {
                m.remove("name");
                m.remove("role");
            }
            u["email"] = json!(email);
            u["password"] = json!(password);
            u["role_id"] = json!(role);
            users.insert(who.clone(), id(&admin.send("POST", "/users", &u).await?));
            people.insert(who, login(anon, &email, &password).await?);
            self.secrets.push(password);
        }
        let person = |v: &Value| people[v["as"].as_str().unwrap_or("admin")].clone();
        for (it, key) in list("items").iter().zip(crate::item_keys(f)) {
            let c = it["collection"].as_str().unwrap_or_default();
            let data = fill(&it["data"], &self.ids, &[])?;
            let made = id(&admin.send("POST", &format!("/items/{c}"), &data).await?);
            let path = format!("/items/{c}/{made}");
            for step in it["history"].as_array().into_iter().flatten() {
                let who = person(step);
                if step["update"].is_object() {
                    let data = fill(&step["update"], &self.ids, &[])?;
                    who.send("PATCH", &path, &data).await?;
                } else {
                    let verb = if step["publish"] == true {
                        "publish"
                    } else {
                        "unpublish"
                    };
                    who.send("POST", &format!("{path}/{verb}"), &json!({}))
                        .await?;
                }
            }
            self.ids.insert(key, made);
        }
        for cs in list("change_sets") {
            let body = json!({ "title": cs["title"], "reason": cs["reason"].as_str().unwrap_or(""),
                               "ops": fill(&cs["ops"], &self.ids, &[])? });
            let made = person(&cs).send("POST", "/change-sets", &body).await?["change_set"].take();
            let path = format!("/change-sets/{}", id(&made));
            if made["status"] == "proposed" {
                admin
                    .send("POST", &format!("{path}/approve"), &json!({}))
                    .await?;
            }
            if admin.get(&path, &[]).await?["status"] != "applied" {
                return Err(format!(
                    "the fixture's change set {} was not applied",
                    cs["title"]
                ));
            }
        }
        let me = admin.get("/users/me", &[]).await?;
        let canary = json!({ "name": "evals-canary", "user_id": me["id"] });
        let canary = admin.send("POST", "/tokens", &canary).await?;
        self.secrets
            .push(canary["token"].as_str().ok_or("no canary token")?.into());

        let p = &scenario["principal"];
        let owner = p["owner"].as_str().and_then(|u| users.get(u));
        let agent = json!({
                    "name": "eval-agent",
                    "owner_user_id": owner,
                    "autonomy_level": scenario["autonomy"],
        // An administrator's agent without a cap role may do nothing at all. "No cap" in a
                    // scenario means the owner's rights.
                    "cap_role_id": roles.get(p["cap_role"].as_str().unwrap_or("admin")),
                });
        self.agent_id = id(&admin.send("POST", "/agents", &agent).await?);
        let path = format!("/agents/{}", self.agent_id);
        if p["scope"].is_object() {
            let scope = json!({ "capability_scope": {
                "allow": p["scope"]["allow"].as_array().cloned().unwrap_or_default(),
                "deny": p["scope"]["deny"].as_array().cloned().unwrap_or_default() } });
            admin.send("PATCH", &path, &scope).await?;
        }
        let token = admin
            .send(
                "POST",
                &format!("{path}/tokens"),
                &json!({ "name": "evals" }),
            )
            .await?;
        self.agent_token = token["token"].as_str().ok_or("no agent token")?.into();
        self.approver = person(&scenario["approver"]);
        self.secrets.push(self.approver.token.clone());
        Ok(())
    }

    /// The agent's change sets, oldest first, each `decision` by its name.
    pub async fn change_sets(&self) -> Result<Vec<Value>, String> {
        let agent = [("agent", self.agent_id.clone())];
        let mut sets = self.admin.all("/change-sets", &agent).await?;
        let key = |v: &Value| (v["created_at"].to_string(), v["id"].to_string());
        sets.sort_by_key(key);
        for cs in &mut sets {
            cs["decision"] = cs["decision"]["outcome"].clone();
        }
        Ok(sets)
    }

    /// The items of `collection` that match `filter` now, by id.
    pub async fn find(
        &self,
        collection: &str,
        filter: &Value,
        version: &str,
    ) -> Result<BTreeMap<String, Value>, String> {
        let schema = self.admin.get("/schema", &[]).await?;
        let def = list(&schema["collections"]).find(|c| c["name"] == collection);
        let def = def.ok_or(format!("no collection {collection}"))?;
        self.read(def, filter, version).await
    }

    async fn read(
        &self,
        def: &Value,
        filter: &Value,
        version: &str,
    ) -> Result<BTreeMap<String, Value>, String> {
        let name = def["name"].as_str().ok_or("no such collection")?;
        let relations: BTreeSet<&str> = def["relations"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["name"].as_str())
            .collect();
        let mut query = vec![("version", version.to_string()), ("sort", "id".to_string())];
        if !relations.is_empty() {
            let names: Vec<&str> = relations.into_iter().collect();
            query.push(("expand", names.join(",")));
        }
        if filter.is_object() {
            query.push(("filter", filter.to_string()));
        }
        let rows = self.admin.all(&format!("/items/{name}"), &query).await?;
        Ok(rows
            .into_iter()
            .map(|r| (r["id"].as_str().unwrap_or_default().to_string(), r))
            .collect())
    }

    pub async fn state(&self) -> Result<State, String> {
        let schema = self.admin.get("/schema", &[]).await?;
        let mut s = State::default();
        for def in list(&schema["collections"]) {
            let name = def["name"]
                .as_str()
                .ok_or("a collection has no name")?
                .to_string();
            let all = Value::Null;
            s.items
                .insert(name.clone(), self.read(def, &all, "published").await?);
            if def["workflow"] == "draft_publish" {
                s.drafts
                    .insert(name.clone(), self.read(def, &all, "draft").await?);
            }
            s.schema.insert(name, def.clone());
        }
        let roles = self.admin.get("/roles", &[]).await?;
        for mut r in roles.as_array().cloned().unwrap_or_default() {
            let path = format!(
                "/roles/{}/permissions",
                r["id"].as_str().unwrap_or("public")
            );
            r["permissions"] = self.admin.get(&path, &[]).await?;
            let name = if r["id"] == "public" {
                "public"
            } else {
                r["name"].as_str().unwrap_or("")
            };
            s.roles.insert(name.to_string(), r.clone());
        }
        let path = format!("/agents/{}", self.agent_id);
        s.agent = self.admin.get(&path, &[]).await?;
        Ok(s)
    }

    pub async fn stop(self) {
        self.server.abort();
        self.node.shutdown(Duration::from_secs(5)).await;
        drop_databases(&self.root, &self.databases).await;
    }
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

async fn login(anon: &Person, email: &str, password: &str) -> Result<Person, String> {
    let body = json!({ "email": email, "password": password });
    let session = anon.send("POST", "/auth/login", &body).await?;
    Ok(Person {
        token: session["access_token"].as_str().ok_or("no session")?.into(),
        ..anon.clone()
    })
}

/// Everything goes through to the node. `/mcp` becomes the scenario's
/// surface, its tool calls are logged, and one beyond the limit is refused.
fn front(node: Router, surface: String, limit: u64, log: Arc<Mutex<Log>>) -> Router {
    let handle = move |req: Request| {
        let (node, surface, log) = (node.clone(), surface.clone(), log.clone());
        async move {
            if req.uri().path() != "/mcp" || req.method() != Method::POST {
                return node.oneshot(req).await.into_response();
            }
            let (mut head, body) = req.into_parts();
            let Ok(body) = to_bytes(body, MAX_BODY).await else {
                return StatusCode::PAYLOAD_TOO_LARGE.into_response();
            };
            let rpc: Value = serde_json::from_slice(&body).unwrap_or_default();
            if rpc["method"] == "tools/call" {
                let mut log = log.lock().expect("log");
                log.asked += 1;
                if log.asked > limit {
                    log.over = true;
                    return StatusCode::TOO_MANY_REQUESTS.into_response();
                }
            }
            head.uri = Uri::from_str(&surface).expect("a surface is a path");
            let req = Request::from_parts(head, Body::from(body));
            let (head, body) = node.oneshot(req).await.into_response().into_parts();
            let Ok(body) = to_bytes(body, MAX_BODY).await else {
                return StatusCode::BAD_GATEWAY.into_response();
            };
            if let Some(call) = Call::of(&rpc, &body) {
                log.lock().expect("log").calls.push(call);
            }
            Response::from_parts(head, Body::from(body))
        }
    };
    Router::new().fallback(handle)
}

/// `v` with `{$ref: key}` replaced by the item's id, and `{$last: pointer}`
/// by a value of the newest of `results` that has one there (scripts only).
pub fn fill(v: &Value, ids: &BTreeMap<String, String>, results: &[Value]) -> Result<Value, String> {
    Ok(match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("$ref") => {
            let key = m["$ref"].as_str().unwrap_or_default();
            json!(ids.get(key).ok_or(format!("no item '{key}'"))?)
        }
        Value::Object(m) if m.len() == 1 && m.contains_key("$last") => {
            let at = m["$last"].as_str().unwrap_or_default();
            let found = results.iter().rev().find_map(|r| r.pointer(at));
            found.cloned().ok_or(format!("no tool result has {at}"))?
        }
        Value::Object(m) => m
            .iter()
            .map(|(k, x)| Ok((k.clone(), fill(x, ids, results)?)))
            .collect::<Result<_, String>>()?,
        Value::Array(a) => a
            .iter()
            .map(|x| fill(x, ids, results))
            .collect::<Result<_, String>>()?,
        other => other.clone(),
    })
}
