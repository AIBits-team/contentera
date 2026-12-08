//! Collections, roles, tokens and the seed data of one benchmark run.

use std::{net::SocketAddr, sync::Arc, time::Instant};

use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use crate::{
    data::{CATEGORIES, Rng, Store, timestamp},
    http::Conn,
    server::{ADMIN_EMAIL, ADMIN_PASSWORD},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Principal {
    Admin,
    /// A role with read/create/update on the collections and no row filter.
    Open,
    /// A role with a row filter, a field allow-list, validation and presets.
    Scoped,
}

impl Principal {
    pub fn label(self) -> &'static str {
        match self {
            Principal::Admin => "admin",
            Principal::Open => "role-no-filter",
            Principal::Scoped => "role-row-filter",
        }
    }
}

/// What the scenarios need to build requests.
pub struct Ctx {
    pub n: u64,
    pub addr: SocketAddr,
    pub tokens: [String; 3],
    /// Per store: ids of existing articles (all, and only the public ones).
    pub ids: [Vec<String>; 2],
    pub public_ids: [Vec<String>; 2],
    pub author_ids: [Vec<String>; 2],
}

impl Ctx {
    pub fn token(&self, p: Principal) -> &str {
        match p {
            Principal::Admin => &self.tokens[0],
            Principal::Open => &self.tokens[1],
            Principal::Scoped => &self.tokens[2],
        }
    }
}

pub fn idx(s: Store) -> usize {
    match s {
        Store::Typed => 0,
        Store::Flex => 1,
    }
}

async fn call(
    c: &mut Conn,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let bytes = body
        .map(|b| serde_json::to_vec(b).unwrap_or_default())
        .unwrap_or_default();
    let r = c
        .send(
            method,
            path,
            if body.is_some() {
                "application/json"
            } else {
                ""
            },
            token,
            &bytes,
        )
        .await?;
    if !(200..300).contains(&r.status) {
        return Err(format!("{method} {path}: HTTP {} {}", r.status, r.text()));
    }
    Ok(r.json())
}

pub async fn login(c: &mut Conn, email: &str, password: &str) -> Result<String, String> {
    let v = call(
        c,
        "POST",
        "/auth/login",
        "",
        Some(&json!({ "email": email, "password": password })),
    )
    .await?;
    v["data"]["access_token"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("login answer without a token: {v}"))
}

fn article_fields(store: Store, fk_index: bool) -> Value {
    let mut fields = vec![
        json!({"name": "title", "type": "string", "nullable": false}),
        json!({"name": "slug", "type": "string", "unique": store == Store::Typed}),
        json!({"name": "category", "type": "string", "nullable": false}),
        json!({"name": "views", "type": "integer", "nullable": false, "default": 0}),
        json!({"name": "rating", "type": "decimal"}),
        json!({"name": "published_at", "type": "timestamp"}),
        json!({"name": "visibility", "type": "string", "nullable": false, "default": "public"}),
        json!({"name": "body", "type": "text"}),
    ];
    let mut fk = json!({"name": store.fk(), "type": "uuid"});
    if fk_index && store == Store::Typed {
        // the relation's foreign key, which one-to-many expansion filters by
        fk["indexed"] = json!(true);
    }
    fields.push(fk);
    if store == Store::Typed {
        // The same values as `category` and `views`, but with a secondary index
        // (`indexed`), to measure what an index buys; flex collections index
        // every attribute already.
        fields.push(json!({"name": "category_ix", "type": "string", "indexed": true}));
        fields.push(json!({"name": "views_ix", "type": "integer", "indexed": true}));
    }
    Value::Array(fields)
}

