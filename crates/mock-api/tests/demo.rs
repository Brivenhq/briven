//! Exercise the actual mock binary over loopback HTTP: readiness on port 0,
//! replacement POST, healthy vs regression retrieval with the same status and
//! shape, and idempotent vs duplicating payment replay. The CLI end-to-end
//! test is in crates/cli/tests/demo.rs, where Cargo provides the CLI binary
//! path without a nested build.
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

/// One HTTP/1.1 exchange. Returns the status code and the body text.
fn exchange(addr: SocketAddr, route: &str, body: &str) -> (u16, String) {
    let timeout = Duration::from_secs(5);
    let mut tcp = TcpStream::connect_timeout(&addr, timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    tcp.set_write_timeout(Some(timeout)).unwrap();
    write!(tcp,"{route} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
    let mut reply = String::new();
    tcp.read_to_string(&mut reply).unwrap();
    let (headers, body) = reply.split_once("\r\n\r\n").unwrap();
    let status = headers.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

fn ok(addr: SocketAddr, route: &str, body: &str) -> Value {
    let (status, body) = exchange(addr, route, body);
    assert_eq!(status, 200);
    serde_json::from_str(&body).unwrap()
}

fn request(addr: SocketAddr, amount: Option<i64>) -> Value {
    match amount {
        Some(n) => ok(
            addr,
            "POST /invoices",
            &json!({"amount_minor":n,"currency":"usd"}).to_string(),
        ),
        None => ok(addr, "GET /invoices/demo", ""),
    }
}

fn pay(addr: SocketAddr, key: &str, amount: i64) -> (u16, String) {
    let body = json!({"idempotency_key":key,"amount_minor":amount,"currency":"usd"});
    exchange(addr, "POST /payments", &body.to_string())
}

fn payment(id: &str, amount: i64) -> Value {
    json!({"id":id,"amount_minor":amount,"currency":"usd"})
}

#[test]
fn real_mock_binary_serves_same_shape_same_status_regression() {
    let invoice = |amount: i64| json!({"id":"demo","amount_minor":amount,"currency":"usd"});
    for (mode, delta) in [("healthy", 0), ("regression", 1), ("duplicate-replay", 0)] {
        let (_mock, addr) = start(mode);
        for amount in [2000, 1000] {
            assert_eq!(request(addr, Some(amount)), invoice(amount));
            assert_eq!(request(addr, None), invoice(amount + delta));
        }
    }
}

#[test]
fn real_mock_binary_replays_or_duplicates_payments_by_mode() {
    let parse = |(status, body): (u16, String)| -> Value {
        assert_eq!(status, 200);
        serde_json::from_str(&body).unwrap()
    };
    for mode in ["healthy", "regression"] {
        let (_mock, addr) = start(mode);
        assert_eq!(parse(pay(addr, "k1", 1000)), payment("pay_1", 1000));
        // A replay with the same key and payload returns the original payment.
        assert_eq!(parse(pay(addr, "k1", 1000)), payment("pay_1", 1000));
        // The same key with a different payload is rejected, not applied.
        assert_eq!(pay(addr, "k1", 2000).0, 409);
        assert_eq!(parse(pay(addr, "k2", 1000)), payment("pay_2", 1000));
        assert_eq!(parse(pay(addr, "k2", 1000)), payment("pay_2", 1000));
        // Unknown fields and missing keys are bad requests.
        let extra = json!({"idempotency_key":"k3","amount_minor":1,"currency":"usd","x":1});
        assert_eq!(exchange(addr, "POST /payments", &extra.to_string()).0, 400);
        let missing = json!({"amount_minor":1,"currency":"usd"});
        assert_eq!(
            exchange(addr, "POST /payments", &missing.to_string()).0,
            400
        );
    }
    // The regression: same status, same shape, but every replay is a new payment.
    let (_mock, addr) = start("duplicate-replay");
    assert_eq!(parse(pay(addr, "k1", 1000)), payment("pay_1", 1000));
    assert_eq!(parse(pay(addr, "k1", 1000)), payment("pay_2", 1000));
    assert_eq!(parse(pay(addr, "k1", 1000)), payment("pay_3", 1000));
}
