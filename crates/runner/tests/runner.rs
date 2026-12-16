use invariant_runner::{run, transport::*};
use std::{collections::VecDeque, future::pending};

const EXAMPLE: &[u8] = include_bytes!("../../../examples/invoice.contract.json");
#[derive(Default)]
struct Fake {
    requests: Vec<(String, String, Option<serde_json::Value>)>,
    replies: VecDeque<Result<Response, Failure>>,
}

impl Transport for Fake {
    async fn send(&mut self, origin: Origin, step: &Step) -> Result<Response, Failure> {
        assert_eq!(origin.address().to_string(), "127.0.0.1:8089");
        self.requests.push((
            step.method().as_str().to_owned(),
            step.path().to_owned(),
            step.json().cloned(),
        ));
        self.replies.pop_front().expect("unexpected request")
    }
}

#[tokio::test]
async fn full_validation_before_transport() {
    let mut fake = Fake::default();
    let mut late: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    late["steps"][1]["path"] = "/../bad".into();
    for bytes in [
        serde_json::to_vec(&late).unwrap(),
        vec![b' '; 65537],
        b"{}".to_vec(),
    ] {
        let report = run(&bytes, DEFAULT_ORIGIN, &mut fake, pending()).await;
        assert_eq!(report.status.exit_code(), 2);
        assert_eq!(report.reason, Some("invalid contract"));
        // Oversized input is never hashed as if it were a complete file.
        assert_eq!(report.contract_sha256.is_none(), bytes.len() > 65536);
        assert!(report.steps.is_empty());
    }
    for origin in [
        "http://localhost:8089",
        "https://127.0.0.1:80",
        "http://127.1:80",
        "http://2130706433:80",
        "http://127.0.0.2:80",
        "http://127.0.0.1:0",
        "http://[::1]:65536",
        "http://user@127.0.0.1:80",
        "http://[::1]:80/",
        "http://127.0.0.1:80#x",
        "http://127.0.0.1:80?x",
        "http://example.invalid:8089",
        "http://[::ffff:127.0.0.1]:80",
        "http://127.0.0.1:08089",
        "http://127.0.0.1:+8089",
        "http://127.0.0.1:",
        "HTTP://127.0.0.1:8089",
        "http://[0:0:0:0:0:0:0:1]:8089",
    ] {
        let report = run(EXAMPLE, origin, &mut fake, pending()).await;
        assert_eq!(report.status.exit_code(), 2);
    }
    assert!(Origin::parse("http://[::1]:8089").is_some());
    assert!(fake.requests.is_empty());
}

use invariant_runner::result::Status;
use serde_json::json;
use std::time::Duration;

fn invoice(amount: u32) -> Result<Response, Failure> {
    Ok(Response {
        status: 200,
        bytes: json!({"amount_minor":amount,"currency":"usd","id":"private-canary"})
            .to_string()
            .into_bytes(),
    })
}

#[tokio::test]
async fn ordered_requests_and_sanitized_capture_comparison() {
    for (amount, code) in [(1000, 0), (1001, 1)] {
        let mut fake = Fake {
            replies: [invoice(1000), invoice(amount)].into(),
            ..Fake::default()
        };
        let report = run(EXAMPLE, DEFAULT_ORIGIN, &mut fake, pending()).await;
        assert_eq!(report.status.exit_code(), code);
        assert_eq!(
            fake.requests,
            vec![
                (
                    "POST".into(),
                    "/invoices".into(),
                    Some(json!({"amount_minor":1000,"currency":"usd"}))
                ),
                ("GET".into(), "/invoices/demo".into(), None)
            ]
        );
        assert_eq!(report.steps[0].status, Status::Passed);
        assert_eq!(report.steps[1].assertions[2].outcome, "passed");
        assert_eq!(report.steps[1].assertions[1].reason.is_some(), code == 1);
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains("private-canary"));
        assert!(!json.contains("usd"));
        assert!(!report.to_string().contains("private-canary"));
    }
}

