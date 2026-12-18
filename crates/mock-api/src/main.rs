//! `briven-mock`: local demonstration API fixture. See the library docs.
use std::io::{self, Write};
use std::process::ExitCode;

use briven_mock::Mode;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const SUCCESS_EXIT: u8 = 0;
const USAGE_EXIT: u8 = 2;
const OUTPUT_ERROR_EXIT: u8 = 3;
const UNRECOGNIZED: &str = "error: unrecognized option; see `briven-mock --help`\n";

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
        format!("briven-mock {VERSION} - local demo API fixture"),
        String::new(),
        String::from("Usage:"),
        String::from("  briven-mock --mode healthy|regression|duplicate-replay --port <port>"),
        String::from("  briven-mock --mode stripe|stripe-<fault> --port <port>"),
        String::from("  briven-mock --mode github|github-<fault> --port <port>"),
        String::from("  briven-mock --help | -h"),
        String::from("  briven-mock --version | -V"),
        String::new(),
        String::from("Modes:"),
        String::from("  healthy           invoices and payments behave correctly"),
        String::from("  regression        GET /invoices/demo returns 1 more minor unit"),
        String::from("  duplicate-replay  replaying a payment's idempotency key creates a new one"),
        String::new(),
        String::from(
            "Stripe-shaped modes (a fake imitation for contracts/stripe-test, not Stripe):",
        ),
        String::from("  stripe                      every imitated behavior is correct"),
        String::from(
            "  stripe-amount-drift         a retrieved payment intent has 1 more minor unit",
        ),
        String::from("  stripe-replay-duplicates    Idempotency-Key is ignored"),
        String::from("  stripe-page-overlap         starting_after is inclusive, so pages overlap"),
        String::from(
            "  stripe-page-gap             starting_after skips an item, so one is on no page",
        ),
        String::from("  stripe-invoice-total-drift  an invoice total is 1 more than its lines"),
        String::new(),
        String::from(
            "GitHub-shaped modes (a fake imitation for contracts/github-api, not GitHub):",
        ),
        String::from("  github                      every imitated behavior is correct"),
        String::from(
            "  github-title-drift          a retrieved issue title lacks its last character",
        ),
        String::from(
            "  github-label-duplicates     adding a label twice puts it on the issue twice",
        ),
        String::from("  github-comment-count-drift  an issue counts 1 comment fewer than it has"),
        String::from(
            "  github-page-gap             later pages skip an item, so one is on no page",
        ),
        String::new(),
        String::from("Binds 127.0.0.1 only. Port 0 selects an available port."),
        String::from("Exit codes: 0 help/version, 2 usage, 3 server or output failure"),
    ];
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn version_text() -> String {
    format!("briven-mock {VERSION}\n")
}

fn missing_arguments() -> Outcome {
    Outcome::usage_error(format!("error: missing arguments\n\n{}", help_text()))
}

