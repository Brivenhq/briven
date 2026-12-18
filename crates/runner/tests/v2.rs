//! Format v2 through the runner's public API: request building, the secret,
//! destinations, pagination and pacing with fake transports, then the same
//! guarantees on real loopback sockets. Nothing here leaves the machine.

use briven_runner::remote::Http;
use briven_runner::request::Request;
use briven_runner::result::{Rejection, Report, Status};
use briven_runner::transport::*;
use briven_runner::{run, run_with, Options, REMOTE_REQUEST_INTERVAL};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::future::{pending, Future};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::Instant;

const V1_EXAMPLE: &[u8] = include_bytes!("../../../examples/invoice.contract.json");
/// A fake credential planted in the environment of every run that has `auth`.
/// It has no provider's shape, so a contract for any fixture host may send it.
/// No eight characters of it in a row can occur in a report by chance: none
/// is a word, a run of digits or a run of hexadecimal digits.
const PLANTED: &str = "token-x-PLANTEDsecretVALUEq7Xw8Zk9Jy";
/// A fake credential shaped like a Stripe test key. Key-shaped fixtures are
/// written in pieces, so this file holds nothing a secret scanner reports.
const STRIPE_SHAPED: &str = concat!("sk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
/// The same for a restricted test key, and for keys marked live.
const STRIPE_RESTRICTED: &str = concat!("rk_", "test_", "PLANTEDsecretVALUE");
const LIVE: &str = concat!("sk_", "live_", "PLANTEDsecretVALUE");
const STRIPE: &str = "api.stripe.com";
const ENV_NAME: &str = "BRIVEN_FIXTURE_KEY";
const HOST: &str = "api.fixture.test";
const LOOPBACK: &str = "http://127.0.0.1:8089";

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// A v2 contract. `host` makes it a `remote` contract for that host.
fn contract(host: Option<&str>, auth: bool, steps: Value) -> Vec<u8> {
    let mut doc = json!({"version": 2, "id": "v2-fixture", "steps": steps,
        "allow_headers": ["Idempotency-Key", "X-Api-Version"]});
    match host {
        Some(host) => {
            doc["target"] = json!("remote");
            doc["allow_hosts"] = json!([host]);
        }
        None => doc["target"] = json!("local-demo"),
    }
    if auth {
        doc["auth"] = json!({"scheme": "bearer", "token": {"env": ENV_NAME}});
    }
    serde_json::to_vec(&doc).unwrap()
}

/// A GET step that asserts status 200, with `extra` fields merged in.
fn get(id: &str, path: &str, extra: Value) -> Value {
    let mut step = json!({"id": id, "method": "GET", "path": path,
        "assertions": [{"op": "status_is", "expected": 200}]});
    let extra = extra.as_object().unwrap().clone();
    step.as_object_mut().unwrap().extend(extra);
    step
}

fn plain_steps(count: usize) -> Value {
    let steps = (0..count).map(|n| get(&format!("s{n}"), "/ping", json!({})));
    Value::Array(steps.collect())
}

/// A one-variable environment that records every lookup.
struct Env {
    value: Option<OsString>,
    reads: RefCell<Vec<String>>,
}

impl Env {
    fn holding(value: &str) -> Self {
        Self {
            value: Some(value.into()),
            reads: RefCell::default(),
        }
    }

    fn unset() -> Self {
        Self {
            value: None,
            reads: RefCell::default(),
        }
    }

    fn read(&self, name: &str) -> Option<OsString> {
        self.reads.borrow_mut().push(name.to_owned());
        self.value.clone()
    }

    fn reads(&self) -> Vec<String> {
        self.reads.borrow().clone()
    }
}

async fn go(
    bytes: &[u8],
    base: Option<&str>,
    allow: Option<&str>,
    env: &Env,
    transport: &mut impl Transport,
) -> Report {
    go_until(bytes, base, allow, env, transport, pending()).await
}

async fn go_until(
    bytes: &[u8],
    base: Option<&str>,
    allow: Option<&str>,
    env: &Env,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    confirming(bytes, base, allow, Some(ENV_NAME), env, transport, cancel).await
}

/// A run with an explicit `--allow-env` value. Every other helper confirms
/// [`ENV_NAME`], the variable the fixtures' `auth` names.
async fn confirming(
    bytes: &[u8],
    base: Option<&str>,
    allow_host: Option<&str>,
    allow_env: Option<&str>,
    env: &Env,
    transport: &mut impl Transport,
    cancel: impl Future<Output = ()>,
) -> Report {
    let lookup = |name: &str| env.read(name);
    let options = Options {
        base_url: base,
        allow_host,
        allow_env,
        env: &lookup,
    };
    run_with(bytes, &options, transport, cancel).await
}

/// A name, a contract, the replies it receives, the status and reason it must
/// end in, and how many requests it may send.
type Scenario<'a> = (
    String,
    &'a [u8],
    Vec<Result<Response, Failure>>,
    Status,
    Option<&'static str>,
    usize,
);

/// A contract, `--base-url`, the `--allow-host` value, whether the transport
/// can go remote, and the rejection that must follow.
type RejectedRun<'a> = (&'a [u8], Option<&'a str>, Option<&'a str>, bool, Rejection);

/// What a v2 transport was asked to send.
#[derive(Debug, Clone, PartialEq)]
struct Sent {
    destination: Destination,
    method: &'static str,
    target: String,
    headers: Vec<(String, String)>,
    bearer: Option<String>,
    content_type: Option<&'static str>,
    body: Option<String>,
}

#[derive(Default)]
struct Fake {
    remote: bool,
    delay: Duration,
    sent: Vec<Sent>,
    started: Vec<Instant>,
    replies: VecDeque<Result<Response, Failure>>,
    v1_calls: usize,
}

impl Fake {
    fn replying(replies: impl IntoIterator<Item = Result<Response, Failure>>) -> Self {
        Self {
            replies: replies.into_iter().collect(),
            ..Self::default()
        }
    }

    fn remote(replies: impl IntoIterator<Item = Result<Response, Failure>>) -> Self {
        Self {
            remote: true,
            ..Self::replying(replies)
        }
    }

    fn targets(&self) -> Vec<&str> {
        self.sent.iter().map(|sent| sent.target.as_str()).collect()
    }
}

impl Transport for Fake {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        self.v1_calls += 1;
        Err(Failure::Protocol)
    }

    fn remote_ready(&self) -> bool {
        self.remote
    }

    async fn send_request(
        &mut self,
        destination: &Destination,
        request: &Request<'_>,
    ) -> Result<Response, Failure> {
        self.started.push(Instant::now());
        let headers = request.headers().iter();
        self.sent.push(Sent {
            destination: destination.clone(),
            method: request.method().as_str(),
            target: request.target().to_owned(),
            headers: headers
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            bearer: request.bearer().map(|secret| secret.expose().to_owned()),
            content_type: request.body().map(|body| body.content_type()),
            body: request
                .body()
                .map(|body| String::from_utf8(body.bytes().to_vec()).unwrap()),
        });
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        self.replies.pop_front().expect("unexpected request")
    }
}

/// A transport written for format v1: it implements `send` and nothing else.
#[derive(Default)]
struct V1Only {
    calls: usize,
    replies: VecDeque<Response>,
}

impl Transport for V1Only {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        self.calls += 1;
        Ok(self.replies.pop_front().expect("unexpected request"))
    }
}

fn reply(status: u16, body: Value) -> Result<Response, Failure> {
    Ok(Response {
        status,
        bytes: body.to_string().into_bytes(),
    })
}

fn ok(body: Value) -> Result<Response, Failure> {
    reply(200, body)
}

/// A copy of a reply, which `Response` does not provide by itself.
fn clone(reply: &Result<Response, Failure>) -> Result<Response, Failure> {
    match reply {
        Ok(response) => Ok(Response {
            status: response.status,
            bytes: response.bytes.clone(),
        }),
        Err(failure) => Err(*failure),
    }
}

fn raw(bytes: &[u8]) -> Result<Response, Failure> {
    Ok(Response {
        status: 200,
        bytes: bytes.to_vec(),
    })
}

/// Every way a report can be printed: text, JSON and both debug forms.
fn outputs(report: &Report) -> String {
    let json = serde_json::to_string(report).unwrap();
    let pretty = serde_json::to_string_pretty(report).unwrap();
    format!("{report}\n{json}\n{pretty}\n{report:?}\n{report:#?}")
}

/// Parts of a key-shaped fixture that Briven's own fixed messages also use.
/// They are public words, not secret material.
const PUBLIC_PARTS: [&str; 4] = ["sk_test_", "rk_test_", "production", "github_pat_"];

