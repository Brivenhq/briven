//! End-to-end for run history: the real `briven` binary saving results with
//! `run --history` and reporting them with `history`, against fixtures served
//! in-process on fresh loopback ports. No test contacts a remote host.
use briven_mock::{Mode, StripeFault};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

const EXAMPLE: &str = "../../examples/invoice.contract.json";
const STRIPE_AMOUNT: &str = "../../contracts/stripe-test/payment-intent-amount.contract.json";
const VALUE_DIFFERS: &str = "value differs from the expected value";

/// The variable the Stripe pack names, and a fake test-mode value planted in
/// it. Key-shaped fixtures are written in pieces, so this file holds nothing a
/// secret scanner reports. No eight characters of the value in a row can occur
/// in output by chance.
const KEY_ENV: &str = "STRIPE_TEST_KEY";
const PLANTED: &str = concat!("sk_", "test_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");
const LIVE: &str = concat!("sk_", "live_", "PLANTEDsecretVALUEq7Xw8Zk9Jy");

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(mode: Mode) -> Self {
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
                    served = briven_mock::serve(listener, mode) => served.unwrap(),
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

/// A folder of one test under Cargo's temporary directory. Whatever an
/// earlier run left there is removed first; the folder itself is not created.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let name = format!("briven-history-{label}-{}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("a Unicode test path")
    }

    /// The folder's own name, which is unique to one test.
    fn name(&self) -> &str {
        let name = self.0.file_name().expect("a folder name");
        name.to_str().expect("a Unicode test path")
    }

    /// The names in the folder, sorted.
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.0)
            .expect("the folder exists")
            .map(|item| item.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Every file name and every file's bytes, as one text.
    fn everything(&self) -> String {
        let mut text = String::new();
        for name in self.names() {
            let bytes = std::fs::read(self.0.join(&name)).unwrap();
            text.push_str(&name);
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
        text
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Runs the CLI. The pack's variable is unset unless `key` is given.
fn briven(args: &[&str], key: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_briven"));
    command.args(args).env_remove(KEY_ENV);
    if let Some(key) = key {
        command.env(KEY_ENV, key);
    }
    command.output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

/// A v1 run of the example with `--history`, in JSON. Returns the result.
fn example_run(origin: &str, history: &Scratch, code: i32) -> (Value, Vec<u8>) {
    let args = [
        "run",
        EXAMPLE,
        "--base-url",
        origin,
        "--format",
        "json",
        "--history",
        history.path(),
    ];
    let output = briven(&args, None);
    assert_eq!(output.status.code(), Some(code), "{}", stdout(&output));
    assert!(output.stderr.is_empty(), "{}", stderr(&output));
    let report = serde_json::from_slice(&output.stdout).expect("one JSON document");
    (report, output.stdout)
}

/// The file name `briven run --history` gives a result: its start time
/// without `-` and `:` and with nine fraction digits, its run id, `.json`.
fn saved_name(started_at: &str, run_id: &str) -> String {
    let time = started_at.strip_suffix('Z').expect("a UTC time");
    let (second, fraction) = time.split_once('.').unwrap_or((time, ""));
    let kept = |character: &char| character.is_ascii_digit() || *character == 'T';
    let second: String = second.chars().filter(kept).collect();
    format!("{second}.{fraction:0<9}Z-{run_id}.json")
}

fn history_json(history: &Scratch) -> Value {
    let output = briven(&["history", history.path(), "--format", "json"], None);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stderr.is_empty());
    let raw = stdout(&output);
    assert_eq!(raw.lines().count(), 1);
    assert!(raw.is_ascii() && raw.ends_with('\n'));
    assert!(!raw.contains(history.name()), "the folder is not named");
    let report: Value = serde_json::from_str(&raw).expect("one JSON document");
    assert_report_shape(&report);
    report
}

fn history_text(history: &Scratch) -> String {
    let output = briven(&["history", history.path()], None);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stderr.is_empty());
    let text = stdout(&output);
    assert!(!text.contains(history.name()), "the folder is not named");
    assert_text_shape(&text);
    text
}

// ---------------------------------------------------------------------------
// The shape of a history report
//
// A report is built from fixed words, numbers, timestamps, run ids, digests,
// host names and the slugs of contracts and steps. These checks accept nothing
// else, so a line or a field that could carry other text from a saved file
// fails them.
// ---------------------------------------------------------------------------

const RUN_STATUSES: [&str; 4] = ["passed", "assertion_failed", "invalid", "execution_error"];
const OPERATORS: [&str; 6] = [
    "status_is",
    "json_equals",
    "json_exists",
    "json_equals_capture",
    "json_items_unique",
    "unrecognized",
];
/// Every fixed reason a history report can show.
const REASONS: [&str; 40] = [
    "contract file unreadable",
    "invalid contract",
    "forbidden origin",
    "invalid allowed host",
    "remote host not confirmed",
    "contract declares no remote host",
    "conflicting destination options",
    "loopback origin not confirmed",
    "remote transport unavailable",
    "invalid allowed environment variable",
    "secret environment variable not confirmed",
    "secret environment variable not set",
    "secret value unusable",
    "live credential refused",
    "credential is not a test-mode key for this host",
    "credential is a test-mode key for another host",
    "credential is not a token for this host",
    "credential is a token for another host",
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
    "response status differs from the expected status",
    "response body is not valid JSON",
    "no value exists at the pointer",
    VALUE_DIFFERS,
    "the referenced step has no captured JSON body",
    "no value exists at the capture pointer",
    "value is not an array",
    "an item has no value at the key pointer",
    "an item appears more than once",
    "item count differs from the expected count",
    "unrecognized reason",
];

fn is_slug(text: &str) -> bool {
    let mut bytes = text.bytes();
    let rest =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte);
    text.len() <= 64 && bytes.next().is_some_and(|b| b.is_ascii_lowercase()) && bytes.all(rest)
}

fn is_host(text: &str) -> bool {
    let label = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    text.contains('.')
        && text
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(label))
}

fn is_hex(text: &str, length: usize) -> bool {
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    text.len() == length && text.bytes().all(hex)
}

fn is_run_id(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| is_hex(g, n))
}

/// `2026-12-18T05:19:01.4473453Z`: a date, a time, an optional fraction, UTC.
fn is_timestamp(text: &str) -> bool {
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

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.len() <= 6 && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap_or_else(|| panic!("not an object: {value}"))
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

fn text_of(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("not a string: {value}"))
}

fn null_or(value: &Value, valid: impl Fn(&str) -> bool) -> bool {
    value.is_null() || value.as_str().is_some_and(valid)
}

fn assert_run_shape(run: &Value, extra: &[&str]) {
    let mut fields = vec![
        "contract_sha256",
        "reason",
        "run_id",
        "started_at",
        "status",
    ];
    fields.extend(extra);
    fields.sort_unstable();
    assert_eq!(keys(run), fields, "{run}");
    assert!(is_run_id(text_of(&run["run_id"])), "{run}");
    assert!(is_timestamp(text_of(&run["started_at"])), "{run}");
    assert!(RUN_STATUSES.contains(&text_of(&run["status"])), "{run}");
    assert!(null_or(&run["reason"], |r| REASONS.contains(&r)), "{run}");
    assert!(null_or(&run["contract_sha256"], |d| is_hex(d, 64)), "{run}");
}

