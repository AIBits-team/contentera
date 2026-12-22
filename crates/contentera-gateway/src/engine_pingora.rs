//! The proxy engine: Pingora. It owns the sockets and moves the bytes, and
//! asks the core ([`Gateway`]) at every step: whether the gateway answers
//! itself, which node gets an attempt, whether a failed attempt is repeated,
//! and what a response says about its node.
//!
//! Bodies are streamed in both directions as they come (Server-Sent Events of
//! `/change-sets/events`, MCP Streamable HTTP), and there is no read timeout
//! on the upstream side: every node bounds its own requests (ADR-016), and a
//! stream may stay quiet for long. An attempt counts as in flight until the
//! response is complete, so an open stream keeps counting for the balancer.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use pingora_core::{
    prelude::HttpPeer,
    server::{
        RunArgs, Server, ShutdownSignal, ShutdownSignalWatch, ShutdownWatch,
        configuration::ServerConf,
    },
    services::background::{BackgroundService, background_service},
};
use pingora_error::{Error, ErrorSource, ErrorType, Result};
use pingora_http::{RequestHeader, ResponseHeader};
use pingora_proxy::{FailToProxy, ProxyHttp, Session, http_proxy_service};

use crate::{
    Attempt, Failure, Gateway, InFlight, LocalResponse, RequestInfo, gateway::UPSTREAM_HEADER,
    health,
};

/// Per request state.
#[derive(Default)]
pub struct Ctx {
    req: Option<RequestInfo>,
    /// Names of the nodes tried so far.
    tried: Vec<String>,
    attempts: u32,
    current: Option<InFlight>,
    /// The answer when no node could take the request.
    refused: Option<LocalResponse>,
    /// A response came back from a node: nothing is retried after that.
    responded: bool,
}

pub struct PingoraGateway {
    gw: Arc<Gateway>,
}

impl PingoraGateway {
    pub fn new(gw: Arc<Gateway>) -> Self {
        PingoraGateway { gw }
    }
}

async fn write_local(session: &mut Session, r: &LocalResponse) -> Result<()> {
    let mut h = ResponseHeader::build(r.status, Some(4))?;
    h.insert_header("content-type", r.content_type)?;
    h.insert_header("content-length", r.body.len().to_string())?;
    h.insert_header("cache-control", "no-store")?;
    if let Some(s) = r.retry_after {
        h.insert_header("retry-after", s.to_string())?;
    }
    let head_only = session.req_header().method == http::Method::HEAD;
    session
        .write_response_header(Box::new(h), head_only)
        .await?;
    if !head_only {
        session
            .write_response_body(Some(Bytes::from(r.body.clone())), true)
            .await?;
    }
    Ok(())
}

fn request_info(req: &RequestHeader) -> RequestInfo {
    RequestInfo::new(req.method.clone(), req.uri.path(), &req.headers)
}

#[async_trait]
impl ProxyHttp for PingoraGateway {
    type CTX = Ctx;

    fn new_ctx(&self) -> Ctx {
        Ctx::default()
    }

