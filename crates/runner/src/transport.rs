//! Only a validated destination and a validated step or request can reach a transport.
//!
//! Format v1 steps travel as [`Step`] to a loopback [`Origin`], exactly as in
//! v0.1. Format v2 steps travel as a [`Request`] to a [`Destination`]: a
//! loopback origin, or one HTTPS host that the contract declared and the
//! caller confirmed. Both paths share one client configuration: no proxy, no
//! redirect, no retry, no connection reuse, a five-second request limit and a
//! 256 KiB response cap enforced while streaming.
use briven_contract::validation::Method;
pub use briven_contract::validation::Step;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::request::Request;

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

/// A remote host name: a lowercase DNS name with at least two labels, as
/// accepted by [`briven_contract::v2::is_host`]. Never an IP address, and
/// never carries a scheme, port, path or userinfo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host(String);

impl Host {
    pub fn parse(raw: &str) -> Option<Self> {
        briven_contract::v2::is_host(raw).then(|| Self(raw.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where the requests of a run go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// Plain HTTP to a literal loopback origin.
    Loopback(Origin),
    /// HTTPS on port 443 to the host the contract declares in `allow_hosts`
    /// and the caller confirmed.
    Remote(Host),
}

pub struct Response {
    pub status: u16,
    pub bytes: Vec<u8>,
}

/// Why a step could not be executed. Messages are fixed and carry no data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Connection,
    Timeout,
    Deadline,
    BodyLimit,
    Protocol,
    Cancelled,
    /// A captured value needed by the request is missing, is not a string or
    /// an integer, or cannot be placed safely in the path, query or form.
    CaptureUnusable,
    /// A paginated step could not find the cursor for its next page.
    Cursor,
    /// A paginated step reached `max_pages` before the list ended.
    PageLimit,
    /// The request would carry the credential somewhere other than the
    /// `Authorization` header: in its path, query, another header or its body.
    SecretInRequest,
}

impl Failure {
    /// Every failure. A reader of stored results uses it to recognize the
    /// fixed texts of this format and to repeat nothing else.
    pub const ALL: [Self; 10] = [
        Self::Connection,
        Self::Timeout,
        Self::Deadline,
        Self::BodyLimit,
        Self::Protocol,
        Self::Cancelled,
        Self::CaptureUnusable,
        Self::Cursor,
        Self::PageLimit,
        Self::SecretInRequest,
    ];

    pub fn message(self) -> &'static str {
        match self {
            Self::Connection => "connection failed",
            Self::Timeout => "request timed out",
            Self::Deadline => "run deadline exceeded",
            Self::BodyLimit => "response exceeds 256 KiB",
            Self::Protocol => "HTTP exchange failed",
            Self::Cancelled => "run cancelled",
            Self::CaptureUnusable => "captured value unusable in request",
            Self::Cursor => "pagination cursor unavailable",
            Self::PageLimit => "page limit exceeded",
            Self::SecretInRequest => {
                "request would carry the secret outside the Authorization header"
            }
        }
    }
}

/// One attempt. Dropping the future must stop outstanding work.
pub trait Transport {
    /// Sends one step of a format v1 contract to a loopback origin.
    fn send(
        &mut self,
        origin: Origin,
        step: &Step,
    ) -> impl std::future::Future<Output = Result<Response, Failure>>;

    /// Whether this transport can reach a [`Destination::Remote`] host over
    /// HTTPS with certificate verification. A run is rejected before any
    /// request, and before its secret is read, unless this is true. The
    /// default is `false`, so a transport written for v1 never goes remote.
    fn remote_ready(&self) -> bool {
        false
    }

    /// Sends one request of a format v2 contract. The default refuses, so a
    /// transport written for v1 fails closed and never sees a secret used.
    fn send_request(
        &mut self,
        destination: &Destination,
        request: &Request<'_>,
    ) -> impl std::future::Future<Output = Result<Response, Failure>> {
        let _ = (destination, request);
        std::future::ready(Err(Failure::Protocol))
    }
}

// An IP literal never needs a resolver. Fail closed if the connector asks anyway.
struct NoDns;
impl reqwest::dns::Resolve for NoDns {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async { Err(std::io::Error::other("DNS disabled").into()) })
    }
}

/// The one client configuration. No ambient proxy, redirect, retry, referer or
/// connection reuse; TLS settings are never touched, so certificate and host
/// name verification stay at the HTTP client's defaults.
pub(crate) fn build_client<R>(resolver: R, https_only: bool) -> Result<reqwest::Client, Failure>
where
    R: reqwest::dns::Resolve + 'static,
{
    reqwest::Client::builder()
        .no_proxy()
        .http1_only()
        .pool_max_idle_per_host(0)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .https_only(https_only)
        .dns_resolver(std::sync::Arc::new(resolver))
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .map_err(|_| Failure::Protocol)
}

/// Applies a v2 request to a client. The credential becomes a sensitive
/// header value, which the HTTP stack leaves out of its own debug output.
///
/// A POST without body bytes says so with `Content-Length: 0`, which the HTTP
/// stack does not add by itself and some servers require.
pub(crate) fn prepare(
    client: &reqwest::Client,
    url: reqwest::Url,
    request: &Request<'_>,
) -> Result<reqwest::RequestBuilder, Failure> {
    use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};
    let mut builder = match request.method() {
        Method::Get => client.get(url),
        Method::Post => client.post(url),
    };
    for (name, value) in request.headers() {
        builder = builder.header(*name, *value);
    }
    if let Some(secret) = request.bearer() {
        let bearer = format!("Bearer {}", secret.expose());
        let mut value = HeaderValue::from_str(&bearer).map_err(|_| Failure::Protocol)?;
        value.set_sensitive(true);
        builder = builder.header(AUTHORIZATION, value);
    }
    if let Some(body) = request.body() {
        builder = builder
            .header(CONTENT_TYPE, body.content_type())
            .body(body.bytes().to_vec());
    }
    let empty = request.body().is_none_or(|body| body.bytes().is_empty());
    if request.method() == Method::Post && empty {
        builder = builder.header(CONTENT_LENGTH, HeaderValue::from_static("0"));
    }
    Ok(builder)
}

