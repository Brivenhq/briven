//! The GitHub-shaped modes of the real mock binary over loopback HTTP: the
//! imitated behaviors when healthy, and the one behavior each fault breaks.
//!
//! These tests pin the fixture, not GitHub. Nothing here was checked against
//! GitHub's API.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// A fake token in the shape the fixture accepts. It is not a GitHub token.
const TOKEN: &str = "github_pat_mock_briven_local_only";
const AGENT: (&str, &str) = ("User-Agent", "briven-mock-test");
const JSON: (&str, &str) = ("Content-Type", "application/json");
/// The fixture's only repository.
const REPO: &str = "/repos/briven-mock/briven-contract-test";

const NOT_IMPLEMENTED: &str = "The fixture does not implement this parameter or field.";
const NOT_JSON: &str = "Problems parsing JSON";
const FULL: &str = "The fixture holds no more objects; restart it.";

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

    /// Checks a failed request: its status, the fixed message, and that the
    /// rest of the error object is what every error of the fixture has.
    /// Returns the `errors` array, which only a validation error carries.
    fn error(&self, status: u16, message: &str) -> Value {
        assert_eq!(self.status, status, "{}", self.body);
        let mut error = self.json();
        assert_eq!(error["message"], message, "{}", self.body);
        assert_eq!(error["documentation_url"], "https://docs.github.com/rest");
        assert_eq!(error["status"], status.to_string());
        let fields = error.as_object_mut().unwrap();
        let errors = fields.remove("errors").unwrap_or(Value::Null);
        assert_eq!(fields.len(), 3, "{}", self.body);
        errors
    }

    /// Checks a 422 for one field: the resource, the code and the field.
    fn invalid(&self, resource: &str, code: &str, field: &str) {
        let errors = self.error(422, "Validation Failed");
        let expected = json!([{"resource": resource, "code": code, "field": field}]);
        assert_eq!(errors, expected, "{}", self.body);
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

fn bearer() -> String {
    format!("Bearer {TOKEN}")
}

fn get(addr: SocketAddr, target: &str) -> Reply {
    let headers = [("Authorization", bearer()), (AGENT.0, AGENT.1.to_owned())];
    let headers = headers
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    raw(addr, &format!("GET {target}"), &headers, "")
}

/// A POST whose body is exactly `body`.
fn post_text(addr: SocketAddr, target: &str, body: &str) -> Reply {
    let authorization = bearer();
    let headers = [("Authorization", authorization.as_str()), AGENT, JSON];
    raw(addr, &format!("POST {target}"), &headers, body)
}

fn post(addr: SocketAddr, target: &str, body: &Value) -> Reply {
    post_text(addr, target, &body.to_string())
}

/// A POST that must create something: 201 and the created object.
fn created(addr: SocketAddr, target: &str, body: &Value) -> Value {
    let reply = post(addr, target, body);
    assert_eq!(reply.status, 201, "{}", reply.body);
    reply.json()
}

/// A request that must succeed with 200.
fn fetched(addr: SocketAddr, target: &str) -> Value {
    let reply = get(addr, target);
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

fn issue(addr: SocketAddr, body: &Value) -> Value {
    created(addr, &format!("{REPO}/issues"), body)
}

/// Adds labels to an issue: 200 and the labels the issue then has.
fn labeled(addr: SocketAddr, number: u64, names: &[&str]) -> Value {
    let target = format!("{REPO}/issues/{number}/labels");
    let reply = post(addr, &target, &json!({"labels": names}));
    assert_eq!(reply.status, 200, "{}", reply.body);
    reply.json()
}

fn comment(addr: SocketAddr, number: u64, body: &str) -> Value {
    let target = format!("{REPO}/issues/{number}/comments");
    created(addr, &target, &json!({"body": body}))
}

fn items(list: &Value) -> &Vec<Value> {
    list.as_array().expect("a bare JSON array")
}

/// The `number` of every issue of a list, in list order.
fn numbers(list: &Value) -> Vec<u64> {
    let numbers = items(list).iter().map(|issue| issue["number"].as_u64());
    numbers.map(|number| number.expect("a number")).collect()
}

/// The `name` of every label of a list, in list order.
fn names(list: &Value) -> Vec<&str> {
    let names = items(list).iter().map(|label| label["name"].as_str());
    names.map(|name| name.expect("a name")).collect()
}

fn keys(value: &Value) -> Vec<&str> {
    let object = value.as_object().expect("an object");
    object.keys().map(String::as_str).collect()
}

#[test]
fn a_user_agent_and_a_github_shaped_bearer_token_are_required_and_never_echoed() {
    let (_mock, addr) = start("github");
    let authorization = bearer();
    // Without a User-Agent the answer is text, whatever else the request holds.
    let without_agent = [
        vec![],
        vec![("Authorization", authorization.as_str())],
        vec![
            ("Authorization", authorization.as_str()),
            ("User-Agent", ""),
        ],
        vec![("Authorization", concat!("Bearer gh", "p_PLANTEDvalue"))],
    ];
    for headers in without_agent {
        for request_line in ["GET /user", "GET /nowhere"] {
            let reply = raw(addr, request_line, &headers, "");
            assert_eq!(reply.status, 403, "{request_line}");
            let kind = reply.header("content-type").unwrap();
            assert!(kind.starts_with("text/plain"), "{kind}");
            assert_eq!(
                reply.body,
                "Request forbidden by administrative rules. \
                 Please make sure your request has a User-Agent header.\n"
            );
        }
    }

    let refused = [
        vec![AGENT],
        vec![AGENT, ("Authorization", "Bearer ")],
        vec![
            AGENT,
            ("Authorization", concat!("Bearer sk_", "test_PLANTEDvalue")),
        ],
        vec![
            AGENT,
            ("Authorization", concat!("Bearer gl", "pat-PLANTEDvalue")),
        ],
        vec![
            AGENT,
            ("Authorization", concat!("Bearer GH", "P_PLANTEDvalue")),
        ],
        vec![
            AGENT,
            ("Authorization", concat!("Bearer xgh", "p_PLANTEDvalue")),
        ],
        vec![
            AGENT,
            ("Authorization", concat!("bearer gh", "p_PLANTEDvalue")),
        ],
        // GitHub also takes these two forms. The fixture takes only the one
        // that Briven sends.
        vec![
            AGENT,
            ("Authorization", concat!("token gh", "p_PLANTEDvalue")),
        ],
        vec![AGENT, ("Authorization", "Basic eDpnaHBfUExBTlRFRHZhbHVl")],
        vec![AGENT, ("Authorization", concat!("gh", "p_PLANTEDvalue"))],
        vec![AGENT, ("X-GitHub-Token", concat!("gh", "p_PLANTEDvalue"))],
    ];
    for headers in refused {
        for (request_line, body) in [
            ("GET /user", ""),
            ("POST /repos/briven-mock/briven-contract-test/issues", "{}"),
            ("GET /nowhere", ""),
        ] {
            let reply = raw(addr, request_line, &headers, body);
            assert_eq!(reply.error(401, "Bad credentials"), Value::Null);
            assert!(!reply.body.contains("PLANTED"), "{}", reply.body);
            assert!(reply
                .headers
                .iter()
                .all(|(_, value)| !value.contains("PLANTED")));
        }
    }

    for prefix in ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
        let authorization = format!("Bearer {prefix}PLANTEDvalue");
        let headers = [AGENT, ("Authorization", authorization.as_str())];
        let reply = raw(addr, "GET /user", &headers, "");
        assert_eq!(reply.status, 200, "{prefix}: {}", reply.body);
        assert!(!reply.body.contains("PLANTED"));
        // Errors after authorization do not repeat the token either.
        let reply = raw(addr, "GET /nowhere", &headers, "");
        assert_eq!(reply.error(404, "Not Found"), Value::Null);
        assert!(!reply.body.contains("PLANTED"));
    }
}

#[test]
fn only_the_api_version_the_fixture_answers_for_is_accepted() {
    let (_mock, addr) = start("github");
    let authorization = bearer();
    let with_version = |version: &'static str| {
        let headers = [
            AGENT,
            ("Authorization", authorization.as_str()),
            ("X-GitHub-Api-Version", version),
        ];
        raw(addr, "GET /user", &headers, "")
    };
    assert_eq!(with_version("2022-11-28").status, 200);
    // The header is optional.
    assert_eq!(get(addr, "/user").status, 200);
    for other in ["2021-01-01", "2022-11-29", "2022-11-28x", "latest", "x"] {
        let reply = with_version(other);
        let message = "The fixture answers for one API version only.";
        assert_eq!(reply.error(400, message), Value::Null, "{other}");
    }
    // The credential is checked first.
    let headers = [AGENT, ("X-GitHub-Api-Version", "2021-01-01")];
    let reply = raw(addr, "GET /user", &headers, "");
    assert_eq!(reply.status, 401);
}

