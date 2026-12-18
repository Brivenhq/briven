//! `briven` command-line interface.
//!
//! Validate offline or run a contract against an explicit loopback origin. A
//! format v2 contract whose target is `remote` runs against its declared
//! HTTPS host only when `--allow-host` names that host.
//!
//! The only environment variable a run reads is the one a contract's `auth`
//! names, and only when `--allow-env` names it too. Its value goes to the
//! transport and to no output. `--allow-host` and `--allow-env` are each
//! given at most once, so one run confirms one host and one variable.
//!
//! Arguments stay OS strings. A contract path is opened exactly as given, even
//! when it is not valid Unicode, so it can never be redirected to a different
//! file by lossy conversion.
//!
//! `run --history <dir>` also saves the result document in a folder, and
//! `history <dir>` reports what changed between the saved runs; see
//! [`history`].

mod history;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use briven_runner::{
    describe, load_contract, remote::Http, run_file_with, Command, LoadError, Options,
};
use briven_runner::{Contract, ValidationError, MAX_CONTRACT_BYTES};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUCCESS_EXIT: u8 = 0;
const USAGE_EXIT: u8 = 2;
const INVALID_EXIT: u8 = 2;
const OUTPUT_ERROR_EXIT: u8 = 3;
const UNRECOGNIZED: &str = "error: unrecognized command or option; see `briven --help`\n";
const VALIDATE_USAGE: &str =
    "error: `validate` expects exactly one contract file path; see `briven --help`\n";
const UNREADABLE: &str = "error: the contract file could not be read; nothing was validated\n";
const RUN_USAGE: &str = "error: expected run <file> [--base-url <loopback-origin>] \
                         [--format text|json] [--allow-host <host>] [--allow-env <NAME>] \
                         [--history <dir>]\n";
const HISTORY_USAGE: &str = "error: expected history <dir> [--format text|json|markdown]\n";
const HISTORY_UNUSABLE: &str = "error: the history directory could not be created, is not a \
                                directory or cannot be written to; nothing was run\n";
const HISTORY_UNSAVED: &str = "error: the result could not be saved to the history directory\n";
const HISTORY_UNREADABLE: &str = "error: the history directory could not be read\n";

type Loader<'a> = &'a dyn Fn(&Path) -> Result<Contract, LoadError>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    code: u8,
    stdout: String,
    stderr: String,
}

impl Outcome {
    fn success(stdout: String) -> Self {
        Self {
            code: SUCCESS_EXIT,
            stdout,
            stderr: String::new(),
        }
    }

    fn usage_error(stderr: String) -> Self {
        Self {
            code: USAGE_EXIT,
            stdout: String::new(),
            stderr,
        }
    }

    fn invalid(stderr: String) -> Self {
        Self {
            code: INVALID_EXIT,
            stdout: String::new(),
            stderr,
        }
    }
}

fn help_text() -> String {
    let lines = [
        format!("briven {VERSION} - local API contract runner"),
        String::new(),
        String::from("Usage:"),
        String::from("  briven <command> [arguments]"),
        String::from("  briven --help | -h"),
        String::from("  briven --version | -V"),
        String::new(),
        String::from("Commands:"),
        format!("  validate <file>  Validate a contract file (at most {MAX_CONTRACT_BYTES} bytes)"),
        String::from("  run <file> [--base-url <loopback-origin>] [--format text|json]"),
        String::from("             [--allow-host <host>] [--allow-env <NAME>]"),
        String::from("             [--history <dir>]"),
        String::from("  history <dir> [--format text|json|markdown]"),
        String::from(
            "                   Report the runs saved in <dir> and what changed between them",
        ),
        String::new(),
        String::from("Run options:"),
        String::from(
            "  --base-url <origin>  http://127.0.0.1:<port> or http://[::1]:<port>; for a",
        ),
        String::from("                       remote contract, a local mock to use instead"),
        String::from("  --allow-host <host>  confirm the HTTPS host a remote contract declares"),
        String::from(
            "  --allow-env <NAME>   confirm the environment variable a contract reads its",
        ),
        String::from("                       bearer token from; no other variable is read"),
        String::from("  --format text|json   output format (default text)"),
        String::from("  --history <dir>      also save the result in <dir>, as the JSON document"),
        String::from(
            "                       --format json prints; the folder is created if missing",
        ),
        String::from("  Each option is given at most once."),
        format!("  Remote HTTPS in this build: {}", https_support()),
        String::new(),
        String::from("Exit codes:"),
        String::from("  0  help, version, valid contract, passed run or history report"),
        String::from("  1  assertion failure"),
        String::from("  2  usage error, invalid contract or origin, refused host or credential,"),
        String::from("     or a history folder that cannot be used or read"),
        String::from("  3  execution or output failure, or a passed run whose result could not"),
        String::from("     be saved in the history folder"),
    ];
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn https_support() -> &'static str {
    if Http::https_available() {
        "available"
    } else {
        "not built (rebuild with `--features https`)"
    }
}