#[tokio::test]
async fn failures_stop_before_second_request() {
    for (reply, code) in [
        (Err(Failure::Connection), 3),
        (
            Ok(Response {
                status: 200,
                bytes: vec![0; MAX_RESPONSE_BYTES + 1],
            }),
            3,
        ),
        (
            Ok(Response {
                status: 200,
                bytes: b"private-canary".to_vec(),
            }),
            1,
        ),
        (invoice(1010), 1),
    ] {
        let mut fake = Fake {
            replies: [reply].into(),
            ..Fake::default()
        };
        let report = run(EXAMPLE, DEFAULT_ORIGIN, &mut fake, pending()).await;
        assert_eq!(report.status.exit_code(), code);
        assert_eq!(fake.requests.len(), 1);
        assert_eq!(report.steps[1].status, Status::Skipped);
        assert!(report.steps[1].assertions.is_empty());
        assert!(!serde_json::to_string(&report)
            .unwrap()
            .contains("private-canary"));
    }
}

struct Slow {
    calls: usize,
    delay: u64,
    active: bool,
}
impl Transport for Slow {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        self.calls += 1;
        self.active = true;
        struct Pending<'a>(&'a mut bool);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                *self.0 = false;
            }
        }
        let _guard = Pending(&mut self.active);
        tokio::time::sleep(Duration::from_secs(self.delay)).await;
        Ok(Response {
            status: 200,
            bytes: b"not JSON".to_vec(),
        })
    }
}

#[tokio::test(start_paused = true)]
async fn timeout_cancellation_and_total_deadline_drop_in_flight_requests() {
    let steps:Vec<_>=(0..10).map(|i| json!({"id":format!("s{i}"),"method":"GET","path":"/","assertions":[{"op":"status_is","expected":200}]})).collect();
    let bytes =
        serde_json::to_vec(&json!({"version":1,"id":"slow","target":"local-demo","steps":steps}))
            .unwrap();
    for (delay, cancel, seconds, calls, failure) in [
        (6, 60, 5, 1, Failure::Timeout),
        (4, 60, 30, 8, Failure::Deadline),
        (4, 1, 1, 1, Failure::Cancelled),
    ] {
        let mut slow = Slow {
            calls: 0,
            delay,
            active: false,
        };
        let report = run(
            &bytes,
            DEFAULT_ORIGIN,
            &mut slow,
            tokio::time::sleep(Duration::from_secs(cancel)),
        )
        .await;
        assert_eq!(report.status, Status::ExecutionError);
        assert_eq!(report.reason, Some(failure.message()));
        assert_eq!(report.duration_ms, seconds * 1000);
        assert_eq!(slow.calls, calls);
        assert!(!slow.active);
        assert_eq!(report.steps.len(), 10);
        assert_eq!(report.steps[9].status, Status::Skipped);
    }
}

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const STATUS_ONLY:&[u8]=br#"{"version":1,"id":"test","target":"local-demo","steps":[{"id":"first","method":"GET","path":"/","assertions":[{"op":"status_is","expected":200}]}]}"#;

async fn exchange(headers: &str, body: &[u8]) -> invariant_runner::result::Report {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            request.push(socket.read_u8().await.unwrap());
        }
        assert!(request.starts_with(b"GET / HTTP/1.1"));
        socket.write_all(headers.as_bytes()).await.unwrap();
        socket.write_all(body).await.unwrap();
        socket.shutdown().await.unwrap();
    };
    let mut http = LoopbackHttp::default();
    let client = run(STATUS_ONLY, &base, &mut http, pending());
    let (_, report) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
    report
}