/// Standard base64, for looking for an encoded secret.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let group = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let bits = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for index in 0..4 {
            let sextet = (bits >> (18 - 6 * index)) & 63;
            let shown = index <= chunk.len();
            out.push(if shown {
                char::from(ALPHABET[sextet as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// Fails if `text` contains `secret` whole, any eight characters of it in a
/// row, or a common encoding of it. Letter case is ignored.
fn assert_absent(text: &str, secret: &str, context: &str) {
    // A value that is only a public word holds nothing that could leak.
    if PUBLIC_PARTS.contains(&secret) {
        return;
    }
    let bytes = secret.as_bytes();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let decimal = format!("{bytes:?}");
    let folded = text.to_ascii_lowercase();
    let whole = [secret, hex.as_str(), decimal.trim_matches(['[', ']'])];
    for needle in whole {
        assert!(
            !folded.contains(&needle.to_ascii_lowercase()),
            "{context}: output holds the secret"
        );
    }
    // Base64 of the secret alone and as it is sent, in both alphabets. The
    // last group depends on what follows the secret, so it is left out.
    for plain in [secret.to_owned(), format!("Bearer {secret}")] {
        let encoded = base64(plain.as_bytes());
        let stem = &encoded[..encoded.len().saturating_sub(4)];
        let url_safe = stem.replace('+', "-").replace('/', "_");
        assert!(
            stem.len() < 8 || !(text.contains(stem) || text.contains(&url_safe)),
            "{context}: output holds the secret in base64"
        );
    }
    // Every run of eight characters: a prefix, a suffix or a middle part.
    for part in bytes.windows(8) {
        let Ok(part) = std::str::from_utf8(part) else {
            continue;
        };
        let part = part.to_ascii_lowercase();
        if PUBLIC_PARTS.iter().any(|public| public.contains(&part)) {
            continue;
        }
        assert!(
            !folded.contains(&part),
            "{context}: output holds part of the secret"
        );
    }
    for marker in ["PLANTED", "secretVALUE"] {
        assert!(!text.contains(marker), "{context}: output holds {marker}");
    }
}

#[test]
fn the_leak_check_finds_a_secret_whole_in_part_and_encoded() {
    let caught = |text: String| {
        std::panic::catch_unwind(|| assert_absent(&text, STRIPE_SHAPED, "self-test")).is_err()
    };
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
    assert_eq!(base64(b"M"), "TQ==");
    let hex: String = STRIPE_SHAPED
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let leaks = [
        STRIPE_SHAPED.to_owned(),
        STRIPE_SHAPED.to_ascii_uppercase(),
        format!(
            "key ending in {}",
            &STRIPE_SHAPED[STRIPE_SHAPED.len() - 8..]
        ),
        format!("key starting with {}", &STRIPE_SHAPED[..12]),
        format!("x{}y", &STRIPE_SHAPED[10..18]),
        hex,
        format!("{:?}", STRIPE_SHAPED.as_bytes()),
        base64(STRIPE_SHAPED.as_bytes()),
        base64(format!("Bearer {STRIPE_SHAPED}").as_bytes()),
        format!("{}:", base64(STRIPE_SHAPED.as_bytes()).replace('+', "-")),
    ];
    for leak in leaks {
        assert!(caught(format!("run: passed {leak} in 3 ms")), "{leak}");
    }
    // What a clean report may say: the public prefix, and unrelated text.
    for clean in [
        "a key that starts with sk_test_ or rk_test_",
        "the credential is marked live or production",
        "run: passed in 3 ms",
        "",
    ] {
        assert!(!caught(clean.to_owned()), "{clean}");
    }
}

fn assert_clean(report: &Report, context: &str) {
    assert_absent(&outputs(report), PLANTED, context);
}

fn loopback() -> Destination {
    Destination::Loopback(Origin::parse(LOOPBACK).unwrap())
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

fn order_steps() -> Value {
    json!([
        {"id": "create", "method": "POST", "path": "/v1/orders",
         "headers": [{"name": "Idempotency-Key", "value": "order-key-1"},
                     {"name": "X-Api-Version", "value": "2026-01-01"}],
         "form": [{"name": "amount", "value": "2000"},
                  {"name": "metadata[note]", "value": "a b&c"}],
         "assertions": [{"op": "status_is", "expected": 200}]},
        {"id": "fetch", "method": "GET", "path": "/v1/orders/{id}/lines",
         "path_params": [{"name": "id", "from": {"step": "create", "pointer": "/id"}}],
         "query": [{"name": "expand[]", "value": "customer"},
                   {"name": "customer", "from": {"step": "create", "pointer": "/customer"}}],
         "assertions": [{"op": "json_equals_capture", "pointer": "/id",
                         "from": {"step": "create", "pointer": "/id"}}]},
        {"id": "note", "method": "POST", "path": "/v1/notes",
         "json": {"order": null, "count": 0, "text": "kept"},
         "json_set": [{"pointer": "/order", "from": {"step": "create", "pointer": "/id"}},
                      {"pointer": "/count", "from": {"step": "create", "pointer": "/count"}}],
         "assertions": [{"op": "status_is", "expected": 200}]}
    ])
}

fn order_replies() -> [Result<Response, Failure>; 3] {
    let created = json!({"id": "ord 1/x", "customer": "cus_9", "count": 3});
    [ok(created), ok(json!({"id": "ord 1/x"})), ok(json!({}))]
}

#[tokio::test]
async fn headers_query_form_path_and_json_reach_the_transport_as_built() {
    let bytes = contract(None, true, order_steps());
    let env = Env::holding(PLANTED);
    let mut fake = Fake::replying(order_replies());
    let report = go(&bytes, Some(LOOPBACK), None, &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.v1_calls, 0);

    let [create, fetch, note] = fake.sent.as_slice() else {
        panic!("three requests, got {}", fake.sent.len());
    };
    let expected = Sent {
        destination: loopback(),
        method: "POST",
        target: "/v1/orders".to_owned(),
        headers: vec![
            ("idempotency-key".to_owned(), "order-key-1".to_owned()),
            ("x-api-version".to_owned(), "2026-01-01".to_owned()),
        ],
        bearer: Some(PLANTED.to_owned()),
        content_type: Some("application/x-www-form-urlencoded"),
        body: Some("amount=2000&metadata%5Bnote%5D=a%20b%26c".to_owned()),
    };
    assert_eq!(create, &expected);

    // The captured ID is one encoded path segment; its slash cannot add a level.
    assert_eq!(fetch.method, "GET");
    assert_eq!(
        fetch.target,
        "/v1/orders/ord%201%2Fx/lines?expand%5B%5D=customer&customer=cus_9"
    );
    assert!(fetch.headers.is_empty(), "headers are per step");
    assert_eq!(fetch.bearer.as_deref(), Some(PLANTED));
    assert_eq!((fetch.content_type, fetch.body.as_deref()), (None, None));

    assert_eq!(note.target, "/v1/notes");
    assert_eq!(note.content_type, Some("application/json"));
    let body: Value = serde_json::from_str(note.body.as_deref().unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"order": "ord 1/x", "count": 3, "text": "kept"})
    );
    assert_clean(&report, "passing run");
}

#[tokio::test]
async fn a_captured_value_that_cannot_be_placed_stops_the_run_before_the_request() {
    for created in [
        json!({"customer": "cus_9"}),
        json!({"id": null, "customer": "cus_9"}),
        json!({"id": "", "customer": "cus_9"}),
        json!({"id": "..", "customer": "cus_9"}),
        json!({"id": ["a"], "customer": "cus_9"}),
        json!({"id": 1.5, "customer": "cus_9"}),
        json!({"id": "x".repeat(1025), "customer": "cus_9"}),
        json!({"id": "ord_1", "customer": {"id": "cus_9"}}),
        json!({"id": "ord_1"}),
    ] {
        let bytes = contract(None, false, order_steps());
        let mut fake = Fake::replying([ok(created.clone())]);
        let report = go(&bytes, Some(LOOPBACK), None, &Env::unset(), &mut fake).await;
        assert_eq!(
            fake.sent.len(),
            1,
            "{created}: the second request must not be sent"
        );
        assert_eq!(report.status, Status::ExecutionError, "{created}");
        assert_eq!(report.status.exit_code(), 3);
        assert_eq!(report.reason, Some("captured value unusable in request"));
        assert_eq!(report.steps[1].status, Status::ExecutionError);
        assert!(report.steps[1].assertions.is_empty());
        assert_eq!(report.steps[2].status, Status::Skipped);
    }
}

// ---------------------------------------------------------------------------
// The secret
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_secret_is_read_once_and_only_the_transport_sees_it() {
    let bytes = contract(None, true, plain_steps(3));
    let env = Env::holding(PLANTED);
    let mut fake = Fake::replying([ok(json!({})), ok(json!({})), ok(json!({}))]);
    let report = go(&bytes, Some(LOOPBACK), None, &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(env.reads(), [ENV_NAME], "one lookup, of the named variable");
    assert_eq!(fake.sent.len(), 3);
    for sent in &fake.sent {
        assert_eq!(sent.bearer.as_deref(), Some(PLANTED));
        // The credential is a field of its own: never a header pair, the
        // target or the body.
        assert_absent(
            &format!("{:?}", (&sent.headers, &sent.target, &sent.body)),
            PLANTED,
            "request",
        );
    }
    assert_clean(&report, "passing run");

    // No `auth`, no lookup and no credential.
    let bytes = contract(None, false, plain_steps(1));
    let mut fake = Fake::replying([ok(json!({}))]);
    let report = go(&bytes, Some(LOOPBACK), None, &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(env.reads(), [ENV_NAME], "no further lookup");
    assert_eq!(fake.sent[0].bearer, None);
}

#[tokio::test]
async fn the_secret_variable_is_read_only_when_allow_env_names_it() {
    let local = contract(None, true, plain_steps(1));
    let remote = contract(Some(HOST), true, plain_steps(1));
    let no_auth = contract(None, false, plain_steps(1));
    let longest = format!("B{}", "X".repeat(63));
    let too_long = format!("B{}", "X".repeat(64));

    // (contract, --base-url, --allow-host, --allow-env, rejection)
    type Case<'a> = (
        &'a [u8],
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Rejection,
    );
    let mut cases: Vec<Case<'_>> = vec![];
    // Not confirmed: no name at all, or another name.
    for name in [
        None,
        Some("BRIVEN_OTHER_KEY"),
        Some("BRIVEN_FIXTURE_KEY2"),
        Some("BRIVEN_FIXTURE_KE"),
        Some("BRIVEN_FIXTURE"),
        Some("KEY"),
        Some(longest.as_str()),
    ] {
        let rejection = Rejection::SecretNotConfirmed;
        cases.push((&local, Some(LOOPBACK), None, name, rejection));
        cases.push((&remote, Some(LOOPBACK), None, name, rejection));
        cases.push((&remote, None, Some(HOST), name, rejection));
    }
    // Not a variable name: refused for every contract, also when the contract
    // reads nothing.
    for bad in [
        "briven_fixture_key",
        "Briven_Fixture_Key",
        "$BRIVEN_FIXTURE_KEY",
        "%BRIVEN_FIXTURE_KEY%",
        "BRIVEN_FIXTURE_KEY=PLANTEDsecretVALUE",
        "BRIVEN FIXTURE KEY",
        "BRIVEN-FIXTURE-KEY",
        "BRIVEN_FIXTURE_KEY ",
        " BRIVEN_FIXTURE_KEY",
        "1BRIVEN",
        "_BRIVEN",
        "BRIVEN_FIXTURE_KEY\n",
        too_long.as_str(),
        "",
    ] {
        let rejection = Rejection::AllowEnv;
        cases.push((&local, Some(LOOPBACK), None, Some(bad), rejection));
        cases.push((&remote, None, Some(HOST), Some(bad), rejection));
        cases.push((&no_auth, Some(LOOPBACK), None, Some(bad), rejection));
        cases.push((V1_EXAMPLE, Some(LOOPBACK), None, Some(bad), rejection));
    }
    for (bytes, base, allow, name, rejection) in cases {
        let context = format!("{rejection:?} for {name:?}");
        // Whatever the variable holds, it is not read, so the reason is the
        // same for a valid key, a live key and an unset variable.
        for env in [Env::holding(PLANTED), Env::holding(LIVE), Env::unset()] {
            let mut fake = Fake::remote([]);
            let run = confirming(bytes, base, allow, name, &env, &mut fake, pending());
            let report = run.await;
            assert_eq!(report.status, Status::Invalid, "{context}");
            assert_eq!(report.status.exit_code(), 2, "{context}");
            assert_eq!(report.reason, Some(rejection.reason()), "{context}");
            assert!(report.steps.is_empty() && report.contract_id.is_none());
            assert!(
                fake.sent.is_empty() && fake.v1_calls == 0,
                "{context}: nothing may be sent"
            );
            assert!(env.reads().is_empty(), "{context}: no variable may be read");
            let text = report.to_string();
            assert!(
                text.contains(&format!("  hint: {}", rejection.hint())),
                "{text}"
            );
            // Neither the contract's variable name nor a refused name is shown.
            let shown = outputs(&report);
            assert!(!shown.contains(ENV_NAME), "{context}");
            for name in name.iter().filter(|name| name.len() > 3) {
                assert!(!shown.contains(name), "{context}");
            }
            assert_clean(&report, &context);
            assert_absent(&shown, LIVE, &context);
        }
    }

    // The host is settled first: an unconfirmed host is reported as such.
    let env = Env::holding(PLANTED);
    let mut fake = Fake::remote([]);
    let report = confirming(&remote, None, None, None, &env, &mut fake, pending()).await;
    assert_eq!(report.reason, Some(Rejection::HostNotConfirmed.reason()));
    let mut fake = Fake::replying([]);
    let report = confirming(&remote, None, Some(HOST), None, &env, &mut fake, pending()).await;
    assert_eq!(report.reason, Some(Rejection::RemoteUnavailable.reason()));
    assert!(env.reads().is_empty());

    // Confirmed: one read, of that variable only.
    for (bytes, base, allow) in [
        (&local, Some(LOOPBACK), None),
        (&remote, Some(LOOPBACK), None),
        (&remote, None, Some(HOST)),
    ] {
        let env = Env::holding(PLANTED);
        let mut fake = Fake::remote([ok(json!({}))]);
        let name = Some(ENV_NAME);
        let run = confirming(bytes, base, allow, name, &env, &mut fake, pending());
        let report = run.await;
        assert_eq!(report.status, Status::Passed, "{base:?} {allow:?}");
        assert_eq!(env.reads(), [ENV_NAME], "{base:?} {allow:?}");
        assert_eq!(fake.sent[0].bearer.as_deref(), Some(PLANTED));
    }

    // A contract without `auth` reads nothing, whatever was confirmed.
    for bytes in [no_auth.as_slice(), V1_EXAMPLE] {
        for name in [ENV_NAME, "BRIVEN_OTHER_KEY"] {
            let env = Env::holding(PLANTED);
            let mut fake = Fake::replying([ok(json!({}))]);
            let base = Some(LOOPBACK);
            let run = confirming(bytes, base, None, Some(name), &env, &mut fake, pending());
            let report = run.await;
            assert_ne!(report.status, Status::Invalid);
            assert!(env.reads().is_empty());
        }
    }
}

/// One run confirms one host and one variable. Each confirmation belongs to
/// the contract being run, so a host confirmed for one contract can never be
/// combined with a variable confirmed for another.
#[tokio::test]
async fn a_confirmation_for_one_contract_never_serves_another() {
    let other_host = "api.other.test";
    let with_env = |host: &str, env_name: &str| {
        let mut doc: Value =
            serde_json::from_slice(&contract(Some(host), true, plain_steps(1))).expect("fixture");
        doc["auth"]["token"]["env"] = json!(env_name);
        serde_json::to_vec(&doc).unwrap()
    };
    // What the operator confirmed: HOST with ENV_NAME.
    let confirmed = with_env(HOST, ENV_NAME);
    let wrong_env = with_env(HOST, "BRIVEN_OTHER_KEY");
    let wrong_host = with_env(other_host, ENV_NAME);
    let wrong_both = with_env(other_host, "BRIVEN_OTHER_KEY");
    for (bytes, rejection) in [
        (&wrong_env, Rejection::SecretNotConfirmed),
        (&wrong_host, Rejection::HostNotConfirmed),
        (&wrong_both, Rejection::HostNotConfirmed),
    ] {
        let env = Env::holding(PLANTED);
        let mut fake = Fake::remote([]);
        let name = Some(ENV_NAME);
        let run = confirming(bytes, None, Some(HOST), name, &env, &mut fake, pending());
        let report = run.await;
        assert_eq!(report.reason, Some(rejection.reason()));
        assert!(fake.sent.is_empty(), "nothing may be sent");
        assert!(env.reads().is_empty(), "no variable may be read");
        assert_clean(&report, "another contract");
    }
    let env = Env::holding(PLANTED);
    let mut fake = Fake::remote([ok(json!({}))]);
    let name = Some(ENV_NAME);
    let run = confirming(
        &confirmed,
        None,
        Some(HOST),
        name,
        &env,
        &mut fake,
        pending(),
    );
    assert_eq!(run.await.status, Status::Passed);
    assert_eq!(env.reads(), [ENV_NAME]);
}

#[tokio::test]
async fn a_missing_unusable_or_live_secret_is_refused_before_any_request() {
    let long = format!("PLANTED{}", "x".repeat(506));
    let longest = format!("PLANTED{}", "x".repeat(505));
    let cases: [(Option<&str>, Rejection); 18] = [
        (None, Rejection::SecretMissing),
        (Some(""), Rejection::SecretMissing),
        (Some("PLANTED secretVALUE"), Rejection::SecretUnusable),
        (Some("PLANTEDsecretVALUE\n"), Rejection::SecretUnusable),
        (
            Some("PLANTED\r\nX-Injected: secretVALUE"),
            Rejection::SecretUnusable,
        ),
        (Some("PLANTEDsecretVALUE\u{e9}"), Rejection::SecretUnusable),
        (Some(long.as_str()), Rejection::SecretUnusable),
        (Some(LIVE), Rejection::LiveCredential),
        (
            Some(concat!("rk_", "live_", "PLANTEDsecretVALUE")),
            Rejection::LiveCredential,
        ),
        (
            Some(concat!("SK_", "LIVE_", "PLANTEDsecretVALUE")),
            Rejection::LiveCredential,
        ),
        (Some("prod-PLANTEDsecretVALUE"), Rejection::LiveCredential),
        (
            Some("acme_production_PLANTEDsecretVALUE"),
            Rejection::LiveCredential,
        ),
        // The marker counts wherever it stands in the value.
        (
            Some("acme_api_key_live_PLANTEDsecretVALUE"),
            Rejection::LiveCredential,
        ),
        (
            Some(concat!("sk_", "test_", "PLANTEDsecretVALUE_live")),
            Rejection::LiveCredential,
        ),
        (
            Some(concat!(
                "sk_",
                "test_",
                "PLANTED,sk_",
                "live_",
                "secretVALUE"
            )),
            Rejection::LiveCredential,
        ),
        // A Stripe test key is not sent by a contract for another host.
        (Some(STRIPE_SHAPED), Rejection::CredentialHostMismatch),
        (Some(STRIPE_RESTRICTED), Rejection::CredentialHostMismatch),
        (
            Some(concat!("sk_", "test_")),
            Rejection::CredentialHostMismatch,
        ),
    ];
    let remote = contract(Some(HOST), true, plain_steps(2));
    let lookalike = contract(Some("api.stripe.com.evil.example"), true, plain_steps(2));
    let local = contract(None, true, plain_steps(2));
    for (value, rejection) in cases {
        // Against a local mock and against the confirmed remote host alike,
        // and for a contract that declares no host at all.
        for (bytes, base, allow) in [
            (&remote, Some(LOOPBACK), None),
            (&remote, None, Some(HOST)),
            (&lookalike, Some(LOOPBACK), None),
            (&lookalike, None, Some("api.stripe.com.evil.example")),
            (&local, Some(LOOPBACK), None),
        ] {
            let env = value.map_or_else(Env::unset, Env::holding);
            let mut fake = Fake::remote([]);
            let report = go(bytes, base, allow, &env, &mut fake).await;
            let context = format!("{rejection:?}");
            assert_eq!(report.status, Status::Invalid, "{context}");
            assert_eq!(report.status.exit_code(), 2);
            assert_eq!(report.reason, Some(rejection.reason()), "{context}");
            assert!(report.steps.is_empty());
            assert!(fake.sent.is_empty(), "{context}: nothing may be sent");
            assert_eq!(env.reads(), [ENV_NAME]);
            assert!(report.to_string().contains(rejection.hint()), "{context}");
            if let Some(value) = value.filter(|value| !value.is_empty()) {
                assert_absent(&outputs(&report), value, &context);
            }
        }
    }
    // The longest value that is accepted: 512 bytes.
    assert_eq!(longest.len(), 512);
    let env = Env::holding(&longest);
    let mut fake = Fake::remote([ok(json!({})), ok(json!({}))]);
    let report = go(&remote, None, Some(HOST), &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.sent[0].bearer.as_deref(), Some(longest.as_str()));
    assert_absent(&outputs(&report), &longest, "longest secret");
}

#[tokio::test]
async fn a_stripe_contract_sends_only_stripe_test_keys_even_to_a_mock() {
    let bytes = contract(Some(STRIPE), true, plain_steps(1));
    for value in [
        PLANTED,
        "glpat-PLANTEDsecretVALUE",
        concat!("pk_", "test_PLANTEDsecretVALUE"),
        "PLANTEDsecretVALUE",
        // The prefix is a prefix: the same text further in does not count.
        concat!("x", "sk_", "test_", "PLANTEDsecretVALUE"),
        concat!("SK_", "TEST_", "PLANTEDsecretVALUE"),
    ] {
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(STRIPE))] {
            let env = Env::holding(value);
            let mut fake = Fake::remote([]);
            let report = go(&bytes, base, allow, &env, &mut fake).await;
            assert_eq!(
                report.reason,
                Some(Rejection::NotTestCredential.reason()),
                "{value}"
            );
            assert_eq!(report.status.exit_code(), 2);
            assert!(fake.sent.is_empty());
            assert_absent(&outputs(&report), value, "not a test key");
        }
        // The same value is acceptable for a host with no known key shape.
        let other = contract(Some(HOST), true, plain_steps(1));
        let mut fake = Fake::remote([ok(json!({}))]);
        let report = go(&other, None, Some(HOST), &Env::holding(value), &mut fake).await;
        assert_eq!(report.status, Status::Passed, "{value}");
    }
    for value in [STRIPE_SHAPED, STRIPE_RESTRICTED] {
        // Sent to the confirmed host, and to a mock that stands in for it.
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(STRIPE))] {
            let mut fake = Fake::remote([ok(json!({}))]);
            let report = go(&bytes, base, allow, &Env::holding(value), &mut fake).await;
            assert_eq!(report.status, Status::Passed, "{value}");
            assert_eq!(fake.sent[0].bearer.as_deref(), Some(value));
            assert_absent(&outputs(&report), value, "stripe run");
        }
    }
}