fn version_text() -> String {
    format!("briven {VERSION} ({})\n", describe())
}

fn missing_command() -> Outcome {
    Outcome::usage_error(format!("error: missing command\n\n{}", help_text()))
}

fn extra_arguments(flag: &str) -> Outcome {
    Outcome::usage_error(format!("error: {flag} takes no further arguments\n"))
}

fn run_command(args: &[OsString]) -> Outcome {
    let usage = || Outcome::usage_error(RUN_USAGE.into());
    let Some((path, mut rest)) = args.split_first() else {
        return usage();
    };
    if path.to_str().is_some_and(|p| p.starts_with("--")) {
        return usage();
    }
    let mut base = None;
    let mut json = None;
    let mut allow_host = None;
    let mut allow_env = None;
    let mut history_dir = None;
    while !rest.is_empty() {
        let [flag, value, tail @ ..] = rest else {
            return usage();
        };
        match flag.to_str() {
            Some("--base-url") if base.is_none() => base = Some(value.to_str().unwrap_or("")),
            Some("--format") if json.is_none() => {
                json = Some(match value.to_str() {
                    Some("text") => false,
                    Some("json") => true,
                    _ => return usage(),
                })
            }
            // Each option is given at most once: a run confirms one host and
            // one variable. A value that is not Unicode becomes the empty
            // string, which the runner rejects as an invalid host.
            Some("--allow-host") if allow_host.is_none() => {
                allow_host = Some(value.to_str().unwrap_or(""));
            }
            // Likewise, the runner rejects the empty string as a variable name.
            Some("--allow-env") if allow_env.is_none() => {
                allow_env = Some(value.to_str().unwrap_or(""));
            }
            // A path, used exactly as given, like the contract path.
            Some("--history") if history_dir.is_none() && !is_option_like(value) => {
                history_dir = Some(Path::new(value));
            }
            _ => return usage(),
        }
        rest = tail;
    }
    // The folder is made ready first, and a file is created in it as a check:
    // a run is not started when its result could not be kept. A folder that
    // stops taking files during the run is found out when the result is saved.
    if history_dir.is_some_and(|dir| history::prepare(dir).is_err()) {
        return Outcome::usage_error(HISTORY_UNUSABLE.into());
    }
    let options = Options {
        base_url: base,
        allow_host,
        allow_env,
        env: &|name| std::env::var_os(name),
    };
    let report = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(run_file_with(
            Path::new(path),
            &options,
            &mut Http::default(),
            async {
                // A signal registration failure also stops execution.
                match tokio::signal::ctrl_c().await {
                    Ok(()) | Err(_) => (),
                }
            },
        )),
        Err(_) => briven_runner::result::Report::runtime_unavailable(),
    };
    let json = json.unwrap_or(false);
    let document = (json || history_dir.is_some()).then(|| {
        let json = serde_json::to_string(&report).expect("serializable report fields");
        format!("{}\n", ascii_only(&json))
    });
    let mut outcome = Outcome {
        code: report.status.exit_code(),
        stdout: String::new(),
        stderr: String::new(),
    };
    // What is saved is the JSON document, whatever format is printed.
    if let (Some(dir), Some(document)) = (history_dir, &document) {
        if history::save(dir, &report.started_at, &report.run_id, document).is_err() {
            outcome.stderr = HISTORY_UNSAVED.into();
            // A pass that was not recorded is not reported as a success. Any
            // other outcome keeps its own exit code.
            if outcome.code == SUCCESS_EXIT {
                outcome.code = OUTPUT_ERROR_EXIT;
            }
        }
    }
    outcome.stdout = match document {
        Some(document) if json => document,
        _ => report.to_string(),
    };
    outcome
}

