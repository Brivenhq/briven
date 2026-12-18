//! Builds the request of one format v2 step.
//!
//! Everything a contract or an earlier response contributes is placed by
//! construction, never by string substitution into a URL:
//!
//! - literal path segments were validated to need no encoding;
//! - a captured path segment is percent-encoded as one segment, and can be
//!   neither empty nor a dot segment, so it cannot add, remove or escape a
//!   path level;
//! - query and form names and values are percent-encoded;
//! - a captured JSON value replaces one existing location in the JSON body;
//! - the credential is a separate field that only a transport reads.
//!
//! Captured values used in a path, query or form must be non-empty strings or
//! integers of at most 1024 bytes. Anything else fails the step with
//! [`Failure::CaptureUnusable`] before a request is sent.
//!
//! The credential travels in `Authorization` and nowhere else. A finished
//! request whose path, query, headers or body contain the credential, as
//! written or in the encoding that part of the request uses, is not sent: the
//! step fails with [`Failure::SecretInRequest`]. That is what happens when an
//! API echoes the credential and a later step captures the echo, or when a
//! cursor is the credential. Only the credential itself is recognized, not a
//! transformed copy of it.

use briven_contract::assertions::Captures;
use briven_contract::v2::{Param, ParamValue, Segment, MAX_PARAM_VALUE_BYTES};
use briven_contract::validation::{Capture, Method, Step};
use serde_json::Value;

use crate::secret::Secret;
use crate::transport::Failure;

/// One request of a format v2 step, ready for a transport.
///
/// It has no `Debug`: the target and body can hold values captured from
/// responses, which are never printed.
pub struct Request<'a> {
    method: Method,
    target: String,
    headers: Vec<(&'a str, &'a str)>,
    bearer: Option<&'a Secret>,
    body: Option<Body>,
}

impl Request<'_> {
    pub fn method(&self) -> Method {
        self.method
    }

    /// The path and query in origin form, such as `/v1/items?limit=2`. It is
    /// ASCII and fully percent-encoded.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The contract's literal headers as lowercase name and value.
    pub fn headers(&self) -> &[(&str, &str)] {
        &self.headers
    }

    /// The credential to send as `Authorization: Bearer`, if the contract has
    /// `auth`.
    pub fn bearer(&self) -> Option<&Secret> {
        self.bearer
    }

    pub fn body(&self) -> Option<&Body> {
        self.body.as_ref()
    }

    /// Whether the target, a header or the body contains `secret`: as it is,
    /// percent-encoded as in a path, query or form, or escaped as in JSON.
    fn carries(&self, secret: &str) -> bool {
        let mut encoded = String::new();
        encode(secret, &mut encoded);
        // The JSON text of the secret as a string, without the two quotes.
        let quoted = Value::String(secret.to_owned()).to_string();
        let escaped = &quoted[1..quoted.len() - 1];
        let forms = [secret, encoded.as_str(), escaped];
        let holds = |text: &str| forms.iter().any(|form| text.contains(form));
        // A body that is not text cannot be searched, so it is not sent either.
        let body = self
            .body
            .as_ref()
            .map(|body| std::str::from_utf8(body.bytes()));
        holds(&self.target)
            || self
                .headers
                .iter()
                .any(|(name, value)| holds(name) || holds(value))
            || body.is_some_and(|body| body.map_or(true, holds))
    }
}

/// A request body and the content type the runner sets for it.
pub enum Body {
    Json(Vec<u8>),
    Form(String),
}

impl Body {
    pub fn content_type(&self) -> &'static str {
        match self {
            Self::Json(_) => "application/json",
            Self::Form(_) => "application/x-www-form-urlencoded",
        }
    }

    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Json(bytes) => bytes,
            Self::Form(text) => text.as_bytes(),
        }
    }
}

