//! `invariant-mock`: local demonstration API fixture.
//!
//! M0 foundation: only `--help` and `--version` work. Serving the healthy and
//! regression fixtures is planned for M2; this build never binds a socket and
//! makes no network calls.

use std::io::{self, Write};
use std::process::ExitCode;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SERVE_MILESTONE: &str = "M2";
const SUCCESS_EXIT: u8 = 0;
const USAGE_EXIT: u8 = 2;
const OUTPUT_ERROR_EXIT: u8 = 3;
const UNRECOGNIZED: &str = "error: unrecognized option; see `invariant-mock --help`\n";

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
}

fn help_text() -> String {
    let lines = [
        format!("invariant-mock {VERSION} - local demo API fixture (M0 foundation)"),
        String::new(),
        String::from("Usage:"),
        String::from("  invariant-mock --mode healthy|regression --port <port>"),
        String::from("  invariant-mock --help | -h"),
        String::from("  invariant-mock --version | -V"),
        String::new(),
        format!("Serving is unfinished (planned for {SERVE_MILESTONE}) and exits 2."),
        String::from("Exit codes: 0 help/version, 2 usage or unfinished, 3 output failure"),
    ];
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn version_text() -> String {
    format!("invariant-mock {VERSION}\n")
}

fn missing_arguments() -> Outcome {
    Outcome::usage_error(format!("error: missing arguments\n\n{}", help_text()))
}

fn extra_arguments(flag: &str) -> Outcome {
    Outcome::usage_error(format!("error: {flag} takes no further arguments\n"))
}

fn unfinished_serve() -> Outcome {
    let status = format!("serving is not implemented yet (planned for {SERVE_MILESTONE})");
    Outcome::usage_error(format!("error: {status}; no port was bound\n"))
}

fn unrecognized() -> Outcome {
    Outcome::usage_error(UNRECOGNIZED.to_string())
}

fn dispatch(args: &[String]) -> Outcome {
    let Some(first) = args.first() else {
        return missing_arguments();
    };
    let has_extra = args.len() > 1;
    match first.as_str() {
        "-h" | "--help" if !has_extra => Outcome::success(help_text()),
        "-V" | "--version" if !has_extra => Outcome::success(version_text()),
        "-h" | "--help" | "-V" | "--version" => extra_arguments(first),
        "--mode" | "--port" => unfinished_serve(),
        _ => unrecognized(),
    }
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
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let outcome = dispatch(&args);
    match emit(&outcome) {
        Ok(()) => ExitCode::from(outcome.code),
        Err(_) => ExitCode::from(OUTPUT_ERROR_EXIT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().copied().map(String::from).collect()
    }

    #[test]
    fn help_succeeds_on_stdout() {
        let outcome = dispatch(&args(&["--help"]));
        let usage = "--mode healthy|regression --port <port>";
        let unfinished = "Serving is unfinished (planned for M2)";
        assert_eq!(outcome.code, 0);
        assert!(outcome.stdout.starts_with("invariant-mock 0.1.0"));
        assert!(outcome.stdout.contains(usage));
        assert!(outcome.stdout.contains(unfinished));
        assert!(outcome.stderr.is_empty());
    }

    #[test]
    fn short_help_matches_long_help() {
        let short = dispatch(&args(&["-h"]));
        assert_eq!(short, dispatch(&args(&["--help"])));
    }

    #[test]
    fn version_reports_package_version() {
        let outcome = dispatch(&args(&["--version"]));
        assert_eq!(outcome.code, 0);
        assert_eq!(outcome.stdout, "invariant-mock 0.1.0\n");
        assert!(outcome.stderr.is_empty());
        assert_eq!(dispatch(&args(&["-V"])), outcome);
    }

    #[test]
    fn missing_arguments_is_usage_error() {
        let outcome = dispatch(&[]);
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert!(outcome.stderr.starts_with("error: missing arguments"));
    }

    #[test]
    fn serving_is_explicitly_unfinished_and_binds_nothing() {
        let expected = "not implemented yet (planned for M2)";
        for mode in ["healthy", "regression"] {
            let outcome = dispatch(&args(&["--mode", mode, "--port", "8089"]));
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert!(outcome.stderr.contains(expected));
            assert!(outcome.stderr.contains("no port was bound"));
        }
    }

    #[test]
    fn port_first_is_also_unfinished() {
        let outcome = dispatch(&args(&["--port", "8089"]));
        assert_eq!(outcome.code, 2);
        assert!(outcome.stderr.contains("no port was bound"));
    }

    #[test]
    fn unknown_option_is_rejected_without_echoing_input() {
        let outcome = dispatch(&args(&["--listen-everywhere"]));
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert_eq!(outcome.stderr, UNRECOGNIZED);
        assert!(!outcome.stderr.contains("listen-everywhere"));
    }

    #[test]
    fn help_and_version_reject_extra_arguments() {
        for flag in ["--help", "-h", "--version", "-V"] {
            let outcome = dispatch(&args(&[flag, "--port"]));
            assert_eq!(outcome.code, 2);
            assert!(outcome.stdout.is_empty());
            assert!(outcome.stderr.contains("takes no further arguments"));
        }
    }
}