/// Whether an argument given where a folder is expected starts with `--`: an
/// option whose value was left out. A folder with such a name is written with
/// a prefix, for example `./--name`.
fn is_option_like(value: &std::ffi::OsStr) -> bool {
    value.as_encoded_bytes().starts_with(b"--")
}

/// `history <dir> [--format text|json|markdown]`: reads saved results and reports them
/// per contract. Nothing is run and nothing is sent.
fn history_command(args: &[OsString]) -> Outcome {
    let usage = || Outcome::usage_error(HISTORY_USAGE.into());
    let Some((dir, rest)) = args.split_first() else {
        return usage();
    };
    if is_option_like(dir) {
        return usage();
    }
    let format = match rest {
        [] => "text",
        [flag, value] if flag.to_str() == Some("--format") => match value.to_str() {
            Some(format @ ("text" | "json" | "markdown")) => format,
            _ => return usage(),
        },
        _ => return usage(),
    };
    let Ok(stored) = history::read(Path::new(dir)) else {
        return Outcome::invalid(HISTORY_UNREADABLE.into());
    };
    let report = history::analyze(stored);
    Outcome::success(match format {
        "json" => format!("{}\n", ascii_only(&report.json())),
        "markdown" => report.markdown(),
        _ => report.text(),
    })
}

/// Rewrites JSON text so that it is ASCII, without changing what it means.
///
/// A serializer writes characters outside ASCII as they are. A pointer copied
/// from a contract could then put a direction override or a look-alike
/// character on a terminal or into a log. Such a character can only occur
/// inside a JSON string, where a `\u` escape means the same character, so
/// every one of them is written that way. DEL is treated the same.
fn ascii_only(json: &str) -> String {
    let mut ascii = String::with_capacity(json.len());
    for character in json.chars() {
        if character.is_ascii() && character != '\u{7f}' {
            ascii.push(character);
            continue;
        }
        let mut units = [0_u16; 2];
        for unit in character.encode_utf16(&mut units) {
            ascii.push_str(&format!("\\u{unit:04x}"));
        }
    }
    ascii
}

fn unrecognized() -> Outcome {
    Outcome::usage_error(UNRECOGNIZED.to_string())
}

/// A v1 contract is reported in one line, as before. A v2 contract also lists
/// what a run would reach, read and send, step by step, so it can be reviewed
/// before a host is confirmed. Every value shown passed validation against a
/// fixed alphabet.
fn valid_report(contract: &Contract) -> String {
    let id = contract.id();
    let steps = contract.steps().len();
    let mut report = format!("valid: contract `{id}` with {steps} step(s)\n");
    if contract.version() == 1 {
        return report;
    }
    report.push_str(&format!("  format: v{}\n", contract.version()));
    match contract.remote_host() {
        Some(host) => report.push_str(&format!(
            "  target: remote, https://{host} (a run needs --allow-host {host})\n"
        )),
        None => report.push_str("  target: local-demo (loopback only)\n"),
    }
    match contract.auth() {
        Some(auth) => report.push_str(&format!(
            "  secret: bearer token from environment variable {name} (a run needs --allow-env {name})\n",
            name = auth.env()
        )),
        None => report.push_str("  secret: none\n"),
    }
    if !contract.allow_headers().is_empty() {
        let headers = contract.allow_headers().join(", ");
        report.push_str(&format!("  headers: {headers}\n"));
    }
    report.push_str(&format!(
        "  requests: at most {}\n",
        contract.max_requests()
    ));
    report.push_str("  steps:\n");
    for step in contract.steps() {
        let (id, method, path) = (step.id(), step.method().as_str(), step.path());
        report.push_str(&format!("    {id}: {method} {path}"));
        if let Some(paginate) = step.paginate() {
            report.push_str(&format!(" (up to {} pages)", paginate.max_pages()));
        }
        report.push('\n');
    }
    report
}

