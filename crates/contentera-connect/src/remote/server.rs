//! The side that has the databases.

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::Duration,
};

use contentera_core::Error;
use contentera_query::QueryError;
use contentera_schema::{ApplyOptions, Change, SchemaSnapshot};
use subtle::ConstantTimeEq;
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{
    Request, Response, Status, Streaming,
    transport::{Identity, Server, ServerTlsConfig, server::TcpIncoming},
};
use uuid::Uuid;

use super::{
    AGENTS, LARGEST, PROTOCOL, ServiceToken,
    proto::{
        self, HelloReply, HelloRequest, ListenRequest, Reply, Signal,
        connect_server::{Connect, ConnectServer},
    },
};
use crate::{
    Connector, Database, Duty, PostgresConnector, ReadRequest, SavePackage, SchemaNote,
    SchemaService,
    lead::OpenLead,
    monitoring::OpenPass,
    outbox::OpenBatch,
    session::OpenSession,
    signals::SharedSignals,
    wire::{self, Entry, Handler, Refused},
};

/// How long something may stay open without a call. What it holds is locked
/// for everybody else.
const IDLE_BOUND: Duration = Duration::from_secs(60);
/// How long a copy that stops still takes calls. The callers ask every half
/// second whether it does.
const NOTICE: Duration = Duration::from_millis(1500);
/// How many given-up calls may wait to be cleared away. Beyond it the whole
/// connection is closed, with the calls of everybody on it. The usual limit,
/// 20, is against strangers; here only nodes with the token get in, and a node
/// gives up many calls at once when its clients do.
const GIVEN_UP: usize = 10_000;

/// The calls on `T` by their names.
type Table<T> = HashMap<&'static str, Handler<T>>;

fn table<T>(parts: &[&[Entry<T>]]) -> Table<T> {
    let mut all = HashMap::new();
    for (name, run) in parts.iter().flat_map(|p| p.iter()) {
        assert!(all.insert(*name, *run).is_none(), "two calls named {name}");
    }
    all
}

static DATABASE: LazyLock<Table<PostgresConnector>> = LazyLock::new(|| {
    use crate::{
        accounts::{agents, roles, tokens, users},
        backup::records,
        omni::{self, channels, clicks, numbers, posts, queue, readings},
        *,
    };
    table(&[
        agents::DATABASE,
        ai::DATABASE,
        change_sets::DATABASE,
        channels::DATABASE,
        clicks::DATABASE,
        config::DATABASE,
        idempotency::DATABASE,
        jobs::DATABASE,
        log::DATABASE,
        monitoring::DATABASE,
        numbers::DATABASE,
        omni::DATABASE,
        outbox::DATABASE,
        posts::DATABASE,
        queue::DATABASE,
        readings::DATABASE,
        records::DATABASE,
        roles::DATABASE,
        schema::DATABASE,
        tokens::DATABASE,
        users::DATABASE,
    ])
});

static SESSION: LazyLock<Table<OpenSession>> = LazyLock::new(|| {
    use crate::{
        accounts::{roles, tokens, users},
        backup::records,
        omni::{self, channels, clicks, posts, queue, readings},
        *,
    };
    table(&[
        ai::SESSION,
        change_sets::SESSION,
        channels::SESSION,
        clicks::SESSION,
        config::SESSION,
        monitoring::SESSION,
        omni::SESSION,
        posts::SESSION,
        queue::SESSION,
        readings::SESSION,
        records::SESSION,
        roles::SESSION,
        session::SESSION,
        tokens::SESSION,
        users::SESSION,
    ])
});

static PASS: LazyLock<Table<OpenPass>> =
    LazyLock::new(|| table(&[crate::monitoring::MONITORINGPASS]));

/// The databases, as a service for the other nodes.
pub struct Host {
    db: PostgresConnector,
    /// For nodes that serve agents, whose statements have a time limit.
    agents: PostgresConnector,
    schema: SchemaService,
    signals: SharedSignals,
    token: ServiceToken,
    draining: watch::Sender<bool>,
}

