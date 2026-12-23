//! Shared state of the HTTP handlers.

use std::sync::Arc;

use contentera_auth::AuthService;
use contentera_changeset::ChangeSetService;
use contentera_connect::ActivityLog;
use contentera_connect::{FlexRuntime, SchemaService};
use contentera_graphql::{GraphqlOptions, GraphqlService};
use contentera_mcp::McpOptions;
use contentera_soap::SoapService;

use crate::{enforce::Enforcer, openapi::OpenApiCache};

/// Default of `CONTENTERA_REQUEST_TIMEOUT_SECS`.
pub const DEFAULT_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The change set service of a node: item writes through `gate`, and the
/// extension operations of the API layer (settings, persisted queries).
fn changesets(
    schema: &SchemaService,
    auth: &AuthService,
    gate: Enforcer,
    settings: &Arc<crate::settings::Settings>,
) -> ChangeSetService {
    let handlers = contentera_changeset::OpHandlers::new()
        .with(Arc::new(crate::settings::SettingsOps {
            settings: settings.clone(),
        }))
        .with(Arc::new(crate::persisted::GraphqlOps))
        .with(Arc::new(crate::ext_ops::RolesOps { auth: auth.clone() }))
        .with(Arc::new(crate::ext_ops::ItemsOps {
            enforcer: gate.clone(),
        }));
    let main = gate.main().clone();
    ChangeSetService::new(main, schema.clone(), auth.clone(), Arc::new(gate))
        .with_handlers(handlers)
}

#[derive(Clone)]
pub struct AppState {
    pub schema: SchemaService,
    pub auth: AuthService,
    pub audit: ActivityLog,
    pub openapi: Arc<OpenApiCache>,
    pub graphql: Arc<GraphqlService>,
    pub soap: Arc<SoapService>,
    pub(crate) reviews: crate::routes::review_events::Reviews,
    /// Change sets. The author's autonomy level comes from the caller's
    /// account (`Accountability::autonomy`, set for agents only).
    pub changesets: ChangeSetService,
    /// MCP adapter options (`/mcp`).
    pub mcp: Arc<McpOptions>,
    /// The flex database; `None` when `CONTENTERA_FLEX_DATABASE_URL` is not set.
    pub flex: Option<Arc<FlexRuntime>>,
    /// Longest a request may take before it is abandoned (`504`); zero: no limit.
    pub request_timeout: std::time::Duration,
    /// Omnichannel publishing; `None` when `CONTENTERA_OMNI_SECRET_KEY` is not set.
    pub omni: Option<contentera_omni::Omni>,
    /// This node runs the delivery worker.
    pub omni_worker: bool,
    /// `Idempotency-Key` handling (ADR-021).
    pub idempotency: crate::idempotency::Runtime,
    /// Where agent budgets are counted (PostgreSQL or Valkey, ADR-025).
    pub budgets: crate::budget::Budgets,
    /// What this node serves.
    pub role: crate::config::ServiceRole,
    /// The NATS connection of the change events, when configured.
    pub events: Option<Arc<crate::events::Events>>,
    /// `/metrics` counters.
    pub metrics: Arc<crate::metrics::Metrics>,
    /// Samples, stored logs and alerts of this node (ADR-033).
    pub monitoring: Arc<crate::monitor::MonitoringOptions>,
    /// Backups of our own databases; `None` when they are not set up.
    pub backups: Option<Arc<crate::backups::BackupOptions>>,
    /// Runtime settings of the API layer and auth (ADR-030).
    pub settings: Arc<crate::settings::Settings>,
    /// Long jobs (ADR-031).
    pub jobs: Arc<crate::jobs::Jobs>,
    /// Turns true when the node starts to drain: `subscriptions/listen`
    /// streams end so their clients re-subscribe on another node.
    pub(crate) closing: Arc<tokio::sync::watch::Sender<bool>>,
    /// The proxies believed about the client's address (`X-Forwarded-For`).
    pub trusted_proxies: Arc<[ipnet::IpNet]>,
    /// Set when the node starts to drain before it stops: `/ready` answers
    /// `503` so load balancers take it out of rotation.
    draining: Arc<std::sync::atomic::AtomicBool>,
}

