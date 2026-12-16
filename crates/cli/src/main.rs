//! `invariant` command-line interface.
//!
//! Validate offline or run a contract against an explicit loopback origin.
//!
//! Arguments stay OS strings. A contract path is opened exactly as given, even
//! when it is not valid Unicode, so it can never be redirected to a different
//! file by lossy conversion.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use invariant_runner::{
    describe, load_contract, run_file,
    transport::{LoopbackHttp, DEFAULT_ORIGIN},
    Command, LoadError,
};
use invariant_runner::{Contract, ValidationError, MAX_CONTRACT_BYTES};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUCCESS_EXIT: u8 = 0;
const USAGE_EXIT: u8 = 2;
const INVALID_EXIT: u8 = 2;
const OUTPUT_ERROR_EXIT: u8 = 3;
const UNRECOGNIZED: &str = "error: unrecognized command or option; see `invariant --help`\n";
const VALIDATE_USAGE: &str =
    "error: `validate` expects exactly one contract file path; see `invariant --help`\n";
const UNREADABLE: &str = "error: the contract file could not be read; nothing was validated\n";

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
        format!("invariant {VERSION} - local API contract runner"),
        String::new(),
        String::from("Usage:"),
        String::from("  invariant <command> [arguments]"),
        String::from("  invariant --help | -h"),
        String::from("  invariant --version | -V"),
        String::new(),
        String::from("Commands:"),
        format!("  validate <file>  Validate a contract file (at most {MAX_CONTRACT_BYTES} bytes)"),
        String::from("  run <file> [--base-url <loopback-origin>] [--format text|json]"),
        String::new(),
        String::from("Exit codes:"),
        String::from("  0  help, version, valid contract or passed run"),
        String::from("  1  assertion failure"),
        String::from("  2  usage error, invalid contract or invalid origin"),
        String::from("  3  execution or output failure"),
    ];
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn version_text() -> String {
    format!("invariant {VERSION} ({})\n", describe())
}

fn missing_command() -> Outcome {
    Outcome::usage_error(format!("error: missing command\n\n{}", help_text()))
}

fn extra_arguments(flag: &str) -> Outcome {
    Outcome::usage_error(format!("error: {flag} takes no further arguments\n"))
}

fn run_command(args: &[OsString]) -> Outcome {
    let usage = || {
        Outcome::usage_error(
            "error: expected run <file> [--base-url <loopback-origin>] [--format text|json]\n"
                .into(),
        )
    };
    let Some((path, mut rest)) = args.split_first() else {
        return usage();
    };
    if path.to_str().is_some_and(|p| p.starts_with("--")) {
        return usage();
    }
    let mut base = None;
    let mut json = None;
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
            _ => return usage(),
        }
        rest = tail;
    }
    let report = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(run_file(
            Path::new(path),
            base.unwrap_or(DEFAULT_ORIGIN),
            &mut LoopbackHttp::default(),
            async {
                // A signal registration failure also stops execution.
                match tokio::signal::ctrl_c().await {
                    Ok(()) | Err(_) => (),
                }
            },
        )),
        Err(_) => invariant_runner::result::Report::runtime_unavailable(),
    };
    let stdout = if json.unwrap_or(false) {
        format!(
            "{}\n",
            serde_json::to_string(&report).expect("serializable report fields")
        )
    } else {
        report.to_string()
    };
    Outcome {
        code: report.status.exit_code(),
        stdout,
        stderr: String::new(),
    }
}

fn unrecognized() -> Outcome {
    Outcome::usage_error(UNRECOGNIZED.to_string())
}

fn valid_report(contract: &Contract) -> String {
    let id = contract.id();
    let steps = contract.steps().len();
    format!("valid: contract `{id}` with {steps} step(s)\n")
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

    use invariant_runner::validate_bytes;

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
        assert!(outcome.stdout.starts_with("invariant 0.1.0"));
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
        let expected = "invariant 0.1.0 (invariant-runner 0.1.0, contract format v1)\n";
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
        let path = "invariant-cli-test-file-that-does-not-exist.json";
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
}