/// A certificate and its key, as PEM.
pub struct Certificate {
    pub chain: String,
    pub key: String,
}

impl Host {
    /// Serve the databases of `schema`, which this process has open itself.
    /// `agents`: the same main database with the limits for agents.
    pub fn new(
        schema: SchemaService,
        agents: PostgresConnector,
        token: ServiceToken,
    ) -> contentera_core::Result<Arc<Host>> {
        let Database::Here(db) = schema.db() else {
            let m = "a database service needs a database of its own (DATABASE_URL)";
            return Err(Error::Config(m.into()));
        };
        Ok(Arc::new(Host {
            agents: agents.with_flex(db.flex.clone()),
            db,
            schema,
            signals: SharedSignals::default(),
            token,
            draining: watch::Sender::new(false),
        }))
    }

    /// Tell the callers to go to another copy. What runs goes on, but duties
    /// and signals are given up.
    pub fn drain(&self) {
        self.draining.send_replace(true);
    }

    /// Serve until `stop`. Then send the callers away, and finish what runs.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        certificate: Option<Certificate>,
        stop: impl Future<Output = ()>,
    ) -> contentera_core::Result<()> {
        let (host, token) = (self.clone(), self.token.clone());
        let failed = |e: tonic::transport::Error| {
            Error::Config(format!("the database service cannot run: {e:?}"))
        };
        let mut server = Server::builder()
            .http2_adaptive_window(Some(true))
            .http2_max_pending_accept_reset_streams(Some(GIVEN_UP))
            .http2_max_local_error_reset_streams(Some(GIVEN_UP))
            .http2_keepalive_interval(Some(Duration::from_secs(10)))
            .http2_keepalive_timeout(Some(Duration::from_secs(5)));
        if let Some(c) = certificate {
            let identity = Identity::from_pem(c.chain, c.key);
            server = server
                .tls_config(ServerTlsConfig::new().identity(identity))
                .map_err(failed)?;
        }
        let service = ConnectServer::from_arc(self)
            .max_decoding_message_size(LARGEST)
            .max_encoding_message_size(LARGEST);
        let check = move |r: Request<()>| {
            let sent = r.metadata().get("authorization");
            if sent.is_some_and(|v| bool::from(v.as_bytes().ct_eq(token.0.as_bytes()))) {
                Ok(r)
            } else {
                Err(Status::unauthenticated("wrong service token"))
            }
        };
        server
            .add_service(tonic::service::interceptor::InterceptedService::new(
                service, check,
            ))
            .serve_with_incoming_shutdown(
                TcpIncoming::from(listener).with_nodelay(Some(true)),
                async {
                    stop.await;
                    host.drain();
                    // Every caller has asked by then.
                    tokio::time::sleep(NOTICE).await;
                },
            )
            .await
            .map_err(failed)
    }

    /// The schema a request was made for, or a newer one.
    async fn schema(&self, version: i64) -> Result<Arc<SchemaSnapshot>, QueryError> {
        let now = self.schema.snapshot();
        if now.version >= version {
            return Ok(now);
        }
        if let Err(e) = self.schema.refresh_if_stale().await {
            return Err(QueryError::Unavailable(format!(
                "the schema could not be read: {e}"
            )));
        }
        Ok(self.schema.snapshot())
    }

    fn db<T>(&self, r: &Request<T>) -> PostgresConnector {
        if r.metadata().contains_key(AGENTS) {
            self.agents.clone()
        } else {
            self.db.clone()
        }
    }

    async fn run(
        &self,
        db: PostgresConnector,
        name: &str,
        body: &[u8],
    ) -> Result<Vec<u8>, Refused> {
        match name {
            "health" => wire::write(&db.health().await),
            "read" => {
                let (version, request): (i64, ReadRequest) = wire::read(body)?;
                wire::write(&match self.schema(version).await {
                    Ok(schema) => db.read(&schema, request).await,
                    Err(e) => Err(e),
                })
            }
            "save" => {
                let (version, package): (i64, SavePackage) = wire::read(body)?;
                wire::write(&match self.schema(version).await {
                    Ok(schema) => db.save(&schema, package).await,
                    Err(e) => Err(e.into()),
                })
            }
            "repair" => {
                let (version,): (i64,) = wire::read(body)?;
                wire::write(&match self.schema(version).await {
                    Ok(schema) => db.repair(&schema).await,
                    Err(e) => Err(e),
                })
            }
            "pending" => {
                let (collection, ids): (String, Vec<Uuid>) = wire::read(body)?;
                wire::write(&db.pending(&collection, &ids).await)
            }
            "apply" => {
                let (change, opts, note): (Change, ApplyOptions, Option<SchemaNote>) =
                    wire::read(body)?;
                wire::write(&self.schema.run(change, opts, note.as_ref()).await)
            }
            _ => {
                let run = DATABASE.get(name).ok_or(Refused::Unknown)?;
                run(&mut Some(db), body).await
            }
        }
    }
}

