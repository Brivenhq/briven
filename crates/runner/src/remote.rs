//! HTTPS to the one host a contract declared and the caller confirmed.
//!
//! [`Http`] is the production transport. Its loopback half is
//! [`LoopbackHttp`], unchanged. Its remote half uses the same client
//! configuration (no proxy, redirect, retry, referer or connection reuse; a
//! five-second request limit; the 256 KiB response cap) and adds:
//!
//! - HTTPS only, on port 443, with the HTTP client's default certificate and
//!   host name verification. No option here can turn verification off, add a
//!   trusted root or accept an invalid certificate.
//! - A URL that is built from the confirmed host and an encoded target, then
//!   parsed and compared with what was built. Any difference refuses the
//!   request.
//! - A resolver that answers for the confirmed host only and drops every
//!   address that is not a public unicast address, so a name that resolves to
//!   a loopback, private or link-local address is never contacted.
//!
//! HTTPS needs the `https` cargo feature, which enables `reqwest`'s rustls
//! support. Without it [`Transport::remote_ready`] is `false` and a remote run
//! is rejected before any request is made or any secret is read.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::request::Request;
use crate::transport::{
    build_client, exchange, prepare, Destination, Failure, Host, LoopbackHttp, Origin, Response,
    Step, Transport,
};

const HTTPS_PORT: u16 = 443;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Loopback HTTP, plus HTTPS to one confirmed host when built with `https`.
#[derive(Default)]
pub struct Http {
    loopback: LoopbackHttp,
    remote: Option<(Host, reqwest::Client)>,
}

impl Http {
    /// Whether this build can make HTTPS requests.
    pub const fn https_available() -> bool {
        cfg!(feature = "https")
    }
}

impl Transport for Http {
    async fn send(&mut self, origin: Origin, step: &Step) -> Result<Response, Failure> {
        self.loopback.send(origin, step).await
    }

    fn remote_ready(&self) -> bool {
        Self::https_available()
    }

    async fn send_request(
        &mut self,
        destination: &Destination,
        request: &Request<'_>,
    ) -> Result<Response, Failure> {
        let host = match destination {
            Destination::Loopback(_) => {
                return self.loopback.send_request(destination, request).await
            }
            Destination::Remote(host) => host,
        };
        if !Self::https_available() {
            return Err(Failure::Protocol);
        }
        let url = remote_url(host, request.target()).ok_or(Failure::Protocol)?;
        let client = match &mut self.remote {
            Some((pinned, client)) if pinned == host => &*client,
            slot => &slot.insert((host.clone(), remote_client(host)?)).1,
        };
        exchange(prepare(client, url, request)?).await
    }
}

/// The client for one confirmed host: the shared configuration, HTTPS only,
/// and a resolver that answers for that host alone.
fn remote_client(host: &Host) -> Result<reqwest::Client, Failure> {
    let resolver = PublicDns {
        host: host.as_str().to_owned(),
    };
    build_client(resolver, true)
}

/// `https://<host><target>` on the default port, or `None` if parsing the URL
/// changes it in any way: a different host, a port, userinfo, a fragment or a
/// normalized path.
pub(crate) fn remote_url(host: &Host, target: &str) -> Option<reqwest::Url> {
    if !target.starts_with('/') {
        return None;
    }
    let built = format!("https://{}{target}", host.as_str());
    let url = reqwest::Url::parse(&built).ok()?;
    let same_place = url.scheme() == "https"
        && url.host_str() == Some(host.as_str())
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none();
    (same_place && url.as_str() == built).then_some(url)
}

/// Resolves the confirmed host only, to public addresses only.
struct PublicDns {
    host: String,
}

impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = (name.as_str() == self.host).then(|| self.host.clone());
        Box::pin(public_addresses(host))
    }
}

async fn public_addresses(host: Option<String>) -> Result<reqwest::dns::Addrs, BoxError> {
    let host = host.ok_or_else(|| std::io::Error::other("host not confirmed"))?;
    let found = tokio::net::lookup_host((host.as_str(), HTTPS_PORT)).await?;
    let public: Vec<SocketAddr> = found.filter(|address| is_public(address.ip())).collect();
    if public.is_empty() {
        return Err(std::io::Error::other("no public address").into());
    }
    Ok(Box::new(public.into_iter()))
}

/// Whether `ip` is a public unicast address: not loopback, private, shared,
/// link-local, unique-local, multicast, reserved, documentation, benchmarking,
/// relay anycast or unspecified. IPv6 is limited to global unicast
/// (`2000::/3`) without the transition and special-purpose blocks; an
/// IPv4-mapped address is judged as the IPv4 address it carries.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public_v4(v4),
            None => is_public_v6(v6),
        },
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let special = a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        // 192.88.99.0/24 was the 6to4 relay anycast block and is not routed.
        || (a == 192 && b == 88 && c == 99)
        || (a == 192 && b == 168)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224;
    !special
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [first, second, ..] = ip.segments();
    let global_unicast = first & 0xe000 == 0x2000;
    // 2001::/23 holds Teredo, benchmarking and ORCHID; 2001:db8::/32 and
    // 3fff::/20 are documentation; 2002::/16 is 6to4, which embeds an IPv4
    // address.
    let special = (first == 0x2001 && second < 0x0200)
        || (first == 0x2001 && second == 0x0db8)
        || first == 0x2002
        || (first == 0x3fff && second < 0x1000);
    global_unicast && !special
}

