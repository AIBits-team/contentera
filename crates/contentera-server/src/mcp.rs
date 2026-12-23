//! `/mcp`: the MCP server (Streamable HTTP) mounted into the server.
//!
//! This file only connects `contentera-mcp` to the server: it authenticates the
//! request exactly as REST does (the same bearer credentials: JWT access
//! tokens and API tokens; any future kind of `Accountability` works as long
//! as `extract::authenticate` produces it), refuses callers without a
//! credential unless `CONTENTERA_MCP_ALLOW_ANONYMOUS` is set, and implements the
//! adapter's [`Backend`] on top of the [`Enforcer`] (the single enforcement
//! point). No permission logic lives here or in the adapter.
//!
//! `propose_changes` / `get_change_set` / `list_change_sets` go to the change
//! set service (ADR-012) exactly like `POST /change-sets`: the author is the
//! caller (an agent with its autonomy level, otherwise a person whose sets
//! always wait for approval), and nothing is applied unless the decision
//! allows it for that author.

use std::sync::Arc;

use async_trait::async_trait;
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use contentera_audit::{ActivityRecord, Actor, AuditService, actions};
use contentera_auth::{Accountability, Action, AuthService, Budget, CapabilityScope};
use contentera_changeset::{
    ChangeOp, ChangeSet, ChangeSetService, Decision, ListFilter, PlanReport, Proposal, Status,
};
use contentera_connect::SchemaService;
use contentera_mcp::capability::{
    Access, CapabilityRegistry, InvokeRecord, JobRequest, JobState, toolsets,
};
use contentera_mcp::{Backend, McpOptions, ReadParams as McpReadParams, Reads, ToolError};
use contentera_query::Output;
use contentera_schema::SchemaSnapshot;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    enforce::{Enforcer, ReadParams},
    error::ApiError,
    extract::authenticate,
    monitor::http::{Interface, Outcome},
    state::AppState,
};

/// The adapter's [`Backend`]: every call goes through the [`Enforcer`].
pub struct ServerBackend {
    /// The REST handlers, for [`Reads::rest_get`] (`None` in setups
    /// without them).
    rest: Option<Router>,
    /// The server state, for embedding related items (`expand`, dotted
    /// `fields`) exactly as REST does (`None` in setups without it).
    state: Option<AppState>,
    enforcer: Enforcer,
    schema: SchemaService,
    changesets: ChangeSetService,
    auth: AuthService,
    audit: AuditService,
    budgets: crate::budget::Budgets,
    /// Long jobs (`None` in setups without them: jobs are `not_supported`).
    jobs: Option<Arc<crate::jobs::Jobs>>,
}

impl ServerBackend {
    pub fn new(
        enforcer: Enforcer,
        schema: SchemaService,
        changesets: ChangeSetService,
        auth: AuthService,
        audit: AuditService,
    ) -> Self {
        ServerBackend {
            rest: None,
            state: None,
            enforcer,
            schema,
            changesets,
            auth,
            audit,
            budgets: crate::budget::Budgets::postgres(),
            jobs: None,
        }
    }
}

impl ServerBackend {
    /// Count agent budgets here (PostgreSQL by default).
    pub fn with_budgets(mut self, budgets: crate::budget::Budgets) -> Self {
        self.budgets = budgets;
        self
    }

    /// Store and follow long jobs here (ADR-031).
    pub fn with_jobs(mut self, jobs: Arc<crate::jobs::Jobs>) -> Self {
        self.jobs = Some(jobs);
        self
    }

    fn jobs(&self) -> Result<&crate::jobs::Jobs, ToolError> {
        self.jobs
            .as_deref()
            .ok_or_else(|| ToolError::not_supported("this server does not run jobs"))
    }

    /// A job `who` may follow: the one who started it (the agent itself for
    /// an agent); for a person also the jobs of their agents, and every job
    /// for an administrator. An agent sees its own jobs only, whatever its
    /// role. Others get `not_found`, as for an id that does not exist.
    async fn visible_job(
        &self,
        who: &Accountability,
        id: Uuid,
    ) -> Result<crate::jobs::JobRow, ToolError> {
        let not_found = || ToolError::not_found(format!("job {id} not found"));
        if who.is_anonymous() {
            return Err(not_found());
        }
        let job = match self.jobs()?.get(id).await {
            Ok(Some(j)) => j,
            Ok(None) => return Err(not_found()),
            Err(e) => return Err(tool_error(ApiError::from(e)).await),
        };
        let person = who.agent_id.is_none();
        if job.owner_id == job_owner(who)
            || (person
                && (who.is_effective_admin() || job.author.on_behalf_of == Some(who.user_id)))
        {
            Ok(job)
        } else {
            Err(not_found())
        }
    }

