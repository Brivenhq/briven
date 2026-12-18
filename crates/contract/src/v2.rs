//! Contract format v2: the v1 grammar plus what a real API needs.
//!
//! Format v2 adds request headers, query parameters, form bodies, one
//! environment-backed bearer credential, captured values in later requests,
//! cursor and page-number pagination, the `json_items_unique` operator and an opt-in `remote`
//! target. It keeps every v1 rule: strict JSON objects, unknown fields
//! rejected at every level, explicit `null` rejected for optional fields,
//! fixed limits, and issues that never echo raw input.
//!
//! Three rules keep secrets out of contract files:
//!
//! - The only credential is `auth`, and it holds the *name* of an environment
//!   variable, never a value.
//! - `Authorization`, `Cookie` and `Proxy-Authorization` can never be set as
//!   literal headers.
//! - A key marker such as `sk_test_` or `github_pat_` is rejected wherever a contract holds
//!   free text ([`holds_key_marker`]): identifiers, paths, parameter names,
//!   pointers and expected values. Literal header, query, form and JSON body
//!   values are also rejected when they start with an HTTP authentication
//!   scheme ([`looks_like_credential`]). This catches obvious mistakes; it is
//!   not a secret scanner.
//!
//! Nothing in this module performs I/O or reads the environment.

use std::fmt;

use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::pointer::JsonPointer;
use crate::validation::{
    check_size, forbid, is_slug, parse_pointer, present, require, serde_issue, status_code,
    Assertion, Capture, Contract, IssueKind, Issues, Method, Object, RawCapture, Step,
    ValidationError, MAX_ASSERTIONS, MAX_PATH_BYTES, MAX_STEPS,
};
use crate::{FORMAT_VERSION_2, LOCAL_DEMO_TARGET, REMOTE_TARGET};

/// Maximum number of names in `allow_headers`, and of headers in one step.
pub const MAX_HEADERS: usize = 8;
/// Maximum header name length in bytes.
pub const MAX_HEADER_NAME_BYTES: usize = 64;
/// Maximum header value length in bytes.
pub const MAX_HEADER_VALUE_BYTES: usize = 256;
/// Maximum number of query parameters in one step.
pub const MAX_QUERY_PARAMS: usize = 16;
/// Maximum number of form fields in one step.
pub const MAX_FORM_FIELDS: usize = 32;
/// Maximum query or form name length in bytes.
pub const MAX_PARAM_NAME_BYTES: usize = 128;
/// Maximum literal query or form value length in bytes.
pub const MAX_PARAM_VALUE_BYTES: usize = 1024;
/// Maximum number of `path_params` entries in one step.
pub const MAX_PATH_PARAMS: usize = 4;
/// Maximum placeholder name length in bytes.
pub const MAX_PLACEHOLDER_BYTES: usize = 32;
/// Maximum number of `json_set` entries in one step.
pub const MAX_JSON_SETS: usize = 8;
/// Hard cap on the pages one paginated step may fetch.
pub const MAX_PAGES: u8 = 20;
/// Hard cap on the requests one run may send, counted before any is sent.
pub const MAX_RUN_REQUESTS: usize = 50;
/// Maximum number of `from` entries of `json_items_unique`.
pub const MAX_ITEM_SOURCES: usize = 9;
/// Largest `expected_count` of `json_items_unique`.
pub const MAX_EXPECTED_COUNT: u64 = 100_000;
/// Maximum host name length in bytes.
pub const MAX_HOST_BYTES: usize = 253;
/// Maximum environment variable name length in bytes.
pub const MAX_ENV_NAME_BYTES: usize = 64;

/// Header names, in lowercase, that a contract can never set, even when
/// `allow_headers` lists them.
pub const BLOCKED_HEADERS: &[&str] = &[
    // Set by the runner or the HTTP client.
    "host",
    "content-length",
    "content-type",
    // Hop-by-hop headers (RFC 9110 section 7.6.1 and the legacy names).
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    // Credentials: only `auth` sends one, and never from a literal.
    "authorization",
    "cookie",
    "set-cookie",
    // Would change the body framing or encoding the runner relies on.
    "expect",
    "accept-encoding",
    "content-encoding",
    // Would ask the server to treat the request as another method than the
    // GET or POST the contract declares.
    "x-http-method-override",
    "x-http-method",
    "x-method-override",
];

/// Lowercase markers of a credential in a literal value.
const CREDENTIAL_MARKERS: &[&str] = &[
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "whsec_",
    "github_pat_",
];
/// The letter after `gh` in the prefix of a GitHub token: `ghp_`, `gho_`,
/// `ghu_`, `ghs_` and `ghr_`.
const GITHUB_TOKEN_KINDS: &[u8] = b"pousr";
/// How many letters or digits must follow such a prefix for text to count as
/// a token. A token has 36; a word that happens to end in `ghs_` has none.
/// The runner uses the same number to find a token inside a longer
/// credential value.
pub const GITHUB_TOKEN_MIN_BODY: usize = 20;
/// Lowercase HTTP authentication scheme prefixes of a literal value.
const CREDENTIAL_SCHEMES: &[&str] = &["bearer ", "basic "];

/// Where a contract's requests go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    LocalDemo,
    Remote { host: String },
}

/// The credential of a contract: a bearer token read from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Auth {
    env: String,
}

impl Auth {
    /// The name of the environment variable that holds the token. The token
    /// itself is never part of a contract.
    pub fn env(&self) -> &str {
        &self.env
    }
}

/// A literal request header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    name: String,
    value: String,
}

impl Header {
    /// The header name in lowercase.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The literal header value.
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// One query parameter or form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    name: String,
    value: ParamValue,
}

impl Param {
    /// The parameter name, not yet percent-encoded.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the value comes from.
    pub fn value(&self) -> &ParamValue {
        &self.value
    }

    /// The capture this parameter reads, if its value is captured.
    pub fn capture(&self) -> Option<&Capture> {
        match &self.value {
            ParamValue::Literal(_) => None,
            ParamValue::Capture(capture) => Some(capture),
        }
    }
}

/// The value of a query parameter or form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamValue {
    /// A literal from the contract, not yet percent-encoded.
    Literal(String),
    /// A string or integer captured from an earlier step.
    Capture(Capture),
}

/// One segment of a request path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// Literal text that needs no encoding.
    Literal(String),
    /// A `{name}` placeholder filled with a string or integer captured from an
    /// earlier step.
    Capture(Capture),
}

