use serde_json::Value;
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    time::Duration,
};

const EXAMPLE: &str = "../../examples/invoice.contract.json";
fn json_run(file: &str, origin: &str, code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_plumb-api"))
        .args(["run", file, "--format", "json", "--base-url", origin])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code));
    assert!(output.stderr.is_empty());
    let raw = String::from_utf8(output.stdout).unwrap();
    assert_eq!(raw.lines().count(), 1);
    assert!(!raw.contains("canary"));
    assert!(!raw.contains("usd"));
    assert!(!raw.contains(origin));
    assert!(!raw.contains(file));
    let doc: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["environment"], "local-demo");
    assert_eq!(doc["runner_version"], "0.1.0");
    assert_eq!(doc["run_id"].as_str().unwrap().len(), 36);
    assert!(doc["started_at"].as_str().unwrap().ends_with('Z'));
    assert!(doc["duration_ms"].is_u64());
    doc
}

#[test]
fn invalid_files_and_origins_are_sanitized() {
    let base = "http://127.0.0.1:8089";
    for (file, reason) in [
        ("missing-canary.json", "contract file unreadable"),
        // A device path is rejected before any open, in the same category.
        (r"\\.\pipe\canary", "contract file unreadable"),
        ("../../examples/fixtures/invalid.json", "invalid contract"),
    ] {
        let report = json_run(file, base, 2);
        assert_eq!(report["status"], "invalid");
        assert_eq!(report["reason"], reason);
        assert!(report["contract_id"].is_null());
        assert_eq!(
            report["contract_sha256"].is_string(),
            file.starts_with("../")
        );
        assert_eq!(report["steps"].as_array().unwrap().len(), 0);
    }
    let report = json_run(EXAMPLE, "http://canary@127.0.0.1:8089", 2);
    assert_eq!(report["status"], "invalid");
    assert_eq!(report["contract_sha256"].as_str().unwrap().len(), 64);
    // The contract is checked before the origin.
    let both = json_run(
        "../../examples/fixtures/invalid.json",
        "http://canary@127.0.0.1:8089",
        2,
    );
    assert_eq!(both["reason"], "invalid contract");
}

#[test]
fn connection_failure_skips_retrieve_and_omits_transport_details() {
    // Bind without listening and keep the socket for the whole test: the port
    // refuses connections, and it is never freed for another socket to reuse.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = reserved.local_addr().unwrap();
    let origin = format!("http://{addr}");
    // Nothing else may take the port while the run expects a refusal.
    assert!(
        TcpListener::bind(addr).is_err(),
        "the closed port must stay reserved for the whole test"
    );
    let report = json_run(EXAMPLE, &origin, 3);
    assert_eq!(report["status"], "execution_error");
    assert_eq!(report["reason"], "connection failed");
    assert_eq!(report["steps"][1]["status"], "skipped");
    drop(reserved);
}

#[test]
fn malformed_body_fails_json_assertions_and_no_second_request_is_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_plumb-api"));
    let trap = format!("http://{}", proxy.local_addr().unwrap());
    child
        .env("HTTP_PROXY", &trap)
        .env("http_proxy", &trap)
        .env("NO_PROXY", "")
        .env("no_proxy", "");
    child.args(["run", EXAMPLE, "--format", "json", "--base-url", &origin]);
    let server = std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let start = std::time::Instant::now();
        let mut socket = loop {
            match listener.accept() {
                Ok((socket, _)) => break socket,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        && start.elapsed() < Duration::from_secs(5) =>
                {
                    std::thread::sleep(Duration::from_millis(2))
                }
                Err(e) => panic!("{e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0; 2048];
        while !bytes.ends_with(b"}") {
            let n = socket.read(&mut chunk).unwrap();
            assert!(n > 0 && bytes.len() < 8192);
            bytes.extend_from_slice(&chunk[..n]);
        }
        assert!(bytes.starts_with(b"POST /invoices HTTP/1.1"));
        socket.write_all(b"HTTP/1.1 200 OK\r\nX-Private: canary\r\nContent-Length: 6\r\nConnection: close\r\n\r\ncanary").unwrap();
        listener
    });
    let output = child.output().unwrap();
    let listener = server.join().unwrap();
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let raw = String::from_utf8(output.stdout).unwrap();
    assert!(!raw.contains("canary"));
    let report: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(report["status"], "assertion_failed");
    assert_eq!(report["steps"][0]["assertions"][0]["outcome"], "passed");
    assert_eq!(
        report["steps"][0]["assertions"][1]["reason"],
        "response body is not valid JSON"
    );
    assert_eq!(report["steps"][1]["status"], "skipped");
}

#[test]
fn text_output_names_the_invalid_input_category_without_echoing_input() {
    let canary_file = "missing-canary.json";
    let canary_origin = "http://canary@127.0.0.1:8089";
    for (file, origin, category) in [
        (
            canary_file,
            "http://127.0.0.1:8089",
            "contract file unreadable",
        ),
        (
            "../../examples/fixtures/invalid.json",
            "http://127.0.0.1:8089",
            "invalid contract",
        ),
        (EXAMPLE, canary_origin, "forbidden origin"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_plumb-api"))
            .args(["run", file, "--base-url", origin])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.is_empty());
        let text = String::from_utf8(output.stdout).unwrap();
        let summary = format!("run: invalid ({category})");
        assert!(text.contains(&summary), "{text}");
        assert!(!text.contains("canary"), "{text}");
        assert!(!text.contains(file), "{text}");
        // JSON mode reports the same fixed category as its reason.
        assert_eq!(json_run(file, origin, 2)["reason"], category);
    }
}