#[test]
fn one_user_owns_one_repository_and_every_other_path_is_not_found() {
    let (_mock, addr) = start("github");
    let user = fetched(addr, "/user");
    assert_eq!(user["login"], "briven-mock");
    assert_eq!(user["type"], "User");
    assert!(user["id"].is_u64());
    assert_eq!(user["url"], "https://api.github.com/users/briven-mock");

    // Owner and repository names are compared without regard to letter case.
    let first = created(
        addr,
        "/repos/Briven-Mock/BRIVEN-contract-test/issues",
        &json!({"title": "Found under another letter case"}),
    );
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1")), first);

    let issue = format!("{REPO}/issues/1");
    let not_found = [
        "/".to_owned(),
        "/user/".to_owned(),
        "/user/repos".to_owned(),
        "/users/briven-mock".to_owned(),
        "/repos".to_owned(),
        "/repos/briven-mock".to_owned(),
        REPO.to_owned(),
        format!("{REPO}/"),
        format!("{REPO}/pulls"),
        format!("{REPO}/labels"),
        format!("{REPO}/issues/"),
        format!("{issue}/"),
        format!("{issue}/reactions"),
        format!("{issue}/labels/briven-contract-check"),
        format!("{REPO}/issues/comments/1"),
        "/repos/someone-else/briven-contract-test/issues".to_owned(),
        "/repos/briven-mock/another-repository/issues".to_owned(),
        "/repos/briven-mock/briven-contract-test-2/issues/1".to_owned(),
        "/repos/briven-mock2/briven-contract-test/issues/1".to_owned(),
    ];
    for target in &not_found {
        let reply = get(addr, target);
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{target}");
    }
    // A route that exists for GET only, and routes that do not exist, with a
    // body that a route would accept.
    for target in [
        "/user".to_owned(),
        issue.clone(),
        format!("{REPO}/pulls"),
        "/repos/someone-else/briven-contract-test/issues".to_owned(),
        "/nowhere".to_owned(),
    ] {
        let reply = post(addr, &target, &json!({"title": "Nowhere"}));
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{target}");
        // The body of such a request is not read at all.
        let reply = post_text(addr, &target, "{");
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{target}");
    }
    // The fixture changes and deletes nothing.
    let authorization = bearer();
    let headers = [AGENT, ("Authorization", authorization.as_str()), JSON];
    for method in ["PATCH", "PUT", "DELETE", "HEAD", "OPTIONS"] {
        for (target, body) in [
            (issue.as_str(), ""),
            (issue.as_str(), "{\"state\":\"closed\"}"),
        ] {
            let reply = raw(addr, &format!("{method} {target}"), &headers, body);
            assert_eq!(reply.status, 404, "{method} {target}");
        }
    }
    assert_eq!(
        fetched(addr, &issue),
        first,
        "the issue is as it was created"
    );
    assert_eq!(numbers(&fetched(addr, &format!("{REPO}/issues"))), [1]);
}