impl Segment {
    /// The capture this segment reads, if it is a placeholder.
    pub fn capture(&self) -> Option<&Capture> {
        match self {
            Self::Literal(_) => None,
            Self::Capture(capture) => Some(capture),
        }
    }
}

/// A location in the JSON request body that receives a captured value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonSet {
    pointer: JsonPointer,
    from: Capture,
}

impl JsonSet {
    /// The location in the JSON body; it exists and is never the root.
    pub fn pointer(&self) -> &JsonPointer {
        &self.pointer
    }

    /// The captured value that replaces it, with its JSON type kept.
    pub fn source(&self) -> &Capture {
        &self.from
    }
}

/// Pagination of a GET step, by cursor or by page number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paginate {
    cursor: Cursor,
    cursor_param: String,
    has_more: Option<JsonPointer>,
    max_pages: u8,
}

impl Paginate {
    /// Where the cursor for the next page is read from.
    pub fn cursor(&self) -> &Cursor {
        &self.cursor
    }

    /// The query parameter that carries the cursor from the second page on,
    /// or the page number on every page, the first included.
    pub fn cursor_param(&self) -> &str {
        &self.cursor_param
    }

    /// A pointer to a boolean that says whether another page exists.
    pub fn has_more(&self) -> Option<&JsonPointer> {
        self.has_more.as_ref()
    }

    /// The hard cap on pages: 1 to [`MAX_PAGES`].
    pub fn max_pages(&self) -> u8 {
        self.max_pages
    }
}

/// Where a paginated step finds the cursor for its next page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cursor {
    /// A value in the response body, such as `/next_cursor`.
    Pointer(JsonPointer),
    /// The `key` of the last element of the array at `items`.
    LastItem {
        items: JsonPointer,
        key: JsonPointer,
    },
    /// No value from the response: pages are numbered from 1, and the list
    /// ends with the first page whose array at `items` is empty.
    PageNumber { items: JsonPointer },
}

/// The expected number of distinct items of `json_items_unique`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemCount {
    /// A literal from 0 to [`MAX_EXPECTED_COUNT`].
    Literal(u64),
    /// A non-negative integer captured from an earlier step.
    Capture(Capture),
}

