//! The GitHub REST API pack (`contracts/github-api`) end to end: the real
//! `briven` binary, a made-up token planted in its environment, and the
//! GitHub-shaped fixture served in-process on a fresh loopback port.
//!
//! No test contacts GitHub or any other remote host. Every run here is
//! pointed at loopback with `--base-url`, or is refused before a request.
use briven_mock::{GithubFault, Mode};
use briven_runner::{result::Rejection, RUNNER_VERSION};
use serde_json::{json, Map, Value};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Output},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

const PACK: &str = "../../contracts/github-api";
const STRIPE_PACK: &str = "../../contracts/stripe-test";
const ROUNDTRIP: &str = "issue-roundtrip";
const LABELS: &str = "label-idempotency";
const COMMENTS: &str = "comment-count";
const PAGINATION: &str = "issue-pagination";
const CONTRACTS: [&str; 4] = [ROUNDTRIP, LABELS, COMMENTS, PAGINATION];
const FAULTS: [GithubFault; 5] = [
    GithubFault::None,
    GithubFault::TitleDrift,
    GithubFault::LabelDuplicates,
    GithubFault::CommentCountDrift,
    GithubFault::PageGap,
];
const HOST: &str = "api.github.com";

/// The variable the pack names, and a made-up token planted in it.
///
/// Token-shaped fixtures are written in pieces, so this file holds nothing a
/// secret scanner reports. No eight characters of a planted value in a row
/// can occur in output by chance, apart from the public prefix: none is a
/// word, a run of digits or a run of hexadecimal digits.
const TOKEN_ENV: &str = "GITHUB_TOKEN";
const PLANTED: &str = concat!("github", "_pat_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
/// What the planted token starts with. Briven's own hints name it.
const PUBLIC_PREFIX: &str = "github_pat_";
/// A second variable with a token of another kind, which no command line
/// ever confirms.
const OTHER_ENV: &str = "GH_TOKEN";
const OTHER_PLANTED: &str = concat!("gh", "p_", "OTHERplantedVALUEm4Tn6Rp2Hs");

const NOT_CONFIRMED: &str = "secret environment variable not confirmed";
const NOT_SET: &str = "secret environment variable not set";
const LIVE: &str = "live credential refused";
const NOT_A_TOKEN: &str = "credential is not a token for this host";
const TOKEN_ELSEWHERE: &str = "credential is a token for another host";
const NOT_A_TEST_KEY: &str = "credential is not a test-mode key for this host";
const DIFFERS: &str = "value differs from the expected value";
const TWICE: &str = "an item appears more than once";
const COUNT: &str = "item count differs from the expected count";
const STATUS: &str = "response status differs from the expected status";
const SECRET_OUTSIDE: &str = "request would carry the secret outside the Authorization header";

fn pack(name: &str) -> String {
    format!("{PACK}/{name}.contract.json")
}

fn contract_at(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(fault: GithubFault) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                let stopped = async {
                    while !stopped.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                };
                tokio::select! {
                    served = briven_mock::serve(listener, Mode::Github(fault)) => served.unwrap(),
                    () = stopped => (),
                }
            });
        });
        Self {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let joined = thread.join();
            if !std::thread::panicking() {
                joined.expect("fixture thread");
            }
        }
    }
}

/// Runs the CLI with `token` as the only value of the pack's variable. A
/// second token is always planted in a variable that is never confirmed.
fn briven(args: &[&str], token: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
    command.args(args).env_remove(TOKEN_ENV);
    command.env(OTHER_ENV, OTHER_PLANTED);
    if let Some(token) = token {
        command.env(TOKEN_ENV, token);
    }
    let output = command.output().unwrap();
    assert_absent(&output, OTHER_PLANTED, "the unconfirmed variable");
    output
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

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

/// Fails if either stream holds `secret` whole, any eight characters of it in
/// a row, or a common encoding of it. Letter case is ignored.
fn assert_absent(output: &Output, secret: &str, context: &str) {
    let text = format!("{}\n{}", stdout(output), stderr(output));
    absent_from(&text, secret, context);
}

fn absent_from(text: &str, secret: &str, context: &str) {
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
    // Every run of eight characters: a prefix, a suffix or a middle part. A
    // run that lies inside the public prefix is not secret material.
    for part in bytes.windows(8) {
        let Ok(part) = std::str::from_utf8(part) else {
            continue;
        };
        let part = part.to_ascii_lowercase();
        if PUBLIC_PREFIX.contains(&part) {
            continue;
        }
        assert!(
            !folded.contains(&part),
            "{context}: output holds part of the secret"
        );
    }
    for marker in ["PLANTED", "secretVALUE", "plantedVALUE"] {
        assert!(!text.contains(marker), "{context}: output holds {marker}");
    }
}

/// The search above, tried on text that does hold a token: a search that
/// finds nothing shows nothing unless it is known to find something.
#[test]
fn the_leak_search_finds_a_token_whole_in_part_and_encoded() {
    let caught = |text: String, secret: &'static str| {
        std::panic::catch_unwind(move || absent_from(&text, secret, "self-test")).is_err()
    };
    assert_eq!(base64(b"Man"), "TWFu");
    assert_eq!(base64(b"Ma"), "TWE=");
    assert_eq!(base64(b"M"), "TQ==");
    let hex: String = PLANTED.bytes().map(|byte| format!("{byte:02x}")).collect();
    let leaks = [
        PLANTED.to_owned(),
        PLANTED.to_ascii_uppercase(),
        format!("token ending in {}", &PLANTED[PLANTED.len() - 8..]),
        // The public prefix and the four characters after it.
        format!("token starting with {}", &PLANTED[..15]),
        format!("x{}y", &PLANTED[14..22]),
        hex.to_ascii_uppercase(),
        hex,
        format!("{:?}", PLANTED.as_bytes()),
        base64(PLANTED.as_bytes()),
        base64(format!("Bearer {PLANTED}").as_bytes()),
    ];
    for leak in leaks {
        let text = format!("run: passed {leak} in 3 ms");
        assert!(caught(text, PLANTED), "{leak}");
    }
    // Base64 in the alphabet that URLs use. No byte of the planted token is
    // written differently in the two alphabets, so this takes a value that
    // has such bytes.
    const BOTH: &str = "ab?cd~efgh12";
    let standard = base64(BOTH.as_bytes());
    assert_eq!(standard, "YWI/Y2R+ZWZnaDEy");
    let url_safe = standard.replace('+', "-").replace('/', "_");
    assert!(caught(standard, BOTH));
    assert!(caught(url_safe, BOTH));
    // What a clean result may say: the public prefix, a hint, unrelated text.
    for clean in [
        "a value that holds a GitHub token (github_pat_, ghp_, gho_, ghu_, ghs_ or ghr_)",
        "credential is a token for another host",
        "run: passed in 3 ms",
        "",
    ] {
        assert!(!caught(clean.to_owned(), PLANTED), "{clean}");
    }
}

fn is_hex(text: &str, length: usize) -> bool {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    text.len() == length && text.bytes().all(hex)
}