pub async fn create_collections(
    c: &mut Conn,
    token: &str,
    store: Store,
    fk_index: bool,
) -> Result<(), String> {
    let mut author = json!({
        "name": store.author(),
        "fields": [
            {"name": "name", "type": "string", "nullable": false},
            {"name": "email", "type": "string"},
            {"name": "country", "type": "string"},
        ],
    });
    let mut article = json!({ "name": store.article(), "fields": article_fields(store, fk_index) });
    if store == Store::Flex {
        for v in [&mut author, &mut article] {
            v["mode"] = json!("flex");
        }
    }
    call(c, "POST", "/schema/collections", token, Some(&author)).await?;
    call(c, "POST", "/schema/collections", token, Some(&article)).await?;
    Ok(())
}

/// Roles `bench_open` and `bench_scoped`, one user each; returns their tokens.
pub async fn create_principals(
    c: &mut Conn,
    admin: &str,
    stores: &[Store],
) -> Result<(String, String), String> {
    let mut out = Vec::new();
    for (role, scoped) in [("bench_open", false), ("bench_scoped", true)] {
        let r = call(
            c,
            "POST",
            "/roles",
            admin,
            Some(&json!({ "name": role, "app_access": true })),
        )
        .await?;
        let role_id = r["data"]["id"].as_str().unwrap_or_default().to_string();
        let mut perms = Vec::new();
        for s in stores {
            let (a, u) = (s.article(), s.author());
            perms.push(json!({"collection": u, "action": "read", "fields": null, "filter": null}));
            if scoped {
                let all = [
                    "title",
                    "slug",
                    "category",
                    "views",
                    "rating",
                    "published_at",
                    "visibility",
                    s.fk(),
                ];
                let public = json!({"visibility": {"_eq": "public"}});
                perms.push(
                    json!({"collection": a, "action": "read", "fields": all, "filter": public}),
                );
                let mut writable = all.to_vec();
                writable.push("body");
                if *s == Store::Typed {
                    // the indexed twins REST creates fill in (data::NewArticle::json)
                    writable.extend(["category_ix", "views_ix"]);
                }
                perms.push(json!({
                    "collection": a, "action": "create", "fields": writable, "filter": null,
                    "validation": {"views": {"_gte": 0}}, "presets": {"visibility": "public"},
                }));
                perms.push(json!({
                    "collection": a, "action": "update", "fields": ["views", "title"],
                    "filter": public, "validation": {"views": {"_gte": 0}},
                }));
            } else {
                for act in ["read", "create", "update"] {
                    perms.push(
                        json!({"collection": a, "action": act, "fields": null, "filter": null}),
                    );
                }
            }
        }
        call(
            c,
            "PUT",
            &format!("/roles/{role_id}/permissions"),
            admin,
            Some(&Value::Array(perms)),
        )
        .await?;
        let email = format!("{role}@example.com");
        let password = "bench-role-password-0123";
        call(
            c,
            "POST",
            "/users",
            admin,
            Some(&json!({ "email": email, "password": password, "role_id": role_id })),
        )
        .await?;
        out.push(login(c, &email, password).await?);
    }
    let scoped = out.pop().unwrap_or_default();
    let open = out.pop().unwrap_or_default();
    Ok((open, scoped))
}

const BODY: &str = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor \
                    incididunt ut labore et dolore magna aliqua ut enim ad minim veniam quis \
                    nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat \
                    duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore";