/// One scenario per way a run can end, each with the secret in play and, where
/// a response exists, echoed back by the API.
#[tokio::test(start_paused = true)]
async fn a_planted_secret_never_appears_in_any_report() {
    let echo = json!({"id": PLANTED, "token": PLANTED, PLANTED: "key", "list": [PLANTED]});
    let compare = json!({"assertions": [{"op": "json_equals_capture", "pointer": "/token",
                                         "from": {"step": "first", "pointer": "/list"}}]});
    // The first step fails on the echo.
    let failing = contract(
        Some(HOST),
        true,
        json!([
            get(
                "first",
                "/first",
                json!({"assertions": [
                {"op": "status_is", "expected": 200},
                {"op": "json_equals", "pointer": "/token", "expected": "something-else"},
                {"op": "json_exists", "pointer": "/missing"}]})
            ),
            get("second", "/second", compare.clone()),
        ]),
    );
    // The echo is captured and compared, and a list of echoes is read.
    let comparing = contract(
        Some(HOST),
        true,
        json!([
            get("first", "/first", json!({})),
            get("second", "/second", compare),
            get(
                "pages",
                "/pages",
                json!({
                "paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "cursor",
                             "max_pages": 2},
                "assertions": [{"op": "json_items_unique", "pointer": "/list", "key": ""}]})
            ),
        ]),
    );
    // The echo would become a path segment and a query value of the next request.
    let placing = contract(
        Some(HOST),
        true,
        json!([
            get("first", "/first", json!({})),
            get(
                "second",
                "/second/{id}",
                json!({
                "path_params": [{"name": "id", "from": {"step": "first", "pointer": "/id"}}],
                "query": [{"name": "token", "from": {"step": "first", "pointer": "/token"}}]})
            ),
        ]),
    );
    // The echo would become the cursor of the second page.
    let paging = contract(
        Some(HOST),
        true,
        json!([get(
            "pages",
            "/pages",
            json!({
            "paginate": {"cursor": {"pointer": "/token"}, "cursor_param": "cursor",
                         "max_pages": 3},
            "assertions": [{"op": "json_items_unique", "pointer": "/list", "key": ""}]})
        )]),
    );
    let refused = Some("request would carry the secret outside the Authorization header");
    let same = || ok(json!({"token": [PLANTED]}));
    let first_page = || ok(json!({"list": [PLANTED], "next": "p2"}));
    let failures = [
        Failure::Connection,
        Failure::Timeout,
        Failure::Deadline,
        Failure::BodyLimit,
        Failure::Protocol,
        Failure::Cancelled,
        Failure::CaptureUnusable,
        Failure::Cursor,
        Failure::PageLimit,
        Failure::SecretInRequest,
    ];
    let mut scenarios: Vec<Scenario<'_>> = vec![
        (
            "assertions fail on an echoed secret".into(),
            &failing,
            vec![ok(echo.clone())],
            Status::AssertionFailed,
            None,
            1,
        ),
        (
            "the body is the secret".into(),
            &failing,
            vec![raw(PLANTED.as_bytes())],
            Status::AssertionFailed,
            None,
            1,
        ),
        (
            "oversized echo".into(),
            &failing,
            vec![raw(PLANTED.repeat(8000).as_bytes())],
            Status::ExecutionError,
            Some("response exceeds 256 KiB"),
            1,
        ),
        (
            "captured secret mismatch".into(),
            &comparing,
            vec![ok(echo.clone()), ok(echo.clone())],
            Status::AssertionFailed,
            None,
            2,
        ),
        (
            "captured secret match, the same echo on two pages".into(),
            &comparing,
            vec![
                ok(echo.clone()),
                same(),
                first_page(),
                ok(json!({"list": [PLANTED]})),
            ],
            Status::AssertionFailed,
            None,
            4,
        ),
        (
            "captured secret match, page limit".into(),
            &comparing,
            vec![
                ok(echo.clone()),
                same(),
                first_page(),
                ok(json!({"list": ["other"], "next": "p3"})),
            ],
            Status::ExecutionError,
            Some("page limit exceeded"),
            4,
        ),
        // An echo never travels on: the request that would carry it in its
        // path, its query or as a cursor is not sent.
        (
            "echo into the next request".into(),
            &placing,
            vec![ok(echo.clone())],
            Status::ExecutionError,
            refused,
            1,
        ),
        (
            "echo as the cursor".into(),
            &paging,
            vec![ok(echo.clone())],
            Status::ExecutionError,
            refused,
            1,
        ),
        (
            "echo as the cursor, after a duplicate".into(),
            &paging,
            vec![ok(json!({"token": PLANTED, "list": [PLANTED, PLANTED]}))],
            Status::AssertionFailed,
            None,
            1,
        ),
    ];
    for failure in failures {
        let reason = Some(failure.message());
        scenarios.push((
            format!("{failure:?} on the first request"),
            &failing,
            vec![Err(failure)],
            Status::ExecutionError,
            reason,
            1,
        ));
        scenarios.push((
            format!("{failure:?} after an echo"),
            &comparing,
            vec![ok(echo.clone()), Err(failure)],
            Status::ExecutionError,
            reason,
            2,
        ));
        scenarios.push((
            format!("{failure:?} after a page of echoes"),
            &comparing,
            vec![ok(echo.clone()), same(), first_page(), Err(failure)],
            Status::ExecutionError,
            reason,
            4,
        ));
    }
    for (context, bytes, replies, status, reason, requests) in scenarios {
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(HOST))] {
            let env = Env::holding(PLANTED);
            let mut fake = Fake::remote(replies.iter().map(clone));
            let report = go(bytes, base, allow, &env, &mut fake).await;
            assert_eq!(
                (report.status, report.reason),
                (status, reason),
                "{context}: {report}"
            );
            assert_eq!(fake.sent.len(), requests, "{context}");
            for sent in &fake.sent {
                assert_eq!(sent.bearer.as_deref(), Some(PLANTED));
                // The credential is a field of its own and is nowhere else.
                let rest = format!("{:?}", (&sent.target, &sent.headers, &sent.body));
                assert_absent(&rest, PLANTED, &context);
            }
            assert_clean(&report, &context);
        }
    }

    // Cancelled while a request that carries the secret is in flight.
    let env = Env::holding(PLANTED);
    let mut slow = Fake::remote([ok(echo.clone())]);
    slow.delay = Duration::from_secs(2);
    let cancel = tokio::time::sleep(Duration::from_secs(1));
    let report = go_until(&failing, None, Some(HOST), &env, &mut slow, cancel).await;
    assert_eq!(report.reason, Some("run cancelled"));
    assert_clean(&report, "cancelled");
    // Timed out.
    let mut slow = Fake::remote([ok(echo)]);
    slow.delay = Duration::from_secs(6);
    let report = go(&failing, None, Some(HOST), &env, &mut slow).await;
    assert_eq!(report.reason, Some("request timed out"));
    assert_clean(&report, "timed out");
}

// ---------------------------------------------------------------------------
// Destinations
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_run_is_rejected_before_any_request_and_before_the_secret_is_read() {
    let local = contract(None, true, plain_steps(1));
    let remote = contract(Some(HOST), true, plain_steps(1));
    let invalid = b"{\"version\": 2}".to_vec();
    let over_budget = contract(
        None,
        true,
        json!([
            get(
                "a",
                "/a",
                json!({"paginate": {"cursor": {"pointer": "/n"}, "cursor_param": "c", "max_pages": 20}})
            ),
            get(
                "b",
                "/b",
                json!({"paginate": {"cursor": {"pointer": "/n"}, "cursor_param": "c", "max_pages": 20}})
            ),
            get(
                "c",
                "/c",
                json!({"paginate": {"cursor": {"pointer": "/n"}, "cursor_param": "c", "max_pages": 11}})
            ),
        ]),
    );
    // (contract, --base-url, --allow-host, transport can go remote, rejection)
    let mut cases: Vec<RejectedRun<'_>> = vec![
        // The default is loopback-only: a remote contract needs confirmation.
        (&remote, None, None, true, Rejection::HostNotConfirmed),
        (
            &remote,
            None,
            Some("api.fixture.example"),
            true,
            Rejection::HostNotConfirmed,
        ),
        (
            &remote,
            None,
            Some("fixture.test"),
            true,
            Rejection::HostNotConfirmed,
        ),
        (
            &remote,
            None,
            Some("evil.api.fixture.test"),
            true,
            Rejection::HostNotConfirmed,
        ),
        (
            &remote,
            None,
            Some("api.fixture.test.evil.example"),
            true,
            Rejection::HostNotConfirmed,
        ),
        // Confirmed, but the transport cannot make verified HTTPS requests.
        (
            &remote,
            None,
            Some(HOST),
            false,
            Rejection::RemoteUnavailable,
        ),
        // A mock and the real host are never combined.
        (
            &remote,
            Some(LOOPBACK),
            Some(HOST),
            true,
            Rejection::Destination,
        ),
        // --allow-host never applies to a contract that declares no host.
        (&local, None, Some(HOST), true, Rejection::HostNotDeclared),
        (
            &local,
            Some(LOOPBACK),
            Some(HOST),
            true,
            Rejection::HostNotDeclared,
        ),
        (
            V1_EXAMPLE,
            Some(LOOPBACK),
            Some(HOST),
            true,
            Rejection::HostNotDeclared,
        ),
        // A contract that sends a secret to a loopback origin names no
        // origin itself, so the run must: there is no default to fall back on.
        (&local, None, None, true, Rejection::OriginNotConfirmed),
        (&local, None, None, false, Rejection::OriginNotConfirmed),
        // --base-url is a literal loopback origin, for every contract.
        (
            &remote,
            Some("http://localhost:8089"),
            None,
            true,
            Rejection::Origin,
        ),
        (
            &remote,
            Some("https://api.fixture.test"),
            None,
            true,
            Rejection::Origin,
        ),
        (
            &remote,
            Some("http://api.fixture.test:80"),
            None,
            true,
            Rejection::Origin,
        ),
        (
            &local,
            Some("http://192.168.0.1:8089"),
            None,
            true,
            Rejection::Origin,
        ),
        // The contract is checked before everything else.
        (&invalid, None, Some(HOST), true, Rejection::Contract),
        (
            &invalid,
            Some("http://localhost:1"),
            Some("Not A Host"),
            true,
            Rejection::Contract,
        ),
        (
            &over_budget,
            Some(LOOPBACK),
            None,
            true,
            Rejection::Contract,
        ),
    ];
    let bad_hosts = [
        "API.fixture.test",
        "https://api.fixture.test",
        "api.fixture.test:443",
        "api.fixture.test/",
        "api.fixture.test/v1",
        "api.fixture.test.",
        "user@api.fixture.test",
        "*.fixture.test",
        "api_internal.fixture.test",
        "127.0.0.1",
        "[::1]",
        "localhost",
        "2130706433",
        " api.fixture.test",
        "api.fixture.test ",
        "",
    ];
    for bad in bad_hosts {
        // The value is checked before it is compared with anything.
        cases.push((&remote, None, Some(bad), true, Rejection::AllowHost));
        cases.push((
            &remote,
            Some(LOOPBACK),
            Some(bad),
            true,
            Rejection::AllowHost,
        ));
        cases.push((
            &local,
            Some(LOOPBACK),
            Some(bad),
            true,
            Rejection::AllowHost,
        ));
        cases.push((&local, None, Some(bad), true, Rejection::AllowHost));
    }
    for (bytes, base, allow, ready, rejection) in cases {
        let context = format!("{rejection:?} for base {base:?} and host {allow:?}");
        let env = Env::holding(PLANTED);
        let mut fake = Fake::replying([]);
        fake.remote = ready;
        let report = go(bytes, base, allow, &env, &mut fake).await;
        assert_eq!(report.status, Status::Invalid, "{context}");
        assert_eq!(report.status.exit_code(), 2, "{context}");
        assert_eq!(report.reason, Some(rejection.reason()), "{context}");
        assert!(report.steps.is_empty(), "{context}");
        assert!(report.contract_id.is_none(), "{context}");
        assert!(report.contract_sha256.is_some(), "{context}");
        assert_eq!(
            (report.environment, report.host.as_deref()),
            ("local-demo", None)
        );
        assert!(
            fake.sent.is_empty() && fake.v1_calls == 0,
            "{context}: nothing may be sent"
        );
        assert!(
            env.reads().is_empty(),
            "{context}: the secret must not be read"
        );
        let text = report.to_string();
        assert!(
            text.contains(&format!("run: invalid ({})", rejection.reason())),
            "{text}"
        );
        assert!(
            text.contains(&format!("  hint: {}", rejection.hint())),
            "{text}"
        );
        // A rejection never repeats the host or origin it refused.
        for given in allow
            .iter()
            .chain(base.iter())
            .filter(|given| given.len() > 3)
        {
            assert!(!outputs(&report).contains(given), "{context}");
        }
    }
}