#[test]
fn issues_are_created_from_json_bodies_and_retrieved_unchanged() {
    let (_mock, addr) = start("github");
    let title = "Fixture issue: \u{fc}n\u{ef}code \u{2713}";
    let body = "First line.\nSecond line with \"quotes\" and a \\ backslash.";
    let first = issue(addr, &json!({"title": title, "body": body}));
    assert_eq!(first["number"], 1);
    assert_eq!(first["title"], title);
    assert_eq!(first["body"], body);
    assert_eq!(first["state"], "open");
    assert_eq!(first["comments"], 0);
    assert_eq!(first["labels"], json!([]));
    assert_eq!(first["user"]["login"], "briven-mock");
    assert!(first["id"].is_u64());
    assert!(first["node_id"].as_str().is_some_and(|id| !id.is_empty()));
    let api = "https://api.github.com/repos/briven-mock/briven-contract-test";
    assert_eq!(first["url"], format!("{api}/issues/1"));
    assert_eq!(first["repository_url"], api);
    assert_eq!(
        first["html_url"],
        "https://github.com/briven-mock/briven-contract-test/issues/1"
    );
    // Retrieval returns the document that creation returned.
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1")), first);

    // The next issue has the next number and its own IDs. A body is optional.
    let second = issue(addr, &json!({"title": "Second"}));
    assert_eq!(second["number"], 2);
    assert_eq!(second["body"], Value::Null);
    assert_ne!(second["id"], first["id"]);
    assert_ne!(second["node_id"], first["node_id"]);
    assert_eq!(keys(&second), keys(&first));
    let third = issue(
        addr,
        &json!({"title": "Third", "body": null, "labels": null}),
    );
    assert_eq!(third["number"], 3);
    assert_eq!(third["body"], Value::Null);
    assert_eq!(third["labels"], json!([]));
    // The longest title the fixture takes.
    let longest = "t".repeat(256);
    assert_eq!(issue(addr, &json!({"title": longest}))["number"], 4);

    let target = format!("{REPO}/issues");
    let invalid = [
        (json!({}), "missing_field", "title"),
        (json!({"title": null}), "missing_field", "title"),
        (json!({"body": "No title"}), "missing_field", "title"),
        (json!({"title": ""}), "invalid", "title"),
        (json!({"title": 7}), "invalid", "title"),
        (json!({"title": ["a"]}), "invalid", "title"),
        (json!({"title": "t".repeat(257)}), "invalid", "title"),
        (json!({"title": "t", "body": 7}), "invalid", "body"),
        (json!({"title": "t", "body": ["text"]}), "invalid", "body"),
        (json!({"title": "t", "labels": "bug"}), "invalid", "labels"),
        (json!({"title": "t", "labels": [7]}), "invalid", "labels"),
        (json!({"title": "t", "labels": [""]}), "invalid", "labels"),
        (
            json!({"title": "t", "labels": ["l".repeat(51)]}),
            "invalid",
            "labels",
        ),
    ];
    for (body, code, field) in invalid {
        post(addr, &target, &body).invalid("Issue", code, field);
    }
    // Fields that GitHub has and the fixture does not imitate are refused,
    // not ignored.
    for body in [
        json!({"title": "t", "assignees": ["briven-mock"]}),
        json!({"title": "t", "milestone": 1}),
        json!({"title": "t", "state": "closed"}),
        json!({"title": "t", "Title": "t"}),
    ] {
        let reply = post(addr, &target, &body);
        assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null, "{body}");
    }
    for body in ["[]", "\"title\"", "7", "null", "[{\"title\":\"t\"}]"] {
        let reply = post_text(addr, &target, body);
        assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null, "{body}");
    }
    for body in ["", "{", "title=t", "{\"title\":\"t\"} x", "{'title':'t'}"] {
        let reply = post_text(addr, &target, body);
        assert_eq!(reply.error(400, NOT_JSON), Value::Null, "{body}");
    }
    // A query on a route that takes none.
    let reply = post(
        addr,
        &format!("{target}?per_page=1"),
        &json!({"title": "t"}),
    );
    assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null);
    let reply = get(addr, &format!("{REPO}/issues/1?per_page=1"));
    assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null);
    // No refused request made an issue or a label.
    let all = fetched(addr, &format!("{target}?per_page=100"));
    assert_eq!(numbers(&all), [4, 3, 2, 1]);
    assert_eq!(all[3], first);

    for number in [
        "0",
        "5",
        "99",
        "abc",
        "-1",
        "1.0",
        "+1",
        "01",
        "%31",
        "18446744073709551616",
    ] {
        let reply = get(addr, &format!("{REPO}/issues/{number}"));
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{number}");
    }
}

#[test]
fn adding_a_label_twice_leaves_it_on_the_issue_once() {
    let (_mock, addr) = start("github");
    issue(addr, &json!({"title": "Labels"}));
    let first = labeled(addr, 1, &["briven-contract-check"]);
    assert_eq!(names(&first), ["briven-contract-check"]);
    let label = &first[0];
    assert!(label["id"].is_u64());
    assert_eq!(label["color"], "ededed");
    assert_eq!(label["default"], false);
    assert_eq!(label["description"], Value::Null);
    assert_eq!(
        label["url"],
        "https://api.github.com/repos/briven-mock/briven-contract-test/labels/briven-contract-check"
    );
    // Again, in another letter case, and twice in one request: the same answer.
    assert_eq!(labeled(addr, 1, &["briven-contract-check"]), first);
    assert_eq!(labeled(addr, 1, &["Briven-Contract-CHECK"]), first);
    let repeated = ["briven-contract-check", "briven-contract-check"];
    assert_eq!(labeled(addr, 1, &repeated), first);
    assert_eq!(labeled(addr, 1, &[]), first);

    // Another label is added after the first.
    let two = labeled(addr, 1, &["second label"]);
    assert_eq!(names(&two), ["briven-contract-check", "second label"]);
    assert_eq!(two[0], first[0]);
    assert_ne!(two[1]["id"], two[0]["id"]);
    assert!(two[1]["url"]
        .as_str()
        .unwrap()
        .ends_with("/labels/second%20label"));
    // The issue's own list and the issue itself agree.
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1/labels")), two);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["labels"], two);
    let paged = fetched(addr, &format!("{REPO}/issues/1/labels?per_page=1&page=2"));
    assert_eq!(names(&paged), ["second label"]);

    // Naming a label on an issue created it in the repository.
    let target = format!("{REPO}/labels");
    for name in ["briven-contract-check", "SECOND LABEL"] {
        post(addr, &target, &json!({"name": name})).invalid("Label", "already_exists", "name");
    }

    let target = format!("{REPO}/issues/1/labels");
    let invalid = [
        (json!({}), "missing_field"),
        (json!({"labels": null}), "missing_field"),
        (json!({"labels": "bug"}), "invalid"),
        (json!({"labels": {"name": "bug"}}), "invalid"),
        (json!({"labels": [{"name": "bug"}]}), "invalid"),
        (json!({"labels": ["ok", 7]}), "invalid"),
        (json!({"labels": [""]}), "invalid"),
        (json!({"labels": ["l".repeat(51)]}), "invalid"),
    ];
    for (body, code) in invalid {
        post(addr, &target, &body).invalid("Label", code, "labels");
    }
    let reply = post(addr, &target, &json!({"labels": ["ok"], "color": "ededed"}));
    assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null);
    for number in ["2", "0", "abc"] {
        let target = format!("{REPO}/issues/{number}/labels");
        let reply = post(addr, &target, &json!({"labels": ["ok"]}));
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{number}");
        assert_eq!(get(addr, &target).status, 404, "{number}");
    }
    // Nothing above changed the issue, and a refused list added no label.
    assert_eq!(fetched(addr, &target), two);
    created(addr, &format!("{REPO}/labels"), &json!({"name": "ok"}));
}