fn is_uuid_v4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let lengths: Vec<usize> = parts.iter().map(|part| part.len()).collect();
    lengths == [8, 4, 4, 4, 12]
        && parts.iter().all(|part| is_hex(part, part.len()))
        && parts[2].starts_with('4')
        && parts[3].starts_with(['8', '9', 'a', 'b'])
}

/// `2026-12-18T16:22:51.8302161Z`: a UTC time with up to nine decimals.
fn is_utc_timestamp(text: &str) -> bool {
    let Some((date, time)) = text.split_once('T') else {
        return false;
    };
    let Some(time) = time.strip_suffix('Z') else {
        return false;
    };
    let (clock, fraction) = time.split_once('.').unwrap_or((time, "0"));
    let digits = |text: &str, length: usize| {
        text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())
    };
    let date: Vec<&str> = date.split('-').collect();
    let clock: Vec<&str> = clock.split(':').collect();
    date.len() == 3
        && digits(date[0], 4)
        && digits(date[1], 2)
        && digits(date[2], 2)
        && clock.len() == 3
        && clock.iter().all(|part| digits(part, 2))
        && (1..=9).contains(&fraction.len())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

/// Replaces the fields of a result that differ from run to run with fixed
/// words, after checking that each is what its name says and nothing more.
/// Whatever else a result holds is left for a comparison with [`expected`].
fn normalized(mut report: Value) -> Value {
    fn swap(object: &mut Value, key: &str, word: &str, valid: impl Fn(&Value) -> bool) {
        let found = object.get(key).unwrap_or(&Value::Null);
        assert!(valid(found), "{key} is not what a result holds: {found}");
        object[key] = json!(word);
    }
    let text = |valid: fn(&str) -> bool| move |value: &Value| value.as_str().is_some_and(valid);
    let count = |value: &Value| value.as_u64().is_some_and(|ms| ms < 600_000);
    swap(&mut report, "run_id", "ID", text(is_uuid_v4));
    swap(&mut report, "started_at", "TIME", text(is_utc_timestamp));
    swap(
        &mut report,
        "contract_sha256",
        "DIGEST",
        text(|digest| is_hex(digest, 64)),
    );
    swap(&mut report, "duration_ms", "N", count);
    let steps = report["steps"].as_array_mut().expect("steps");
    for step in steps {
        swap(step, "duration_ms", "N", count);
    }
    report
}

/// A check of the failing step that must fail: its position among the step's
/// assertions, counted from 0, and the reason.
type Failed = (usize, &'static str);

/// The whole result of a run of `contract` against a loopback origin, as
/// [`normalized`] leaves it. Every step before `failing` passed with all of
/// its checks, the failing step lists every check with its outcome, and the
/// steps after it were skipped. `pages` is what the paginated step received.
fn expected(contract: &Value, failing: Option<(&str, &[Failed])>, pages: Option<u64>) -> Value {
    let mut steps = Vec::new();
    let mut reached = true;
    for step in contract["steps"].as_array().unwrap() {
        let id = step["id"].as_str().unwrap();
        let mut entry = Map::new();
        entry.insert("id".to_owned(), json!(id));
        entry.insert("duration_ms".to_owned(), json!("N"));
        entry.insert("reason".to_owned(), Value::Null);
        if !reached {
            entry.insert("status".to_owned(), json!("skipped"));
            entry.insert("assertions".to_owned(), json!([]));
            steps.push(Value::Object(entry));
            continue;
        }
        let failures = failing
            .filter(|(at, _)| *at == id)
            .map(|(_, failed)| failed);
        let declared = step["assertions"].as_array().unwrap().iter().enumerate();
        let checks = declared.map(|(index, assertion)| {
            let reason = failures
                .and_then(|failed| failed.iter().find(|(at, _)| *at == index))
                .map(|(_, reason)| *reason);
            let mut check = Map::new();
            check.insert("operator".to_owned(), assertion["op"].clone());
            if let Some(pointer) = assertion.get("pointer") {
                check.insert("pointer".to_owned(), pointer.clone());
            }
            let outcome = if reason.is_some() { "failed" } else { "passed" };
            check.insert("outcome".to_owned(), json!(outcome));
            check.insert("reason".to_owned(), json!(reason));
            Value::Object(check)
        });
        entry.insert("assertions".to_owned(), checks.collect());
        if step.get("paginate").is_some() {
            entry.insert("pages".to_owned(), json!(pages.expect("a page count")));
        }
        let status = if failures.is_some() {
            reached = false;
            "assertion_failed"
        } else {
            "passed"
        };
        entry.insert("status".to_owned(), json!(status));
        steps.push(Value::Object(entry));
    }
    assert_eq!(failing.is_some(), !reached, "the failing step exists");
    json!({
        "schema_version": 1,
        "run_id": "ID",
        "contract_id": contract["id"],
        "contract_sha256": "DIGEST",
        "started_at": "TIME",
        "runner_version": RUNNER_VERSION,
        "environment": "local-demo",
        "duration_ms": "N",
        "status": if failing.is_some() { "assertion_failed" } else { "passed" },
        "reason": null,
        "steps": steps
    })
}

/// The step and the checks that each fault makes fail, and the pages the
/// pagination contract receives under it.
fn failing(fault: GithubFault, name: &str) -> Option<(&'static str, &'static [Failed])> {
    match (fault, name) {
        (GithubFault::TitleDrift, ROUNDTRIP) => Some(("retrieve", &[(4, DIFFERS), (5, DIFFERS)])),
        (GithubFault::LabelDuplicates, LABELS) => Some(("label-again", &[(1, TWICE)])),
        (GithubFault::CommentCountDrift, COMMENTS) => Some(("comments", &[(2, COUNT)])),
        (GithubFault::PageGap, PAGINATION) => Some(("paged", &[(1, COUNT)])),
        _ => None,
    }
}

fn pages(fault: GithubFault, name: &str) -> Option<u64> {
    match (fault, name) {
        // Two items, then an empty page: the third item is on no page.
        (GithubFault::PageGap, PAGINATION) => Some(2),
        // Two items, one item, then the empty page that ends the list.
        (_, PAGINATION) => Some(3),
        _ => None,
    }
}

/// A JSON run against `origin`. Checks the exit code and that the output is
/// one ASCII line without the token or the origin.
fn json_run(contract: &str, origin: &str, token: Option<&str>, code: i32) -> Value {
    let output = briven(
        &[
            "run",
            contract,
            "--base-url",
            origin,
            "--allow-env",
            TOKEN_ENV,
            "--format",
            "json",
        ],
        token,
    );
    let raw = stdout(&output);
    assert_eq!(output.status.code(), Some(code), "{contract}: {raw}");
    assert!(output.stderr.is_empty());
    assert_eq!(raw.lines().count(), 1);
    assert!(raw.is_ascii() && raw.ends_with('\n'));
    assert!(!raw.contains(origin));
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        assert_absent(&output, token, contract);
    }
    serde_json::from_str(&raw).unwrap()
}

/// A text run against `origin`, with the duration replaced.
fn text_run(contract: &str, origin: &str, token: Option<&str>, code: i32) -> String {
    let args = [
        "run",
        contract,
        "--base-url",
        origin,
        "--allow-env",
        TOKEN_ENV,
    ];
    let output = briven(&args, token);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(code), "{contract}: {text}");
    assert!(output.stderr.is_empty());
    assert!(!text.contains(origin));
    assert!(text.is_ascii() && text.ends_with('\n') && !text.contains('\r'));
    if let Some(token) = token.filter(|token| !token.is_empty()) {
        assert_absent(&output, token, contract);
    }
    timeless(&text)
}