#[tokio::test]
async fn every_rejection_has_its_own_fixed_reason_and_hint() {
    let mut reasons: Vec<&str> = Rejection::ALL
        .iter()
        .map(|rejection| rejection.reason())
        .collect();
    let mut hints: Vec<&str> = Rejection::ALL
        .iter()
        .map(|rejection| rejection.hint())
        .collect();
    reasons.sort_unstable();
    reasons.dedup();
    hints.sort_unstable();
    hints.dedup();
    assert_eq!((reasons.len(), hints.len()), (18, 18));
    // Every reason and hint, word for word. The first three are v0.1's.
    let expected = [
        (
            Rejection::Unreadable,
            "contract file unreadable",
            "check that the contract path names a readable local file",
        ),
        (
            Rejection::Contract,
            "invalid contract",
            "run `briven validate <file>` to list the issues",
        ),
        (
            Rejection::Origin,
            "forbidden origin",
            "--base-url accepts only http://127.0.0.1:<port> or http://[::1]:<port>",
        ),
        (
            Rejection::AllowHost,
            "invalid allowed host",
            "--allow-host takes a lowercase DNS name such as api.example.com, with no scheme, \
             port or path",
        ),
        (
            Rejection::HostNotConfirmed,
            "remote host not confirmed",
            "the contract targets a remote host; pass --allow-host with the host listed in its \
             allow_hosts, or --base-url with a loopback origin to use a local mock",
        ),
        (
            Rejection::HostNotDeclared,
            "contract declares no remote host",
            "--allow-host applies only to a contract whose target is `remote`",
        ),
        (
            Rejection::Destination,
            "conflicting destination options",
            "pass --allow-host to reach the remote host or --base-url to use a local mock, \
             not both",
        ),
        (
            Rejection::OriginNotConfirmed,
            "loopback origin not confirmed",
            "the contract sends a bearer token; pass --base-url with the loopback origin that \
             should receive it",
        ),
        (
            Rejection::RemoteUnavailable,
            "remote transport unavailable",
            "this build cannot make HTTPS requests; rebuild with `--features https`, or pass \
             --base-url with a loopback origin to use a local mock",
        ),
        (
            Rejection::AllowEnv,
            "invalid allowed environment variable",
            "--allow-env takes an environment variable name: an uppercase letter, then up to \
             63 uppercase letters, digits or underscores",
        ),
        (
            Rejection::SecretNotConfirmed,
            "secret environment variable not confirmed",
            "the contract reads a bearer token from an environment variable; `briven validate \
             <file>` shows its name, and --allow-env <NAME> confirms it",
        ),
        (
            Rejection::SecretMissing,
            "secret environment variable not set",
            "set the environment variable named by auth.token.env in the contract",
        ),
        (
            Rejection::SecretUnusable,
            "secret value unusable",
            "the credential must be 1 to 512 visible ASCII characters with no spaces",
        ),
        (
            Rejection::LiveCredential,
            "live credential refused",
            "the credential is marked live or production, which Briven refuses for every host; \
             use a test-mode credential, such as a Stripe key that starts with sk_test_",
        ),
        (
            Rejection::NotTestCredential,
            "credential is not a test-mode key for this host",
            "a contract for api.stripe.com needs a Stripe test-mode secret key, which starts \
             with sk_test_ or rk_test_",
        ),
        (
            Rejection::CredentialHostMismatch,
            "credential is a test-mode key for another host",
            "a key that starts with sk_test_ or rk_test_ is sent only by a contract whose \
             allow_hosts names api.stripe.com",
        ),
        (
            Rejection::NotHostToken,
            "credential is not a token for this host",
            "a contract for api.github.com needs a GitHub token, which starts with \
             github_pat_, ghp_, gho_, ghu_, ghs_ or ghr_",
        ),
        (
            Rejection::TokenHostMismatch,
            "credential is a token for another host",
            "a value that holds a GitHub token (github_pat_, ghp_, gho_, ghu_, ghs_ or \
             ghr_) is sent only by a contract whose allow_hosts names api.github.com",
        ),
    ];
    assert_eq!(Rejection::ALL.len(), expected.len());
    for (rejection, reason, hint) in expected {
        assert!(Rejection::ALL.contains(&rejection), "{rejection:?}");
        assert_eq!(rejection.reason(), reason);
        assert_eq!(rejection.hint(), hint);
    }
}

#[tokio::test]
async fn a_confirmed_remote_run_goes_to_the_declared_host_and_reports_it() {
    let bytes = contract(Some(HOST), true, plain_steps(2));
    let env = Env::holding(PLANTED);
    let mut fake = Fake::remote([ok(json!({})), ok(json!({}))]);
    let report = go(&bytes, None, Some(HOST), &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    let host = Destination::Remote(Host::parse(HOST).unwrap());
    assert!(fake.sent.iter().all(|sent| sent.destination == host));
    assert_eq!(fake.sent.len(), 2);
    assert_eq!(report.environment, "remote");
    assert_eq!(report.host.as_deref(), Some(HOST));
    let text = report.to_string();
    assert_eq!(text.lines().next(), Some("remote host: api.fixture.test"));
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["environment"], "remote");
    assert_eq!(json["host"], HOST);
    assert_clean(&report, "remote run");
}