/// Checks every field of a JSON history report.
fn assert_report_shape(report: &Value) {
    let top = [
        "contracts",
        "files_not_read",
        "files_skipped",
        "history_version",
        "not_run",
        "results_read",
    ];
    assert_eq!(keys(report), top, "{report}");
    assert_eq!(report["history_version"], 1);
    for count in ["results_read", "files_skipped", "files_not_read"] {
        assert!(report[count].is_u64(), "{report}");
    }
    for refused in report["not_run"].as_array().unwrap() {
        assert_run_shape(refused, &["contract_id"]);
        assert!(null_or(&refused["contract_id"], is_slug), "{refused}");
    }
    let evaluated = ["passed", "assertion_failed"];
    for contract in report["contracts"].as_array().unwrap() {
        let mut fields = vec!["changes", "contract_id", "current", "environment", "runs"];
        if contract.get("host").is_some() {
            fields.push("host");
            assert!(is_host(text_of(&contract["host"])), "{contract}");
            assert_eq!(contract["environment"], "remote");
        } else {
            assert_eq!(contract["environment"], "local-demo");
        }
        fields.sort_unstable();
        assert_eq!(keys(contract), fields, "{contract}");
        assert!(is_slug(text_of(&contract["contract_id"])), "{contract}");
        let current = &contract["current"];
        if !current.is_null() {
            let fields = ["failing", "runs", "since", "status"];
            assert_eq!(keys(current), fields, "{current}");
            assert!(evaluated.contains(&text_of(&current["status"])));
            assert!(is_timestamp(text_of(&current["since"])));
            assert!(current["runs"].is_u64());
            let failing = current["failing"].as_array().unwrap();
            assert!(failing.is_empty() || current["status"] == "assertion_failed");
            for step in failing {
                assert_eq!(keys(step), ["assertions", "id"], "{step}");
                assert!(is_slug(text_of(&step["id"])), "{step}");
                for check in step["assertions"].as_array().unwrap() {
                    assert_eq!(keys(check), ["index", "operator", "reason"], "{check}");
                    assert!((1..=20).contains(&check["index"].as_u64().unwrap()));
                    assert!(OPERATORS.contains(&text_of(&check["operator"])), "{check}");
                    assert!(
                        null_or(&check["reason"], |r| REASONS.contains(&r)),
                        "{check}"
                    );
                }
            }
        }
        for run in contract["runs"].as_array().unwrap() {
            assert_run_shape(run, &[]);
        }
        for change in contract["changes"].as_array().unwrap() {
            let fields = [
                "at",
                "contract_changed",
                "from",
                "previous_at",
                "previous_run_id",
                "run_id",
                "steps",
                "to",
            ];
            assert_eq!(keys(change), fields, "{change}");
            assert!(is_timestamp(text_of(&change["at"])));
            assert!(is_timestamp(text_of(&change["previous_at"])));
            assert!(is_run_id(text_of(&change["run_id"])));
            assert!(is_run_id(text_of(&change["previous_run_id"])));
            assert!(evaluated.contains(&text_of(&change["from"])));
            assert!(evaluated.contains(&text_of(&change["to"])));
            assert!(change["contract_changed"].is_boolean());
            for step in change["steps"].as_array().unwrap() {
                let fields = ["assertions", "assertions_compared", "from", "id", "to"];
                assert_eq!(keys(step), fields, "{step}");
                assert!(is_slug(text_of(&step["id"])), "{step}");
                let from = text_of(&step["from"]);
                assert!(
                    from == "not evaluated" || evaluated.contains(&from),
                    "{step}"
                );
                assert!(evaluated.contains(&text_of(&step["to"])), "{step}");
                assert!(step["assertions_compared"].is_boolean());
                for check in step["assertions"].as_array().unwrap() {
                    let fields = [
                        "from",
                        "index",
                        "operator",
                        "previous_reason",
                        "reason",
                        "to",
                    ];
                    assert_eq!(keys(check), fields, "{check}");
                    assert!((1..=20).contains(&check["index"].as_u64().unwrap()));
                    assert!(OPERATORS.contains(&text_of(&check["operator"])), "{check}");
                    let from = text_of(&check["from"]);
                    assert!(["passed", "failed", "not evaluated"].contains(&from));
                    assert!(["passed", "failed"].contains(&text_of(&check["to"])));
                    for reason in ["reason", "previous_reason"] {
                        assert!(null_or(&check[reason], |r| REASONS.contains(&r)), "{check}");
                    }
                }
            }
        }
    }
}

/// `status` or `status (reason)`.
fn is_status_and_reason(text: &str) -> bool {
    match text.split_once(" (") {
        Some((status, reason)) => {
            let reason = reason.strip_suffix(')');
            RUN_STATUSES.contains(&status) && reason.is_some_and(|r| REASONS.contains(&r))
        }
        None => RUN_STATUSES.contains(&text),
    }
}

/// `N word(s)`.
fn is_count(text: &str, word: &str) -> bool {
    text.strip_suffix(word).is_some_and(is_number)
}

fn is_check_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("assertion ") else {
        return line == "assertions not compared: the two runs list different checks for this step";
    };
    let Some((head, tail)) = rest.split_once("): ") else {
        return false;
    };
    let Some((index, operator)) = head.split_once(" (") else {
        return false;
    };
    let (outcomes, reasons) = match tail.split_once(" (") {
        Some((outcomes, reasons)) => (outcomes, reasons.strip_suffix(')')),
        None => (tail, Some("")),
    };
    let known = |reason: &str| REASONS.contains(&reason);
    let Some((from, to)) = outcomes.split_once(" -> ") else {
        // An assertion that fails now: its reason and nothing else.
        return is_number(index) && OPERATORS.contains(&operator) && known(tail);
    };
    let reasons = reasons.is_some_and(|reasons| match reasons.split_once("; was: ") {
        Some((now, before)) => known(now) && known(before),
        None => reasons.is_empty() || known(reasons.strip_prefix("was: ").unwrap_or(reasons)),
    });
    is_number(index)
        && OPERATORS.contains(&operator)
        && ["passed", "failed", "not evaluated"].contains(&from)
        && ["passed", "failed"].contains(&to)
        && reasons
        && !tail.ends_with(" ()")
}

/// Checks every line of a text history report.
fn assert_text_shape(text: &str) {
    let evaluated = |status: &str| ["passed", "assertion_failed"].contains(&status);
    let headline = |line: &str| {
        let Some(rest) = line.strip_prefix("history: ") else {
            return false;
        };
        let mut parts = rest.split(", ");
        let read = parts.next().is_some_and(|p| is_count(p, " result(s) read"));
        read && parts.all(|part| {
            is_count(part, " file(s) skipped")
                || is_count(part, " older file(s) not read (limit 10000)")
        })
    };
    let contract_line = |line: &str| {
        let Some((id, rest)) = line.split_once(" (") else {
            return false;
        };
        let Some((place, runs)) = rest.split_once("): ") else {
            return false;
        };
        let place = match place.strip_prefix("remote, ") {
            Some(host) => is_host(host),
            None => place == "local-demo",
        };
        is_slug(id) && place && is_count(runs, " run(s)")
    };
    let now_line = |rest: &str| {
        let Some((status, tail)) = rest.split_once(" since ") else {
            return rest == "no judged run";
        };
        let Some((since, runs)) = tail.split_once(" (") else {
            return false;
        };
        evaluated(status) && is_timestamp(since) && is_count(runs, " judged run(s))")
    };
    let changed_line = |rest: &str| {
        let note = "; the contract file differs between these runs";
        let rest = rest.strip_suffix(note).unwrap_or(rest);
        let Some((at, tail)) = rest.split_once(": ") else {
            return false;
        };
        let Some((statuses, previous)) = tail.split_once(" (previous judged run ") else {
            return false;
        };
        let statuses = statuses.split_once(" -> ");
        is_timestamp(at)
            && statuses.is_some_and(|(from, to)| evaluated(from) && evaluated(to))
            && previous.strip_suffix(')').is_some_and(is_timestamp)
    };
    let step_line = |rest: &str| {
        let Some((id, statuses)) = rest.split_once(": ") else {
            return false;
        };
        let statuses = statuses.split_once(" -> ");
        is_slug(id)
            && statuses.is_some_and(|(from, to)| {
                (from == "not evaluated" || evaluated(from)) && evaluated(to)
            })
    };
    let run_line = |line: &str| {
        let Some((at, rest)) = line.split_once("  ") else {
            return false;
        };
        let (status, contract) = match rest.split_once("  same file as contract ") {
            Some((status, contract)) => (status, is_slug(contract)),
            None => (rest, true),
        };
        is_timestamp(at) && is_status_and_reason(status) && contract
    };
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    assert!(headline(first), "not a headline: {first:?}");
    for line in lines {
        let known = if line.is_empty() {
            true
        } else if let Some(rest) = line.strip_prefix("      ") {
            is_check_line(rest)
        } else if let Some(rest) = line.strip_prefix("    ") {
            let failing = rest.strip_prefix("failing step ");
            match rest.strip_prefix("step ") {
                Some(step) => step_line(step),
                None if failing.is_some() => failing
                    .and_then(|id| id.strip_suffix(':'))
                    .is_some_and(is_slug),
                None => {
                    let earlier = rest.strip_prefix("... and ");
                    earlier.is_some_and(|n| is_count(n, " earlier run(s)")) || run_line(rest)
                }
            }
        } else if let Some(rest) = line.strip_prefix("  ") {
            if let Some(now) = rest.strip_prefix("now: ") {
                now_line(now)
            } else if let Some(changed) = rest.strip_prefix("changed at ") {
                changed_line(changed)
            } else if let Some(latest) = rest.strip_prefix("latest run was not judged: ") {
                let parts = latest.rsplit_once(" at ");
                parts.is_some_and(|(status, at)| is_status_and_reason(status) && is_timestamp(at))
            } else if let Some(earlier) = rest.strip_prefix("... and ") {
                is_count(earlier, " earlier change(s)") || is_count(earlier, " earlier result(s)")
            } else {
                rest == "no behavior change between judged runs"
                    || rest == "runs, newest first:"
                    || run_line(rest)
            }
        } else if let Some(rest) = line.strip_prefix("not run: ") {
            is_count(rest, " result(s) without a contract id, newest first")
        } else {
            contract_line(line)
        };
        assert!(known, "a line that no report is built from: {line:?}");
    }
    assert!(text.ends_with('\n') && !text.contains('\r'), "{text:?}");
    assert!(text.is_ascii(), "{text:?}");
}

/// Whether `text` is one Markdown code span whose content `valid` accepts.
fn spanned(text: &str, valid: impl Fn(&str) -> bool) -> bool {
    let inner = text.strip_prefix('`').and_then(|t| t.strip_suffix('`'));
    inner.is_some_and(|inner| !inner.contains('`') && valid(inner))
}

