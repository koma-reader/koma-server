use super::{Result, WebViewError};
use std::net::IpAddr;
use url::{Host, Url};

fn blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_broadcast()
                || matches!(ip.octets(), [100, 64..=127, _, _] | [0, _, _, _])
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some()
        }
    }
}

pub(super) fn blocked_peer(response: &serde_json::Value) -> bool {
    response["remoteIPAddress"].as_str().is_some_and(|address| {
        !address.is_empty()
            && address
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .map_or(true, blocked)
    })
}

pub(super) async fn check(input: &str, allow_private: bool) -> Result<Url> {
    let url = Url::parse(input)?;
    let deny = || WebViewError::Blocked(input.to_owned());
    if !matches!(url.scheme(), "http" | "https") {
        return Err(deny());
    }
    if allow_private {
        return Ok(url);
    }
    let forbidden = match url.host().ok_or_else(deny)? {
        Host::Ipv4(ip) => blocked(ip.into()),
        Host::Ipv6(ip) => blocked(ip.into()),
        Host::Domain(domain) => {
            let name = domain.trim_end_matches('.');
            if name == "localhost" || name.ends_with(".localhost") {
                return Err(deny());
            }
            let mut addresses =
                tokio::net::lookup_host((domain, url.port_or_known_default().ok_or_else(deny)?))
                    .await?
                    .peekable();
            addresses.peek().is_none() || addresses.any(|addr| blocked(addr.ip()))
        }
    };
    if forbidden { Err(deny()) } else { Ok(url) }
}

#[cfg(test)]
mod tests {
    use super::check;

    #[tokio::test]
    async fn guard_checks_canonical_hosts_and_schemes() {
        for host in [
            "localhost",
            "x.localhost.",
            "127.1",
            "2130706433",
            "10.0.1.2",
            "172.31.1.1",
            "192.168.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "0.0.0.0",
            "224.0.0.1",
            "[::]",
            "[::1]",
            "[fe80::1]",
            "[fc00::1]",
            "[::ffff:127.0.0.1]",
        ] {
            let url = format!("http://{host}/");
            assert!(check(&url, false).await.is_err(), "{host}");
            assert!(check(&url, true).await.is_ok(), "{host}");
        }
        for url in [
            "file:///tmp/x",
            "about:blank",
            "javascript:1",
            "chrome://version",
            "data:,test",
            "devtools://x",
        ] {
            assert!(check(url, true).await.is_err());
        }
        assert!(check("https://8.8.8.8", false).await.is_ok());
    }
}
