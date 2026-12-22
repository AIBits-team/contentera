//! The address of the client behind the proxies in front of the server.
//!
//! The login throttle and the audit log work with the caller's address. Behind
//! a load balancer or `contentera-gateway` the connection comes from the
//! proxy, so without help every client would share one address. The proxies
//! named in `CONTENTERA_TRUSTED_PROXIES` are believed about whom they forward
//! for (`X-Forwarded-For`); nobody else is, because any client can send that
//! header.

use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::{ConnectInfo, Request, State},
    http::HeaderMap,
    middleware::Next,
    response::Response,
};
use ipnet::IpNet;

use crate::state::AppState;

/// Parse `CONTENTERA_TRUSTED_PROXIES`: addresses and CIDR ranges, separated by
/// commas.
pub fn parse_trusted_proxies(raw: &str) -> Result<Vec<IpNet>, String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<IpNet>()
                .or_else(|_| s.parse::<IpAddr>().map(IpNet::from))
                .map_err(|_| format!("'{s}' is not an IP address or a CIDR range"))
        })
        .collect()
}

/// The client's address: the nearest one that is not a trusted proxy. The
/// header is read from the right, where each proxy appends the peer it saw;
/// everything left of the first untrusted address was written by that client.
fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> IpAddr {
    let is_trusted = |ip: &IpAddr| trusted.iter().any(|n| n.contains(ip));
    let mut ip = peer.to_canonical();
    let lines: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .map(|v| v.to_str().unwrap_or(""))
        .collect();
    for hop in lines.iter().rev().flat_map(|l| l.split(',').rev()) {
        if !is_trusted(&ip) {
            break;
        }
        let hop = hop.trim();
        // Some proxies write the port too.
        let Ok(next) = hop
            .parse::<IpAddr>()
            .or_else(|_| hop.parse::<SocketAddr>().map(|a| a.ip()))
        else {
            break;
        };
        ip = next.to_canonical();
    }
    ip
}

/// Put the client's address where the extractors look for it.
pub(crate) async fn middleware(
    State(st): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    if let Some(peer) = peer {
        let ip = client_ip(peer.ip(), req.headers(), &st.trusted_proxies);
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(ip, peer.port())));
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(peer: &str, lines: &[&str], trusted: &str) -> String {
        let mut h = HeaderMap::new();
        for l in lines {
            h.append("x-forwarded-for", l.parse().unwrap());
        }
        let trusted = parse_trusted_proxies(trusted).unwrap();
        client_ip(peer.parse().unwrap(), &h, &trusted).to_string()
    }

    #[test]
    fn only_trusted_proxies_are_believed() {
        // nobody is trusted, or the peer is not
        assert_eq!(resolve("10.0.0.1", &["1.2.3.4"], ""), "10.0.0.1");
        assert_eq!(resolve("9.9.9.9", &["1.2.3.4"], "10.0.0.0/8"), "9.9.9.9");
        assert_eq!(resolve("10.0.0.1", &["1.2.3.4"], "10.0.0.0/8"), "1.2.3.4");
        // no header: the proxy itself is the caller
        assert_eq!(resolve("10.0.0.1", &[], "10.0.0.0/8"), "10.0.0.1");
    }

    #[test]
    fn what_the_client_wrote_is_ignored() {
        let t = "10.0.0.0/8, 192.0.2.7";
        // the client sent "8.8.8.8", the two proxies appended what they saw
        let one = ["8.8.8.8, 1.2.3.4, 192.0.2.7"];
        assert_eq!(resolve("10.0.0.1", &one, t), "1.2.3.4");
        // the same, in separate header lines
        let two = ["8.8.8.8", "1.2.3.4", "192.0.2.7"];
        assert_eq!(resolve("10.0.0.1", &two, t), "1.2.3.4");
        // forging a trusted address does not hide the real one
        assert_eq!(resolve("10.0.0.1", &["10.0.0.9, 1.2.3.4"], t), "1.2.3.4");
        // garbage stops at the proxy that passed it on
        assert_eq!(resolve("10.0.0.1", &["1.2.3.4, junk"], t), "10.0.0.1");
    }

    #[test]
    fn address_forms() {
        assert_eq!(resolve("10.0.0.1", &["1.2.3.4:99"], "10.0.0.1"), "1.2.3.4");
        assert_eq!(resolve("::1", &["[2001:db8::5]:99"], "::1"), "2001:db8::5");
        // an IPv4 peer on a dual-stack socket
        assert_eq!(
            resolve("::ffff:10.0.0.1", &["::ffff:1.2.3.4"], "10.0.0.0/8"),
            "1.2.3.4"
        );
        assert!(parse_trusted_proxies("10.0.0.0/8, proxy.local").is_err());
        assert!(parse_trusted_proxies(" ").unwrap().is_empty());
    }
}