/// Builds the request for `step`. `cursor` is the pagination cursor for every
/// page after the first.
pub(crate) fn build<'a>(
    step: &'a Step,
    captures: &Captures,
    bearer: Option<&'a Secret>,
    cursor: Option<&str>,
) -> Result<Request<'a>, Failure> {
    let mut target = String::new();
    for segment in step.segments() {
        target.push('/');
        match segment {
            Segment::Literal(text) => target.push_str(text),
            Segment::Capture(capture) => {
                let value = scalar(capture, captures)?;
                if value == "." || value == ".." {
                    return Err(Failure::CaptureUnusable);
                }
                encode(&value, &mut target);
            }
        }
    }
    let mut query = pairs(step.query(), captures)?;
    if let (Some(paginate), Some(cursor)) = (step.paginate(), cursor) {
        if !query.is_empty() {
            query.push('&');
        }
        encode(paginate.cursor_param(), &mut query);
        query.push('=');
        encode(cursor, &mut query);
    }
    if !query.is_empty() {
        target.push('?');
        target.push_str(&query);
    }
    let body = match (step.json(), step.form()) {
        (Some(json), _) => Some(Body::Json(json_body(json, step, captures)?)),
        (None, Some(form)) => Some(Body::Form(pairs(form, captures)?)),
        (None, None) => None,
    };
    let headers = step.headers().iter();
    let request = Request {
        method: step.method(),
        target,
        headers: headers
            .map(|header| (header.name(), header.value()))
            .collect(),
        bearer,
        body,
    };
    match bearer {
        Some(secret) if request.carries(secret.expose()) => Err(Failure::SecretInRequest),
        _ => Ok(request),
    }
}

/// `name=value` pairs joined with `&`, each side percent-encoded.
fn pairs(params: &[Param], captures: &Captures) -> Result<String, Failure> {
    let mut out = String::new();
    for param in params {
        if !out.is_empty() {
            out.push('&');
        }
        encode(param.name(), &mut out);
        out.push('=');
        match param.value() {
            ParamValue::Literal(value) => encode(value, &mut out),
            ParamValue::Capture(capture) => encode(&scalar(capture, captures)?, &mut out),
        }
    }
    Ok(out)
}

fn json_body(json: &Value, step: &Step, captures: &Captures) -> Result<Vec<u8>, Failure> {
    let mut body = json.clone();
    for set in step.json_set() {
        let value = captured(set.source(), captures)?.clone();
        let slot = set.pointer().resolve_mut(&mut body);
        *slot.ok_or(Failure::CaptureUnusable)? = value;
    }
    serde_json::to_vec(&body).map_err(|_| Failure::Protocol)
}

fn captured<'a>(capture: &Capture, captures: &'a Captures) -> Result<&'a Value, Failure> {
    let body = captures.body(&capture.step);
    let value = body.and_then(|body| capture.pointer.resolve(body));
    value.ok_or(Failure::CaptureUnusable)
}

/// A captured value as text for a path, query or form: a non-empty string or
/// an integer, at most 1024 bytes.
fn scalar(capture: &Capture, captures: &Captures) -> Result<String, Failure> {
    let text = match captured(capture, captures)? {
        Value::String(text) => text.clone(),
        Value::Number(number) if number.is_u64() || number.is_i64() => number.to_string(),
        _ => return Err(Failure::CaptureUnusable),
    };
    usable(text).ok_or(Failure::CaptureUnusable)
}

/// A cursor or captured value that may be placed in a request.
pub(crate) fn usable(text: String) -> Option<String> {
    (!text.is_empty() && text.len() <= MAX_PARAM_VALUE_BYTES).then_some(text)
}

