//! Exercise the actual mock binary over loopback HTTP: readiness on port 0,
//! replacement POST, and healthy vs regression retrieval with the same status
//! and shape. The CLI end-to-end test is in crates/cli/tests/demo.rs, where
//! Cargo provides the CLI binary path without a nested build.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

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
fn real_mock_binary_serves_same_shape_same_status_regression() {
    let invoice = |amount: i64| json!({"id":"demo","amount_minor":amount,"currency":"usd"});
    for (mode, delta) in [("healthy", 0), ("regression", 1)] {
        let (_mock, addr) = start(mode);
        for amount in [2000, 1000] {
            assert_eq!(request(addr, Some(amount)), invoice(amount));
            assert_eq!(request(addr, None), invoice(amount + delta));
        }
    }
}