/// Typed seed: straight SQL (`generate_series`), so 1M rows take seconds.
/// Authors: n / 20 (at least 100), twenty articles each.
pub async fn seed_typed(
    main_url: &str,
    n: u64,
) -> Result<(Vec<String>, Vec<String>, Vec<String>), String> {
    let mut c = PgConnection::connect(main_url)
        .await
        .map_err(|e| e.to_string())?;
    let authors = (n / 20).max(100);
    let sql = |s: String| sqlx::AssertSqlSafe(s);
    sqlx::query(sql("SELECT setseed(0.42)".into()))
        .execute(&mut c)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(sql(format!(
        "INSERT INTO c_author (id, name, email, country)
         SELECT gen_random_uuid(), 'Author ' || g, 'author' || g || '@example.com', 'country-' || (g % 50)
         FROM generate_series(1, {authors}) g"
    )))
    .execute(&mut c)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query(sql(format!(
        "WITH a AS (SELECT array_agg(id) ids FROM c_author)
         INSERT INTO c_article (title, slug, category, views, rating, published_at, visibility, body,
                                author_id, created_at, updated_at, category_ix, views_ix)
         SELECT 'Post ' || g || ' about topic ' || (g % 997), 'slug-' || g, 'cat-' || (g % {CATEGORIES}),
                floor(random() * 100000)::int, round((random() * 5)::numeric, 2),
                timestamptz '2026-01-01' - random() * interval '3 years',
                CASE WHEN (g / 100) % 10 = 0 THEN 'private' ELSE 'public' END, '{BODY}',
                a.ids[1 + (g % cardinality(a.ids))],
                timestamptz '2026-01-01' - ((g::bigint * 7919) % {n}) * interval '1 second',
                timestamptz '2026-01-01' - ((g::bigint * 7919) % {n}) * interval '1 second',
                'cat-' || (g % {CATEGORIES}), floor(random() * 100000)::int
         FROM generate_series(1, {n}) g, a"
    )))
    .execute(&mut c)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query(sql("VACUUM (ANALYZE) c_article".into()))
        .execute(&mut c)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query(sql("VACUUM (ANALYZE) c_author".into()))
        .execute(&mut c)
        .await
        .map_err(|e| e.to_string())?;
    let ids: Vec<(String,)> = sqlx::query_as(sql(
        "SELECT id::text FROM c_article ORDER BY random() LIMIT 20000".into(),
    ))
    .fetch_all(&mut c)
    .await
    .map_err(|e| e.to_string())?;
    let public: Vec<(String,)> = sqlx::query_as(sql(
        "SELECT id::text FROM c_article WHERE visibility = 'public' ORDER BY random() LIMIT 20000"
            .into(),
    ))
    .fetch_all(&mut c)
    .await
    .map_err(|e| e.to_string())?;
    let auth: Vec<(String,)> = sqlx::query_as(sql(
        "SELECT id::text FROM c_author ORDER BY random() LIMIT 5000".into(),
    ))
    .fetch_all(&mut c)
    .await
    .map_err(|e| e.to_string())?;
    Ok((
        ids.into_iter().map(|r| r.0).collect(),
        public.into_iter().map(|r| r.0).collect(),
        auth.into_iter().map(|r| r.0).collect(),
    ))
}