#[tokio::test]
async fn actual_chunked_and_declared_response_limits() {
    for n in [MAX_RESPONSE_BYTES, MAX_RESPONSE_BYTES + 1] {
        let mut chunk = format!("{n:x}\r\n").into_bytes();
        chunk.extend(vec![b'x'; n]);
        chunk.extend_from_slice(b"\r\n0\r\n\r\n");
        let report = exchange(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            &chunk,
        )
        .await;
        if n == MAX_RESPONSE_BYTES {
            assert_eq!(report.status, Status::Passed);
        } else {
            assert_eq!(report.status, Status::ExecutionError);
            assert_eq!(report.reason, Some(Failure::BodyLimit.message()));
        }
    }
    let report = exchange("HTTP/1.1 200 OK\r\nContent-Length: 262145\r\n\r\n", b"").await;
    assert_eq!(report.reason, Some(Failure::BodyLimit.message()));
    let report = exchange(
        "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n",
        b"truncated",
    )
    .await;
    assert_eq!(report.status, Status::ExecutionError);
}

#[tokio::test]
async fn redirect_is_evaluated_without_following() {
    let trap = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let location = format!("http://{}/private-canary", trap.local_addr().unwrap());
    let report = exchange(
        &format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"),
        b"",
    )
    .await;
    assert_eq!(report.status, Status::AssertionFailed);
    assert!(!serde_json::to_string(&report)
        .unwrap()
        .contains("private-canary"));
    assert!(
        tokio::time::timeout(Duration::from_millis(50), trap.accept())
            .await
            .is_err()
    );
}

/// Signals cancellation while answering, so the response wins the race but
/// cancellation is already pending when the run would otherwise pass.
struct CancelDuringLast(Option<tokio::sync::oneshot::Sender<()>>);
impl Transport for CancelDuringLast {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        if let Some(tx) = self.0.take() {
            tx.send(()).unwrap();
        }
        Ok(Response {
            status: 200,
            bytes: Vec::new(),
        })
    }
}

#[tokio::test]
async fn cancellation_after_final_response_is_never_a_pass() {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut transport = CancelDuringLast(Some(tx));
    let report = run(STATUS_ONLY, DEFAULT_ORIGIN, &mut transport, async {
        rx.await.unwrap()
    })
    .await;
    assert_eq!(report.steps[0].status, Status::Passed);
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some(Failure::Cancelled.message()));
}

#[tokio::test]
async fn dropped_write_is_an_execution_error_and_never_resent() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let post = br#"{"version":1,"id":"write","target":"local-demo","steps":[{"id":"create","method":"POST","path":"/invoices","json":{"amount_minor":1},"assertions":[{"op":"status_is","expected":200}]}]}"#;
    let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"{\"amount_minor\":1}") {
            request.push(socket.read_u8().await.unwrap());
        }
        assert!(request.starts_with(b"POST /invoices HTTP/1.1"));
        drop(socket);
    };
    let mut http = LoopbackHttp::default();
    let client = run(post, &origin, &mut http, pending());
    let (_, report) = tokio::time::timeout(Duration::from_secs(8), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.steps.len(), 1);
    assert!(report.steps[0].assertions.is_empty());
    // A hidden retry would open a second connection for the same write.
    assert!(
        tokio::time::timeout(Duration::from_millis(300), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn cancellation_closes_real_inflight_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let server = async {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n\r\n") {
            line.push(socket.read_u8().await.unwrap());
        }
        tx.send(()).unwrap();
        let mut byte = [0; 1];
        match socket.read(&mut byte).await {
            Ok(0) => (),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => (),
            result => panic!("socket remained open: {result:?}"),
        }
    };
    let mut http = LoopbackHttp::default();
    let client = run(STATUS_ONLY, &origin, &mut http, async { rx.await.unwrap() });
    let (_, report) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(server, client)
    })
    .await
    .unwrap();
    assert_eq!(report.reason, Some(Failure::Cancelled.message()));
    assert_eq!(report.status, Status::ExecutionError);
}