/// Sends a prepared request and reads the response under the size cap.
pub(crate) async fn exchange(request: reqwest::RequestBuilder) -> Result<Response, Failure> {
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

/// Build lazily after validation. No ambient proxy, redirect, retry or connection reuse.
///
/// Loopback only: it resolves no names and refuses [`Destination::Remote`].
#[derive(Default)]
pub struct LoopbackHttp(Option<reqwest::Client>);

impl LoopbackHttp {
    fn client(&mut self) -> Result<&reqwest::Client, Failure> {
        match &mut self.0 {
            Some(client) => Ok(client),
            empty => Ok(empty.insert(build_client(NoDns, false)?)),
        }
    }
}

impl Transport for LoopbackHttp {
    async fn send(&mut self, origin: Origin, step: &Step) -> Result<Response, Failure> {
        let client = self.client()?;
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
        exchange(request).await
    }

    async fn send_request(
        &mut self,
        destination: &Destination,
        request: &Request<'_>,
    ) -> Result<Response, Failure> {
        let Destination::Loopback(origin) = destination else {
            return Err(Failure::Protocol);
        };
        let url = format!("http://{}{}", origin.address(), request.target());
        let url = reqwest::Url::parse(&url).map_err(|_| Failure::Protocol)?;
        exchange(prepare(self.client()?, url, request)?).await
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request;
    use crate::secret::Secret;
    use briven_contract::assertions::Captures;
    use briven_contract::parse_versioned;
    use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE};
    use serde_json::{json, Value};

    /// What `prepare` hands to the HTTP client for the only step of a contract.
    fn prepared(step: Value, secret: Option<&Secret>) -> reqwest::Request {
        let contract = json!({"version": 2, "id": "c", "target": "local-demo", "steps": [step]});
        let bytes = serde_json::to_vec(&contract).expect("serializable");
        let contract = parse_versioned(&bytes).expect("fixture is valid");
        let step = &contract.steps()[0];
        let request = request::build(step, &Captures::new(), secret, None).expect("builds");
        let client = build_client(NoDns, false).expect("client");
        let url = reqwest::Url::parse("http://127.0.0.1:9/x").expect("url");
        let builder = prepare(&client, url, &request).expect("prepared");
        builder.build().expect("request")
    }

    /// The position of a failure in [`Failure::ALL`]. The match has no
    /// wildcard, so a new failure does not compile until it is placed here.
    fn position(failure: Failure) -> usize {
        match failure {
            Failure::Connection => 0,
            Failure::Timeout => 1,
            Failure::Deadline => 2,
            Failure::BodyLimit => 3,
            Failure::Protocol => 4,
            Failure::Cancelled => 5,
            Failure::CaptureUnusable => 6,
            Failure::Cursor => 7,
            Failure::PageLimit => 8,
            Failure::SecretInRequest => 9,
        }
    }

    #[test]
    fn all_lists_every_failure_once_with_a_distinct_text() {
        for (index, failure) in Failure::ALL.into_iter().enumerate() {
            assert_eq!(position(failure), index);
        }
        let mut texts: Vec<&str> = Failure::ALL.iter().map(|f| f.message()).collect();
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), 10);
    }

    fn step(method: &str, extra: Value) -> Value {
        let mut step = json!({"id": "only", "method": method, "path": "/x",
            "assertions": [{"op": "status_is", "expected": 200}]});
        let extra = extra.as_object().expect("object").clone();
        step.as_object_mut().expect("object").extend(extra);
        step
    }

    #[tokio::test]
    async fn the_credential_is_a_sensitive_header_that_debug_output_leaves_out() {
        let secret = Secret::fixture("tok-PLANTEDfixtureVALUE");
        let request = prepared(step("GET", json!({})), Some(&secret));
        let value = request.headers().get(AUTHORIZATION).expect("authorization");
        assert_eq!(value.to_str().ok(), Some("Bearer tok-PLANTEDfixtureVALUE"));
        assert!(value.is_sensitive());
        let shown = format!("{request:?} {:?} {value:?}", request.headers());
        assert!(!shown.contains("PLANTED"), "{shown}");
        // Without `auth` there is no such header at all.
        let request = prepared(step("GET", json!({})), None);
        assert!(request.headers().get(AUTHORIZATION).is_none());
    }

    #[tokio::test]
    async fn a_post_without_body_bytes_declares_an_empty_body() {
        let length = |request: &reqwest::Request| {
            let value = request.headers().get(CONTENT_LENGTH)?;
            Some(value.to_str().expect("text").to_owned())
        };
        let bodiless = prepared(step("POST", json!({})), None);
        assert_eq!(length(&bodiless).as_deref(), Some("0"));
        assert!(bodiless.headers().get(CONTENT_TYPE).is_none());
        // A body with bytes is measured by the HTTP client, as before.
        let form = json!({"form": [{"name": "a", "value": "1"}]});
        let with_form = prepared(step("POST", form), None);
        assert_eq!(length(&with_form), None);
        let body = with_form.body().and_then(|body| body.as_bytes());
        assert_eq!(body, Some(&b"a=1"[..]));
        let with_json = prepared(step("POST", json!({"json": {}})), None);
        assert_eq!(length(&with_json), None);
        // A GET never declares a body.
        let get = prepared(step("GET", json!({})), None);
        assert_eq!(length(&get), None);
    }
}