#[test]
fn a_repository_label_is_created_once_per_name() {
    let (_mock, addr) = start("github");
    let target = format!("{REPO}/labels");
    let label = created(
        addr,
        &target,
        &json!({"name": "run-1", "color": "A1B2C3", "description": "One run"}),
    );
    assert_eq!(label["name"], "run-1");
    assert_eq!(label["color"], "a1b2c3");
    assert_eq!(label["description"], "One run");
    assert_eq!(label["default"], false);
    assert!(label["id"].is_u64());
    let plain = created(addr, &target, &json!({"name": "plain"}));
    assert_eq!(plain["color"], "ededed");
    assert_eq!(plain["description"], Value::Null);
    assert_eq!(keys(&plain), keys(&label));
    // The longest name and description the fixture takes.
    let longest = json!({"name": "n".repeat(50), "description": "d".repeat(100)});
    created(addr, &target, &longest);

    let invalid = [
        (json!({}), "missing_field", "name"),
        (json!({"color": "ededed"}), "missing_field", "name"),
        (json!({"name": ""}), "invalid", "name"),
        (json!({"name": 7}), "invalid", "name"),
        (json!({"name": "n".repeat(51)}), "invalid", "name"),
        (json!({"name": "new", "color": "red"}), "invalid", "color"),
        (
            json!({"name": "new", "color": "#a1b2c3"}),
            "invalid",
            "color",
        ),
        (json!({"name": "new", "color": "a1b2c"}), "invalid", "color"),
        (
            json!({"name": "new", "color": "a1b2c3d"}),
            "invalid",
            "color",
        ),
        (
            json!({"name": "new", "color": "g1b2c3"}),
            "invalid",
            "color",
        ),
        (json!({"name": "new", "color": 7}), "invalid", "color"),
        (
            json!({"name": "new", "description": 7}),
            "invalid",
            "description",
        ),
        (
            json!({"name": "new", "description": "d".repeat(101)}),
            "invalid",
            "description",
        ),
        (json!({"name": "run-1"}), "already_exists", "name"),
        (json!({"name": "RUN-1"}), "already_exists", "name"),
    ];
    for (body, code, field) in invalid {
        post(addr, &target, &body).invalid("Label", code, field);
    }
    let reply = post(addr, &target, &json!({"name": "new", "default": true}));
    assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null);
    // No refused request made the label `new`.
    created(addr, &target, &json!({"name": "new"}));

    // A new issue takes labels that exist, in the name they were created
    // with, and creates the ones that do not.
    let labels = json!(["RUN-1", "made-on-the-fly", "run-1"]);
    let labels = issue(addr, &json!({"title": "Labeled", "labels": labels}))["labels"].clone();
    assert_eq!(names(&labels), ["run-1", "made-on-the-fly"]);
    assert_eq!(labels[0], label);
    assert_eq!(labels[1]["color"], "ededed");
}

#[test]
fn comments_are_listed_oldest_first_and_counted_on_the_issue() {
    let (_mock, addr) = start("github");
    issue(addr, &json!({"title": "With comments"}));
    issue(addr, &json!({"title": "Without comments"}));
    let made: Vec<Value> = ["Comment A", "Comment B\nsecond line", "Comment C \u{2713}"]
        .iter()
        .map(|body| comment(addr, 1, body))
        .collect();
    assert_eq!(made[0]["body"], "Comment A");
    assert_eq!(made[1]["body"], "Comment B\nsecond line");
    assert_eq!(made[2]["body"], "Comment C \u{2713}");
    for comment in &made {
        let id = comment["id"].as_u64().expect("an id");
        assert_eq!(comment["user"]["login"], "briven-mock");
        assert_eq!(
            comment["issue_url"],
            "https://api.github.com/repos/briven-mock/briven-contract-test/issues/1"
        );
        let anchor = format!("/issues/1#issuecomment-{id}");
        assert!(comment["html_url"].as_str().unwrap().ends_with(&anchor));
        assert_eq!(keys(comment), keys(&made[0]));
    }
    assert!(made[0]["id"].as_u64() < made[1]["id"].as_u64());
    assert!(made[1]["id"].as_u64() < made[2]["id"].as_u64());

    let target = format!("{REPO}/issues/1/comments");
    let list = fetched(addr, &target);
    assert_eq!(items(&list), &made, "in the order they were written");
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["comments"], 3);
    // The other issue has none.
    assert_eq!(fetched(addr, &format!("{REPO}/issues/2"))["comments"], 0);
    let none = fetched(addr, &format!("{REPO}/issues/2/comments"));
    assert_eq!(none, json!([]));
    // A list of issues shows the same counts.
    let issues = fetched(addr, &format!("{REPO}/issues"));
    assert_eq!(numbers(&issues), [2, 1]);
    assert_eq!(issues[0]["comments"], 0);
    assert_eq!(issues[1]["comments"], 3);
    // Pages of two.
    let page = |number: u32| fetched(addr, &format!("{target}?per_page=2&page={number}"));
    assert_eq!(items(&page(1)), &made[..2]);
    assert_eq!(items(&page(2)), &made[2..]);
    assert_eq!(page(3), json!([]));

    let invalid = [
        (json!({}), "missing_field"),
        (json!({"body": null}), "missing_field"),
        (json!({"body": ""}), "invalid"),
        (json!({"body": 7}), "invalid"),
        (json!({"body": ["text"]}), "invalid"),
    ];
    for (body, code) in invalid {
        post(addr, &target, &body).invalid("IssueComment", code, "body");
    }
    let reply = post(addr, &target, &json!({"body": "text", "title": "t"}));
    assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null);
    for number in ["3", "0", "abc"] {
        let target = format!("{REPO}/issues/{number}/comments");
        let reply = post(addr, &target, &json!({"body": "text"}));
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{number}");
        assert_eq!(get(addr, &target).status, 404, "{number}");
    }
    // No refused request wrote a comment.
    assert_eq!(items(&fetched(addr, &target)), &made);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["comments"], 3);
}

