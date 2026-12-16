//! Exercise both actual binaries. Cargo exposes CARGO_BIN_EXE only for the
//! current package, so ask Cargo for the locked sibling artifact once, offline.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

fn cli_binary() -> String {
    let build = Command::new(env!("CARGO"))
        .args([
            "build",
            "--offline",
            "--locked",
            "-p",
            "invariant",
            "--message-format=json",
        ])
        .output()
        .expect("build CLI");
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    String::from_utf8(build.stdout)
        .unwrap()
        .lines()
        .find_map(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            if event["target"]["name"] == "invariant" {
                event["executable"].as_str().map(str::to_owned)
            } else {
                None
            }
        })
        .expect("CLI executable")
}

struct Mock(Child);
impl Drop for Mock {
    fn drop(&mut self) {
        self.0.kill().expect("stop test server");
        self.0.wait().expect("reap test server");
    }
}

fn start(mode: &str) -> (Mock, SocketAddr) {
    let mut mock = Mock(
        Command::new(env!("CARGO_BIN_EXE_invariant-mock"))
            .args(["--mode", mode, "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = mock.0.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let line = BufReader::new(stdout).lines().next().unwrap().unwrap();
        tx.send(line).unwrap();
    });
    let line = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("mock readiness");
    let addr: SocketAddr = line.strip_prefix("http://").unwrap().parse().unwrap();
    assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
    assert_ne!(addr.port(), 0);
    (mock, addr)
}

fn request(addr: SocketAddr, amount: Option<i64>) -> Value {
    let timeout = Duration::from_secs(5);
    let mut tcp = TcpStream::connect_timeout(&addr, timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    tcp.set_write_timeout(Some(timeout)).unwrap();
    let (route, body) = match amount {
        Some(n) => (
            "POST /invoices",
            json!({"amount_minor":n,"currency":"usd"}).to_string(),
        ),
        None => ("GET /invoices/demo", String::new()),
    };
    write!(tcp,"{route} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    let mut reply = String::new();
    tcp.read_to_string(&mut reply).unwrap();
    let (headers, body) = reply.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 200 "));
    serde_json::from_str(body).unwrap()
}

#[test]
fn real_binaries_distinguish_same_shape_same_status_regression() {
    let cli = cli_binary();
    let invoice = |amount: i64| json!({"id":"demo","amount_minor":amount,"currency":"usd"});
    for (mode, delta, exit, status) in [
        ("healthy", 0, 0, "passed"),
        ("regression", 1, 1, "assertion_failed"),
    ] {
        let (_mock, addr) = start(mode);
        for amount in [2000, 1000] {
            assert_eq!(request(addr, Some(amount)), invoice(amount));
            assert_eq!(request(addr, None), invoice(amount + delta));
        }
        let result = Command::new(&cli)
            .args([
                "run",
                "../../examples/invoice.contract.json",
                "--base-url",
                &format!("http://{addr}"),
                "--format",
                "json",
            ])
            .output()
            .unwrap();
        assert!(result.stderr.is_empty());
        assert_eq!(result.status.code(), Some(exit));
        let report: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(report["status"], status);
        assert_eq!(report["steps"][0]["status"], "passed");
        let retrieve = &report["steps"][1];
        assert_eq!(retrieve["status"], status);
        assert_eq!(retrieve["assertions"][0]["outcome"], "passed");
        let check = &retrieve["assertions"][1];
        assert_eq!(check["pointer"], "/amount_minor");
        assert_eq!(check["operator"], "json_equals_capture");
        assert_eq!(
            check["outcome"],
            if delta == 0 { "passed" } else { "failed" }
        );
        assert_eq!(retrieve["assertions"][2]["outcome"], "passed");
        assert!(!report.to_string().contains("usd"));

        // Default text format: same exit code, step summary, no values or bodies.
        let text = Command::new(&cli)
            .args([
                "run",
                "../../examples/invoice.contract.json",
                "--base-url",
                &format!("http://{addr}"),
            ])
            .output()
            .unwrap();
        assert!(text.stderr.is_empty());
        assert_eq!(text.status.code(), Some(exit));
        let text = String::from_utf8(text.stdout).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "create: passed");
        assert_eq!(lines[1], format!("retrieve: {status}"));
        assert!(lines.last().unwrap().starts_with(&format!("run: {status}")));
        if delta == 1 {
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