/// A present field must hold a `T`; an explicit `null` is a wrong type.
fn given<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContract {
    version: u64,
    id: String,
    target: String,
    #[serde(default, deserialize_with = "given")]
    allow_hosts: Option<Vec<String>>,
    #[serde(default, deserialize_with = "given")]
    auth: Option<Object<RawAuth>>,
    #[serde(default, deserialize_with = "given")]
    allow_headers: Option<Vec<String>>,
    steps: Vec<Object<RawStep>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAuth {
    scheme: String,
    token: Object<RawSecret>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSecret {
    env: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStep {
    id: String,
    method: String,
    path: String,
    #[serde(default, deserialize_with = "given")]
    path_params: Option<Vec<Object<RawPathParam>>>,
    #[serde(default, deserialize_with = "given")]
    headers: Option<Vec<Object<RawHeader>>>,
    #[serde(default, deserialize_with = "given")]
    query: Option<Vec<Object<RawParam>>>,
    #[serde(default, deserialize_with = "present")]
    json: Option<Value>,
    #[serde(default, deserialize_with = "given")]
    json_set: Option<Vec<Object<RawJsonSet>>>,
    #[serde(default, deserialize_with = "given")]
    form: Option<Vec<Object<RawParam>>>,
    #[serde(default, deserialize_with = "given")]
    paginate: Option<Object<RawPaginate>>,
    assertions: Vec<Object<RawAssertion>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPathParam {
    name: String,
    from: Object<RawCapture>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHeader {
    name: String,
    value: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawParam {
    name: String,
    #[serde(default, deserialize_with = "given")]
    value: Option<String>,
    #[serde(default, deserialize_with = "given")]
    from: Option<Object<RawCapture>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJsonSet {
    pointer: String,
    from: Object<RawCapture>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPaginate {
    cursor: Object<RawCursor>,
    cursor_param: String,
    #[serde(default, deserialize_with = "given")]
    has_more: Option<String>,
    max_pages: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCursor {
    #[serde(default, deserialize_with = "given")]
    pointer: Option<String>,
    #[serde(default, deserialize_with = "given")]
    last_item: Option<Object<RawLastItem>>,
    #[serde(default, deserialize_with = "given")]
    page_number: Option<Object<RawPageNumber>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLastItem {
    items: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPageNumber {
    items: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAssertion {
    op: String,
    #[serde(default, deserialize_with = "present")]
    expected: Option<Value>,
    #[serde(default, deserialize_with = "given")]
    pointer: Option<String>,
    #[serde(default, deserialize_with = "given")]
    from: Option<RawFrom>,
    #[serde(default, deserialize_with = "given")]
    key: Option<String>,
    #[serde(default, deserialize_with = "present")]
    expected_count: Option<Value>,
    #[serde(default, deserialize_with = "given")]
    count_from: Option<Object<RawCapture>>,
}

/// `from` is one capture for `json_equals_capture` and a list of captures for
/// `json_items_unique`. Which shape an operator accepts is checked later.
enum RawFrom {
    One(RawCapture),
    Many(Vec<Object<RawCapture>>),
}

impl<'de> Deserialize<'de> for RawFrom {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(RawFromVisitor)
    }
}

struct RawFromVisitor;

impl<'de> Visitor<'de> for RawFromVisitor {
    type Value = RawFrom;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a capture object or an array of capture objects")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<RawFrom, A::Error> {
        RawCapture::deserialize(MapAccessDeserializer::new(map)).map(RawFrom::One)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<RawFrom, A::Error> {
        Vec::deserialize(SeqAccessDeserializer::new(seq)).map(RawFrom::Many)
    }
}

/// What a step may refer to: the step ids in order, which of them paginate,
/// its own position, and the lowercase names in `allow_headers`.
struct Scope<'a> {
    ids: &'a [String],
    paginated: &'a [bool],
    index: usize,
    allowed: &'a [String],
}

/// Parses and fully validates untrusted contract bytes in format v2.
pub(crate) fn parse(bytes: &[u8]) -> Result<Contract, ValidationError> {
    check_size(bytes)?;
    let raw = match serde_json::from_slice::<Object<RawContract>>(bytes) {
        Ok(raw) => raw.into_inner(),
        Err(error) => return Err(ValidationError::single(serde_issue(&error))),
    };
    let mut out = Issues::default();
    match check_contract(raw, &mut out) {
        Some(contract) if out.is_empty() => Ok(contract),
        _ => Err(out.finish()),
    }
}

fn check_contract(raw: RawContract, out: &mut Issues) -> Option<Contract> {
    if raw.version != u64::from(FORMAT_VERSION_2) {
        out.at(IssueKind::VersionNotSupported, "/version".to_owned());
    }
    if !is_slug(&raw.id) {
        out.at(IssueKind::InvalidSlug, "/id".to_owned());
    } else {
        flag_key_marker(&raw.id, "/id", out);
    }
    let target = check_target(&raw.target, raw.allow_hosts, out);
    let auth = match raw.auth {
        Some(auth) => check_auth(auth.into_inner(), out).map(Some),
        None => Some(None),
    };
    let listed = raw.allow_headers.unwrap_or_default();
    let allowed: Vec<String> = listed
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let allow_headers = check_allow_headers(&allowed, out);

    let raw_steps: Vec<RawStep> = raw.steps.into_iter().map(Object::into_inner).collect();
    if !(1..=MAX_STEPS).contains(&raw_steps.len()) {
        out.at(IssueKind::StepCount, "/steps".to_owned());
    }
    if worst_case_requests(&raw_steps) > MAX_RUN_REQUESTS as u64 {
        out.at(IssueKind::RequestBudget, "/steps".to_owned());
    }
    let ids: Vec<String> = raw_steps.iter().map(|step| step.id.clone()).collect();
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].contains(id) {
            out.at(IssueKind::DuplicateStepId, format!("/steps/{index}/id"));
        }
    }
    let paginated: Vec<bool> = raw_steps
        .iter()
        .map(|step| step.paginate.is_some())
        .collect();
    let mut steps = Vec::with_capacity(ids.len());
    for (index, step) in raw_steps.into_iter().enumerate() {
        let scope = Scope {
            ids: &ids,
            paginated: &paginated,
            index,
            allowed: &allowed,
        };
        steps.push(check_step(step, &scope, out));
    }
    let steps: Option<Vec<Step>> = steps.into_iter().collect();
    Some(Contract {
        version: FORMAT_VERSION_2,
        id: raw.id,
        target: target?,
        auth: auth?,
        allow_headers: allow_headers?,
        steps: steps?,
    })
}

/// One request per step, or `max_pages` for a paginated step. An out-of-range
/// `max_pages` is reported on its own, so it counts as the cap here.
fn worst_case_requests(steps: &[RawStep]) -> u64 {
    let pages = |step: &RawStep| match &step.paginate {
        Some(paginate) => paginate.0.max_pages.clamp(1, u64::from(MAX_PAGES)),
        None => 1,
    };
    steps.iter().map(pages).sum()
}

fn check_target(target: &str, hosts: Option<Vec<String>>, out: &mut Issues) -> Option<Target> {
    let location = "/allow_hosts".to_owned();
    match target {
        LOCAL_DEMO_TARGET => {
            if hosts.is_some() {
                out.at(IssueKind::HostsNotAllowed, location);
                return None;
            }
            Some(Target::LocalDemo)
        }
        REMOTE_TARGET => {
            let Some(hosts) = hosts else {
                out.at(IssueKind::HostsRequired, location);
                return None;
            };
            let mut usable = hosts.len() == 1;
            if !usable {
                out.at(IssueKind::HostCount, location);
            }
            for (index, host) in hosts.iter().enumerate() {
                if !is_host(host) {
                    out.at(IssueKind::InvalidHost, format!("/allow_hosts/{index}"));
                    usable = false;
                }
            }
            let host = hosts.into_iter().next().filter(|_| usable)?;
            Some(Target::Remote { host })
        }
        _ => {
            out.at(IssueKind::InvalidTargetV2, "/target".to_owned());
            None
        }
    }
}

fn check_auth(raw: RawAuth, out: &mut Issues) -> Option<Auth> {
    let scheme = raw.scheme == "bearer";
    if !scheme {
        out.at(IssueKind::UnsupportedAuthScheme, "/auth/scheme".to_owned());
    }
    let env = raw.token.into_inner().env;
    let named = is_env_name(&env);
    if !named {
        out.at(IssueKind::InvalidEnvName, "/auth/token/env".to_owned());
    }
    (scheme && named).then_some(Auth { env })
}

fn check_allow_headers(lowercase: &[String], out: &mut Issues) -> Option<Vec<String>> {
    let mut usable = lowercase.len() <= MAX_HEADERS;
    if !usable {
        out.at(IssueKind::HeaderCount, "/allow_headers".to_owned());
    }
    for (index, name) in lowercase.iter().enumerate() {
        let repeated = lowercase[..index].contains(name);
        let issue = header_name_issue(name, None);
        let issue = issue.or(repeated.then_some(IssueKind::DuplicateHeader));
        if let Some(kind) = issue {
            out.at(kind, format!("/allow_headers/{index}"));
            usable = false;
        }
    }
    usable.then(|| lowercase.to_vec())
}

/// The first problem with a lowercase header name. `allowed` is the contract's
/// allowlist when the name is used by a step.
fn header_name_issue(lowercase: &str, allowed: Option<&[String]>) -> Option<IssueKind> {
    if !is_header_name(lowercase) {
        Some(IssueKind::InvalidHeaderName)
    } else if BLOCKED_HEADERS.contains(&lowercase) {
        Some(IssueKind::BlockedHeader)
    } else if allowed.is_some_and(|names| !names.iter().any(|name| name == lowercase)) {
        Some(IssueKind::HeaderNotAllowed)
    } else {
        None
    }
}

fn check_step(raw: RawStep, scope: &Scope, out: &mut Issues) -> Option<Step> {
    let base = format!("/steps/{}", scope.index);
    let mut marked = false;
    if !is_slug(&raw.id) {
        out.at(IssueKind::InvalidSlug, format!("{base}/id"));
    } else {
        marked |= flag_key_marker(&raw.id, &format!("{base}/id"), out);
    }
    let method = match raw.method.as_str() {
        "GET" => Some(Method::Get),
        "POST" => Some(Method::Post),
        _ => {
            out.at(IssueKind::UnsupportedMethod, format!("{base}/method"));
            None
        }
    };
    let path_params = raw.path_params.unwrap_or_default();
    let segments = check_path(&base, &raw.path, path_params, scope, out);
    let headers = check_headers(&base, raw.headers.unwrap_or_default(), scope, out);

    let query = raw.query.unwrap_or_default();
    let query_names: Vec<String> = query.iter().map(|entry| entry.0.name.clone()).collect();
    let limit = (MAX_QUERY_PARAMS, IssueKind::QueryCount);
    let query = check_params(&format!("{base}/query"), query, limit, scope, out);

    let get = method == Some(Method::Get);
    let misplaced = get && (raw.json.is_some() || raw.form.is_some());
    if get && raw.json.is_some() {
        out.at(IssueKind::BodyNotAllowed, format!("{base}/json"));
    }
    if get && raw.form.is_some() {
        out.at(IssueKind::FormNotAllowed, format!("{base}/form"));
    }
    let both = raw.json.is_some() && raw.form.is_some();
    if both {
        out.at(IssueKind::BodyConflict, format!("{base}/form"));
    }
    let leaked = raw.json.as_ref().is_some_and(json_has_credential);
    if leaked {
        out.at(IssueKind::LiteralCredential, format!("{base}/json"));
    }
    let json_set = check_json_sets(&base, raw.json_set, raw.json.as_ref(), scope, out);
    let form = match raw.form {
        Some(fields) => {
            let limit = (MAX_FORM_FIELDS, IssueKind::FormCount);
            check_params(&format!("{base}/form"), fields, limit, scope, out).map(Some)
        }
        None => Some(None),
    };
    let paginate = match raw.paginate {
        Some(paginate) => {
            check_paginate(&base, paginate.into_inner(), method, &query_names, out).map(Some)
        }
        None => Some(None),
    };

    if !(1..=MAX_ASSERTIONS).contains(&raw.assertions.len()) {
        out.at(IssueKind::AssertionCount, format!("{base}/assertions"));
    }
    let mut assertions = Vec::with_capacity(raw.assertions.len());
    let raw_assertions = raw.assertions.into_iter().map(Object::into_inner);
    for (position, assertion) in raw_assertions.enumerate() {
        let location = format!("{base}/assertions/{position}");
        assertions.push(check_assertion(&location, assertion, scope, out));
    }
    let assertions: Option<Vec<Assertion>> = assertions.into_iter().collect();
    if misplaced || both || leaked || marked {
        return None;
    }
    Some(Step {
        id: raw.id,
        method: method?,
        path: raw.path,
        segments: segments?,
        headers: headers?,
        query: query?,
        json: raw.json,
        json_set: json_set?,
        form: form?,
        paginate: paginate?,
        assertions: assertions?,
    })
}

enum PathPart {
    Literal(String),
    Placeholder(String),
}

/// Splits a v2 path into literal segments and `{name}` placeholders.
fn parse_path(path: &str) -> Option<Vec<PathPart>> {
    if path.len() > MAX_PATH_BYTES {
        return None;
    }
    let mut parts = Vec::new();
    let mut segments = path.strip_prefix('/')?.split('/').peekable();
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        let braced = segment
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'));
        let part = match braced {
            Some(name) if is_placeholder_name(name) => PathPart::Placeholder(name.to_owned()),
            Some(_) => return None,
            None => {
                let literal = segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
                let dots = segment == "." || segment == "..";
                if !literal || dots || (segment.is_empty() && !last) {
                    return None;
                }
                PathPart::Literal(segment.to_owned())
            }
        };
        parts.push(part);
    }
    Some(parts)
}

fn check_path(
    base: &str,
    path: &str,
    params: Vec<Object<RawPathParam>>,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Vec<Segment>> {
    let mut parts = parse_path(path);
    if parts.is_none() {
        out.at(IssueKind::InvalidPathV2, format!("{base}/path"));
    } else if flag_key_marker(path, &format!("{base}/path"), out) {
        // Literal segments go on the wire and placeholder names are shown by
        // `validate`, so neither may hold a key.
        parts = None;
    }
    let mut usable = params.len() <= MAX_PATH_PARAMS;
    if !usable {
        out.at(IssueKind::PathParamCount, format!("{base}/path_params"));
    }
    let mut bound: Vec<(String, Option<Capture>)> = Vec::with_capacity(params.len());
    for (index, param) in params.into_iter().map(Object::into_inner).enumerate() {
        let at = format!("{base}/path_params/{index}");
        let placeholder =
            |part: &PathPart| matches!(part, PathPart::Placeholder(name) if *name == param.name);
        if bound.iter().any(|(name, _)| *name == param.name) {
            out.at(IssueKind::DuplicatePathParam, format!("{at}/name"));
            usable = false;
        } else if parts
            .as_ref()
            .is_some_and(|parts| !parts.iter().any(placeholder))
        {
            out.at(IssueKind::UnusedPathParam, format!("{at}/name"));
            usable = false;
        }
        let from = param.from.into_inner();
        let capture = check_capture(&format!("{at}/from"), from, scope, out);
        usable &= capture.is_some();
        bound.push((param.name, capture));
    }
    let mut segments = Vec::new();
    let mut unbound = false;
    for part in parts? {
        match part {
            PathPart::Literal(text) => segments.push(Segment::Literal(text)),
            PathPart::Placeholder(name) => {
                match bound.iter().find(|(bound_name, _)| *bound_name == name) {
                    Some((_, Some(capture))) => segments.push(Segment::Capture(capture.clone())),
                    Some((_, None)) => {}
                    None => unbound = true,
                }
            }
        }
    }
    if unbound {
        out.at(IssueKind::UnknownPathParam, format!("{base}/path"));
    }
    (usable && !unbound).then_some(segments)
}

fn check_headers(
    base: &str,
    raw: Vec<Object<RawHeader>>,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Vec<Header>> {
    let list = format!("{base}/headers");
    let mut usable = raw.len() <= MAX_HEADERS;
    if !usable {
        out.at(IssueKind::HeaderCount, list.clone());
    }
    let mut headers: Vec<Header> = Vec::with_capacity(raw.len());
    for (index, header) in raw.into_iter().map(Object::into_inner).enumerate() {
        let at = format!("{list}/{index}");
        let name = header.name.to_ascii_lowercase();
        let repeated = headers.iter().any(|earlier| earlier.name == name);
        let name_issue = header_name_issue(&name, Some(scope.allowed));
        let name_issue = name_issue.or(repeated.then_some(IssueKind::DuplicateHeader));
        if let Some(kind) = name_issue {
            out.at(kind, format!("{at}/name"));
        }
        let value_issue = if !is_header_value(&header.value) {
            Some(IssueKind::InvalidHeaderValue)
        } else if looks_like_credential(&header.value) {
            Some(IssueKind::LiteralCredential)
        } else {
            None
        };
        if let Some(kind) = value_issue {
            out.at(kind, format!("{at}/value"));
        }
        usable &= name_issue.is_none() && value_issue.is_none();
        let value = header.value;
        headers.push(Header { name, value });
    }
    usable.then_some(headers)
}

fn check_params(
    list: &str,
    raw: Vec<Object<RawParam>>,
    (max, too_many): (usize, IssueKind),
    scope: &Scope,
    out: &mut Issues,
) -> Option<Vec<Param>> {
    let within = raw.len() <= max;
    if !within {
        out.at(too_many, list.to_owned());
    }
    let mut params = Vec::with_capacity(raw.len());
    for (index, param) in raw.into_iter().map(Object::into_inner).enumerate() {
        params.push(check_param(&format!("{list}/{index}"), param, scope, out));
    }
    let params: Option<Vec<Param>> = params.into_iter().collect();
    params.filter(|_| within)
}

fn check_param(base: &str, raw: RawParam, scope: &Scope, out: &mut Issues) -> Option<Param> {
    let mut named = is_param_name(&raw.name);
    if !named {
        out.at(IssueKind::InvalidParamName, format!("{base}/name"));
    } else if flag_key_marker(&raw.name, &format!("{base}/name"), out) {
        named = false;
    }
    let value = match (raw.value, raw.from) {
        (Some(value), None) => {
            let issue = if !is_param_value(&value) {
                Some(IssueKind::InvalidParamValue)
            } else if looks_like_credential(&value) {
                Some(IssueKind::LiteralCredential)
            } else {
                None
            };
            match issue {
                Some(kind) => {
                    out.at(kind, format!("{base}/value"));
                    None
                }
                None => Some(ParamValue::Literal(value)),
            }
        }
        (None, Some(from)) => {
            let capture = check_capture(&format!("{base}/from"), from.into_inner(), scope, out);
            capture.map(ParamValue::Capture)
        }
        (Some(_), Some(_)) | (None, None) => {
            out.at(IssueKind::ValueSourceChoice, base.to_owned());
            None
        }
    };
    let value = value?;
    let name = raw.name;
    named.then_some(Param { name, value })
}

fn check_json_sets(
    base: &str,
    raw: Option<Vec<Object<RawJsonSet>>>,
    body: Option<&Value>,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Vec<JsonSet>> {
    let Some(raw) = raw else {
        return Some(Vec::new());
    };
    let list = format!("{base}/json_set");
    let mut usable = true;
    if body.is_none() {
        out.at(IssueKind::JsonSetWithoutJson, list.clone());
        usable = false;
    }
    if raw.len() > MAX_JSON_SETS {
        out.at(IssueKind::JsonSetCount, list.clone());
        usable = false;
    }
    let mut sets: Vec<JsonSet> = Vec::with_capacity(raw.len());
    for (index, entry) in raw.into_iter().map(Object::into_inner).enumerate() {
        let at = format!("{list}/{index}");
        let pointer = plain_pointer(&entry.pointer, format!("{at}/pointer"), out);
        let from = check_capture(&format!("{at}/from"), entry.from.into_inner(), scope, out);
        let placed = pointer.as_ref().is_some_and(|pointer| {
            let exists = body.is_none_or(|body| pointer.resolve(body).is_some());
            let overlaps = |other: &JsonSet| overlap(other.pointer.parts(), pointer.parts());
            !pointer.parts().is_empty() && exists && !sets.iter().any(overlaps)
        });
        if pointer.is_some() && !placed {
            out.at(IssueKind::JsonSetTarget, format!("{at}/pointer"));
        }
        match (pointer, from) {
            (Some(pointer), Some(from)) if placed => sets.push(JsonSet { pointer, from }),
            _ => usable = false,
        }
    }
    usable.then_some(sets)
}

/// Whether one pointer names the other's location or a location inside it.
fn overlap(a: &[String], b: &[String]) -> bool {
    let shared = a.len().min(b.len());
    a[..shared] == b[..shared]
}

fn check_paginate(
    base: &str,
    raw: RawPaginate,
    method: Option<Method>,
    query_names: &[String],
    out: &mut Issues,
) -> Option<Paginate> {
    let at = format!("{base}/paginate");
    let mut usable = true;
    if method == Some(Method::Post) {
        out.at(IssueKind::PaginateNotAllowed, at.clone());
        usable = false;
    }
    let max_pages = u8::try_from(raw.max_pages).ok();
    let max_pages = max_pages.filter(|pages| (1..=MAX_PAGES).contains(pages));
    if max_pages.is_none() {
        out.at(IssueKind::PageCap, format!("{at}/max_pages"));
    }
    if !is_param_name(&raw.cursor_param) {
        out.at(IssueKind::InvalidParamName, format!("{at}/cursor_param"));
        usable = false;
    } else if flag_key_marker(&raw.cursor_param, &format!("{at}/cursor_param"), out) {
        usable = false;
    } else if query_names.contains(&raw.cursor_param) {
        out.at(IssueKind::CursorParamConflict, format!("{at}/cursor_param"));
        usable = false;
    }
    let cursor = raw.cursor.into_inner();
    let cursor = match (cursor.pointer, cursor.last_item, cursor.page_number) {
        (Some(pointer), None, None) => {
            plain_pointer(&pointer, format!("{at}/cursor/pointer"), out).map(Cursor::Pointer)
        }
        (None, Some(item), None) => {
            let item = item.into_inner();
            let items = plain_pointer(&item.items, format!("{at}/cursor/last_item/items"), out);
            let key = plain_pointer(&item.key, format!("{at}/cursor/last_item/key"), out);
            items
                .zip(key)
                .map(|(items, key)| Cursor::LastItem { items, key })
        }
        (None, None, Some(page)) => {
            let at = format!("{at}/cursor/page_number/items");
            plain_pointer(&page.into_inner().items, at, out)
                .map(|items| Cursor::PageNumber { items })
        }
        _ => {
            out.at(IssueKind::CursorChoice, format!("{at}/cursor"));
            None
        }
    };
    let has_more = match raw.has_more {
        Some(pointer) => plain_pointer(&pointer, format!("{at}/has_more"), out).map(Some),
        None => Some(None),
    };
    let paginate = Paginate {
        cursor: cursor?,
        cursor_param: raw.cursor_param,
        has_more: has_more?,
        max_pages: max_pages?,
    };
    usable.then_some(paginate)
}

fn check_assertion(
    base: &str,
    raw: RawAssertion,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Assertion> {
    let RawAssertion {
        op,
        expected,
        pointer,
        from,
        key,
        expected_count,
        count_from,
    } = raw;
    if op != "json_items_unique" {
        forbid(key.is_some(), base, "key", out);
        forbid(expected_count.is_some(), base, "expected_count", out);
        forbid(count_from.is_some(), base, "count_from", out);
    }
    match op.as_str() {
        "status_is" => {
            forbid(pointer.is_some(), base, "pointer", out);
            forbid(from.is_some(), base, "from", out);
            let expected = require(expected, base, "expected", out)?;
            let status = status_code(&expected);
            if status.is_none() {
                out.at(IssueKind::StatusOutOfRange, format!("{base}/expected"));
            }
            Some(Assertion::StatusIs { expected: status? })
        }
        "json_equals" => {
            forbid(from.is_some(), base, "from", out);
            let pointer = required_pointer(pointer, base, out);
            let mut expected = require(expected, base, "expected", out);
            if expected.as_ref().is_some_and(json_holds_key_marker) {
                out.at(IssueKind::LiteralCredential, format!("{base}/expected"));
                expected = None;
            }
            Some(Assertion::JsonEquals {
                pointer: pointer?,
                expected: expected?,
            })
        }
        "json_exists" => {
            forbid(expected.is_some(), base, "expected", out);
            forbid(from.is_some(), base, "from", out);
            let pointer = required_pointer(pointer, base, out)?;
            Some(Assertion::JsonExists { pointer })
        }
        "json_equals_capture" => {
            forbid(expected.is_some(), base, "expected", out);
            let pointer = required_pointer(pointer, base, out);
            let from = match require(from, base, "from", out) {
                Some(RawFrom::One(from)) => {
                    check_capture(&format!("{base}/from"), from, scope, out)
                }
                Some(RawFrom::Many(_)) => {
                    out.at(IssueKind::WrongType, format!("{base}/from"));
                    None
                }
                None => None,
            };
            Some(Assertion::JsonEqualsCapture {
                pointer: pointer?,
                from: from?,
            })
        }
        "json_items_unique" => {
            forbid(expected.is_some(), base, "expected", out);
            let pointer = required_pointer(pointer, base, out);
            let key = require(key, base, "key", out);
            let key = key.and_then(|key| plain_pointer(&key, format!("{base}/key"), out));
            let from = check_item_sources(base, from, scope, out);
            let count = check_item_count(base, expected_count, count_from, scope, out);
            Some(Assertion::JsonItemsUnique {
                pointer: pointer?,
                key: key?,
                from: from?,
                count: count?,
            })
        }
        _ => {
            out.at(IssueKind::UnknownOperator, format!("{base}/op"));
            None
        }
    }
}

fn check_item_sources(
    base: &str,
    from: Option<RawFrom>,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Vec<Capture>> {
    let sources = match from {
        None => return Some(Vec::new()),
        Some(RawFrom::Many(sources)) => sources,
        Some(RawFrom::One(_)) => {
            out.at(IssueKind::WrongType, format!("{base}/from"));
            return None;
        }
    };
    let within = sources.len() <= MAX_ITEM_SOURCES;
    if !within {
        out.at(IssueKind::ItemSourceCount, format!("{base}/from"));
    }
    let mut captures: Vec<Option<Capture>> = Vec::with_capacity(sources.len());
    for (index, source) in sources.into_iter().map(Object::into_inner).enumerate() {
        let at = format!("{base}/from/{index}");
        let mut capture = check_capture(&at, source, scope, out);
        // The same array twice would make every one of its items a duplicate.
        if capture.is_some() && captures.contains(&capture) {
            out.at(IssueKind::DuplicateItemSource, at);
            capture = None;
        }
        captures.push(capture);
    }
    let captures: Option<Vec<Capture>> = captures.into_iter().collect();
    captures.filter(|_| within)
}

fn check_item_count(
    base: &str,
    expected_count: Option<Value>,
    count_from: Option<Object<RawCapture>>,
    scope: &Scope,
    out: &mut Issues,
) -> Option<Option<ItemCount>> {
    match (expected_count, count_from) {
        (None, None) => Some(None),
        (Some(expected), None) => {
            let count = expected
                .as_u64()
                .filter(|count| *count <= MAX_EXPECTED_COUNT);
            if count.is_none() {
                out.at(
                    IssueKind::ItemCountOutOfRange,
                    format!("{base}/expected_count"),
                );
            }
            Some(Some(ItemCount::Literal(count?)))
        }
        (None, Some(from)) => {
            let from = from.into_inner();
            let capture = check_capture(&format!("{base}/count_from"), from, scope, out)?;
            Some(Some(ItemCount::Capture(capture)))
        }
        (Some(_), Some(_)) => {
            out.at(IssueKind::ItemCountChoice, format!("{base}/count_from"));
            None
        }
    }
}

/// Checks a capture source written at `base`: an earlier step that does not
/// paginate, and a valid pointer.
fn check_capture(base: &str, raw: RawCapture, scope: &Scope, out: &mut Issues) -> Option<Capture> {
    let pointer = plain_pointer(&raw.pointer, format!("{base}/pointer"), out);
    let location = format!("{base}/step");
    let issue = match scope.ids.iter().position(|id| *id == raw.step) {
        Some(source) if source >= scope.index => Some(IssueKind::ForwardCapture),
        Some(source) if scope.paginated[source] => Some(IssueKind::CapturePaginated),
        Some(_) => None,
        None => Some(IssueKind::UnknownCaptureStep),
    };
    if let Some(kind) = issue {
        out.at(kind, location);
        return None;
    }
    Some(Capture {
        step: raw.step,
        pointer: pointer?,
    })
}

/// Whether `host` can be a remote target: a lowercase DNS name of at most 253
/// bytes with at least two labels of `[a-z0-9-]`, none starting or ending with
/// `-`, and a final label that starts with a letter. That excludes ports,
/// paths, userinfo, IP addresses, single-label names and trailing dots.
pub fn is_host(host: &str) -> bool {
    if host.len() > MAX_HOST_BYTES {
        return false;
    }
    let label = |label: &str| {
        let bytes = label.as_bytes();
        let hyphen_edge = bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-');
        let allowed = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-';
        (1..=63).contains(&bytes.len()) && !hyphen_edge && bytes.iter().all(allowed)
    };
    let labels: Vec<&str> = host.split('.').collect();
    let lettered = |last: &&str| last.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
    labels.len() >= 2
        && labels.iter().all(|part| label(part))
        && labels.last().is_some_and(lettered)
}

/// Whether `name` matches `[A-Z][A-Z0-9_]{0,63}`.
pub fn is_env_name(name: &str) -> bool {
    match name.as_bytes().split_first() {
        Some((first, rest)) => {
            let tail = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_';
            first.is_ascii_uppercase() && rest.len() < MAX_ENV_NAME_BYTES && rest.iter().all(tail)
        }
        None => false,
    }
}

/// Whether `name` matches `[A-Za-z][A-Za-z0-9-]{0,63}`.
pub fn is_header_name(name: &str) -> bool {
    match name.as_bytes().split_first() {
        Some((first, rest)) => {
            let tail = |b: &u8| b.is_ascii_alphanumeric() || *b == b'-';
            first.is_ascii_alphabetic()
                && rest.len() < MAX_HEADER_NAME_BYTES
                && rest.iter().all(tail)
        }
        None => false,
    }
}

/// Whether `value` is 1 to 256 visible ASCII characters, with spaces allowed
/// inside but not at either end. Control characters, including CR, LF and
/// tab, are never allowed, so a value cannot add a header or a request.
pub fn is_header_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    let edge_space = bytes.first() == Some(&b' ') || bytes.last() == Some(&b' ');
    let within = (1..=MAX_HEADER_VALUE_BYTES).contains(&bytes.len());
    within && !edge_space && bytes.iter().all(|b| (0x20..=0x7e).contains(b))
}

/// Whether `name` is 1 to 128 visible ASCII characters without spaces.
fn is_param_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=MAX_PARAM_NAME_BYTES).contains(&bytes.len()) && bytes.iter().all(u8::is_ascii_graphic)
}

/// Whether `value` is at most 1024 bytes without control characters.
fn is_param_value(value: &str) -> bool {
    value.len() <= MAX_PARAM_VALUE_BYTES && !value.chars().any(char::is_control)
}

/// Whether `name` matches `[a-z][a-z0-9_]{0,31}`.
fn is_placeholder_name(name: &str) -> bool {
    match name.as_bytes().split_first() {
        Some((first, rest)) => {
            let tail = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_';
            first.is_ascii_lowercase()
                && rest.len() < MAX_PLACEHOLDER_BYTES
                && rest.iter().all(tail)
        }
        None => false,
    }
}

/// Whether text holds a key marker anywhere, in any letter case: a
/// Stripe-style marker (`sk_live_`, `sk_test_`, `rk_live_`, `rk_test_`,
/// `whsec_`), the GitHub marker `github_pat_`, or one of GitHub's short token
/// prefixes (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`) followed by at least 20
/// letters or digits.
///
/// Every free-text field of a v2 contract is checked with this, except the
/// name of the `auth` environment variable, which is a name and not a value.
pub fn holds_key_marker(text: &str) -> bool {
    let lowercase = text.to_ascii_lowercase();
    CREDENTIAL_MARKERS
        .iter()
        .any(|marker| lowercase.contains(marker))
        || holds_github_token(lowercase.as_bytes())
}

/// Whether lowercase text holds a short GitHub token prefix followed by at
/// least [`GITHUB_TOKEN_MIN_BODY`] ASCII letters or digits. The prefix alone is
/// not enough: `ghs_` also ends ordinary words.
fn holds_github_token(lowercase: &[u8]) -> bool {
    let body = |start: usize| {
        let rest = lowercase.get(start..).unwrap_or_default();
        rest.iter()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count()
    };
    lowercase.windows(4).enumerate().any(|(start, prefix)| {
        prefix[..2] == *b"gh"
            && GITHUB_TOKEN_KINDS.contains(&prefix[2])
            && prefix[3] == b'_'
            && body(start + 4) >= GITHUB_TOKEN_MIN_BODY
    })
}

/// Whether a literal value looks like a credential: it holds a key marker
/// ([`holds_key_marker`]) or starts with an HTTP authentication scheme
/// (`Bearer `, `Basic `), in any letter case.
///
/// Header, query, form and JSON body values are checked with this. The scheme
/// rule is deliberately blunt: it also refuses an ordinary phrase that starts
/// with one of the two words, such as `Basic plan`.
pub fn looks_like_credential(value: &str) -> bool {
    let lowercase = value.to_ascii_lowercase();
    holds_key_marker(value)
        || CREDENTIAL_SCHEMES
            .iter()
            .any(|scheme| lowercase.starts_with(scheme))
}

/// Reports a key marker in `text` at `at`. Returns whether one was found.
fn flag_key_marker(text: &str, at: &str, out: &mut Issues) -> bool {
    let marked = holds_key_marker(text);
    if marked {
        out.at(IssueKind::LiteralCredential, at.to_owned());
    }
    marked
}

/// A pointer written at `at`, which must not hold a key marker: pointers are
/// shown in results.
fn plain_pointer(raw: &str, at: String, out: &mut Issues) -> Option<JsonPointer> {
    if flag_key_marker(raw, &at, out) {
        return None;
    }
    parse_pointer(raw, at, out)
}

/// The required `pointer` of an assertion written at `base`.
fn required_pointer(raw: Option<String>, base: &str, out: &mut Issues) -> Option<JsonPointer> {
    let raw = require(raw, base, "pointer", out)?;
    plain_pointer(&raw, format!("{base}/pointer"), out)
}

/// Whether any string or object key inside an expected value holds a key marker.
fn json_holds_key_marker(value: &Value) -> bool {
    match value {
        Value::String(text) => holds_key_marker(text),
        Value::Array(items) => items.iter().any(json_holds_key_marker),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| holds_key_marker(key) || json_holds_key_marker(value)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Whether any string or object key inside a JSON body looks like a credential.
fn json_has_credential(value: &Value) -> bool {
    match value {
        Value::String(text) => looks_like_credential(text),
        Value::Array(items) => items.iter().any(json_has_credential),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| looks_like_credential(key) || json_has_credential(value)),
        Value::Null | Value::Bool(_) | Value::Number(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_lowercase_multi_label_dns_names() {
        for host in [
            "api.stripe.com",
            "a.io",
            "xn--bcher-kva.example",
            "a-b.c-d.org",
        ] {
            assert!(is_host(host), "{host}");
        }
        let long_label = format!("{}.com", "a".repeat(64));
        let long_name = format!("{}.com", ["abcdefgh"; 31].join("."));
        assert!(long_name.len() > MAX_HOST_BYTES);
        let rejected = [
            "",
            "localhost",
            "stripe",
            "API.stripe.com",
            "api.stripe.com.",
            ".stripe.com",
            "api..stripe.com",
            "api.stripe.com:443",
            "api.stripe.com/v1",
            "user@api.stripe.com",
            "api.stripe.com?x",
            "api.stripe.com#x",
            "api stripe.com",
            "api_v2.stripe.com",
            "-api.stripe.com",
            "api-.stripe.com",
            "127.0.0.1",
            "10.0.0.1",
            "0x7f.0.0.1",
            "2130706433",
            "[::1]",
            "::1",
            "api.stripe.123",
            "api.stripe.1com",
            "*.stripe.com",
            "api.stripe.com\n",
            "api.stripe.com\u{0}",
            "\u{430}pi.stripe.com",
            long_label.as_str(),
            long_name.as_str(),
        ];
        for host in rejected {
            assert!(!is_host(host), "{host:?}");
        }
    }

    #[test]
    fn environment_names_are_uppercase_identifiers() {
        let longest = format!("A{}", "B".repeat(63));
        for name in ["STRIPE_TEST_KEY", "A", "A1_", longest.as_str()] {
            assert!(is_env_name(name), "{name}");
        }
        let too_long = format!("A{}", "B".repeat(64));
        for name in [
            "",
            "stripe",
            "Stripe",
            "1KEY",
            "_KEY",
            "A-B",
            "A B",
            "A=B",
            "$A",
            too_long.as_str(),
        ] {
            assert!(!is_env_name(name), "{name:?}");
        }
    }

    #[test]
    fn header_values_cannot_carry_control_characters() {
        let longest = "v".repeat(MAX_HEADER_VALUE_BYTES);
        for value in [
            "a",
            "2024-06-20",
            "two words",
            "{\"k\":1}",
            longest.as_str(),
        ] {
            assert!(is_header_value(value), "{value}");
        }
        let too_long = "v".repeat(MAX_HEADER_VALUE_BYTES + 1);
        let rejected = [
            "",
            " a",
            "a ",
            "a\r\nX-Injected: 1",
            "a\nb",
            "a\rb",
            "a\tb",
            "a\u{0}b",
            "a\u{7f}b",
            "caf\u{e9}",
            too_long.as_str(),
        ];
        for value in rejected {
            assert!(!is_header_value(value), "{value:?}");
        }
    }

    #[test]
    fn credential_shaped_literals_are_recognized_in_any_case() {
        let flagged = [
            "sk_test_abc",
            "SK_LIVE_abc",
            "rk_live_abc",
            "rk_test_abc",
            "whsec_abc",
            "key=sk_test_abc",
            "Bearer abc",
            "bearer abc",
            "BASIC dXNlcg==",
        ];
        for value in flagged {
            assert!(looks_like_credential(value), "{value}");
        }
        for value in [
            "",
            "usd",
            "2000",
            "pm_card_visa",
            "a bearer of news",
            "task_live",
            "risk_test",
        ] {
            assert!(!looks_like_credential(value), "{value}");
            assert!(!holds_key_marker(value), "{value}");
        }
        // GitHub tokens: the long prefix anywhere, a short prefix only with a
        // token-sized run of letters and digits behind it.
        let body = "0123456789abcdefghijABCDEFGHIJ012345";
        let github = [
            concat!("github", "_pat_abc").to_owned(),
            concat!("GITHUB", "_PAT_abc").to_owned(),
            concat!("x/github", "_pat_/y").to_owned(),
            format!("{}{body}", concat!("gh", "p_")),
            format!("{}{body}", concat!("gh", "o_")),
            format!("{}{body}", concat!("gh", "u_")),
            format!("{}{body}", concat!("gh", "s_")),
            format!("{}{body}", concat!("gh", "r_")),
            format!("{}{body}", concat!("GH", "P_")),
            format!("token={}{body}&x=1", concat!("gh", "p_")),
            format!("{}{}", concat!("gh", "p_"), &body[..20]),
        ];
        for value in &github {
            assert!(holds_key_marker(value), "{value}");
            assert!(looks_like_credential(value), "{value}");
        }
        let not_github = [
            "ghp_".to_owned(),
            "ghs_short".to_owned(),
            format!("ghp_{}", &body[..19]),
            format!("ghp_{}-{}", &body[..19], &body[..19]),
            format!("ghx_{body}"),
            format!("gh_{body}"),
            format!("ghp{body}"),
            "the weighs_in step".to_owned(),
            "highs_and_lows_of_a_long_identifier_name".to_owned(),
            "github".to_owned(),
            "github-pat".to_owned(),
            "github_pa".to_owned(),
            "api.github.com".to_owned(),
        ];
        for value in &not_github {
            assert!(!holds_key_marker(value), "{value}");
            assert!(!looks_like_credential(value), "{value}");
        }
        // A marker counts anywhere; a scheme word is not a marker.
        for value in ["sk_test_abc", "x/RK_LIVE_abc/y", "prefix-whsec_abc"] {
            assert!(holds_key_marker(value), "{value}");
        }
        for value in ["Bearer abc", "basic dXNlcg==", "Basic plan"] {
            assert!(!holds_key_marker(value), "{value}");
            assert!(looks_like_credential(value), "{value}");
        }
    }

    #[test]
    fn every_blocked_header_is_a_valid_lowercase_name() {
        for name in BLOCKED_HEADERS {
            assert!(is_header_name(name), "{name}");
            assert_eq!(*name, name.to_ascii_lowercase());
        }
        for required in [
            "host",
            "content-length",
            "connection",
            "transfer-encoding",
            "upgrade",
        ] {
            assert!(BLOCKED_HEADERS.contains(&required), "{required}");
        }
    }
}
