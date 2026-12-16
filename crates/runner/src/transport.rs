//! Only a validated origin and contract step can reach a transport.
pub use invariant_contract::validation::Step;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
pub const DEFAULT_ORIGIN: &str = "http://127.0.0.1:8089";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin(SocketAddr);

impl Origin {
    // Check spelling before URL parsing can normalize alternate IP representations.
    pub fn parse(raw: &str) -> Option<Self> {
        let (host, port) = raw.strip_prefix("http://")?.rsplit_once(':')?;
        let ip = match host {
            "127.0.0.1" => IpAddr::V4(Ipv4Addr::LOCALHOST),
            "[::1]" => IpAddr::V6(Ipv6Addr::LOCALHOST),
            _ => return None,
        };
        // Canonical decimal only: no sign, no leading zero (an alternate spelling).
        if !port.bytes().all(|b| b.is_ascii_digit()) || port.starts_with('0') {
            return None;
        }
        let port = port.parse::<u16>().ok()?;
        (port != 0).then(|| Self(SocketAddr::new(ip, port)))
    }

    pub fn address(self) -> SocketAddr {
        self.0
    }
}

pub struct Response {
    pub status: u16,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Connection,
    Timeout,
    Deadline,
    BodyLimit,
    Protocol,
    Cancelled,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Connection => "connection failed",
            Self::Timeout => "request timed out",
            Self::Deadline => "run deadline exceeded",
            Self::BodyLimit => "response exceeds 256 KiB",
            Self::Protocol => "HTTP exchange failed",
            Self::Cancelled => "run cancelled",
        }
    }
}

/// One attempt. Dropping the future must stop outstanding work.
pub trait Transport {
    fn send(
        &mut self,
        origin: Origin,
        step: &Step,
    ) -> impl std::future::Future<Output = Result<Response, Failure>>;
}

// An IP literal never needs a resolver. Fail closed if the connector asks anyway.
struct NoDns;
impl reqwest::dns::Resolve for NoDns {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async { Err(std::io::Error::other("DNS disabled").into()) })
    }
}

/// Build lazily after validation. No ambient proxy, redirect, retry or connection reuse.
#[derive(Default)]
pub struct LoopbackHttp(Option<reqwest::Client>);

impl Transport for LoopbackHttp {
    async fn send(&mut self, origin: Origin, step: &Step) -> Result<Response, Failure> {
        use invariant_contract::validation::Method;
        let client = match &self.0 {
            Some(client) => client,
            None => self.0.insert(
                reqwest::Client::builder()
                    .no_proxy()
                    .http1_only()
                    .pool_max_idle_per_host(0)
                    .redirect(reqwest::redirect::Policy::none())
                    .retry(reqwest::retry::never())
                    .dns_resolver(std::sync::Arc::new(NoDns))
                    .timeout(std::time::Duration::from_secs(5))
                    .build()
                    .map_err(|_| Failure::Protocol)?,
            ),
        };
        let url = format!("http://{}{}", origin.address(), step.path());
        let mut request = match step.method() {
            Method::Get => client.get(url),
            Method::Post => client.post(url),
        };
        if let Some(value) = step.json() {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(serde_json::to_vec(value).map_err(|_| Failure::Protocol)?);
        }
        let mut response = request.send().await.map_err(http_failure)?;
        if response
            .content_length()
            .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
        {
            return Err(Failure::BodyLimit);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(http_failure)? {
            if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
                return Err(Failure::BodyLimit);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Response {
            status: response.status().as_u16(),
            bytes,
        })
    }
}

fn http_failure(error: reqwest::Error) -> Failure {
    if error.is_timeout() {
        Failure::Timeout
    } else if error.is_connect() {
        Failure::Connection
    } else {
        Failure::Protocol
    }
}
