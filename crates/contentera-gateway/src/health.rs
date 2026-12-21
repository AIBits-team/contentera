//! The health poller: `GET /ready` on every node, every interval.
//!
//! A node is in rotation when `/ready` answers 200 with `"status": "ready"`
//! and a schema `version` (ADR-016: a ready node is never behind the
//! database). A `503 {"status": "draining"}` (ADR-025), any other answer, a
//! timeout or a refused connection takes it out at once; the next good probe
//! brings it back.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::upstream::{Health, Upstream};

/// What one `/ready` answer means.
pub fn classify(status: u16, body: &[u8]) -> Health {
    let json: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let st = json["status"].as_str().unwrap_or_default();
    match status {
        200 if st == "ready" => match json["version"].as_i64() {
            Some(version) => Health::Ready { version },
            None => Health::Unready("ready without a schema version".into()),
        },
        503 if st == "draining" => Health::Draining,
        _ => Health::Unready(format!(
            "/ready answered {status}{}",
            if st.is_empty() {
                String::new()
            } else {
                format!(" {st}")
            }
        )),
    }
}

/// Resolve `host:port` (the first address).
pub async fn resolve(address: &str) -> Result<SocketAddr, String> {
    if let Ok(a) = address.parse() {
        return Ok(a);
    }
    tokio::net::lookup_host(address)
        .await
        .map_err(|e| format!("resolve {address}: {e}"))?
        .next()
        .ok_or_else(|| format!("resolve {address}: no address"))
}

/// Probe one node.
pub async fn probe(addr: SocketAddr, timeout: Duration) -> Health {
    let stream = match tokio::time::timeout(timeout, TcpStream::connect(addr)).await {
        Err(_) => return Health::Unready("connect timed out".into()),
        Ok(Err(e)) => return Health::Down(format!("connect: {e}")),
        Ok(Ok(s)) => s,
    };
    match tokio::time::timeout(timeout, get_ready(stream, addr)).await {
        Err(_) => Health::Unready("/ready timed out".into()),
        Ok(Err(e)) => Health::Unready(e),
        Ok(Ok((status, body))) => classify(status, &body),
    }
}

async fn get_ready(mut s: TcpStream, addr: SocketAddr) -> Result<(u16, Vec<u8>), String> {
    let req = format!(
        "GET /ready HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nAccept: application/json\r\nUser-Agent: contentera-gateway\r\n\r\n"
    );
    s.write_all(req.as_bytes())
        .await
        .map_err(|e| format!("write: {e}"))?;
    let mut raw = Vec::with_capacity(512);
    let mut buf = [0u8; 4096];
    loop {
        let n = s.read(&mut buf).await.map_err(|e| format!("read: {e}"))?;
        raw.extend_from_slice(&buf[..n]);
        // a /ready body is small; refuse to read a novel
        if n == 0 || raw.len() > 64 * 1024 {
            break;
        }
        if complete(&raw) {
            break;
        }
    }
    parse_response(&raw).ok_or_else(|| "malformed /ready answer".to_string())
}

/// The head and a `Content-Length` body have arrived (a node may keep the
/// connection open despite `Connection: close`).
fn complete(raw: &[u8]) -> bool {
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&raw[..split]);
    head.split("\r\n")
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .is_some_and(|len| raw.len() >= split + 4 + len)
}

/// Status and body of a complete HTTP/1.1 response read to its end.
pub fn parse_response(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let chunked = lines.any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
        })
    });
    let rest = &raw[split + 4..];
    let body = if chunked {
        dechunk(rest)?
    } else {
        rest.to_vec()
    };
    Some((status, body))
}