/// `` `local-demo` `` or `` `remote`, `host` ``.
fn is_place_markdown(text: &str) -> bool {
    match text.strip_prefix("`remote`, ") {
        Some(host) => spanned(host, is_host),
        None => text == "`local-demo`",
    }
}

/// `` `status` `` or `` `status` (reason) ``.
fn is_status_markdown(text: &str) -> bool {
    let status = |text: &str| spanned(text, |s| RUN_STATUSES.contains(&s));
    match text.split_once(" (") {
        Some((label, reason)) => {
            let reason = reason.strip_suffix(')');
            status(label) && reason.is_some_and(|r| REASONS.contains(&r))
        }
        None => status(text),
    }
}

/// `` `contract` (place) ``, and what follows it.
fn subject_markdown(text: &str) -> Option<&str> {
    let (contract, rest) = text.split_once(" (")?;
    let (place, rest) = rest.split_once(')')?;
    (spanned(contract, is_slug) && is_place_markdown(place)).then_some(rest)
}

/// Checks every line of a Markdown history report.
fn assert_markdown_shape(text: &str) {
    let evaluated = |text: &str| spanned(text, |s| ["passed", "assertion_failed"].contains(&s));
    let counts = |line: &str| {
        let Some(rest) = line.strip_suffix('.') else {
            return false;
        };
        let mut parts = rest.split(", ");
        let read = parts.next().is_some_and(|p| is_count(p, " result(s) read"));
        read && parts.all(|part| {
            is_count(part, " file(s) skipped")
                || is_count(part, " older file(s) not read (limit 10000)")
        })
    };
    let row = |line: &str| {
        let inner = line.strip_prefix("| ").and_then(|l| l.strip_suffix(" |"));
        let cells: Vec<&str> = inner.map(|i| i.split(" | ").collect()).unwrap_or_default();
        let [contract, place, runs, latest, now, since] = cells.as_slice() else {
            return false;
        };
        let judged = evaluated(now) && spanned(since, is_timestamp);
        spanned(contract, is_slug)
            && is_place_markdown(place)
            && is_number(runs)
            && is_status_markdown(latest)
            && (judged || (*now == "no judged run" && since.is_empty()))
    };
    let failing = |item: &str| {
        let Some(rest) = subject_markdown(item).and_then(|r| r.strip_prefix(", step ")) else {
            return false;
        };
        match rest.split_once(", ") {
            Some((step, check)) => {
                let plain = check.replacen("(`", "(", 1).replacen("`)", ")", 1);
                spanned(step, is_slug)
                    && check.matches('`').count() == 2
                    && !plain.contains(" -> ")
                    && is_check_line(&plain)
            }
            None => spanned(rest, is_slug),
        }
    };
    let change = |item: &str| {
        let note = "; the contract file differs between these runs";
        let item = item.strip_suffix(note).unwrap_or(item);
        let Some(rest) = subject_markdown(item).and_then(|r| r.strip_prefix(" at ")) else {
            return false;
        };
        let Some((at, rest)) = rest.split_once(": ") else {
            return false;
        };
        let Some((statuses, previous)) = rest.split_once(" (previous judged run ") else {
            return false;
        };
        let statuses = statuses.split_once(" -> ");
        spanned(at, is_timestamp)
            && statuses.is_some_and(|(from, to)| evaluated(from) && evaluated(to))
            && previous
                .strip_suffix(')')
                .is_some_and(|p| spanned(p, is_timestamp))
    };
    let step = |item: &str| {
        let Some((id, statuses)) = item.split_once(": ") else {
            return false;
        };
        let statuses = statuses.split_once(" -> ");
        spanned(id, is_slug)
            && statuses.is_some_and(|(from, to)| {
                (from == "not evaluated" || evaluated(from)) && evaluated(to)
            })
    };
    let check = |item: &str| {
        let plain = item.replacen("(`", "(", 1).replacen("`)", ")", 1);
        let spans = if item.starts_with("assertions not compared") {
            0
        } else {
            2
        };
        item.matches('`').count() == spans
            && (spans == 0 || plain.contains(" -> "))
            && is_check_line(&plain)
    };
    let refused = |item: &str| {
        let Some((at, rest)) = item.split_once(": ") else {
            return false;
        };
        let (status, contract) = match rest.split_once(", same file as contract ") {
            Some((status, contract)) => (status, spanned(contract, is_slug)),
            None => (rest, true),
        };
        spanned(at, is_timestamp) && is_status_markdown(status) && contract
    };
    const FAILING: &str = "Failing now:";
    const CHANGES: &str = "Behavior changes between judged runs, newest first:";
    const REFUSED: &str =
        "Results without a contract id (runs refused before they started), newest first:";
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("#### Run history"), "{text:?}");
    assert_eq!(lines.next(), Some(""), "{text:?}");
    assert!(lines.next().is_some_and(counts), "{text:?}");
    let mut section = "";
    for line in lines {
        let known = if line.is_empty() {
            true
        } else if [FAILING, CHANGES, REFUSED].contains(&line) {
            section = line;
            true
        } else if line == "| Contract | Environment | Runs | Latest run | Behavior now | Since |"
            || line == "| --- | --- | --- | --- | --- | --- |"
            || line == "No behavior change between judged runs."
        {
            section.is_empty() || line.starts_with("No ") && section == FAILING
        } else if line.starts_with("| ") {
            section.is_empty() && row(line)
        } else if let Some(item) = line.strip_prefix("    - ") {
            section == CHANGES && check(item)
        } else if let Some(item) = line.strip_prefix("  - step ") {
            section == CHANGES && step(item)
        } else if let Some(rest) = line.strip_prefix("- ... and ") {
            match section {
                FAILING => is_count(rest, " more failing step(s) or assertion(s)"),
                CHANGES => is_count(rest, " earlier change(s)"),
                REFUSED => is_count(rest, " earlier result(s)"),
                _ => false,
            }
        } else if let Some(item) = line.strip_prefix("- ") {
            match section {
                FAILING => failing(item),
                CHANGES => change(item),
                REFUSED => refused(item),
                _ => false,
            }
        } else {
            false
        };
        assert!(known, "a line that no report is built from: {line:?}");
    }
    assert!(text.ends_with('\n') && !text.contains('\r'), "{text:?}");
    assert!(text.is_ascii(), "{text:?}");
}

fn history_markdown(history: &Scratch) -> String {
    let args = ["history", history.path(), "--format", "markdown"];
    let output = briven(&args, None);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(output.stderr.is_empty());
    let text = stdout(&output);
    assert!(!text.contains(history.name()), "the folder is not named");
    assert_markdown_shape(&text);
    text
}

