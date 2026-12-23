//! Database Connect as a service of its own (ADR-036). Nodes with
//! `--role connect` have the databases, and the others reach them there
//! instead of opening connections themselves.
//!
//! | variable                      | default           | meaning                                            |
//! |-------------------------------|-------------------|----------------------------------------------------|
//! | `CONTENTERA_CONNECT_URL`      | none              | where the service is: `http(s)://host:port`, several separated by commas |
//! | `CONTENTERA_CONNECT_TOKEN`    | none              | what both sides know, at least 32 characters       |
//! | `CONTENTERA_CONNECT_CA`       | the system's      | file with the authority that signed the certificates |
//! | `CONTENTERA_CONNECT_LISTEN`   | `127.0.0.1:50051` | address of the service                             |
//! | `CONTENTERA_CONNECT_TLS_CERT` | none              | file with its certificate; without one, plain text |
//! | `CONTENTERA_CONNECT_TLS_KEY`  | none              | file with the key of the certificate               |

use std::{net::SocketAddr, sync::Arc};

use contentera_connect::{Certificate, Host, Service, ServiceToken};
use contentera_core::{Error, Result};
use tokio::net::TcpListener;

use crate::config::ServiceRole;

/// `CONTENTERA_CONNECT_*`.
#[derive(Debug, Clone, Default)]
pub struct ConnectOptions {
    /// The databases are behind this service; `None`: this node opens them.
    pub service: Option<Service>,
    /// This node is the service.
    pub serve: Option<Serve>,
}

#[derive(Debug, Clone)]
pub struct Serve {
    pub listen: SocketAddr,
    pub token: ServiceToken,
    /// The certificate and its key, as files.
    pub tls: Option<(String, String)>,
}

impl ConnectOptions {
    pub fn from_lookup(get: &impl Fn(&str) -> Option<String>, role: ServiceRole) -> Result<Self> {
        let get = |name: &str| {
            let value = get(name)?.trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        let config = |m: String| Error::Config(m);
        let token = || {
            let name = "CONTENTERA_CONNECT_TOKEN";
            let raw = get(name)
                .ok_or_else(|| config(format!("a database service needs {name} on both sides")))?;
            ServiceToken::parse(&raw).map_err(|e| config(format!("{name}: {e}")))
        };
        if role == ServiceRole::Connect {
            let listen = get("CONTENTERA_CONNECT_LISTEN");
            let listen = listen.as_deref().unwrap_or("127.0.0.1:50051");
            let tls = match (
                get("CONTENTERA_CONNECT_TLS_CERT"),
                get("CONTENTERA_CONNECT_TLS_KEY"),
            ) {
                (None, None) => None,
                (Some(cert), Some(key)) => Some((cert, key)),
                _ => {
                    let m = "CONTENTERA_CONNECT_TLS_CERT and CONTENTERA_CONNECT_TLS_KEY belong together";
                    return Err(config(m.into()));
                }
            };
            return Ok(ConnectOptions {
                service: None,
                serve: Some(Serve {
                    listen: listen.parse().map_err(|_| {
                        config(format!(
                            "CONTENTERA_CONNECT_LISTEN must be an address such as 0.0.0.0:50051, got '{listen}'"
                        ))
                    })?,
                    token: token()?,
                    tls,
                }),
            });
        }
        let Some(urls) = get("CONTENTERA_CONNECT_URL") else {
            return Ok(ConnectOptions::default());
        };
        let ca = get("CONTENTERA_CONNECT_CA")
            .map(|path| read("CONTENTERA_CONNECT_CA", &path))
            .transpose()?;
        let urls = urls.split(',').map(|u| u.trim().to_string());
        Ok(ConnectOptions {
            service: Some(Service {
                urls: urls.filter(|u| !u.is_empty()).collect(),
                token: token()?,
                ca,
                agents: role.agent_pool(),
            }),
            serve: None,
        })
    }
}

fn read(name: &str, path: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| Error::Config(format!("{name}: '{path}': {e}")))
}

/// The service of a `connect` node, listening.
pub struct Listening {
    host: Arc<Host>,
    listener: TcpListener,
    certificate: Option<Certificate>,
}

impl Listening {
    pub async fn bind(host: Arc<Host>, options: &Serve) -> Result<Self> {
        let certificate = match &options.tls {
            Some((chain, key)) => Some(Certificate {
                chain: read("CONTENTERA_CONNECT_TLS_CERT", chain)?,
                key: read("CONTENTERA_CONNECT_TLS_KEY", key)?,
            }),
            None => None,
        };
        let bind = options.listen;
        let listener = TcpListener::bind(bind)
            .await
            .map_err(|e| Error::Config(format!("CONTENTERA_CONNECT_LISTEN {bind}: {e}")))?;
        tracing::info!(%bind, tls = certificate.is_some(), "Database Connect listening");
        Ok(Listening {
            host,
            listener,
            certificate,
        })
    }

    pub fn address(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Serve until `stop` turns true and what ran then has ended.
    pub async fn serve(self, mut stop: tokio::sync::watch::Receiver<bool>) -> Result<()> {
        let stop = async move {
            let _ = stop.wait_for(|stop| *stop).await;
        };
        self.host.serve(self.listener, self.certificate, stop).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(role: ServiceRole, set: &[(&str, &str)]) -> Result<ConnectOptions> {
        let find = |k: &str| {
            set.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        };
        ConnectOptions::from_lookup(&find, role)
    }

    const TOKEN: (&str, &str) = (
        "CONTENTERA_CONNECT_TOKEN",
        "0123456789abcdef0123456789abcdef",
    );

    #[test]
    fn a_node_opens_the_databases_itself_unless_told_otherwise() {
        let o = options(ServiceRole::All, &[TOKEN]).unwrap();
        assert!(o.service.is_none() && o.serve.is_none());
        let url = ("CONTENTERA_CONNECT_URL", "http://a:1, http://b:2,");
        let o = options(ServiceRole::Mcp, &[TOKEN, url]).unwrap();
        let service = o.service.unwrap();
        assert_eq!(service.urls, ["http://a:1", "http://b:2"]);
        assert!(service.agents && o.serve.is_none());
        assert!(!format!("{service:?}").contains("0123456789"));
    }

    #[test]
    fn a_service_needs_a_good_token_and_a_whole_certificate() {
        let o = options(ServiceRole::Connect, &[TOKEN]).unwrap();
        assert!(o.serve.unwrap().listen.ip().is_loopback());
        for wrong in [
            vec![],
            vec![("CONTENTERA_CONNECT_TOKEN", "short")],
            vec![TOKEN, ("CONTENTERA_CONNECT_LISTEN", "connect")],
            vec![TOKEN, ("CONTENTERA_CONNECT_TLS_CERT", "/cert.pem")],
        ] {
            assert!(options(ServiceRole::Connect, &wrong).is_err(), "{wrong:?}");
        }
        let url = ("CONTENTERA_CONNECT_URL", "http://a:1");
        assert!(options(ServiceRole::Api, &[url]).is_err());
    }
}