fn dechunk(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&rest[..eol]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[eol + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
}

/// Probe `up` once: resolve, probe, record.
pub async fn check(up: &Upstream, timeout: Duration) {
    let addr = match resolve(&up.address).await {
        Ok(a) => {
            up.set_addr(a);
            a
        }
        Err(e) => {
            up.set_health(Health::Down(e));
            return;
        }
    };
    let h = probe(addr, timeout).await;
    if let Health::Unready(why) | Health::Down(why) = &h {
        tracing::debug!(upstream = %up.name, %why, "probe failed");
    }
    up.set_health(h);
}

/// Probe every node every `interval`, each on its own task so that a slow
/// node does not delay the others. Runs until the runtime stops.
pub async fn poll_forever(upstreams: Vec<Arc<Upstream>>, interval: Duration, timeout: Duration) {
    let tasks: Vec<_> = upstreams
        .into_iter()
        .map(|up| {
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(interval);
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                loop {
                    tick.tick().await;
                    check(&up, timeout).await;
                }
            })
        })
        .collect();
    for t in tasks {
        let _ = t.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn classifies_ready_answers() {
        assert_eq!(
            classify(
                200,
                br#"{"status":"ready","node_id":"a","role":"api","version":7}"#
            ),
            Health::Ready { version: 7 }
        );
        assert_eq!(
            classify(503, br#"{"status":"draining","role":"api"}"#),
            Health::Draining
        );
        assert!(matches!(
            classify(503, br#"{"status":"unavailable"}"#),
            Health::Unready(m) if m.contains("503 unavailable")
        ));
        assert!(matches!(
            classify(200, br#"{"status":"ready"}"#),
            Health::Unready(_)
        ));
        assert!(matches!(classify(200, b"not json"), Health::Unready(_)));
        assert!(matches!(classify(404, b""), Health::Unready(_)));
    }

    #[test]
    fn parses_plain_and_chunked_answers() {
        let (s, b) = parse_response(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}").unwrap();
        assert_eq!((s, b.as_slice()), (200, &b"{}"[..]));
        let (s, b) = parse_response(
            b"HTTP/1.1 503 Service Unavailable\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        )
        .unwrap();
        assert_eq!((s, b.as_slice()), (503, &b"{}"[..]));
        assert!(parse_response(b"HTTP/1.1 200").is_none());
        assert!(
            parse_response(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nab")
                .is_none()
        );
    }

    /// A one-shot server that answers every connection with `answer`.
    async fn serve(answer: &'static str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(answer.as_bytes()).await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn probes_real_sockets() {
        let ready = serve(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{\"status\":\"ready\",\"version\":2}",
        )
        .await;
        let t = Duration::from_secs(2);
        assert_eq!(probe(ready, t).await, Health::Ready { version: 2 });

        let draining = serve(
            "HTTP/1.1 503 Service Unavailable\r\nconnection: close\r\n\r\n{\"status\":\"draining\"}",
        )
        .await;
        assert_eq!(probe(draining, t).await, Health::Draining);

        // nothing listens there any more
        let gone = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap()
        };
        assert!(matches!(probe(gone, t).await, Health::Down(_)));

        // accepts and never answers
        let silent = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let a = l.local_addr().unwrap();
            tokio::spawn(async move {
                let mut keep = Vec::new();
                while let Ok((s, _)) = l.accept().await {
                    keep.push(s);
                }
            });
            a
        };
        assert!(matches!(
            probe(silent, Duration::from_millis(200)).await,
            Health::Unready(m) if m.contains("timed out")
        ));

        // a node that ignores `Connection: close` and keeps the socket open
        let open = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let a = l.local_addr().unwrap();
            tokio::spawn(async move {
                let mut keep = Vec::new();
                while let Ok((mut s, _)) = l.accept().await {
                    let mut buf = [0u8; 1024];
                    let _ = s.read(&mut buf).await;
                    let body = r#"{"status":"ready","version":9}"#;
                    let _ = s
                        .write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                    keep.push(s);
                }
            });
            a
        };
        assert_eq!(
            probe(open, Duration::from_millis(500)).await,
            Health::Ready { version: 9 }
        );

        let up = Upstream::new("a", "api", &ready.to_string());
        check(&up, t).await;
        assert_eq!(up.health(), Health::Ready { version: 2 });
        let up = Upstream::new("b", "api", "no-such-host.invalid:80");
        check(&up, t).await;
        assert!(matches!(up.health(), Health::Down(_)));
    }
}
