//! Test support: the gateway binary as a child process, a plain HTTP/1.1
//! client, and fake nodes whose `/ready` and answers the test controls.

#![allow(dead_code)]

use std::{
    net::SocketAddr,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

// --- the gateway process ----------------------------------------------------

pub struct GatewayProc {
    pub addr: SocketAddr,
    child: Child,
    pub log: PathBuf,
    _dir: TempDir,
}

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> TempDir {
        let p = std::env::temp_dir().join(format!(
            "contentera-gw-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

impl GatewayProc {
    /// Start the binary with `yaml` (its `listen` is set here) and wait
    /// until its `/health` answers.
    pub async fn start(tag: &str, yaml: &str) -> GatewayProc {
        let dir = TempDir::new(tag);
        let addr: SocketAddr = format!("127.0.0.1:{}", free_port()).parse().unwrap();
        let cfg = dir.0.join("gateway.yaml");
        std::fs::write(&cfg, format!("listen: \"{addr}\"\n{yaml}")).unwrap();
        let log = dir.0.join("gateway.log");
        let out = std::fs::File::create(&log).unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_contentera-gateway"))
            .env("CONTENTERA_GATEWAY_CONFIG", &cfg)
            .env("RUST_LOG", "info")
            .stdin(Stdio::null())
            .stdout(Stdio::from(out.try_clone().unwrap()))
            .stderr(Stdio::from(out))
            .spawn()
            .expect("start contentera-gateway");
        let mut gw = GatewayProc {
            addr,
            child,
            log,
            _dir: dir,
        };
        let t = Instant::now();
        loop {
            if let Ok(r) = get(addr, "/health").await
                && r.status == 200
            {
                break;
            }
            if let Ok(Some(status)) = gw.child.try_wait() {
                panic!("the gateway exited: {status}\n{}", gw.log_text());
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "the gateway did not come up\n{}",
                gw.log_text()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        gw
    }

    pub fn log_text(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// Wait until `/ready` of the gateway reports `n` ready nodes in `pool`.
    pub async fn wait_pool_ready(&self, pool: &str, n: u64) {
        let t = Instant::now();
        loop {
            if let Ok(r) = get(self.addr, "/ready").await
                && r.json()["pools"][pool]["ready"].as_u64() == Some(n)
            {
                return;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "pool {pool} never had {n} ready nodes: {:?}\n{}",
                get(self.addr, "/ready").await.map(|r| r.text()),
                self.log_text()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub async fn metrics(&self) -> String {
        get(self.addr, "/metrics").await.unwrap().text()
    }

    /// SIGTERM, and how long the process took to exit.
    pub fn terminate(&mut self) -> Option<Duration> {
        let t = Instant::now();
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(self.child.id().to_string())
            .status();
        while t.elapsed() < Duration::from_secs(30) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return Some(t.elapsed());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for GatewayProc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// --- a plain client ------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }

    /// The node that served it (`expose_upstream`).
    pub fn upstream(&self) -> String {
        self.header("x-contentera-upstream")
            .unwrap_or("-")
            .to_string()
    }
}

pub async fn get(addr: SocketAddr, path: &str) -> std::io::Result<Reply> {
    request(addr, "GET", path, &[], b"").await
}

/// One request on its own connection (`Connection: close`).
pub async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<Reply> {
    let fut = async {
        let mut s = TcpStream::connect(addr).await?;
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes()).await?;
        s.write_all(body).await?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await?;
        parse(&raw).ok_or_else(|| std::io::Error::other("malformed response"))
    };
    tokio::time::timeout(Duration::from_secs(30), fut)
        .await
        .map_err(|_| std::io::Error::other("timed out"))?
}

pub fn parse(raw: &[u8]) -> Option<Reply> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let rest = &raw[split + 4..];
    let chunked = headers
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.contains("chunked"));
    let body = if chunked {
        dechunk(rest)?
    } else {
        rest.to_vec()
    };
    Some(Reply {
        status,
        headers,
        body,
    })
}

fn dechunk(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = rest.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(
            std::str::from_utf8(&rest[..eol])
                .ok()?
                .split(';')
                .next()?
                .trim(),
            16,
        )
        .ok()?;
        rest = &rest[eol + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
}

/// A streaming response: the head, then the body as it arrives.
pub struct Stream {
    pub status: u16,
    pub head: String,
    reader: BufReader<TcpStream>,
}

impl Stream {
    pub async fn open(addr: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Stream {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let mut head =
            format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nAccept: text/event-stream\r\n");
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        s.write_all(head.as_bytes()).await.unwrap();
        let mut reader = BufReader::new(s);
        let mut head = String::new();
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).await.unwrap();
            assert!(n > 0, "closed before the head ended: {head}");
            if line == "\r\n" {
                break;
            }
            head.push_str(&line);
        }
        let status = head
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        Stream {
            status,
            head,
            reader,
        }
    }

    /// Read (chunked framing included) until `needle` shows up; the bytes
    /// read. Panics after `max`.
    pub async fn read_until(&mut self, needle: &str, max: Duration) -> String {
        let mut seen = String::new();
        let deadline = Instant::now() + max;
        while !seen.contains(needle) {
            let mut buf = [0u8; 1024];
            let left = deadline.saturating_duration_since(Instant::now());
            match tokio::time::timeout(left, self.reader.read(&mut buf)).await {
                Ok(Ok(0)) => panic!("stream closed before {needle:?}: {seen:?}"),
                Ok(Ok(n)) => seen.push_str(&String::from_utf8_lossy(&buf[..n])),
                Ok(Err(e)) => panic!("stream broke before {needle:?}: {e}; {seen:?}"),
                Err(_) => panic!("{needle:?} did not arrive within {max:?}: {seen:?}"),
            }
        }
        seen
    }
}

// --- fake nodes --------------------------------------------------------------

#[derive(Debug)]
pub struct FakeState {
    /// `/ready` answers ready (true) or draining (false).
    pub ready: bool,
    pub version: i64,
    /// Requests other than `/ready`: (method, path, idempotency key).
    pub hits: Vec<(String, String, Option<String>)>,
    /// The `X-Forwarded-For` lines of the last request other than `/ready`.
    pub forwarded: Vec<String>,
    /// Hang up on every request but `/ready` without answering.
    pub drop_requests: bool,
}

/// A node that speaks just enough HTTP/1.1: `/ready` as the real one does,
/// `/stream` as Server-Sent Events (an event every 200 ms, five in all),
/// anything else `200` with the node's name and its schema version header.
pub struct FakeNode {
    pub name: String,
    pub addr: SocketAddr,
    pub state: Arc<Mutex<FakeState>>,
    accept: JoinHandle<()>,
    conns: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl FakeNode {
    pub async fn start(name: &str, version: i64) -> FakeNode {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let state = Arc::new(Mutex::new(FakeState {
            ready: true,
            version,
            hits: Vec::new(),
            forwarded: Vec::new(),
            drop_requests: false,
        }));
        let conns: Arc<Mutex<Vec<JoinHandle<()>>>> = Arc::default();
        let (st, cs, nm) = (state.clone(), conns.clone(), name.to_string());
        let accept = tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                let h = tokio::spawn(serve_conn(s, nm.clone(), st.clone()));
                cs.lock().unwrap().push(h);
            }
        });
        FakeNode {
            name: name.to_string(),
            addr,
            state,
            accept,
            conns,
        }
    }

    pub fn set(&self, f: impl FnOnce(&mut FakeState)) {
        f(&mut self.state.lock().unwrap());
    }

    pub fn hits(&self) -> Vec<(String, String, Option<String>)> {
        self.state.lock().unwrap().hits.clone()
    }

    /// The process is gone: nothing listens, open connections are closed.
    pub fn kill(&self) {
        self.accept.abort();
        for c in self.conns.lock().unwrap().drain(..) {
            c.abort();
        }
    }
}

impl Drop for FakeNode {
    fn drop(&mut self) {
        self.kill();
    }
}

async fn serve_conn(s: TcpStream, name: String, state: Arc<Mutex<FakeState>>) {
    let mut r = BufReader::new(s);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).await.unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_string();
        let path = parts.next().unwrap_or_default().to_string();
        let mut len = 0usize;
        let mut key = None;
        let mut forwarded = Vec::new();
        loop {
            let mut h = String::new();
            if r.read_line(&mut h).await.unwrap_or(0) == 0 {
                return;
            }
            if h == "\r\n" {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
                if k == "content-length" {
                    len = v.parse().unwrap_or(0);
                } else if k == "idempotency-key" {
                    key = Some(v);
                } else if k == "x-forwarded-for" {
                    forwarded.push(v);
                }
            }
        }
        let mut body = vec![0u8; len];
        if r.read_exact(&mut body).await.is_err() {
            return;
        }
        let (ready, version, drop_it) = {
            let mut st = state.lock().unwrap();
            if path != "/ready" {
                st.hits.push((method.clone(), path.clone(), key.clone()));
                st.forwarded = forwarded;
            }
            (st.ready, st.version, st.drop_requests)
        };
        let s = r.get_mut();
        if path == "/ready" {
            let (status, body) = if ready {
                (
                    "200 OK",
                    format!(
                        r#"{{"status":"ready","node_id":"{name}","role":"api","version":{version}}}"#
                    ),
                )
            } else {
                (
                    "503 Service Unavailable",
                    format!(r#"{{"status":"draining","node_id":"{name}"}}"#),
                )
            };
            let _ = s
                .write_all(
                    format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await;
            continue;
        }
        if drop_it {
            // the request was received, and the node dies on it
            return;
        }
        if path == "/stream" {
            let _ = s
                .write_all(
                    format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nx-contentera-schema-version: {version}\r\ntransfer-encoding: chunked\r\n\r\n")
                        .as_bytes(),
                )
                .await;
            for i in 1..=5 {
                let ev = format!("data: {name} {i}\n\n");
                let _ = s
                    .write_all(format!("{:x}\r\n{ev}\r\n", ev.len()).as_bytes())
                    .await;
                let _ = s.flush().await;
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let _ = s.write_all(b"0\r\n\r\n").await;
            continue;
        }
        let body = format!("{name} {method} {path}");
        let _ = s
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\nx-contentera-schema-version: {version}\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
    }
}
