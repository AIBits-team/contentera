//! The side that calls. It knows every copy of the service, asks each one
//! regularly how it is, and sends a call to the copies that answer in turn.

use std::{
    sync::{
        Arc, RwLock, Weak,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    time::Instant,
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{
    Code, Status, Streaming,
    transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Uri},
};

use super::{
    AGENTS, LARGEST, PROTOCOL, ServiceToken,
    proto::{HelloRequest, ListenRequest, Reply, Request, Signal, connect_client::ConnectClient},
};
use crate::wire::{self, Answer, Lost};

/// How often every copy is asked how it is.
const PROBE_EVERY: Duration = Duration::from_millis(500);
const PROBE_BOUND: Duration = Duration::from_secs(1);
/// After how many questions without an answer a copy counts as gone. What it
/// was asked to change may have happened then, and nobody will say.
const MISSES: u8 = 3;
/// After how many a call that is safe to repeat goes to another copy.
const MISSES_READ: u8 = 1;
/// How often the names are looked up again, to find new copies.
const LOOKUP_EVERY: Duration = Duration::from_secs(5);
/// How long a call waits for a copy that takes it.
const NO_COPY_BOUND: Duration = Duration::from_secs(3);
/// On how many copies a call is tried that is safe to repeat.
const TRIES: usize = 3;

/// Where Database Connect runs as a service of its own, and how to get in.
#[derive(Debug, Clone)]
pub struct Service {
    /// `http://host:port` or `https://host:port`. A name may stand for
    /// several copies.
    pub urls: Vec<String>,
    pub token: ServiceToken,
    /// The authority that signed the certificates, as PEM. `None`: one that
    /// the system trusts.
    pub ca: Option<String>,
    /// This node serves agents: see [`super::AGENTS`].
    pub agents: bool,
}

type Client = ConnectClient<Channel>;

#[derive(Clone)]
struct Copy {
    address: String,
    client: Client,
    /// It takes new calls.
    up: Arc<AtomicBool>,
    /// How many times in a row it did not answer.
    misses: Arc<watch::Sender<u8>>,
}

impl Copy {
    fn new(address: String, endpoint: Endpoint) -> Self {
        Copy {
            address,
            client: ConnectClient::new(endpoint.connect_lazy())
                .max_decoding_message_size(LARGEST)
                .max_encoding_message_size(LARGEST),
            up: Arc::default(),
            misses: Arc::new(watch::Sender::new(0)),
        }
    }

    fn learn(&self, answered: bool) {
        self.misses.send_if_modified(|misses| {
            let now = if answered {
                0
            } else {
                misses.saturating_add(1)
            };
            std::mem::replace(misses, now) != now
        });
    }
}

/// What `run` answers, unless the copy is silent for too long: one that hangs
/// keeps its connections, and nobody would hear of it for a long time.
async fn while_there<T>(
    misses: &mut watch::Receiver<u8>,
    too_many: u8,
    run: impl Future<Output = Result<T, Status>>,
) -> Result<T, Status> {
    tokio::select! {
        done = run => done,
        _ = misses.wait_for(|m| *m >= too_many) => {
            Err(Status::unavailable("it does not answer any more"))
        }
    }
}

struct Inner {
    service: Service,
    copies: RwLock<Vec<Copy>>,
    turn: AtomicUsize,
    flex: AtomicU8,
    /// Rings after every round of questions.
    asked: tokio::sync::Notify,
    #[cfg(feature = "through-service")]
    pub(super) pool: Option<sqlx::PgPool>,
}

const NO_FLEX: u8 = 0;
const FLEX_DOWN: u8 = 1;
const FLEX_UP: u8 = 2;

/// The way to the service. Cheap to clone.
#[derive(Clone)]
pub struct Remote(Arc<Inner>);

impl Remote {
    /// Wait until a copy answers, for at most `bound`.
    pub(crate) async fn dial(service: Service, bound: Duration) -> contentera_core::Result<Remote> {
        let config = |m: String| contentera_core::Error::Config(m);
        for url in &service.urls {
            endpoint(&service, url, None).map_err(config)?;
        }
        let remote = Remote(Arc::new(Inner::new(service)));
        let until = Instant::now() + bound;
        loop {
            remote.0.look_up().await;
            match remote.0.probe().await {
                Ok(()) => break,
                // Waiting does not repair these.
                Err(s) if matches!(s.code(), Code::Unauthenticated | Code::FailedPrecondition) => {
                    let m = format!("the database service refuses this node: {}", s.message());
                    return Err(config(m));
                }
                Err(s) if Instant::now() >= until => {
                    return Err(Lost::unavailable(s.message()).into());
                }
                Err(_) => tokio::time::sleep(PROBE_EVERY).await,
            }
        }
        tokio::spawn(watch(Arc::downgrade(&remote.0)));
        Ok(remote)
    }

    /// Whether flex collections can be reached; `None` without a database
    /// for them.
    pub(crate) fn flex_available(&self) -> Option<bool> {
        match self.0.flex.load(Ordering::Relaxed) {
            NO_FLEX => None,
            state => Some(state == FLEX_UP),
        }
    }

    /// Run a call. It is sent again only if it cannot have arrived.
    pub(crate) async fn call<A: Serialize, R: Answer>(&self, name: &'static str, args: &A) -> R {
        self.send(name, args, false).await
    }

    /// Run a call that only reads, on another copy when one goes away.
    pub(crate) async fn ask<A: Serialize, R: Answer>(&self, name: &'static str, args: &A) -> R {
        self.send(name, args, true).await
    }

    async fn send<A: Serialize, R: Answer>(
        &self,
        name: &'static str,
        args: &A,
        repeatable: bool,
    ) -> R {
        let body = match wire::write(args) {
            Ok(b) => b,
            Err(e) => return R::lost(Lost::broken(format!("{name}: {e}"))),
        };
        let mut tries = Tries::new(repeatable);
        let reply = loop {
            let mut copy = match self.0.pick(tries.until).await {
                Ok(c) => c,
                Err(why) => break Err(why),
            };
            let request = self.request(Request {
                name: name.into(),
                body: body.clone(),
            });
            let mut misses = copy.misses.subscribe();
            match while_there(&mut misses, tries.patience(), copy.client.call(request)).await {
                Ok(r) => break Ok(r.into_inner()),
                Err(s) => {
                    if let Err(why) = tries.failed(&copy, &s) {
                        break Err(why);
                    }
                }
            }
        };
        match reply {
            Ok(r) => answer(name, &r),
            Err(why) => R::lost(why),
        }
    }

    /// Open something that stays open on one copy. `T` is what the service
    /// says about it.
    pub(crate) async fn hold<A: Serialize, T, E>(
        &self,
        what: &'static str,
        args: &A,
    ) -> Result<(T, Box<Held>), E>
    where
        Result<T, E>: Answer,
        E: From<Lost>,
    {
        let body = wire::write(args).map_err(|e| Lost::broken(format!("{what}: {e}")))?;
        // Opening it a second time does no harm: the first ends by itself.
        let mut tries = Tries::new(true);
        let (reply, held) = loop {
            let mut copy = self.0.pick(tries.until).await?;
            let first = Request {
                name: what.into(),
                body: body.clone(),
            };
            match self.open(&mut copy, first, tries.patience()).await {
                Ok(opened) => break opened,
                Err(s) => tries.failed(&copy, &s)?,
            }
        };
        answer::<Result<T, E>>(what, &reply).map(|t| (t, Box::new(held)))
    }

    async fn open(
        &self,
        copy: &mut Copy,
        first: Request,
        patience: u8,
    ) -> Result<(Reply, Held), Status> {
        let (to, requests) = mpsc::channel(1);
        let _ = to.try_send(first);
        let stream = self.request(ReceiverStream::new(requests));
        let mut misses = copy.misses.subscribe();
        let client = &mut copy.client;
        let opening = async {
            let mut from = client.hold(stream).await?.into_inner();
            let reply = from.message().await?.ok_or_else(ended)?;
            Ok((reply, from))
        };
        let (reply, from) = while_there(&mut misses, patience, opening).await?;
        let open = true;
        Ok((
            reply,
            Held {
                to,
                from,
                misses,
                open,
            },
        ))
    }

    pub(crate) async fn listen(&self, channel: &str) -> Result<Heard, Lost> {
        let mut tries = Tries::new(true);
        loop {
            let mut copy = self.0.pick(tries.until).await?;
            let request = self.request(ListenRequest {
                channel: channel.to_string(),
            });
            let mut misses = copy.misses.subscribe();
            match while_there(&mut misses, tries.patience(), copy.client.listen(request)).await {
                Ok(r) => {
                    let from = r.into_inner();
                    return Ok(Heard { from, misses });
                }
                Err(s) => tries.failed(&copy, &s)?,
            }
        }
    }

    fn request<T>(&self, message: T) -> tonic::Request<T> {
        let mut r = tonic::Request::new(message);
        let service = &self.0.service;
        let meta = r.metadata_mut();
        meta.insert("authorization", service.token.0.clone());
        if service.agents {
            meta.insert(AGENTS, tonic::metadata::MetadataValue::from_static("1"));
        }
        r
    }
}

/// How often one call may still be sent.
struct Tries {
    until: Instant,
    left: usize,
    repeatable: bool,
}

impl Tries {
    fn new(repeatable: bool) -> Self {
        Tries {
            until: Instant::now() + NO_COPY_BOUND,
            left: TRIES,
            repeatable,
        }
    }

    /// How many misses of the copy to wait for. The last try is patient: maybe
    /// all copies are only slow.
    fn patience(&self) -> u8 {
        if self.repeatable && self.left > 1 {
            MISSES_READ
        } else {
            MISSES
        }
    }

    /// An error ends it; otherwise another copy may be tried.
    fn failed(&mut self, copy: &Copy, s: &Status) -> Result<(), Lost> {
        self.left -= 1;
        match s.code() {
            // The last one: the copy closed the connection because of too many
            // calls that were given up.
            Code::Unavailable
            | Code::Cancelled
            | Code::Unknown
            | Code::Internal
            | Code::ResourceExhausted => {
                copy.up.store(false, Ordering::Relaxed);
                if self.left > 0 && (self.repeatable || never_sent(s)) {
                    return Ok(());
                }
                Err(Lost::unavailable(format!(
                    "{}: {}",
                    copy.address,
                    s.message()
                )))
            }
            code => Err(Lost::broken(format!("{code:?}: {}", s.message()))),
        }
    }
}

fn answer<R: Answer>(name: &str, reply: &Reply) -> R {
    wire::read(&reply.body).unwrap_or_else(|e| R::lost(Lost::broken(format!("{name}: {e}"))))
}

fn ended() -> Status {
    Status::unavailable("the stream ended")
}

/// There was no connection to send it on.
fn never_sent(s: &Status) -> bool {
    let mut cause = std::error::Error::source(s);
    while let Some(e) = cause {
        if e.is::<tonic::ConnectError>() {
            return true;
        }
        cause = e.source();
    }
    false
}

/// `at`: an address the name in `url` was found to have.
fn endpoint(
    service: &Service,
    url: &str,
    at: Option<std::net::SocketAddr>,
) -> Result<(Endpoint, String), String> {
    let wrong = || format!("'{url}' is not an address such as http://connect:50051");
    let uri: Uri = url.trim_end_matches('/').parse().map_err(|_| wrong())?;
    let (Some(scheme), Some(host)) = (uri.scheme_str(), uri.host()) else {
        return Err(wrong());
    };
    let tls = match scheme {
        "http" => false,
        "https" => true,
        _ => return Err(wrong()),
    };
    let port = uri.port_u16().unwrap_or(50051);
    let place = at.map_or_else(|| format!("{host}:{port}"), |a| a.to_string());
    let mut endpoint = Endpoint::from_shared(format!("{scheme}://{place}"))
        .map_err(|_| wrong())?
        .connect_timeout(Duration::from_secs(2))
        .http2_adaptive_window(true)
        .http2_keep_alive_interval(Duration::from_secs(10))
        .keep_alive_timeout(Duration::from_secs(5))
        .keep_alive_while_idle(true);
    if tls {
        let name = host.trim_start_matches('[').trim_end_matches(']');
        let config = ClientTlsConfig::new().domain_name(name);
        let config = match &service.ca {
            Some(pem) => config.ca_certificate(Certificate::from_pem(pem)),
            None => config.with_native_roots(),
        };
        endpoint = endpoint
            .tls_config(config)
            .map_err(|e| format!("'{url}': {e}"))?;
    }
    Ok((endpoint, place))
}

async fn watch(inner: Weak<Inner>) {
    let mut looked_up = Instant::now();
    loop {
        {
            let Some(inner) = inner.upgrade() else { return };
            if looked_up.elapsed() >= LOOKUP_EVERY {
                inner.look_up().await;
                looked_up = Instant::now();
            }
            let _ = inner.probe().await;
        }
        tokio::time::sleep(PROBE_EVERY).await;
    }
}

impl Inner {
    fn new(service: Service) -> Self {
        Inner {
            service,
            copies: RwLock::default(),
            turn: AtomicUsize::new(0),
            flex: AtomicU8::new(NO_FLEX),
            asked: tokio::sync::Notify::new(),
            #[cfg(feature = "through-service")]
            pool: None,
        }
    }

    fn copies(&self) -> Vec<Copy> {
        self.copies
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Find the copies behind the names. A name that is not found now keeps
    /// the copies it had.
    async fn look_up(&self) {
        let old = self.copies();
        let mut now: Vec<Copy> = Vec::new();
        for url in &self.service.urls {
            let Ok((_, place)) = endpoint(&self.service, url, None) else {
                continue;
            };
            let Ok(found) = tokio::net::lookup_host(&place).await else {
                return;
            };
            for at in found {
                let address = at.to_string();
                if now.iter().any(|c| c.address == address) {
                    continue;
                }
                if let Some(known) = old.iter().find(|c| c.address == address) {
                    now.push(known.clone());
                    continue;
                }
                let Ok((endpoint, _)) = endpoint(&self.service, url, Some(at)) else {
                    continue;
                };
                now.push(Copy::new(address, endpoint));
            }
        }
        *self.copies.write().unwrap_or_else(|p| p.into_inner()) = now;
    }

    /// Ask every copy how it is. An error only when none takes work.
    async fn probe(&self) -> Result<(), Status> {
        let asked = self.copies().into_iter().map(|mut copy| async move {
            let mut request = tonic::Request::new(HelloRequest {});
            let token = self.service.token.0.clone();
            request.metadata_mut().insert("authorization", token);
            let hello = match tokio::time::timeout(PROBE_BOUND, copy.client.hello(request)).await {
                Ok(Ok(h)) => Ok(h.into_inner()),
                Ok(Err(s)) => Err(s),
                Err(_) => Err(Status::unavailable(format!("{} is silent", copy.address))),
            };
            copy.learn(hello.is_ok());
            let hello = hello.and_then(|h| {
                if h.protocol != PROTOCOL {
                    Err(Status::failed_precondition(format!(
                        "it speaks protocol {} and this node {PROTOCOL}; update both",
                        h.protocol
                    )))
                } else if h.draining {
                    Err(Status::unavailable(format!("{} is stopping", copy.address)))
                } else {
                    Ok(h)
                }
            });
            let was = copy.up.swap(hello.is_ok(), Ordering::Relaxed);
            match &hello {
                Ok(_) if !was => tracing::info!(copy = %copy.address, "database service found"),
                Err(e) if was => {
                    tracing::warn!(copy = %copy.address, error = e.message(), "database service lost")
                }
                _ => {}
            }
            hello
        });
        let mut last = Status::unavailable("no address of the database service was found");
        let mut up = false;
        for hello in futures_util::future::join_all(asked).await {
            match hello {
                Ok(h) => {
                    up = true;
                    let flex = match h.flex_available {
                        None => NO_FLEX,
                        Some(false) => FLEX_DOWN,
                        Some(true) => FLEX_UP,
                    };
                    self.flex.store(flex, Ordering::Relaxed);
                }
                Err(s) => last = s,
            }
        }
        self.asked.notify_waiters();
        if up { Ok(()) } else { Err(last) }
    }

    /// The next copy that answers; waits for one until `until`.
    async fn pick(&self, until: Instant) -> Result<Copy, Lost> {
        loop {
            let asked = self.asked.notified();
            let mut copies = self.copies();
            copies.retain(|c| c.up.load(Ordering::Relaxed));
            if !copies.is_empty() {
                let turn = self.turn.fetch_add(1, Ordering::Relaxed);
                return Ok(copies.swap_remove(turn % copies.len()));
            }
            if tokio::time::timeout_at(until, asked).await.is_err() {
                return Err(Lost::unavailable("no copy of it answers"));
            }
        }
    }
}

#[cfg(feature = "through-service")]
impl Remote {
    /// The service of a test, which is up as soon as it is asked for.
    pub(super) fn of_test(
        service: Service,
        at: std::net::SocketAddr,
        flex: bool,
        pool: sqlx::PgPool,
    ) -> Self {
        let mut inner = Inner::new(service);
        let (endpoint, address) = endpoint(&inner.service, &inner.service.urls[0], Some(at))
            .expect("the address of a test");
        let copy = Copy::new(address, endpoint);
        copy.up.store(true, Ordering::Relaxed);
        inner.copies = RwLock::new(vec![copy]);
        inner.flex = AtomicU8::new(if flex { FLEX_DOWN } else { NO_FLEX });
        inner.pool = Some(pool);
        let inner = Arc::new(inner);
        tokio::spawn(watch(Arc::downgrade(&inner)));
        Remote(inner)
    }

    pub(crate) fn pool(&self) -> &sqlx::PgPool {
        self.0.pool.as_ref().expect("the service of a test")
    }
}

/// The signals of one copy.
pub(crate) struct Heard {
    from: Streaming<Signal>,
    misses: watch::Receiver<u8>,
}

impl Heard {
    /// `None`: the copy went away.
    pub async fn next(&mut self) -> Option<Signal> {
        while_there(&mut self.misses, MISSES, self.from.message())
            .await
            .ok()?
    }
}

/// Something that is open on one copy of the service, such as a transaction.
/// Dropping it ends it there.
pub struct Held {
    to: mpsc::Sender<Request>,
    from: Streaming<Reply>,
    misses: watch::Receiver<u8>,
    /// False while a call runs, so that it stays false when the caller stops
    /// waiting: the next answer would be the wrong one.
    open: bool,
}

impl Held {
    pub(crate) async fn call<A: Serialize, R: Answer>(
        &mut self,
        name: &'static str,
        args: &A,
    ) -> R {
        if !std::mem::replace(&mut self.open, false) {
            return R::lost(Lost::unavailable("the connection was lost"));
        }
        let request = match wire::write(args) {
            Ok(body) => Request {
                name: name.into(),
                body,
            },
            Err(e) => return R::lost(Lost::broken(format!("{name}: {e}"))),
        };
        if self.to.send(request).await.is_err() {
            return R::lost(Lost::unavailable("the connection was lost"));
        }
        match while_there(&mut self.misses, MISSES, self.from.message()).await {
            Ok(Some(reply)) => {
                self.open = true;
                answer(name, &reply)
            }
            Ok(None) => R::lost(Lost::unavailable("the connection was lost")),
            Err(s) if s.code() == Code::Unavailable => R::lost(Lost::unavailable(s.message())),
            Err(s) => R::lost(Lost::broken(format!("{name}: {}", s.message()))),
        }
    }
}
