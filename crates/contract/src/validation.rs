//! Strict, bounded parsing and validation of contract format v1, and the
//! validated model shared with format v2.
//!
//! [`parse_contract`] accepts untrusted bytes and returns either a fully
//! validated [`Contract`] or a [`ValidationError`] listing sanitized issues.
//! Issue messages are fixed strings, and locations are built only from field
//! names, array indexes or line and column numbers, so raw input is never
//! echoed. Validation completes before any request could be made.
//!
//! [`parse_contract`] accepts format v1 only and is unchanged by v2.
//! [`parse_versioned`] reads the `version` field and applies the v1 grammar
//! here or the v2 grammar in [`crate::v2`]. Both produce the same [`Contract`]
//! model; a v1 contract simply has none of the v2 request features.
//!
//! Every schema object (contract, step, assertion and capture source) must be a
//! JSON object; positional arrays are rejected. Optional operator fields
//! `pointer` and `from` may be absent but never an explicit `null`.
//!
//! Request paths are literal and relative: they start with `/`, use only ASCII
//! letters, digits, `-`, `.`, `_`, `~` and `/`, contain no empty interior
//! segments and no `.` or `..` segments, and are at most 1024 bytes. Percent
//! encoding, queries, fragments and origins are therefore impossible in v1.

use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::error::Category;
use serde_json::Value;

use crate::pointer::JsonPointer;
use crate::v2::{Auth, Header, ItemCount, JsonSet, Paginate, Param, Segment, Target};
use crate::{FORMAT_VERSION, FORMAT_VERSION_2, LOCAL_DEMO_TARGET, REMOTE_TARGET};

/// Maximum contract size in bytes (64 KiB).
pub const MAX_CONTRACT_BYTES: usize = 64 * 1024;
/// Maximum number of steps in a contract.
pub const MAX_STEPS: usize = 10;
/// Maximum number of assertions in a step.
pub const MAX_ASSERTIONS: usize = 20;
/// Maximum slug length in bytes.
pub const MAX_SLUG_BYTES: usize = 64;
/// Maximum request path length in bytes.
pub const MAX_PATH_BYTES: usize = 1024;
/// Maximum number of issues reported for one contract.
pub const MAX_ISSUES: usize = 32;

/// A validated contract. Only [`parse_contract`] (format v1) and
/// [`parse_versioned`] (format v1 or v2) construct it.
#[derive(Debug, Clone, PartialEq)]
pub struct Contract {
    pub(crate) version: u32,
    pub(crate) id: String,
    pub(crate) target: Target,
    pub(crate) auth: Option<Auth>,
    pub(crate) allow_headers: Vec<String>,
    pub(crate) steps: Vec<Step>,
}

impl Contract {
    /// The contract slug.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The contract format version: 1 or 2.
    pub fn version(&self) -> u32 {
        self.version
    }

    /// The contract target: `local-demo`, or `remote` (format v2 only).
    pub fn target(&self) -> &'static str {
        match self.target {
            Target::LocalDemo => LOCAL_DEMO_TARGET,
            Target::Remote { .. } => REMOTE_TARGET,
        }
    }

    /// The single HTTPS host a `remote` contract declares in `allow_hosts`.
    /// `None` for `local-demo` contracts, which includes every v1 contract.
    pub fn remote_host(&self) -> Option<&str> {
        match &self.target {
            Target::LocalDemo => None,
            Target::Remote { host } => Some(host),
        }
    }

    /// The environment-backed bearer credential every request carries, if any.
    /// The contract holds only the variable's name, never a value.
    pub fn auth(&self) -> Option<&Auth> {
        self.auth.as_ref()
    }

    /// Lowercase header names that steps may set. Empty for v1 contracts.
    pub fn allow_headers(&self) -> &[String] {
        &self.allow_headers
    }

    /// The steps, in execution order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The most requests a run of this contract can send: one per step, or
    /// `max_pages` for a paginated step.
    pub fn max_requests(&self) -> usize {
        self.steps.iter().map(Step::max_requests).sum()
    }
}

/// A validated step.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub(crate) id: String,
    pub(crate) method: Method,
    pub(crate) path: String,
    pub(crate) segments: Vec<Segment>,
    pub(crate) headers: Vec<Header>,
    pub(crate) query: Vec<Param>,
    pub(crate) json: Option<Value>,
    pub(crate) json_set: Vec<JsonSet>,
    pub(crate) form: Option<Vec<Param>>,
    pub(crate) paginate: Option<Paginate>,
    pub(crate) assertions: Vec<Assertion>,
}

impl Step {
    /// The step slug, unique within the contract.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The HTTP method.
    pub fn method(&self) -> Method {
        self.method
    }

    /// The relative request path exactly as written in the contract. In
    /// format v2 it may contain `{name}` placeholders; [`Step::segments`]
    /// gives the parsed form.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The path split at `/`, after the leading one. Joining the segments
    /// with `/` behind a leading `/` rebuilds the path. Every segment of a v1
    /// step is literal.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Literal request headers. Names are lowercase and listed in the
    /// contract's `allow_headers`. Always empty for v1 steps.
    pub fn headers(&self) -> &[Header] {
        &self.headers
    }

    /// Query parameters, in contract order. Always empty for v1 steps.
    pub fn query(&self) -> &[Param] {
        &self.query
    }

    /// The JSON request body; only POST steps may have one.
    pub fn json(&self) -> Option<&Value> {
        self.json.as_ref()
    }

    /// Locations in the JSON body that are overwritten with captured values
    /// before the request is sent. Always empty for v1 steps.
    pub fn json_set(&self) -> &[JsonSet] {
        &self.json_set
    }

    /// The form-encoded request body; only POST steps may have one, and never
    /// together with a JSON body. Always `None` for v1 steps.
    pub fn form(&self) -> Option<&[Param]> {
        self.form.as_deref()
    }

    /// Cursor pagination settings. Always `None` for v1 steps.
    pub fn paginate(&self) -> Option<&Paginate> {
        self.paginate.as_ref()
    }