impl AppState {
    pub fn new(schema: SchemaService, auth: AuthService) -> Self {
        let graphql = crate::graphql::service(
            schema.clone(),
            auth.clone(),
            None,
            GraphqlOptions::default(),
        );
        let settings = Arc::new(crate::settings::Settings::new(schema.db()));
        let audit = schema.db().log();
        let changesets = changesets(
            &schema,
            &auth,
            Enforcer::new(schema.clone(), auth.clone()),
            &settings,
        );
        let jobs = Arc::new(crate::jobs::Jobs::new(
            auth.db().clone(),
            crate::jobs::JobSettings::default(),
            schema.node_id().to_string(),
            None,
        ));
        AppState {
            settings,
            reviews: Default::default(),
            changesets,
            audit,
            schema,
            auth,
            openapi: Arc::new(OpenApiCache::default()),
            graphql,
            soap: Arc::new(SoapService::default()),
            mcp: crate::mcp::default_options(),
            flex: None,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            omni: None,
            omni_worker: false,
            idempotency: crate::idempotency::Runtime::default(),
            budgets: crate::budget::Budgets::postgres(),
            role: crate::config::ServiceRole::All,
            events: None,
            metrics: Arc::new(crate::metrics::Metrics::default()),
            monitoring: Arc::default(),
            backups: None,
            jobs,
            closing: Arc::new(tokio::sync::watch::Sender::new(false)),
            trusted_proxies: Arc::from([]),
            draining: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Count agent budgets here.
    pub fn with_budgets(mut self, budgets: crate::budget::Budgets) -> Self {
        self.budgets = budgets;
        self
    }

    /// Publish change events through this connection.
    pub fn with_events(mut self, events: Option<Arc<crate::events::Events>>) -> Self {
        self.events = events;
        self
    }

    /// Believe these proxies about the client's address.
    pub fn with_trusted_proxies(mut self, proxies: &[ipnet::IpNet]) -> Self {
        self.trusted_proxies = proxies.into();
        self
    }

    /// Monitor this node with these options.
    pub fn with_monitoring(mut self, options: crate::monitor::MonitoringOptions) -> Self {
        self.monitoring = Arc::new(options);
        self
    }

    pub fn with_backups(mut self, options: Option<crate::backups::BackupOptions>) -> Self {
        self.backups = options.map(Arc::new);
        self
    }

    /// Serve as this role.
    pub fn with_role(mut self, role: crate::config::ServiceRole) -> Self {
        self.role = role;
        self
    }

    /// Mark the node as draining (see [`crate::Node::drain`]).
    pub fn start_draining(&self) {
        self.draining
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.closing.send_replace(true);
    }

    /// Run long jobs with these settings (and this NATS connection).
    pub fn with_jobs(mut self, jobs: Arc<crate::jobs::Jobs>) -> Self {
        self.jobs = jobs;
        self
    }

    pub fn is_draining(&self) -> bool {
        self.draining.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Serve flex collections from this flex database (REST, GraphQL and SOAP).
    pub fn with_flex(mut self, flex: Option<Arc<FlexRuntime>>) -> Self {
        self.flex = flex;
        // Change sets refuse flex collections; with the store known they say
        // so (`not_supported`) instead of `flex_unavailable`.
        self.changesets = changesets(
            &self.schema,
            &self.auth,
            Enforcer::new(self.schema.clone(), self.auth.clone())
                .with_flex(self.flex.as_ref().map(|f| f.store().clone())),
            &self.settings,
        );
        // The GraphQL backend has its own enforcer: rebuild it around the store.
        let options = self.graphql.options().clone();
        self.with_graphql(options)
    }

    /// Serve `/omni` from this engine.
    pub fn with_omni(mut self, omni: Option<contentera_omni::Omni>, worker: bool) -> Self {
        self.omni = omni;
        self.omni_worker = worker;
        self
    }

    /// Use these GraphQL options (limits, introspection, playground).
    pub fn with_graphql(mut self, options: GraphqlOptions) -> Self {
        self.graphql = crate::graphql::service(
            self.schema.clone(),
            self.auth.clone(),
            self.flex.as_ref().map(|f| f.store().clone()),
            options,
        );
        self
    }

    /// Abandon requests that take longer than this (zero: no limit).
    pub fn with_request_timeout(mut self, limit: std::time::Duration) -> Self {
        self.request_timeout = limit;
        self
    }

    /// Keep idempotency records with these settings; buffer keyed request
    /// bodies up to `body_limit`.
    pub fn with_idempotency(
        mut self,
        settings: contentera_connect::idempotency::Settings,
        body_limit: usize,
    ) -> Self {
        self.idempotency = crate::idempotency::Runtime {
            settings,
            body_limit,
        };
        self
    }

    /// Use these MCP options (enabled, anonymous access, limits).
    pub fn with_mcp(mut self, options: McpOptions) -> Self {
        self.mcp = Arc::new(options);
        self
    }

    /// Replace the SOAP adapter's configuration.
    pub fn with_soap(mut self, config: contentera_soap::SoapConfig) -> Self {
        self.soap = Arc::new(SoapService::new(config));
        self
    }
}