/// The run line with its duration replaced, so a whole result can be compared.
fn timeless(text: &str) -> String {
    let lines = text.lines().map(|line| match line.rsplit_once(" in ") {
        Some((head, time)) if line.starts_with("run: ") && time.ends_with(" ms") => {
            let digits = time.trim_end_matches(" ms");
            assert!(digits.bytes().all(|byte| byte.is_ascii_digit()), "{line}");
            format!("{head} in N ms")
        }
        _ => line.to_owned(),
    });
    lines.map(|line| line + "\n").collect()
}

fn https_built() -> bool {
    let help = stdout(&briven(&["--help"], None));
    assert!(help.contains("Remote HTTPS in this build: "));
    help.contains("Remote HTTPS in this build: available")
}

/// A file or a folder in Cargo's test temp directory, removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn path(label: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("briven-github-{label}-{}-{unique}", std::process::id());
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
    }

    fn contract(label: &str, contract: &Value) -> Self {
        let path = Self::path(label).with_extension("contract.json");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(contract.to_string().as_bytes()).unwrap();
        Self(path)
    }

    /// A folder that does not exist yet.
    fn folder(label: &str) -> Self {
        let path = Self::path(label);
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn as_str(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = std::fs::remove_dir_all(&self.0);
        } else {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

// ---------------------------------------------------------------------------
// The pack against the fixture
// ---------------------------------------------------------------------------

#[test]
fn validate_describes_what_a_run_of_each_pack_contract_would_reach_and_read() {
    let head = |id: &str, steps: usize, requests: usize| {
        format!(
            "valid: contract `{id}` with {steps} step(s)\n\
             \x20 format: v2\n\
             \x20 target: remote, https://api.github.com (a run needs --allow-host api.github.com)\n\
             \x20 secret: bearer token from environment variable GITHUB_TOKEN \
             (a run needs --allow-env GITHUB_TOKEN)\n\
             \x20 headers: accept, user-agent, x-github-api-version\n\
             \x20 requests: at most {requests}\n\
             \x20 steps:\n"
        )
    };
    let repository = "/repos/{owner}/briven-contract-test";
    let expected = [
        (
            ROUNDTRIP,
            head("github-issue-roundtrip", 3, 3),
            format!(
                "\x20   user: GET /user\n\
                 \x20   create: POST {repository}/issues\n\
                 \x20   retrieve: GET {repository}/issues/{{number}}\n"
            ),
        ),
        (
            LABELS,
            head("github-label-idempotency", 6, 6),
            format!(
                "\x20   user: GET /user\n\
                 \x20   create: POST {repository}/issues\n\
                 \x20   label-first: POST {repository}/issues/{{number}}/labels\n\
                 \x20   label-again: POST {repository}/issues/{{number}}/labels\n\
                 \x20   labels: GET {repository}/issues/{{number}}/labels\n\
                 \x20   issue: GET {repository}/issues/{{number}}\n"
            ),
        ),
        (
            COMMENTS,
            head("github-comment-count", 7, 7),
            format!(
                "\x20   user: GET /user\n\
                 \x20   create: POST {repository}/issues\n\
                 \x20   comment-a: POST {repository}/issues/{{number}}/comments\n\
                 \x20   comment-b: POST {repository}/issues/{{number}}/comments\n\
                 \x20   comment-c: POST {repository}/issues/{{number}}/comments\n\
                 \x20   issue: GET {repository}/issues/{{number}}\n\
                 \x20   comments: GET {repository}/issues/{{number}}/comments\n"
            ),
        ),
        (
            PAGINATION,
            head("github-issue-pagination", 8, 12),
            format!(
                "\x20   user: GET /user\n\
                 \x20   anchor: POST {repository}/issues\n\
                 \x20   label: POST {repository}/labels\n\
                 \x20   issue-a: POST {repository}/issues\n\
                 \x20   issue-b: POST {repository}/issues\n\
                 \x20   issue-c: POST {repository}/issues\n\
                 \x20   one-page: GET {repository}/issues\n\
                 \x20   paged: GET {repository}/issues (up to 5 pages)\n"
            ),
        ),
    ];
    for (name, head, steps) in expected {
        // Validation names the variable and never reads it: set, unset or
        // holding something that no run would accept.
        for token in [Some(PLANTED), None, Some("not a token")] {
            let output = briven(&["validate", &pack(name)], token);
            assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
            assert!(output.stderr.is_empty());
            assert_eq!(stdout(&output), format!("{head}{steps}"), "{name}");
            assert_absent(&output, PLANTED, name);
        }
    }
}

/// What every contract of the pack declares, read from the files themselves:
/// one host, one variable, three headers, GET and POST only, and no step
/// that could reach another repository.
#[test]
fn every_pack_contract_declares_githubs_host_and_the_same_three_headers() {
    let headers = json!([
        {"name": "Accept", "value": "application/vnd.github+json"},
        {"name": "User-Agent", "value": "briven-contract-check"},
        {"name": "X-GitHub-Api-Version", "value": "2022-11-28"}
    ]);
    let mut ids = Vec::new();
    for name in CONTRACTS {
        let contract = contract_at(&pack(name));
        assert_eq!(contract["version"], 2, "{name}");
        assert_eq!(contract["target"], "remote", "{name}");
        assert_eq!(contract["allow_hosts"], json!([HOST]), "{name}");
        let auth = json!({"scheme": "bearer", "token": {"env": TOKEN_ENV}});
        assert_eq!(contract["auth"], auth, "{name}");
        let allowed = json!(["Accept", "User-Agent", "X-GitHub-Api-Version"]);
        assert_eq!(contract["allow_headers"], allowed, "{name}");
        ids.push(contract["id"].as_str().unwrap().to_owned());
        let steps = contract["steps"].as_array().unwrap();
        // The first step asks who the token belongs to; every other path is
        // inside that user's test repository.
        assert_eq!(steps[0]["method"], "GET", "{name}");
        assert_eq!(steps[0]["path"], "/user", "{name}");
        for (index, step) in steps.iter().enumerate() {
            let id = step["id"].as_str().unwrap();
            assert_eq!(step["headers"], headers, "{name} {id}");
            let method = step["method"].as_str().unwrap();
            assert!(["GET", "POST"].contains(&method), "{name} {id}");
            let path = step["path"].as_str().unwrap();
            if index > 0 {
                let inside = path.strip_prefix("/repos/{owner}/briven-contract-test/");
                assert!(inside.is_some(), "{name} {id}: {path}");
                let owner = json!({"name": "owner", "from": {"step": "user", "pointer": "/login"}});
                assert_eq!(step["path_params"][0], owner, "{name} {id}");
            }
        }
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), CONTRACTS.len(), "each contract has its own id");
}

/// What each contract of the pack sends and checks, step by step: the
/// request line, then every member that shapes the request, then every
/// assertion, each as the contract file has it (as compact JSON with sorted
/// keys). The headers are the same on every step and have a test of their
/// own above.
///
/// The other tests of this file take a contract's steps and assertions from
/// the contract file, so they would pass a contract that had lost a check.
/// This list is written out by hand and is what the pack's README describes:
/// a contract and this list change together or this test fails.
const OUTLINES: [(&str, &str); 4] = [
    (
        ROUNDTRIP,
        r#"user: GET /user
  check {"expected":200,"op":"status_is"}
  check {"op":"json_exists","pointer":"/login"}
create: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"body":"Created by a Briven contract run. It can be closed.","title":"Briven contract check: issue round trip"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"op":"json_exists","pointer":"/id"}
  check {"op":"json_exists","pointer":"/node_id"}
  check {"expected":"Briven contract check: issue round trip","op":"json_equals","pointer":"/title"}
  check {"expected":"Created by a Briven contract run. It can be closed.","op":"json_equals","pointer":"/body"}
  check {"expected":"open","op":"json_equals","pointer":"/state"}
retrieve: GET /repos/{owner}/briven-contract-test/issues/{number}
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  check {"expected":200,"op":"status_is"}
  check {"from":{"pointer":"/number","step":"create"},"op":"json_equals_capture","pointer":"/number"}
  check {"from":{"pointer":"/id","step":"create"},"op":"json_equals_capture","pointer":"/id"}
  check {"from":{"pointer":"/node_id","step":"create"},"op":"json_equals_capture","pointer":"/node_id"}
  check {"from":{"pointer":"/title","step":"create"},"op":"json_equals_capture","pointer":"/title"}
  check {"expected":"Briven contract check: issue round trip","op":"json_equals","pointer":"/title"}
  check {"from":{"pointer":"/body","step":"create"},"op":"json_equals_capture","pointer":"/body"}
  check {"expected":"open","op":"json_equals","pointer":"/state"}
"#,
    ),
    (
        LABELS,
        r#"user: GET /user
  check {"expected":200,"op":"status_is"}
  check {"op":"json_exists","pointer":"/login"}
create: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"body":"Created by a Briven contract run. It can be closed.","title":"Briven contract check: label idempotency"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"expected_count":0,"key":"/name","op":"json_items_unique","pointer":"/labels"}
label-first: POST /repos/{owner}/briven-contract-test/issues/{number}/labels
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  json {"labels":["briven-contract-check"]}
  check {"expected":200,"op":"status_is"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":""}
  check {"expected":"briven-contract-check","op":"json_equals","pointer":"/0/name"}
label-again: POST /repos/{owner}/briven-contract-test/issues/{number}/labels
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  json {"labels":["briven-contract-check"]}
  check {"expected":200,"op":"status_is"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":""}
  check {"expected":"briven-contract-check","op":"json_equals","pointer":"/0/name"}
  check {"from":{"pointer":"/0/id","step":"label-first"},"op":"json_equals_capture","pointer":"/0/id"}
labels: GET /repos/{owner}/briven-contract-test/issues/{number}/labels
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  query [{"name":"per_page","value":"100"}]
  check {"expected":200,"op":"status_is"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":""}
  check {"expected":"briven-contract-check","op":"json_equals","pointer":"/0/name"}
issue: GET /repos/{owner}/briven-contract-test/issues/{number}
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  check {"expected":200,"op":"status_is"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":"/labels"}
  check {"expected":"briven-contract-check","op":"json_equals","pointer":"/labels/0/name"}
"#,
    ),
    (
        COMMENTS,
        r#"user: GET /user
  check {"expected":200,"op":"status_is"}
  check {"op":"json_exists","pointer":"/login"}
create: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"body":"Created by a Briven contract run. It can be closed.","title":"Briven contract check: comment count"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"expected":0,"op":"json_equals","pointer":"/comments"}
comment-a: POST /repos/{owner}/briven-contract-test/issues/{number}/comments
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  json {"body":"Briven contract check: comment A"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/id"}
  check {"expected":"Briven contract check: comment A","op":"json_equals","pointer":"/body"}
comment-b: POST /repos/{owner}/briven-contract-test/issues/{number}/comments
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  json {"body":"Briven contract check: comment B"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/id"}
  check {"expected":"Briven contract check: comment B","op":"json_equals","pointer":"/body"}
comment-c: POST /repos/{owner}/briven-contract-test/issues/{number}/comments
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  json {"body":"Briven contract check: comment C"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/id"}
  check {"expected":"Briven contract check: comment C","op":"json_equals","pointer":"/body"}
issue: GET /repos/{owner}/briven-contract-test/issues/{number}
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  check {"expected":200,"op":"status_is"}
  check {"op":"json_exists","pointer":"/comments"}
comments: GET /repos/{owner}/briven-contract-test/issues/{number}/comments
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"},{"from":{"pointer":"/number","step":"create"},"name":"number"}]
  query [{"name":"per_page","value":"100"}]
  check {"expected":200,"op":"status_is"}
  check {"expected_count":3,"key":"/id","op":"json_items_unique","pointer":""}
  check {"count_from":{"pointer":"/comments","step":"issue"},"key":"/id","op":"json_items_unique","pointer":""}
"#,
    ),
    (
        PAGINATION,
        r#"user: GET /user
  check {"expected":200,"op":"status_is"}
  check {"op":"json_exists","pointer":"/login"}
anchor: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"body":"Created by a Briven contract run. Its node ID names the label of this run. It can be closed.","title":"Briven contract check: pagination anchor"}
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/node_id"}
label: POST /repos/{owner}/briven-contract-test/labels
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"color":"ededed","description":"Briven contract check: one pagination run","name":"replaced-by-the-anchor-node-id"}
  json_set [{"from":{"pointer":"/node_id","step":"anchor"},"pointer":"/name"}]
  check {"expected":201,"op":"status_is"}
  check {"from":{"pointer":"/node_id","step":"anchor"},"op":"json_equals_capture","pointer":"/name"}
issue-a: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"labels":["replaced-by-the-label-of-this-run"],"title":"Briven contract check: pagination A"}
  json_set [{"from":{"pointer":"/name","step":"label"},"pointer":"/labels/0"}]
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":"/labels"}
  check {"from":{"pointer":"/name","step":"label"},"op":"json_equals_capture","pointer":"/labels/0/name"}
issue-b: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"labels":["replaced-by-the-label-of-this-run"],"title":"Briven contract check: pagination B"}
  json_set [{"from":{"pointer":"/name","step":"label"},"pointer":"/labels/0"}]
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":"/labels"}
  check {"from":{"pointer":"/name","step":"label"},"op":"json_equals_capture","pointer":"/labels/0/name"}
issue-c: POST /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  json {"labels":["replaced-by-the-label-of-this-run"],"title":"Briven contract check: pagination C"}
  json_set [{"from":{"pointer":"/name","step":"label"},"pointer":"/labels/0"}]
  check {"expected":201,"op":"status_is"}
  check {"op":"json_exists","pointer":"/number"}
  check {"expected_count":1,"key":"/name","op":"json_items_unique","pointer":"/labels"}
  check {"from":{"pointer":"/name","step":"label"},"op":"json_equals_capture","pointer":"/labels/0/name"}
one-page: GET /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  query [{"from":{"pointer":"/name","step":"label"},"name":"labels"},{"name":"state","value":"all"},{"name":"per_page","value":"100"}]
  check {"expected":200,"op":"status_is"}
  check {"expected_count":3,"key":"/number","op":"json_items_unique","pointer":""}
paged: GET /repos/{owner}/briven-contract-test/issues
  path_params [{"from":{"pointer":"/login","step":"user"},"name":"owner"}]
  query [{"from":{"pointer":"/name","step":"label"},"name":"labels"},{"name":"state","value":"all"},{"name":"per_page","value":"2"}]
  paginate {"cursor":{"page_number":{"items":""}},"cursor_param":"page","max_pages":5}
  check {"expected":200,"op":"status_is"}
  check {"expected_count":3,"key":"/number","op":"json_items_unique","pointer":""}
"#,
    ),
];

/// The outline of a contract in the form [`OUTLINES`] is written in.
fn outline(contract: &Value) -> String {
    const SHAPING: [&str; 5] = ["path_params", "query", "json", "json_set", "paginate"];
    let mut out = String::new();
    for step in contract["steps"].as_array().expect("steps") {
        let step = step.as_object().expect("a step is an object");
        let text = |key: &str| step[key].as_str().expect("text");
        let (id, method, path) = (text("id"), text("method"), text("path"));
        out.push_str(&format!("{id}: {method} {path}\n"));
        for key in step.keys() {
            let known = ["id", "method", "path", "headers", "assertions"].contains(&key.as_str())
                || SHAPING.contains(&key.as_str());
            assert!(
                known,
                "step {id} has a member this outline leaves out: {key}"
            );
        }
        for key in SHAPING {
            if let Some(value) = step.get(key) {
                out.push_str(&format!("  {key} {value}\n"));
            }
        }
        for assertion in step["assertions"].as_array().expect("assertions") {
            out.push_str(&format!("  check {assertion}\n"));
        }
    }
    out
}

#[test]
fn the_pack_sends_and_checks_exactly_what_is_written_out_here() {
    for (name, expected) in OUTLINES {
        let contract = contract_at(&pack(name));
        let actual = outline(&contract);
        // Line by line, so that a difference names the line.
        let (actual, expected): (Vec<&str>, Vec<&str>) =
            (actual.lines().collect(), expected.lines().collect());
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn the_pack_passes_when_healthy_and_each_contract_fails_only_under_its_own_fault() {
    let mut failed = 0;
    for fault in FAULTS {
        let fixture = Fixture::start(fault);
        for name in CONTRACTS {
            let failing = failing(fault, name);
            let code = i32::from(failing.is_some());
            let report = json_run(&pack(name), &fixture.origin(), Some(PLANTED), code);
            failed += usize::from(report["status"] == "assertion_failed");
            // The whole document: a result has no field for anything else.
            let contract = contract_at(&pack(name));
            assert_eq!(
                normalized(report),
                expected(&contract, failing, pages(fault, name)),
                "{fault:?} {name}"
            );
        }
    }
    // Counted from the results of the 20 runs, not from the table of faults.
    assert_eq!(failed, 4, "each fault fails one contract");
}

#[test]
fn each_fault_is_reported_at_the_assertion_that_caught_it() {
    let text = |fault: GithubFault, name: &str, code: i32| {
        let fixture = Fixture::start(fault);
        text_run(&pack(name), &fixture.origin(), Some(PLANTED), code)
    };
    // Healthy: one line per step, pages shown for the paginated step, and not
    // a character more.
    let healthy = [
        (
            ROUNDTRIP,
            "user: passed\n\
             create: passed\n\
             retrieve: passed\n\
             run: passed in N ms\n",
        ),
        (
            LABELS,
            "user: passed\n\
             create: passed\n\
             label-first: passed\n\
             label-again: passed\n\
             labels: passed\n\
             issue: passed\n\
             run: passed in N ms\n",
        ),
        (
            COMMENTS,
            "user: passed\n\
             create: passed\n\
             comment-a: passed\n\
             comment-b: passed\n\
             comment-c: passed\n\
             issue: passed\n\
             comments: passed\n\
             run: passed in N ms\n",
        ),
        (
            PAGINATION,
            "user: passed\n\
             anchor: passed\n\
             label: passed\n\
             issue-a: passed\n\
             issue-b: passed\n\
             issue-c: passed\n\
             one-page: passed\n\
             paged: passed (3 pages)\n\
             run: passed in N ms\n",
        ),
    ];
    for (name, expected) in healthy {
        assert_eq!(text(GithubFault::None, name, 0), expected, "{name}");
    }

    // The same status and shape, one character less in the retrieved title:
    // the comparison with the created issue and the one with the literal
    // both see it.
    let expected = "user: passed\n\
        create: passed\n\
        retrieve: assertion_failed\n\
        \x20 json_equals_capture \"/title\": value differs from the expected value\n\
        \x20 json_equals \"/title\": value differs from the expected value\n\
        run: assertion_failed in N ms\n";
    assert_eq!(text(GithubFault::TitleDrift, ROUNDTRIP, 1), expected);

    // The second request for the same label puts it on the issue twice.
    let expected = "user: passed\n\
        create: passed\n\
        label-first: passed\n\
        label-again: assertion_failed\n\
        \x20 json_items_unique \"\": an item appears more than once\n\
        labels: skipped\n\
        issue: skipped\n\
        run: assertion_failed in N ms\n";
    assert_eq!(text(GithubFault::LabelDuplicates, LABELS, 1), expected);

    // Three comments are listed, each once, which the first count confirms;
    // the issue's own count says otherwise.
    let expected = "user: passed\n\
        create: passed\n\
        comment-a: passed\n\
        comment-b: passed\n\
        comment-c: passed\n\
        issue: passed\n\
        comments: assertion_failed\n\
        \x20 json_items_unique \"\": item count differs from the expected count\n\
        run: assertion_failed in N ms\n";
    assert_eq!(text(GithubFault::CommentCountDrift, COMMENTS, 1), expected);

    // One page holds all three issues; in pages of two one is lost, and no
    // page repeats an item, so only the count gives it away.
    let expected = "user: passed\n\
        anchor: passed\n\
        label: passed\n\
        issue-a: passed\n\
        issue-b: passed\n\
        issue-c: passed\n\
        one-page: passed\n\
        paged: assertion_failed (2 pages)\n\
        \x20 json_items_unique \"\": item count differs from the expected count\n\
        run: assertion_failed in N ms\n";
    assert_eq!(text(GithubFault::PageGap, PAGINATION, 1), expected);
}

#[test]
fn the_pack_can_be_rerun_against_the_same_instance() {
    // Nothing a run leaves behind gets in the way of the next one: each run
    // makes its own issues, and the pagination contract its own label.
    let fixture = Fixture::start(GithubFault::None);
    let mut digests = Vec::new();
    for round in 0..3 {
        for name in CONTRACTS {
            let report = json_run(&pack(name), &fixture.origin(), Some(PLANTED), 0);
            assert_eq!(report["status"], "passed", "round {round} {name}");
            digests.push(report["contract_sha256"].as_str().unwrap().to_owned());
        }
    }
    // The digest is the file's: the same in every round, another per contract.
    assert_eq!(digests[..4], digests[4..8]);
    assert_eq!(digests[..4], digests[8..]);
    let mut distinct = digests[..4].to_vec();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 4);
}

// ---------------------------------------------------------------------------
// The token and where it may go
// ---------------------------------------------------------------------------

/// Text and JSON output of a run that must be rejected with `reason`.
fn assert_rejected(args: &[&str], token: Option<&str>, reason: &str) {
    let mut text_args = vec!["run"];
    text_args.extend(args);
    let output = briven(&text_args, token);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(2), "{args:?}: {text}");
    assert!(output.stderr.is_empty());
    // Two lines, both fixed: the reason and the hint that belongs to it.
    let rejection = Rejection::ALL.iter().find(|r| r.reason() == reason);
    let rejection = rejection.unwrap_or_else(|| panic!("{reason} is not a rejection"));
    let expected = format!(
        "run: invalid ({reason}) in N ms\n  hint: {}\n",
        rejection.hint()
    );
    assert_eq!(timeless(&text), expected);

    text_args.extend(["--format", "json"]);
    let json = briven(&text_args, token);
    assert_eq!(json.status.code(), Some(2));
    assert!(json.stderr.is_empty());
    let report: Value = serde_json::from_str(&stdout(&json)).unwrap();
    // A refused run has no contract, no host and no step in its result.
    let expected = json!({
        "schema_version": 1,
        "run_id": "ID",
        "contract_id": null,
        "contract_sha256": "DIGEST",
        "started_at": "TIME",
        "runner_version": RUNNER_VERSION,
        "environment": "local-demo",
        "duration_ms": "N",
        "status": "invalid",
        "reason": reason,
        "steps": []
    });
    assert_eq!(normalized(report), expected, "{args:?}");
    for output in [&output, &json] {
        if let Some(token) = token.filter(|token| !token.is_empty()) {
            assert_absent(output, token, reason);
        }
    }
}

/// A loopback listener that a refused run must never connect to.
struct Untouched(TcpListener);

impl Untouched {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn origin(&self) -> String {
        format!("http://{}", self.0.local_addr().unwrap())
    }

    fn assert_untouched(&self) {
        assert_eq!(
            self.0.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "a refused run connected"
        );
    }
}

/// A contract with `auth` that names the pack's variable and declares `host`,
/// or no host at all.
fn other_contract(host: Option<&str>) -> Value {
    let mut contract = json!({
        "version": 2,
        "id": "another-api",
        "auth": {"scheme": "bearer", "token": {"env": TOKEN_ENV}},
        "steps": [{"id": "whoami", "method": "GET", "path": "/whoami",
                   "assertions": [{"op": "status_is", "expected": 200}]}]
    });
    match host {
        Some(host) => {
            contract["target"] = json!("remote");
            contract["allow_hosts"] = json!([host]);
        }
        None => contract["target"] = json!("local-demo"),
    }
    contract
}

#[test]
fn the_pack_sends_nothing_but_a_github_token_that_the_command_line_confirms() {
    let listener = Untouched::new();
    let origin = listener.origin();
    let rest = "PLANTEDsecretVALUEq7Xw8Zk9Jy";
    let long = format!("{PLANTED}{}", "x".repeat(500));
    let live = format!("{}PLANTED_live_secretVALUE", concat!("gh", "p_"));
    let stripe_shaped = format!("{}{rest}", concat!("sk_", "test_"));
    let upper = format!("{}{rest}", concat!("GH", "P_"));
    let near = format!("{}{rest}", concat!("gh", "x_"));
    let behind = format!("x{}{rest}", concat!("gh", "p_"));
    let inside = format!("user:{}{rest}", concat!("github", "_pat_"));
    let spaced = format!("{}PLANTED secretVALUE", concat!("gh", "p_"));
    let cases = [
        (None, NOT_SET),
        (Some(""), NOT_SET),
        (Some(live.as_str()), LIVE),
        // Not a token of GitHub's: a key of another provider, a word, the
        // prefix in another letter case, a near miss, and a token further in.
        (Some(stripe_shaped.as_str()), NOT_A_TOKEN),
        (Some(rest), NOT_A_TOKEN),
        (Some(upper.as_str()), NOT_A_TOKEN),
        (Some(near.as_str()), NOT_A_TOKEN),
        (Some(behind.as_str()), NOT_A_TOKEN),
        (Some(inside.as_str()), NOT_A_TOKEN),
        (Some(spaced.as_str()), "secret value unusable"),
        (Some(long.as_str()), "secret value unusable"),
    ];
    for (token, reason) in cases {
        for name in [ROUNDTRIP, PAGINATION] {
            let contract = pack(name);
            let args = [
                contract.as_str(),
                "--base-url",
                origin.as_str(),
                "--allow-env",
                TOKEN_ENV,
            ];
            assert_rejected(&args, token, reason);
        }
    }
    // The variable is read only when the command line names it.
    for name in CONTRACTS {
        let contract = pack(name);
        let unconfirmed = [contract.as_str(), "--base-url", origin.as_str()];
        assert_rejected(&unconfirmed, Some(PLANTED), NOT_CONFIRMED);
        let another = [
            contract.as_str(),
            "--base-url",
            origin.as_str(),
            "--allow-env",
            OTHER_ENV,
        ];
        assert_rejected(&another, Some(PLANTED), NOT_CONFIRMED);
    }
    listener.assert_untouched();
}

/// GitHub's six token prefixes are written out in three crates: in the
/// contract reader's rule against literal credentials, in the runner's rule
/// for where a token may go, and in the fixture's check of the bearer token.
/// One made-up token of each kind goes through all three here, so a prefix
/// that one of them lost fails this test. The runner's other use of the
/// list, a token given to a contract for another host, is the next test.
#[test]
fn each_of_the_six_token_kinds_is_known_to_the_reader_the_runner_and_the_fixture() {
    let fixture = Fixture::start(GithubFault::None);
    let rest = "PLANTEDsecretVALUEq7Xw8Zk9Jy";
    for kind in ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        let token = format!("{kind}{rest}");
        // The runner takes it as a token for GitHub's host, and the fixture
        // accepts it as the bearer token of every request.
        let report = json_run(&pack(ROUNDTRIP), &fixture.origin(), Some(&token), 0);
        assert_eq!(report["status"], "passed", "{kind}");
        // The reader refuses a contract that holds it, without repeating it.
        let mut contract = contract_at(&pack(ROUNDTRIP));
        contract["steps"][1]["json"]["body"] = json!(token);
        let file = Temp::contract("literal", &contract);
        let output = briven(&["validate", file.as_str()], None);
        assert_eq!(output.status.code(), Some(2), "{kind}");
        assert!(output.stdout.is_empty(), "{kind}");
        let issue = "  - field /steps/1/json: literal value looks like a credential";
        let shown = stderr(&output);
        assert!(shown.contains(issue), "{kind}: {shown}");
        assert_absent(&output, &token, kind);
    }
}