    /// The assertions, in evaluation order.
    pub fn assertions(&self) -> &[Assertion] {
        &self.assertions
    }

    /// The most requests this step can send.
    pub fn max_requests(&self) -> usize {
        self.paginate
            .as_ref()
            .map_or(1, |paginate| paginate.max_pages() as usize)
    }

    /// Whether this step reads a captured value of the step `id`, in an
    /// assertion or in its request.
    pub fn reads_capture_of(&self, id: &str) -> bool {
        self.captures().any(|capture| capture.step == id)
    }

    /// Every capture this step reads: request inputs first, then assertions.
    fn captures(&self) -> impl Iterator<Item = &Capture> {
        let segments = self.segments.iter().filter_map(Segment::capture);
        let params = self
            .query
            .iter()
            .chain(self.form.iter().flatten())
            .filter_map(Param::capture);
        let json = self.json_set.iter().map(JsonSet::source);
        let assertions = self.assertions.iter().flat_map(Assertion::captures);
        segments.chain(params).chain(json).chain(assertions)
    }
}

/// HTTP methods supported by v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

impl Method {
    /// The method name as written in contracts.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// A validated assertion.
#[derive(Debug, Clone, PartialEq)]
pub enum Assertion {
    /// The response status equals `expected` (100 to 599).
    StatusIs { expected: u16 },
    /// The value at `pointer` equals the JSON literal `expected`.
    JsonEquals {
        pointer: JsonPointer,
        expected: Value,
    },
    /// A value (including `null`) exists at `pointer`.
    JsonExists { pointer: JsonPointer },
    /// The value at `pointer` equals a value captured from an earlier step.
    JsonEqualsCapture { pointer: JsonPointer, from: Capture },
    /// Format v2 only. The array at `pointer`, together with the arrays named
    /// by `from` in earlier steps, holds items that are all distinct by
    /// `key`. With `count`, the number of distinct items equals it. On a
    /// paginated step the array of every page is included.
    JsonItemsUnique {
        pointer: JsonPointer,
        key: JsonPointer,
        from: Vec<Capture>,
        count: Option<ItemCount>,
    },
}

impl Assertion {
    /// Every operator name, v1 and v2, as [`Assertion::operator`] returns it.
    pub const OPERATORS: [&'static str; 5] = [
        "status_is",
        "json_equals",
        "json_exists",
        "json_equals_capture",
        "json_items_unique",
    ];

    /// The operator name as written in contracts.
    pub fn operator(&self) -> &'static str {
        match self {
            Self::StatusIs { .. } => "status_is",
            Self::JsonEquals { .. } => "json_equals",
            Self::JsonExists { .. } => "json_exists",
            Self::JsonEqualsCapture { .. } => "json_equals_capture",
            Self::JsonItemsUnique { .. } => "json_items_unique",
        }
    }

    /// The response pointer, for JSON operators.
    pub fn pointer(&self) -> Option<&JsonPointer> {
        match self {
            Self::StatusIs { .. } => None,
            Self::JsonEquals { pointer, .. }
            | Self::JsonExists { pointer }
            | Self::JsonEqualsCapture { pointer, .. }
            | Self::JsonItemsUnique { pointer, .. } => Some(pointer),
        }
    }

    /// Every capture this assertion reads from an earlier step.
    fn captures(&self) -> Vec<&Capture> {
        match self {
            Self::StatusIs { .. } | Self::JsonEquals { .. } | Self::JsonExists { .. } => Vec::new(),
            Self::JsonEqualsCapture { from, .. } => vec![from],
            Self::JsonItemsUnique { from, count, .. } => {
                let counted = match count {
                    Some(ItemCount::Capture(capture)) => Some(capture),
                    Some(ItemCount::Literal(_)) | None => None,
                };
                from.iter().chain(counted).collect()
            }
        }
    }
}

/// The source of a captured value: an earlier step and a pointer into its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub step: String,
    pub pointer: JsonPointer,
}

/// Category of a validation issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    TooLarge,
    Syntax,
    UnknownField,
    MissingField,
    DuplicateField,
    WrongType,
    UnsupportedVersion,
    InvalidTarget,
    InvalidSlug,
    StepCount,
    DuplicateStepId,
    UnsupportedMethod,
    BodyNotAllowed,
    InvalidPath,
    AssertionCount,
    UnknownOperator,
    FieldNotAllowed,
    MissingOperatorField,
    StatusOutOfRange,
    InvalidPointer,
    UnknownCaptureStep,
    ForwardCapture,
    // Format v2 and version dispatch. Format v1 never reports these.
    VersionNotSupported,
    InvalidTargetV2,
    HostsRequired,
    HostsNotAllowed,
    HostCount,
    InvalidHost,
    UnsupportedAuthScheme,
    InvalidEnvName,
    HeaderCount,
    InvalidHeaderName,
    BlockedHeader,
    HeaderNotAllowed,
    DuplicateHeader,
    InvalidHeaderValue,
    LiteralCredential,
    QueryCount,
    FormCount,
    InvalidParamName,
    InvalidParamValue,
    ValueSourceChoice,
    InvalidPathV2,
    PathParamCount,
    DuplicatePathParam,
    UnknownPathParam,
    UnusedPathParam,
    FormNotAllowed,
    BodyConflict,
    JsonSetCount,
    JsonSetWithoutJson,
    JsonSetTarget,
    PaginateNotAllowed,
    PageCap,
    CursorChoice,
    CursorParamConflict,
    CapturePaginated,
    RequestBudget,
    ItemSourceCount,
    DuplicateItemSource,
    ItemCountChoice,
    ItemCountOutOfRange,
}

