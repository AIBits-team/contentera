//! Runs the tests against a service: with the feature `through-service`,
//! every database that a test opens is reached through one in the same
//! process. The tests themselves do not change.

use contentera_flex::FlexConfig;
use uuid::Uuid;

use super::{ServiceToken, client::Remote, server::Host};
use crate::{Database, FlexRuntime, PostgresConnector, SchemaService, Service};

impl Database {
    /// The same database behind a service of its own, with `flex` beside it.
    pub fn through_service(self, flex: Option<FlexConfig>) -> Self {
        if matches!(&self, Database::Here(on) if on.flex.is_some()) {
            return self;
        }
        let pool = self.pool().clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        listener.set_nonblocking(true).expect("a listener");
        let at = listener.local_addr().expect("an address");
        let token = ServiceToken::parse(&Uuid::new_v4().simple().to_string()).expect("a token");
        let service = Service {
            urls: vec![format!("http://{at}")],
            token: token.clone(),
            ca: None,
            agents: false,
        };
        let there = Remote::of_test(service, at, flex.is_some(), pool.clone());
        tokio::spawn(async move {
            if let Err(e) = serve(PostgresConnector::new(pool), flex, token, listener).await {
                eprintln!("the service of the test ended: {e}");
            }
        });
        Database::There(there)
    }
}

/// Hears no schema changes, to leave the few connections of a test alone: a
/// call says which schema it was made for.
async fn serve(
    db: PostgresConnector,
    flex: Option<FlexConfig>,
    token: ServiceToken,
    listener: std::net::TcpListener,
) -> contentera_core::Result<()> {
    db.migrate().await?;
    let mut schema = SchemaService::start(db.clone(), "service").await?;
    if let Some(cfg) = flex {
        let flex = FlexRuntime::connect(&cfg, &schema).await?;
        schema = schema.with_flex(flex);
    }
    let host = Host::new(schema, db, token)?;
    let listener = tokio::net::TcpListener::from_std(listener).expect("a listener");
    host.serve(listener, None, std::future::pending()).await
}