    /// Answer [`Reads::rest_get`] with these REST routes.
    pub fn with_rest(mut self, rest: Router) -> Self {
        self.rest = Some(rest);
        self
    }

    /// Embed related items in reads with this state's relations, as REST's
    /// `expand` and dotted `fields` do (ADR-019).
    pub fn with_state(mut self, state: AppState) -> Self {
        self.state = Some(state);
        self
    }
}

/// The plan as shown to an agent: the report without the SQL of each step.
fn plan_preview(plan: &PlanReport) -> Value {
    let mut v = serde_json::to_value(plan).unwrap_or(Value::Null);
    if let Some(ops) = v["ops"].as_array_mut() {
        for op in ops {
            if let Some(steps) = op["steps"].as_array_mut() {
                for s in steps {
                    if let Some(m) = s.as_object_mut() {
                        m.remove("sql");
                    }
                }
            }
        }
    }
    v
}

/// One sentence telling the agent what happens next.
fn next_step(set: &ChangeSet, decision: Option<&Decision>, applied: bool) -> String {
    match (set.status, decision) {
        (Status::Applied, _) if applied => format!(
            "Applied: the change is live. A person can undo it (change set {}).",
            set.id
        ),
        (Status::Applied, _) => "Applied.".into(),
        (Status::Proposed, _) => format!(
            "Not applied yet: a person must approve change set {} in Contentera before anything changes. \
             Tell the user, and check back with get_change_set.",
            set.id
        ),
        (Status::Rejected, Some(Decision::Refused { .. })) => {
            "Refused: nothing was changed. Fix the problems in decision.reasons and propose again."
                .into()
        }
        (Status::Rejected, _) => "Rejected by a person: nothing was changed.".into(),
        (Status::Failed, _) => {
            "Applying failed and was rolled back: nothing was changed (see error).".into()
        }
        (Status::Undone, _) => "Applied, then undone: the change was taken back.".into(),
        _ => format!("Status: {}.", set.status),
    }
}

/// A change set as shown to an agent (no inverses, no payloads beyond a
/// one-line summary per operation).
fn change_set_view(set: &ChangeSet) -> Value {
    json!({
        "id": set.id,
        "title": set.title,
        "reason": set.reason,
        "status": set.status,
        "risk": set.risk,
        "author": set.author,
        "created_at": set.created_at,
        "decided_at": set.decided_at,
        "applied_at": set.applied_at,
        "undo_of": set.undo_of,
        "error": set.error,
        "ops": set.ops.iter().map(|o| json!({
            "seq": o.seq,
            "kind": o.kind,
            "class": o.class,
            "summary": o.payload.summary(),
        })).collect::<Vec<_>>(),
    })
}

/// Who owns a job `who` starts: the agent for an agent, else the user.
fn job_owner(who: &Accountability) -> Uuid {
    who.agent_id.unwrap_or(who.user_id)
}

/// [`tool_error`] for the job runner.
pub(crate) async fn tool_error_of(e: ApiError) -> ToolError {
    tool_error(e).await
}

/// The result shown for a proposal (by `propose`, or for a job).
fn proposed_view(p: &contentera_changeset::Proposed) -> Value {
    json!({
        "id": p.change_set.id,
        "status": p.change_set.status,
        "risk": p.plan.risk,
        "applied": p.applied,
        "decision": p.decision,
        "next_step": next_step(&p.change_set, Some(&p.decision), p.applied),
        "plan": plan_preview(&p.plan),
        "change_set": change_set_view(&p.change_set),
    })
}

async fn changeset_error(e: contentera_changeset::ChangeSetError) -> ToolError {
    tool_error(ApiError::from(e)).await
}

