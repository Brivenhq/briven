//! End-to-end for contract format v2: the real `briven` binary, a credential
//! planted in its environment, and the Stripe-shaped fixture served in-process
//! on a fresh loopback port. No test contacts a remote host.
use briven_mock::{Mode, StripeFault};
use briven_runner::result::Rejection;
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    process::{Command, Output},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

const PACK: &str = "../../contracts/stripe-test";
const AMOUNT: &str = "payment-intent-amount";
const IDEMPOTENCY: &str = "payment-intent-idempotency";
const PAGINATION: &str = "invoice-item-pagination";
const INVOICE: &str = "invoice-total";
const CONTRACTS: [&str; 4] = [AMOUNT, IDEMPOTENCY, PAGINATION, INVOICE];
const V1_EXAMPLE: &str = "../../examples/invoice.contract.json";

/// The variable the pack names, and a fake test-mode value planted in it.
///
/// Key-shaped fixtures are written in pieces, so this file holds nothing a
/// secret scanner reports. No eight characters of a planted value in a row
/// can occur in output by chance: none is a word, a run of digits or a run of
/// hexadecimal digits.
const KEY_ENV: &str = "STRIPE_TEST_KEY";
const PLANTED: &str = concat!("sk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
/// The same value marked live, which no run may send.
const LIVE: &str = concat!("sk_", "live_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
/// A second variable, which no command line ever confirms.
const OTHER_ENV: &str = "BRIVEN_UNCONFIRMED_KEY";
const OTHER_PLANTED: &str = concat!("sk_", "test_", "OTHERplantedVALUEm4Tn6Rp2Hs");

fn pack(name: &str) -> String {
    format!("{PACK}/{name}.contract.json")
}

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(fault: StripeFault) -> Self {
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
                    served = briven_mock::serve(listener, Mode::Stripe(fault)) => served.unwrap(),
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

/// Runs the CLI with `key` as the only value of the pack's variable. A second
/// credential is always planted in a variable that is never confirmed.
fn briven(args: &[&str], key: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
    command.args(args).env_remove(KEY_ENV);
    command.env(OTHER_ENV, OTHER_PLANTED);
    if let Some(key) = key {
        command.env(KEY_ENV, key);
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

/// The public prefixes of the planted keys, which Briven's own hints name.
const PUBLIC_PARTS: [&str; 2] = ["sk_test_", "rk_test_"];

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
    // Every run of eight characters: a prefix, a suffix or a middle part.
    for part in bytes.windows(8) {
        let Ok(part) = std::str::from_utf8(part) else {
            continue;
        };
        let part = part.to_ascii_lowercase();
        if PUBLIC_PARTS.contains(&part.as_str()) {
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

/// The search above, tried on text that does hold a key: a search that finds
/// nothing shows nothing unless it is known to find something.
#[test]
fn the_leak_search_finds_a_key_whole_in_part_and_encoded() {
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
        format!("key ending in {}", &PLANTED[PLANTED.len() - 8..]),
        // The public prefix and the four characters after it.
        format!("key starting with {}", &PLANTED[..12]),
        format!("x{}y", &PLANTED[11..19]),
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
    // Base64 in the alphabet that URLs use. No byte of the planted key is
    // written differently in the two alphabets, so this takes a value that
    // has such bytes.
    const BOTH: &str = "ab?cd~efgh12";
    let standard = base64(BOTH.as_bytes());
    assert_eq!(standard, "YWI/Y2R+ZWZnaDEy");
    let url_safe = standard.replace('+', "-").replace('/', "_");
    assert!(caught(standard, BOTH));
    assert!(caught(url_safe, BOTH));
    // What a clean result may say: the public prefixes, unrelated text.
    for clean in [
        "a key that starts with sk_test_ or rk_test_",
        "the credential is marked live or production",
        "run: passed in 3 ms",
        "",
    ] {
        assert!(!caught(clean.to_owned(), PLANTED), "{clean}");
    }
}

// ---------------------------------------------------------------------------
// The shape of a result
//
// A result is built from fixed words, numbers and text copied from the
// contract. These checks accept nothing else, so a field or a line that could
// hold a value read at run time, whole, shortened or hashed, fails them.
// ---------------------------------------------------------------------------

const RUN_STATUSES: [&str; 4] = ["passed", "assertion_failed", "invalid", "execution_error"];
const STEP_STATUSES: [&str; 4] = ["passed", "assertion_failed", "execution_error", "skipped"];
const OPERATORS: [&str; 5] = [
    "status_is",
    "json_equals",
    "json_exists",
    "json_equals_capture",
    "json_items_unique",
];
/// Every reason a run or a step can end with, apart from a rejection.
const FAILURES: [&str; 11] = [
    "connection failed",
    "request timed out",
    "run deadline exceeded",
    "response exceeds 256 KiB",
    "HTTP exchange failed",
    "run cancelled",
    "captured value unusable in request",
    "pagination cursor unavailable",
    "page limit exceeded",
    "request would carry the secret outside the Authorization header",
    "runtime unavailable",
];
/// Every reason an assertion can fail with.
const CHECK_REASONS: [&str; 10] = [
    "response status differs from the expected status",
    "response body is not valid JSON",
    "no value exists at the pointer",
    "value differs from the expected value",
    "the referenced step has no captured JSON body",
    "no value exists at the capture pointer",
    "value is not an array",
    "an item has no value at the key pointer",
    "an item appears more than once",
    "item count differs from the expected count",
];

fn is_run_reason(reason: &str) -> bool {
    FAILURES.contains(&reason) || Rejection::ALL.iter().any(|r| r.reason() == reason)
}

fn is_hex(text: &str, length: usize) -> bool {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    text.len() == length && text.bytes().all(hex)
}

/// A version 4 UUID in lowercase: 8-4-4-4-12 hexadecimal digits.
fn is_uuid_v4(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    groups.len() == 5
        && groups
            .iter()
            .zip(lengths)
            .all(|(group, length)| is_hex(group, length))
        && groups[2].starts_with('4')
        && matches!(groups[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b')
}

/// `2026-12-18T05:19:01.4473453Z`: a date, a time, an optional fraction, UTC.
fn is_utc_timestamp(text: &str) -> bool {
    let Some(rest) = text.strip_suffix('Z') else {
        return false;
    };
    let (seconds, fraction) = rest.split_once('.').unwrap_or((rest, "0"));
    let placed = |(index, byte): (usize, u8)| match index {
        4 | 7 => byte == b'-',
        10 => byte == b'T',
        13 | 16 => byte == b':',
        _ => byte.is_ascii_digit(),
    };
    seconds.len() == 19
        && seconds.bytes().enumerate().all(placed)
        && (1..=9).contains(&fraction.len())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_count(value: &Value) -> bool {
    value.as_u64().is_some()
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

/// `operator` and `pointer` of every assertion of the contract's step `id`.
fn declared(contract: &Value, id: &str) -> Vec<(String, Option<String>)> {
    let steps = contract["steps"].as_array().unwrap();
    let step = steps.iter().find(|step| step["id"] == id);
    let step = step.unwrap_or_else(|| panic!("the contract has no step {id}"));
    let assertions = step["assertions"].as_array().unwrap().iter();
    assertions
        .map(|assertion| {
            let pointer = assertion["pointer"].as_str().map(str::to_owned);
            (assertion["op"].as_str().unwrap().to_owned(), pointer)
        })
        .collect()
}

/// Checks every field of a JSON result. `contract` is the contract that was
/// run, or `None` when the run was rejected before it started.
fn assert_value_free(report: &Value, contract: Option<&Value>) {
    let mut top = vec![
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
    if report.get("host").is_some() {
        top.insert(4, "host");
    }
    assert_eq!(keys(report), top, "{report}");
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["runner_version"], "0.1.0");
    assert!(is_uuid_v4(report["run_id"].as_str().unwrap()), "{report}");
    assert!(
        is_utc_timestamp(report["started_at"].as_str().unwrap()),
        "{report}"
    );
    assert!(is_count(&report["duration_ms"]));
    let status = report["status"].as_str().unwrap();
    assert!(RUN_STATUSES.contains(&status), "{report}");
    match report["reason"].as_str() {
        Some(reason) => assert!(is_run_reason(reason), "{report}"),
        None => assert!(report["reason"].is_null(), "{report}"),
    }
    match report["contract_sha256"].as_str() {
        Some(digest) => assert!(is_hex(digest, 64), "{report}"),
        None => assert!(report["contract_sha256"].is_null(), "{report}"),
    }
    let steps = report["steps"].as_array().unwrap();
    let Some(contract) = contract else {
        assert!(
            report["contract_id"].is_null() && steps.is_empty(),
            "{report}"
        );
        assert_eq!(report["environment"], "local-demo");
        assert!(report.get("host").is_none());
        return;
    };
    assert_eq!(report["contract_id"], contract["id"]);
    match report.get("host") {
        Some(host) => {
            assert_eq!(report["environment"], "remote");
            assert_eq!(*host, contract["allow_hosts"][0]);
        }
        None => assert_eq!(report["environment"], "local-demo"),
    }
    let declared_steps = contract["steps"].as_array().unwrap();
    assert_eq!(steps.len(), declared_steps.len(), "{report}");
    for (step, declared_step) in steps.iter().zip(declared_steps) {
        let mut fields = vec!["assertions", "duration_ms", "id", "reason", "status"];
        if step.get("pages").is_some() {
            fields.insert(3, "pages");
            assert!(declared_step.get("paginate").is_some(), "{step}");
            assert!(
                (1..=20).contains(&step["pages"].as_u64().unwrap()),
                "{step}"
            );
        }
        assert_eq!(keys(step), fields, "{step}");
        assert_eq!(step["id"], declared_step["id"]);
        assert!(is_count(&step["duration_ms"]));
        assert!(
            STEP_STATUSES.contains(&step["status"].as_str().unwrap()),
            "{step}"
        );
        match step["reason"].as_str() {
            Some(reason) => assert!(FAILURES.contains(&reason), "{step}"),
            None => assert!(step["reason"].is_null(), "{step}"),
        }
        let allowed = declared(contract, step["id"].as_str().unwrap());
        for check in step["assertions"].as_array().unwrap() {
            let mut fields = vec!["operator", "outcome", "reason"];
            if check.get("pointer").is_some() {
                fields.insert(2, "pointer");
            }
            assert_eq!(keys(check), fields, "{check}");
            let operator = check["operator"].as_str().unwrap();
            assert!(OPERATORS.contains(&operator), "{check}");
            let pointer = check.get("pointer").map(|p| p.as_str().unwrap().to_owned());
            let pair = (operator.to_owned(), pointer);
            assert!(allowed.contains(&pair), "{check} is not in the contract");
            match check["outcome"].as_str().unwrap() {
                "passed" => assert!(check["reason"].is_null(), "{check}"),
                "failed" => {
                    let reason = check["reason"].as_str().unwrap();
                    assert!(CHECK_REASONS.contains(&reason), "{check}");
                }
                other => panic!("unknown outcome {other}"),
            }
        }
    }
}

/// Checks every line of a text result in the same way.
fn assert_text_shape(text: &str, contract: Option<&Value>) {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let step_ids: Vec<&str> = contract.map_or_else(Vec::new, |contract| {
        let steps = contract["steps"].as_array().unwrap().iter();
        steps.map(|step| step["id"].as_str().unwrap()).collect()
    });
    let mut checks = Vec::new();
    for id in &step_ids {
        for (operator, pointer) in declared(contract.unwrap(), id) {
            checks.push(match pointer {
                Some(pointer) => format!("{operator} {pointer:?}"),
                None => operator,
            });
        }
    }
    let run_line = |rest: &str| {
        let Some((head, time)) = rest.rsplit_once(" in ") else {
            return false;
        };
        let timed = time.strip_suffix(" ms").is_some_and(number);
        let (status, reason) = match head.split_once(" (") {
            Some((status, reason)) => (status, reason.strip_suffix(')')),
            None => (head, Some("")),
        };
        let reason = reason.is_some_and(|reason| reason.is_empty() || is_run_reason(reason));
        timed && RUN_STATUSES.contains(&status) && reason && !head.ends_with(" ()")
    };
    let step_line = |line: &str| {
        let Some((id, rest)) = line.split_once(": ") else {
            return false;
        };
        let (status, pages) = match rest.split_once(" (") {
            Some((status, pages)) => (status, Some(pages)),
            None => (rest, None),
        };
        let pages = pages.is_none_or(|pages| {
            pages == "1 page)" || pages.strip_suffix(" pages)").is_some_and(number)
        });
        step_ids.contains(&id) && STEP_STATUSES.contains(&status) && pages
    };
    let check_line = |line: &str| {
        let Some((check, reason)) = line.rsplit_once(": ") else {
            return false;
        };
        checks.iter().any(|known| known == check) && CHECK_REASONS.contains(&reason)
    };
    let mut lines = text.lines().peekable();
    if let Some(host) = lines
        .peek()
        .and_then(|line| line.strip_prefix("remote host: "))
    {
        assert_eq!(
            Some(host),
            contract.and_then(|c| c["allow_hosts"][0].as_str())
        );
        lines.next();
    }
    for line in lines {
        let known = if let Some(rest) = line.strip_prefix("run: ") {
            run_line(rest)
        } else if let Some(hint) = line.strip_prefix("  hint: ") {
            Rejection::ALL
                .iter()
                .any(|rejection| rejection.hint() == hint)
        } else if let Some(check) = line.strip_prefix("  ") {
            check_line(check)
        } else {
            step_line(line)
        };
        assert!(known, "a line that no result is built from: {line:?}");
    }
    assert!(text.ends_with('\n') && !text.contains('\r'), "{text:?}");
}

fn contract_at(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A JSON run against `origin`. Checks the exit code and every field.
fn json_run(contract: &str, origin: &str, key: Option<&str>, code: i32) -> Value {
    let output = briven(
        &[
            "run",
            contract,
            "--base-url",
            origin,
            "--allow-env",
            KEY_ENV,
            "--format",
            "json",
        ],
        key,
    );
    let raw = stdout(&output);
    assert_eq!(output.status.code(), Some(code), "{contract}: {raw}");
    assert!(output.stderr.is_empty());
    assert_eq!(raw.lines().count(), 1);
    assert!(raw.is_ascii() && raw.ends_with('\n'));
    assert!(!raw.contains(origin));
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        assert_absent(&output, key, contract);
    }
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_value_free(&report, Some(&contract_at(contract)));
    // A mock run is a loopback run, even for a contract that targets a remote host.
    assert_eq!(report["environment"], "local-demo");
    assert!(report.get("host").is_none());
    report
}

/// A text run against `origin`. Checks the exit code and every line.
fn text_run(contract: &str, origin: &str, key: Option<&str>, code: i32) -> String {
    let args = [
        "run",
        contract,
        "--base-url",
        origin,
        "--allow-env",
        KEY_ENV,
    ];
    let output = briven(&args, key);
    let text = stdout(&output);
    assert_eq!(output.status.code(), Some(code), "{contract}: {text}");
    assert!(output.stderr.is_empty());
    assert!(!text.contains(origin));
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        assert_absent(&output, key, contract);
    }
    assert_text_shape(&text, Some(&contract_at(contract)));
    text
}

/// The run line with its duration replaced, so a whole result can be compared.
fn timeless(text: &str) -> String {
    let lines = text.lines().map(|line| match line.rsplit_once(" in ") {
        Some((head, time)) if line.starts_with("run: ") && time.ends_with(" ms") => {
            format!("{head} in N ms")
        }
        _ => line.to_owned(),
    });
    lines.map(|line| line + "\n").collect()
}

#[test]
fn the_shape_checks_refuse_anything_a_result_is_not_built_from() {
    let contract = contract_at(&pack(AMOUNT));
    let refused = |text: &str| {
        let contract = contract.clone();
        let text = text.to_owned();
        std::panic::catch_unwind(move || assert_text_shape(&text, Some(&contract))).is_err()
    };
    let good = "create: passed\nretrieve: assertion_failed\n  json_equals \"/amount\": value \
                differs from the expected value\nrun: assertion_failed in 12 ms\n";
    assert!(!refused(good));
    assert!(!refused("run: invalid (live credential refused) in 0 ms\n"));
    for bad in [
        "create: passed\nrun: passed in 12 ms\nkey: q7Xw8Zk9\n",
        "create: passed (key ...k9Jy)\nrun: passed in 12 ms\n",
        "create: passed\nrun: passed (ends in k9Jy) in 12 ms\n",
        "create: passed\nrun: passed in 12 ms (36 characters)\n",
        "create: passed\n  json_equals \"/amount\": got q7Xw8Zk9Jy\nrun: passed in 1 ms\n",
        "create: passed\n  hint: your key starts with sk_test_PLAN\nrun: passed in 1 ms\n",
        "unknown: passed\nrun: passed in 1 ms\n",
        "run: passed in 1 ms",
    ] {
        assert!(refused(bad), "{bad:?}");
    }

    let fixture = Fixture::start(StripeFault::None);
    let report = json_run(&pack(AMOUNT), &fixture.origin(), Some(PLANTED), 0);
    let refused = |change: &dyn Fn(&mut Value)| {
        let (mut report, contract) = (report.clone(), contract.clone());
        change(&mut report);
        std::panic::catch_unwind(move || assert_value_free(&report, Some(&contract))).is_err()
    };
    assert!(!refused(&|_| ()));
    let changes: [&dyn Fn(&mut Value); 9] = [
        &|report| report["credential_hint"] = "k9Jy".into(),
        &|report| report["key_length"] = 36.into(),
        &|report| report["run_id"] = format!("{}-k9Jy", report["run_id"].as_str().unwrap()).into(),
        &|report| report["run_id"] = "q7Xw8Zk9-0db1-4a94-85dd-0ba76a7b34f1".into(),
        &|report| report["contract_sha256"] = "q7".repeat(32).into(),
        &|report| report["reason"] = "key ends in k9Jy".into(),
        &|report| report["steps"][0]["key"] = "k9Jy".into(),
        &|report| report["steps"][0]["assertions"][0]["note"] = "k9Jy".into(),
        &|report| report["steps"][0]["assertions"][1]["pointer"] = "/k9Jy".into(),
    ];
    for (index, change) in changes.iter().enumerate() {
        assert!(refused(change), "change {index}");
    }
}

fn step<'a>(report: &'a Value, id: &str) -> &'a Value {
    let steps = report["steps"].as_array().unwrap();
    steps
        .iter()
        .find(|step| step["id"] == id)
        .unwrap_or_else(|| panic!("no step {id}"))
}

/// `operator pointer` of every failed assertion of a step.
fn failed(step: &Value) -> Vec<String> {
    let checks = step["assertions"].as_array().unwrap().iter();
    let failed = checks.filter(|check| check["outcome"] == "failed");
    failed
        .map(|check| {
            format!(
                "{} {}",
                check["operator"].as_str().unwrap(),
                check["pointer"].as_str().unwrap_or("-")
            )
        })
        .collect()
}

fn https_built() -> bool {
    let help = stdout(&briven(&["--help"], None));
    assert!(help.contains("Remote HTTPS in this build: "));
    help.contains("Remote HTTPS in this build: available")
}

/// A contract file in Cargo's test temp directory, removed on drop.
struct TempContract(PathBuf);

impl TempContract {
    fn new(label: &str, contract: &Value) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(
            "briven-v2-{label}-{}-{unique}.contract.json",
            std::process::id()
        );
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(contract.to_string().as_bytes()).unwrap();
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for TempContract {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------------------------------------------------------------------------
// The Stripe pack
// ---------------------------------------------------------------------------

#[test]
fn validate_describes_what_a_run_of_each_pack_contract_would_reach_and_read() {
    let expected = [
        (AMOUNT, "stripe-payment-intent-amount", 2, None, 2),
        (
            IDEMPOTENCY,
            "stripe-payment-intent-idempotency",
            3,
            Some("idempotency-key"),
            3,
        ),
        (PAGINATION, "stripe-invoice-item-pagination", 6, None, 10),
        (INVOICE, "stripe-invoice-total", 7, None, 7),
    ];
    for (name, id, steps, headers, requests) in expected {
        let output = briven(&["validate", &pack(name)], Some(PLANTED));
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(output.stderr.is_empty());
        let mut lines = vec![
            format!("valid: contract `{id}` with {steps} step(s)"),
            "  format: v2".to_owned(),
            "  target: remote, https://api.stripe.com (a run needs --allow-host api.stripe.com)"
                .to_owned(),
            "  secret: bearer token from environment variable STRIPE_TEST_KEY \
             (a run needs --allow-env STRIPE_TEST_KEY)"
                .to_owned(),
        ];
        lines.extend(headers.map(|headers| format!("  headers: {headers}")));
        lines.push(format!("  requests: at most {requests}"));
        // Then what each step sends: its method and its path.
        lines.push("  steps:".to_owned());
        let contract = contract_at(&pack(name));
        let declared = contract["steps"].as_array().unwrap();
        assert_eq!(declared.len(), steps);
        for step in declared {
            let (id, method, path) = (&step["id"], &step["method"], &step["path"]);
            let mut line = format!(
                "    {}: {} {}",
                id.as_str().unwrap(),
                method.as_str().unwrap(),
                path.as_str().unwrap()
            );
            if let Some(pages) = step["paginate"]["max_pages"].as_u64() {
                line.push_str(&format!(" (up to {pages} pages)"));
            }
            lines.push(line);
        }
        assert_eq!(stdout(&output), format!("{}\n", lines.join("\n")), "{name}");
        // Validation names the variable and never reads it.
        assert_absent(&output, PLANTED, name);
    }
    // One of them word for word: nothing above is taken on trust.
    let output = briven(&["validate", &pack(PAGINATION)], None);
    let expected = "valid: contract `stripe-invoice-item-pagination` with 6 step(s)\n\
        \x20 format: v2\n\
        \x20 target: remote, https://api.stripe.com (a run needs --allow-host api.stripe.com)\n\
        \x20 secret: bearer token from environment variable STRIPE_TEST_KEY \
        (a run needs --allow-env STRIPE_TEST_KEY)\n\
        \x20 requests: at most 10\n\
        \x20 steps:\n\
        \x20   customer: POST /v1/customers\n\
        \x20   item-a: POST /v1/invoiceitems\n\
        \x20   item-b: POST /v1/invoiceitems\n\
        \x20   item-c: POST /v1/invoiceitems\n\
        \x20   one-page: GET /v1/invoiceitems\n\
        \x20   paged: GET /v1/invoiceitems (up to 5 pages)\n";
    assert_eq!(stdout(&output), expected);
    // A v1 contract is still reported in one line.
    let output = briven(&["validate", V1_EXAMPLE], Some(PLANTED));
    assert_eq!(
        stdout(&output),
        "valid: contract `invoice-roundtrip` with 2 step(s)\n"
    );
}

#[test]
fn the_pack_passes_when_healthy_and_each_contract_fails_only_under_its_own_fault() {
    let faults = [
        (StripeFault::None, None),
        (StripeFault::AmountDrift, Some(AMOUNT)),
        (StripeFault::ReplayDuplicates, Some(IDEMPOTENCY)),
        (StripeFault::PageOverlap, Some(PAGINATION)),
        (StripeFault::PageGap, Some(PAGINATION)),
        (StripeFault::InvoiceTotalDrift, Some(INVOICE)),
    ];
    for (fault, broken) in faults {
        let fixture = Fixture::start(fault);
        for name in CONTRACTS {
            let fails = broken == Some(name);
            let report = json_run(
                &pack(name),
                &fixture.origin(),
                Some(PLANTED),
                i32::from(fails),
            );
            let status = if fails { "assertion_failed" } else { "passed" };
            assert_eq!(report["status"], status, "{fault:?} {name}");
            assert_eq!(report["reason"], Value::Null);
            if !fails {
                let steps = report["steps"].as_array().unwrap();
                assert!(
                    steps.iter().all(|step| step["status"] == "passed"),
                    "{fault:?} {name}"
                );
            }
        }
    }
}

#[test]
fn each_fault_is_reported_at_the_assertion_that_caught_it() {
    let different = "value differs from the expected value";

    // Same status, same shape, one more minor unit on retrieval.
    let fixture = Fixture::start(StripeFault::AmountDrift);
    let report = json_run(&pack(AMOUNT), &fixture.origin(), Some(PLANTED), 1);
    assert_eq!(report["contract_id"], "stripe-payment-intent-amount");
    assert_eq!(step(&report, "create")["status"], "passed");
    let retrieve = step(&report, "retrieve");
    assert_eq!(
        failed(retrieve),
        ["json_equals /amount", "json_equals_capture /amount"]
    );
    assert_eq!(retrieve["assertions"][3]["reason"], different);

    // The replay is a new payment intent: same status and amount, another ID.
    let fixture = Fixture::start(StripeFault::ReplayDuplicates);
    let report = json_run(&pack(IDEMPOTENCY), &fixture.origin(), Some(PLANTED), 1);
    assert_eq!(step(&report, "first")["status"], "passed");
    let replay = step(&report, "replay");
    assert_eq!(
        failed(replay),
        ["json_equals_capture /id", "json_equals_capture /created"]
    );
    assert_eq!(step(&report, "retrieve")["status"], "skipped");

    // The single-page listing is complete; only following the cursor repeats an item.
    let fixture = Fixture::start(StripeFault::PageOverlap);
    let report = json_run(&pack(PAGINATION), &fixture.origin(), Some(PLANTED), 1);
    assert_eq!(step(&report, "one-page")["status"], "passed");
    assert!(step(&report, "one-page").get("pages").is_none());
    let paged = step(&report, "paged");
    assert_eq!(paged["pages"], 2);
    assert_eq!(failed(paged), ["json_items_unique /data"]);
    assert_eq!(
        paged["assertions"][2]["reason"],
        "an item appears more than once"
    );
    let text = text_run(&pack(PAGINATION), &fixture.origin(), Some(PLANTED), 1);
    let expected = "customer: passed\n\
        item-a: passed\n\
        item-b: passed\n\
        item-c: passed\n\
        one-page: passed\n\
        paged: assertion_failed (2 pages)\n\
        \x20 json_items_unique \"/data\": an item appears more than once\n\
        run: assertion_failed in N ms\n";
    assert_eq!(timeless(&text), expected);

    // Again the single-page listing is complete; the paged one loses an item,
    // which no page repeats, so only the count gives it away.
    let fixture = Fixture::start(StripeFault::PageGap);
    let report = json_run(&pack(PAGINATION), &fixture.origin(), Some(PLANTED), 1);
    assert_eq!(step(&report, "one-page")["status"], "passed");
    let paged = step(&report, "paged");
    assert_eq!(paged["pages"], 2);
    assert_eq!(failed(paged), ["json_items_unique /data"]);
    assert_eq!(
        paged["assertions"][2]["reason"],
        "item count differs from the expected count"
    );

    // The subtotal is right; the total and the amount due are one unit over.
    let fixture = Fixture::start(StripeFault::InvoiceTotalDrift);
    let report = json_run(&pack(INVOICE), &fixture.origin(), Some(PLANTED), 1);
    let invoice = step(&report, "invoice");
    assert_eq!(
        failed(invoice),
        ["json_equals /total", "json_equals /amount_due"]
    );
    assert_eq!(step(&report, "retrieve")["status"], "skipped");
    assert_eq!(step(&report, "lines")["status"], "skipped");

    // Healthy, in text: one line per step, pages shown for the paginated step,
    // and not a character more.
    let fixture = Fixture::start(StripeFault::None);
    let text = text_run(&pack(PAGINATION), &fixture.origin(), Some(PLANTED), 0);
    let expected = "customer: passed\n\
        item-a: passed\n\
        item-b: passed\n\
        item-c: passed\n\
        one-page: passed\n\
        paged: passed (2 pages)\n\
        run: passed in N ms\n";
    assert_eq!(timeless(&text), expected);
    // Every contract of the pack, in text, under every fault.
    for fault in [
        StripeFault::None,
        StripeFault::AmountDrift,
        StripeFault::ReplayDuplicates,
        StripeFault::PageOverlap,
        StripeFault::PageGap,
        StripeFault::InvoiceTotalDrift,
    ] {
        let fixture = Fixture::start(fault);
        for name in CONTRACTS {
            let output = briven(
                &[
                    "run",
                    &pack(name),
                    "--base-url",
                    &fixture.origin(),
                    "--allow-env",
                    KEY_ENV,
                ],
                Some(PLANTED),
            );
            assert!(output.stderr.is_empty());
            assert_text_shape(&stdout(&output), Some(&contract_at(&pack(name))));
            assert_absent(&output, PLANTED, name);
        }
    }
}

#[test]
fn the_pack_can_be_rerun_against_the_same_instance() {
    // A rerun replays the idempotency key of the run before it and still passes.
    let fixture = Fixture::start(StripeFault::None);
    for _ in 0..3 {
        for name in CONTRACTS {
            json_run(&pack(name), &fixture.origin(), Some(PLANTED), 0);
        }
    }
}

// ---------------------------------------------------------------------------
// Destinations and credentials
// ---------------------------------------------------------------------------

/// Text and JSON output of a run that must be rejected with `reason`.
fn assert_rejected(args: &[&str], key: Option<&str>, reason: &str) {
    let mut text_args = vec!["run"];
    text_args.extend(args);
    let output = briven(&text_args, key);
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
    let json = briven(&text_args, key);
    assert_eq!(json.status.code(), Some(2));
    assert!(json.stderr.is_empty());
    let report: Value = serde_json::from_str(&stdout(&json)).unwrap();
    assert_value_free(&report, None);
    assert_eq!(report["status"], "invalid");
    assert_eq!(report["reason"], reason);
    assert_eq!(report["steps"].as_array().unwrap().len(), 0);
    assert_eq!(report["environment"], "local-demo");
    assert!(report.get("host").is_none());
    for output in [&output, &json] {
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            assert_absent(output, key, reason);
        }
        // Arguments are never repeated either.
        for value in args
            .iter()
            .filter(|value| value.len() > 12 && !value.starts_with("../"))
        {
            assert!(!stdout(output).contains(value), "{reason}: {value}");
        }
    }
}

#[test]
fn a_remote_contract_is_not_run_without_an_explicit_destination() {
    let amount = pack(AMOUNT);
    let amount = amount.as_str();
    // The default stays loopback-only: no flag means no request at all.
    assert_rejected(&[amount], Some(PLANTED), "remote host not confirmed");
    assert_rejected(
        &[amount, "--allow-host", "api.stripe.dev"],
        Some(PLANTED),
        "remote host not confirmed",
    );
    assert_rejected(
        &[amount, "--allow-host", "evil.example.com"],
        Some(PLANTED),
        "remote host not confirmed",
    );
    for host in [
        "https://api.stripe.com",
        "api.stripe.com:443",
        "API.STRIPE.COM",
        "api.stripe.com/v1",
        "127.0.0.1",
        "localhost",
        "",
    ] {
        assert_rejected(
            &[amount, "--allow-host", host],
            Some(PLANTED),
            "invalid allowed host",
        );
    }
    // A mock and the real host cannot be combined, in either order.
    let both = [
        amount,
        "--base-url",
        "http://127.0.0.1:8089",
        "--allow-host",
        "api.stripe.com",
    ];
    assert_rejected(&both, Some(PLANTED), "conflicting destination options");
    let both = [
        amount,
        "--allow-host",
        "api.stripe.com",
        "--base-url",
        "http://127.0.0.1:8089",
    ];
    assert_rejected(&both, Some(PLANTED), "conflicting destination options");
    // --base-url is a literal loopback origin for v2 as for v1.
    for origin in [
        "https://api.stripe.com",
        "http://api.stripe.com",
        "http://localhost:8089",
        "http://10.0.0.1:80",
    ] {
        assert_rejected(
            &[amount, "--base-url", origin],
            Some(PLANTED),
            "forbidden origin",
        );
    }
    // --allow-host means nothing for a contract that declares no host.
    assert_rejected(
        &[V1_EXAMPLE, "--allow-host", "api.stripe.com"],
        Some(PLANTED),
        "contract declares no remote host",
    );
    // A secret passed where a host belongs is refused without being repeated.
    assert_rejected(
        &[amount, "--allow-host", PLANTED],
        None,
        "invalid allowed host",
    );
}

#[test]
fn a_build_without_https_refuses_the_confirmed_host_before_reading_the_key() {
    if https_built() {
        // An HTTPS build would contact the real host here; tests stay on loopback.
        return;
    }
    let amount = pack(AMOUNT);
    let amount = amount.as_str();
    // The key is unset, yet the reason is the transport: the key was never read.
    for key in [None, Some(PLANTED), Some(LIVE)] {
        assert_rejected(
            &[amount, "--allow-host", "api.stripe.com"],
            key,
            "remote transport unavailable",
        );
        assert_rejected(
            &[
                amount,
                "--allow-host",
                "api.stripe.com",
                "--allow-env",
                KEY_ENV,
            ],
            key,
            "remote transport unavailable",
        );
    }
    let output = briven(&["run", amount, "--allow-host", "api.stripe.com"], None);
    assert!(stdout(&output).contains("rebuild with `--features https`"));
}

#[test]
fn live_missing_and_malformed_keys_are_refused_before_any_request() {
    // The listener would accept a connection; a refused run never makes one.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let long = format!("{PLANTED}{}", "x".repeat(500));
    let cases = [
        (None, "secret environment variable not set"),
        (Some(""), "secret environment variable not set"),
        (Some(LIVE), "live credential refused"),
        (
            Some(concat!("rk_", "live_", "PLANTEDsecretVALUEq7Xw8Zk9Jy")),
            "live credential refused",
        ),
        (
            Some(concat!("SK_", "LIVE_", "PLANTEDsecretVALUEq7Xw8Zk9Jy")),
            "live credential refused",
        ),
        // A live marker anywhere in the value, also behind a test prefix.
        (
            Some(concat!(
                "sk_",
                "test_",
                "PLANTEDsecretVALUE_live_q7Xw8Zk9Jy"
            )),
            "live credential refused",
        ),
        (
            Some(concat!("pk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy")),
            "credential is not a test-mode key for this host",
        ),
        (
            Some(concat!("gh", "p_PLANTEDsecretVALUEq7Xw8Zk9Jy")),
            "credential is not a test-mode key for this host",
        ),
        (
            Some(concat!("x", "sk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy")),
            "credential is not a test-mode key for this host",
        ),
        (
            Some(concat!("sk_", "test_", "PLANTED secretVALUE")),
            "secret value unusable",
        ),
        (Some(long.as_str()), "secret value unusable"),
    ];
    for (key, reason) in cases {
        for name in [AMOUNT, PAGINATION] {
            assert_rejected(
                &[
                    pack(name).as_str(),
                    "--base-url",
                    origin.as_str(),
                    "--allow-env",
                    KEY_ENV,
                ],
                key,
                reason,
            );
        }
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn a_contract_reads_only_a_variable_that_allow_env_confirms() {
    // The listener would accept a connection; a refused run never makes one.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let origin = origin.as_str();
    let amount = pack(AMOUNT);
    let amount = amount.as_str();
    let unconfirmed = "secret environment variable not confirmed";

    // No flag, or a flag with another name: the variable is not read. Whether
    // it is unset, valid or a live key, the reason is the same.
    for key in [None, Some(PLANTED), Some(LIVE)] {
        assert_rejected(&[amount, "--base-url", origin], key, unconfirmed);
        for name in [
            OTHER_ENV,
            "STRIPE_TEST_KEY_2",
            "STRIPE_TEST_KE",
            "STRIPE_LIVE_KEY",
        ] {
            assert_rejected(
                &[amount, "--base-url", origin, "--allow-env", name],
                key,
                unconfirmed,
            );
        }
    }
    // The value is a plain variable name: no other case, expansion syntax,
    // assignment or separator.
    let malformed = "invalid allowed environment variable";
    for name in [
        "stripe_test_key",
        "Stripe_Test_Key",
        "$STRIPE_TEST_KEY",
        "%STRIPE_TEST_KEY%",
        concat!("STRIPE_TEST_KEY=sk_", "test_", "PLANTEDsecretVALUE"),
        "STRIPE TEST KEY",
        "STRIPE-TEST-KEY",
        "1STRIPE_TEST_KEY",
        "",
    ] {
        assert_rejected(
            &[amount, "--base-url", origin, "--allow-env", name],
            Some(PLANTED),
            malformed,
        );
    }

    // A contract cannot pick a variable for itself: this one names a variable
    // that is set but that the command line never confirmed.
    let mut other = echo_contract();
    other["auth"]["token"]["env"] = OTHER_ENV.into();
    let other = TempContract::new("other-env", &other);
    assert_rejected(&[other.path(), "--base-url", origin], None, unconfirmed);
    assert_rejected(
        &[other.path(), "--base-url", origin, "--allow-env", KEY_ENV],
        Some(PLANTED),
        unconfirmed,
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "no rejected run may connect"
    );

    // A Stripe test key is sent only by a contract that declares Stripe's
    // host: this one names the confirmed variable and declares another host.
    let mut elsewhere = echo_contract();
    elsewhere["allow_hosts"] = serde_json::json!(["api.stripe.com.evil.example"]);
    let elsewhere = TempContract::new("other-host", &elsewhere);
    let mismatch = "credential is a test-mode key for another host";
    assert_rejected(
        &[
            elsewhere.path(),
            "--base-url",
            origin,
            "--allow-env",
            KEY_ENV,
        ],
        Some(PLANTED),
        mismatch,
    );
    // A contract that sends a secret to a loopback origin needs that origin
    // named: it is not sent to whatever listens on the default port.
    let mut local = echo_contract();
    local["target"] = "local-demo".into();
    local.as_object_mut().unwrap().remove("allow_hosts");
    let local = TempContract::new("local-auth", &local);
    assert_rejected(
        &[local.path(), "--allow-env", KEY_ENV],
        Some("token-x-PLANTEDsecretVALUEq7Xw8Zk9Jy"),
        "loopback origin not confirmed",
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "no rejected run may connect"
    );

    // Confirmed, the variable is read and the run passes.
    let fixture = Fixture::start(StripeFault::None);
    let fixture_origin = fixture.origin();
    text_run(amount, &fixture_origin, Some(PLANTED), 0);
    // A contract without `auth` is not refused for a name it never uses: the
    // v1 example runs, and fails only because this fixture is not its API.
    let v1 = [
        "run",
        V1_EXAMPLE,
        "--base-url",
        fixture_origin.as_str(),
        "--allow-env",
        KEY_ENV,
    ];
    let output = briven(&v1, Some(PLANTED));
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stdout(&output).contains("create: assertion_failed"));
}

#[test]
fn allow_host_and_allow_env_are_strict_flags_given_once() {
    let amount = pack(AMOUNT);
    let amount = amount.as_str();
    let usage = "error: expected run <file> [--base-url <loopback-origin>] [--format text|json] \
                 [--allow-host <host>] [--allow-env <NAME>] [--history <dir>]\n";
    // One run confirms one host and one variable. A second value is a usage
    // error, whether it repeats the first or names something else, so a host
    // meant for one contract and a variable meant for another never meet.
    let twice = |flag: &'static str, first: &'static str, second: &'static str| {
        vec![amount, flag, first, flag, second]
    };
    let mut cases: Vec<Vec<&str>> = vec![
        twice("--allow-host", "api.stripe.com", "api.stripe.com"),
        twice("--allow-host", "api.stripe.com", "api.example.com"),
        twice("--allow-host", "api.example.com", "api.stripe.com"),
        twice("--allow-env", KEY_ENV, KEY_ENV),
        twice("--allow-env", KEY_ENV, OTHER_ENV),
        twice("--allow-env", OTHER_ENV, KEY_ENV),
        vec![
            amount,
            "--allow-host",
            "api.stripe.com",
            "--allow-env",
            KEY_ENV,
            "--allow-host",
            "api.example.com",
        ],
        vec![amount, "--allow-host"],
        vec![amount, "--allow-hosts", "api.stripe.com"],
        vec![amount, "--allow-host=api.stripe.com"],
        vec![amount, "--allow-env"],
        vec![amount, "--allow-envs", KEY_ENV],
        vec![amount, "--allow-env=STRIPE_TEST_KEY"],
        vec![amount, "--env", KEY_ENV],
        vec![amount, "--token", PLANTED],
        vec![
            amount,
            "--header",
            concat!("Authorization: Bearer sk_", "test_", "PLANTEDsecretVALUE"),
        ],
        vec![amount, "--insecure", "true"],
        vec![amount, "--proxy", "http://127.0.0.1:8080"],
        vec![
            amount,
            "--base-url",
            "http://127.0.0.1:1",
            "--base-url",
            "http://127.0.0.1:2",
        ],
    ];
    for case in &mut cases {
        case.insert(0, "run");
        let output = briven(case, Some(PLANTED));
        assert_eq!(output.status.code(), Some(2), "{case:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(stderr(&output), usage, "{case:?}");
    }
    // Each flag once, in any order, is the whole of a valid command line.
    for order in [
        [
            amount,
            "--allow-host",
            "api.example.com",
            "--allow-env",
            KEY_ENV,
        ],
        [
            amount,
            "--allow-env",
            KEY_ENV,
            "--allow-host",
            "api.example.com",
        ],
    ] {
        assert_rejected(&order, Some(PLANTED), "remote host not confirmed");
    }

    let help = stdout(&briven(&["--help"], None));
    assert!(help.contains(
        "  run <file> [--base-url <loopback-origin>] [--format text|json]\n\
         \x20            [--allow-host <host>] [--allow-env <NAME>]\n"
    ));
    assert!(help.contains("--allow-host <host>  confirm the HTTPS host a remote contract declares"));
    assert!(
        help.contains("--allow-env <NAME>   confirm the environment variable a contract reads its")
    );
    assert!(help.contains("2  usage error, invalid contract or origin, refused host or credential"));
    assert!(help.contains("  Each option is given at most once.\n"));
}

// ---------------------------------------------------------------------------
// The secret on every output path
// ---------------------------------------------------------------------------

/// Waits up to ten seconds for one connection and reads its request head.
/// `None` when nothing connects, so a run that sends nothing fails its test
/// instead of blocking it.
fn accept_request(listener: &TcpListener) -> Option<(std::net::TcpStream, String)> {
    listener.set_nonblocking(true).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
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

/// Answers up to `connections` requests on a loopback port, repeating the
/// request's `Authorization` value and the key alone in headers and in the
/// body. Returns the head of every request it received.
fn echo_server(connections: usize, status: &'static str) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for _ in 0..connections {
            let Some((mut socket, request)) = accept_request(&listener) else {
                break;
            };
            let authorization = request.lines().find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("authorization")
                    .then(|| value.trim().to_owned())
            });
            let authorization = authorization.unwrap_or_default();
            let key = authorization.trim_start_matches("Bearer ");
            let body = format!(
                r#"{{"id":"{key}","authorization":"{authorization}","{authorization}":1}}"#
            );
            let response = format!(
                "HTTP/1.1 {status}\r\nX-Echo: {authorization}\r\nSet-Cookie: k={key}\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).unwrap();
            seen.push(request);
        }
        seen
    });
    (origin, thread)
}

/// The echo is captured and would be placed in the next request's path and
/// query.
fn echo_contract() -> Value {
    serde_json::json!({
        "version": 2, "id": "echo", "target": "remote", "allow_hosts": ["api.stripe.com"],
        "auth": {"scheme": "bearer", "token": {"env": KEY_ENV}},
        "steps": [
            {"id": "whoami", "method": "GET", "path": "/whoami",
             "assertions": [{"op": "json_exists", "pointer": "/id"}]},
            {"id": "again", "method": "GET", "path": "/v1/{id}",
             "path_params": [{"name": "id", "from": {"step": "whoami", "pointer": "/id"}}],
             "query": [{"name": "token", "from": {"step": "whoami", "pointer": "/authorization"}}],
             "assertions": [
                {"op": "status_is", "expected": 200},
                {"op": "json_equals", "pointer": "/authorization", "expected": "something-else"},
                {"op": "json_equals_capture", "pointer": "/missing",
                 "from": {"step": "whoami", "pointer": "/authorization"}}]}
        ]
    })
}

/// The echo is captured and only compared: every assertion that could print
/// a value has the key on one side.
fn comparing_contract() -> Value {
    let mut contract = echo_contract();
    contract["id"] = "echo-compared".into();
    let again = contract["steps"][1].as_object_mut().unwrap();
    again.insert("path".to_owned(), "/again".into());
    again.remove("path_params");
    again.remove("query");
    contract
}

/// Each request head holds the key once, as the bearer token.
fn assert_key_only_authorizes(requests: &[String], count: usize) {
    assert_eq!(requests.len(), count, "{count} request(s) must be sent");
    let line = format!("authorization: Bearer {PLANTED}\r\n");
    for request in requests {
        assert_eq!(request.matches(PLANTED).count(), 1);
        absent_from(&request.replacen(&line, "", 1), PLANTED, "request");
    }
}

#[test]
fn an_api_that_echoes_the_key_cannot_get_it_printed() {
    let contract = TempContract::new("compare", &comparing_contract());
    let expected_text = "whoami: passed\n\
        again: assertion_failed\n\
        \x20 json_equals \"/authorization\": value differs from the expected value\n\
        \x20 json_equals_capture \"/missing\": no value exists at the pointer\n\
        run: assertion_failed in N ms\n";
    for status in ["200 OK", "401 Unauthorized", "500 Internal Server Error"] {
        let (origin, server) = echo_server(2, status);
        let text = text_run(contract.path(), &origin, Some(PLANTED), 1);
        assert_key_only_authorizes(&server.join().unwrap(), 2);
        let status_line = "  status_is: response status differs from the expected status\n";
        let expected = if status == "200 OK" {
            expected_text.to_owned()
        } else {
            expected_text.replacen("  json_equals ", &format!("{status_line}  json_equals "), 1)
        };
        assert_eq!(timeless(&text), expected, "{status}");

        let (origin, server) = echo_server(2, status);
        let report = json_run(contract.path(), &origin, Some(PLANTED), 1);
        assert_key_only_authorizes(&server.join().unwrap(), 2);
        assert_eq!(report["status"], "assertion_failed");
    }
}

/// The request that would carry the echoed key in its path and query is
/// never sent, and the run says so in fixed words.
#[test]
fn an_echoed_key_is_never_sent_on_in_a_later_request() {
    let contract = TempContract::new("echo", &echo_contract());
    let reason = "request would carry the secret outside the Authorization header";
    for status in ["200 OK", "401 Unauthorized"] {
        // One connection is served. A second request would be the leak.
        let (origin, server) = echo_server(1, status);
        let text = text_run(contract.path(), &origin, Some(PLANTED), 3);
        assert_key_only_authorizes(&server.join().unwrap(), 1);
        let expected = format!(
            "whoami: passed\nagain: execution_error\nrun: execution_error ({reason}) in N ms\n"
        );
        assert_eq!(timeless(&text), expected, "{status}");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, request) = accept_request(&listener)?;
            let body = format!(r#"{{"id":"{PLANTED}","authorization":"Bearer {PLANTED}"}}"#);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).unwrap();
            drop(socket);
            // Nothing else may arrive while the run finishes.
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            let second = listener.accept().is_ok();
            Some((request, second))
        });
        let report = json_run(contract.path(), &origin, Some(PLANTED), 3);
        let (request, second) = server.join().unwrap().expect("one request");
        assert_key_only_authorizes(&[request], 1);
        assert!(!second, "a second request was sent");
        assert_eq!(report["reason"], reason);
        assert_eq!(step(&report, "whoami")["status"], "passed");
        assert_eq!(step(&report, "again")["status"], "execution_error");
        assert_eq!(step(&report, "again")["reason"], reason);
    }
}

/// A run writes nothing but its result: no file in the working directory or
/// in the temporary directory, with or without the key in it.
#[test]
fn a_run_with_a_key_leaves_no_file_behind() {
    let fixture = Fixture::start(StripeFault::None);
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("briven-v2-files-{}", std::process::id()));
    let (work, temp) = (base.join("work"), base.join("temp"));
    // A failed earlier run of this test with the same process ID leaves its
    // directory behind. Start from an empty one.
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&temp).unwrap();
    for name in CONTRACTS {
        for format in ["text", "json"] {
            // An absolute path, because the run starts in another directory.
            let contract = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(pack(name));
            let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
            command
                .arg("run")
                .arg(&contract)
                .args(["--base-url", &fixture.origin()])
                .args(["--allow-env", KEY_ENV, "--format", format])
                .current_dir(&work)
                .env(KEY_ENV, PLANTED);
            for variable in ["TEMP", "TMP", "TMPDIR"] {
                command.env(variable, &temp);
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
            assert_absent(&output, PLANTED, name);
        }
    }
    for directory in [&work, &temp] {
        let left: Vec<_> = std::fs::read_dir(directory).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
    }
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn transport_failures_with_a_key_in_play_print_only_fixed_text() {
    let contract = TempContract::new("failures", &echo_contract());
    // Refused connection: bound, never listening.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let origin = format!("http://{}", reserved.local_addr().unwrap());
    for format in ["text", "json"] {
        let output = briven(
            &[
                "run",
                contract.path(),
                "--base-url",
                &origin,
                "--allow-env",
                KEY_ENV,
                "--format",
                format,
            ],
            Some(PLANTED),
        );
        assert_eq!(output.status.code(), Some(3));
        assert!(stdout(&output).contains("connection failed"));
        assert!(output.stderr.is_empty());
        assert_absent(&output, PLANTED, "refused connection");
    }
    drop(reserved);

    // A peer that answers with the key instead of HTTP, then closes.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut socket, request) = accept_request(&listener)?;
        socket
            .write_all(format!("{PLANTED} is not HTTP\r\n\r\n").as_bytes())
            .unwrap();
        Some(request)
    });
    let output = briven(
        &[
            "run",
            contract.path(),
            "--base-url",
            &origin,
            "--allow-env",
            KEY_ENV,
        ],
        Some(PLANTED),
    );
    let request = server.join().unwrap().expect("the run must send a request");
    assert!(request.contains(PLANTED), "the request carried the key");
    assert_eq!(output.status.code(), Some(3));
    assert!(stdout(&output).contains("HTTP exchange failed"));
    assert!(output.stderr.is_empty());
    assert_absent(&output, PLANTED, "malformed response");
}

#[test]
fn no_command_prints_the_key() {
    let fixture = Fixture::start(StripeFault::None);
    let origin = fixture.origin();
    let origin = origin.as_str();
    let amount = pack(AMOUNT);
    let amount = amount.as_str();
    let commands: Vec<Vec<&str>> = vec![
        vec!["--help"],
        vec!["--version"],
        vec![],
        vec!["validate", amount],
        vec!["validate", "missing.contract.json"],
        vec!["validate", "../../examples/fixtures/invalid.json"],
        vec!["run"],
        vec!["run", amount],
        vec!["run", amount, "--format", "json"],
        vec!["run", amount, "--base-url", origin],
        vec!["run", amount, "--base-url", origin, "--format", "json"],
        vec!["run", amount, "--base-url", origin, "--allow-env", KEY_ENV],
        vec![
            "run",
            amount,
            "--base-url",
            origin,
            "--allow-env",
            KEY_ENV,
            "--format",
            "json",
        ],
        vec!["run", amount, "--base-url", origin, "--allow-env", PLANTED],
        vec!["run", amount, "--allow-env", KEY_ENV],
        vec!["run", "missing.contract.json", "--base-url", origin],
        vec!["run", V1_EXAMPLE, "--base-url", origin],
        vec!["unknown-command", PLANTED],
        vec!["run", amount, "--allow-host", PLANTED],
        vec!["run", amount, "--base-url", PLANTED],
        vec!["run", amount, "--format", PLANTED],
        vec!["validate", PLANTED],
        vec!["run", PLANTED],
    ];
    for command in commands {
        let output = briven(&command, Some(PLANTED));
        assert!(output.status.code().is_some(), "{command:?}");
        assert_absent(&output, PLANTED, &format!("{command:?}"));
    }
}

#[test]
fn ambient_proxy_settings_are_ignored_for_v2_requests() {
    let fixture = Fixture::start(StripeFault::None);
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let trap = format!("http://{}", proxy.local_addr().unwrap());
    let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
    command.args([
        "run",
        &pack(INVOICE),
        "--base-url",
        &fixture.origin(),
        "--allow-env",
        KEY_ENV,
        "--format",
        "json",
    ]);
    command.env(KEY_ENV, PLANTED);
    for name in [
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        command.env(name, &trap);
    }
    command.env("NO_PROXY", "").env("no_proxy", "");
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_absent(&output, PLANTED, "proxy environment");
}

// ---------------------------------------------------------------------------
// Output encoding
// ---------------------------------------------------------------------------

/// A pointer is the one place where a contract can put a character outside
/// ASCII into a result. `run --format json` writes it as an escape, for v1
/// and v2 contracts alike, and the document still parses to the pointer the
/// contract wrote. Text output escapes what a terminal would act on.
#[test]
fn a_run_writes_ascii_json_whatever_characters_a_pointer_holds() {
    // A direction override, a character outside the basic plane, a C1 control,
    // DEL and an accented letter.
    let pointer = "/a\u{202e}b\u{1f600}\u{85}\u{7f}\u{e9}";
    let escaped = r"/a\u202eb\ud83d\ude00\u0085\u007f\u00e9";
    let v1 = serde_json::json!({
        "version": 1, "id": "ascii-v1", "target": "local-demo",
        "steps": [{"id": "get", "method": "GET", "path": "/whoami",
                   "assertions": [{"op": "json_exists", "pointer": pointer}]}]
    });
    let mut v2 = v1.clone();
    v2["version"] = 2.into();
    v2["id"] = "ascii-v2".into();
    for contract in [v1, v2] {
        let file = TempContract::new("ascii", &contract);
        assert!(!std::fs::read(file.path()).unwrap().is_ascii());

        let (origin, server) = echo_server(1, "200 OK");
        let args = [
            "run",
            file.path(),
            "--base-url",
            &origin,
            "--format",
            "json",
        ];
        let output = briven(&args, None);
        assert_eq!(server.join().unwrap().len(), 1);
        let raw = stdout(&output);
        assert_eq!(output.status.code(), Some(1), "{raw}");
        assert!(output.stderr.is_empty());
        let visible = |byte: u8| (0x20..0x7f).contains(&byte);
        assert!(raw.ends_with('\n') && raw.trim_end().bytes().all(visible));
        assert_eq!(raw.matches(escaped).count(), 1, "{raw}");
        let report: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(report["steps"][0]["assertions"][0]["pointer"], pointer);
        assert_value_free(&report, Some(&contract));

        let (origin, server) = echo_server(1, "200 OK");
        let output = briven(&["run", file.path(), "--base-url", &origin], None);
        assert_eq!(server.join().unwrap().len(), 1);
        let text = stdout(&output);
        assert_eq!(output.status.code(), Some(1), "{text}");
        let acted_on = |character: char| {
            (character.is_control() && character != '\n') || character == '\u{202e}'
        };
        assert!(!text.contains(acted_on), "{text:?}");
        assert!(text.contains(r#"  json_exists "/a\u{202e}b"#), "{text:?}");
    }
}