#[tokio::test]
async fn a_contract_without_a_secret_still_runs_against_the_default_origin() {
    // v0.1 behavior, kept for every contract that sends no secret.
    for bytes in [contract(None, false, plain_steps(1)), V1_EXAMPLE.to_vec()] {
        let mut fake = Fake::replying([ok(json!({}))]);
        let report = go(&bytes, None, None, &Env::unset(), &mut fake).await;
        assert_ne!(report.status, Status::Invalid, "{report}");
        assert_eq!(fake.sent.len() + fake.v1_calls, 1);
        for sent in &fake.sent {
            assert_eq!(sent.destination, loopback(), "http://127.0.0.1:8089");
        }
    }
    // With a secret, the same contract needs its origin named, and gets it.
    let bytes = contract(None, true, plain_steps(1));
    let env = Env::holding(PLANTED);
    let mut fake = Fake::replying([]);
    let report = go(&bytes, None, None, &env, &mut fake).await;
    assert_eq!(report.reason, Some("loopback origin not confirmed"));
    assert_eq!(report.status.exit_code(), 2);
    assert!(fake.sent.is_empty() && env.reads().is_empty());
    let mut fake = Fake::replying([ok(json!({}))]);
    let report = go(&bytes, Some(LOOPBACK), None, &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(fake.sent[0].destination, loopback());
}

#[tokio::test]
async fn base_url_points_a_remote_contract_at_a_loopback_mock() {
    let bytes = contract(Some(HOST), true, plain_steps(1));
    let env = Env::holding(PLANTED);
    // The transport could go remote; without --allow-host it is never asked to.
    let mut fake = Fake::remote([ok(json!({}))]);
    let report = go(&bytes, Some("http://[::1]:9090"), None, &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    let origin = Origin::parse("http://[::1]:9090").unwrap();
    assert_eq!(fake.sent[0].destination, Destination::Loopback(origin));
    assert_eq!(
        (report.environment, report.host.as_deref()),
        ("local-demo", None)
    );
    let json = serde_json::to_value(&report).unwrap();
    assert!(json.get("host").is_none());
    assert!(!report.to_string().contains("remote host"));

    // `run`, the v0.1 entry point, is the same loopback run, but it confirms
    // no variable: a contract with `auth` is refused, and nothing is sent.
    let mut fake = Fake::replying([]);
    let report = run(&bytes, LOOPBACK, &mut fake, pending()).await;
    assert_eq!(report.reason, Some(Rejection::SecretNotConfirmed.reason()));
    assert!(fake.sent.is_empty());
}

#[tokio::test]
async fn a_transport_written_for_v1_fails_closed_on_v2_contracts() {
    // Loopback: the v2 request is refused by the default `send_request`, and
    // the v1 `send` is never used in its place.
    let bytes = contract(None, true, plain_steps(2));
    let env = Env::holding(PLANTED);
    let mut old = V1Only::default();
    let report = go(&bytes, Some(LOOPBACK), None, &env, &mut old).await;
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("HTTP exchange failed"));
    assert_eq!(old.calls, 0);
    assert_eq!(report.steps[1].status, Status::Skipped);
    assert_clean(&report, "v1 transport");

    // Remote: rejected outright, with the secret unread.
    let bytes = contract(Some(HOST), true, plain_steps(1));
    let env = Env::holding(PLANTED);
    let report = go(&bytes, None, Some(HOST), &env, &mut old).await;
    assert_eq!(report.reason, Some(Rejection::RemoteUnavailable.reason()));
    assert_eq!(old.calls, 0);
    assert!(env.reads().is_empty());
}

#[tokio::test]
async fn v1_contracts_run_and_report_exactly_as_before() {
    let invoice = || Response {
        status: 200,
        bytes: br#"{"amount_minor":1000,"currency":"usd","id":"demo"}"#.to_vec(),
    };
    let mut old = V1Only {
        calls: 0,
        replies: [invoice(), invoice()].into(),
    };
    let env = Env::holding(PLANTED);
    let report = go(V1_EXAMPLE, None, None, &env, &mut old).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(old.calls, 2);
    assert!(env.reads().is_empty());
    let json = serde_json::to_value(&report).unwrap();
    let keys =
        |value: &Value| -> Vec<String> { value.as_object().unwrap().keys().cloned().collect() };
    let mut top = keys(&json);
    top.sort_unstable();
    let expected = [
        "contract_id",
        "contract_sha256",
        "duration_ms",
        "environment",
        "reason",
        "run_id",
        "runner_version",
        "schema_version",
        "started_at",
        "status",
        "steps",
    ];
    assert_eq!(top, expected, "no v2 field in a v1 result");
    let mut step = keys(&json["steps"][0]);
    step.sort_unstable();
    assert_eq!(
        step,
        ["assertions", "duration_ms", "id", "reason", "status"]
    );
    assert_eq!(json["environment"], "local-demo");
    assert_eq!(report.to_string().lines().count(), 3);
}

// ---------------------------------------------------------------------------
// Pagination
// ---------------------------------------------------------------------------

fn list_step(paginate: Value, assertions: Value) -> Value {
    get(
        "list",
        "/items",
        json!({"query": [{"name": "limit", "value": "2"}],
        "paginate": paginate, "assertions": assertions}),
    )
}

fn pointer_cursor(max_pages: u64) -> Value {
    json!({"cursor": {"pointer": "/next"}, "cursor_param": "cursor", "max_pages": max_pages})
}

fn last_item_cursor(max_pages: u64) -> Value {
    json!({"cursor": {"last_item": {"items": "/data", "key": "/id"}},
        "cursor_param": "starting_after", "has_more": "/has_more", "max_pages": max_pages})
}

fn unique(pointer: &str, count: u64) -> Value {
    json!([{"op": "status_is", "expected": 200},
           {"op": "json_items_unique", "pointer": pointer, "key": "/id", "expected_count": count}])
}

fn status_only() -> Value {
    json!([{"op": "status_is", "expected": 200}])
}

async fn paged(steps: Value, replies: Vec<Result<Response, Failure>>) -> (Report, Fake) {
    let bytes = contract(None, false, steps);
    let mut fake = Fake::replying(replies);
    let report = go(&bytes, Some(LOOPBACK), None, &Env::unset(), &mut fake).await;
    (report, fake)
}

#[tokio::test]
async fn a_paginated_step_follows_the_cursor_to_the_end_of_the_list() {
    let steps = json!([
        list_step(pointer_cursor(4), unique("/items", 5)),
        get("after", "/after", json!({}))
    ]);
    let replies = vec![
        ok(json!({"items": [{"id": "a"}, {"id": "b"}], "next": "p 2/\u{e9}&x=y"})),
        ok(json!({"items": [{"id": "c"}, {"id": "d"}], "next": 3})),
        ok(json!({"items": [{"id": "e"}], "next": null})),
        ok(json!({})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    // The cursor is one encoded query value, and only the latest one is sent.
    let expected = [
        "/items?limit=2",
        "/items?limit=2&cursor=p%202%2F%C3%A9%26x%3Dy",
        "/items?limit=2&cursor=3",
        "/after",
    ];
    assert_eq!(fake.targets(), expected);
    assert_eq!(report.steps[0].pages, Some(3));
    assert_eq!(report.steps[1].pages, None);
    assert_eq!(
        report.to_string().lines().next(),
        Some("list: passed (3 pages)")
    );
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["steps"][0]["pages"], 3);
    assert!(json["steps"][1].get("pages").is_none());
}

#[tokio::test]
async fn the_last_item_of_a_page_can_be_the_cursor() {
    let steps = json!([list_step(last_item_cursor(5), unique("/data", 3))]);
    let replies = vec![
        ok(json!({"data": [{"id": "ii_3"}, {"id": "ii_2"}], "has_more": true})),
        ok(json!({"data": [{"id": "ii_1"}], "has_more": false})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(
        fake.targets(),
        ["/items?limit=2", "/items?limit=2&starting_after=ii_2"]
    );
    assert_eq!(report.steps[0].pages, Some(2));

    // `has_more: false` ends the list on the first page.
    let steps = json!([list_step(last_item_cursor(5), unique("/data", 2))]);
    let replies = vec![ok(
        json!({"data": [{"id": "a"}, {"id": "b"}], "has_more": false}),
    )];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(fake.sent.len(), 1);
    assert_eq!(report.steps[0].pages, Some(1));
    assert_eq!(
        report.to_string().lines().next(),
        Some("list: passed (1 page)")
    );

    // Without `has_more`, an empty page ends the list.
    let cursor = json!({"cursor": {"last_item": {"items": "/data", "key": "/id"}},
        "cursor_param": "after", "max_pages": 5});
    let steps = json!([list_step(cursor, unique("/data", 2))]);
    let replies = vec![
        ok(json!({"data": [{"id": "a"}, {"id": "b"}]})),
        ok(json!({"data": []})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.targets(), ["/items?limit=2", "/items?limit=2&after=b"]);
}

#[tokio::test]
async fn the_page_cap_is_hard_and_an_unfinished_list_never_passes() {
    let page = |n: u32| ok(json!({"items": [{"id": n}], "next": format!("p{n}")}));
    let steps = json!([
        list_step(pointer_cursor(3), status_only()),
        get("after", "/after", json!({}))
    ]);
    let (report, fake) = paged(steps, vec![page(1), page(2), page(3), page(4)]).await;
    assert_eq!(fake.sent.len(), 3, "never more than max_pages requests");
    assert_eq!(fake.replies.len(), 1);
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.status.exit_code(), 3);
    assert_eq!(report.reason, Some("page limit exceeded"));
    assert_eq!(report.steps[0].pages, Some(3));
    assert!(
        report.steps[0].assertions.is_empty(),
        "no check is shown as passed"
    );
    assert_eq!(report.steps[1].status, Status::Skipped);

    // A list that ends on the last allowed page is complete.
    let last = ok(json!({"items": [{"id": 3}]}));
    let steps = json!([list_step(pointer_cursor(3), unique("/items", 3))]);
    let (report, fake) = paged(steps, vec![page(1), page(2), last]).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.sent.len(), 3);
}

#[tokio::test]
async fn a_failed_assertion_is_reported_before_an_unfinished_list() {
    // Page 2 repeats an item and the cap is reached: the duplicate is the result.
    let steps = json!([list_step(pointer_cursor(2), unique("/items", 4))]);
    let replies = vec![
        ok(json!({"items": [{"id": "a"}, {"id": "b"}], "next": "p2"})),
        ok(json!({"items": [{"id": "b"}, {"id": "c"}], "next": "p3"})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(fake.sent.len(), 2);
    assert_eq!(report.status, Status::AssertionFailed);
    assert_eq!(report.status.exit_code(), 1);
    assert_eq!(report.reason, None);
    // Only the failure is listed. `status_is` held on both pages that were
    // read, but the list was not read to its end, so it is not shown as passed.
    let [check] = report.steps[0].assertions.as_slice() else {
        panic!("one check, got {}", report.steps[0].assertions.len());
    };
    assert_eq!(
        (check.operator, check.outcome),
        ("json_items_unique", "failed")
    );
    assert_eq!(check.reason, Some("an item appears more than once"));
    assert_eq!(report.steps[0].pages, Some(2));
    let json = serde_json::to_value(&report).unwrap();
    assert!(!json.to_string().contains("\"passed\""), "{json}");

    // Every page must satisfy the other assertions: a failing second page fails the step.
    let steps = json!([list_step(pointer_cursor(4), unique("/items", 2))]);
    let replies = vec![
        ok(json!({"items": [{"id": "a"}, {"id": "b"}], "next": "p2"})),
        reply(500, json!({"error": "broken"})),
    ];
    let (report, _) = paged(steps, replies).await;
    assert_eq!(report.status, Status::AssertionFailed);
    let outcomes: Vec<&str> = report.steps[0]
        .assertions
        .iter()
        .map(|check| check.outcome)
        .collect();
    assert_eq!(outcomes, ["failed", "failed"]);
    assert_eq!(
        report.steps[0].assertions[0].reason,
        Some("response status differs from the expected status")
    );
}

/// Items that may be on the pages not read are not reported as missing.
#[tokio::test]
async fn an_unfinished_list_is_never_reported_as_a_list_with_items_missing() {
    let two = || ok(json!({"items": [{"id": "a"}, {"id": "b"}], "next": "p2"}));
    let more = || ok(json!({"items": [{"id": "c"}, {"id": "d"}], "next": "p3"}));
    // Five items are expected, four were read when the cap was reached.
    let steps = json!([list_step(pointer_cursor(2), unique("/items", 5))]);
    let (report, fake) = paged(steps, vec![two(), more()]).await;
    assert_eq!(fake.sent.len(), 2);
    assert_eq!(
        (report.status, report.reason),
        (Status::ExecutionError, Some("page limit exceeded")),
        "{report}"
    );
    assert_eq!(report.status.exit_code(), 3);
    assert!(report.steps[0].assertions.is_empty());
    assert_eq!(report.steps[0].pages, Some(2));

    // The same when the next page cannot be found.
    let steps = json!([list_step(pointer_cursor(4), unique("/items", 5))]);
    let lost = ok(json!({"items": [{"id": "c"}], "next": {"page": 3}}));
    let (report, _) = paged(steps, vec![two(), lost]).await;
    assert_eq!(
        (report.status, report.reason),
        (
            Status::ExecutionError,
            Some("pagination cursor unavailable")
        ),
        "{report}"
    );
    assert!(report.steps[0].assertions.is_empty());

    // More items than expected is a fact that no later page can undo.
    let steps = json!([list_step(pointer_cursor(2), unique("/items", 3))]);
    let (report, _) = paged(steps, vec![two(), more()]).await;
    assert_eq!(report.status, Status::AssertionFailed, "{report}");
    assert_eq!(report.status.exit_code(), 1);
    let [check] = report.steps[0].assertions.as_slice() else {
        panic!("one check");
    };
    assert_eq!(check.operator, "json_items_unique");
    assert_eq!(
        check.reason,
        Some("item count differs from the expected count")
    );

    // A whole list with an item missing is a failed assertion, as before.
    let steps = json!([list_step(pointer_cursor(4), unique("/items", 5))]);
    let last = ok(json!({"items": [{"id": "c"}, {"id": "d"}]}));
    let (report, _) = paged(steps, vec![two(), last]).await;
    assert_eq!(report.status, Status::AssertionFailed, "{report}");
    let outcomes: Vec<&str> = report.steps[0]
        .assertions
        .iter()
        .map(|check| check.outcome)
        .collect();
    assert_eq!(outcomes, ["passed", "failed"]);
}

/// A page that cannot be fetched does not discard the pages already read.
#[tokio::test]
async fn a_later_page_that_fails_leaves_the_earlier_pages_evaluated() {
    let first = || ok(json!({"items": [{"id": "a"}, {"id": "b"}], "next": "p2"}));
    let oversized = || raw(&vec![b'x'; MAX_RESPONSE_BYTES + 1]);
    let failures = [
        (Err(Failure::Connection), "connection failed"),
        (Err(Failure::Timeout), "request timed out"),
        (Err(Failure::Protocol), "HTTP exchange failed"),
        (Err(Failure::BodyLimit), "response exceeds 256 KiB"),
        (oversized(), "response exceeds 256 KiB"),
    ];
    for (failure, reason) in failures {
        // Nothing failed on the first page, and four items were expected: the
        // run could not finish, which is not a finding about the API.
        let steps = json!([
            list_step(pointer_cursor(4), unique("/items", 4)),
            get("after", "/after", json!({}))
        ]);
        let (report, fake) = paged(steps, vec![first(), failure]).await;
        assert_eq!(fake.sent.len(), 2, "{reason}");
        assert_eq!(
            (report.status, report.reason),
            (Status::ExecutionError, Some(reason)),
            "{report}"
        );
        assert_eq!(report.status.exit_code(), 3);
        let step = &report.steps[0];
        assert_eq!(
            (step.status, step.reason),
            (Status::ExecutionError, Some(reason))
        );
        assert_eq!(step.pages, Some(1), "{reason}: one page was read");
        assert!(
            step.assertions.is_empty(),
            "{reason}: nothing is shown as passed"
        );
        assert_eq!(report.steps[1].status, Status::Skipped);
        assert_eq!(
            report.to_string().lines().next(),
            Some("list: execution_error (1 page)")
        );
    }

    // A failure the first page already holds is the result (exit 1): a
    // repeated item, a wrong status, or more items than expected.
    let repeated = || ok(json!({"items": [{"id": "a"}, {"id": "a"}], "next": "p2"}));
    let refused = || reply(500, json!({"items": [{"id": "a"}], "next": "p2"}));
    type Found = (Result<Response, Failure>, u64, &'static str, &'static str);
    let cases: [Found; 3] = [
        (
            repeated(),
            4,
            "json_items_unique",
            "an item appears more than once",
        ),
        (
            refused(),
            4,
            "status_is",
            "response status differs from the expected status",
        ),
        (
            first(),
            1,
            "json_items_unique",
            "item count differs from the expected count",
        ),
    ];
    for (page, count, operator, reason) in cases {
        for failure in [Failure::Timeout, Failure::Connection, Failure::Deadline] {
            let steps = json!([list_step(pointer_cursor(4), unique("/items", count))]);
            let (report, fake) = paged(steps, vec![clone(&page), Err(failure)]).await;
            assert_eq!(fake.sent.len(), 2);
            assert_eq!(
                (report.status, report.reason),
                (Status::AssertionFailed, None),
                "{report}"
            );
            assert_eq!(report.status.exit_code(), 1);
            let [check] = report.steps[0].assertions.as_slice() else {
                panic!("{reason}: one check");
            };
            assert_eq!((check.operator, check.outcome), (operator, "failed"));
            assert_eq!(check.reason, Some(reason));
            assert_eq!(report.steps[0].pages, Some(1));
        }
    }

    // When the first request fails there is no page and no page count.
    let steps = json!([list_step(pointer_cursor(4), unique("/items", 4))]);
    let (report, fake) = paged(steps, vec![Err(Failure::Timeout)]).await;
    assert_eq!(fake.sent.len(), 1);
    assert_eq!(report.reason, Some("request timed out"));
    assert_eq!(report.steps[0].pages, None);
    let json = serde_json::to_value(&report).unwrap();
    assert!(json["steps"][0].get("pages").is_none());
}

#[tokio::test]
async fn a_last_item_without_its_key_never_ends_a_list_quietly() {
    // No `has_more`: the list ends at an empty page, and only there.
    let cursor = || {
        json!({"cursor": {"last_item": {"items": "/data", "key": "/id"}},
               "cursor_param": "after", "max_pages": 5})
    };
    for last in [json!({"name": "b"}), json!({"id": null}), json!({"id": ""})] {
        let steps = json!([
            list_step(cursor(), status_only()),
            get("after", "/after", json!({}))
        ]);
        let page = ok(json!({"data": [{"id": "a"}, last]}));
        let (report, fake) = paged(steps, vec![page]).await;
        assert_eq!(fake.sent.len(), 1, "{report}");
        assert_eq!(report.status, Status::ExecutionError, "{report}");
        assert_eq!(report.reason, Some("pagination cursor unavailable"));
        assert_eq!(report.steps[0].pages, Some(1));
        assert!(report.steps[0].assertions.is_empty());
        assert_eq!(report.steps[1].status, Status::Skipped);
    }
    // When an assertion reads the same key, the item without it is a failed
    // assertion, and a failed assertion is reported first.
    let steps = json!([list_step(cursor(), unique("/data", 2))]);
    let page = ok(json!({"data": [{"id": "a"}, {"name": "b"}]}));
    let (report, _) = paged(steps, vec![page]).await;
    assert_eq!(report.status, Status::AssertionFailed, "{report}");
    let [check] = report.steps[0].assertions.as_slice() else {
        panic!("one check");
    };
    assert_eq!(
        check.reason,
        Some("an item has no value at the key pointer")
    );

    // An empty page still ends the list.
    let steps = json!([list_step(cursor(), unique("/data", 2))]);
    let pages = vec![
        ok(json!({"data": [{"id": "a"}, {"id": "b"}]})),
        ok(json!({"data": []})),
    ];
    let (report, fake) = paged(steps, pages).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.sent.len(), 2);

    // `has_more: false` ends the list whatever the last item holds.
    let steps = json!([list_step(last_item_cursor(5), status_only())]);
    let page = ok(json!({"data": [{"id": "a"}, {"name": "b"}], "has_more": false}));
    let (report, fake) = paged(steps, vec![page]).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.sent.len(), 1);
}

#[tokio::test]
async fn a_page_that_does_not_say_how_to_continue_is_an_execution_error() {
    let long = "c".repeat(1025);
    let by_pointer = [
        raw(b"not JSON"),
        raw(b""),
        ok(json!({"next": {"cursor": "x"}})),
        ok(json!({"next": ["x"]})),
        ok(json!({"next": true})),
        ok(json!({"next": 1.5})),
        ok(json!({"next": long})),
    ];
    for page in by_pointer {
        let steps = json!([
            list_step(pointer_cursor(4), status_only()),
            get("after", "/after", json!({}))
        ]);
        let (report, fake) = paged(steps, vec![page]).await;
        assert_eq!(fake.sent.len(), 1);
        assert_eq!(report.status, Status::ExecutionError, "{report}");
        assert_eq!(report.reason, Some("pagination cursor unavailable"));
        assert_eq!(report.steps[0].pages, Some(1));
        assert!(report.steps[0].assertions.is_empty());
        assert_eq!(report.steps[1].status, Status::Skipped);
    }
    let by_last_item = [
        ok(json!({"data": [{"id": "a"}], "has_more": "yes"})),
        ok(json!({"data": [{"id": "a"}], "has_more": 1})),
        ok(json!({"data": [{"id": "a"}]})),
        ok(json!({"data": [], "has_more": true})),
        ok(json!({"data": {"id": "a"}, "has_more": true})),
        ok(json!({"has_more": true})),
        ok(json!({"data": [{"id": "a"}, {"name": "b"}], "has_more": true})),
        ok(json!({"data": [{"id": "a"}, {"id": null}], "has_more": true})),
        ok(json!({"data": [{"id": "a"}, {"id": ""}], "has_more": true})),
    ];
    for page in by_last_item {
        let steps = json!([list_step(last_item_cursor(4), status_only())]);
        let (report, fake) = paged(steps, vec![page]).await;
        assert_eq!(fake.sent.len(), 1);
        assert_eq!(
            report.reason,
            Some("pagination cursor unavailable"),
            "{report}"
        );
        assert_eq!(report.status.exit_code(), 3);
    }
}

#[tokio::test]
async fn a_run_never_sends_more_requests_than_its_contract_allows() {
    // 20 + 20 + 10 pages is the whole budget of 50, and every list is endless.
    let endless = |id: &str, pages: u64| {
        get(
            id,
            "/items",
            json!({"paginate": pointer_cursor(pages),
            "assertions": [{"op": "json_exists", "pointer": "/missing"}]}),
        )
    };
    let bytes = contract(
        None,
        false,
        json!([endless("a", 20), endless("b", 20), endless("c", 10)]),
    );
    let replies = (0..60).map(|n| ok(json!({"next": format!("p{n}")})));
    let mut fake = Fake::replying(replies);
    let report = go(&bytes, Some(LOOPBACK), None, &Env::unset(), &mut fake).await;
    assert_eq!(fake.sent.len(), 20, "the first step stops at its own cap");
    assert_eq!(report.status, Status::AssertionFailed);
    assert_eq!(report.steps[1].status, Status::Skipped);
}

// ---------------------------------------------------------------------------
// Pacing and limits
// ---------------------------------------------------------------------------

fn offsets(start: Instant, fake: &Fake) -> Vec<u128> {
    fake.started
        .iter()
        .map(|at| at.duration_since(start).as_millis())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn requests_to_a_remote_host_are_paced_and_loopback_requests_are_not() {
    assert_eq!(REMOTE_REQUEST_INTERVAL, Duration::from_millis(250));
    let bytes = contract(Some(HOST), false, plain_steps(5));
    let replies = || (0..5).map(|_| ok(json!({})));

    let mut fake = Fake::remote(replies());
    let start = Instant::now();
    let report = go(&bytes, None, Some(HOST), &Env::unset(), &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(offsets(start, &fake), [0, 250, 500, 750, 1000]);
    assert_eq!(report.duration_ms, 1000);

    let mut fake = Fake::remote(replies());
    let start = Instant::now();
    let report = go(&bytes, Some(LOOPBACK), None, &Env::unset(), &mut fake).await;
    assert_eq!(report.status, Status::Passed);
    assert_eq!(offsets(start, &fake), [0, 0, 0, 0, 0]);
    assert_eq!(report.duration_ms, 0);
}

#[tokio::test(start_paused = true)]
async fn pacing_measures_from_request_start_and_covers_every_page() {
    // A slow response uses up the interval; a fast one waits for the rest.
    for (delay, expected) in [(400, [0, 400, 800]), (100, [0, 250, 500])] {
        let bytes = contract(Some(HOST), false, plain_steps(3));
        let mut fake = Fake::remote((0..3).map(|_| ok(json!({}))));
        fake.delay = Duration::from_millis(delay);
        let start = Instant::now();
        let report = go(&bytes, None, Some(HOST), &Env::unset(), &mut fake).await;
        assert_eq!(report.status, Status::Passed);
        assert_eq!(offsets(start, &fake), expected);
    }
    // The pages of one step are separate requests and are paced like any other.
    let steps = json!([
        list_step(pointer_cursor(5), status_only()),
        get("after", "/after", json!({}))
    ]);
    let bytes = contract(Some(HOST), false, steps);
    let pages = [
        ok(json!({"next": "a"})),
        ok(json!({"next": "b"})),
        ok(json!({})),
        ok(json!({})),
    ];
    let mut fake = Fake::remote(pages);
    let start = Instant::now();
    let report = go(&bytes, None, Some(HOST), &Env::unset(), &mut fake).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(offsets(start, &fake), [0, 250, 500, 750]);
}

#[tokio::test(start_paused = true)]
async fn cancellation_and_limits_apply_while_waiting_and_while_sending() {
    // Cancelled during the wait between two paced requests: the second is never sent.
    let bytes = contract(Some(HOST), false, plain_steps(3));
    let mut fake = Fake::remote((0..3).map(|_| ok(json!({}))));
    let cancel = tokio::time::sleep(Duration::from_millis(100));
    let report = go_until(&bytes, None, Some(HOST), &Env::unset(), &mut fake, cancel).await;
    assert_eq!(fake.sent.len(), 1);
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("run cancelled"));
    assert_eq!(report.duration_ms, 100);
    assert_eq!(report.steps[2].status, Status::Skipped);

    // The five-second request limit and the thirty-second run limit are kept.
    for (delay, calls, seconds, reason) in [
        (6, 1, 5, "request timed out"),
        (4, 8, 30, "run deadline exceeded"),
    ] {
        let bytes = contract(Some(HOST), false, plain_steps(10));
        let mut fake = Fake::remote((0..10).map(|_| ok(json!({}))));
        fake.delay = Duration::from_secs(delay);
        let report = go(&bytes, None, Some(HOST), &Env::unset(), &mut fake).await;
        assert_eq!(report.status, Status::ExecutionError);
        assert_eq!(report.reason, Some(reason));
        assert_eq!(fake.sent.len(), calls);
        assert_eq!(report.duration_ms, seconds * 1000);
    }
    // A response over the cap is refused for v2 requests as it is for v1.
    let bytes = contract(None, false, plain_steps(2));
    let mut fake = Fake::replying([raw(&vec![b'x'; MAX_RESPONSE_BYTES + 1])]);
    let report = go(&bytes, Some(LOOPBACK), None, &Env::unset(), &mut fake).await;
    assert_eq!(report.reason, Some("response exceeds 256 KiB"));
    assert_eq!(fake.sent.len(), 1);
}

// ---------------------------------------------------------------------------
// Real loopback sockets
// ---------------------------------------------------------------------------

/// Accepts one connection, reads one whole request and answers with `response`.
/// Returns the request exactly as it arrived.
async fn serve_once(listener: &TcpListener, response: &[u8]) -> String {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(socket.read_u8().await.unwrap());
    }
    let head = String::from_utf8(head).unwrap();
    let length = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse::<usize>().unwrap())
    });
    let mut body = vec![0; length.unwrap_or(0)];
    socket.read_exact(&mut body).await.unwrap();
    socket.write_all(response).await.unwrap();
    socket.shutdown().await.unwrap();
    format!("{head}{}", String::from_utf8(body).unwrap())
}