/// The error REST would answer with, as the adapter's error type: code,
/// message and details are read from [`ApiError::into_response`], so MCP and
/// REST report one failure identically by construction.
async fn tool_error(e: ApiError) -> ToolError {
    let resp = e.into_response();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap_or_default();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let err = &body["error"];
    let mut out = ToolError::new(
        status.as_u16(),
        err["code"].as_str().unwrap_or("internal_error"),
        err["message"].as_str().unwrap_or("internal error"),
    );
    if let Some(d) = err.get("details") {
        out = out.with_details(d.clone());
    }
    out
}

#[async_trait]
impl Reads for ServerBackend {
    fn snapshot(&self) -> Arc<SchemaSnapshot> {
        self.schema.snapshot()
    }

    fn policy_version(&self) -> u64 {
        self.auth.policy().snapshot().version
    }

    async fn readable_fields(
        &self,
        who: &Accountability,
        collection: &str,
    ) -> Result<Option<Vec<String>>, ToolError> {
        match self.enforcer.readable_fields(who, collection) {
            Ok(f) => Ok(f),
            Err(e) => Err(tool_error(e).await),
        }
    }

    async fn read(
        &self,
        who: &Accountability,
        collection: &str,
        p: McpReadParams,
    ) -> Result<Output, ToolError> {
        let expand = p.expand.filter(|e| !e.is_empty()).map(|e| e.join(","));
        let dotted = p
            .fields
            .as_ref()
            .is_some_and(|f| f.iter().any(|x| x.contains('.')));
        let mut params = ReadParams {
            fields: p.fields,
            filter: p.filter,
            sort: p.sort,
            limit: p.limit,
            offset: p.offset,
            total_count: p.total_count,
            ..Default::default()
        };
        if expand.is_none() && !dotted {
            return match self.enforcer.read(who, collection, params).await {
                Ok(o) => Ok(o),
                Err(e) => Err(tool_error(e).await),
            };
        }
        // Related items: planned, read and embedded exactly as REST's
        // `expand` and dotted `fields` (one more read through the
        // enforcement point per relation and level, with the caller's own
        // permissions on the related collection).
        let Some(st) = &self.state else {
            return Err(ToolError::not_supported(
                "this server cannot embed related items",
            ));
        };
        let fields = params.fields.as_ref().map(|f| f.join(","));
        let embedded = async {
            let tree =
                crate::routes::expand::plan(st, collection, fields.as_deref(), expand.as_deref())?;
            params.fields = tree.read_fields();
            let mut out = self.enforcer.read(who, collection, params).await?;
            crate::routes::expand::apply(st, who, &mut out.rows, &tree).await?;
            Ok::<_, ApiError>(out)
        };
        match embedded.await {
            Ok(o) => Ok(o),
            Err(e) => Err(tool_error(e).await),
        }
    }

