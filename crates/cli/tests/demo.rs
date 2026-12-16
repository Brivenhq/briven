//! End-to-end: the real `invariant` binary (located by Cargo through
//! `CARGO_BIN_EXE_invariant`, never by a nested build) against the demo
//! fixture served in-process on a fresh loopback port per mode.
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

/// One isolated fixture instance. Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(regression: bool) -> Self {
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
                    served = invariant_mock::serve(listener, regression) => served.unwrap(),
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
    let mut command = Command::new(env!("CARGO_BIN_EXE_invariant"));
    command.args(["run", EXAMPLE, "--base-url", &format!("http://{addr}")]);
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
        let fixture = Fixture::start(regression);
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