fn status(name: &str, r: Refused) -> Status {
    let text = format!("{name}: {r}");
    match r {
        Refused::Unknown => Status::unimplemented(text),
        Refused::Unreadable(_) => Status::invalid_argument(text),
        Refused::Ended => Status::failed_precondition(text),
    }
}

fn reply(name: &str, answer: Result<Vec<u8>, Refused>) -> Result<Reply, Status> {
    let body = answer.map_err(|e| status(name, e))?;
    Ok(Reply { body })
}

/// Something that is open for one caller.
enum Kept {
    // Boxed: it is much larger than the others.
    Session(Box<Option<OpenSession>>),
    Pass(Option<OpenPass>),
    Batch(Option<OpenBatch>),
    Lead(OpenLead),
}

/// The answer when there is nothing to open.
type Opened = (Result<Vec<u8>, Refused>, Option<Kept>);

impl Kept {
    async fn open(db: &PostgresConnector, what: &str, body: &[u8]) -> Result<Opened, Refused> {
        Ok(match what {
            "session" => match db.open_session().await {
                Ok(s) => (
                    wire::write(&Ok::<_, QueryError>(())),
                    Some(Kept::Session(Box::new(Some(s)))),
                ),
                Err(e) => (wire::write(&Err::<(), _>(e)), None),
            },
            "monitoring_pass" => {
                let got = db.open_monitoring_pass().await;
                let mine = got.as_ref().map(Option::is_some);
                let answer = wire::write(&mine);
                (answer, got.ok().flatten().map(|p| Kept::Pass(Some(p))))
            }
            "waiting_events" => {
                let (limit,): (i64,) = wire::read(body)?;
                let got = db.open_waiting_events(limit).await;
                let answer = wire::write(&got.as_ref().map(|b| &b.events));
                (answer, got.ok().map(|b| Kept::Batch(Some(b))))
            }
            "try_lead" => {
                let (duty,): (Duty,) = wire::read(body)?;
                let got = db.open_lead(duty).await;
                let answer = wire::write(&got.as_ref().map(Option::is_some));
                (answer, got.ok().flatten().map(Kept::Lead))
            }
            _ => return Err(Refused::Unknown),
        })
    }

    async fn run(
        &mut self,
        schema: &SchemaService,
        name: &str,
        body: &[u8],
    ) -> Result<Vec<u8>, Refused> {
        match self {
            Kept::Session(s) if name == "change_schema" => {
                let (change, opts): (Change, ApplyOptions) = wire::read(body)?;
                let s = (**s).as_mut().ok_or(Refused::Ended)?;
                wire::write(&s.change_schema(schema, &change, opts).await)
            }
            Kept::Session(s) => SESSION.get(name).ok_or(Refused::Unknown)?(s, body).await,
            Kept::Pass(p) => PASS.get(name).ok_or(Refused::Unknown)?(p, body).await,
            Kept::Batch(b) if name == "published" => {
                wire::write(&b.take().ok_or(Refused::Ended)?.published().await)
            }
            Kept::Lead(l) if name == "still_held" => {
                wire::write(&Ok::<_, QueryError>(l.still_held().await))
            }
            _ => Err(Refused::Unknown),
        }
    }
}