#[test]
fn issue_lists_filter_by_label_and_page_newest_first() {
    let (_mock, addr) = start("github");
    for labels in [
        json!(["x"]),
        json!([]),
        json!(["x", "y"]),
        json!(["y"]),
        json!(["x"]),
    ] {
        issue(addr, &json!({"title": "Listed", "labels": labels}));
    }
    let list = |query: &str| numbers(&fetched(addr, &format!("{REPO}/issues{query}")));
    assert_eq!(list(""), [5, 4, 3, 2, 1]);
    assert_eq!(list("?state=open"), [5, 4, 3, 2, 1]);
    assert_eq!(list("?state=all"), [5, 4, 3, 2, 1]);
    // Every issue of the fixture is open.
    assert_eq!(list("?state=closed"), [0_u64; 0]);
    assert_eq!(list("?labels=x&state=all&per_page=100"), [5, 3, 1]);
    assert_eq!(list("?labels=X"), [5, 3, 1]);
    assert_eq!(list("?labels=y"), [4, 3]);
    assert_eq!(list("?labels=x,y"), [3]);
    assert_eq!(list("?labels=y%2Cx"), [3]);
    assert_eq!(list("?labels=missing"), [0_u64; 0]);
    assert_eq!(list("?labels=x,missing"), [0_u64; 0]);
    assert_eq!(list("?labels="), [5, 4, 3, 2, 1]);
    assert_eq!(list("?direction=asc"), [1, 2, 3, 4, 5]);
    assert_eq!(list("?sort=created&direction=desc"), [5, 4, 3, 2, 1]);
    // Pages, with and without a filter.
    assert_eq!(list("?labels=x&per_page=2"), [5, 3]);
    assert_eq!(list("?labels=x&per_page=2&page=1"), [5, 3]);
    assert_eq!(list("?labels=x&per_page=2&page=2"), [1]);
    assert_eq!(list("?labels=x&per_page=2&page=3"), [0_u64; 0]);
    assert_eq!(list("?per_page=1&page=5"), [1]);
    assert_eq!(list("?per_page=100&page=2"), [0_u64; 0]);
    assert_eq!(list("?page=4294967295"), [0_u64; 0]);
    // A listed issue is the document that retrieval returns.
    let all = fetched(addr, &format!("{REPO}/issues"));
    assert_eq!(all[2], fetched(addr, &format!("{REPO}/issues/3")));
    assert_eq!(names(&all[2]["labels"]), ["x", "y"]);

    for query in [
        "?per_page=0",
        "?per_page=101",
        "?per_page=abc",
        "?per_page=-1",
        "?per_page=%2B2",
        "?per_page=02",
        "?per_page=",
        "?page=0",
        "?page=01",
        "?page=abc",
        "?page=18446744073709551616",
        "?per_page=2&per_page=3",
        "?state=merged",
        "?state=OPEN",
        "?sort=updated",
        "?sort=comments",
        "?direction=up",
        "?since=2026-01-01T00:00:00Z",
        "?milestone=1",
        "?assignee=briven-mock",
        "?unknown=1",
        "?labels=%zz",
        "?labels=%ff",
    ] {
        let reply = get(addr, &format!("{REPO}/issues{query}"));
        assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null, "{query}");
    }
}

/// What a contract of the pack would observe of an instance.
#[derive(Debug, PartialEq)]
struct Behavior {
    retrieved_title_matches: bool,
    relabeling_keeps_one: bool,
    comment_count_matches_list: bool,
    pages_are_disjoint: bool,
    pages_are_complete: bool,
}

fn observe(addr: SocketAddr) -> Behavior {
    let made = issue(addr, &json!({"title": "Observed", "body": "An issue."}));
    let number = made["number"].as_u64().unwrap();
    let retrieved = fetched(addr, &format!("{REPO}/issues/{number}"));
    let retrieved_title_matches = retrieved["title"] == made["title"];

    labeled(addr, number, &["observed"]);
    let again = labeled(addr, number, &["observed"]);
    let listed = fetched(addr, &format!("{REPO}/issues/{number}/labels"));
    let shown = fetched(addr, &format!("{REPO}/issues/{number}"))["labels"].clone();
    let relabeling_keeps_one =
        [&again, &listed, &shown].map(|labels| items(labels).len()) == [1, 1, 1];

    for body in ["a", "b", "c"] {
        comment(addr, number, body);
    }
    let comments = fetched(addr, &format!("{REPO}/issues/{number}/comments"));
    let counted = fetched(addr, &format!("{REPO}/issues/{number}"))["comments"].as_u64();
    let comment_count_matches_list = counted == u64::try_from(items(&comments).len()).ok();

    let mut wanted = Vec::new();
    for _ in 0..5 {
        let paged = issue(addr, &json!({"title": "Paged", "labels": ["paged"]}));
        wanted.push(paged["number"].as_u64().unwrap());
    }
    let mut seen = Vec::new();
    for page in 1..=10 {
        let target = format!("{REPO}/issues?labels=paged&state=all&per_page=2&page={page}");
        let numbers = numbers(&fetched(addr, &target));
        if numbers.is_empty() {
            break;
        }
        seen.extend(numbers);
    }
    let mut distinct = seen.clone();
    distinct.sort_unstable();
    distinct.dedup();
    Behavior {
        retrieved_title_matches,
        relabeling_keeps_one,
        comment_count_matches_list,
        pages_are_disjoint: distinct.len() == seen.len(),
        pages_are_complete: distinct == wanted,
    }
}

