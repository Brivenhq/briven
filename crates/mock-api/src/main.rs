//! `invariant-mock`: local demonstration API fixture.
use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

const VERSION: &str = env!("CARGO_PKG_VERSION");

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
        format!("invariant-mock {VERSION} - local demo API fixture"),
        String::new(),
        String::from("Usage:"),
        String::from("  invariant-mock --mode healthy|regression --port <port>"),
        String::from("  invariant-mock --help | -h"),
        String::from("  invariant-mock --version | -V"),
        String::new(),
        String::from("Binds 127.0.0.1 only. Port 0 selects an available port."),
        String::from("Exit codes: 0 help/version, 2 usage, 3 server or output failure"),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Config {
    regression: bool,
    port: u16,
}

fn config(args: &[String]) -> Option<Config> {
    let [a, b, c, d] = args else { return None };
    let (mode, port) = match (a.as_str(), c.as_str()) {
        ("--mode", "--port") => (b, d),
        ("--port", "--mode") => (d, b),
        _ => return None,
    };
    let regression = match mode.as_str() {
        "healthy" => false,
        "regression" => true,
        _ => return None,
    };
    Some(Config {
        regression,
        port: port.parse().ok()?,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    amount_minor: i64,
    currency: String,
}

#[derive(Clone, Serialize)]
struct Invoice {
    id: &'static str,
    amount_minor: i64,
    currency: String,
}

#[derive(Clone)]
struct Fixture {
    invoice: Arc<Mutex<Option<Invoice>>>,
    regression: bool,
}

async fn create(
    State(state): State<Fixture>,
    body: Result<Json<Create>, JsonRejection>,
) -> Result<Json<Invoice>, StatusCode> {
    let Json(input) = body.map_err(|_| StatusCode::BAD_REQUEST)?;
    let invoice = Invoice {
        id: "demo",
        amount_minor: input.amount_minor,
        currency: input.currency,
    };
    *state
        .invoice
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? = Some(invoice.clone());
    Ok(Json(invoice))
}

async fn retrieve(State(state): State<Fixture>) -> Result<Json<Invoice>, StatusCode> {
    let mut invoice = state
        .invoice
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .clone()
        .ok_or(StatusCode::NOT_FOUND)?;
    if state.regression {
        invoice.amount_minor = invoice
            .amount_minor
            .checked_add(1)
            .ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    }
    Ok(Json(invoice))
}

async fn serve(config: Config) -> io::Result<()> {
    let listener =
        tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, config.port)).await?;
    let app = Router::new()
        .route("/invoices", post(create))
        .route("/invoices/demo", get(retrieve))
        .layer(DefaultBodyLimit::max(65536))
        .with_state(Fixture {
            invoice: Arc::default(),
            regression: config.regression,
        });
    // Signal readiness only after binding. Tests use ephemeral ports.
    writeln!(io::stdout(), "http://{}", listener.local_addr()?)?;
    io::stdout().flush()?;
    axum::serve(listener, app).await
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
            "error: expected --mode healthy|regression --port <port>; no port was bound\n".into(),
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
        let usage = "--mode healthy|regression --port <port>";
        let local = "Binds 127.0.0.1 only";
        assert_eq!(outcome.code, 0);
        assert!(outcome.stdout.starts_with("invariant-mock 0.1.0"));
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
    fn modes_and_port_are_strict() {
        for mode in ["healthy", "regression"] {
            let expected = Some(Config {
                regression: mode == "regression",
                port: 8089,
            });
            assert_eq!(config(&args(&["--mode", mode, "--port", "8089"])), expected);
            assert_eq!(config(&args(&["--port", "8089", "--mode", mode])), expected);
        }
        assert_eq!(config(&args(&["--mode", "unknown", "--port", "80"])), None);
        assert_eq!(
            config(&args(&["--mode", "healthy", "--port", "70000"])),
            None
        );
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