    async fn request_filter(&self, session: &mut Session, _ctx: &mut Ctx) -> Result<bool> {
        let req = session.req_header();
        match self.gw.local(&req.method, req.uri.path()) {
            Some(r) => {
                write_local(session, &r).await?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    async fn upstream_peer(&self, session: &mut Session, ctx: &mut Ctx) -> Result<Box<HttpPeer>> {
        // a previous attempt failed (and is being retried): it is over
        drop(ctx.current.take());
        let req = ctx
            .req
            .get_or_insert_with(|| request_info(session.req_header()));
        match self.gw.select(req, &ctx.tried) {
            Ok(sel) => {
                ctx.tried.push(sel.upstream.name.clone());
                ctx.attempts += 1;
                ctx.current = Some(self.gw.start(&sel));
                let mut peer = HttpPeer::new(sel.addr, false, String::new());
                peer.options.connection_timeout = Some(self.gw.config().connect_timeout);
                peer.options.total_connection_timeout = Some(self.gw.config().connect_timeout);
                peer.options.read_timeout = None;
                peer.options.idle_timeout = Some(Duration::from_secs(60));
                Ok(Box::new(peer))
            }
            Err(local) => {
                let status = local.status;
                ctx.refused = Some(local);
                Error::e_explain(
                    ErrorType::HTTPStatus(status),
                    "no node is ready for this route",
                )
            }
        }
    }

    async fn upstream_request_filter(
        &self,
        session: &mut Session,
        upstream_request: &mut RequestHeader,
        _ctx: &mut Ctx,
    ) -> Result<()> {
        if let Some(addr) = session
            .client_addr()
            .and_then(|a| a.as_inet())
            .map(|a| a.ip().to_string())
        {
            // Every line counts: a proxy in front may have added its own
            // instead of appending to the client's.
            let xff = upstream_request
                .headers
                .get_all("x-forwarded-for")
                .iter()
                .filter_map(|v| v.to_str().ok())
                .chain([addr.as_str()])
                .collect::<Vec<_>>()
                .join(", ");
            upstream_request.insert_header("x-forwarded-for", xff)?;
        }
        Ok(())
    }

    async fn upstream_response_filter(
        &self,
        _session: &mut Session,
        upstream_response: &mut ResponseHeader,
        ctx: &mut Ctx,
    ) -> Result<()> {
        ctx.responded = true;
        if let Some(cur) = &ctx.current {
            self.gw
                .observe_response(cur.upstream(), &upstream_response.headers);
        }
        Ok(())
    }

    async fn response_filter(
        &self,
        _session: &mut Session,
        upstream_response: &mut ResponseHeader,
        ctx: &mut Ctx,
    ) -> Result<()> {
        if self.gw.config().expose_upstream
            && let Some(cur) = &ctx.current
        {
            upstream_response.insert_header(UPSTREAM_HEADER, cur.upstream().name.as_str())?;
        }
        Ok(())
    }

    fn fail_to_connect(
        &self,
        _session: &mut Session,
        _peer: &HttpPeer,
        ctx: &mut Ctx,
        mut e: Box<Error>,
    ) -> Box<Error> {
        if let Some(cur) = &ctx.current {
            self.gw.connect_failed(cur.upstream(), &e.to_string());
        }
        let retry = ctx.req.as_ref().is_some_and(|req| {
            self.gw.should_retry(
                req,
                Failure::Connect,
                Attempt {
                    made: ctx.attempts,
                    response_started: false,
                    body_replayable: true,
                },
            )
        });
        e.set_retry(retry);
        e
    }

    fn error_while_proxy(
        &self,
        peer: &HttpPeer,
        session: &mut Session,
        e: Box<Error>,
        ctx: &mut Ctx,
        _client_reused: bool,
    ) -> Box<Error> {
        let mut e = e.more_context(format!("upstream {peer}"));
        let upstream_failed = *e.esource() == ErrorSource::Upstream;
        let retry = upstream_failed
            && ctx.req.as_ref().is_some_and(|req| {
                self.gw.should_retry(
                    req,
                    Failure::AfterSend,
                    Attempt {
                        made: ctx.attempts,
                        response_started: ctx.responded,
                        body_replayable: !session.as_ref().retry_buffer_truncated(),
                    },
                )
            });
        e.set_retry(retry);
        e
    }

    async fn fail_to_proxy(&self, session: &mut Session, e: &Error, ctx: &mut Ctx) -> FailToProxy {
        let answer = match ctx.refused.take() {
            Some(r) => Some(r),
            None => match e.esource() {
                ErrorSource::Downstream => None,
                _ if matches!(
                    e.etype(),
                    ErrorType::ConnectTimedout | ErrorType::ReadTimedout
                ) =>
                {
                    Some(LocalResponse::error(
                        504,
                        "upstream_timeout",
                        "the node did not answer in time; if this was a write its outcome is unknown",
                    ))
                }
                _ => Some(LocalResponse::error(
                    502,
                    "bad_gateway",
                    "the connection to the node failed; if this was a write its outcome is unknown",
                )),
            },
        };
        let mut code = 0;
        // nothing can be written once the response began
        if let Some(r) = answer
            && session.response_written().is_none()
        {
            code = r.status;
            if let Err(err) = write_local(session, &r).await {
                tracing::debug!(error = %err, "could not send the error response");
            }
        }
        FailToProxy {
            error_code: code,
            can_reuse_downstream: false,
        }
    }

    async fn logging(&self, session: &mut Session, e: Option<&Error>, ctx: &mut Ctx) {
        let status = session.response_written().map(|r| r.status.as_u16());
        if let Some(cur) = ctx.current.take() {
            let got = if ctx.responded { status } else { None };
            self.gw.record(cur.upstream(), got);
            if let Some(e) = e {
                tracing::debug!(upstream = %cur.upstream().name, error = %e, "request ended with an error");
            }
            cur.finish(got);
        }
    }
}

/// The health poller as a Pingora background service.
struct Poller {
    gw: Arc<Gateway>,
}

#[async_trait]
impl BackgroundService for Poller {
    async fn start(&self, mut shutdown: ShutdownWatch) {
        let cfg = self.gw.config();
        let poll =
            health::poll_forever(self.gw.upstreams(), cfg.health.interval, cfg.health.timeout);
        tokio::select! {
            _ = poll => {}
            _ = shutdown.changed() => {}
        }
    }
}

/// SIGTERM drains: the gateway's `/ready` answers `503 draining` at once (so
/// the load balancer in front stops sending), requests in flight and open
/// streams get up to the grace to finish, then the listeners close and the
/// process exits. SIGINT stops at once. (Pingora's own SIGTERM handling
/// sleeps for a fixed grace period whatever is in flight.)
struct DrainOnTerm {
    gw: Arc<Gateway>,
    grace: Duration,
}

#[async_trait]
impl ShutdownSignalWatch for DrainOnTerm {
    async fn recv(&self) -> ShutdownSignal {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut int)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
        ) else {
            tracing::error!("cannot install the signal handlers");
            return std::future::pending().await;
        };
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => return ShutdownSignal::FastShutdown,
        }
        self.gw.start_draining();
        let deadline = tokio::time::Instant::now() + self.grace;
        tracing::info!(
            in_flight = self.gw.in_flight(),
            grace_secs = self.grace.as_secs(),
            "SIGTERM: draining"
        );
        while self.gw.in_flight() > 0 && tokio::time::Instant::now() < deadline {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                _ = int.recv() => return ShutdownSignal::FastShutdown,
            }
        }
        tracing::info!(in_flight = self.gw.in_flight(), "drained; exiting");
        ShutdownSignal::GracefulTerminate
    }
}

/// Build the Pingora server for `gw` and run it until SIGTERM (see
/// [`DrainOnTerm`]) or SIGINT. Never returns.
pub fn run(gw: Arc<Gateway>, grace: Duration) -> ! {
    let cfg = gw.config().clone();
    let mut conf = ServerConf::new().expect("the built-in Pingora configuration parses");
    conf.threads = cfg.threads;
    // the draining happens before Pingora is told to stop
    conf.grace_period_seconds = Some(0);
    conf.graceful_shutdown_timeout_seconds = Some(1);
    // attempts are bounded by the retry policy; this is only a backstop
    conf.max_retries = cfg.max_attempts as usize;
    let mut server = Server::new_with_opt_and_conf(None, conf);
    server.bootstrap();

    let mut proxy = http_proxy_service(&server.configuration, PingoraGateway::new(gw.clone()));
    proxy.add_tcp(&cfg.listen);
    server.add_service(proxy);
    server.add_service(background_service(
        "health poller",
        Poller { gw: gw.clone() },
    ));
    tracing::info!(listen = %cfg.listen, "gateway listening");
    server.run(RunArgs {
        shutdown_signal: Box::new(DrainOnTerm { gw, grace }),
    });
    std::process::exit(0)
}