#[test]
fn the_shape_checks_refuse_anything_a_report_is_not_built_from() {
    let refused = |text: &str| {
        let text = text.to_owned();
        std::panic::catch_unwind(move || assert_text_shape(&text)).is_err()
    };
    let good = "history: 3 result(s) read, 1 file(s) skipped\n\
        \n\
        invoice-roundtrip (local-demo): 2 run(s)\n\
        \x20 now: assertion_failed since 2026-12-18T04:00:00.25Z (1 judged run(s))\n\
        \x20 changed at 2026-12-18T04:00:00.25Z: passed -> assertion_failed \
        (previous judged run 2026-12-17T04:00:01Z)\n\
        \x20   step retrieve: passed -> assertion_failed\n\
        \x20     assertion 2 (json_equals_capture): passed -> failed \
        (value differs from the expected value)\n\
        \x20 runs, newest first:\n\
        \x20   2026-12-18T04:00:00.25Z  assertion_failed\n\
        \x20   2026-12-17T04:00:01Z  passed\n\
        \n\
        not run: 1 result(s) without a contract id, newest first\n\
        \x20 2026-12-18T05:00:00Z  invalid (live credential refused)  same file as contract \
        invoice-roundtrip\n";
    assert!(!refused(good));
    for (from, to) in [
        (
            "invoice-roundtrip (local-demo)",
            "Invoice Roundtrip (local-demo)",
        ),
        (
            "invoice-roundtrip (local-demo)",
            "invoice-roundtrip (q7Xw8Zk9Jy)",
        ),
        (
            "(local-demo): 2 run(s)",
            "(remote, API.EXAMPLE.COM): 2 run(s)",
        ),
        ("step retrieve:", "step q7Xw8Zk9Jy!:"),
        ("(json_equals_capture)", "(json_equals_capture \"/amount\")"),
        (
            "(value differs from the expected value)",
            "(got q7Xw8Zk9Jy)",
        ),
        (
            "(value differs from the expected value)",
            "(value differs; key ends in k9Jy)",
        ),
        (
            "2026-12-17T04:00:01Z  passed",
            "2026-12-17T04:00:01Z  passed (key k9Jy)",
        ),
        (
            "2026-12-17T04:00:01Z  passed",
            "2026-12-17T04:00:01Z  passed  key k9Jy",
        ),
        ("(live credential refused)", "(sk_test_PLAN)"),
        (
            "same file as contract invoice-roundtrip",
            "same file as contract ../x",
        ),
        (
            "history: 3 result(s) read",
            "history: 3 result(s) read from /home/q7Xw8Zk9Jy",
        ),
        ("  runs, newest first:", "  key: q7Xw8Zk9Jy"),
        ("since 2026-12-18T04:00:00.25Z", "since q7Xw8Zk9Jy"),
    ] {
        assert!(good.contains(from), "{from}");
        assert!(refused(&good.replace(from, to)), "{to}");
    }
    assert!(
        refused("history: 0 result(s) read"),
        "a report ends with a line break"
    );
    assert!(refused("no headline\n"));
    // The line that says what fails now takes a fixed reason and nothing else.
    let failing = good.replace(
        "\x20 changed at",
        "\x20   failing step retrieve:\n\
         \x20     assertion 2 (json_equals_capture): value differs from the expected value\n\
         \x20 changed at",
    );
    assert!(!refused(&failing));
    for (from, to) in [
        ("failing step retrieve:", "failing step q7Xw8Zk9Jy!:"),
        ("failing step retrieve:", "failing step retrieve: k9Jy"),
        (
            "(json_equals_capture): value differs from the expected value",
            "(json_equals_capture): got q7Xw8Zk9Jy",
        ),
    ] {
        assert!(failing.contains(from), "{from}");
        assert!(refused(&failing.replace(from, to)), "{to}");
    }

    // The same for a Markdown report.
    let refused = |text: &str| {
        let text = text.to_owned();
        std::panic::catch_unwind(move || assert_markdown_shape(&text)).is_err()
    };
    let good = "#### Run history\n\
        \n\
        4 result(s) read, 1 file(s) skipped.\n\
        \n\
        | Contract | Environment | Runs | Latest run | Behavior now | Since |\n\
        | --- | --- | --- | --- | --- | --- |\n\
        | `invoice-roundtrip` | `local-demo` | 2 | `assertion_failed` | `assertion_failed` \
        | `2026-12-18T04:00:00.25Z` |\n\
        | `stripe-invoice-total` | `remote`, `api.stripe.com` | 1 \
        | `execution_error` (connection failed) | no judged run |  |\n\
        \n\
        Failing now:\n\
        \n\
        - `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 \
        (`json_equals_capture`): value differs from the expected value\n\
        \n\
        Behavior changes between judged runs, newest first:\n\
        \n\
        - `invoice-roundtrip` (`local-demo`) at `2026-12-18T04:00:00.25Z`: `passed` -> \
        `assertion_failed` (previous judged run `2026-12-17T04:00:01Z`)\n\
        \x20 - step `retrieve`: `passed` -> `assertion_failed`\n\
        \x20   - assertion 2 (`json_equals_capture`): passed -> failed \
        (value differs from the expected value)\n\
        \n\
        Results without a contract id (runs refused before they started), newest first:\n\
        \n\
        - `2026-12-18T05:00:00Z`: `invalid` (live credential refused), same file as contract \
        `invoice-roundtrip`\n";
    assert!(!refused(good));
    for (from, to) in [
        ("| `invoice-roundtrip` |", "| `Invoice Roundtrip` |"),
        ("| `invoice-roundtrip` |", "| invoice-roundtrip |"),
        ("| `invoice-roundtrip` |", "| `invoice`<b>`roundtrip` |"),
        ("| `local-demo` |", "| `q7Xw8Zk9Jy` |"),
        ("`remote`, `api.stripe.com`", "`remote`, `API.EXAMPLE.COM`"),
        ("`remote`, `api.stripe.com`", "`remote`, [x](http://k9Jy)"),
        ("(connection failed)", "(key k9Jy)"),
        ("| no judged run |  |", "| no judged run | k9Jy |"),
        ("| 2 |", "| 2 runs to k9Jy |"),
        (
            "step `retrieve`, assertion 2",
            "step `q7Xw8Zk9Jy!`, assertion 2",
        ),
        ("step `retrieve`, assertion 2", "step retrieve, assertion 2"),
        (
            "(`json_equals_capture`): value differs from the expected value",
            "(`json_equals_capture`): got q7Xw8Zk9Jy",
        ),
        (
            "(`json_equals_capture`): value differs from the expected value",
            "(`json_equals_capture \"/amount\"`): value differs from the expected value",
        ),
        ("at `2026-12-18T04:00:00.25Z`:", "at `q7Xw8Zk9Jy`:"),
        (
            "at `2026-12-18T04:00:00.25Z`:",
            "at 2026-12-18T04:00:00.25Z:",
        ),
        ("- step `retrieve`: `passed`", "- step `retrieve`: `k9Jy`"),
        (
            "passed -> failed (value differs from the expected value)",
            "passed -> failed (value differs; key ends in k9Jy)",
        ),
        ("(live credential refused)", "(sk_test_PLAN)"),
        (
            "same file as contract `invoice-roundtrip`",
            "same file as contract `../x`",
        ),
        ("4 result(s) read", "4 result(s) read from /home/q7Xw8Zk9Jy"),
        ("Failing now:", "Failing now: k9Jy"),
        ("#### Run history", "#### Run history of k9Jy"),
    ] {
        assert!(good.contains(from), "{from}");
        assert!(refused(&good.replace(from, to)), "{to}");
    }
    assert!(refused("#### Run history\n\n0 result(s) read."));
    assert!(refused("0 result(s) read.\n"));
    // A line is accepted only in the part of the report it belongs to.
    assert!(refused(&good.replace("Failing now:\n\n", "")));
}