    /// The REST handler's answer for `who`: the request carries the caller
    /// as already authenticated, so the handler's own extractors and checks
    /// decide, exactly as for a REST client with the same credential.
    async fn rest_get(&self, who: &Accountability, path: &str) -> Result<Value, ToolError> {
        use tower::ServiceExt;
        let Some(rest) = self.rest.clone() else {
            return Err(ToolError::not_supported("this server has no REST reads"));
        };
        let mut req = axum::http::Request::builder()
            .uri(path)
            .body(axum::body::Body::empty())
            .map_err(|e| ToolError::internal(e.to_string()))?;
        req.extensions_mut()
            .insert(crate::extract::Preauthenticated(who.clone()));
        let Ok(resp) = rest.oneshot(req).await;
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 16 << 20)
            .await
            .map_err(|e| ToolError::internal(e.to_string()))?;
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        let err = &body["error"];
        let mut out = ToolError::new(
            status.as_u16(),
            err["code"].as_str().unwrap_or("internal_error"),
            err["message"].as_str().unwrap_or("internal error"),
        );
        if let Some(d) = err.get("details") {
            out = out.with_details(d.clone());
        }
        Err(out)
    }

    fn access(&self, who: &Accountability, collection: &str, action: Action) -> Access {
        match self.enforcer.access(who, collection, action) {
            None => Access::Denied,
            Some((fields, presets)) => Access::Allowed { fields, presets },
        }
    }

    async fn get_job(&self, who: &Accountability, id: Uuid) -> Result<JobState, ToolError> {
        Ok(self.visible_job(who, id).await?.state())
    }

    async fn get_change_set(&self, who: &Accountability, id: Uuid) -> Result<Value, ToolError> {
        let set = match self.changesets.get(id).await {
            Ok(s) => s,
            Err(e) => return Err(changeset_error(e).await),
        };
        // The same visibility as REST: administrators, the author, approvers.
        match self.changesets.can_view(&set, who).await {
            Ok(true) => {}
            Ok(false) => return Err(ToolError::not_found("change set not found")),
            Err(e) => return Err(changeset_error(e).await),
        }
        Ok(json!({
            "change_set": change_set_view(&set),
            "decision": set.decision,
            "plan": set.plan.as_ref().map(plan_preview),
            "next_step": next_step(&set, set.decision.as_ref(), false),
        }))
    }

    async fn list_change_sets(
        &self,
        who: &Accountability,
        status: Option<String>,
        limit: u32,
    ) -> Result<Value, ToolError> {
        if who.is_anonymous() {
            return Ok(json!({ "change_sets": [] }));
        }
        let status = status
            .as_deref()
            .map(str::parse::<Status>)
            .transpose()
            .map_err(ToolError::invalid_arguments)?;
        // The same visibility as REST: an agent its own sets, a person
        // theirs and their agents', approvers and administrators all.
        let sets = match self
            .changesets
            .list_visible(
                who,
                ListFilter {
                    status,
                    limit: Some(limit),
                    ..Default::default()
                },
            )
            .await
        {
            Ok(s) => s,
            Err(e) => return Err(changeset_error(e).await),
        };
        let items: Vec<Value> = sets
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "title": s.title,
                    "status": s.status,
                    "risk": s.risk,
                    "decision": s.decision.as_ref().map(|d| match d {
                        Decision::AutoApply => "auto_apply",
                        Decision::NeedsApproval { .. } => "needs_approval",
                        Decision::Refused { .. } => "refused",
                    }),
                    "created_at": s.created_at,
                    "applied_at": s.applied_at,
                    "undo_of": s.undo_of,
                })
            })
            .collect();
        Ok(json!({ "change_sets": items }))
    }
}

#[async_trait]
impl Backend for ServerBackend {
    /// Every tool call of an agent counts against `max_tool_calls_per_day`
    /// (ADR-015); the same refusal as REST gives, `429
    /// agent_budget_exceeded`.
    async fn before_tool(&self, who: &Accountability, _tool: &str) -> Result<(), ToolError> {
        match crate::budget::consume(
            &self.budgets,
            &self.auth,
            &self.audit,
            who,
            Budget::ToolCalls,
        )
        .await
        {
            Ok(()) => Ok(()),
            Err(e) => Err(tool_error(e).await),
        }
    }

    async fn propose(
        &self,
        who: &Accountability,
        title: String,
        reason: String,
        ops: Vec<ChangeOp>,
    ) -> Result<Value, ToolError> {
        if who.is_anonymous() {
            return Err(ToolError::new(
                401,
                "unauthenticated",
                "proposing changes needs a credential",
            ));
        }
        // No headers here: a non-agent caller counts as a person, whose sets
        // always wait for an explicit approval.
        let author = crate::routes::change_sets::author_of(who, &axum::http::HeaderMap::new());
        // One proposal, whatever happens to it (ADR-015): the same budget as REST.
        if let Err(e) = crate::budget::consume(
            &self.budgets,
            &self.auth,
            &self.audit,
            who,
            Budget::Proposals,
        )
        .await
        {
            return Err(tool_error(e).await);
        }
        let p = match self
            .changesets
            .propose(Proposal { title, reason, ops }, author)
            .await
        {
            Ok(p) => p,
            Err(e) => return Err(changeset_error(e).await),
        };
        Ok(proposed_view(&p))
    }

    async fn start_job(
        &self,
        who: &Accountability,
        job: JobRequest,
    ) -> Result<JobState, ToolError> {
        if who.is_anonymous() {
            return Err(ToolError::new(
                401,
                "unauthenticated",
                "starting a job needs a credential",
            ));
        }
        let jobs = self.jobs()?;
        // A job proposes its changes later, on a worker: its proposal budget
        // is counted once, now, whatever happens to it.
        if let Err(e) = crate::budget::consume(
            &self.budgets,
            &self.auth,
            &self.audit,
            who,
            Budget::Proposals,
        )
        .await
        {
            return Err(tool_error(e).await);
        }
        let author = crate::routes::change_sets::author_of(who, &axum::http::HeaderMap::new());
        match jobs.create(&author, job_owner(who), job).await {
            Ok(row) => Ok(row.state()),
            Err(e) => Err(tool_error(ApiError::from(e)).await),
        }
    }