#[test]
fn each_fault_breaks_exactly_one_behavior() {
    let healthy = || Behavior {
        retrieved_title_matches: true,
        relabeling_keeps_one: true,
        comment_count_matches_list: true,
        pages_are_disjoint: true,
        pages_are_complete: true,
    };
    let cases = [
        ("github", healthy()),
        (
            "github-title-drift",
            Behavior {
                retrieved_title_matches: false,
                ..healthy()
            },
        ),
        (
            "github-label-duplicates",
            Behavior {
                relabeling_keeps_one: false,
                ..healthy()
            },
        ),
        (
            "github-comment-count-drift",
            Behavior {
                comment_count_matches_list: false,
                ..healthy()
            },
        ),
        (
            "github-page-gap",
            Behavior {
                pages_are_complete: false,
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
fn the_faults_keep_status_and_shape() {
    // One character is missing from a retrieved title, and nothing else differs.
    let (_mock, addr) = start("github-title-drift");
    let made = issue(addr, &json!({"title": "Drifting title", "body": "b"}));
    let retrieved = fetched(addr, &format!("{REPO}/issues/1"));
    assert_eq!(retrieved["title"], "Drifting titl");
    let mut same_shape = retrieved.clone();
    same_shape["title"] = json!("Drifting title");
    assert_eq!(same_shape, made);
    // A list shows the title as it was written.
    let list = fetched(addr, &format!("{REPO}/issues"));
    assert_eq!(list[0], made);
    // A title of several bytes per character loses one character, not one byte.
    issue(addr, &json!({"title": "caf\u{e9}"}));
    assert_eq!(fetched(addr, &format!("{REPO}/issues/2"))["title"], "caf");

    // The second request for a label answers 200 with one more entry, which
    // is the same label.
    let (_mock, addr) = start("github-label-duplicates");
    issue(addr, &json!({"title": "Relabeled"}));
    let first = labeled(addr, 1, &["again"]);
    assert_eq!(items(&first).len(), 1);
    let second = labeled(addr, 1, &["again"]);
    assert_eq!(items(&second), &[first[0].clone(), first[0].clone()]);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1/labels")), second);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["labels"], second);
    // A label the issue does not have yet is added once, as when healthy.
    let third = labeled(addr, 1, &["another"]);
    assert_eq!(names(&third), ["again", "again", "another"]);
    // The repository still has each label once.
    post(addr, &format!("{REPO}/labels"), &json!({"name": "again"})).invalid(
        "Label",
        "already_exists",
        "name",
    );

    // The count on the issue is one less than the comments that are listed.
    let (_mock, addr) = start("github-comment-count-drift");
    let made = issue(addr, &json!({"title": "Counted"}));
    assert_eq!(made["comments"], 0, "no comment: nothing to lose");
    for (written, shown) in [(1, 0), (2, 1), (3, 2)] {
        comment(addr, 1, "text");
        let retrieved = fetched(addr, &format!("{REPO}/issues/1"));
        assert_eq!(retrieved["comments"], shown);
        let list = fetched(addr, &format!("{REPO}/issues/1/comments"));
        assert_eq!(items(&list).len(), written);
        let mut same_shape = retrieved.clone();
        same_shape["comments"] = json!(0);
        assert_eq!(same_shape, made);
    }

    // The item that should open the second page is on no page.
    let (_mock, addr) = start("github-page-gap");
    for _ in 0..5 {
        issue(addr, &json!({"title": "Paged", "labels": ["paged"]}));
    }
    let list = |query: &str| {
        let target = format!("{REPO}/issues?labels=paged&state=all{query}");
        numbers(&fetched(addr, &target))
    };
    assert_eq!(list("&per_page=100"), [5, 4, 3, 2, 1], "one page is whole");
    assert_eq!(list("&per_page=2"), [5, 4]);
    assert_eq!(list("&per_page=2&page=1"), [5, 4]);
    assert_eq!(list("&per_page=2&page=2"), [2, 1], "3 is skipped");
    // Past the end of the list the page is empty, not an error.
    assert_eq!(list("&per_page=2&page=3"), [0_u64; 0]);
    assert_eq!(list("&per_page=2&page=4"), [0_u64; 0]);
    // With three items in pages of two, the last one is lost.
    assert_eq!(list("&per_page=3&page=2"), [1]);
    assert_eq!(list("&per_page=4&page=2"), [0_u64; 0]);
}

#[test]
fn the_fixtures_do_not_share_routes() {
    let stripe_key = "Bearer sk_test_mock_briven_local_only";
    let form = ("Content-Type", "application/x-www-form-urlencoded");
    let github = [("Authorization", bearer()), (AGENT.0, AGENT.1.to_owned())];
    let github = github
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));

    // The GitHub-shaped fixture has no route of the other two.
    let (_mock, addr) = start("github");
    for (request_line, body) in [
        ("POST /v1/customers", "{}"),
        ("GET /v1/invoiceitems", ""),
        ("GET /v1/payment_intents/pi_x", ""),
        ("POST /invoices", "{}"),
        ("GET /invoices/demo", ""),
        ("POST /payments", "{}"),
    ] {
        let reply = raw(addr, request_line, &github, body);
        assert_eq!(reply.error(404, "Not Found"), Value::Null, "{request_line}");
    }
    // It does not take a Stripe-shaped key either.
    let headers = [AGENT, ("Authorization", stripe_key)];
    assert_eq!(raw(addr, "GET /user", &headers, "").status, 401);

    // The other two have no route of the GitHub-shaped fixture.
    let (_mock, addr) = start("stripe");
    let headers = [AGENT, ("Authorization", stripe_key), form];
    for request_line in [
        "GET /user",
        "GET /repos/briven-mock/briven-contract-test/issues",
        "POST /repos/briven-mock/briven-contract-test/issues",
    ] {
        let reply = raw(addr, request_line, &headers, "");
        assert_eq!(reply.status, 404, "{request_line}");
    }
    // A GitHub-shaped token is not a key for the Stripe-shaped fixture.
    assert_eq!(raw(addr, "POST /v1/customers", &github, "").status, 401);

    let (_mock, addr) = start("healthy");
    for (request_line, body) in [
        ("GET /user", ""),
        ("GET /repos/briven-mock/briven-contract-test/issues", ""),
        (
            "POST /repos/briven-mock/briven-contract-test/issues",
            "{\"title\":\"t\"}",
        ),
    ] {
        let mut headers = github.to_vec();
        headers.push(JSON);
        let reply = raw(addr, request_line, &headers, body);
        assert_eq!(reply.status, 404, "{request_line}");
    }
}

/// 512 issues, labels and comments, as the module says, and no more of any.
#[test]
fn state_is_bounded() {
    let (_mock, addr) = start("github");
    let issues = format!("{REPO}/issues");
    let labels = format!("{REPO}/labels");
    let comments = format!("{REPO}/issues/1/comments");

    for _ in 0..512 {
        assert_eq!(post(addr, &issues, &json!({"title": "t"})).status, 201);
    }
    let reply = post(addr, &issues, &json!({"title": "t"}));
    assert_eq!(reply.error(422, FULL), Value::Null);
    // An issue that is refused creates no label either: the name it gave is
    // still free.
    let with_label = json!({"title": "t", "labels": ["from-refused-issue"]});
    let reply = post(addr, &issues, &with_label);
    assert_eq!(reply.error(422, FULL), Value::Null);
    let free = post(addr, &labels, &json!({"name": "from-refused-issue"}));
    assert_eq!(free.status, 201, "{}", free.body);
    // A full list is still read in pages of at most 100.
    let page = |number: u32| {
        let target = format!("{issues}?per_page=100&page={number}");
        numbers(&fetched(addr, &target))
    };
    assert_eq!(page(1).len(), 100);
    assert_eq!(page(1)[0], 512);
    assert_eq!(page(6), (1..=12).rev().collect::<Vec<u64>>());
    assert_eq!(page(7), [0_u64; 0]);
    assert_eq!(numbers(&fetched(addr, &issues)).len(), 30);

    // Other kinds have their own bound: with the label above, 511 exist.
    for n in 0..510 {
        let name = format!("label-{n}");
        assert_eq!(post(addr, &labels, &json!({"name": name})).status, 201);
    }
    // One label fits. A request that needs two creates neither: the issue
    // has no label, and the name that would have fit is still free.
    let target = format!("{REPO}/issues/1/labels");
    let reply = post(addr, &target, &json!({"labels": ["fits", "does-not"]}));
    assert_eq!(reply.error(422, FULL), Value::Null);
    assert_eq!(fetched(addr, &target), json!([]));
    let free = post(addr, &labels, &json!({"name": "fits"}));
    assert_eq!(free.status, 201, "{}", free.body);
    assert_eq!(
        names(&labeled(addr, 1, &["fits", "label-0"])),
        ["fits", "label-0"]
    );
    let reply = post(addr, &labels, &json!({"name": "one-too-many"}));
    assert_eq!(reply.error(422, FULL), Value::Null);
    let reply = post(addr, &target, &json!({"labels": ["one-too-many"]}));
    assert_eq!(reply.error(422, FULL), Value::Null);
    // Labels that exist can still be put on an issue.
    assert_eq!(items(&labeled(addr, 1, &["label-1", "FITS"])).len(), 3);

    for _ in 0..512 {
        assert_eq!(post(addr, &comments, &json!({"body": "c"})).status, 201);
    }
    let reply = post(addr, &comments, &json!({"body": "c"}));
    assert_eq!(reply.error(422, FULL), Value::Null);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["comments"], 512);
    let other = format!("{REPO}/issues/2/comments");
    let reply = post(addr, &other, &json!({"body": "c"}));
    assert_eq!(reply.error(422, FULL), Value::Null);
}

/// The fault that repeats a label on an issue stops at the same bound.
#[test]
fn the_label_duplicates_fault_is_bounded_too() {
    let (_mock, addr) = start("github-label-duplicates");
    issue(addr, &json!({"title": "t"}));
    let all: Vec<String> = (0..512).map(|n| format!("l{n}")).collect();
    let target = format!("{REPO}/issues/1/labels");
    for _ in 0..3 {
        let reply = post(addr, &target, &json!({"labels": all}));
        assert_eq!(reply.status, 200, "{}", reply.body);
    }
    let shown = fetched(addr, &format!("{REPO}/issues/1"));
    assert_eq!(items(&shown["labels"]).len(), 512);
    // Below the bound the fault does repeat a label.
    issue(addr, &json!({"title": "t"}));
    labeled(addr, 2, &["l0"]);
    assert_eq!(names(&labeled(addr, 2, &["l0"])), ["l0", "l0"]);
}

/// The longest request body is 64 KiB, which bounds the size of every object.
/// The longer body is longer by one byte, so the server has read all of it
/// when it refuses, and the answer is not lost to a reset connection.
#[test]
fn a_request_body_is_at_most_64_kib() {
    let (_mock, addr) = start("github");
    issue(addr, &json!({"title": "t"}));
    let target = format!("{REPO}/issues/1/comments");
    let envelope = json!({"body": ""}).to_string().len();
    let fits = json!({"body": "c".repeat(65536 - envelope)}).to_string();
    assert_eq!(fits.len(), 65536);
    assert_eq!(post_text(addr, &target, &fits).status, 201);
    let too_long = json!({"body": "c".repeat(65537 - envelope)}).to_string();
    assert_eq!(too_long.len(), 65537);
    let reply = post_text(addr, &target, &too_long);
    assert_eq!(reply.status, 413, "{}", reply.body);
    // The server library answers this one, in text and without the body.
    assert!(reply
        .header("content-type")
        .unwrap()
        .starts_with("text/plain"));
    assert!(reply.body.len() < 100, "{}", reply.body.len());
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["comments"], 1);
}