#[test]
fn a_github_token_is_sent_by_no_contract_but_one_for_githubs_host() {
    let listener = Untouched::new();
    let origin = listener.origin();
    let rest = "PLANTEDsecretVALUEq7Xw8Zk9Jy";
    let kinds = ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
    let mut tokens: Vec<String> = kinds.iter().map(|kind| format!("{kind}{rest}")).collect();
    // A longer value that holds a token, as a clone URL or a settings file does.
    tokens.push(format!(
        "https://x-access-token:{}{rest}@git.example/o/r",
        concat!("gh", "s_")
    ));
    tokens.push(format!("user:{}{rest}", concat!("github", "_pat_")));
    tokens.push(format!("{{\"token\":\"{}{rest}\"}}", concat!("gh", "o_")));
    // Right after a letter or a digit, as behind a percent-encoded mark.
    tokens.push(format!("x{}{rest}", concat!("gh", "p_")));
    tokens.push(format!(
        "https%3A%2F%2Fx-access-token%3A{}{rest}%40git.example",
        concat!("gh", "u_")
    ));
    let hosts = [
        Some("api.example.com"),
        Some("github.com"),
        Some("uploads.github.com"),
        Some("api.github.com.evil.example"),
        None,
    ];
    for token in &tokens {
        for host in hosts {
            let contract = Temp::contract("elsewhere", &other_contract(host));
            let args = [
                contract.as_str(),
                "--base-url",
                origin.as_str(),
                "--allow-env",
                TOKEN_ENV,
            ];
            assert_rejected(&args, Some(token), TOKEN_ELSEWHERE);
        }
        // A contract for Stripe's host asks for a key of its own kind.
        for name in ["payment-intent-amount", "invoice-total"] {
            let contract = format!("{STRIPE_PACK}/{name}.contract.json");
            let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
            command
                .args(["run", &contract, "--base-url", &origin])
                .args(["--allow-env", "STRIPE_TEST_KEY"])
                .env("STRIPE_TEST_KEY", token);
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(2), "{name}");
            assert!(output.stderr.is_empty());
            let line = format!("run: invalid ({NOT_A_TEST_KEY}) in ");
            assert!(stdout(&output).starts_with(&line), "{}", stdout(&output));
            assert_absent(&output, token, name);
        }
    }
    listener.assert_untouched();
}