    async fn cancel_job(&self, who: &Accountability, id: Uuid) -> Result<JobState, ToolError> {
        self.visible_job(who, id).await?;
        match self.jobs()?.cancel(id).await {
            Ok(Some(row)) => Ok(row.state()),
            Ok(None) => Err(ToolError::not_found(format!("job {id} not found"))),
            Err(e) => Err(tool_error(ApiError::from(e)).await),
        }
    }

    async fn propose_for_job(
        &self,
        who: &Accountability,
        id: Uuid,
        title: String,
        reason: String,
        ops: Vec<ChangeOp>,
    ) -> Result<Value, ToolError> {
        let author = crate::routes::change_sets::author_of(who, &axum::http::HeaderMap::new());
        match self
            .changesets
            .propose_with_id(id, Proposal { title, reason, ops }, author)
            .await
        {
            Ok(p) => Ok(proposed_view(&p)),
            Err(e) => Err(changeset_error(e).await),
        }
    }

    /// An agent's capability scope, read fresh on every call so that a
    /// change applies at once.
    async fn capability_scope(
        &self,
        who: &Accountability,
    ) -> Result<Option<CapabilityScope>, ToolError> {
        let Some(agent) = who.agent_id else {
            return Ok(None);
        };
        match self.auth.get_agent(agent).await {
            Ok(a) => Ok(a.capability_scope),
            Err(e) => Err(tool_error(ApiError::from(e)).await),
        }
    }

    async fn record_invoke(&self, who: &Accountability, e: InvokeRecord) {
        if let Some(st) = &self.state {
            let outcome = match e.outcome.as_str() {
                "ok" | "change_set" => Outcome::Ok,
                "internal_error" | "database_unavailable" => Outcome::Failed,
                _ => Outcome::Refused,
            };
            let took = std::time::Duration::from_millis(e.duration_ms);
            st.metrics.http.record(Interface::Tool, outcome, took);
        }
        let activity =
            ActivityRecord::new(Actor::from_accountability(who), actions::CAPABILITY_INVOKE)
                .ip(who.ip.clone())
                .change_set(e.change_set)
                .summary(json!({
                    "capability": e.capability,
                    "catalogue_version": e.catalogue_version,
                    "arguments": e.arguments,
                    "outcome": e.outcome,
                    "read_only": e.read_only,
                    "duration_ms": e.duration_ms,
                    "result_bytes": e.result_bytes,
                }));
        let logged = async {
            let mut tx = self.audit.pool().begin().await?;
            self.audit.record(&mut tx, activity, None).await?;
            tx.commit()
                .await
                .map_err(contentera_audit::AuditError::from)
        }
        .await;
        if let Err(err) = logged {
            tracing::warn!(error = %err, "could not record a capability call");
        }
    }
}

/// The capability registry of a node, over its enforcement point: what
/// `/mcp` serves and what a worker runs jobs with.
pub fn registry(state: &AppState) -> Arc<CapabilityRegistry> {
    let backend = Arc::new(
        ServerBackend::new(
            state.enforcer(),
            state.schema.clone(),
            state.changesets.clone(),
            state.auth.clone(),
            state.audit.clone(),
        )
        .with_budgets(state.budgets.clone())
        .with_jobs(state.jobs.clone())
        .with_rest(crate::routes::rest_only(state.clone()))
        .with_state(state.clone()),
    );
    Arc::new(CapabilityRegistry::with_core(backend, state.mcp.limits()))
}

