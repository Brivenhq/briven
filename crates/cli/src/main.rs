//! `invariant` command-line interface.
//!
//! M0 foundation: `--help` and `--version` work. `validate` (M1) and `run` (M2)
//! are explicitly unfinished and exit with a usage error without reading files
//! or making requests.

use std::io::{self, Write};
use std::process::ExitCode;

use invariant_runner::{describe, unfinished, Command};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SUCCESS_EXIT: u8 = 0;
const USAGE_EXIT: u8 = 2;
const OUTPUT_ERROR_EXIT: u8 = 3;
const UNRECOGNIZED: &str = "error: unrecognized command or option; see `invariant --help`\n";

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
    let validate = Command::Validate.planned_milestone();
    let run = Command::Run.planned_milestone();
    let lines = [
        format!("invariant {VERSION} - local API contract runner (M0 foundation)"),
        String::new(),
        String::from("Usage:"),
        String::from("  invariant <command> [arguments]"),
        String::from("  invariant --help | -h"),
        String::from("  invariant --version | -V"),
        String::new(),
        String::from("Commands:"),
        format!("  validate <file>  Unfinished (planned for {validate}); exits 2"),
        format!("  run <file>       Unfinished (planned for {run}); exits 2"),
        String::new(),
        String::from("Exit codes: 0 help/version, 2 usage or unfinished, 3 output failure"),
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

fn unfinished_command(command: Command) -> Outcome {
    Outcome::usage_error(format!("error: {}\n", unfinished(command)))
}

fn unrecognized() -> Outcome {
    Outcome::usage_error(UNRECOGNIZED.to_string())
}

fn dispatch(args: &[String]) -> Outcome {
    let Some(first) = args.first() else {
        return missing_command();
    };
    let has_extra = args.len() > 1;
    match first.as_str() {
        "-h" | "--help" if !has_extra => Outcome::success(help_text()),
        "-V" | "--version" if !has_extra => Outcome::success(version_text()),
        "-h" | "--help" | "-V" | "--version" => extra_arguments(first),
        name => match Command::parse(name) {
            Some(command) => unfinished_command(command),
            None => unrecognized(),
        },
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
    fn long_help_succeeds_on_stdout() {
        let outcome = dispatch(&args(&["--help"]));
        let validate = "validate <file>  Unfinished (planned for M1)";
        let run = "run <file>       Unfinished (planned for M2)";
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
    fn validate_is_explicitly_unfinished() {
        let outcome = dispatch(&args(&["validate", "contract.json"]));
        let expected = "`validate` is not implemented yet (planned for M1)";
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert!(outcome.stderr.contains(expected));
        assert!(outcome.stderr.contains("no contract was read"));
    }

    #[test]
    fn validate_without_path_is_still_unfinished() {
        let outcome = dispatch(&args(&["validate"]));
        assert_eq!(outcome.code, 2);
        assert!(outcome.stderr.contains("not implemented yet"));
    }

    #[test]
    fn run_is_explicitly_unfinished_and_emits_no_json() {
        let outcome = dispatch(&args(&["run", "contract.json", "--format", "json"]));
        let expected = "`run` is not implemented yet (planned for M2)";
        assert_eq!(outcome.code, 2);
        assert!(outcome.stdout.is_empty());
        assert!(outcome.stderr.contains(expected));
        assert!(outcome.stderr.contains("no requests were made"));
    }

    #[test]
    fn unfinished_commands_never_report_pass_or_assertion_failure() {
        for name in ["validate", "run"] {
            let outcome = dispatch(&args(&[name]));
            assert_ne!(outcome.code, 0);
            assert_ne!(outcome.code, 1);
        }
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