#[test]
fn a_remote_run_of_the_pack_needs_githubs_host_confirmed_by_name() {
    for name in CONTRACTS {
        let contract = pack(name);
        let contract = contract.as_str();
        let allow_env = ["--allow-env", TOKEN_ENV];
        // The default stays loopback-only: no flag means no request at all.
        let mut args = vec![contract];
        args.extend(allow_env);
        assert_rejected(&args, Some(PLANTED), "remote host not confirmed");
        for host in [
            "github.com",
            "api.github.dev",
            "api.stripe.com",
            "example.com",
        ] {
            let mut args = vec![contract, "--allow-host", host];
            args.extend(allow_env);
            assert_rejected(&args, Some(PLANTED), "remote host not confirmed");
        }
        for host in [
            "https://api.github.com",
            "api.github.com:443",
            "API.GITHUB.COM",
            "api.github.com/user",
            "*.github.com",
        ] {
            let mut args = vec![contract, "--allow-host", host];
            args.extend(allow_env);
            assert_rejected(&args, Some(PLANTED), "invalid allowed host");
        }
        // A mock and the real host cannot be combined.
        let mut args = vec![
            contract,
            "--base-url",
            "http://127.0.0.1:8089",
            "--allow-host",
            HOST,
        ];
        args.extend(allow_env);
        assert_rejected(&args, Some(PLANTED), "conflicting destination options");
        // --base-url is a literal loopback origin, never GitHub's.
        for origin in ["https://api.github.com", "http://api.github.com"] {
            let mut args = vec![contract, "--base-url", origin];
            args.extend(allow_env);
            assert_rejected(&args, Some(PLANTED), "forbidden origin");
        }
    }
    if https_built() {
        // An HTTPS build would contact GitHub from here on; tests stay on loopback.
        return;
    }
    // Without the https feature the confirmed host is refused before the
    // token is read: unset, set or unusable, the reason is the transport.
    let contract = pack(ROUNDTRIP);
    for token in [None, Some(PLANTED), Some("not a token")] {
        let args = [
            contract.as_str(),
            "--allow-host",
            HOST,
            "--allow-env",
            TOKEN_ENV,
        ];
        assert_rejected(&args, token, "remote transport unavailable");
    }
}

