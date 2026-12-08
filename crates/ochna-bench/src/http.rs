//! A minimal keep-alive HTTP/1.1 client: one connection per benchmark client,
//! reused for every request, so the numbers measure the server and not TCP
//! connection setup.

use std::net::SocketAddr;

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

pub struct Resp {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub struct Conn {
    addr: SocketAddr,
    stream: Option<BufReader<TcpStream>>,
}

impl Conn {
    pub fn new(addr: SocketAddr) -> Self {
        Conn { addr, stream: None }
    }

    pub async fn send(
        &mut self,
        method: &str,
        path: &str,
        content_type: &str,
        auth: &str,
        body: &[u8],
    ) -> Result<Resp, String> {
        if self.stream.is_none() {
            let s = TcpStream::connect(self.addr)
                .await
                .map_err(|e| format!("connect: {e}"))?;
            let _ = s.set_nodelay(true);
            self.stream = Some(BufReader::with_capacity(64 * 1024, s));
        }
        let r = self.exchange(method, path, content_type, auth, body).await;
        if r.is_err() {
            self.stream = None;
        }
        r
    }

    async fn exchange(
        &mut self,
        method: &str,
        path: &str,
        content_type: &str,
        auth: &str,
        body: &[u8],
    ) -> Result<Resp, String> {
        let s = self.stream.as_mut().expect("connected");
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAccept: */*\r\nContent-Length: {}\r\n",
            self.addr,
            body.len()
        );
        if !auth.is_empty() {
            head.push_str(&format!("Authorization: Bearer {auth}\r\n"));
        }
        if !content_type.is_empty() {
            head.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        head.push_str("\r\n");
        let mut wire = head.into_bytes();
        wire.extend_from_slice(body);
        s.get_mut()
            .write_all(&wire)
            .await
            .map_err(|e| format!("write: {e}"))?;

        let mut line = String::new();
        s.read_line(&mut line)
            .await
            .map_err(|e| format!("read: {e}"))?;
        let status: u16 = line
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or_else(|| format!("bad status line {line:?}"))?;
        let mut content_length: Option<usize> = None;
        let mut chunked = false;
        let mut close = false;
        loop {
            line.clear();
            let n = s
                .read_line(&mut line)
                .await
                .map_err(|e| format!("read: {e}"))?;
            if n == 0 {
                return Err("connection closed in headers".into());
            }
            let l = line.trim_end();
            if l.is_empty() {
                break;
            }
            if let Some((k, v)) = l.split_once(':') {
                let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
                match k.as_str() {
                    "content-length" => content_length = v.parse().ok(),
                    "transfer-encoding" => chunked = v.eq_ignore_ascii_case("chunked"),
                    "connection" => close = v.eq_ignore_ascii_case("close"),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        if chunked {
            loop {
                line.clear();
                s.read_line(&mut line)
                    .await
                    .map_err(|e| format!("read: {e}"))?;
                let size = usize::from_str_radix(line.trim().split(';').next().unwrap_or("0"), 16)
                    .map_err(|_| format!("bad chunk size {line:?}"))?;
                if size == 0 {
                    // trailing CRLF (no trailers expected)
                    line.clear();
                    s.read_line(&mut line)
                        .await
                        .map_err(|e| format!("read: {e}"))?;
                    break;
                }
                let start = out.len();
                out.resize(start + size, 0);
                s.read_exact(&mut out[start..])
                    .await
                    .map_err(|e| format!("read: {e}"))?;
                let mut crlf = [0u8; 2];
                s.read_exact(&mut crlf)
                    .await
                    .map_err(|e| format!("read: {e}"))?;
            }
        } else if let Some(n) = content_length {
            out.resize(n, 0);
            s.read_exact(&mut out)
                .await
                .map_err(|e| format!("read: {e}"))?;
        } else {
            s.read_to_end(&mut out)
                .await
                .map_err(|e| format!("read: {e}"))?;
            close = true;
        }
        if close {
            self.stream = None;
        }
        Ok(Resp { status, body: out })
    }
}