#[test]
fn a_regression_after_a_pass_is_flagged_with_the_time_of_both_runs() {
    let history = Scratch::new("regression");
    let healthy = Fixture::start(Mode::Healthy);
    let regressed = Fixture::start(Mode::Regression);

    let (first, first_bytes) = example_run(&healthy.origin(), &history, 0);
    assert_eq!(first["status"], "passed");
    // One run, one file, and nothing to compare it with yet.
    let report = history_json(&history);
    assert_eq!(report["results_read"], 1);
    assert_eq!(report["contracts"][0]["changes"], json!([]));

    let (second, second_bytes) = example_run(&regressed.origin(), &history, 1);
    assert_eq!(second["status"], "assertion_failed");
    assert_ne!(first["run_id"], second["run_id"]);

    // Each file is named by its run's start time and run id, and holds the
    // document that `--format json` printed for that run, byte for byte.
    let names = history.names();
    assert_eq!(names.len(), 2);
    for (result, bytes) in [(&first, &first_bytes), (&second, &second_bytes)] {
        let run_id = text_of(&result["run_id"]);
        let name = names.iter().find(|name| name.contains(run_id));
        let name = name.unwrap_or_else(|| panic!("no file for run {run_id}: {names:?}"));
        let (time, rest) = name.split_at(26);
        let digits =
            |range: std::ops::Range<usize>| time[range].bytes().all(|b| b.is_ascii_digit());
        assert!(
            digits(0..8) && &time[8..9] == "T" && digits(9..15),
            "{name}"
        );
        assert!(
            &time[15..16] == "." && digits(16..25) && &time[25..] == "Z",
            "{name}"
        );
        assert_eq!(rest, format!("-{run_id}.json"));
        let started_at = text_of(&result["started_at"]);
        let compact: String = started_at[..19]
            .chars()
            .filter(|c| !"-:".contains(*c))
            .collect();
        assert_eq!(&time[..15], compact, "{name}");
        assert_eq!(
            &std::fs::read(history.0.join(name)).unwrap(),
            bytes,
            "{name}"
        );
    }

    let report = history_json(&history);
    assert_eq!(report["results_read"], 2);
    assert_eq!(report["files_skipped"], 0);
    assert_eq!(report["not_run"], json!([]));
    let contract = &report["contracts"][0];
    assert_eq!(report["contracts"].as_array().unwrap().len(), 1);
    assert_eq!(contract["contract_id"], "invoice-roundtrip");
    assert_eq!(contract["environment"], "local-demo");
    let failing = json!([{"id": "retrieve", "assertions": [
        {"index": 2, "operator": "json_equals_capture", "reason": VALUE_DIFFERS},
    ]}]);
    let current = json!({"status": "assertion_failed", "since": second["started_at"], "runs": 1,
                         "failing": failing});
    assert_eq!(contract["current"], current);
    let runs = json!([
        {"run_id": first["run_id"], "started_at": first["started_at"], "status": "passed",
         "reason": null, "contract_sha256": first["contract_sha256"]},
        {"run_id": second["run_id"], "started_at": second["started_at"],
         "status": "assertion_failed", "reason": null,
         "contract_sha256": second["contract_sha256"]},
    ]);
    assert_eq!(contract["runs"], runs);
    let change = json!({
        "at": second["started_at"],
        "run_id": second["run_id"],
        "previous_at": first["started_at"],
        "previous_run_id": first["run_id"],
        "from": "passed",
        "to": "assertion_failed",
        "contract_changed": false,
        "steps": [{
            "id": "retrieve",
            "from": "passed",
            "to": "assertion_failed",
            "assertions_compared": true,
            "assertions": [{"index": 2, "operator": "json_equals_capture", "from": "passed",
                            "to": "failed", "reason": VALUE_DIFFERS, "previous_reason": null}],
        }],
    });
    assert_eq!(contract["changes"], json!([change]));

    let (at, previous) = (
        text_of(&second["started_at"]),
        text_of(&first["started_at"]),
    );
    let expected = format!(
        "history: 2 result(s) read\n\
         \n\
         invoice-roundtrip (local-demo): 2 run(s)\n\
         \x20 now: assertion_failed since {at} (1 judged run(s))\n\
         \x20   failing step retrieve:\n\
         \x20     assertion 2 (json_equals_capture): {VALUE_DIFFERS}\n\
         \x20 changed at {at}: passed -> assertion_failed (previous judged run {previous})\n\
         \x20   step retrieve: passed -> assertion_failed\n\
         \x20     assertion 2 (json_equals_capture): passed -> failed ({VALUE_DIFFERS})\n\
         \x20 runs, newest first:\n\
         \x20   {at}  assertion_failed\n\
         \x20   {previous}  passed\n"
    );
    assert_eq!(history_text(&history), expected);
    let expected = format!(
        "#### Run history\n\
         \n\
         2 result(s) read.\n\
         \n\
         | Contract | Environment | Runs | Latest run | Behavior now | Since |\n\
         | --- | --- | --- | --- | --- | --- |\n\
         | `invoice-roundtrip` | `local-demo` | 2 | `assertion_failed` | `assertion_failed` \
         | `{at}` |\n\
         \n\
         Failing now:\n\
         \n\
         - `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 \
         (`json_equals_capture`): {VALUE_DIFFERS}\n\
         \n\
         Behavior changes between judged runs, newest first:\n\
         \n\
         - `invoice-roundtrip` (`local-demo`) at `{at}`: `passed` -> `assertion_failed` \
         (previous judged run `{previous}`)\n\
         \x20 - step `retrieve`: `passed` -> `assertion_failed`\n\
         \x20   - assertion 2 (`json_equals_capture`): passed -> failed ({VALUE_DIFFERS})\n"
    );
    assert_eq!(history_markdown(&history), expected);

    // The reverse is flagged too: the API is healthy again.
    let (third, _) = example_run(&healthy.origin(), &history, 0);
    let report = history_json(&history);
    let changes = report["contracts"][0]["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0], change);
    assert_eq!(changes[1]["from"], "assertion_failed");
    assert_eq!(changes[1]["to"], "passed");
    assert_eq!(changes[1]["at"], third["started_at"]);
    assert_eq!(changes[1]["previous_at"], second["started_at"]);
    assert_eq!(changes[1]["steps"][0]["id"], "retrieve");
    assert_eq!(changes[1]["steps"][0]["assertions"][0]["from"], "failed");
    assert_eq!(changes[1]["steps"][0]["assertions"][0]["to"], "passed");
    let current = json!({"status": "passed", "since": third["started_at"], "runs": 1,
                         "failing": []});
    assert_eq!(report["contracts"][0]["current"], current);
    assert!(!history_markdown(&history).contains("Failing now:"));
    let text = history_text(&history);
    let recovered = format!(
        "  changed at {}: assertion_failed -> passed (previous judged run {at})\n",
        text_of(&third["started_at"])
    );
    assert!(text.contains(&recovered), "{text}");
    // What the two mocks answered is in no file and no report: the currency,
    // the invoice id as a JSON value, and the amounts as JSON values. (Bare
    // digits are not looked for: a time or a run id can hold them by chance.)
    for output in [history.everything(), text, report.to_string()] {
        for value in ["usd", "\"demo\"", ":1000", ":1001", "\"1000\"", "\"1001\""] {
            assert!(!output.contains(value), "{value} in {output}");
        }
    }
}

#[test]
fn a_run_in_text_format_saves_the_same_json_document() {
    let history = Scratch::new("text-format");
    let regressed = Fixture::start(Mode::Regression);
    let origin = regressed.origin();
    let args = [
        "run",
        EXAMPLE,
        "--history",
        history.path(),
        "--base-url",
        origin.as_str(),
    ];
    let output = briven(&args, None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let printed = stdout(&output);
    assert!(
        printed.contains("retrieve: assertion_failed\n"),
        "{printed}"
    );
    assert!(!printed.contains(history.name()), "{printed}");
    let names = history.names();
    assert_eq!(names.len(), 1);
    let saved = std::fs::read_to_string(history.0.join(&names[0])).unwrap();
    assert!(saved.is_ascii() && saved.ends_with('\n') && saved.lines().count() == 1);
    let result: Value = serde_json::from_str(&saved).unwrap();
    let fields = [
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
    assert_eq!(keys(&result), fields);
    assert_eq!(result["status"], "assertion_failed");
    assert!(names[0].ends_with(&format!("-{}.json", text_of(&result["run_id"]))));
    // The saved file holds neither the folder nor the origin nor the contract path.
    for hidden in [
        history.name(),
        origin.as_str(),
        "127.0.0.1",
        "invoice.contract.json",
    ] {
        assert!(!saved.contains(hidden), "{hidden}");
    }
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
            out.push(if index <= chunk.len() {
                char::from(ALPHABET[sextet as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// Fails if `text` holds `secret` whole, any eight characters of it in a row
/// past its public prefix, or a common encoding of it. Letter case is ignored.
fn assert_absent(text: &str, secret: &str, context: &str) {
    let bytes = secret.as_bytes();
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let decimal = format!("{bytes:?}");
    let folded = text.to_ascii_lowercase();
    for needle in [secret, hex.as_str(), decimal.trim_matches(['[', ']'])] {
        assert!(
            !folded.contains(&needle.to_ascii_lowercase()),
            "{context}: the secret was found"
        );
    }
    for plain in [secret.to_owned(), format!("Bearer {secret}")] {
        let encoded = base64(plain.as_bytes());
        let stem = &encoded[..encoded.len().saturating_sub(4)];
        let url_safe = stem.replace('+', "-").replace('/', "_");
        assert!(
            !(text.contains(stem) || text.contains(&url_safe)),
            "{context}: the secret was found in base64"
        );
    }
    for part in bytes.windows(8) {
        let part = std::str::from_utf8(part).unwrap().to_ascii_lowercase();
        if ["sk_test_", "sk_live_"].contains(&part.as_str()) {
            continue;
        }
        assert!(
            !folded.contains(&part),
            "{context}: part of the secret was found"
        );
    }
    for marker in ["PLANTED", "secretVALUE"] {
        assert!(!text.contains(marker), "{context}: {marker} was found");
    }
}

/// The search above, tried on text that does hold a key: a search that finds
/// nothing shows nothing unless it is known to find something.
#[test]
fn the_leak_search_finds_a_key_whole_in_part_and_encoded() {
    let caught = |text: String, secret: &'static str| {
        std::panic::catch_unwind(move || assert_absent(&text, secret, "self-test")).is_err()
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
        let text = format!("{{\"status\":\"passed\",\"reason\":\"{leak}\"}}");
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
    // What a history file or a report may say.
    for clean in [
        "a key that starts with sk_test_ or rk_test_",
        "{\"status\":\"passed\",\"reason\":null}",
        "",
    ] {
        assert!(!caught(clean.to_owned(), PLANTED), "{clean}");
    }
}

#[test]
fn a_planted_secret_reaches_no_history_file_and_no_history_report() {
    let history = Scratch::new("secret");
    let healthy = Fixture::start(Mode::Stripe(StripeFault::None));
    let drifting = Fixture::start(Mode::Stripe(StripeFault::AmountDrift));
    // A port that refuses connections for the whole test.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let closed = format!("http://{}", reserved.local_addr().unwrap());

    let run = |origin: &str, key: Option<&str>, allow_env: &str, format: &str, code: i32| {
        let args = [
            "run",
            STRIPE_AMOUNT,
            "--base-url",
            origin,
            "--allow-env",
            allow_env,
            "--format",
            format,
            "--history",
            history.path(),
        ];
        let output = briven(&args, key);
        let printed = format!("{}\n{}", stdout(&output), stderr(&output));
        assert_eq!(output.status.code(), Some(code), "{printed}");
        assert!(output.stderr.is_empty(), "{printed}");
        assert_absent(&printed, PLANTED, "run output");
        assert_absent(&printed, LIVE, "run output");
    };
    // Passed, a regression, a transport failure, and three refusals: a live
    // key, a variable that was not confirmed, and a variable that is not set.
    run(&healthy.origin(), Some(PLANTED), KEY_ENV, "json", 0);
    run(&healthy.origin(), Some(PLANTED), KEY_ENV, "text", 0);
    run(&drifting.origin(), Some(PLANTED), KEY_ENV, "json", 1);
    run(&closed, Some(PLANTED), KEY_ENV, "json", 3);
    run(&healthy.origin(), Some(LIVE), KEY_ENV, "json", 2);
    run(
        &healthy.origin(),
        Some(PLANTED),
        "OTHER_VARIABLE",
        "text",
        2,
    );
    run(&healthy.origin(), None, KEY_ENV, "json", 2);
    drop(reserved);

    let names = history.names();
    assert_eq!(
        names.len(),
        7,
        "every result is saved, refusals included: {names:?}"
    );
    let saved = history.everything();
    let report = history_json(&history);
    let text = history_text(&history);
    let markdown = history_markdown(&history);
    for (output, context) in [
        (&saved, "history files"),
        (&report.to_string(), "JSON report"),
        (&text, "text report"),
        (&markdown, "Markdown report"),
    ] {
        assert_absent(output, PLANTED, context);
        assert_absent(output, LIVE, context);
        // Neither the variable's name nor where the run went is kept.
        for hidden in [
            KEY_ENV,
            "OTHER_VARIABLE",
            "127.0.0.1",
            "Bearer",
            "Authorization: ",
        ] {
            assert!(!output.contains(hidden), "{context}: {hidden}");
        }
        // Nothing that was sent or answered: ids, the object type, the
        // currency, the description, and the amounts as JSON values.
        let values = [
            "pi_",
            "payment_intent",
            "usd",
            "Briven contract check",
            ":2000",
            ":2001",
            "\"2000\"",
            "\"2001\"",
        ];
        for value in values {
            assert!(!output.contains(value), "{context}: {value}");
        }
    }
    assert_eq!(report["results_read"], 7);
    assert_eq!(report["files_skipped"], 0);
    let contract = &report["contracts"][0];
    assert_eq!(contract["contract_id"], "stripe-payment-intent-amount");
    let statuses: Vec<&str> = contract["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| text_of(&run["status"]))
        .collect();
    assert_eq!(
        statuses,
        ["passed", "passed", "assertion_failed", "execution_error"]
    );
    assert_eq!(contract["runs"][3]["reason"], "connection failed");
    assert_eq!(contract["changes"].as_array().unwrap().len(), 1);
    assert_eq!(contract["changes"][0]["to"], "assertion_failed");
    let reasons: Vec<&str> = report["not_run"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| text_of(&run["reason"]))
        .collect();
    let refusals = [
        "live credential refused",
        "secret environment variable not confirmed",
        "secret environment variable not set",
    ];
    assert_eq!(reasons, refusals);
    // A refusal carries the hash of the file, which names the contract.
    for refused in report["not_run"].as_array().unwrap() {
        assert_eq!(refused["contract_id"], "stripe-payment-intent-amount");
    }
    assert!(
        text.contains("  same file as contract stripe-payment-intent-amount\n"),
        "{text}"
    );
}

#[test]
fn corrupted_and_partial_files_are_skipped_and_nothing_in_them_is_repeated() {
    let history = Scratch::new("corrupted");
    let healthy = Fixture::start(Mode::Healthy);
    let regressed = Fixture::start(Mode::Regression);
    let (first, first_bytes) = example_run(&healthy.origin(), &history, 0);
    let (second, _) = example_run(&regressed.origin(), &history, 1);
    let clean = history_json(&history);
    let clean_text = history_text(&history);
    assert_eq!(clean["files_skipped"], 0);

    let write = |name: &str, bytes: &[u8]| std::fs::write(history.0.join(name), bytes).unwrap();
    // A run id and a start time of a made-up run. Each file below is the
    // result of a run of its own, so none is skipped as a second copy of
    // another, and each is written under the name its run is saved under.
    let run_id = |number: u32| format!("00000000-0000-4000-8000-{number:012}");
    let time = |number: u32| format!("2026-01-02T03:04:{number:02}Z");
    let name = |number: u32| saved_name(&time(number), &run_id(number));
    // The first result as the result of run `number`, changed by `change`.
    let document = |number: u32, change: &dyn Fn(&mut Value)| {
        let mut value = first.clone();
        value["run_id"] = json!(run_id(number));
        value["started_at"] = json!(time(number));
        value["contract_id"] = json!("canary-contract");
        change(&mut value);
        value.to_string().into_bytes()
    };
    let whole = |number: u32| document(number, &|_| ());
    let own = |number: u32, change: &dyn Fn(&mut Value)| (name(number), document(number, change));

    // A control: such a file is a result when nothing in it is wrong, so
    // every file below is skipped for what was done to it.
    let control = |v: &mut Value| v["contract_id"] = json!("control-contract");
    write(&name(50), &document(50, &control));
    // The largest file that is still read: 1 MiB, most of it trailing spaces.
    let mut largest = document(51, &|v| v["contract_id"] = json!("padded-contract"));
    largest.resize(1024 * 1024, b' ');
    write(&name(51), &largest);
    let mut oversized = whole(21);
    oversized.resize(1024 * 1024 + 1, b' ');
    // The first run once more, as a result with a later start time.
    let repeat = {
        let mut value = first.clone();
        value["started_at"] = json!("2027-01-01T00:00:00Z");
        value["contract_id"] = json!("canary-repeat");
        let name = saved_name("2027-01-01T00:00:00Z", text_of(&first["run_id"]));
        (name, value.to_string().into_bytes())
    };

    // Files a report must skip. Each holds a canary that must not come back.
    let skipped: Vec<(String, Vec<u8>)> = vec![
        // A write that stopped half way.
        (name(1), whole(1)[..whole(1).len() / 2].to_vec()),
        (name(2), whole(2)[..whole(2).len() - 1].to_vec()),
        (name(3), Vec::new()),
        (name(4), b"\xff\xfe\x00CANARY\x00".to_vec()),
        (name(5), b"CANARY is not JSON".to_vec()),
        (name(6), br#"["CANARY"]"#.to_vec()),
        (name(7), b"7".to_vec()),
        (name(8), [whole(8), whole(8)].concat()),
        own(9, &|v| v["schema_version"] = json!(2)),
        own(10, &|v| {
            v.as_object_mut().unwrap().remove("status");
        }),
        own(11, &|v| v["status"] = json!("CANARY")),
        own(12, &|v| v["contract_id"] = json!("CANARY\u{1b}[31m")),
        own(13, &|v| v["contract_id"] = json!("../../CANARY")),
        own(14, &|v| v["started_at"] = json!("CANARY o'clock")),
        own(15, &|v| v["run_id"] = json!("CANARY")),
        own(16, &|v| v["steps"][0]["id"] = json!("CANARY step")),
        own(17, &|v| {
            v["steps"][0]["assertions"][0]["outcome"] = json!("CANARY");
        }),
        own(18, &|v| v["host"] = json!("canary.example.com")),
        own(19, &|v| {
            v["environment"] = json!("remote");
            v["host"] = json!("CANARY host");
        }),
        own(20, &|v| {
            v["steps"][0]["assertions"][1]["pointer"] = json!(["CANARY"]);
        }),
        (name(21), oversized),
        // A whole result under the name of another run, of another time and
        // of another run id.
        (name(22), whole(23)),
        (saved_name("2026-01-02T03:59:59Z", &run_id(24)), whole(24)),
        (saved_name(&time(25), &run_id(26)), whole(25)),
        // An id that is a slug and holds what contract format v2 refuses in
        // an id: a key marker, or a value shaped like a token of GitHub's
        // in lowercase.
        own(28, &|v| {
            v["contract_id"] = json!(concat!("canary_sk_", "test_key"));
        }),
        own(29, &|v| {
            v["contract_id"] = json!(concat!("gh", "p_", "canary0123456789abcdefghij"));
        }),
        own(43, &|v| {
            v["steps"][0]["id"] = json!(concat!("canary_github", "_pat_x"));
        }),
        // One run in two results is one run.
        repeat,
    ];
    for (name, bytes) in &skipped {
        write(name, bytes);
    }
    // A folder where a result would be.
    std::fs::create_dir(history.0.join(name(27))).unwrap();
    // Files under names that saving does not give. They are counted and never
    // opened, although each holds a whole result of a run of its own.
    let unnamed = ["0.json", "partial.json", "result.json", "zzzz.json"];
    for (index, other) in (30..).zip(unnamed) {
        write(other, &whole(index));
    }
    std::fs::create_dir(history.0.join("folder.json")).unwrap();
    // Files a report does not look at: a result still being written, a
    // hidden file and files of another kind.
    write(&format!(".{}.tmp", name(40)), &whole(40)[..40]);
    write(&format!(".{}", name(41)), &whole(41));
    write(".hidden.json", b"CANARY");
    write("notes.txt", b"CANARY");
    write(&format!("{}.bak", name(42)), &whole(42));

    // A complete result whose texts were edited. It counts as a run, and of
    // its texts only the fixed words of the result format are shown.
    let edited = document(52, &|v| {
        v["contract_id"] = json!("edited-contract");
        v["status"] = json!("assertion_failed");
        v["reason"] = json!("CANARY run reason");
        v["note"] = json!("CANARY extra field");
        v["steps"][0]["status"] = json!("assertion_failed");
        v["steps"][0]["reason"] = json!("CANARY step reason");
        v["steps"][0]["assertions"][0]["outcome"] = json!("failed");
        v["steps"][0]["assertions"][0]["reason"] = json!("CANARY check reason");
        v["steps"][0]["assertions"][0]["operator"] = json!("CANARY operator");
        v["steps"][0]["assertions"][1]["pointer"] = json!("/CANARY\u{1b}[31m\u{202e}pointer");
    });
    write(&name(52), &edited);

    let output = briven(&["history", history.path(), "--format", "json"], None);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let raw = stdout(&output);
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_report_shape(&report);
    let text = history_text(&history);
    let markdown = history_markdown(&history);
    assert!(
        markdown.contains(
            "- `edited-contract` (`local-demo`), step `create`, assertion 1 (`unrecognized`): \
             unrecognized reason\n"
        ),
        "{markdown}"
    );
    for printed in [&raw, &text, &markdown] {
        assert!(
            !printed.to_ascii_lowercase().contains("canary"),
            "{printed}"
        );
        assert!(
            !printed.contains('\u{1b}') && !printed.contains("pointer"),
            "{printed}"
        );
    }
    // The two real runs, the control, the largest file and the edited one.
    assert_eq!(report["results_read"], 5);
    assert_eq!(skipped.len(), 28);
    assert_eq!(
        report["files_skipped"], 34,
        "the 28 files, the 4 other names and the 2 folders: {report}"
    );
    assert_eq!(report["files_not_read"], 0);
    assert!(
        text.starts_with("history: 5 result(s) read, 34 file(s) skipped\n"),
        "{text}"
    );
    // What the two real runs show is what it was before the folder was damaged.
    let contracts = report["contracts"].as_array().unwrap();
    let ids: Vec<&str> = contracts
        .iter()
        .map(|contract| text_of(&contract["contract_id"]))
        .collect();
    assert_eq!(
        ids,
        [
            "control-contract",
            "edited-contract",
            "invoice-roundtrip",
            "padded-contract"
        ]
    );
    assert_eq!(contracts[2], clean["contracts"][0]);
    assert_eq!(contracts[2]["changes"][0]["at"], second["started_at"]);
    let clean_section = clean_text.split_once("\n\n").unwrap().1;
    assert!(text.contains(clean_section), "{text}");
    // The edited result is shown with fixed words only.
    assert_eq!(contracts[1]["runs"][0]["reason"], "unrecognized reason");
    assert!(
        text.contains("  assertion_failed (unrecognized reason)\n"),
        "{text}"
    );
    // The first run was read from the file `briven run` wrote.
    assert!(first_bytes.ends_with(b"}\n"));
    assert_eq!(
        contracts[2]["runs"][0]["started_at"], first["started_at"],
        "the result with the later time did not take the run's place"
    );
}

#[cfg(unix)]
#[test]
fn a_link_in_the_folder_is_not_followed() {
    let history = Scratch::new("link");
    let healthy = Fixture::start(Mode::Healthy);
    let (_, bytes) = example_run(&healthy.origin(), &history, 0);
    // A second result outside the folder, reachable only through a link.
    let outside = Scratch::new("link-target");
    std::fs::create_dir_all(&outside.0).unwrap();
    let target = outside.0.join("outside.json");
    let other = String::from_utf8(bytes)
        .unwrap()
        .replace("invoice-roundtrip", "linked-contract");
    let run_id = "33333333-3333-4333-8333-333333333333";
    let mut other: Value = serde_json::from_str(&other).unwrap();
    other["run_id"] = json!(run_id);
    std::fs::write(&target, other.to_string()).unwrap();
    std::os::unix::fs::symlink(&target, history.0.join("link.json")).unwrap();
    let report = history_json(&history);
    assert_eq!(report["results_read"], 1);
    assert_eq!(report["files_skipped"], 1);
    assert!(!report.to_string().contains("linked-contract"));
}

#[test]
fn concurrent_runs_each_save_one_complete_result() {
    const RUNS: usize = 16;
    let history = Scratch::new("concurrent");
    let healthy = Fixture::start(Mode::Healthy);
    let origin = healthy.origin();
    std::fs::create_dir_all(&history.0).unwrap();

    // While the runs write, a reader keeps reporting. It must never see part
    // of a result: every file it reads is complete, so none is skipped.
    let writing = Arc::new(AtomicBool::new(true));
    let reader = {
        let (writing, path) = (Arc::clone(&writing), history.path().to_owned());
        std::thread::spawn(move || {
            let mut reports = 0;
            while writing.load(Ordering::Acquire) || reports == 0 {
                let output = briven(&["history", &path, "--format", "json"], None);
                assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
                let report: Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(
                    report["files_skipped"], 0,
                    "a partial result was read: {report}"
                );
                assert!(report["results_read"].as_u64().unwrap() <= RUNS as u64);
                reports += 1;
            }
            reports
        })
    };
    let runs: Vec<_> = (0..RUNS)
        .map(|_| {
            let (origin, path) = (origin.clone(), history.path().to_owned());
            std::thread::spawn(move || {
                let args = [
                    "run",
                    EXAMPLE,
                    "--base-url",
                    origin.as_str(),
                    "--format",
                    "json",
                    "--history",
                    path.as_str(),
                ];
                let output = briven(&args, None);
                assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
                assert!(output.stderr.is_empty());
                output.stdout
            })
        })
        .collect();
    let printed: Vec<Vec<u8>> = runs.into_iter().map(|run| run.join().unwrap()).collect();
    writing.store(false, Ordering::Release);
    assert!(reader.join().unwrap() >= 1);

    // One file per run, no temporary file left, and every file is the
    // document its run printed.
    let names = history.names();
    assert_eq!(names.len(), RUNS, "{names:?}");
    assert!(names
        .iter()
        .all(|name| name.ends_with(".json") && !name.starts_with('.')));
    let mut saved: Vec<Vec<u8>> = names
        .iter()
        .map(|name| std::fs::read(history.0.join(name)).unwrap())
        .collect();
    let mut expected = printed.clone();
    saved.sort();
    expected.sort();
    assert_eq!(saved, expected);
    let mut run_ids: Vec<String> = printed
        .iter()
        .map(|bytes| {
            let result: Value = serde_json::from_slice(bytes).unwrap();
            text_of(&result["run_id"]).to_owned()
        })
        .collect();
    run_ids.sort();
    run_ids.dedup();
    assert_eq!(run_ids.len(), RUNS, "every run has its own id");

    let report = history_json(&history);
    assert_eq!(report["results_read"], RUNS);
    assert_eq!(report["files_skipped"], 0);
    let contract = &report["contracts"][0];
    assert_eq!(contract["runs"].as_array().unwrap().len(), RUNS);
    assert_eq!(contract["changes"], json!([]));
    assert_eq!(contract["current"]["status"], "passed");
    assert_eq!(contract["current"]["runs"], RUNS);
    // The report lists the runs in the order of their start times.
    let times: Vec<&str> = contract["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| text_of(&run["started_at"]))
        .collect();
    let key = |time: &str| {
        let bare = time.trim_end_matches('Z');
        let (seconds, fraction) = bare.split_once('.').unwrap_or((bare, ""));
        format!("{seconds}.{fraction:0<9}")
    };
    assert!(
        times.windows(2).all(|pair| key(pair[0]) <= key(pair[1])),
        "{times:?}"
    );
}

/// A listener that must never be connected to.
fn untouched() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    (listener, origin)
}

#[test]
fn a_history_folder_that_cannot_be_used_stops_the_run_before_any_request() {
    let scratch = Scratch::new("unusable");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let file = scratch.0.join("a-file");
    std::fs::write(&file, b"not a folder").unwrap();
    let below = file.join("below");
    let (listener, origin) = untouched();
    let unusable = "error: the history directory could not be created, is not a directory or \
                    cannot be written to; nothing was run\n";
    // A folder that exists and takes no file. Windows drops a space at the
    // end of a folder's name when it creates the folder and keeps it in the
    // path of a file inside, so no result could be saved there.
    let spaced = scratch.0.join("ends in a space ");
    let mut dirs = vec![
        file.to_str().unwrap(),
        below.to_str().unwrap(),
        "",
        r"\\server\share\history",
        "//server/share/history",
        r"\\?\C:\history",
        r"\\.\pipe\history",
    ];
    if cfg!(windows) {
        // Reserved device names, in any case and at any depth.
        dirs.extend(["NUL", "con", "COM1", r"aux\history", r"history\prn"]);
        dirs.push(spaced.to_str().unwrap());
    }
    for dir in dirs {
        for format in ["text", "json"] {
            let args = [
                "run",
                EXAMPLE,
                "--base-url",
                origin.as_str(),
                "--format",
                format,
                "--history",
                dir,
            ];
            let output = briven(&args, None);
            assert_eq!(output.status.code(), Some(2), "{dir:?}");
            assert!(output.stdout.is_empty(), "{dir:?}: {}", stdout(&output));
            assert_eq!(stderr(&output), unusable, "{dir:?}");
        }
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "nothing may be sent when the result cannot be kept"
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"not a folder");
    if cfg!(windows) {
        let made = scratch.0.join("ends in a space");
        assert_eq!(std::fs::read_dir(made).unwrap().count(), 0);
    }

    // `--history` is one option with one value, given once.
    let usage = "error: expected run <file> [--base-url <loopback-origin>] [--format text|json] \
                 [--allow-host <host>] [--allow-env <NAME>] [--history <dir>]\n";
    let dir = scratch.0.join("never-created");
    let dir = dir.to_str().unwrap();
    let joined = format!("--history={dir}");
    for args in [
        vec!["run", EXAMPLE, "--history"],
        vec!["run", EXAMPLE, "--history", dir, "--history", dir],
        vec!["run", EXAMPLE, "--history", dir, "--history", "elsewhere"],
        vec!["run", "--history", dir],
        vec!["run", EXAMPLE, "--history-dir", dir],
        vec!["run", EXAMPLE, joined.as_str()],
        vec!["run", EXAMPLE, "--history", dir, "--format", "xml"],
        // An option where the folder belongs is a forgotten value, not a folder.
        vec!["run", EXAMPLE, "--history", "--format"],
        vec!["run", EXAMPLE, "--history", "--history-canary"],
        vec![
            "run",
            EXAMPLE,
            "--format",
            "json",
            "--history",
            "--base-url",
        ],
    ] {
        let output = briven(&args, None);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(stderr(&output), usage, "{args:?}");
    }
    assert!(!Path::new(dir).exists(), "a usage error creates nothing");
    for name in ["--format", "--history-canary", "--base-url"] {
        assert!(!Path::new(name).exists(), "{name} was created");
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    // A missing folder is created, parents included, and an invalid run is
    // saved like any other result.
    let nested = scratch.0.join("made").join("on").join("demand");
    let args = [
        "run",
        "../../examples/fixtures/invalid.json",
        "--history",
        nested.to_str().unwrap(),
    ];
    let output = briven(&args, None);
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("run: invalid (invalid contract)"));
    assert_eq!(std::fs::read_dir(&nested).unwrap().count(), 1);

    // A folder whose name starts with one `-` is a folder like any other.
    let output = Command::new(env!("CARGO_BIN_EXE_briven"))
        .args(["run", "missing.contract.json", "--history", "-dashed"])
        .current_dir(&scratch.0)
        .env_remove(KEY_ENV)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).contains("run: invalid (contract file unreadable)"));
    assert_eq!(
        std::fs::read_dir(scratch.0.join("-dashed"))
            .unwrap()
            .count(),
        1
    );
    let output = Command::new(env!("CARGO_BIN_EXE_briven"))
        .args(["history", "-dashed"])
        .current_dir(&scratch.0)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("history: 1 result(s) read\n"));
}

/// A folder that exists and in which no file can be created stops the run
/// like a folder that cannot be created. This is the case of a folder without
/// write permission. On Windows the test above covers it with a folder name
/// that takes no file.
#[cfg(unix)]
#[test]
fn a_history_folder_without_write_permission_stops_the_run_before_any_request() {
    use std::os::unix::fs::PermissionsExt;

    let scratch = Scratch::new("read-only");
    let folder = scratch.0.join("read-only");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    // The administrator may write anywhere, so this test says nothing there.
    assert!(
        std::fs::File::create(folder.join("probe")).is_err(),
        "this test needs a user for whom a folder without write permission takes no file"
    );
    let (listener, origin) = untouched();
    let args = [
        "run",
        EXAMPLE,
        "--base-url",
        origin.as_str(),
        "--history",
        folder.to_str().unwrap(),
    ];
    let output = briven(&args, None);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        "error: the history directory could not be created, is not a directory or cannot be \
         written to; nothing was run\n"
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "nothing may be sent when the result cannot be kept"
    );
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

/// Serves one request on `listener`: removes `folder` once the request has
/// arrived, then answers with `status` and no body.
fn remove_then_answer(listener: TcpListener, folder: PathBuf, status: u16) -> JoinHandle<()> {
    std::thread::spawn(move || {
        // A run that sends no request fails this test instead of holding it up.
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "no request arrived");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("the listener failed: {error}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0; 1024];
        while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
            let read = socket.read(&mut chunk).unwrap();
            assert!(read > 0 && bytes.len() < 8192);
            bytes.extend_from_slice(&chunk[..read]);
        }
        std::fs::remove_dir_all(&folder).unwrap();
        let response =
            format!("HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        socket.write_all(response.as_bytes()).unwrap();
    })
}

#[test]
fn a_result_that_cannot_be_saved_is_reported_and_a_pass_is_not_a_success() {
    let scratch = Scratch::new("unsaved");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let contract = scratch.0.join("ping.contract.json");
    let text = r#"{"version": 1, "id": "ping", "target": "local-demo", "steps": [
        {"id": "get", "method": "GET", "path": "/health",
         "assertions": [{"op": "status_is", "expected": 200}]}]}"#;
    std::fs::write(&contract, text).unwrap();
    let unsaved = "error: the result could not be saved to the history directory\n";
    // The folder exists when the run starts and is gone when it ends.
    for (status, result, code) in [(200, "passed", 3), (500, "assertion_failed", 1)] {
        let folder = scratch.0.join(format!("history-{status}"));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = remove_then_answer(listener, folder.clone(), status);
        let args = [
            "run",
            contract.to_str().unwrap(),
            "--base-url",
            origin.as_str(),
            "--format",
            "json",
            "--history",
            folder.to_str().unwrap(),
        ];
        let output = briven(&args, None);
        server.join().unwrap();
        // The result is still printed; the exit code says it was not kept,
        // unless the run already failed for a reason of its own.
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["status"], result);
        assert_eq!(stderr(&output), unsaved);
        assert_eq!(output.status.code(), Some(code), "{result}");
        assert!(
            !folder.exists(),
            "a folder that disappeared is not created again"
        );
    }
}

#[test]
fn history_is_strict_about_its_arguments_and_names_no_path() {
    let scratch = Scratch::new("arguments");
    std::fs::create_dir_all(&scratch.0).unwrap();
    let dir = scratch.path();
    let usage = "error: expected history <dir> [--format text|json|markdown]\n";
    for args in [
        vec!["history"],
        vec!["history", dir, "--format"],
        vec!["history", dir, "--format", "xml"],
        vec!["history", dir, "--format", "md"],
        vec!["history", dir, "--format", "Markdown"],
        vec!["history", dir, "--format", "markdown-canary"],
        vec![
            "history", dir, "--format", "markdown", "--format", "markdown",
        ],
        vec!["history", dir, "--format", "json", "--format", "json"],
        vec!["history", dir, "extra-canary"],
        vec!["history", dir, "--base-url", "http://127.0.0.1:1"],
        vec!["history", "--format", "json"],
        vec!["history", "--format"],
        vec!["history", "--canary"],
    ] {
        let output = briven(&args, None);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(stderr(&output), usage, "{args:?}");
    }
    let unreadable = "error: the history directory could not be read\n";
    let file = scratch.0.join("canary-file");
    std::fs::write(&file, b"x").unwrap();
    let missing = scratch.0.join("canary-missing");
    let mut dirs = vec![
        file.to_str().unwrap(),
        missing.to_str().unwrap(),
        "",
        r"\\server\share\canary",
        "//./pipe/canary",
    ];
    if cfg!(windows) {
        dirs.extend(["NUL", "con", r"canary\COM1"]);
    }
    for dir in dirs {
        for format in ["text", "json", "markdown"] {
            let output = briven(&["history", dir, "--format", format], None);
            assert_eq!(output.status.code(), Some(2), "{dir:?}");
            assert!(output.stdout.is_empty());
            assert_eq!(stderr(&output), unreadable, "{dir:?}");
        }
    }
    assert!(!missing.exists(), "reading creates nothing");
    for name in ["history", "canary", "aux"] {
        assert!(!Path::new(name).exists(), "{name} was created");
    }
    // An empty folder is a report with nothing in it.
    let empty = scratch.0.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let output = briven(&["history", empty.to_str().unwrap()], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), "history: 0 result(s) read\n");
    assert!(output.stderr.is_empty());
    let output = briven(
        &["history", empty.to_str().unwrap(), "--format", "json"],
        None,
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let expected = json!({"history_version": 1, "results_read": 0, "files_skipped": 0,
                          "files_not_read": 0, "contracts": [], "not_run": []});
    assert_eq!(report, expected);
    assert_eq!(output.status.code(), Some(0));
    let output = briven(
        &["history", empty.to_str().unwrap(), "--format", "markdown"],
        None,
    );
    assert_eq!(stdout(&output), "#### Run history\n\n0 result(s) read.\n");
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        std::fs::read_dir(&empty).unwrap().count(),
        0,
        "reading writes nothing"
    );

    let help = stdout(&briven(&["--help"], None));
    assert!(help.contains(
        "  run <file> [--base-url <loopback-origin>] [--format text|json]\n\
         \x20            [--allow-host <host>] [--allow-env <NAME>]\n\
         \x20            [--history <dir>]\n\
         \x20 history <dir> [--format text|json|markdown]\n\
         \x20                  Report the runs saved in <dir> and what changed between them\n"
    ));
    assert!(help.contains(
        "  --history <dir>      also save the result in <dir>, as the JSON document\n\
         \x20                      --format json prints; the folder is created if missing\n"
    ));
    assert!(help.contains("  0  help, version, valid contract, passed run or history report\n"));
    assert!(help.contains(
        "  2  usage error, invalid contract or origin, refused host or credential,\n\
         \x20    or a history folder that cannot be used or read\n\
         \x20 3  execution or output failure, or a passed run whose result could not\n\
         \x20    be saved in the history folder\n"
    ));
}