fn http_response(status: &str, extra_headers: &str, body: &str) -> Vec<u8> {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n{extra_headers}\r\n{body}")
        .into_bytes()
}

/// Runs `bytes` against a local listener that answers each request in turn.
async fn against_sockets(
    bytes: &[u8],
    transport: &mut impl Transport,
    responses: &[Vec<u8>],
) -> (Report, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let env = Env::holding(PLANTED);
    let server = async {
        let mut requests = Vec::new();
        for response in responses {
            requests.push(serve_once(&listener, response).await);
        }
        requests
    };
    let client = go(bytes, Some(&base), None, &env, transport);
    let both = async { tokio::join!(server, client) };
    let (requests, report) = tokio::time::timeout(Duration::from_secs(10), both)
        .await
        .unwrap();
    // A hidden retry or a followed redirect would open one more connection.
    let extra = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
    assert!(extra.is_err(), "an unexpected extra connection was opened");
    (report, requests)
}

/// Header lines of a raw request as lowercase names with their values.
fn wire_headers(request: &str) -> Vec<(String, String)> {
    let head = request.split("\r\n\r\n").next().unwrap();
    let lines = head.lines().skip(1);
    let pairs = lines.map(|line| {
        let (name, value) = line.split_once(':').unwrap();
        (name.to_ascii_lowercase(), value.trim().to_owned())
    });
    pairs.collect()
}

#[tokio::test]
async fn the_wire_request_carries_exactly_the_contract_headers_the_credential_and_the_body() {
    let steps = json!([
        {"id": "create", "method": "POST", "path": "/v1/orders",
         "query": [{"name": "expand[]", "value": "customer"}],
         "headers": [{"name": "Idempotency-Key", "value": "order-key-1"}],
         "form": [{"name": "amount", "value": "2000"}, {"name": "note", "value": "a b"}],
         "assertions": [{"op": "status_is", "expected": 200}]},
        {"id": "fetch", "method": "GET", "path": "/v1/orders/{id}",
         "path_params": [{"name": "id", "from": {"step": "create", "pointer": "/id"}}],
         "assertions": [{"op": "json_equals_capture", "pointer": "/id",
                         "from": {"step": "create", "pointer": "/id"}}]}
    ]);
    let bytes = contract(Some(HOST), true, steps);
    let ok = http_response("200 OK", "", r#"{"id":"ord_1"}"#);
    // `Http` is the transport the CLI uses; `LoopbackHttp` is its loopback half.
    let mut production = Http::default();
    let mut loopback = LoopbackHttp::default();
    let (first, requests) =
        against_sockets(&bytes, &mut production, &[ok.clone(), ok.clone()]).await;
    let (second, same) = against_sockets(&bytes, &mut loopback, &[ok.clone(), ok]).await;
    assert_eq!(first.status, Status::Passed, "{first}");
    assert_eq!(second.status, Status::Passed, "{second}");
    assert_clean(&first, "real socket");

    let [create, fetch] = requests.as_slice() else {
        panic!("two requests");
    };
    let authorization = format!("Bearer {PLANTED}");
    assert!(
        create.starts_with("POST /v1/orders?expand%5B%5D=customer HTTP/1.1\r\n"),
        "{create}"
    );
    assert!(create.ends_with("\r\n\r\namount=2000&note=a%20b"));
    let mut headers = wire_headers(create);
    let host = headers
        .iter()
        .position(|(name, _)| name == "host")
        .expect("host header");
    let (_, authority) = headers.remove(host);
    assert!(
        authority.starts_with("127.0.0.1:"),
        "the client, not the contract, names the host"
    );
    headers.sort();
    let expected = [
        ("accept", "*/*"),
        ("authorization", authorization.as_str()),
        ("content-length", "22"),
        ("content-type", "application/x-www-form-urlencoded"),
        ("idempotency-key", "order-key-1"),
    ];
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    assert_eq!(headers, expected, "nothing else is sent");

    assert!(
        fetch.starts_with("GET /v1/orders/ord_1 HTTP/1.1\r\n"),
        "{fetch}"
    );
    let mut headers = wire_headers(fetch);
    headers.retain(|(name, _)| name != "host");
    headers.sort();
    let expected = [("accept", "*/*"), ("authorization", authorization.as_str())];
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    assert_eq!(headers, expected, "step headers do not carry over");
    // Both transports put the same bytes on the wire, apart from the port.
    let strip = |request: &String| -> Vec<(String, String)> {
        let mut headers = wire_headers(request);
        headers.retain(|(name, _)| name != "host");
        headers
    };
    assert_eq!(strip(&requests[0]), strip(&same[0]));
}

#[tokio::test]
async fn a_post_without_a_body_says_so_on_the_wire() {
    let steps = json!([
        {"id": "cancel", "method": "POST", "path": "/v1/orders/ord_1/cancel",
         "assertions": [{"op": "status_is", "expected": 200}]},
        {"id": "create", "method": "POST", "path": "/v1/orders", "json": {},
         "assertions": [{"op": "status_is", "expected": 200}]},
        get("fetch", "/v1/orders/ord_1", json!({})),
    ]);
    let bytes = contract(Some(HOST), false, steps);
    let ok = http_response("200 OK", "", "{}");
    let mut http = Http::default();
    let replies = [ok.clone(), ok.clone(), ok];
    let (report, requests) = against_sockets(&bytes, &mut http, &replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    let sent: Vec<Vec<(String, String)>> = requests
        .iter()
        .map(|request| {
            let mut headers = wire_headers(request);
            headers.retain(|(name, _)| name != "host");
            headers.sort();
            headers
        })
        .collect();
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    // Without the header some servers answer 411 to a POST that has no body.
    assert_eq!(
        sent[0],
        [pair("accept", "*/*"), pair("content-length", "0")]
    );
    let with_body = [
        pair("accept", "*/*"),
        pair("content-length", "2"),
        pair("content-type", "application/json"),
    ];
    assert_eq!(sent[1], with_body);
    assert_eq!(sent[2], [pair("accept", "*/*")]);
    assert!(requests[1].ends_with("\r\n\r\n{}"));
}

/// The echo of the credential is captured by the next step, which would send
/// it in its path, query and body. That request never reaches the socket.
#[tokio::test]
async fn an_echoed_credential_never_reaches_the_wire_outside_its_header() {
    let from = |pointer: &str| json!({"step": "whoami", "pointer": pointer});
    let placements = [
        json!({"id": "next", "method": "GET", "path": "/v1/keys/{id}",
               "path_params": [{"name": "id", "from": from("/token")}],
               "assertions": [{"op": "status_is", "expected": 200}]}),
        json!({"id": "next", "method": "GET", "path": "/v1/keys",
               "query": [{"name": "key", "from": from("/token")}],
               "assertions": [{"op": "status_is", "expected": 200}]}),
        json!({"id": "next", "method": "POST", "path": "/v1/keys",
               "form": [{"name": "key", "from": from("/token")}],
               "assertions": [{"op": "status_is", "expected": 200}]}),
        json!({"id": "next", "method": "POST", "path": "/v1/keys",
               "json": {"key": null},
               "json_set": [{"pointer": "/key", "from": from("/nested")}],
               "assertions": [{"op": "status_is", "expected": 200}]}),
    ];
    for next in placements {
        let steps = json!([get("whoami", "/whoami", json!({})), next]);
        let bytes = contract(Some(HOST), true, steps);
        let body = format!(r#"{{"token":"{PLANTED}","nested":{{"deep":["{PLANTED}"]}}}}"#);
        let echo = http_response("200 OK", "", &body);
        let mut http = Http::default();
        // One response is on offer; a second connection would fail the test.
        let (report, requests) = against_sockets(&bytes, &mut http, &[echo]).await;
        assert_eq!(report.status, Status::ExecutionError, "{report}");
        assert_eq!(report.status.exit_code(), 3);
        let reason = "request would carry the secret outside the Authorization header";
        assert_eq!(report.reason, Some(reason));
        assert_eq!(report.steps[1].status, Status::ExecutionError);
        assert_clean(&report, "echo placed in a request");
        // The one request that was sent holds the credential in one header.
        let [only] = requests.as_slice() else {
            panic!("one request");
        };
        let authorization = format!("authorization: Bearer {PLANTED}\r\n");
        assert_eq!(only.matches(PLANTED).count(), 1);
        assert_absent(&only.replacen(&authorization, "", 1), PLANTED, "wire");
    }
}

/// The cap is 262,144 bytes exactly: a body of that size is read and one byte
/// more is refused, whether the response declares its length or not.
#[tokio::test]
async fn a_response_of_exactly_256_kib_is_read_and_one_byte_more_is_not() {
    let bytes = contract(None, false, plain_steps(1));
    for (size, accepted) in [(262_144_usize, true), (262_145, false)] {
        let declared = format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n");
        let undeclared = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned();
        for head in [declared, undeclared] {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            // The client may hang up before the whole body is written.
            let server = async {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(socket.read_u8().await.unwrap());
                }
                let mut response = head.clone().into_bytes();
                response.resize(response.len() + size, b'x');
                if socket.write_all(&response).await.is_ok() {
                    let _ = socket.shutdown().await;
                }
            };
            let (mut http, env) = (Http::default(), Env::unset());
            let client = go(&bytes, Some(&base), None, &env, &mut http);
            let both = async { tokio::join!(server, client) };
            let ((), report) = tokio::time::timeout(Duration::from_secs(10), both)
                .await
                .unwrap();
            if accepted {
                assert_eq!(report.status, Status::Passed, "{size}: {report}");
            } else {
                assert_eq!(report.status, Status::ExecutionError, "{size}: {report}");
                assert_eq!(report.reason, Some("response exceeds 256 KiB"));
            }
        }
    }
}

/// A body with no declared length that never ends is cut off at the cap.
#[tokio::test]
async fn an_endless_response_is_cut_off_at_the_size_cap() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let bytes = contract(Some(HOST), true, plain_steps(2));
    let env = Env::holding(PLANTED);
    // Writes the planted value until the client hangs up or 16 MiB are sent.
    let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(socket.read_u8().await.unwrap());
        }
        let start = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
        socket.write_all(start).await.unwrap();
        let block = PLANTED.repeat(1024).into_bytes();
        let mut written = 0_usize;
        while written < 16 * 1024 * 1024 {
            if socket.write_all(&block).await.is_err() {
                break;
            }
            written += block.len();
        }
        written
    };
    let mut http = Http::default();
    let started = std::time::Instant::now();
    let client = go(&bytes, Some(&base), None, &env, &mut http);
    let both = async { tokio::join!(server, client) };
    let (written, report) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .unwrap();
    assert_eq!(report.status, Status::ExecutionError, "{report}");
    assert_eq!(report.reason, Some("response exceeds 256 KiB"));
    assert_eq!(report.steps[1].status, Status::Skipped);
    // The client stopped reading: not at the end of the body, which has none,
    // and not at the five-second request limit.
    assert!(written < 16 * 1024 * 1024, "the whole body was read");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    assert_clean(&report, "endless echo");
}