/// Flex seed: through the REST bulk create (1000 per request, four
/// connections), because the engine writes the EAV rows and the projection.
pub async fn seed_flex(
    addr: SocketAddr,
    admin: &str,
    n: u64,
) -> Result<(Vec<String>, Vec<String>, Vec<String>), String> {
    let store = Store::Flex;
    let authors = (n / 20).max(100);
    let mut c = Conn::new(addr);
    let mut author_ids = Vec::new();
    let mut g = 1u64;
    while g <= authors {
        let hi = (g + 999).min(authors);
        let items: Vec<Value> = (g..=hi)
            .map(|i| {
                json!({"name": format!("Author {i}"), "email": format!("author{i}@example.com"),
                       "country": format!("country-{}", i % 50)})
            })
            .collect();
        let v = call(
            &mut c,
            "POST",
            &format!("/items/{}", store.author()),
            admin,
            Some(&Value::Array(items)),
        )
        .await?;
        for r in v["data"].as_array().into_iter().flatten() {
            if let Some(id) = r["id"].as_str() {
                author_ids.push(id.to_string());
            }
        }
        g = hi + 1;
    }
    let author_ids = Arc::new(author_ids);
    let t = Instant::now();
    let workers = 4u64;
    let mut handles = Vec::new();
    for w in 0..workers {
        let author_ids = author_ids.clone();
        let admin = admin.to_string();
        handles.push(tokio::spawn(async move {
            let mut c = Conn::new(addr);
            let mut rng = Rng::new(100 + w);
            let mut all = Vec::new();
            let mut public = Vec::new();
            let mut batch = w;
            let batches = n.div_ceil(1000);
            while batch < batches {
                let lo = batch * 1000 + 1;
                let hi = ((batch + 1) * 1000).min(n);
                let mut vis = Vec::new();
                let items: Vec<Value> = (lo..=hi)
                    .map(|i| {
                        let r = rng.next();
                        vis.push((i / 100) % 10 != 0);
                        json!({
                            "title": format!("Post {i} about topic {}", i % 997),
                            "slug": format!("slug-{i}"),
                            "category": format!("cat-{}", i % CATEGORIES),
                            "views": (r >> 8) % 100_000,
                            "rating": format!("{}.{:02}", (r >> 16) % 5, (r >> 24) % 100),
                            "published_at": timestamp((r >> 4) % 94_608_000),
                            "visibility": if (i / 100) % 10 != 0 { "public" } else { "private" },
                            "body": BODY,
                            Store::Flex.fk(): author_ids[(i as usize) % author_ids.len()],
                        })
                    })
                    .collect();
                let v = call(
                    &mut c,
                    "POST",
                    &format!("/items/{}", Store::Flex.article()),
                    &admin,
                    Some(&Value::Array(items)),
                )
                .await?;
                for (k, r) in v["data"].as_array().into_iter().flatten().enumerate() {
                    if k % 25 == 0
                        && let Some(id) = r["id"].as_str()
                    {
                        all.push(id.to_string());
                        if vis[k] {
                            public.push(id.to_string());
                        }
                    }
                }
                batch += workers;
            }
            Ok::<_, String>((all, public))
        }));
    }
    let mut all = Vec::new();
    let mut public = Vec::new();
    for h in handles {
        let (a, p) = h.await.map_err(|e| e.to_string())??;
        all.extend(a);
        public.extend(p);
    }
    eprintln!(
        "    flex seed: {n} articles in {:.1}s ({:.0} items/s over REST bulk create)",
        t.elapsed().as_secs_f64(),
        n as f64 / t.elapsed().as_secs_f64()
    );
    let author_ids: Vec<String> = author_ids.iter().take(5000).cloned().collect();
    Ok((all, public, author_ids))
}

/// Remove the rows the write scenarios created (title prefix `w-`).
pub async fn cleanup_writes(main_url: &str, flex_url: &str, store: Store) -> Result<(), String> {
    match store {
        Store::Typed => {
            let mut c = PgConnection::connect(main_url)
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("DELETE FROM c_article WHERE title LIKE 'w-%'")
                .execute(&mut c)
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query("VACUUM (ANALYZE) c_article")
                .execute(&mut c)
                .await
                .map_err(|e| e.to_string())?;
        }
        Store::Flex => {
            let mut c = PgConnection::connect(flex_url)
                .await
                .map_err(|e| e.to_string())?;
            sqlx::query(
                "DELETE FROM flex_entities WHERE collection = 'farticle' AND doc->>'title' LIKE 'w-%'",
            )
            .execute(&mut c)
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Size of the article table with its indexes, and the database, in MiB.
pub async fn sizes(main_url: &str, flex_url: &str) -> (f64, f64) {
    let one = |url: String, q: &'static str| async move {
        let mut c = PgConnection::connect(&url).await.ok()?;
        let r: (i64,) = sqlx::query_as(q).fetch_one(&mut c).await.ok()?;
        Some(r.0 as f64 / 1_048_576.0)
    };
    let typed = one(
        main_url.to_string(),
        "SELECT pg_total_relation_size('c_article')",
    )
    .await
    .unwrap_or(0.0);
    let flex = one(
        flex_url.to_string(),
        "SELECT pg_database_size(current_database())",
    )
    .await
    .unwrap_or(0.0);
    (typed, flex)
}

pub fn admin_login_args() -> (&'static str, &'static str) {
    (ADMIN_EMAIL, ADMIN_PASSWORD)
}