/// Percent-encodes every byte except the RFC 3986 unreserved characters.
pub(crate) fn encode(input: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use briven_contract::assertions::ResponseBody;
    use briven_contract::parse_versioned;
    use serde_json::json;

    fn encoded(input: &str) -> String {
        let mut out = String::new();
        encode(input, &mut out);
        out
    }

    /// A two-step contract whose second step is `step`, with the first step's
    /// captured body set to `first`.
    fn built(step: Value, first: Value) -> Result<(String, Option<String>), Failure> {
        built_with(step, first, None, None)
    }

    /// [`built`] with a credential and a pagination cursor.
    fn built_with(
        step: Value,
        first: Value,
        secret: Option<&str>,
        cursor: Option<&str>,
    ) -> Result<(String, Option<String>), Failure> {
        let contract = json!({
            "version": 2, "id": "c", "target": "local-demo",
            "allow_headers": ["X-Note"],
            "steps": [
                {"id": "first", "method": "GET", "path": "/first",
                 "assertions": [{"op": "status_is", "expected": 200}]},
                step
            ]
        });
        let bytes = serde_json::to_vec(&contract).expect("serializable");
        let contract = parse_versioned(&bytes).expect("fixture is valid");
        let mut captures = Captures::new();
        captures.record_passed_step("first", &ResponseBody::Json(first));
        let secret = secret.map(Secret::fixture);
        let request = build(&contract.steps()[1], &captures, secret.as_ref(), cursor)?;
        let body = request
            .body()
            .map(|body| String::from_utf8_lossy(body.bytes()).into_owned());
        Ok((request.target().to_owned(), body))
    }

    fn from(pointer: &str) -> Value {
        json!({"step": "first", "pointer": pointer})
    }

    fn get(path: &str, extra: Value) -> Value {
        let mut step = json!({"id": "second", "method": "GET", "path": path,
            "assertions": [{"op": "status_is", "expected": 200}]});
        let fields = extra.as_object().expect("object").clone();
        step.as_object_mut().expect("object").extend(fields);
        step
    }

    #[test]
    fn only_unreserved_characters_stay_unencoded() {
        assert_eq!(encoded("Az09-._~"), "Az09-._~");
        assert_eq!(encoded("a b"), "a%20b");
        assert_eq!(encoded("a/b?c#d&e=f"), "a%2Fb%3Fc%23d%26e%3Df");
        assert_eq!(encoded("100%"), "100%25");
        assert_eq!(encoded("expand[]"), "expand%5B%5D");
        assert_eq!(encoded("\r\n"), "%0D%0A");
        assert_eq!(encoded("\u{e9}\u{20ac}"), "%C3%A9%E2%82%AC");
        assert_eq!(encoded("%2e%2e"), "%252e%252e");
        // Sub-delimiters and the rest of the reserved set are encoded too: a
        // `+` left as it is would be read as a space in a form body.
        assert_eq!(encoded("+"), "%2B");
        assert_eq!(encoded("*"), "%2A");
        assert_eq!(encoded(":@!$'(),;"), "%3A%40%21%24%27%28%29%2C%3B");
        assert_eq!(
            encoded("[]<>\"{}|\\^`"),
            "%5B%5D%3C%3E%22%7B%7D%7C%5C%5E%60"
        );
        // Every byte value: only the 66 unreserved characters pass through.
        let mut unchanged = 0;
        for byte in 0..=u8::MAX {
            let text = String::from_utf8_lossy(&[byte]).into_owned();
            if byte.is_ascii() && encoded(&text) == text {
                unchanged += 1;
                assert!(byte.is_ascii_alphanumeric() || b"-._~".contains(&byte));
            }
        }
        assert_eq!(unchanged, 66);
    }

    #[test]
    fn a_cursor_and_its_parameter_name_are_encoded_into_the_query() {
        let step = get(
            "/v1/items",
            json!({"query": [{"name": "limit", "value": "2"}],
                   "paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "page[after]+1",
                                "max_pages": 3}}),
        );
        let (first_page, _) = built(step.clone(), json!({})).expect("builds");
        assert_eq!(first_page, "/v1/items?limit=2");
        let (next, _) =
            built_with(step.clone(), json!({}), None, Some("a b&c=d+e")).expect("builds");
        assert_eq!(
            next,
            "/v1/items?limit=2&page%5Bafter%5D%2B1=a%20b%26c%3Dd%2Be"
        );
        // Without other query parameters the cursor opens the query.
        let alone = get(
            "/v1/items",
            json!({"paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "after",
                                "max_pages": 3}}),
        );
        let (next, _) = built_with(alone, json!({}), None, Some("x")).expect("builds");
        assert_eq!(next, "/v1/items?after=x");
    }

    #[test]
    fn the_credential_is_never_built_into_a_path_query_header_or_body() {
        // One with only unreserved characters, one that every encoding changes.
        for secret in ["tok_PLANTED-fixture.0123456789", "p@ss/w\"rd\\+%&= #1"] {
            let around = format!("x{secret}y");
            let path = get(
                "/v1/items/{id}",
                json!({"path_params": [{"name": "id", "from": from("/id")}]}),
            );
            let query = get(
                "/v1/items",
                json!({"query": [{"name": "q", "from": from("/id")}]}),
            );
            let form = json!({"id": "second", "method": "POST", "path": "/v1/items",
                "form": [{"name": "note", "from": from("/id")}],
                "assertions": [{"op": "status_is", "expected": 200}]});
            let body = json!({"id": "second", "method": "POST", "path": "/v1/items",
                "json": {"note": null, "kept": 1},
                "json_set": [{"pointer": "/note", "from": from("/id")}],
                "assertions": [{"op": "status_is", "expected": 200}]});
            for step in [&path, &query, &form, &body] {
                // The whole value, and the value inside a longer one.
                for echoed in [secret, around.as_str()] {
                    let first = json!({"id": echoed});
                    let failure = built_with(step.clone(), first, Some(secret), None).err();
                    assert_eq!(failure, Some(Failure::SecretInRequest), "{step}");
                }
                // Another value, or no credential in play: the request is built.
                let other = json!({"id": "ord_1"});
                assert!(built_with(step.clone(), other, Some(secret), None).is_ok());
                let echo = json!({"id": secret});
                assert!(built_with(step.clone(), echo, None, None).is_ok());
            }
            // Anywhere inside a captured JSON value: nested, or as a key.
            for nested in [
                json!({"id": {"deep": [1, {"k": secret}]}}),
                json!({"id": {secret: true}}),
                json!({"id": [around]}),
            ] {
                let failure = built_with(body.clone(), nested, Some(secret), None).err();
                assert_eq!(failure, Some(Failure::SecretInRequest));
            }
            // As the pagination cursor.
            let paged = get(
                "/v1/items",
                json!({"paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "after",
                                    "max_pages": 3}}),
            );
            for cursor in [secret, around.as_str()] {
                let failure = built_with(paged.clone(), json!({}), Some(secret), Some(cursor));
                assert_eq!(failure.err(), Some(Failure::SecretInRequest));
            }
            assert!(built_with(paged, json!({}), Some(secret), Some("next-page")).is_ok());
        }
    }

    #[test]
    fn a_credential_written_into_the_contract_is_not_sent_either() {
        // Nothing marks these literals as a key, so validation accepts them;
        // the request that would carry the credential is still not built.
        let secret = "tok-PLANTED.fixture-0123456789";
        let literal_path = get(&format!("/v1/{secret}/x"), json!({}));
        let literal_query = get(
            "/v1/items",
            json!({"query": [{"name": "k", "value": secret}]}),
        );
        let literal_header = get(
            "/v1/items",
            json!({"headers": [{"name": "X-Note", "value": format!("v {secret}")}]}),
        );
        let literal_body = json!({"id": "second", "method": "POST", "path": "/v1/items",
            "json": {"k": [secret]},
            "assertions": [{"op": "status_is", "expected": 200}]});
        for step in [literal_path, literal_query, literal_header, literal_body] {
            let failure = built_with(step.clone(), json!({}), Some(secret), None).err();
            assert_eq!(failure, Some(Failure::SecretInRequest), "{step}");
            assert!(built_with(step, json!({}), Some("another-credential"), None).is_ok());
        }
        // A number can spell a credential made of digits.
        let numeric = json!({"id": "second", "method": "POST", "path": "/v1/items",
            "json": {"n": null},
            "json_set": [{"pointer": "/n", "from": from("/n")}],
            "assertions": [{"op": "status_is", "expected": 200}]});
        let first = json!({"n": 9_912_345_678_u64});
        let failure = built_with(numeric.clone(), first.clone(), Some("12345678"), None).err();
        assert_eq!(failure, Some(Failure::SecretInRequest));
        assert!(built_with(numeric, first, Some("87654321"), None).is_ok());
    }

    #[test]
    fn a_captured_path_segment_is_one_encoded_segment() {
        let step = get(
            "/v1/items/{id}/lines",
            json!({"path_params": [{"name": "id", "from": from("/id")}]}),
        );
        let (target, _) = built(step.clone(), json!({"id": "in_123"})).expect("builds");
        assert_eq!(target, "/v1/items/in_123/lines");
        let (target, _) = built(step.clone(), json!({"id": 42})).expect("builds");
        assert_eq!(target, "/v1/items/42/lines");
        let (target, _) = built(step.clone(), json!({"id": "a/b?c=d#e"})).expect("builds");
        assert_eq!(target, "/v1/items/a%2Fb%3Fc%3Dd%23e/lines");
        let (target, _) = built(step, json!({"id": "../../admin"})).expect("builds");
        assert_eq!(target, "/v1/items/..%2F..%2Fadmin/lines");
    }

    #[test]
    fn unusable_captured_values_stop_the_request() {
        let step = get(
            "/v1/items/{id}",
            json!({"path_params": [{"name": "id", "from": from("/id")}]}),
        );
        // 1024 bytes is the longest usable value; one more is refused.
        assert_eq!(MAX_PARAM_VALUE_BYTES, 1024);
        let longest = "x".repeat(1024);
        let (target, _) = built(step.clone(), json!({"id": longest})).expect("builds");
        assert_eq!(target, format!("/v1/items/{longest}"));
        let too_long = "x".repeat(MAX_PARAM_VALUE_BYTES + 1);
        let unusable = [
            json!({}),
            json!({"id": null}),
            json!({"id": ""}),
            json!({"id": "."}),
            json!({"id": ".."}),
            json!({"id": true}),
            json!({"id": 1.5}),
            json!({"id": ["in_1"]}),
            json!({"id": {"nested": "in_1"}}),
            json!({"id": too_long}),
        ];
        for body in unusable {
            let failure = built(step.clone(), body.clone()).err();
            assert_eq!(failure, Some(Failure::CaptureUnusable), "{body}");
        }
        let query = get(
            "/v1/items",
            json!({"query": [{"name": "customer", "from": from("/id")}]}),
        );
        for body in [json!({}), json!({"id": ""}), json!({"id": false})] {
            let failure = built(query.clone(), body.clone()).err();
            assert_eq!(failure, Some(Failure::CaptureUnusable), "{body}");
        }
    }

    #[test]
    fn query_and_form_pairs_are_encoded_in_contract_order() {
        let step = json!({"id": "second", "method": "POST", "path": "/v1/items",
            "query": [{"name": "expand[]", "value": "a b"},
                      {"name": "customer", "from": from("/id")},
                      {"name": "empty", "value": ""}],
            "form": [{"name": "amount", "value": "2000"},
                     {"name": "metadata[note]", "value": "caf\u{e9} & cr\u{e8}me"},
                     {"name": "customer", "from": from("/id")},
                     {"name": "count", "from": from("/count")}],
            "assertions": [{"op": "status_is", "expected": 200}]});
        let (target, body) = built(step, json!({"id": "cus_1&x=y", "count": -7})).expect("builds");
        assert_eq!(
            target,
            "/v1/items?expand%5B%5D=a%20b&customer=cus_1%26x%3Dy&empty="
        );
        let expected = "amount=2000&metadata%5Bnote%5D=caf%C3%A9%20%26%20cr%C3%A8me\
                        &customer=cus_1%26x%3Dy&count=-7";
        assert_eq!(body.as_deref(), Some(expected));
    }

    #[test]
    fn a_captured_json_value_keeps_its_type() {
        let step = json!({"id": "second", "method": "POST", "path": "/v1/items",
            "json": {"customer": null, "lines": [{"amount": 0}], "note": "kept"},
            "json_set": [{"pointer": "/customer", "from": from("/id")},
                         {"pointer": "/lines/0/amount", "from": from("/amount")}],
            "assertions": [{"op": "status_is", "expected": 200}]});
        let (_, body) =
            built(step.clone(), json!({"id": "cus_1", "amount": 1500})).expect("builds");
        let body: Value = serde_json::from_str(&body.expect("has a body")).expect("JSON");
        let expected = json!({"customer": "cus_1", "lines": [{"amount": 1500}], "note": "kept"});
        assert_eq!(body, expected);
        let failure = built(step, json!({"id": "cus_1"})).err();
        assert_eq!(failure, Some(Failure::CaptureUnusable));
    }
}