/// Every route, not only the lists, refuses a query it does not implement,
/// and a refused request writes nothing.
#[test]
fn every_route_refuses_a_parameter_it_does_not_implement() {
    let (_mock, addr) = start("github");
    issue(addr, &json!({"title": "t"}));
    let authorization = bearer();
    let headers = [("Authorization", authorization.as_str()), AGENT, JSON];
    for (line, body) in [
        ("GET /user?x=1".to_owned(), String::new()),
        (format!("GET {REPO}/issues/1?x=1"), String::new()),
        (format!("GET {REPO}/issues/1/labels?x=1"), String::new()),
        (format!("GET {REPO}/issues/1/comments?x=1"), String::new()),
        (
            format!("POST {REPO}/issues?x=1"),
            json!({"title": "q"}).to_string(),
        ),
        (
            format!("POST {REPO}/labels?x=1"),
            json!({"name": "q"}).to_string(),
        ),
        (
            format!("POST {REPO}/issues/1/labels?x=1"),
            json!({"labels": ["q"]}).to_string(),
        ),
        (
            format!("POST {REPO}/issues/1/comments?x=1"),
            json!({"body": "q"}).to_string(),
        ),
    ] {
        let reply = raw(addr, &line, &headers, &body);
        assert_eq!(reply.error(422, NOT_IMPLEMENTED), Value::Null, "{line}");
    }
    assert_eq!(numbers(&fetched(addr, &format!("{REPO}/issues"))), [1]);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1"))["comments"], 0);
    assert_eq!(fetched(addr, &format!("{REPO}/issues/1/labels")), json!([]));
    // The label that two of the refused requests named is still free.
    let free = post(addr, &format!("{REPO}/labels"), &json!({"name": "q"}));
    assert_eq!(free.status, 201, "{}", free.body);
}

/// An issue counts its own comments, whichever issue was commented on.
#[test]
fn a_comment_count_is_of_the_issues_own_comments() {
    let (_mock, addr) = start("github");
    for title in ["first", "second", "third"] {
        issue(addr, &json!({"title": title}));
    }
    comment(addr, 2, "on the second issue");
    let count = |number: u32| fetched(addr, &format!("{REPO}/issues/{number}"))["comments"].clone();
    assert_eq!(
        [count(1), count(2), count(3)],
        [json!(0), json!(1), json!(0)]
    );
    let listed = fetched(addr, &format!("{REPO}/issues"));
    let counts: Vec<&Value> = items(&listed).iter().map(|i| &i["comments"]).collect();
    assert_eq!(counts, [&json!(0), &json!(1), &json!(0)]);
}

