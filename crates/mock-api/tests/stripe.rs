//! The Stripe-shaped modes of the real mock binary over loopback HTTP: the
//! imitated behaviors when healthy, and the one behavior each fault breaks.
//!
//! These tests pin the fixture, not Stripe. Nothing here was checked against
//! Stripe's API.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// A fake key in the shape the fixture accepts. It is not a Stripe key.
const KEY: &str = "sk_test_mock_briven_local_only";

struct Mock(Child);
impl Drop for Mock {
    fn drop(&mut self) {
        self.0.kill().expect("stop test server");
        self.0.wait().expect("reap test server");
    }
}

fn start(mode: &str) -> (Mock, SocketAddr) {
    let mut mock = Mock(
        Command::new(env!("CARGO_BIN_EXE_briven-mock"))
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
    (mock, addr)
}

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }

    fn header(&self, name: &str) -> Option<&str> {
        let found = self
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }

    /// The `error` object of a failed request, after checking the status.
    fn error(&self, status: u16) -> Value {
        assert_eq!(self.status, status, "{}", self.body);
        self.json()["error"].clone()
    }
}

/// One HTTP/1.1 exchange with explicit header lines.
fn raw(addr: SocketAddr, request_line: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let timeout = Duration::from_secs(5);
    let mut tcp = TcpStream::connect_timeout(&addr, timeout).unwrap();
    tcp.set_read_timeout(Some(timeout)).unwrap();
    tcp.set_write_timeout(Some(timeout)).unwrap();
    let mut request = format!("{request_line} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    tcp.write_all(request.as_bytes()).unwrap();
    let mut reply = String::new();
    tcp.read_to_string(&mut reply).unwrap();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines
        .next()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines.map(|line| {
        let (name, value) = line.split_once(':').unwrap();
        (name.to_owned(), value.trim().to_owned())
    });
    Reply {
        status,
        headers: headers.collect(),
        body: body.to_owned(),
    }
}

const FORM: (&str, &str) = ("Content-Type", "application/x-www-form-urlencoded");

fn bearer() -> String {
    format!("Bearer {KEY}")
}

fn get(addr: SocketAddr, target: &str) -> Reply {
    raw(
        addr,
        &format!("GET {target}"),
        &[("Authorization", &bearer())],
        "",
    )
}

fn post(addr: SocketAddr, target: &str, form: &str) -> Reply {
    raw(
        addr,
        &format!("POST {target}"),
        &[("Authorization", &bearer()), FORM],
        form,
    )
}

fn post_with_key(addr: SocketAddr, target: &str, key: &str, form: &str) -> Reply {
    let headers = [
        ("Authorization", bearer()),
        ("Idempotency-Key", key.to_owned()),
    ];
    let headers = [
        (headers[0].0, headers[0].1.as_str()),
        (headers[1].0, headers[1].1.as_str()),
        FORM,
    ];
    raw(addr, &format!("POST {target}"), &headers, form)
}

fn created(addr: SocketAddr, target: &str, form: &str) -> Value {
    let reply = post(addr, target, form);
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

fn fetched(addr: SocketAddr, target: &str) -> Value {
    let reply = get(addr, target);
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

fn id(value: &Value) -> &str {
    value["id"].as_str().expect("an id")
}

fn ids(list: &Value) -> Vec<String> {
    let data = list["data"].as_array().expect("a data array");
    data.iter().map(|item| id(item).to_owned()).collect()
}

/// A customer with one invoice item per amount, in order.
fn customer_with_items(addr: SocketAddr, amounts: &[i64]) -> (String, Vec<String>) {
    let customer = created(addr, "/v1/customers", "name=Fixture%20customer");
    let customer = id(&customer).to_owned();
    let items = amounts.iter().map(|amount| {
        let form = format!("customer={customer}&amount={amount}&currency=usd");
        id(&created(addr, "/v1/invoiceitems", &form)).to_owned()
    });
    (customer.clone(), items.collect())
}

#[test]
fn a_test_mode_bearer_key_is_required_and_never_echoed() {
    let (_mock, addr) = start("stripe");
    let refused = [
        vec![],
        vec![("Authorization", concat!("Bearer sk_", "live_PLANTEDvalue"))],
        vec![("Authorization", concat!("Bearer pk_", "test_PLANTEDvalue"))],
        vec![("Authorization", "Basic c2tfdGVzdF9QTEFOVEVE")],
        vec![("Authorization", concat!("sk_", "test_PLANTEDvalue"))],
        vec![("Authorization", concat!("bearer sk_", "test_PLANTEDvalue"))],
        vec![("X-Api-Key", concat!("sk_", "test_PLANTEDvalue"))],
    ];
    for headers in refused {
        for request_line in [
            "GET /v1/payment_intents/pi_x",
            "POST /v1/customers",
            "GET /nowhere",
        ] {
            let reply = raw(addr, request_line, &headers, "");
            let error = reply.error(401);
            assert_eq!(error["type"], "invalid_request_error");
            assert_eq!(error["message"], "Invalid API Key provided.");
            assert!(!reply.body.contains("PLANTED"), "{}", reply.body);
            assert!(reply
                .headers
                .iter()
                .all(|(_, value)| !value.contains("PLANTED")));
        }
    }
    for key in [
        concat!("sk_", "test_PLANTEDvalue"),
        concat!("rk_", "test_PLANTEDvalue"),
    ] {
        let authorization = format!("Bearer {key}");
        let reply = raw(
            addr,
            "POST /v1/customers",
            &[("Authorization", &authorization), FORM],
            "",
        );
        assert_eq!(reply.status, 200);
        assert!(!reply.body.contains("PLANTED"));
        // Errors after authorization do not repeat the key either.
        let reply = raw(
            addr,
            "GET /v1/nowhere",
            &[("Authorization", &authorization)],
            "",
        );
        assert_eq!(reply.status, 404);
        assert!(!reply.body.contains("PLANTED"));
    }
}

#[test]
fn payment_intents_are_created_from_form_bodies_and_retrieved_unchanged() {
    let (_mock, addr) = start("stripe");
    let form = "amount=2000&currency=USD&description=caf%C3%A9+%26+cr%C3%A8me";
    let intent = created(addr, "/v1/payment_intents", form);
    assert_eq!(intent["object"], "payment_intent");
    assert_eq!(intent["amount"], 2000);
    assert_eq!(intent["currency"], "usd");
    assert_eq!(intent["description"], "caf\u{e9} & cr\u{e8}me");
    assert_eq!(intent["livemode"], false);
    assert_eq!(intent["status"], "requires_payment_method");
    assert!(id(&intent).starts_with("pi_"));
    assert!(intent["created"].is_u64());
    assert_eq!(
        fetched(addr, &format!("/v1/payment_intents/{}", id(&intent))),
        intent
    );

    let second = created(addr, "/v1/payment_intents", "amount=1&currency=eur");
    assert_ne!(id(&second), id(&intent));
    assert_eq!(second["description"], Value::Null);

    for (form, code) in [
        ("currency=usd", "parameter_missing"),
        ("amount=2000", "parameter_missing"),
        ("amount=&currency=usd", "parameter_missing"),
        ("amount=abc&currency=usd", "parameter_invalid_integer"),
        ("amount=0&currency=usd", "parameter_invalid_integer"),
        ("amount=-5&currency=usd", "parameter_invalid_integer"),
        ("amount=1.5&currency=usd", "parameter_invalid_integer"),
        ("amount=2000&currency=dollars", "parameter_invalid"),
        ("amount=2000&currency=usd&surprise=1", "parameter_unknown"),
        ("amount=2000&currency=usd&note=%zz", "parameter_invalid"),
    ] {
        let error = post(addr, "/v1/payment_intents", form).error(400);
        assert_eq!(error["type"], "invalid_request_error", "{form}");
        assert_eq!(error["code"], code, "{form}");
    }
    // `metadata[...]` is accepted, as on every Stripe object.
    created(
        addr,
        "/v1/payment_intents",
        "amount=5&currency=usd&metadata%5Border%5D=7",
    );

    // Bodies are forms: JSON is refused, and so is a query string on a create.
    let json = json!({"amount": 2000, "currency": "usd"}).to_string();
    let headers = [
        ("Authorization", bearer()),
        ("Content-Type", "application/json".to_owned()),
    ];
    let headers = [
        (headers[0].0, headers[0].1.as_str()),
        (headers[1].0, headers[1].1.as_str()),
    ];
    let error = raw(addr, "POST /v1/payment_intents", &headers, &json).error(400);
    assert_eq!(error["code"], "content_type_invalid");
    let error = post(
        addr,
        "/v1/payment_intents?amount=2000",
        "amount=2000&currency=usd",
    )
    .error(400);
    assert_eq!(error["code"], "parameter_unknown");

    let error = get(addr, "/v1/payment_intents/pi_missing").error(404);
    assert_eq!(error["code"], "resource_missing");
    for request_line in [
        "GET /v1/payment_intents",
        "DELETE /v1/customers/cus_x",
        "GET /v1/charges",
        "GET /invoices/demo",
        "PUT /v1/customers",
    ] {
        let reply = raw(addr, request_line, &[("Authorization", &bearer())], "");
        assert_eq!(
            reply.error(404)["message"],
            "Unrecognized request URL.",
            "{request_line}"
        );
    }
}

#[test]
fn an_idempotency_key_replays_the_stored_response() {
    let (_mock, addr) = start("stripe");
    let form = "amount=1500&currency=usd";
    let first = post_with_key(addr, "/v1/payment_intents", "key-1", form);
    assert_eq!(first.status, 200);
    assert_eq!(first.header("idempotent-replayed"), None);
    for _ in 0..2 {
        let replay = post_with_key(addr, "/v1/payment_intents", "key-1", form);
        assert_eq!(replay.status, 200);
        assert_eq!(
            replay.json(),
            first.json(),
            "the stored response, including id and created"
        );
        assert_eq!(replay.header("idempotent-replayed"), Some("true"));
    }
    // The same key with other parameters is an error, not a second object.
    for other in [
        "amount=1501&currency=usd",
        "amount=1500&currency=eur",
        "amount=1500&currency=usd&description=x",
    ] {
        let error = post_with_key(addr, "/v1/payment_intents", "key-1", other).error(400);
        assert_eq!(error["type"], "idempotency_error", "{other}");
    }
    let error = post_with_key(addr, "/v1/customers", "key-1", form).error(400);
    assert_eq!(
        error["type"], "idempotency_error",
        "a key belongs to one request"
    );

    // Another key, or no key, creates another object.
    let other = post_with_key(addr, "/v1/payment_intents", "key-2", form).json();
    let unkeyed = created(addr, "/v1/payment_intents", form);
    let again = created(addr, "/v1/payment_intents", form);
    let first = first.json();
    let all = [id(&first), id(&other), id(&unkeyed), id(&again)];
    for (index, one) in all.iter().enumerate() {
        assert!(all[index + 1..].iter().all(|later| later != one), "{all:?}");
    }
    // A failed request is not stored: the key can be used once the request is fixed.
    let error = post_with_key(
        addr,
        "/v1/payment_intents",
        "key-3",
        "amount=0&currency=usd",
    )
    .error(400);
    assert_eq!(error["code"], "parameter_invalid_integer");
    assert_eq!(
        post_with_key(addr, "/v1/payment_intents", "key-3", form).status,
        200
    );
}

#[test]
fn lists_page_newest_first_with_limit_and_starting_after() {
    let (_mock, addr) = start("stripe");
    let (customer, items) = customer_with_items(addr, &[100, 200, 300, 400, 500]);
    let (other_customer, other_items) = customer_with_items(addr, &[900]);
    let newest_first: Vec<String> = items.iter().rev().cloned().collect();

    let target = format!("/v1/invoiceitems?customer={customer}");
    let whole = fetched(addr, &format!("{target}&limit=100"));
    assert_eq!(whole["object"], "list");
    assert_eq!(whole["url"], "/v1/invoiceitems");
    assert_eq!(whole["has_more"], false);
    assert_eq!(ids(&whole), newest_first);
    assert_eq!(whole["data"][0]["object"], "invoiceitem");
    assert_eq!(whole["data"][0]["amount"], 500);
    assert_eq!(whole["data"][0]["customer"], customer.as_str());

    // Three pages of at most two, each starting after the last item of the one before.
    let mut seen = Vec::new();
    let mut cursor = String::new();
    for (size, more) in [(2, true), (2, true), (1, false)] {
        let page = fetched(addr, &format!("{target}&limit=2{cursor}"));
        let page_ids = ids(&page);
        assert_eq!(page_ids.len(), size);
        assert_eq!(page["has_more"], more);
        cursor = format!("&starting_after={}", page_ids.last().unwrap());
        seen.extend(page_ids);
    }
    assert_eq!(seen, newest_first, "every item exactly once");

    // The default page size is ten; the filter is per customer.
    assert_eq!(ids(&fetched(addr, &target)), newest_first);
    let theirs = fetched(addr, &format!("/v1/invoiceitems?customer={other_customer}"));
    assert_eq!(ids(&theirs), other_items);
    assert_eq!(ids(&fetched(addr, "/v1/invoiceitems?limit=100")).len(), 6);
    let nobody = fetched(addr, "/v1/invoiceitems?customer=cus_nobody");
    assert_eq!(
        (ids(&nobody).len(), &nobody["has_more"]),
        (0, &json!(false))
    );

    for (query, status, code) in [
        ("limit=0", 400, "parameter_invalid_integer"),
        ("limit=101", 400, "parameter_invalid_integer"),
        ("limit=two", 400, "parameter_invalid_integer"),
        ("starting_after=ii_missing", 404, "resource_missing"),
        ("ending_before=ii_missing", 400, "parameter_unknown"),
        ("limit=2&limit=%zz", 400, "parameter_invalid"),
    ] {
        let error = get(addr, &format!("{target}&{query}")).error(status);
        assert_eq!(error["code"], code, "{query}");
    }
    // A cursor from another customer's list is not in this list.
    let foreign = format!("{target}&starting_after={}", other_items[0]);
    assert_eq!(get(addr, &foreign).error(404)["code"], "resource_missing");
}

#[test]
fn an_invoice_totals_the_pending_items_it_includes() {
    let (_mock, addr) = start("stripe");
    let (customer, items) = customer_with_items(addr, &[1000, 2500, 499]);
    let form =
        format!("customer={customer}&pending_invoice_items_behavior=include&auto_advance=false");
    let invoice = created(addr, "/v1/invoices", &form);
    assert_eq!(invoice["object"], "invoice");
    assert_eq!(invoice["status"], "draft");
    assert_eq!(invoice["currency"], "usd");
    assert_eq!(invoice["customer"], customer.as_str());
    assert_eq!(invoice["livemode"], false);
    assert_eq!(invoice["auto_advance"], false);
    for total in ["subtotal", "total", "amount_due", "amount_remaining"] {
        assert_eq!(invoice[total], 3999, "{total}");
    }
    assert_eq!(invoice["amount_paid"], 0);
    assert!(id(&invoice).starts_with("in_"));
    assert_eq!(invoice["lines"]["data"].as_array().unwrap().len(), 3);
    assert_eq!(
        fetched(addr, &format!("/v1/invoices/{}", id(&invoice))),
        invoice
    );

    let lines = fetched(
        addr,
        &format!("/v1/invoices/{}/lines?limit=100", id(&invoice)),
    );
    assert_eq!(lines["object"], "list");
    assert_eq!(lines["has_more"], false);
    assert_eq!(lines["url"], format!("/v1/invoices/{}/lines", id(&invoice)));
    let data = lines["data"].as_array().unwrap();
    let amounts: i64 = data
        .iter()
        .map(|line| line["amount"].as_i64().unwrap())
        .sum();
    assert_eq!(amounts, 3999);
    let mut sources: Vec<&str> = data
        .iter()
        .map(|line| line["invoice_item"].as_str().unwrap())
        .collect();
    sources.sort_unstable();
    let mut expected: Vec<&str> = items.iter().map(String::as_str).collect();
    expected.sort_unstable();
    assert_eq!(sources, expected);
    for line in data {
        assert_eq!(line["object"], "line_item");
        assert!(id(line).starts_with("il_"));
        assert_eq!(line["invoice"], id(&invoice));
    }
    // Lines page like every other list.
    let first = fetched(
        addr,
        &format!("/v1/invoices/{}/lines?limit=2", id(&invoice)),
    );
    assert_eq!((ids(&first).len(), &first["has_more"]), (2, &json!(true)));

    // The items now belong to that invoice: a second invoice includes nothing.
    let empty = created(addr, "/v1/invoices", &form);
    assert_eq!(
        (&empty["total"], &empty["subtotal"]),
        (&json!(0), &json!(0))
    );
    let (excluded, _) = customer_with_items(addr, &[700]);
    for behavior in ["", "&pending_invoice_items_behavior=exclude"] {
        let invoice = created(
            addr,
            "/v1/invoices",
            &format!("customer={excluded}{behavior}"),
        );
        assert_eq!(invoice["total"], 0, "{behavior:?}");
    }

    for (form, status, code) in [
        ("auto_advance=false".to_owned(), 400, "parameter_missing"),
        ("customer=cus_missing".to_owned(), 404, "resource_missing"),
        (
            format!("customer={customer}&pending_invoice_items_behavior=sometimes"),
            400,
            "parameter_invalid",
        ),
        (
            format!("customer={customer}&auto_advance=maybe"),
            400,
            "parameter_invalid",
        ),
        (
            format!("customer={customer}&collection=send"),
            400,
            "parameter_unknown",
        ),
    ] {
        assert_eq!(
            post(addr, "/v1/invoices", &form).error(status)["code"],
            code,
            "{form}"
        );
    }
    assert_eq!(
        get(addr, "/v1/invoices/in_missing").error(404)["code"],
        "resource_missing"
    );
    assert_eq!(
        get(addr, "/v1/invoices/in_missing/lines").error(404)["code"],
        "resource_missing"
    );
    let error = post(
        addr,
        "/v1/invoiceitems",
        "customer=cus_missing&amount=1&currency=usd",
    )
    .error(404);
    assert_eq!(error["code"], "resource_missing");
}

/// What one instance does for each imitated behavior.
#[derive(Debug, PartialEq)]
struct Behavior {
    retrieved_amount_matches: bool,
    replay_returns_first: bool,
    pages_are_disjoint: bool,
    pages_are_complete: bool,
    invoice_total_matches_lines: bool,
}

fn observe(addr: SocketAddr) -> Behavior {
    let intent = created(addr, "/v1/payment_intents", "amount=2000&currency=usd");
    assert_eq!(
        intent["amount"], 2000,
        "a create response is correct in every mode"
    );
    let retrieved = fetched(addr, &format!("/v1/payment_intents/{}", id(&intent)));
    assert_eq!(retrieved["id"], intent["id"]);

    let form = "amount=1500&currency=usd";
    let first = post_with_key(addr, "/v1/payment_intents", "replay-key", form);
    let replay = post_with_key(addr, "/v1/payment_intents", "replay-key", form);
    assert_eq!(
        (first.status, replay.status),
        (200, 200),
        "same status in every mode"
    );
    assert_eq!(
        replay.json()["amount"],
        1500,
        "same shape and amount in every mode"
    );

    let (customer, _) = customer_with_items(addr, &[1000, 2500, 499]);
    let target = format!("/v1/invoiceitems?customer={customer}&limit=2");
    let page_one = fetched(addr, &target);
    let last = ids(&page_one).pop().unwrap();
    let page_two = fetched(addr, &format!("{target}&starting_after={last}"));
    let mut all = ids(&page_one);
    all.extend(ids(&page_two));
    let total = all.len();
    all.sort_unstable();
    all.dedup();

    let form = format!("customer={customer}&pending_invoice_items_behavior=include");
    let invoice = created(addr, "/v1/invoices", &form);
    assert_eq!(
        invoice["subtotal"], 3999,
        "the subtotal is correct in every mode"
    );
    let again = fetched(addr, &format!("/v1/invoices/{}", id(&invoice)));
    assert_eq!(again, invoice, "create and retrieve agree in every mode");
    assert_eq!(invoice["amount_due"], invoice["total"]);

    Behavior {
        retrieved_amount_matches: retrieved["amount"] == intent["amount"],
        replay_returns_first: replay.json()["id"] == first.json()["id"],
        pages_are_disjoint: all.len() == total,
        pages_are_complete: all.len() == 3,
        invoice_total_matches_lines: invoice["total"] == invoice["subtotal"],
    }
}

#[test]
fn each_fault_breaks_exactly_one_behavior() {
    let healthy = || Behavior {
        retrieved_amount_matches: true,
        replay_returns_first: true,
        pages_are_disjoint: true,
        pages_are_complete: true,
        invoice_total_matches_lines: true,
    };
    let cases = [
        ("stripe", healthy()),
        (
            "stripe-amount-drift",
            Behavior {
                retrieved_amount_matches: false,
                ..healthy()
            },
        ),
        (
            "stripe-replay-duplicates",
            Behavior {
                replay_returns_first: false,
                ..healthy()
            },
        ),
        (
            "stripe-page-overlap",
            Behavior {
                pages_are_disjoint: false,
                ..healthy()
            },
        ),
        (
            "stripe-page-gap",
            Behavior {
                pages_are_complete: false,
                ..healthy()
            },
        ),
        (
            "stripe-invoice-total-drift",
            Behavior {
                invoice_total_matches_lines: false,
                ..healthy()
            },
        ),
    ];
    for (mode, expected) in cases {
        let (_mock, addr) = start(mode);
        assert_eq!(observe(addr), expected, "{mode}");
    }
}

#[test]
fn the_faults_are_off_by_one_and_keep_status_and_shape() {
    let (_mock, addr) = start("stripe-amount-drift");
    let intent = created(addr, "/v1/payment_intents", "amount=2000&currency=usd");
    let retrieved = fetched(addr, &format!("/v1/payment_intents/{}", id(&intent)));
    assert_eq!(retrieved["amount"], 2001);
    let mut same_shape = retrieved.clone();
    same_shape["amount"] = json!(2000);
    assert_eq!(same_shape, intent);

    let (_mock, addr) = start("stripe-replay-duplicates");
    let first = post_with_key(addr, "/v1/payment_intents", "k", "amount=1&currency=usd");
    let replay = post_with_key(addr, "/v1/payment_intents", "k", "amount=1&currency=usd");
    assert_ne!(replay.json()["id"], first.json()["id"]);
    assert_eq!(replay.header("idempotent-replayed"), None);

    let (_mock, addr) = start("stripe-page-overlap");
    let (customer, items) = customer_with_items(addr, &[1, 2, 3]);
    let target = format!("/v1/invoiceitems?customer={customer}&limit=2");
    let page_two = fetched(addr, &format!("{target}&starting_after={}", items[1]));
    assert_eq!(
        ids(&page_two),
        [items[1].clone(), items[0].clone()],
        "the cursor item is repeated"
    );
    assert_eq!(page_two["has_more"], false);
    // A single page is unaffected.
    assert_eq!(
        ids(&fetched(
            addr,
            &format!("/v1/invoiceitems?customer={customer}&limit=100")
        ))
        .len(),
        3
    );

    let (_mock, addr) = start("stripe-page-gap");
    let (customer, items) = customer_with_items(addr, &[1, 2, 3]);
    let target = format!("/v1/invoiceitems?customer={customer}&limit=2");
    // Newest first: the page after the newest item should be the other two.
    let after_newest = fetched(addr, &format!("{target}&starting_after={}", items[2]));
    assert_eq!(
        ids(&after_newest),
        [items[0].clone()],
        "the item after the cursor is skipped"
    );
    assert_eq!(after_newest["has_more"], false);
    // Past the end of the list the page is empty, not an error.
    let after_middle = fetched(addr, &format!("{target}&starting_after={}", items[1]));
    assert!(ids(&after_middle).is_empty());
    assert_eq!(after_middle["object"], "list");
    assert_eq!(after_middle["has_more"], false);
    let after_oldest = fetched(addr, &format!("{target}&starting_after={}", items[0]));
    assert!(ids(&after_oldest).is_empty());
    // A single page is unaffected.
    assert_eq!(
        ids(&fetched(
            addr,
            &format!("/v1/invoiceitems?customer={customer}&limit=100")
        ))
        .len(),
        3
    );

    let (_mock, addr) = start("stripe-invoice-total-drift");
    let (customer, _) = customer_with_items(addr, &[1000, 2500, 499]);
    let form = format!("customer={customer}&pending_invoice_items_behavior=include");
    let invoice = created(addr, "/v1/invoices", &form);
    assert_eq!(invoice["subtotal"], 3999);
    for total in ["total", "amount_due", "amount_remaining"] {
        assert_eq!(invoice[total], 4000, "{total}");
    }
    assert_eq!(invoice["lines"]["data"].as_array().unwrap().len(), 3);
}

#[test]
fn the_two_fixtures_do_not_share_routes() {
    let (_mock, addr) = start("healthy");
    for request_line in [
        "POST /v1/customers",
        "GET /v1/invoiceitems",
        "GET /v1/payment_intents/pi_x",
    ] {
        let reply = raw(
            addr,
            request_line,
            &[("Authorization", &bearer()), FORM],
            "",
        );
        assert_eq!(reply.status, 404, "{request_line}");
    }
    let (_mock, addr) = start("stripe");
    for request_line in ["POST /invoices", "GET /invoices/demo", "POST /payments"] {
        let reply = raw(
            addr,
            request_line,
            &[("Authorization", &bearer()), FORM],
            "",
        );
        assert_eq!(reply.status, 404, "{request_line}");
    }
}

/// 512 objects of a kind and 512 stored idempotency keys, as the module says,
/// and no more of either.
#[test]
fn state_is_bounded() {
    let (_mock, addr) = start("stripe");
    for n in 0..512 {
        let key = format!("key-{n}");
        assert_eq!(post_with_key(addr, "/v1/customers", &key, "").status, 200);
    }
    let error = post(addr, "/v1/customers", "").error(400);
    assert_eq!(error["code"], "resource_limit");
    // The last key that fit is still replayed.
    let last = post_with_key(addr, "/v1/customers", "key-511", "");
    assert_eq!(last.status, 200);
    assert_eq!(last.header("idempotent-replayed"), Some("true"));
    // Other kinds have their own bound. The next key is not kept, so the same
    // request with it makes a second object.
    let form = "amount=1&currency=usd";
    let first = post_with_key(addr, "/v1/payment_intents", "key-512", form);
    let second = post_with_key(addr, "/v1/payment_intents", "key-512", form);
    assert_eq!((first.status, second.status), (200, 200));
    assert_eq!(second.header("idempotent-replayed"), None);
    assert_ne!(first.json()["id"], second.json()["id"]);
}

/// A key in the shape the fixture accepts, unlike anything the fixture says
/// itself. It is written in pieces so that this file holds nothing a secret
/// scanner reports.
const PLANTED_KEY: &str = concat!("sk_", "test_", "PLANTEDq7Xw8Zk9JyM4Tn6Rp2Hs");

/// Fails if `text` holds the key, or any six characters of it in a row that
/// reach past its public prefix. Letter case is ignored.
fn assert_key_absent(text: &str, context: &str) {
    let folded = text.to_ascii_lowercase();
    let key = PLANTED_KEY.to_ascii_lowercase();
    let past_prefix = "sk_test_".len() - 5;
    for start in past_prefix..=key.len() - 6 {
        let part = &key[start..start + 6];
        assert!(!folded.contains(part), "{context}: holds part of the key");
    }
}

/// Every route, with the key as the bearer token and also in the fixture's
/// own environment, where the demo scripts leave a key the operator has set:
/// what comes back and what the process prints must not hold the key, whole,
/// in part or shortened.
#[test]
fn no_response_and_no_log_line_holds_any_part_of_the_key() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_briven-mock"))
        .args(["--mode", "stripe", "--port", "0"])
        .env("STRIPE_TEST_KEY", PLANTED_KEY)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let mock = Mock(child);
    let (tx, rx) = std::sync::mpsc::channel();
    // The first line is the origin; everything after it is collected.
    let printed = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        tx.send(first).unwrap();
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        rest
    });
    let logged = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text).unwrap();
        text
    });
    let line = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("mock readiness");
    let origin = line.trim_end().strip_prefix("http://").unwrap();
    let addr: SocketAddr = origin.parse().unwrap();

    let authorization = format!("Bearer {PLANTED_KEY}");
    let mut exchanges = 0;
    let mut send = |request_line: &str, extra: &[(&str, &str)], body: &str, status: u16| {
        let mut headers = vec![("Authorization", authorization.as_str())];
        headers.extend_from_slice(extra);
        let reply = raw(addr, request_line, &headers, body);
        assert_eq!(reply.status, status, "{request_line}: {}", reply.body);
        assert_key_absent(&format!("{:?}", reply.headers), request_line);
        assert_key_absent(&reply.body, request_line);
        exchanges += 1;
        reply
    };
    let customer = send("POST /v1/customers", &[FORM], "name=Fixture", 200).json();
    let customer = id(&customer).to_owned();
    let replayed = [FORM, ("Idempotency-Key", "key-a")];
    let form = "amount=2000&currency=usd&description=note";
    let intent = send("POST /v1/payment_intents", &replayed, form, 200).json();
    send("POST /v1/payment_intents", &replayed, form, 200);
    send(
        "POST /v1/payment_intents",
        &replayed,
        "amount=1&currency=usd",
        400,
    );
    let target = format!("GET /v1/payment_intents/{}", id(&intent));
    send(&target, &[], "", 200);
    let mut items = Vec::new();
    for amount in [1000, 2500, 499] {
        let form = format!("customer={customer}&amount={amount}&currency=usd");
        let item = send("POST /v1/invoiceitems", &[FORM], &form, 200).json();
        items.push(id(&item).to_owned());
    }
    let list = format!("GET /v1/invoiceitems?customer={customer}&limit=2");
    let page = send(&list, &[], "", 200).json();
    let last = ids(&page).pop().unwrap();
    send(&format!("{list}&starting_after={last}"), &[], "", 200);
    let form =
        format!("customer={customer}&pending_invoice_items_behavior=include&auto_advance=false");
    let invoice = send("POST /v1/invoices", &[FORM], &form, 200).json();
    let invoice = id(&invoice).to_owned();
    send(&format!("GET /v1/invoices/{invoice}"), &[], "", 200);
    send(
        &format!("GET /v1/invoices/{invoice}/lines?limit=100"),
        &[],
        "",
        200,
    );
    // Requests that fail after the key was accepted.
    send(
        "POST /v1/payment_intents",
        &[FORM],
        "amount=abc&currency=usd",
        400,
    );
    send("GET /v1/payment_intents/pi_missing", &[], "", 404);
    send("GET /v1/nowhere", &[], "", 404);
    assert_eq!(exchanges, 16);
    // The key where a key does not belong is refused, and not repeated.
    for headers in [
        vec![("Authorization", PLANTED_KEY)],
        vec![("X-Api-Key", PLANTED_KEY)],
        vec![("Authorization", "Bearer"), ("Cookie", PLANTED_KEY)],
    ] {
        let reply = raw(addr, "GET /v1/customers", &headers, "");
        assert_eq!(reply.status, 401);
        assert_key_absent(&format!("{:?} {}", reply.headers, reply.body), "refused");
    }

    drop(mock);
    let (printed, logged) = (printed.join().unwrap(), logged.join().unwrap());
    assert_eq!(
        printed, "",
        "the fixture prints its origin and nothing else"
    );
    assert_eq!(logged, "", "the fixture logs nothing");
    // The check itself sees a key that is shown shortened or in another case.
    for shown in [
        format!("key ending in {}", &PLANTED_KEY[PLANTED_KEY.len() - 6..]),
        format!("key {}...", &PLANTED_KEY[..14]),
        PLANTED_KEY.to_ascii_uppercase(),
    ] {
        let caught = std::panic::catch_unwind(|| assert_key_absent(&shown, "self-test"));
        assert!(caught.is_err(), "{shown}");
    }
    assert_key_absent("a key that starts with sk_test_ is a test key", "prefix");
}