/// Accepts one connection and reads one request head.
fn accept_request(listener: &TcpListener) -> Option<(TcpStream, String)> {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) => panic!("accept failed: {error}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    let mut byte = [0; 1];
    while !request.ends_with(b"\r\n\r\n") {
        assert_eq!(socket.read(&mut byte).unwrap(), 1);
        request.push(byte[0]);
    }
    Some((socket, String::from_utf8(request).unwrap()))
}

/// Answers the first request on a loopback port with `status` and a body
/// made from the request's token, then waits a moment for a second request.
/// Returns the head of every request that arrived.
fn one_answer(status: &'static str, body: fn(&str) -> String) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut seen = Vec::new();
        let Some((mut socket, request)) = accept_request(&listener) else {
            return seen;
        };
        let authorization = request.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("authorization")
                .then(|| value.trim().to_owned())
        });
        let authorization = authorization.unwrap_or_default();
        let body = body(authorization.trim_start_matches("Bearer "));
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(response.as_bytes()).unwrap();
        drop(socket);
        seen.push(request);
        // A second request would arrive well within this time.
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok(_) => seen.push("a second request".to_owned()),
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        seen
    });
    (origin, thread)
}

/// Header lines of a request head as lowercase names with their values,
/// sorted, without `host`.
fn wire_headers(request: &str) -> Vec<(String, String)> {
    let head = request.split("\r\n\r\n").next().unwrap();
    let pairs = head.lines().skip(1).map(|line| {
        let (name, value) = line.split_once(':').unwrap();
        (name.to_ascii_lowercase(), value.trim().to_owned())
    });
    let mut headers: Vec<_> = pairs.filter(|(name, _)| name != "host").collect();
    headers.sort();
    headers
}