/// Each request has a connection of its own, also when the server would keep
/// the first one open.
#[tokio::test]
async fn a_connection_is_never_reused_for_the_next_request() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let bytes = contract(Some(HOST), true, plain_steps(3));
    let env = Env::holding(PLANTED);
    let server = async {
        let mut after_response = Vec::new();
        for _ in 0..3 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(socket.read_u8().await.unwrap());
            }
            // No `Connection: close`: the server offers to keep it open.
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
            socket.write_all(response).await.unwrap();
            // What the client does with the open connection: a second
            // request would arrive here; closing it reads as zero bytes.
            let mut next = [0_u8; 64];
            let read = tokio::time::timeout(Duration::from_secs(3), socket.read(&mut next));
            after_response.push(read.await.map(|read| read.unwrap_or(0)));
        }
        after_response
    };
    let mut http = Http::default();
    let client = go(&bytes, Some(&base), None, &env, &mut http);
    let both = async { tokio::join!(server, client) };
    let (after_response, report) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .unwrap();
    assert_eq!(report.status, Status::Passed, "{report}");
    for read in after_response {
        assert_eq!(read.ok(), Some(0), "the connection was kept or reused");
    }
}

#[tokio::test]
async fn a_redirect_is_never_followed_and_the_credential_is_never_forwarded() {
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!("Location: http://{}/steal\r\n", trap.local_addr().unwrap());
    for (status, method) in [
        ("301 Moved Permanently", "GET"),
        ("302 Found", "POST"),
        ("303 See Other", "POST"),
        ("307 Temporary Redirect", "POST"),
        ("308 Permanent Redirect", "GET"),
    ] {
        let mut step = json!({"id": "only", "method": method, "path": "/v1/orders",
            "assertions": [{"op": "status_is", "expected": 200}]});
        if method == "POST" {
            step["form"] = json!([{"name": "amount", "value": "2000"}]);
        }
        let bytes = contract(Some(HOST), true, json!([step]));
        let response = http_response(status, &location, "");
        let mut http = Http::default();
        let (report, requests) = against_sockets(&bytes, &mut http, &[response]).await;
        assert!(
            requests[0].contains(&format!("authorization: Bearer {PLANTED}\r\n")),
            "the first hop is authorized"
        );
        // The 3xx response is the observation, and it fails `status_is 200`.
        assert_eq!(report.status, Status::AssertionFailed, "{status}");
        assert_clean(&report, status);
        let followed = tokio::time::timeout(Duration::from_millis(150), trap.accept()).await;
        assert!(followed.is_err(), "{status} was followed");
    }
}

#[tokio::test]
async fn an_api_that_echoes_the_credential_cannot_put_it_in_a_report() {
    let steps = json!([get(
        "whoami",
        "/whoami",
        json!({"assertions": [
            {"op": "status_is", "expected": 200},
            {"op": "json_equals", "pointer": "/authorization", "expected": "something-else"}]})
    ),]);
    let bytes = contract(Some(HOST), true, steps);
    let body = format!(r#"{{"authorization":"Bearer {PLANTED}","{PLANTED}":true}}"#);
    let echoed_header = format!("X-Echo: {PLANTED}\r\nSet-Cookie: session={PLANTED}\r\n");
    let responses = [
        http_response("200 OK", &echoed_header, &body),
        http_response("401 Unauthorized", &echoed_header, &body),
        http_response("200 OK", &echoed_header, PLANTED),
        http_response(&format!("200 {PLANTED}"), "", "{}"),
        format!("HTTP/1.1 200 OK\r\nContent-Length: 400000\r\n\r\n{PLANTED}").into_bytes(),
        format!("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{PLANTED}").into_bytes(),
        format!("{PLANTED} is not HTTP\r\n\r\n").into_bytes(),
        Vec::new(),
    ];
    let expected = [
        (Status::AssertionFailed, None),
        (Status::AssertionFailed, None),
        (Status::AssertionFailed, None),
        (Status::AssertionFailed, None),
        (Status::ExecutionError, Some("response exceeds 256 KiB")),
        (Status::ExecutionError, Some("HTTP exchange failed")),
        (Status::ExecutionError, Some("HTTP exchange failed")),
        (Status::ExecutionError, Some("HTTP exchange failed")),
    ];
    for (response, (status, reason)) in responses.into_iter().zip(expected) {
        let mut http = Http::default();
        let (report, requests) = against_sockets(&bytes, &mut http, &[response]).await;
        assert!(requests[0].contains(PLANTED), "the request was authorized");
        assert_eq!((report.status, report.reason), (status, reason), "{report}");
        assert_clean(&report, "echoing API");
    }
}

#[tokio::test]
async fn a_refused_connection_reports_only_a_fixed_reason() {
    // Bound but not listening: the port refuses connections for the whole test.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let base = format!("http://{}", reserved.local_addr().unwrap());
    let bytes = contract(Some(HOST), true, plain_steps(2));
    let env = Env::holding(PLANTED);
    let mut http = Http::default();
    let report = go(&bytes, Some(&base), None, &env, &mut http).await;
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("connection failed"));
    assert_eq!(report.steps[1].status, Status::Skipped);
    assert_clean(&report, "refused connection");
    assert!(!outputs(&report).contains(&base));
    drop(reserved);
}

/// Claims it can go remote, then hands every request to the loopback client.
#[derive(Default)]
struct Overreaching(LoopbackHttp);

impl Transport for Overreaching {
    async fn send(&mut self, origin: Origin, step: &Step) -> Result<Response, Failure> {
        self.0.send(origin, step).await
    }

    fn remote_ready(&self) -> bool {
        true
    }

    async fn send_request(
        &mut self,
        destination: &Destination,
        request: &Request<'_>,
    ) -> Result<Response, Failure> {
        self.0.send_request(destination, request).await
    }
}

#[tokio::test]
async fn the_loopback_client_never_goes_remote() {
    let bytes = contract(Some(HOST), true, plain_steps(2));
    let env = Env::holding(PLANTED);
    let mut transport = Overreaching::default();
    let report = go(&bytes, None, Some(HOST), &env, &mut transport).await;
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("HTTP exchange failed"));
    assert_eq!(report.steps[1].status, Status::Skipped);
    assert_clean(&report, "loopback client");
}

#[tokio::test]
async fn a_build_without_https_rejects_a_remote_run_before_reading_the_secret() {
    let mut http = Http::default();
    assert_eq!(http.remote_ready(), Http::https_available());
    if Http::https_available() {
        // An HTTPS build would make a real request here; tests stay on loopback.
        return;
    }
    let bytes = contract(Some(HOST), true, plain_steps(1));
    let env = Env::holding(PLANTED);
    let report = go(&bytes, None, Some(HOST), &env, &mut http).await;
    assert_eq!(report.status, Status::Invalid);
    assert_eq!(report.reason, Some(Rejection::RemoteUnavailable.reason()));
    assert!(env.reads().is_empty());
    assert!(report.to_string().contains("--features https"));
}

// ---------------------------------------------------------------------------
// GitHub tokens and api.github.com (v0.3, ADR 0011)
// ---------------------------------------------------------------------------

const GITHUB: &str = "api.github.com";
/// Made-up values with the prefixes of GitHub's tokens. None is a token.
const GITHUB_TOKENS: [&str; 6] = [
    concat!("github", "_pat_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
    concat!("gh", "p_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
    concat!("gh", "o_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
    concat!("gh", "u_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
    concat!("gh", "s_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
    concat!("gh", "r_", "PLANTEDsecretVALUEq7Xw8Zk9Jy"),
];

#[tokio::test]
async fn a_github_contract_sends_only_github_tokens_even_to_a_mock() {
    let bytes = contract(Some(GITHUB), true, plain_steps(1));
    for value in [
        PLANTED,
        STRIPE_SHAPED,
        "PLANTEDsecretVALUE",
        // The prefix is a prefix, in its own letter case.
        concat!("x", "gh", "p_", "PLANTEDsecretVALUE"),
        concat!("GH", "P_", "PLANTEDsecretVALUE"),
        concat!("GITHUB", "_PAT_", "PLANTEDsecretVALUE"),
        concat!("gh", "x_", "PLANTEDsecretVALUE"),
        concat!("github", "-pat-", "PLANTEDsecretVALUE"),
    ] {
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(GITHUB))] {
            let env = Env::holding(value);
            let mut fake = Fake::remote([]);
            let report = go(&bytes, base, allow, &env, &mut fake).await;
            assert_eq!(
                report.reason,
                Some(Rejection::NotHostToken.reason()),
                "{value}"
            );
            assert_eq!(report.status, Status::Invalid);
            assert_eq!(report.status.exit_code(), 2);
            assert!(fake.sent.is_empty(), "nothing is sent");
            assert_absent(&outputs(&report), value, "not a GitHub token");
        }
    }
    for value in GITHUB_TOKENS {
        // Sent to the confirmed host, and to a mock that stands in for it.
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(GITHUB))] {
            let mut fake = Fake::remote([ok(json!({}))]);
            let report = go(&bytes, base, allow, &Env::holding(value), &mut fake).await;
            assert_eq!(report.status, Status::Passed, "{report}");
            assert_eq!(fake.sent[0].bearer.as_deref(), Some(value));
            assert_absent(&outputs(&report), value, "GitHub token");
        }
    }
}

#[tokio::test]
async fn a_github_token_is_sent_only_by_a_contract_for_githubs_host() {
    let elsewhere = [
        HOST,
        "api.github.com.evil.example",
        "github.com",
        "uploads.github.com",
        "gist.github.com",
        "api.github.co",
    ];
    for value in GITHUB_TOKENS {
        let refused = |report: &Report, fake: &Fake, rejection: Rejection, context: &str| {
            assert_eq!(report.reason, Some(rejection.reason()), "{context}");
            assert_eq!(report.status, Status::Invalid, "{context}");
            assert_eq!(report.status.exit_code(), 2);
            assert!(fake.sent.is_empty(), "{context}: nothing is sent");
            assert_absent(&outputs(report), value, context);
        };
        for host in elsewhere {
            let bytes = contract(Some(host), true, plain_steps(1));
            for (base, allow) in [(Some(LOOPBACK), None), (None, Some(host))] {
                let mut fake = Fake::remote([]);
                let report = go(&bytes, base, allow, &Env::holding(value), &mut fake).await;
                refused(&report, &fake, Rejection::TokenHostMismatch, host);
            }
        }
        // A contract that declares no host at all, against a local mock.
        let local = contract(None, true, plain_steps(1));
        let mut fake = Fake::remote([]);
        let env = Env::holding(value);
        let report = go(&local, Some(LOOPBACK), None, &env, &mut fake).await;
        refused(&report, &fake, Rejection::TokenHostMismatch, "local-demo");
        // A Stripe contract asks for its own kind of key.
        let stripe = contract(Some(STRIPE), true, plain_steps(1));
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(STRIPE))] {
            let mut fake = Fake::remote([]);
            let report = go(&stripe, base, allow, &Env::holding(value), &mut fake).await;
            refused(&report, &fake, Rejection::NotTestCredential, STRIPE);
        }
    }
    // A live marker is refused first, whatever the prefix.
    let live = concat!("gh", "p_", "PLANTED_live_secretVALUE");
    let bytes = contract(Some(GITHUB), true, plain_steps(1));
    let mut fake = Fake::remote([]);
    let env = Env::holding(live);
    let report = go(&bytes, None, Some(GITHUB), &env, &mut fake).await;
    assert_eq!(report.reason, Some(Rejection::LiveCredential.reason()));
    assert!(fake.sent.is_empty());
}