impl IssueKind {
    /// Fixed, sanitized description of the issue.
    pub fn message(self) -> &'static str {
        match self {
            Self::VersionNotSupported => "version must be the integer 1 or 2",
            Self::InvalidTargetV2 => "target must be `local-demo` or `remote`",
            Self::HostsRequired => "allow_hosts is required when target is `remote`",
            Self::HostsNotAllowed => "allow_hosts is only allowed when target is `remote`",
            Self::HostCount => "allow_hosts must contain exactly 1 host",
            Self::InvalidHost => {
                "host must be a lowercase DNS name of at most 253 bytes with at least two \
                 labels and a final label that starts with a letter, without a port, path \
                 or IP address"
            }
            Self::UnsupportedAuthScheme => "auth scheme must be `bearer`",
            Self::InvalidEnvName => "environment variable name must match [A-Z][A-Z0-9_]{0,63}",
            Self::HeaderCount => "at most 8 headers are allowed",
            Self::InvalidHeaderName => "header name must match [A-Za-z][A-Za-z0-9-]{0,63}",
            Self::BlockedHeader => {
                "header is never allowed: the runner sets it, or it is a hop-by-hop or \
                 credential header"
            }
            Self::HeaderNotAllowed => "header name is not listed in allow_headers",
            Self::DuplicateHeader => "header name repeats an earlier header name",
            Self::InvalidHeaderValue => {
                "header value must be 1 to 256 visible ASCII characters without leading or \
                 trailing spaces"
            }
            Self::LiteralCredential => {
                "literal value looks like a credential; reference a secret with `auth` and \
                 an environment variable instead"
            }
            Self::QueryCount => "query must contain at most 16 entries",
            Self::FormCount => "form must contain at most 32 entries",
            Self::InvalidParamName => {
                "name must be 1 to 128 visible ASCII characters without spaces"
            }
            Self::InvalidParamValue => {
                "value must be at most 1024 bytes without control characters"
            }
            Self::ValueSourceChoice => "exactly one of `value` and `from` is required",
            Self::InvalidPathV2 => {
                "path must be at most 1024 bytes and start with `/`; each segment is a \
                 `{name}` placeholder or uses only ASCII letters, digits and `-._~`, without \
                 empty interior or dot segments"
            }
            Self::PathParamCount => "path_params must contain at most 4 entries",
            Self::DuplicatePathParam => "path parameter name repeats an earlier name",
            Self::UnknownPathParam => "path placeholder has no path_params entry",
            Self::UnusedPathParam => "path_params entry matches no path placeholder",
            Self::FormNotAllowed => "a form body is only allowed for POST",
            Self::BodyConflict => "a step may have a json body or a form body, not both",
            Self::JsonSetCount => "json_set must contain at most 8 entries",
            Self::JsonSetWithoutJson => "json_set requires a json body",
            Self::JsonSetTarget => {
                "json_set pointer must name an existing location below the root of the json \
                 body, and entries must not overlap"
            }
            Self::PaginateNotAllowed => "paginate is only allowed for GET",
            Self::PageCap => "max_pages must be an integer from 1 to 20",
            Self::CursorChoice => {
                "cursor must have exactly one of `pointer`, `last_item` and `page_number`"
            }
            Self::CursorParamConflict => "cursor_param repeats a query parameter name",
            Self::CapturePaginated => "capture must not refer to a paginated step",
            Self::RequestBudget => "the steps could send more than 50 requests in one run",
            Self::ItemSourceCount => "from must contain at most 9 entries",
            Self::DuplicateItemSource => "from repeats an earlier entry",
            Self::ItemCountChoice => "at most one of `expected_count` and `count_from` is allowed",
            Self::ItemCountOutOfRange => "expected_count must be an integer from 0 to 100000",
            Self::TooLarge => "contract exceeds the 65536-byte limit",
            Self::Syntax => "input is not well-formed UTF-8 JSON",
            Self::UnknownField => "unknown field",
            Self::MissingField => "required field is missing",
            Self::DuplicateField => "field appears more than once",
            Self::WrongType => "value has the wrong type or shape",
            Self::UnsupportedVersion => "version must be the integer 1",
            Self::InvalidTarget => "target must be `local-demo`",
            Self::InvalidSlug => "identifier must match [a-z][a-z0-9_-]{0,63}",
            Self::StepCount => "steps must contain 1 to 10 entries",
            Self::DuplicateStepId => "step id repeats an earlier step id",
            Self::UnsupportedMethod => "method must be GET or POST",
            Self::BodyNotAllowed => "a json body is only allowed for POST",
            Self::InvalidPath => {
                "path must be at most 1024 bytes, start with `/` and use only ASCII \
                 letters, digits, `-._~` and `/`, without empty interior or dot segments"
            }
            Self::AssertionCount => "assertions must contain 1 to 20 entries",
            Self::UnknownOperator => "unknown assertion operator",
            Self::FieldNotAllowed => "field is not allowed for this operator",
            Self::MissingOperatorField => "field is required for this operator",
            Self::StatusOutOfRange => "expected status must be an integer from 100 to 599",
            Self::InvalidPointer => "JSON pointer must follow RFC 6901 and be at most 1024 bytes",
            Self::UnknownCaptureStep => "capture refers to an unknown step",
            Self::ForwardCapture => "capture must refer to an earlier step",
        }
    }
}

/// Where an issue was found. Never contains raw input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// The contract as a whole.
    Document,
    /// A position reported by the JSON parser.
    Position { line: usize, column: usize },
    /// A JSON pointer into the contract built from field names and indexes.
    Field(String),
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document => f.write_str("contract"),
            Self::Position { line, column } => write!(f, "line {line}, column {column}"),
            Self::Field(path) => write!(f, "field {path}"),
        }
    }
}

/// One sanitized validation issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    kind: IssueKind,
    location: Location,
}

impl Issue {
    /// The issue category.
    pub fn kind(&self) -> IssueKind {
        self.kind
    }

    /// Where the issue was found.
    pub fn location(&self) -> &Location {
        &self.location
    }
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.kind.message())
    }
}

/// A contract failed validation. Holds at least one issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    issues: Vec<Issue>,
    truncated: bool,
}

impl ValidationError {
    pub(crate) fn single(issue: Issue) -> Self {
        Self {
            issues: vec![issue],
            truncated: false,
        }
    }