#[test]
fn the_first_request_of_each_contract_carries_the_token_as_the_bearer_token_only() {
    for name in CONTRACTS {
        // GitHub is remembered to answer a token it does not accept with 401
        // and a body like this one.
        let (origin, server) = one_answer("401 Unauthorized", |_| {
            r#"{"message":"Bad credentials","documentation_url":"https://docs.github.com/rest","status":"401"}"#
                .to_owned()
        });
        let text = text_run(&pack(name), &origin, Some(PLANTED), 1);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1, "{name}: one request, then nothing");
        let request = &requests[0];
        assert!(request.starts_with("GET /user HTTP/1.1\r\n"), "{request}");
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let expected = [
            pair("accept", "application/vnd.github+json"),
            pair("authorization", &format!("Bearer {PLANTED}")),
            pair("user-agent", "briven-contract-check"),
            pair("x-github-api-version", "2022-11-28"),
        ];
        assert_eq!(wire_headers(request), expected, "{name}");
        assert_eq!(request.matches(PLANTED).count(), 1);
        // A refused token is an ordinary failed check: the status differs.
        // Neither the status nor GitHub's message is printed.
        let first = format!("user: assertion_failed\n  status_is: {STATUS}\n");
        assert!(text.starts_with(&first), "{name}: {text}");
        assert!(text.ends_with("run: assertion_failed in N ms\n"), "{text}");
        assert!(!text.contains("401") && !text.contains("Bad credentials"));
    }
}