fn extra_arguments(flag: &str) -> Outcome {
    Outcome::usage_error(format!("error: {flag} takes no further arguments\n"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Config {
    mode: Mode,
    port: u16,
}

fn config(args: &[String]) -> Option<Config> {
    let [a, b, c, d] = args else { return None };
    let (mode, port) = match (a.as_str(), c.as_str()) {
        ("--mode", "--port") => (b, d),
        ("--port", "--mode") => (d, b),
        _ => return None,
    };
    Some(Config {
        mode: Mode::parse(mode)?,
        port: port.parse().ok()?,
    })
}

async fn serve(config: Config) -> io::Result<()> {
    let listener =
        tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, config.port)).await?;
    // Signal readiness only after binding. Tests and demo scripts use port 0.
    writeln!(io::stdout(), "http://{}", listener.local_addr()?)?;
    io::stdout().flush()?;
    briven_mock::serve(listener, config.mode).await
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
        "--mode" | "--port" => Outcome::usage_error(
            "error: expected --mode <mode> --port <port>, with a mode listed by `briven-mock --help`; no port was bound\n".into(),
        ),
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if let Some(config) = config(&args) {
        if serve(config).await.is_err() {
            let _diagnostic = writeln!(io::stderr(), "error: local mock server failed");
            return ExitCode::from(OUTPUT_ERROR_EXIT);
        }
        return ExitCode::SUCCESS;
    }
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
        let usage = "--mode healthy|regression|duplicate-replay --port <port>";
        let local = "Binds 127.0.0.1 only";
        assert_eq!(outcome.code, 0);
        assert!(outcome.stdout.starts_with("briven-mock 0.1.0"));
        assert!(outcome.stdout.contains(usage));
        assert!(outcome.stdout.contains(local));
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
        assert_eq!(outcome.stdout, "briven-mock 0.1.0\n");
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
    fn modes_and_port_are_strict() {
        for (name, mode) in [
            ("healthy", Mode::Healthy),
            ("regression", Mode::Regression),
            ("duplicate-replay", Mode::DuplicateReplay),
        ] {
            let expected = Some(Config { mode, port: 8089 });
            assert_eq!(config(&args(&["--mode", name, "--port", "8089"])), expected);
            assert_eq!(config(&args(&["--port", "8089", "--mode", name])), expected);
        }
        for unknown in [
            "unknown",
            "Healthy",
            "duplicate_replay",
            "duplicate-replay ",
        ] {
            assert_eq!(config(&args(&["--mode", unknown, "--port", "80"])), None);
        }
        assert_eq!(
            config(&args(&["--mode", "healthy", "--port", "70000"])),
            None
        );
    }

    #[test]
    fn stripe_modes_are_accepted_and_listed() {
        use briven_mock::StripeFault;
        let help = help_text();
        assert!(help.contains("  briven-mock --mode stripe|stripe-<fault> --port <port>\n"));
        for (name, fault) in [
            ("stripe", StripeFault::None),
            ("stripe-amount-drift", StripeFault::AmountDrift),
            ("stripe-replay-duplicates", StripeFault::ReplayDuplicates),
            ("stripe-page-overlap", StripeFault::PageOverlap),
            ("stripe-page-gap", StripeFault::PageGap),
            ("stripe-invoice-total-drift", StripeFault::InvoiceTotalDrift),
        ] {
            let mode = Mode::Stripe(fault);
            let expected = Some(Config { mode, port: 8090 });
            assert_eq!(config(&args(&["--mode", name, "--port", "8090"])), expected);
            assert_eq!(config(&args(&["--port", "8090", "--mode", name])), expected);
            assert!(help.contains(&format!("  {name} ")), "{name}");
        }
        for unknown in [
            "Stripe",
            "stripe-",
            "stripe-unknown",
            "stripe_amount_drift",
            "stripe ",
        ] {
            assert_eq!(config(&args(&["--mode", unknown, "--port", "80"])), None);
        }
    }

    #[test]
    fn github_modes_are_accepted_and_listed() {
        use briven_mock::GithubFault;
        let help = help_text();
        assert!(help.contains("  briven-mock --mode github|github-<fault> --port <port>\n"));
        for (name, fault) in [
            ("github", GithubFault::None),
            ("github-title-drift", GithubFault::TitleDrift),
            ("github-label-duplicates", GithubFault::LabelDuplicates),
            ("github-comment-count-drift", GithubFault::CommentCountDrift),
            ("github-page-gap", GithubFault::PageGap),
        ] {
            let mode = Mode::Github(fault);
            let expected = Some(Config { mode, port: 8091 });
            assert_eq!(config(&args(&["--mode", name, "--port", "8091"])), expected);
            assert_eq!(config(&args(&["--port", "8091", "--mode", name])), expected);
            assert!(help.contains(&format!("  {name} ")), "{name}");
        }
        for unknown in [
            "GitHub",
            "Github",
            "github-",
            "github-unknown",
            "github_page_gap",
            "github ",
            "github-page-overlap",
        ] {
            assert_eq!(config(&args(&["--mode", unknown, "--port", "80"])), None);
        }
    }

    #[test]
    fn port_alone_is_invalid() {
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