/// The page gap is in every list the fixture pages, not only in the issues.
#[test]
fn the_page_gap_is_in_every_list() {
    let (_mock, addr) = start("github-page-gap");
    issue(addr, &json!({"title": "t"}));
    labeled(addr, 1, &["a", "b", "c"]);
    for body in ["first", "second", "third"] {
        comment(addr, 1, body);
    }
    let page = |list: &str, field: &str, number: u32| {
        let target = format!("{REPO}/issues/1/{list}?per_page=1&page={number}");
        let page = fetched(addr, &target);
        let shown = items(&page).iter().map(|item| item[field].clone());
        shown.collect::<Vec<Value>>()
    };
    assert_eq!(page("labels", "name", 1), [json!("a")]);
    assert_eq!(page("labels", "name", 2), [json!("c")], "b is on no page");
    assert!(page("labels", "name", 3).is_empty());
    assert_eq!(page("comments", "body", 1), [json!("first")]);
    assert_eq!(page("comments", "body", 2), [json!("third")]);
    assert!(page("comments", "body", 3).is_empty());
    // One page that holds everything has no gap.
    let whole = fetched(addr, &format!("{REPO}/issues/1/labels?per_page=100"));
    assert_eq!(names(&whole), ["a", "b", "c"]);
}

/// A token in the shape the fixture accepts, unlike anything the fixture says
/// itself. It is written in pieces so that this file holds nothing a secret
/// scanner reports.
const PLANTED_TOKEN: &str = concat!("github", "_pat_", "PLANTEDq7Xw8Zk9JyM4Tn6Rp2Hs");

/// Fails if `text` holds the token, or any six characters of it in a row that
/// reach past its public prefix. Letter case is ignored.
fn assert_token_absent(text: &str, context: &str) {
    let folded = text.to_ascii_lowercase();
    let token = PLANTED_TOKEN.to_ascii_lowercase();
    let past_prefix = "github_pat_".len() - 5;
    for start in past_prefix..=token.len() - 6 {
        let part = &token[start..start + 6];
        assert!(!folded.contains(part), "{context}: holds part of the token");
    }
}

/// Every route, with the token as the bearer token and also in the fixture's
/// own environment, where a shell that ran the pack leaves it: what comes back
/// and what the process prints must not hold the token, whole, in part or
/// shortened.
#[test]
fn no_response_and_no_log_line_holds_any_part_of_the_token() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_briven-mock"))
        .args(["--mode", "github", "--port", "0"])
        .env("GITHUB_TOKEN", PLANTED_TOKEN)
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

    let authorization = format!("Bearer {PLANTED_TOKEN}");
    let mut exchanges = 0;
    let mut send = |request_line: &str, body: &str, status: u16| {
        let headers = [
            ("Authorization", authorization.as_str()),
            AGENT,
            JSON,
            ("X-GitHub-Api-Version", "2022-11-28"),
        ];
        let reply = raw(addr, request_line, &headers, body);
        assert_eq!(reply.status, status, "{request_line}: {}", reply.body);
        assert_token_absent(&format!("{:?}", reply.headers), request_line);
        assert_token_absent(&reply.body, request_line);
        exchanges += 1;
        reply
    };
    send("GET /user", "", 200);
    let issues = format!("{REPO}/issues");
    send(&format!("POST {issues}"), "{\"title\":\"Issue\"}", 201);
    send(
        &format!("POST {issues}"),
        "{\"title\":\"Labeled\",\"labels\":[\"run\"]}",
        201,
    );
    send(&format!("GET {issues}/1"), "", 200);
    send(
        &format!("POST {REPO}/labels"),
        "{\"name\":\"made\",\"color\":\"ededed\"}",
        201,
    );
    send(
        &format!("POST {issues}/1/labels"),
        "{\"labels\":[\"made\"]}",
        200,
    );
    send(&format!("GET {issues}/1/labels?per_page=100"), "", 200);
    send(
        &format!("POST {issues}/1/comments"),
        "{\"body\":\"Comment\"}",
        201,
    );
    send(&format!("GET {issues}/1/comments?per_page=100"), "", 200);
    send(
        &format!("GET {issues}?labels=run&state=all&per_page=2&page=2"),
        "",
        200,
    );
    // Requests that fail after the token was accepted.
    send(&format!("POST {issues}"), "{}", 422);
    send(&format!("POST {issues}"), "{", 400);
    send(&format!("GET {issues}?since=2026"), "", 422);
    send(&format!("GET {issues}/99"), "", 404);
    send("GET /nowhere", "", 404);
    // The token where a token does not belong is refused, and not repeated.
    for headers in [
        vec![AGENT, ("Authorization", PLANTED_TOKEN)],
        vec![AGENT, ("X-GitHub-Token", PLANTED_TOKEN)],
        vec![
            AGENT,
            ("Authorization", "Bearer"),
            ("Cookie", PLANTED_TOKEN),
        ],
    ] {
        let reply = raw(addr, "GET /user", &headers, "");
        assert_eq!(reply.status, 401);
        assert_token_absent(&format!("{:?} {}", reply.headers, reply.body), "refused");
    }
    // Without a User-Agent the token is not looked at, and not repeated.
    let reply = raw(addr, "GET /user", &[("Authorization", &authorization)], "");
    assert_eq!(reply.status, 403);
    assert_token_absent(&format!("{:?} {}", reply.headers, reply.body), "no agent");
    // In a path, a query and a body, where a contract could never put it.
    let reply = send(&format!("GET {issues}/{PLANTED_TOKEN}"), "", 404);
    assert_eq!(reply.error(404, "Not Found"), Value::Null);
    send(&format!("GET {issues}?labels={PLANTED_TOKEN}"), "", 200);
    send(&format!("GET {issues}?{PLANTED_TOKEN}=1"), "", 422);
    let body = json!({"title": "t", PLANTED_TOKEN: 1}).to_string();
    send(&format!("POST {issues}"), &body, 422);
    assert_eq!(exchanges, 19);

    drop(mock);
    let (printed, logged) = (printed.join().unwrap(), logged.join().unwrap());
    assert_eq!(
        printed, "",
        "the fixture prints its origin and nothing else"
    );
    assert_eq!(logged, "", "the fixture logs nothing");
    // The check itself sees a token that is shown shortened or in another case.
    for shown in [
        format!(
            "token ending in {}",
            &PLANTED_TOKEN[PLANTED_TOKEN.len() - 6..]
        ),
        format!("token {}...", &PLANTED_TOKEN[..17]),
        PLANTED_TOKEN.to_ascii_uppercase(),
    ] {
        let caught = std::panic::catch_unwind(|| assert_token_absent(&shown, "self-test"));
        assert!(caught.is_err(), "{shown}");
    }
    assert_token_absent(
        "a token that starts with github_pat_ is a fine-grained token",
        "prefix",
    );
}
