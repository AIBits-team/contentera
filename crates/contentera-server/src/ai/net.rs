//! Which addresses the server may call, and how.
//!
//! An administrator can connect a service in their own network, so private
//! addresses are allowed. Addresses that give away the machine's own
//! credentials (cloud metadata) never are, and without TLS a key may only
//! travel inside the private network. The name is resolved once and the
//! connection goes to exactly the addresses that were checked. Redirects are
//! not followed: a key goes to the address it was given for.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

use contentera_omni::urlcheck::{embedded_v4, is_private};
use reqwest::{Client, ClientBuilder, Url, redirect::Policy};

use super::Trouble;

const CONNECT: Duration = Duration::from_secs(10);
/// A model that thinks can be silent for a while.
const SILENCE: Duration = Duration::from_secs(180);
const LONGEST: Duration = Duration::from_secs(30 * 60);

fn builder() -> ClientBuilder {
    Client::builder()
        .redirect(Policy::none())
        .connect_timeout(CONNECT)
        .read_timeout(SILENCE)
        .timeout(LONGEST)
}

/// For the providers whose address we know. Uses the proxy of the machine.
pub fn known() -> Client {
    builder().build().expect("the TLS setup of this machine")
}

fn forbidden(ip: IpAddr) -> bool {
    let v4 = match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => embedded_v4(v6),
    };
    if let Some(v4) = v4 {
        return v4.is_link_local()
            || v4.is_unspecified()
            || v4.is_multicast()
            || v4.is_broadcast()
            // The metadata services of Alibaba Cloud and Oracle Cloud.
            || v4 == Ipv4Addr::new(100, 100, 100, 200)
            || v4 == Ipv4Addr::new(192, 0, 0, 192);
    }
    match ip {
        IpAddr::V4(_) => true,
        IpAddr::V6(v6) => {
            v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                // The metadata service of AWS.
                || v6.segments() == [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254]
        }
    }
}

fn check(url: &Url, ips: &[IpAddr]) -> Result<(), Trouble> {
    if ips.is_empty() {
        return Err(Trouble::Unreachable);
    }
    if ips.iter().any(|ip| forbidden(*ip)) {
        return Err(Trouble::Address("this address cannot be used"));
    }
    if url.scheme() == "http" && !ips.iter().all(|ip| is_private(*ip)) {
        return Err(Trouble::Address(
            "use https: without it anyone on the way could read the key",
        ));
    }
    Ok(())
}

/// The address as a person typed it, without what we add ourselves.
pub fn parse(raw: &str) -> Result<Url, Trouble> {
    const WRONG: Trouble = Trouble::Address("this is not a web address");
    let raw = raw.trim();
    let raw = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let mut url = Url::parse(&raw).map_err(|_| WRONG)?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
        return Err(WRONG);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Trouble::Address("put the key in its own field"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(Trouble::Address("leave out everything from ? or #"));
    }
    let mut path = url.path().trim_end_matches('/').to_string();
    for end in ["/chat/completions", "/responses", "/messages", "/models"] {
        if let Some(rest) = path.strip_suffix(end) {
            path = rest.to_string();
            break;
        }
    }
    url.set_path(&path);
    Ok(url)
}

/// For an address that an administrator typed.
pub async fn checked(url: &Url) -> Result<Client, Trouble> {
    let port = url.port_or_known_default().ok_or(Trouble::Unreachable)?;
    let host = url.host_str().ok_or(Trouble::Unreachable)?;
    let builder = builder().no_proxy();
    let name = host.trim_start_matches('[').trim_end_matches(']');
    let builder = if let Ok(ip) = name.parse::<IpAddr>() {
        check(url, &[ip])?;
        builder
    } else {
        let found = tokio::time::timeout(CONNECT, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| Trouble::Unreachable)?
            .map_err(|_| Trouble::Unreachable)?;
        let found: Vec<SocketAddr> = found.collect();
        check(url, &found.iter().map(SocketAddr::ip).collect::<Vec<_>>())?;
        builder.resolve_to_addrs(host, &found)
    };
    builder.build().map_err(|_| Trouble::Unreachable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses() {
        for (typed, url) in [
            ("api.groq.com/openai/v1", "https://api.groq.com/openai/v1"),
            (
                "https://llm.example/v1/chat/completions",
                "https://llm.example/v1",
            ),
            ("http://10.0.0.5:8000/", "http://10.0.0.5:8000/"),
        ] {
            assert_eq!(parse(typed).unwrap().as_str(), url);
        }
        for bad in [
            "",
            "ftp://x.example",
            "https://u:p@x.example",
            "https://x.example/v1?key=1",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn addresses_that_are_never_called() {
        for bad in [
            "http://169.254.169.254/v1",
            "https://169.254.169.254/v1",
            "https://[::ffff:169.254.169.254]/",
            "https://[fd00:ec2::254]/",
            "https://[fe80::1]/",
            "https://0.0.0.0/",
            "https://100.100.100.200/",
            "http://8.8.8.8/v1",
        ] {
            let url = Url::parse(bad).unwrap();
            assert!(
                matches!(checked(&url).await, Err(Trouble::Address(_))),
                "{bad}"
            );
        }
        for good in ["http://127.0.0.1:1/", "http://[::1]:1/", "https://8.8.8.8/"] {
            assert!(checked(&Url::parse(good).unwrap()).await.is_ok(), "{good}");
        }
    }
}