#[tonic::async_trait]
impl Connect for Host {
    async fn hello(&self, _: Request<HelloRequest>) -> Result<Response<HelloReply>, Status> {
        Ok(Response::new(HelloReply {
            protocol: PROTOCOL,
            draining: *self.draining.borrow(),
            flex_available: self.db.flex.as_ref().map(|f| f.is_available()),
        }))
    }

    async fn call(&self, r: Request<proto::Request>) -> Result<Response<Reply>, Status> {
        let db = self.db(&r);
        let r = r.into_inner();
        let answer = self.run(db, &r.name, &r.body).await;
        Ok(Response::new(reply(&r.name, answer)?))
    }

    type HoldStream = ReceiverStream<Result<Reply, Status>>;

    async fn hold(
        &self,
        r: Request<Streaming<proto::Request>>,
    ) -> Result<Response<Self::HoldStream>, Status> {
        let (db, schema) = (self.db(&r), self.schema.clone());
        let mut calls = r.into_inner();
        let mut draining = self.draining.subscribe();
        let (to, answers) = mpsc::channel(1);
        tokio::spawn(async move {
            let Ok(Some(first)) = calls.message().await else {
                return;
            };
            let (answer, kept) = Kept::open(&db, &first.name, &first.body)
                .await
                .unwrap_or_else(|e| (Err(e), None));
            if to.send(reply(&first.name, answer)).await.is_err() {
                return;
            }
            let Some(mut kept) = kept else { return };
            loop {
                let next = async {
                    if let Kept::Lead(_) = kept {
                        // Another copy takes the duty over.
                        return tokio::select! {
                            call = calls.message() => Ok(call),
                            _ = draining.wait_for(|on| *on) => Ok(Ok(None)),
                        };
                    }
                    tokio::time::timeout(IDLE_BOUND, calls.message()).await
                };
                let call = match next.await {
                    Ok(Ok(Some(call))) => call,
                    // The caller let go of it, or is gone.
                    Ok(_) => return,
                    Err(_) => {
                        tracing::warn!("a transaction without a call was undone");
                        let late = Status::deadline_exceeded("no call came for too long");
                        let _ = to.send(Err(late)).await;
                        return;
                    }
                };
                // Without a caller nothing is worth finishing: what a dropped
                // transaction did is undone.
                let answer = tokio::select! {
                    answer = kept.run(&schema, &call.name, &call.body) => answer,
                    () = to.closed() => return,
                };
                if to.send(reply(&call.name, answer)).await.is_err() {
                    return;
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(answers)))
    }

    type ListenStream = ReceiverStream<Result<Signal, Status>>;

    async fn listen(
        &self,
        r: Request<ListenRequest>,
    ) -> Result<Response<Self::ListenStream>, Status> {
        let channel = r.into_inner().channel;
        let mut signals = self
            .signals
            .subscribe(&self.db)
            .await
            .map_err(|e| Status::unavailable(e.to_string()))?;
        let (to, answers) = mpsc::channel(16);
        let mut draining = self.draining.subscribe();
        tokio::spawn(async move {
            loop {
                let heard = tokio::select! {
                    heard = signals.hear(&channel) => heard,
                    () = to.closed() => return,
                    _ = draining.wait_for(|on| *on) => return,
                };
                let signal = heard
                    .map(|text| Signal { text })
                    .map_err(|()| Status::unavailable("the database went away"));
                let last = signal.is_err();
                if to.send(signal).await.is_err() || last {
                    return;
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(answers)))
    }
}
