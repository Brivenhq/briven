//! End-to-end: the real `invariant` binary (located by Cargo through
//! `CARGO_BIN_EXE_invariant`, never by a nested build) against the demo
//! fixture served in-process on a fresh loopback port per mode.
use invariant_mock::Mode;
use serde_json::Value;
use std::{
    net::SocketAddr,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::JoinHandle,
    time::Duration,
};

const EXAMPLE: &str = "../../examples/invoice.contract.json";
const PAYMENT: &str = "../../examples/payment-idempotency.contract.json";

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(mode: Mode) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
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
                    served = invariant_mock::serve(listener, mode) => served.unwrap(),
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

fn run(addr: SocketAddr, json: bool) -> (Option<i32>, String) {
    run_contract(EXAMPLE, addr, json)
}

fn run_contract(contract: &str, addr: SocketAddr, json: bool) -> (Option<i32>, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_invariant"));
    command.args(["run", contract, "--base-url", &format!("http://{addr}")]);
    if json {
        command.args(["--format", "json"]);
    }
    let output = command.output().unwrap();
    assert!(output.stderr.is_empty());
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
    )
}

#[test]
fn real_cli_distinguishes_same_shape_same_status_regression() {
    for (regression, exit, status) in [(false, 0, "passed"), (true, 1, "assertion_failed")] {
        let mode = if regression {
            Mode::Regression
        } else {
            Mode::Healthy
        };
        let fixture = Fixture::start(mode);
        let (code, raw) = run(fixture.addr, true);
        assert_eq!(code, Some(exit));
        assert_eq!(raw.lines().count(), 1);
        let report: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(report["status"], status);
        assert_eq!(report["contract_id"], "invoice-roundtrip");
        assert_eq!(report["steps"][0]["status"], "passed");
        let retrieve = &report["steps"][1];
        assert_eq!(retrieve["status"], status);
        assert_eq!(retrieve["assertions"][0]["outcome"], "passed");
        let check = &retrieve["assertions"][1];
        assert_eq!(check["pointer"], "/amount_minor");
        assert_eq!(check["operator"], "json_equals_capture");
        assert_eq!(
            check["outcome"],
            if regression { "failed" } else { "passed" }
        );
        assert_eq!(retrieve["assertions"][2]["outcome"], "passed");
        assert!(!raw.contains("usd"));

        // Default text format: same exit code, step summary, no values or bodies.
        let (code, text) = run(fixture.addr, false);
        assert_eq!(code, Some(exit));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "create: passed");
        assert_eq!(lines[1], format!("retrieve: {status}"));
        assert!(lines.last().unwrap().starts_with(&format!("run: {status}")));
        if regression {
            assert_eq!(
                lines[2],
                "  json_equals_capture \"/amount_minor\": value differs from the expected value"
            );
            assert_eq!(lines.len(), 4);
        } else {
            assert_eq!(lines.len(), 3);
        }
        // The final line carries a measured duration; every other line must be value-free.
        let body = lines[..lines.len() - 1].join("\n");
        for secret in ["usd", "1000", "1001", "demo"] {
            assert!(!body.contains(secret), "{secret}");
        }
    }
}

/// Removes `run_id`, `started_at`, `contract_sha256` and every `duration_ms`.
fn without_run_varying_fields(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                for key in ["run_id", "started_at", "contract_sha256", "duration_ms"] {
                    map.remove(key);
                }
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => (),
        }
    }
    strip(&mut value);
    value
}

#[test]
fn each_contract_fails_only_in_the_mode_that_breaks_its_scenario() {
    for (mode, invoice_exit, payment_exit) in [
        (Mode::Healthy, 0, 0),
        (Mode::Regression, 1, 0),
        (Mode::DuplicateReplay, 0, 1),
    ] {
        let fixture = Fixture::start(mode);
        assert_eq!(
            run_contract(EXAMPLE, fixture.addr, true).0,
            Some(invoice_exit)
        );
        // Twice on one instance: a healthy rerun replays an existing key.
        for _ in 0..2 {
            let (code, raw) = run_contract(PAYMENT, fixture.addr, true);
            assert_eq!(code, Some(payment_exit), "{mode:?}");
            let report: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(report["contract_id"], "payment-idempotent-replay");
            assert_eq!(report["steps"][0]["status"], "passed");
            let replay = &report["steps"][1];
            let outcomes: Vec<&str> = replay["assertions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|check| check["outcome"].as_str().unwrap())
                .collect();
            if payment_exit == 0 {
                assert_eq!(outcomes, ["passed", "passed", "passed"]);
            } else {
                // Same status and amount; only the payment ID differs.
                assert_eq!(report["status"], "assertion_failed");
                assert_eq!(outcomes, ["passed", "passed", "failed"]);
                let check = &replay["assertions"][2];
                assert_eq!(check["operator"], "json_equals_capture");
                assert_eq!(check["pointer"], "/id");
                assert_eq!(check["reason"], "value differs from the expected value");
            }
            // Drop the fields that vary per run (random UUID, clock, durations,
            // hash) so a digit run inside them can never match by chance.
            let evidence = without_run_varying_fields(report).to_string();
            for secret in ["pay_", "demo-key", "usd", "1000"] {
                assert!(!evidence.contains(secret), "{secret}");
            }
        }
    }
}