    /// Semantic checks report contract fields, then duplicate step IDs,
    /// then each step and its assertions in array order.
    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Whether further issues were omitted after [`MAX_ISSUES`].
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Whether any issue has the given kind.
    pub fn has(&self, kind: IssueKind) -> bool {
        self.issues.iter().any(|issue| issue.kind == kind)
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("contract is invalid")?;
        for issue in &self.issues {
            write!(f, "; {issue}")?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationError {}

/// Deserializes `T` only from a JSON object, never from a positional array.
pub(crate) struct Object<T>(pub(crate) T);

impl<T> Object<T> {
    pub(crate) fn into_inner(self) -> T {
        self.0
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_map(ObjectVisitor(PhantomData))
            .map(Object)
    }
}

struct ObjectVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
    type Value = T;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContract {
    version: u64,
    id: String,
    target: String,
    steps: Vec<Object<RawStep>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStep {
    id: String,
    method: String,
    path: String,
    #[serde(default, deserialize_with = "present")]
    json: Option<Value>,
    assertions: Vec<Object<RawAssertion>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAssertion {
    op: String,
    #[serde(default, deserialize_with = "present")]
    expected: Option<Value>,
    #[serde(default, deserialize_with = "present_string")]
    pointer: Option<String>,
    #[serde(default, deserialize_with = "present_capture")]
    from: Option<RawCapture>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawCapture {
    pub(crate) step: String,
    pub(crate) pointer: String,
}

/// Keeps an explicit JSON `null` distinct from an absent field.
pub(crate) fn present<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

/// A present field must be a string; an explicit `null` is a wrong type.
fn present_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    String::deserialize(deserializer).map(Some)
}

/// A present field must be a capture object; an explicit `null` is a wrong type.
fn present_capture<'de, D>(deserializer: D) -> Result<Option<RawCapture>, D::Error>
where
    D: Deserializer<'de>,
{
    Object::<RawCapture>::deserialize(deserializer).map(|capture| Some(capture.into_inner()))
}

#[derive(Default)]
pub(crate) struct Issues {
    issues: Vec<Issue>,
    truncated: bool,
}

impl Issues {
    pub(crate) fn at(&mut self, kind: IssueKind, path: String) {
        if self.issues.len() < MAX_ISSUES {
            let location = Location::Field(path);
            self.issues.push(Issue { kind, location });
        } else {
            self.truncated = true;
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }

    pub(crate) fn finish(self) -> ValidationError {
        ValidationError {
            issues: self.issues,
            truncated: self.truncated,
        }
    }
}

/// Parses and fully validates untrusted contract bytes in format v1.
///
/// Format v2 input is rejected here exactly as before v2 existed: `version`
/// must be 1 and every v2 field is an unknown field. Use [`parse_versioned`]
/// to accept both formats.
pub fn parse_contract(bytes: &[u8]) -> Result<Contract, ValidationError> {
    check_size(bytes)?;
    let raw: RawContract = match serde_json::from_slice::<Object<RawContract>>(bytes) {
        Ok(raw) => raw.into_inner(),
        Err(error) => return Err(ValidationError::single(serde_issue(&error))),
    };
    let mut out = Issues::default();
    match check_contract(raw, &mut out) {
        Some(contract) if out.issues.is_empty() => Ok(contract),
        _ => Err(out.finish()),
    }
}

/// Parses and fully validates untrusted contract bytes in format v1 or v2.
///
/// The `version` field selects the grammar. A document whose version cannot
/// be read is reported by the v1 grammar, so malformed input produces the
/// same issues as [`parse_contract`]. An integer version other than 1 or 2
/// is the single issue [`IssueKind::VersionNotSupported`].
pub fn parse_versioned(bytes: &[u8]) -> Result<Contract, ValidationError> {
    check_size(bytes)?;
    let Ok(probe) = serde_json::from_slice::<Object<VersionProbe>>(bytes) else {
        return parse_contract(bytes);
    };
    match probe.into_inner().version {
        Some(version) if version == u64::from(FORMAT_VERSION_2) => crate::v2::parse(bytes),
        Some(version) if version != u64::from(FORMAT_VERSION) => {
            let mut out = Issues::default();
            out.at(IssueKind::VersionNotSupported, "/version".to_owned());
            Err(out.finish())
        }
        Some(_) | None => parse_contract(bytes),
    }
}

/// Reads only `version`; every other field is skipped without being kept.
#[derive(Deserialize)]
struct VersionProbe {
    #[serde(default)]
    version: Option<u64>,
}

pub(crate) fn check_size(bytes: &[u8]) -> Result<(), ValidationError> {
    if bytes.len() > MAX_CONTRACT_BYTES {
        let issue = Issue {
            kind: IssueKind::TooLarge,
            location: Location::Document,
        };
        return Err(ValidationError::single(issue));
    }
    Ok(())
}

pub(crate) fn serde_issue(error: &serde_json::Error) -> Issue {
    let kind = match error.classify() {
        Category::Syntax | Category::Eof | Category::Io => IssueKind::Syntax,
        Category::Data => data_kind(&error.to_string()),
    };
    let location = if error.line() == 0 {
        Location::Document
    } else {
        Location::Position {
            line: error.line(),
            column: error.column(),
        }
    };
    Issue { kind, location }
}

fn data_kind(message: &str) -> IssueKind {
    if message.starts_with("unknown field") {
        IssueKind::UnknownField
    } else if message.starts_with("missing field") {
        IssueKind::MissingField
    } else if message.starts_with("duplicate field") {
        IssueKind::DuplicateField
    } else {
        IssueKind::WrongType
    }
}

fn check_contract(raw: RawContract, out: &mut Issues) -> Option<Contract> {
    if raw.version != u64::from(FORMAT_VERSION) {
        out.at(IssueKind::UnsupportedVersion, "/version".to_owned());
    }
    if !is_slug(&raw.id) {
        out.at(IssueKind::InvalidSlug, "/id".to_owned());
    }
    if raw.target != LOCAL_DEMO_TARGET {
        out.at(IssueKind::InvalidTarget, "/target".to_owned());
    }
    let raw_steps: Vec<RawStep> = raw.steps.into_iter().map(Object::into_inner).collect();
    if !(1..=MAX_STEPS).contains(&raw_steps.len()) {
        out.at(IssueKind::StepCount, "/steps".to_owned());
    }
    let ids: Vec<String> = raw_steps.iter().map(|step| step.id.clone()).collect();
    for (index, id) in ids.iter().enumerate() {
        if ids[..index].contains(id) {
            out.at(IssueKind::DuplicateStepId, format!("/steps/{index}/id"));
        }
    }
    let mut steps = Vec::with_capacity(ids.len());
    for (index, step) in raw_steps.into_iter().enumerate() {
        steps.push(check_step(index, step, &ids, out));
    }
    let steps: Option<Vec<Step>> = steps.into_iter().collect();
    Some(Contract {
        version: FORMAT_VERSION,
        id: raw.id,
        target: Target::LocalDemo,
        auth: None,
        allow_headers: Vec::new(),
        steps: steps?,
    })
}

fn check_step(index: usize, raw: RawStep, ids: &[String], out: &mut Issues) -> Option<Step> {
    let base = format!("/steps/{index}");
    if !is_slug(&raw.id) {
        out.at(IssueKind::InvalidSlug, format!("{base}/id"));
    }
    let method = match raw.method.as_str() {
        "GET" => Some(Method::Get),
        "POST" => Some(Method::Post),
        _ => {
            out.at(IssueKind::UnsupportedMethod, format!("{base}/method"));
            None
        }
    };
    if method == Some(Method::Get) && raw.json.is_some() {
        out.at(IssueKind::BodyNotAllowed, format!("{base}/json"));
    }
    if !is_valid_path(&raw.path) {
        out.at(IssueKind::InvalidPath, format!("{base}/path"));
    }
    if !(1..=MAX_ASSERTIONS).contains(&raw.assertions.len()) {
        out.at(IssueKind::AssertionCount, format!("{base}/assertions"));
    }
    let mut assertions = Vec::with_capacity(raw.assertions.len());
    let raw_assertions = raw.assertions.into_iter().map(Object::into_inner);
    for (position, assertion) in raw_assertions.enumerate() {
        let location = format!("{base}/assertions/{position}");
        assertions.push(check_assertion(&location, index, assertion, ids, out));
    }
    let assertions: Option<Vec<Assertion>> = assertions.into_iter().collect();
    let segments = raw.path.split('/').skip(1);
    let segments = segments.map(|part| Segment::Literal(part.to_owned()));
    Some(Step {
        id: raw.id,
        method: method?,
        segments: segments.collect(),
        path: raw.path,
        headers: Vec::new(),
        query: Vec::new(),
        json: raw.json,
        json_set: Vec::new(),
        form: None,
        paginate: None,
        assertions: assertions?,
    })
}

fn check_assertion(
    base: &str,
    step_index: usize,
    raw: RawAssertion,
    ids: &[String],
    out: &mut Issues,
) -> Option<Assertion> {
    let RawAssertion {
        op,
        expected,
        pointer,
        from,
    } = raw;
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
            let pointer = checked_pointer(pointer, base, out);
            let expected = require(expected, base, "expected", out);
            Some(Assertion::JsonEquals {
                pointer: pointer?,
                expected: expected?,
            })
        }
        "json_exists" => {
            forbid(expected.is_some(), base, "expected", out);
            forbid(from.is_some(), base, "from", out);
            let pointer = checked_pointer(pointer, base, out)?;
            Some(Assertion::JsonExists { pointer })
        }
        "json_equals_capture" => {
            forbid(expected.is_some(), base, "expected", out);
            let pointer = checked_pointer(pointer, base, out);
            let from = require(from, base, "from", out);
            let from = from.and_then(|src| check_capture(base, step_index, src, ids, out));
            Some(Assertion::JsonEqualsCapture {
                pointer: pointer?,
                from: from?,
            })
        }
        _ => {
            out.at(IssueKind::UnknownOperator, format!("{base}/op"));
            None
        }
    }
}

fn check_capture(
    base: &str,
    step_index: usize,
    raw: RawCapture,
    ids: &[String],
    out: &mut Issues,
) -> Option<Capture> {
    let pointer = parse_pointer(&raw.pointer, format!("{base}/from/pointer"), out);
    let location = format!("{base}/from/step");
    let earlier = match ids.iter().position(|id| *id == raw.step) {
        Some(source) if source < step_index => true,
        Some(_) => {
            out.at(IssueKind::ForwardCapture, location);
            false
        }
        None => {
            out.at(IssueKind::UnknownCaptureStep, location);
            false
        }
    };
    if !earlier {
        return None;
    }
    Some(Capture {
        step: raw.step,
        pointer: pointer?,
    })
}

pub(crate) fn status_code(value: &Value) -> Option<u16> {
    let code = u16::try_from(value.as_u64()?).ok()?;
    (100..=599).contains(&code).then_some(code)
}

pub(crate) fn forbid(present: bool, base: &str, name: &str, out: &mut Issues) {
    if present {
        out.at(IssueKind::FieldNotAllowed, format!("{base}/{name}"));
    }
}

pub(crate) fn require<T>(value: Option<T>, base: &str, name: &str, out: &mut Issues) -> Option<T> {
    if value.is_none() {
        out.at(IssueKind::MissingOperatorField, format!("{base}/{name}"));
    }
    value
}

pub(crate) fn checked_pointer(
    raw: Option<String>,
    base: &str,
    out: &mut Issues,
) -> Option<JsonPointer> {
    let raw = require(raw, base, "pointer", out)?;
    parse_pointer(&raw, format!("{base}/pointer"), out)
}

pub(crate) fn parse_pointer(raw: &str, path: String, out: &mut Issues) -> Option<JsonPointer> {
    match JsonPointer::parse(raw) {
        Ok(pointer) => Some(pointer),
        Err(_) => {
            out.at(IssueKind::InvalidPointer, path);
            None
        }
    }
}

/// Whether `value` matches `[a-z][a-z0-9_-]{0,63}`.
pub fn is_slug(value: &str) -> bool {
    match value.as_bytes().split_first() {
        Some((first, rest)) => {
            let tail_ok = rest
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-');
            first.is_ascii_lowercase() && rest.len() < MAX_SLUG_BYTES && tail_ok
        }
        None => false,
    }
}

/// Whether `path` is an allowed literal relative request path.
pub fn is_valid_path(path: &str) -> bool {
    if path.len() > MAX_PATH_BYTES || !path.starts_with('/') {
        return false;
    }
    let allowed = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~'));
    if !allowed {
        return false;
    }
    let mut segments = path[1..].split('/').peekable();
    while let Some(segment) = segments.next() {
        let last = segments.peek().is_none();
        if segment == "." || segment == ".." || (segment.is_empty() && !last) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;
    use IssueKind as K;

    const EXAMPLE: &str = r#"{
  "version": 1,
  "id": "invoice-roundtrip",
  "target": "local-demo",
  "steps": [
    {
      "id": "create",
      "method": "POST",
      "path": "/invoices",
      "json": {"amount_minor": 1000, "currency": "usd"},
      "assertions": [
        {"op": "status_is", "expected": 200},
        {"op": "json_equals", "pointer": "/amount_minor", "expected": 1000},
        {"op": "json_equals", "pointer": "/currency", "expected": "usd"}
      ]
    },
    {
      "id": "retrieve",
      "method": "GET",
      "path": "/invoices/demo",
      "assertions": [
        {"op": "status_is", "expected": 200},
        {"op": "json_equals_capture", "pointer": "/amount_minor",
         "from": {"step": "create", "pointer": "/amount_minor"}},
        {"op": "json_equals_capture", "pointer": "/id",
         "from": {"step": "create", "pointer": "/id"}}
      ]
    }
  ]
}"#;

    fn example() -> Value {
        serde_json::from_str(EXAMPLE).expect("example is JSON")
    }

    fn kinds_of_bytes(bytes: &[u8]) -> Vec<IssueKind> {
        match parse_contract(bytes) {
            Ok(_) => Vec::new(),
            Err(error) => error.issues().iter().map(Issue::kind).collect(),
        }
    }

    fn kinds(value: &Value) -> Vec<IssueKind> {
        let bytes = serde_json::to_vec(value).expect("serializable");
        kinds_of_bytes(&bytes)
    }

    fn with(pointer: &str, replacement: Value) -> Value {
        let mut value = example();
        *value.pointer_mut(pointer).expect("pointer exists") = replacement;
        value
    }

    fn without(pointer: &str, key: &str) -> Value {
        let mut value = example();
        let object = value.pointer_mut(pointer).and_then(Value::as_object_mut);
        object.expect("object exists").remove(key);
        value
    }

    fn pointer(raw: &str) -> JsonPointer {
        JsonPointer::parse(raw).expect("valid pointer")
    }

    #[test]
    fn spec_example_parses_into_typed_contract() {
        let contract = parse_contract(EXAMPLE.as_bytes()).expect("example is valid");
        assert_eq!(contract.id(), "invoice-roundtrip");
        assert_eq!(contract.version(), 1);
        assert_eq!(contract.target(), "local-demo");
        let steps = contract.steps();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].id(), "create");
        assert_eq!(steps[0].method(), Method::Post);
        assert_eq!(steps[0].path(), "/invoices");
        let body = json!({"amount_minor": 1000, "currency": "usd"});
        assert_eq!(steps[0].json(), Some(&body));
        assert_eq!(steps[1].method().as_str(), "GET");
        assert_eq!(steps[1].json(), None);
        let operators: Vec<&str> = steps[1]
            .assertions()
            .iter()
            .map(Assertion::operator)
            .collect();
        assert_eq!(
            operators,
            ["status_is", "json_equals_capture", "json_equals_capture"]
        );
        let from = Capture {
            step: "create".to_owned(),
            pointer: pointer("/amount_minor"),
        };
        let expected = Assertion::JsonEqualsCapture {
            pointer: pointer("/amount_minor"),
            from,
        };
        assert_eq!(steps[1].assertions()[1], expected);
        assert_eq!(steps[1].assertions()[0].pointer(), None);
    }

    #[test]
    fn size_limit_is_inclusive_and_checked_before_parsing() {
        let mut bytes = EXAMPLE.as_bytes().to_vec();
        bytes.resize(MAX_CONTRACT_BYTES, b' ');
        assert!(parse_contract(&bytes).is_ok());
        bytes.push(b' ');
        assert_eq!(kinds_of_bytes(&bytes), vec![K::TooLarge]);
        let garbage = vec![b'x'; MAX_CONTRACT_BYTES + 1];
        let error = parse_contract(&garbage).unwrap_err();
        assert_eq!(error.issues()[0].location(), &Location::Document);
    }

    #[test]
    fn malformed_json_is_a_syntax_issue() {
        assert_eq!(kinds_of_bytes(b""), vec![K::Syntax]);
        assert_eq!(kinds_of_bytes(b"{"), vec![K::Syntax]);
        assert_eq!(kinds_of_bytes(b"{\"version\": 1,}"), vec![K::Syntax]);
        assert_eq!(kinds_of_bytes(&[0xff, 0xfe]), vec![K::Syntax]);
        assert_eq!(kinds_of_bytes(b"[]"), vec![K::WrongType]);
    }

    #[test]
    fn unknown_fields_are_rejected_at_every_level() {
        let mut top = example();
        top["extra"] = json!(true);
        assert_eq!(kinds(&top), vec![K::UnknownField]);
        let mut step = example();
        step["steps"][0]["headers"] = json!({});
        assert_eq!(kinds(&step), vec![K::UnknownField]);
        let mut assertion = example();
        assertion["steps"][0]["assertions"][0]["regex"] = json!(".*");
        assert_eq!(kinds(&assertion), vec![K::UnknownField]);
        let mut capture = example();
        capture["steps"][1]["assertions"][1]["from"]["extra"] = json!(1);
        assert_eq!(kinds(&capture), vec![K::UnknownField]);
    }

    #[test]
    fn positional_arrays_are_rejected_at_every_level() {
        let top = br#"[1, "ping", "local-demo", [{"id": "get", "method": "GET",
            "path": "/", "assertions": [{"op": "status_is", "expected": 200}]}]]"#;
        assert_eq!(kinds_of_bytes(top), vec![K::WrongType]);
        let error = parse_contract(top).unwrap_err();
        assert!(matches!(
            error.issues()[0].location(),
            Location::Position { .. }
        ));
        let step = with(
            "/steps/1",
            json!(["retrieve", "GET", "/invoices/demo", [{"op": "status_is", "expected": 200}]]),
        );
        let assertion = with("/steps/0/assertions/0", json!(["status_is", 200]));
        let capture = with(
            "/steps/1/assertions/1/from",
            json!(["create", "/amount_minor"]),
        );
        for value in [step, assertion, capture] {
            assert_eq!(kinds(&value), vec![K::WrongType]);
        }
    }

    #[test]
    fn explicit_null_operator_fields_are_rejected() {
        let cases = [
            json!({"op": "status_is", "expected": 200, "pointer": null}),
            json!({"op": "status_is", "expected": 200, "from": null}),
            json!({"op": "json_exists", "pointer": "/id", "from": null}),
            json!({"op": "json_equals", "pointer": "/id", "expected": 1, "from": null}),
            json!({"op": "json_exists", "pointer": null}),
            json!({"op": "json_equals_capture", "pointer": "/id", "from": null}),
        ];
        for assertion in cases {
            let value = with("/steps/0/assertions/1", assertion);
            assert_eq!(kinds(&value), vec![K::WrongType]);
        }
    }

    #[test]
    fn errors_do_not_echo_raw_input() {
        let mut value = example();
        value["canary_field_xyz"] = json!(1);
        let bytes = serde_json::to_vec(&value).expect("serializable");
        let error = parse_contract(&bytes).unwrap_err();
        assert!(matches!(
            error.issues()[0].location(),
            Location::Position { .. }
        ));
        assert!(!error.to_string().contains("canary"));
        let path = with("/steps/0/path", json!("/canary path"));
        let bytes = serde_json::to_vec(&path).expect("serializable");
        let message = parse_contract(&bytes).unwrap_err().to_string();
        assert!(message.contains("field /steps/0/path"));
        assert!(!message.contains("canary"));
    }

    #[test]
    fn missing_and_duplicate_fields_are_rejected() {
        assert_eq!(kinds(&without("", "version")), vec![K::MissingField]);
        assert_eq!(kinds(&without("", "steps")), vec![K::MissingField]);
        assert_eq!(kinds(&without("/steps/0", "path")), vec![K::MissingField]);
        let missing_op = without("/steps/0/assertions/0", "op");
        assert_eq!(kinds(&missing_op), vec![K::MissingField]);
        let duplicate = br#"{"version": 1, "version": 1, "id": "a"}"#;
        assert_eq!(kinds_of_bytes(duplicate), vec![K::DuplicateField]);
    }

    #[test]
    fn version_and_target_are_exact() {
        assert_eq!(
            kinds(&with("/version", json!(2))),
            vec![K::UnsupportedVersion]
        );
        assert_eq!(
            kinds(&with("/version", json!(0))),
            vec![K::UnsupportedVersion]
        );
        assert_eq!(kinds(&with("/version", json!(1.0))), vec![K::WrongType]);
        assert_eq!(kinds(&with("/version", json!("1"))), vec![K::WrongType]);
        let target = with("/target", json!("production"));
        assert_eq!(kinds(&target), vec![K::InvalidTarget]);
    }

    #[test]
    fn slugs_follow_the_pattern() {
        assert!(is_slug("a"));
        assert!(is_slug("invoice-roundtrip_2"));
        assert!(is_slug(&"a".repeat(64)));
        assert!(!is_slug(&"a".repeat(65)));
        assert!(!is_slug(""));
        assert!(!is_slug("1st"));
        assert!(!is_slug("Invoice"));
        assert!(!is_slug("-a"));
        assert!(!is_slug("a b"));
        assert!(!is_slug("a.b"));
        assert_eq!(kinds(&with("/id", json!("Invoice"))), vec![K::InvalidSlug]);
        assert_eq!(
            kinds(&with("/steps/0/id", json!(""))),
            vec![K::InvalidSlug, K::UnknownCaptureStep, K::UnknownCaptureStep]
        );
    }

    #[test]
    fn step_count_is_bounded() {
        let template = example()["steps"][0].clone();
        let steps: Vec<Value> = (0..11)
            .map(|i| {
                let mut step = template.clone();
                step["id"] = json!(format!("step{i}"));
                step
            })
            .collect();
        let ten = with("/steps", Value::Array(steps[..10].to_vec()));
        assert!(kinds(&ten).is_empty());
        let eleven = with("/steps", Value::Array(steps));
        assert_eq!(kinds(&eleven), vec![K::StepCount]);
        assert_eq!(kinds(&with("/steps", json!([]))), vec![K::StepCount]);
    }

    #[test]
    fn step_ids_are_unique() {
        let duplicate = with("/steps/1/id", json!("create"));
        assert_eq!(kinds(&duplicate), vec![K::DuplicateStepId]);
    }

    #[test]
    fn assertion_count_is_bounded() {
        let status = json!({"op": "status_is", "expected": 200});
        let twenty = with(
            "/steps/0/assertions",
            Value::Array(vec![status.clone(); 20]),
        );
        assert!(kinds(&twenty).is_empty());
        let many = with("/steps/0/assertions", Value::Array(vec![status; 21]));
        assert_eq!(kinds(&many), vec![K::AssertionCount]);
        let none = with("/steps/0/assertions", json!([]));
        assert_eq!(kinds(&none), vec![K::AssertionCount]);
    }

    #[test]
    fn only_get_and_post_are_supported() {
        for method in ["PUT", "DELETE", "get", "post", ""] {
            let value = with("/steps/1/method", json!(method));
            assert_eq!(kinds(&value), vec![K::UnsupportedMethod]);
        }
        assert!(kinds(&with("/steps/1/method", json!("POST"))).is_empty());
    }

    #[test]
    fn json_body_is_only_allowed_for_post() {
        let get_with_body = with("/steps/0/method", json!("GET"));
        assert_eq!(kinds(&get_with_body), vec![K::BodyNotAllowed]);
        let mut null_body = example();
        null_body["steps"][1]["json"] = Value::Null;
        assert_eq!(kinds(&null_body), vec![K::BodyNotAllowed]);
        let post_without_body = without("/steps/0", "json");
        assert!(kinds(&post_without_body).is_empty());
    }

    #[test]
    fn paths_are_literal_and_relative() {
        let long = format!("/{}", "a".repeat(MAX_PATH_BYTES));
        let bad = [
            "invoices",
            "",
            "//evil.example/x",
            "http://127.0.0.1/x",
            "/invoices?x=1",
            "/invoices#frag",
            "/a/../b",
            "/./a",
            "/a/..",
            "/a/.",
            "/a%2e%2e",
            "/a b",
            "/a\\b",
            "/a//b",
            "/\u{e9}",
            long.as_str(),
        ];
        for path in bad {
            assert!(!is_valid_path(path));
            let value = with("/steps/0/path", json!(path));
            assert_eq!(kinds(&value), vec![K::InvalidPath]);
        }
        for path in ["/", "/invoices/demo", "/invoices/", "/v1/a-b_c.d~e"] {
            assert!(is_valid_path(path));
        }
    }

    #[test]
    fn status_codes_are_integers_in_range() {
        for code in [json!(100), json!(599)] {
            let value = with("/steps/0/assertions/0/expected", code);
            assert!(kinds(&value).is_empty());
        }
        let bad = [
            json!(99),
            json!(600),
            json!(200.0),
            json!("200"),
            json!(-1),
            Value::Null,
        ];
        for code in bad {
            let value = with("/steps/0/assertions/0/expected", code);
            assert_eq!(kinds(&value), vec![K::StatusOutOfRange]);
        }
    }

    #[test]
    fn pointers_are_validated() {
        for raw in ["amount_minor", "/a~2", "/a~"] {
            let value = with("/steps/0/assertions/1/pointer", json!(raw));
            assert_eq!(kinds(&value), vec![K::InvalidPointer]);
            let source = with("/steps/1/assertions/1/from/pointer", json!(raw));
            assert_eq!(kinds(&source), vec![K::InvalidPointer]);
        }
        for raw in ["", "/", "/a~1b~0c"] {
            let value = with("/steps/0/assertions/1/pointer", json!(raw));
            assert!(kinds(&value).is_empty());
        }
    }

    #[test]
    fn captures_must_refer_to_earlier_steps() {
        let forward = json!({
            "op": "json_equals_capture",
            "pointer": "/id",
            "from": {"step": "retrieve", "pointer": "/id"}
        });
        let value = with("/steps/0/assertions/1", forward);
        assert_eq!(kinds(&value), vec![K::ForwardCapture]);
        let own = with("/steps/1/assertions/1/from/step", json!("retrieve"));
        assert_eq!(kinds(&own), vec![K::ForwardCapture]);
        let unknown = with("/steps/1/assertions/1/from/step", json!("missing"));
        assert_eq!(kinds(&unknown), vec![K::UnknownCaptureStep]);
    }

    #[test]
    fn operator_fields_are_strict() {
        let unknown = with("/steps/0/assertions/0/op", json!("json_matches"));
        assert_eq!(kinds(&unknown), vec![K::UnknownOperator]);
        let mut extra = example();
        extra["steps"][0]["assertions"][0]["pointer"] = json!("/a");
        assert_eq!(kinds(&extra), vec![K::FieldNotAllowed]);
        let mut exists = example();
        exists["steps"][0]["assertions"][1]["op"] = json!("json_exists");
        assert_eq!(kinds(&exists), vec![K::FieldNotAllowed]);
        let no_expected = without("/steps/0/assertions/1", "expected");
        assert_eq!(kinds(&no_expected), vec![K::MissingOperatorField]);
        let no_pointer = without("/steps/0/assertions/1", "pointer");
        assert_eq!(kinds(&no_pointer), vec![K::MissingOperatorField]);
        let no_from = without("/steps/1/assertions/1", "from");
        assert_eq!(kinds(&no_from), vec![K::MissingOperatorField]);
    }

    #[test]
    fn expected_null_is_a_literal_not_a_missing_field() {
        let value = with("/steps/0/assertions/1/expected", Value::Null);
        let bytes = serde_json::to_vec(&value).expect("serializable");
        let contract = parse_contract(&bytes).expect("null literal is valid");
        let expected = Assertion::JsonEquals {
            pointer: pointer("/amount_minor"),
            expected: Value::Null,
        };
        assert_eq!(contract.steps()[0].assertions()[1], expected);
    }

    #[test]
    fn multiple_issues_are_reported_together() {
        let mut value = with("/id", json!("Bad"));
        value["target"] = json!("remote");
        value["steps"][1]["path"] = json!("relative");
        let bytes = serde_json::to_vec(&value).expect("serializable");
        let error = parse_contract(&bytes).unwrap_err();
        assert!(error.has(K::InvalidSlug));
        assert!(error.has(K::InvalidTarget));
        assert!(error.has(K::InvalidPath));
        assert!(!error.truncated());
        let location = Location::Field("/steps/1/path".to_owned());
        assert!(error
            .issues()
            .iter()
            .any(|issue| *issue.location() == location));
    }
}