#[test]
fn a_login_that_is_the_token_is_not_sent_on_in_a_path() {
    // The owner of every later path is read from the first response. If that
    // response named the token as the login, the next request would carry it
    // in its URL.
    for name in CONTRACTS {
        for format in ["text", "json"] {
            let (origin, server) = one_answer("200 OK", |token| {
                json!({"login": token, "id": 1, "type": "User"}).to_string()
            });
            let contract = pack(name);
            let args = [
                "run",
                contract.as_str(),
                "--base-url",
                origin.as_str(),
                "--allow-env",
                TOKEN_ENV,
                "--format",
                format,
            ];
            let output = briven(&args, Some(PLANTED));
            let requests = server.join().unwrap();
            assert_eq!(requests.len(), 1, "{name}: the second request is not sent");
            assert_eq!(requests[0].matches(PLANTED).count(), 1);
            assert_eq!(output.status.code(), Some(3), "{}", stdout(&output));
            assert!(output.stderr.is_empty());
            assert_absent(&output, PLANTED, name);
            let shown = stdout(&output);
            assert!(!shown.contains(&origin));
            if format == "json" {
                let report: Value = serde_json::from_str(&shown).unwrap();
                assert_eq!(report["status"], "execution_error");
                assert_eq!(report["reason"], SECRET_OUTSIDE);
                assert_eq!(report["steps"][0]["status"], "passed");
                assert_eq!(report["steps"][1]["status"], "execution_error");
                assert_eq!(report["steps"][1]["reason"], SECRET_OUTSIDE);
                assert_eq!(report["steps"][1]["assertions"], json!([]));
            } else {
                let second = contract_at(&contract)["steps"][1]["id"].clone();
                let second = second.as_str().unwrap();
                let lines = format!("user: passed\n{second}: execution_error\n");
                assert!(shown.starts_with(&lines), "{shown}");
                let last = format!("run: execution_error ({SECRET_OUTSIDE}) in N ms\n");
                assert!(timeless(&shown).ends_with(&last), "{shown}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// History
// ---------------------------------------------------------------------------

#[test]
fn a_history_of_pack_runs_shows_the_change_and_holds_no_token() {
    let folder = Temp::folder("history");
    let contract = pack(LABELS);
    let saved_run = |origin: &str, token: &str, format: &str, code: i32| {
        let args = [
            "run",
            contract.as_str(),
            "--base-url",
            origin,
            "--allow-env",
            TOKEN_ENV,
            "--history",
            folder.as_str(),
            "--format",
            format,
        ];
        let output = briven(&args, Some(token));
        assert_eq!(output.status.code(), Some(code), "{}", stdout(&output));
        assert!(output.stderr.is_empty(), "{}", stderr(&output));
        assert_absent(&output, token, "a run with --history");
        stdout(&output)
    };
    let printed = {
        let fixture = Fixture::start(GithubFault::None);
        saved_run(&fixture.origin(), PLANTED, "json", 0)
    };
    {
        let fixture = Fixture::start(GithubFault::LabelDuplicates);
        saved_run(&fixture.origin(), PLANTED, "text", 1);
    }
    // A refused run is saved too, with one of the reasons this pack added.
    let stripe_shaped = format!("{}PLANTEDsecretVALUEq7Xw8Zk9Jy", concat!("sk_", "test_"));
    let listener = Untouched::new();
    saved_run(&listener.origin(), &stripe_shaped, "text", 2);
    listener.assert_untouched();

    // Three files, each one JSON document without the token, the variable's
    // name or an origin. The first is, byte for byte, what its run printed.
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    assert_eq!(files.len(), 3, "{files:?}");
    let mut contents = Vec::new();
    for file in &files {
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(name.ends_with(".json") && !name.starts_with('.'), "{name}");
        let content = std::fs::read_to_string(file).unwrap();
        for secret in [PLANTED, stripe_shaped.as_str(), OTHER_PLANTED] {
            absent_from(&format!("{name}\n{content}"), secret, "a history file");
        }
        for word in [TOKEN_ENV, OTHER_ENV, "127.0.0.1", "Bearer", "authorization"] {
            assert!(!content.contains(word), "a history file holds {word}");
        }
        assert_eq!(content.lines().count(), 1);
        contents.push(content);
    }
    assert_eq!(contents[0], printed);
    let saved: Vec<Value> = contents
        .iter()
        .map(|content| serde_json::from_str(content).unwrap())
        .collect();
    let contract = contract_at(&contract);
    assert_eq!(
        normalized(saved[0].clone()),
        expected(&contract, None, None)
    );
    let failing = failing(GithubFault::LabelDuplicates, LABELS);
    assert_eq!(
        normalized(saved[1].clone()),
        expected(&contract, failing, None)
    );
    assert_eq!(saved[2]["status"], "invalid");
    assert_eq!(saved[2]["reason"], NOT_A_TOKEN);
    assert_eq!(saved[2]["steps"], json!([]));

    // The report names the change and the refusal, in fixed words.
    let times: Vec<&str> = saved
        .iter()
        .map(|run| run["started_at"].as_str().unwrap())
        .collect();
    let report = briven(&["history", folder.as_str()], Some(PLANTED));
    assert_eq!(report.status.code(), Some(0), "{}", stderr(&report));
    assert!(report.stderr.is_empty());
    let expected = format!(
        "history: 3 result(s) read\n\
         \n\
         github-label-idempotency (local-demo): 2 run(s)\n\
         \x20 now: assertion_failed since {failed} (1 judged run(s))\n\
         \x20   failing step label-again:\n\
         \x20     assertion 2 (json_items_unique): an item appears more than once\n\
         \x20 changed at {failed}: passed -> assertion_failed (previous judged run {passed})\n\
         \x20   step label-again: passed -> assertion_failed\n\
         \x20     assertion 2 (json_items_unique): passed -> failed (an item appears more than once)\n\
         \x20 runs, newest first:\n\
         \x20   {failed}  assertion_failed\n\
         \x20   {passed}  passed\n\
         \n\
         not run: 1 result(s) without a contract id, newest first\n\
         \x20 {refused}  invalid ({NOT_A_TOKEN})  same file as contract github-label-idempotency\n",
        passed = times[0],
        failed = times[1],
        refused = times[2],
    );
    assert_eq!(stdout(&report), expected);
    for format in ["text", "json", "markdown"] {
        let args = ["history", folder.as_str(), "--format", format];
        let report = briven(&args, Some(PLANTED));
        assert_eq!(report.status.code(), Some(0), "{format}");
        assert!(report.stderr.is_empty());
        let shown = stdout(&report);
        for secret in [PLANTED, stripe_shaped.as_str()] {
            absent_from(&shown, secret, format);
        }
        assert!(!shown.contains(TOKEN_ENV), "{format}: the variable's name");
        assert!(shown.contains(NOT_A_TOKEN), "{format}: {shown}");
        assert!(!shown.contains("unrecognized"), "{format}: {shown}");
    }
}