fn invalid_report(error: &ValidationError) -> String {
    let mut report = String::from("error: contract is invalid\n");
    for issue in error.issues() {
        report.push_str("  - ");
        report.push_str(&issue.to_string());
        report.push('\n');
    }
    if error.truncated() {
        report.push_str("  - further issues were omitted\n");
    }
    report
}

fn validate_command(rest: &[OsString], load: Loader<'_>) -> Outcome {
    let [path] = rest else {
        return Outcome::usage_error(VALIDATE_USAGE.to_string());
    };
    match load(Path::new(path)) {
        Ok(contract) => Outcome::success(valid_report(&contract)),
        Err(LoadError::Unreadable) => Outcome::invalid(UNREADABLE.to_string()),
        Err(LoadError::Invalid(error)) => Outcome::invalid(invalid_report(&error)),
    }
}

fn dispatch_with(args: &[OsString], load: Loader<'_>) -> Outcome {
    let Some(first) = args.first() else {
        return missing_command();
    };
    let Some(name) = first.to_str() else {
        return unrecognized();
    };
    let has_extra = args.len() > 1;
    match name {
        "-h" | "--help" if !has_extra => Outcome::success(help_text()),
        "-V" | "--version" if !has_extra => Outcome::success(version_text()),
        "-h" | "--help" | "-V" | "--version" => extra_arguments(name),
        "history" => history_command(&args[1..]),
        _ => match Command::parse(name) {
            Some(Command::Validate) => validate_command(&args[1..], load),
            Some(Command::Run) => run_command(&args[1..]),
            None => unrecognized(),
        },
    }
}

fn dispatch(args: &[OsString]) -> Outcome {
    dispatch_with(args, &load_contract)
}