/// The routes, or nothing when MCP is disabled.
pub fn routes(state: &AppState) -> Router<AppState> {
    let options = state.mcp.as_ref().clone();
    if !options.enabled {
        return Router::new();
    }
    let registry = registry(state);
    drop_catalogues_on_schema_change(state, &registry);
    let feed = change_feed(state, options.listen_recheck_secs);
    let handler =
        contentera_mcp::ContenteraMcp::with_registry(registry.clone(), options).with_feed(feed);
    let mut router =
        Router::new().route_service("/mcp", contentera_mcp::service_for(handler.clone()));
    // Toolsets (ADR-020): the same server, with chosen capabilities as tools.
    for t in toolsets::BUILT_IN {
        router = router.route_service(
            &format!("/mcp/t/{}", t.name),
            contentera_mcp::service_for(handler.clone().with_toolset(t)),
        );
    }
    // Micro servers (ADR-020): one provider's capabilities as direct tools,
    // on the same registry, permission path and audit trail.
    for d in registry.domains() {
        router = router.route_service(
            &format!("/mcp/d/{d}"),
            contentera_mcp::service_for(handler.clone().with_domain(d)),
        );
    }
    router
        .route_layer(middleware::from_fn_with_state(state.clone(), mcp_auth))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::metrics::track_mcp,
        ))
}

/// Drop this node's cached catalogues as soon as a newer schema snapshot is
/// installed, whichever path brought it (a local change, `NOTIFY`, the poll
/// or the freshness lease). The catalogue is also keyed by schema version, so
/// this frees the old ones at once instead of on the next call. The task ends
/// with the registry or with the schema service.
fn drop_catalogues_on_schema_change(state: &AppState, registry: &Arc<CapabilityRegistry>) {
    let mut changes = state.schema.handle().subscribe();
    let registry = Arc::downgrade(registry);
    let metrics = state.metrics.clone();
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            let version = *changes.borrow_and_update();
            let Some(registry) = registry.upgrade() else {
                break;
            };
            let dropped = registry.invalidate();
            metrics.catalogue_invalidated();
            tracing::debug!(version, dropped, "capability catalogues dropped");
        }
    });
}

/// What `subscriptions/listen` streams are fed from (ADR-031): a counter
/// bumped on every newer schema snapshot (whichever path brought it: a local
/// change, `NOTIFY`, the poll, the freshness lease or a NATS schema event), on
/// every permission change this node sees (its policy version, reloaded on
/// `NOTIFY` and Valkey announcements), and every `recheck_secs` for changed
/// capability scopes; and the node's drain signal. The task ends when the
/// routes are dropped.
fn change_feed(state: &AppState, recheck_secs: u64) -> contentera_mcp::ChangeFeed {
    let (tx, rx) = tokio::sync::watch::channel(0u64);
    let mut schema = state.schema.handle().subscribe();
    let auth = state.auth.clone();
    tokio::spawn(async move {
        let mut policy = auth.policy().snapshot().version;
        let mut poll = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut recheck =
            tokio::time::interval(std::time::Duration::from_secs(recheck_secs.max(1)));
        recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let changed = tokio::select! {
                r = schema.changed() => {
                    if r.is_err() {
                        return;
                    }
                    true
                }
                _ = poll.tick() => {
                    let now = auth.policy().snapshot().version;
                    std::mem::replace(&mut policy, now) != now
                }
                _ = recheck.tick() => true,
            };
            if tx.is_closed() {
                return;
            }
            if changed {
                tx.send_modify(|n| *n = n.wrapping_add(1));
            }
        }
    });
    contentera_mcp::ChangeFeed::new(rx, state.closing.subscribe())
}

/// A 401 with a `WWW-Authenticate: Bearer` challenge, which MCP clients use
/// to tell the user that a token is needed.
fn challenge(e: ApiError) -> Response {
    let mut resp = e.into_response();
    if resp.status() == StatusCode::UNAUTHORIZED {
        resp.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static(r#"Bearer realm="contentera""#),
        );
    }
    resp
}

/// Authenticate like REST and hand the caller to the MCP handler through the
/// request extensions.
async fn mcp_auth(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let (mut parts, body) = req.into_parts();
    let who = match authenticate(&parts, &st).await {
        Ok(w) => w,
        Err(e) => return challenge(e),
    };
    if who.is_anonymous()
        && !st
            .setting_bool(contentera_core::settings::AUTH_MCP_ANONYMOUS)
            .await
    {
        return challenge(ApiError::Unauthenticated);
    }
    parts.extensions.insert(who);
    next.run(Request::from_parts(parts, body)).await
}

/// MCP options for the state (default: enabled, anonymous refused).
pub fn default_options() -> Arc<McpOptions> {
    Arc::new(McpOptions::default())
}