#[cfg(test)]
mod tests {
    use super::*;

    use reqwest::dns::Resolve;

    fn host(raw: &str) -> Host {
        Host::parse(raw).expect("valid host")
    }

    #[test]
    fn remote_urls_are_https_to_the_confirmed_host_on_the_default_port() {
        let url = remote_url(
            &host("api.stripe.com"),
            "/v1/customers?limit=2&email=a%40b.c",
        );
        let url = url.expect("plain target");
        assert_eq!(
            url.as_str(),
            "https://api.stripe.com/v1/customers?limit=2&email=a%40b.c"
        );
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("api.stripe.com"));
        assert_eq!(url.port_or_known_default(), Some(443));
        assert!(remote_url(&host("api.stripe.com"), "/").is_some());
        assert!(remote_url(&host("api.stripe.com"), "/v1/items/a%2Fb/lines").is_some());
    }

    #[test]
    fn targets_that_would_change_the_url_are_refused() {
        let api = host("api.stripe.com");
        let refused = [
            "",
            "v1/customers",
            "@evil.example.com/",
            ":8443/v1",
            ".evil.example.com/",
            "/v1/../admin",
            "/v1/./customers",
            "/v1/%2e%2e/admin",
            "/v1/customers#fragment",
            "/v1/a b",
            "/v1/customers?q=a b",
            "/v1/caf\u{e9}",
            "/v1/customers\r\nHost: evil.example.com",
            "/v1\\customers",
        ];
        for target in refused {
            assert!(remote_url(&api, target).is_none(), "{target:?}");
        }
    }

    #[test]
    fn only_public_unicast_addresses_are_public() {
        let public = [
            "1.1.1.1",
            "8.8.8.8",
            "54.187.174.169",
            "100.63.255.255",
            "100.128.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.1",
            "198.17.255.255",
            "198.20.0.0",
            "192.88.98.255",
            "192.88.100.0",
            "223.255.255.255",
            "3ffe::1",
            "3fff:1000::1",
            "2606:4700:4700::1111",
            "2a00:1450:4001:81b::200e",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ];
        for address in public {
            assert!(is_public(address.parse().expect("address")), "{address}");
        }
        let not_public = [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.88.99.1",
            "192.88.99.255",
            "192.168.0.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "239.255.255.255",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::7f00:1",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "fec0::1",
            "ff02::1",
            "2001::1",
            "2001:2::1",
            "2001:10::1",
            "2001:db8::1",
            "2002:7f00:1::1",
            "3fff::1",
            "3fff:fff:ffff::1",
            "4000::1",
        ];
        for address in not_public {
            assert!(!is_public(address.parse().expect("address")), "{address}");
        }
    }

    #[tokio::test]
    async fn the_resolver_answers_for_the_confirmed_host_only() {
        let resolver = PublicDns {
            host: "api.stripe.com".to_owned(),
        };
        // Refused from the name alone: no lookup is made for another host.
        for other in [
            "evil.example.com",
            "api.stripe.com.evil.example.com",
            "localhost",
        ] {
            let name = other.parse().expect("DNS name");
            let error = resolver.resolve(name).await.err().expect("refused");
            assert_eq!(error.to_string(), "host not confirmed", "{other}");
        }
    }

    #[tokio::test]
    async fn a_confirmed_name_that_resolves_to_loopback_is_never_contacted() {
        // `localhost` resolves on the machine itself, without the network. It
        // stands in for a confirmed public name that points at an internal
        // address.
        let resolver = PublicDns {
            host: "localhost".to_owned(),
        };
        let name = "localhost".parse().expect("DNS name");
        let error = resolver.resolve(name).await.err().expect("refused");
        assert_eq!(error.to_string(), "no public address");
    }

    #[tokio::test]
    async fn the_remote_client_refuses_plain_http_before_connecting() {
        // An address literal needs no lookup, so nothing here leaves the
        // machine even if the client were to accept the URL.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("loopback port");
        let url = format!("http://{}/", listener.local_addr().expect("address"));
        let client = remote_client(&host("api.fixture.test")).expect("client");
        let error = client.get(url).send().await.expect_err("plain HTTP");
        assert!(error.is_builder(), "refused as a URL, not as a connection");
        assert!(!error.is_connect() && !error.is_timeout());
        let waited = std::time::Duration::from_millis(100);
        let connected = tokio::time::timeout(waited, listener.accept()).await;
        assert!(connected.is_err(), "no connection was opened");
    }

    #[tokio::test]
    async fn a_build_without_https_never_sends_a_remote_request() {
        let mut http = Http::default();
        assert_eq!(http.remote_ready(), cfg!(feature = "https"));
        if Http::https_available() {
            return;
        }
        let contract = br#"{"version": 2, "id": "c", "target": "local-demo",
            "steps": [{"id": "s", "method": "GET", "path": "/",
                       "assertions": [{"op": "status_is", "expected": 200}]}]}"#;
        let contract = briven_contract::parse_versioned(contract).expect("fixture is valid");
        let captures = briven_contract::assertions::Captures::new();
        let step = &contract.steps()[0];
        let request = crate::request::build(step, &captures, None, None).expect("builds");
        let destination = Destination::Remote(host("api.example.com"));
        let failure = http.send_request(&destination, &request).await.err();
        assert_eq!(failure, Some(Failure::Protocol));
    }
}