fn emit(outcome: &Outcome) -> io::Result<()> {
    if !outcome.stdout.is_empty() {
        let mut stdout = io::stdout().lock();
        stdout.write_all(outcome.stdout.as_bytes())?;
        stdout.flush()?;
    }
    if !outcome.stderr.is_empty() {
        let mut stderr = io::stderr().lock();
        stderr.write_all(outcome.stderr.as_bytes())?;
        stderr.flush()?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let outcome = dispatch(&args);
    match emit(&outcome) {
        Ok(()) => ExitCode::from(outcome.code),
        Err(_) => ExitCode::from(OUTPUT_ERROR_EXIT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;

    use briven_runner::validate_bytes;

    const MINIMAL: &str = r#"{"version": 1, "id": "ping", "target": "local-demo", "steps": [
        {"id": "get", "method": "GET", "path": "/health",
         "assertions": [{"op": "status_is", "expected": 200}]}]}"#;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().copied().map(OsString::from).collect()
    }

    #[cfg(windows)]
    fn non_unicode(prefix: &str) -> OsString {
        use std::os::windows::ffi::OsStringExt;
        let mut wide: Vec<u16> = prefix.encode_utf16().collect();
        wide.push(0xD800);
        OsString::from_wide(&wide)
    }

    #[cfg(unix)]
    fn non_unicode(prefix: &str) -> OsString {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = prefix.as_bytes().to_vec();
        bytes.push(0xff);
        OsString::from_vec(bytes)
    }

    fn load_text(text: &str) -> Result<Contract, LoadError> {
        validate_bytes(text.as_bytes()).map_err(LoadError::Invalid)
    }

    fn valid_loader(_: &Path) -> Result<Contract, LoadError> {
        load_text(MINIMAL)
    }

    fn wrong_target_loader(_: &Path) -> Result<Contract, LoadError> {
        load_text(&MINIMAL.replace("local-demo", "production"))
    }

    fn canary_loader(_: &Path) -> Result<Contract, LoadError> {
        load_text(&MINIMAL.replace("\"target\"", "\"canary_field_xyz\": 1, \"target\""))
    }

    fn unreadable_loader(_: &Path) -> Result<Contract, LoadError> {
        Err(LoadError::Unreadable)
    }

    fn must_not_load(_: &Path) -> Result<Contract, LoadError> {
        panic!("the loader must not be called")
    }

    #[test]
    fn long_help_succeeds_on_stdout() {
        let outcome = dispatch(&args(&["--help"]));
        let validate = "validate <file>  Validate a contract file (at most 65536 bytes)";
        let run = "run <file> [--base-url <loopback-origin>] [--format text|json]";
        assert_eq!(outcome.code, 0);
        assert!(outcome.stdout.starts_with("briven 0.1.0"));
        assert!(outcome.stdout.contains("Usage:"));
        assert!(outcome.stdout.contains(validate));
        assert!(outcome.stdout.contains(run));
        assert!(outcome.stderr.is_empty());
    }

    #[test]
    fn short_help_matches_long_help() {
        let short = dispatch(&args(&["-h"]));
        assert_eq!(short, dispatch(&args(&["--help"])));
    }

    #[test]
    fn version_reports_cli_runner_and_contract_format() {
        let outcome = dispatch(&args(&["--version"]));
        let expected = "briven 0.1.0 (briven-runner 0.1.0, contract format v1)\n";
        assert_eq!(outcome.code, 0);
        assert_eq!(outcome.stdout, expected);
        assert!(outcome.stderr.is_empty());
    }

    #[test]
    fn short_version_matches_long_version() {
        let short = dispatch(&args(&["-V"]));
        assert_eq!(short, dispatch(&args(&["--version"])));
    }

    #[test]
    fn missing_command_is_usage_error() {
        let outcome = dispatch(&[]);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert!(outcome.stderr.starts_with("error: missing command"));
        assert!(outcome.stderr.contains("Usage:"));
    }

    #[test]
    fn validate_reports_valid_contract_on_stdout() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &valid_loader);
        assert_eq!(outcome.code, 0);
        assert_eq!(outcome.stdout, "valid: contract `ping` with 1 step(s)\n");
        assert!(outcome.stderr.is_empty());
    }

    #[test]
    fn validate_reports_invalid_contract_with_exit_2() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &wrong_target_loader);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert!(outcome.stderr.starts_with("error: contract is invalid\n"));
        let issue = "  - field /target: target must be `local-demo`\n";
        assert!(outcome.stderr.contains(issue));
        assert!(!outcome.stderr.contains("production"));
    }

    #[test]
    fn invalid_report_does_not_echo_input() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &canary_loader);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stderr.contains("unknown field"));
        assert!(!outcome.stderr.contains("canary"));
    }

    #[test]
    fn unreadable_contract_exits_2() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &unreadable_loader);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert_eq!(outcome.stderr, UNREADABLE);
    }

    #[test]
    fn missing_file_is_unreadable_with_real_loader() {
        let path = "briven-test-file-that-does-not-exist.json";
        let outcome = dispatch(&args(&["validate", path]));
        assert_eq!(outcome.code, 2);
        assert_eq!(outcome.stderr, UNREADABLE);
        assert!(!outcome.stderr.contains(path));
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn validate_passes_non_unicode_paths_through_unchanged() {
        let raw = non_unicode("contract-");
        assert!(raw.to_str().is_none());
        let lossy = OsString::from(raw.to_string_lossy().into_owned());
        assert_ne!(lossy, raw);
        let seen = RefCell::new(None);
        let record = |path: &Path| {
            *seen.borrow_mut() = Some(path.as_os_str().to_os_string());
            valid_loader(path)
        };
        let values = vec![OsString::from("validate"), raw.clone()];
        let outcome = dispatch_with(&values, &record);
        assert_eq!(outcome.code, 0);
        assert_eq!(seen.into_inner(), Some(raw));
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn non_unicode_command_is_unrecognized() {
        let outcome = dispatch_with(&[non_unicode("validate")], &must_not_load);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert_eq!(outcome.stderr, UNRECOGNIZED);
    }

    #[test]
    fn validate_requires_exactly_one_path() {
        for values in [&["validate"][..], &["validate", "a.json", "b.json"][..]] {
            let outcome = dispatch_with(&args(values), &must_not_load);
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert_eq!(outcome.stderr, VALIDATE_USAGE);
        }
    }

    #[test]
    fn run_rejects_bad_flags_before_opening_a_contract() {
        for values in [
            args(&["run", "contract.json", "--format", "xml"]),
            args(&[
                "run",
                "contract.json",
                "--format",
                "json",
                "--format",
                "json",
            ]),
            args(&["run", "contract.json", "--base-url"]),
            args(&["run", "--format", "json"]),
        ] {
            let outcome = dispatch_with(&values, &must_not_load);
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert!(outcome.stderr.contains("expected run"));
        }
    }

    #[test]
    fn missing_run_input_never_reports_pass_or_assertion_failure() {
        let outcome = dispatch_with(&args(&["run"]), &must_not_load);
        assert_ne!(outcome.code, 0);
        assert_ne!(outcome.code, 1);
    }

    #[test]
    fn unknown_command_is_rejected_without_echoing_input() {
        let outcome = dispatch(&args(&["deploy-now"]));
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert_eq!(outcome.stderr, UNRECOGNIZED);
        assert!(!outcome.stderr.contains("deploy-now"));
    }

    #[test]
    fn commands_are_case_sensitive() {
        let outcome = dispatch(&args(&["VALIDATE"]));
        assert_eq!(outcome.code, 2);
        assert_eq!(outcome.stderr, UNRECOGNIZED);
    }

    #[test]
    fn help_and_version_reject_extra_arguments() {
        for flag in ["--help", "-h", "--version", "-V"] {
            let outcome = dispatch(&args(&[flag, "extra"]));
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert!(outcome.stderr.contains("takes no further arguments"));
        }
    }

    const REMOTE_V2: &str = r#"{"version": 2, "id": "orders", "target": "remote",
        "allow_hosts": ["api.example.com"],
        "auth": {"scheme": "bearer", "token": {"env": "EXAMPLE_TEST_KEY"}},
        "allow_headers": ["Idempotency-Key", "X-Api-Version"],
        "steps": [
            {"id": "list", "method": "GET", "path": "/v1/orders",
             "paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "cursor",
                          "max_pages": 4},
             "assertions": [{"op": "status_is", "expected": 200}]},
            {"id": "ping", "method": "GET", "path": "/v1/ping",
             "assertions": [{"op": "status_is", "expected": 200}]},
            {"id": "cancel", "method": "POST", "path": "/v1/orders/{id}/cancel",
             "path_params": [{"name": "id", "from": {"step": "ping", "pointer": "/id"}}],
             "assertions": [{"op": "status_is", "expected": 200}]}]}"#;

    fn remote_v2_loader(_: &Path) -> Result<Contract, LoadError> {
        load_text(REMOTE_V2)
    }

    fn local_v2_loader(_: &Path) -> Result<Contract, LoadError> {
        load_text(&MINIMAL.replace("\"version\": 1", "\"version\": 2"))
    }

    fn literal_credential_loader(_: &Path) -> Result<Contract, LoadError> {
        let header = r#""headers": [{"name": "X-Api-Version", "value": "Bearer CANARYvalue"}],
             "assertions""#;
        load_text(&REMOTE_V2.replacen("\"assertions\"", header, 1))
    }

    #[test]
    fn validate_summarizes_what_a_v2_contract_would_reach_and_read() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &remote_v2_loader);
        let expected = "valid: contract `orders` with 3 step(s)\n\
            \x20 format: v2\n\
            \x20 target: remote, https://api.example.com (a run needs --allow-host api.example.com)\n\
            \x20 secret: bearer token from environment variable EXAMPLE_TEST_KEY \
            (a run needs --allow-env EXAMPLE_TEST_KEY)\n\
            \x20 headers: idempotency-key, x-api-version\n\
            \x20 requests: at most 6\n\
            \x20 steps:\n\
            \x20   list: GET /v1/orders (up to 4 pages)\n\
            \x20   ping: GET /v1/ping\n\
            \x20   cancel: POST /v1/orders/{id}/cancel\n";
        assert_eq!(outcome.code, 0);
        assert_eq!(outcome.stdout, expected);
        assert!(outcome.stderr.is_empty());

        let outcome = dispatch_with(&args(&["validate", "c.json"]), &local_v2_loader);
        let expected = "valid: contract `ping` with 1 step(s)\n\
            \x20 format: v2\n\
            \x20 target: local-demo (loopback only)\n\
            \x20 secret: none\n\
            \x20 requests: at most 1\n\
            \x20 steps:\n\
            \x20   get: GET /health\n";
        assert_eq!(outcome.stdout, expected);
    }

    #[test]
    fn json_output_is_ascii_and_means_the_same() {
        // A direction override, a character outside the basic plane, a C1
        // control and DEL, in a key and in a value.
        let pointer = "/a\u{202e}b\u{1f600}\u{85}\u{7f}\u{e9}";
        let value = serde_json::json!({ pointer: [pointer, "plain \"quoted\" \\ text"] });
        let json = serde_json::to_string(&value).expect("serializable");
        assert!(!json.is_ascii());
        let ascii = ascii_only(&json);
        assert!(
            ascii.bytes().all(|byte| (0x20..0x7f).contains(&byte)),
            "{ascii}"
        );
        let escaped = r"/a\u202eb\ud83d\ude00\u0085\u007f\u00e9";
        assert_eq!(ascii.matches(escaped).count(), 2, "{ascii}");
        let back: serde_json::Value = serde_json::from_str(&ascii).expect("valid JSON");
        assert_eq!(back, value);
        // ASCII text is returned as it is.
        let plain = r#"{"reason":null,"steps":[{"id":"a\"b\\"}]}"#;
        assert_eq!(ascii_only(plain), plain);
    }

    #[test]
    fn validate_reports_v2_issues_without_echoing_input() {
        let outcome = dispatch_with(&args(&["validate", "c.json"]), &literal_credential_loader);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        let issue = "  - field /steps/0/headers/0/value: literal value looks like a credential";
        assert!(outcome.stderr.contains(issue), "{}", outcome.stderr);
        assert!(!outcome.stderr.contains("CANARY"));
    }

    #[test]
    fn run_rejects_malformed_allow_flags_before_opening_a_contract() {
        // One run confirms one host and one variable: a second value is a
        // usage error, whether it repeats the first or names something else.
        let twice = |flag: &str, first: &str, second: &str| {
            args(&["run", "contract.json", flag, first, flag, second])
        };
        for values in [
            args(&["run", "contract.json", "--allow-host"]),
            args(&["run", "contract.json", "--allow-host=api.example.com"]),
            args(&["run", "--allow-host", "api.example.com"]),
            twice("--allow-host", "api.example.com", "api.example.com"),
            twice("--allow-host", "api.example.com", "api.example.org"),
            args(&["run", "contract.json", "--allow-env"]),
            args(&["run", "contract.json", "--allow-env=EXAMPLE_TEST_KEY"]),
            args(&["run", "--allow-env", "EXAMPLE_TEST_KEY"]),
            args(&["run", "contract.json", "--allow-envs", "EXAMPLE_TEST_KEY"]),
            twice("--allow-env", "EXAMPLE_TEST_KEY", "EXAMPLE_TEST_KEY"),
            twice("--allow-env", "EXAMPLE_TEST_KEY", "OTHER_KEY"),
            twice("--base-url", "http://127.0.0.1:1", "http://127.0.0.1:2"),
        ] {
            let outcome = dispatch_with(&values, &must_not_load);
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert_eq!(outcome.stderr, RUN_USAGE);
        }
    }

    #[test]
    fn help_documents_the_allow_flags_and_whether_https_was_built() {
        let help = help_text();
        assert!(help.contains(
            "  run <file> [--base-url <loopback-origin>] [--format text|json]\n\
             \x20            [--allow-host <host>] [--allow-env <NAME>]\n"
        ));
        assert!(
            help.contains("--allow-host <host>  confirm the HTTPS host a remote contract declares")
        );
        assert!(help.contains(
            "  --allow-env <NAME>   confirm the environment variable a contract reads its\n\
             \x20                      bearer token from; no other variable is read\n"
        ));
        assert!(help.contains("  Each option is given at most once.\n"));
        let built = if Http::https_available() {
            "Remote HTTPS in this build: available\n"
        } else {
            "Remote HTTPS in this build: not built (rebuild with `--features https`)\n"
        };
        assert!(help.contains(built));
    }
}