#[tokio::test]
async fn evidence_hashes_exact_read_bytes_and_escapes_terminal_controls() {
    let mut fake = Fake::default();
    let report = run(b"abc", DEFAULT_ORIGIN, &mut fake, pending()).await;
    assert_eq!(
        report.contract_sha256.as_deref(),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    let oversized = run(&vec![0; 65537], DEFAULT_ORIGIN, &mut fake, pending()).await;
    assert!(oversized.contract_sha256.is_none());
    assert_ne!(report.run_id, oversized.run_id);
    assert_eq!(
        invariant_runner::result::Report::runtime_unavailable()
            .status
            .exit_code(),
        3
    );
    let mut contract: serde_json::Value = serde_json::from_slice(STATUS_ONLY).unwrap();
    contract["steps"][0]["assertions"][0] =
        json!({"op":"json_equals","expected":"secret-canary","pointer":"/\u{1b}[31m\n"});
    fake.replies.push_back(invoice(1000));
    let report = run(
        &serde_json::to_vec(&contract).unwrap(),
        DEFAULT_ORIGIN,
        &mut fake,
        pending(),
    )
    .await;
    assert_eq!(report.status, Status::AssertionFailed);
    let text = report.to_string();
    assert!(!text.contains('\u{1b}'));
    assert!(!text.contains("canary"));
    assert_eq!(text.lines().count(), 3);
    assert!(!serde_json::to_string(&report).unwrap().contains("canary"));
}

/// Moves the paused clock past the run deadline in the same poll that returns
/// the response. The response wins the race, and the deadline passes after it
/// is received but before evaluation finishes.
struct ArrivesAtDeadline(VecDeque<Response>);
impl Transport for ArrivesAtDeadline {
    async fn send(&mut self, _: Origin, _: &Step) -> Result<Response, Failure> {
        let advance = tokio::time::advance(Duration::from_secs(31));
        let mut advance = std::pin::pin!(advance);
        // The first poll moves the clock synchronously; the remaining yield is irrelevant.
        let _ = std::future::Future::poll(
            advance.as_mut(),
            &mut std::task::Context::from_waker(std::task::Waker::noop()),
        );
        Ok(self.0.pop_front().expect("unexpected request"))
    }
}

fn reply(amount: u32) -> Response {
    invoice(amount).unwrap()
}

#[tokio::test(start_paused = true)]
async fn deadline_after_a_received_response_never_hides_an_assertion_failure() {
    let mut late = ArrivesAtDeadline([reply(1001)].into());
    let mut contract: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    // A single step whose own check fails: 1001 differs from the expected 1000.
    contract["steps"].as_array_mut().unwrap().truncate(1);
    let bytes = serde_json::to_vec(&contract).unwrap();
    let report = run(&bytes, DEFAULT_ORIGIN, &mut late, pending()).await;
    assert_eq!(report.status, Status::AssertionFailed);
    assert_eq!(report.status.exit_code(), 1);
    assert_eq!(report.steps[0].status, Status::AssertionFailed);
    assert_eq!(report.steps[0].assertions[1].outcome, "failed");
    assert!(report.duration_ms >= 30_000);
}

#[tokio::test(start_paused = true)]
async fn deadline_that_prevents_evaluation_is_still_an_execution_error() {
    // The first step passes but uses up the deadline. The second step is never
    // sent or evaluated, so the run cannot pass and cannot claim a failure.
    let mut late = ArrivesAtDeadline([reply(1000), reply(1001)].into());
    let report = run(EXAMPLE, DEFAULT_ORIGIN, &mut late, pending()).await;
    assert_eq!(report.steps[0].status, Status::Passed);
    assert_eq!(report.steps[1].status, Status::ExecutionError);
    assert!(report.steps[1].assertions.is_empty());
    assert_eq!(report.status, Status::ExecutionError);
    assert_eq!(report.reason, Some(Failure::Deadline.message()));
    assert_eq!(late.0.len(), 1, "the second request must not be sent");
}