#[tokio::test]
async fn a_github_token_inside_a_longer_value_is_sent_to_no_other_host() {
    let rest = "PLANTEDsecretVALUEq7Xw8Zk9Jy";
    // No value holds a word that Briven's own messages use, such as the name
    // of GitHub's host, so any part of it in an output is a leak.
    let holding = [
        format!(
            "https://x-access-token:{}{rest}@git.example/o/r",
            concat!("gh", "s_")
        ),
        format!("user:{}{rest}", concat!("github", "_pat_")),
        format!("key={}{rest}", concat!("gh", "p_")),
        format!("{{\"token\":\"{}{rest}\"}}", concat!("gh", "o_")),
        format!("a_{}{rest}", concat!("gh", "u_")),
        format!("a-{}{rest}", concat!("gh", "r_")),
        // Right after a letter or a digit, a token-sized value is still
        // found: here behind percent-encoded marks, which end in one.
        format!("x{}{rest}", concat!("gh", "p_")),
        format!(
            "https%3A%2F%2Fx-access-token%3A{}{rest}%40git.example",
            concat!("gh", "s_")
        ),
        format!("access_token%3D{}{rest}", concat!("github", "_pat_")),
    ];
    for value in &holding {
        let refused = |report: &Report, fake: &Fake, rejection: Rejection, context: &str| {
            assert_eq!(report.reason, Some(rejection.reason()), "{context}");
            assert_eq!(report.status, Status::Invalid, "{context}");
            assert_eq!(report.status.exit_code(), 2);
            assert!(fake.sent.is_empty(), "{context}: nothing is sent");
            assert_absent(&outputs(report), value, context);
        };
        // A contract for another host, confirmed or pointed at a mock.
        let other = contract(Some(HOST), true, plain_steps(1));
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(HOST))] {
            let mut fake = Fake::remote([]);
            let report = go(&other, base, allow, &Env::holding(value), &mut fake).await;
            refused(&report, &fake, Rejection::TokenHostMismatch, HOST);
        }
        // A contract that declares no host at all.
        let local = contract(None, true, plain_steps(1));
        let mut fake = Fake::remote([]);
        let env = Env::holding(value);
        let report = go(&local, Some(LOOPBACK), None, &env, &mut fake).await;
        refused(&report, &fake, Rejection::TokenHostMismatch, "local-demo");
        // GitHub's own contract sends a token, not a value that holds one.
        let github = contract(Some(GITHUB), true, plain_steps(1));
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(GITHUB))] {
            let mut fake = Fake::remote([]);
            let report = go(&github, base, allow, &Env::holding(value), &mut fake).await;
            refused(&report, &fake, Rejection::NotHostToken, GITHUB);
        }
        // Behind a Stripe test key it is not sent to Stripe's host either.
        let behind = format!("{}x:{}", concat!("sk_", "test_"), value);
        let stripe = contract(Some(STRIPE), true, plain_steps(1));
        for (base, allow) in [(Some(LOOPBACK), None), (None, Some(STRIPE))] {
            let mut fake = Fake::remote([]);
            let report = go(&stripe, base, allow, &Env::holding(&behind), &mut fake).await;
            assert_eq!(
                report.reason,
                Some(Rejection::TokenHostMismatch.reason()),
                "{STRIPE}"
            );
            assert_eq!(report.status, Status::Invalid);
            assert!(fake.sent.is_empty(), "nothing is sent");
            assert_absent(&outputs(&report), &behind, STRIPE);
        }
    }
    // After a letter or a digit, a prefix with fewer than 20 letters or
    // digits behind it is not recognized as a token, so such a value is sent
    // like any other.
    let unmarked = format!("x{}{}", concat!("gh", "p_"), &rest[..19]);
    let other = contract(Some(HOST), true, plain_steps(1));
    let mut fake = Fake::remote([ok(json!({}))]);
    let env = Env::holding(&unmarked);
    let report = go(&other, None, Some(HOST), &env, &mut fake).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.sent[0].bearer.as_deref(), Some(unmarked.as_str()));
}

/// The headers of the GitHub pack: `Accept` replaces the client's own value
/// and `User-Agent` is sent only because the step names it.
#[tokio::test]
async fn a_step_that_names_accept_and_user_agent_sends_each_once() {
    let named = json!([
        {"name": "Accept", "value": "application/vnd.github+json"},
        {"name": "User-Agent", "value": "briven-contract-check"},
        {"name": "X-GitHub-Api-Version", "value": "2022-11-28"}
    ]);
    let status = json!([{"op": "status_is", "expected": 200}]);
    let document = json!({
        "version": 2, "id": "v2-fixture", "target": "remote", "allow_hosts": [HOST],
        "auth": {"scheme": "bearer", "token": {"env": ENV_NAME}},
        "allow_headers": ["Accept", "User-Agent", "X-GitHub-Api-Version"],
        "steps": [
            {"id": "user", "method": "GET", "path": "/user", "headers": named,
             "assertions": status},
            {"id": "create", "method": "POST", "path": "/repos/o/r/issues", "headers": named,
             "json": {"title": "t"}, "assertions": status},
            {"id": "plain", "method": "GET", "path": "/plain", "assertions": status}
        ]
    });
    let bytes = serde_json::to_vec(&document).unwrap();
    let ok = http_response("200 OK", "", "{}");
    let replies = [ok.clone(), ok.clone(), ok];
    let authorization = format!("Bearer {PLANTED}");
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let own = [
        pair("accept", "application/vnd.github+json"),
        pair("authorization", &authorization),
        pair("user-agent", "briven-contract-check"),
        pair("x-github-api-version", "2022-11-28"),
    ];
    let mut with_body = own.to_vec();
    with_body.push(pair("content-length", "13"));
    with_body.push(pair("content-type", "application/json"));
    with_body.sort();
    // `Http` is the transport the CLI uses; `LoopbackHttp` is its loopback half.
    let mut production = Http::default();
    let mut loopback = LoopbackHttp::default();
    let (first, requests) = against_sockets(&bytes, &mut production, &replies).await;
    let (second, same) = against_sockets(&bytes, &mut loopback, &replies).await;
    for (report, requests) in [(first, requests), (second, same)] {
        assert_eq!(report.status, Status::Passed, "{report}");
        assert_clean(&report, "real socket");
        let sent: Vec<Vec<(String, String)>> = requests
            .iter()
            .map(|request| {
                let mut headers = wire_headers(request);
                headers.retain(|(name, _)| name != "host");
                headers.sort();
                headers
            })
            .collect();
        assert!(requests[0].starts_with("GET /user HTTP/1.1\r\n"));
        assert_eq!(sent[0], own, "one Accept, the step's, and nothing unnamed");
        assert!(requests[1].starts_with("POST /repos/o/r/issues HTTP/1.1\r\n"));
        assert!(requests[1].ends_with("\r\n\r\n{\"title\":\"t\"}"));
        assert_eq!(sent[1], with_body);
        // A step that names no header sends the client's Accept and no User-Agent.
        let plain = [pair("accept", "*/*"), pair("authorization", &authorization)];
        assert_eq!(sent[2], plain, "step headers do not carry over");
    }
}

// ---------------------------------------------------------------------------
// Pagination by page number (v0.3, ADR 0011)
// ---------------------------------------------------------------------------

fn numbered(items: &str, max_pages: u64) -> Value {
    json!({"cursor": {"page_number": {"items": items}}, "cursor_param": "page",
        "max_pages": max_pages})
}

#[tokio::test]
async fn numbered_pages_are_requested_from_1_until_a_page_is_empty() {
    // The list is the whole response body, as it is in GitHub's REST API.
    let steps = json!([
        list_step(numbered("", 5), unique("", 3)),
        get("after", "/after", json!({}))
    ]);
    let replies = vec![
        ok(json!([{"id": 3}, {"id": 2}])),
        ok(json!([{"id": 1}])),
        ok(json!([])),
        ok(json!({})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    // The first request already carries page 1, and only a number is sent.
    let expected = [
        "/items?limit=2&page=1",
        "/items?limit=2&page=2",
        "/items?limit=2&page=3",
        "/after",
    ];
    assert_eq!(fake.targets(), expected);
    assert_eq!(report.steps[0].pages, Some(3));

    // The array may also be a field of the body.
    let steps = json!([list_step(numbered("/data", 5), unique("/data", 2))]);
    let replies = vec![
        ok(json!({"data": [{"id": "a"}, {"id": "b"}]})),
        ok(json!({"data": []})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(
        fake.targets(),
        ["/items?limit=2&page=1", "/items?limit=2&page=2"]
    );

    // An empty first page is an empty list.
    let steps = json!([list_step(numbered("", 5), unique("", 0))]);
    let (report, fake) = paged(steps, vec![ok(json!([]))]).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(fake.targets(), ["/items?limit=2&page=1"]);
    assert_eq!(report.steps[0].pages, Some(1));
}

#[tokio::test]
async fn numbered_pages_show_an_item_that_is_on_two_pages_or_on_none() {
    let failed_check = |report: &Report| {
        assert_eq!(report.status, Status::AssertionFailed, "{report}");
        assert_eq!(report.status.exit_code(), 1);
        let checks = &report.steps[0].assertions;
        let failed: Vec<_> = checks.iter().filter(|c| c.outcome == "failed").collect();
        let [check] = failed.as_slice() else {
            panic!("one failed check, got {}", failed.len());
        };
        assert_eq!(check.operator, "json_items_unique");
        check.reason
    };
    // Overlap: the second page starts with the last item of the first.
    let steps = json!([list_step(numbered("", 5), unique("", 3))]);
    let replies = vec![
        ok(json!([{"id": 3}, {"id": 2}])),
        ok(json!([{"id": 2}, {"id": 1}])),
        ok(json!([])),
    ];
    let (report, _) = paged(steps.clone(), replies).await;
    assert_eq!(
        failed_check(&report),
        Some("an item appears more than once")
    );
    assert_eq!(report.steps[0].pages, Some(3));

    // Gap: the item that should open the second page is on no page.
    let replies = vec![ok(json!([{"id": 3}, {"id": 2}])), ok(json!([]))];
    let (report, fake) = paged(steps, replies).await;
    let expected = Some("item count differs from the expected count");
    assert_eq!(failed_check(&report), expected);
    assert_eq!(fake.sent.len(), 2);
    // The list was read to its end, so the check that held is listed too.
    assert_eq!(report.steps[0].assertions.len(), 2);
}

#[tokio::test]
async fn a_numbered_list_that_cannot_be_read_to_its_end_never_passes() {
    // The cap is reached while pages still hold items.
    let page = |n: u32| ok(json!([{"id": n}]));
    let steps = json!([
        list_step(numbered("", 3), status_only()),
        get("after", "/after", json!({}))
    ]);
    let (report, fake) = paged(steps, vec![page(1), page(2), page(3), page(4)]).await;
    assert_eq!(fake.sent.len(), 3, "never more than max_pages requests");
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("page limit exceeded"));
    assert!(report.steps[0].assertions.is_empty());
    assert_eq!(report.steps[1].status, Status::Skipped);

    // A list whose empty page is the last allowed page is complete.
    let steps = json!([list_step(numbered("", 3), unique("", 2))]);
    let (report, _) = paged(steps, vec![page(1), page(2), ok(json!([]))]).await;
    assert_eq!(report.status, Status::Passed, "{report}");

    // A page without an array where the items should be cannot be followed:
    // an object in place of the list, or a body that is not JSON.
    for body in [ok(json!({"message": "Not Found"})), raw(b"not json")] {
        let steps = json!([list_step(numbered("", 3), status_only())]);
        let (report, fake) = paged(steps, vec![ok(json!([{"id": 1}])), body]).await;
        assert_eq!(report.status, Status::ExecutionError, "{report}");
        assert_eq!(report.reason, Some("pagination cursor unavailable"));
        assert!(report.steps[0].assertions.is_empty());
        assert_eq!(fake.sent.len(), 2);
    }
    // The same for a field that is missing or is not an array.
    for body in [json!({"items": []}), json!({"data": "none"})] {
        let steps = json!([list_step(numbered("/data", 3), status_only())]);
        let (report, fake) = paged(steps, vec![ok(body)]).await;
        assert_eq!(report.status, Status::ExecutionError, "{report}");
        assert_eq!(report.reason, Some("pagination cursor unavailable"));
        assert_eq!(fake.sent.len(), 1);
    }

    // A later page that cannot be fetched leaves the list unfinished.
    let steps = json!([list_step(numbered("", 3), status_only())]);
    let replies = vec![ok(json!([{"id": 1}])), Err(Failure::Timeout)];
    let (report, _) = paged(steps, replies).await;
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some(Failure::Timeout.message()));
}

#[tokio::test]
async fn has_more_can_end_or_continue_a_numbered_list() {
    let with_more = json!({"cursor": {"page_number": {"items": "/data"}}, "cursor_param": "page",
        "has_more": "/more", "max_pages": 4});
    // `false` ends the list without asking for an empty page.
    let steps = json!([list_step(with_more.clone(), unique("/data", 3))]);
    let replies = vec![
        ok(json!({"data": [{"id": 1}, {"id": 2}], "more": true})),
        ok(json!({"data": [{"id": 3}], "more": false})),
    ];
    let (report, fake) = paged(steps, replies).await;
    assert_eq!(report.status, Status::Passed, "{report}");
    assert_eq!(
        fake.targets(),
        ["/items?limit=2&page=1", "/items?limit=2&page=2"]
    );
    // `true` on an empty page asks for the next number; the cap still holds.
    let steps = json!([list_step(with_more.clone(), status_only())]);
    let empty = || ok(json!({"data": [], "more": true}));
    let (report, fake) = paged(steps, vec![empty(), empty(), empty(), empty(), empty()]).await;
    assert_eq!(fake.sent.len(), 4);
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some("page limit exceeded"));
    // Anything but a boolean cannot be followed.
    let steps = json!([list_step(with_more, status_only())]);
    let (report, fake) = paged(steps, vec![ok(json!({"data": [], "more": "no"}))]).await;
    assert_eq!(report.reason, Some("pagination cursor unavailable"));
    assert_eq!(fake.sent.len(), 1);
}
