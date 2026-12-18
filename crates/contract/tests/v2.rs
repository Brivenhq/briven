//! Contract format v2 through the public API: version dispatch, every new
//! validation rule, and evaluation of `json_items_unique`.
//!
//! Format v1 is covered by `contract.rs`, which is unchanged. The first tests
//! here pin that v1 input means the same through both entry points and that
//! the v1-only entry point still rejects every v2 feature.

use briven_contract::assertions::{
    evaluate, evaluate_pages, evaluate_unfinished, AssertionOutcome, Captures, FailureReason,
    Observation, ResponseBody,
};
use briven_contract::v2::{
    Cursor, ItemCount, ParamValue, Segment, BLOCKED_HEADERS, MAX_EXPECTED_COUNT, MAX_HOST_BYTES,
    MAX_PAGES, MAX_PLACEHOLDER_BYTES, MAX_RUN_REQUESTS,
};
use briven_contract::validation::{Assertion, Capture, Method};
use briven_contract::{parse_contract, parse_versioned, Contract, IssueKind, JsonPointer};
use serde_json::{json, Value};
use IssueKind as K;

const V1_INVOICE: &[u8] = include_bytes!("../../../examples/invoice.contract.json");
const V1_PAYMENT: &[u8] = include_bytes!("../../../examples/payment-idempotency.contract.json");

/// A valid v2 contract that uses every v2 feature once.
fn base() -> Value {
    json!({
        "version": 2,
        "id": "orders",
        "target": "remote",
        "allow_hosts": ["api.example.com"],
        "auth": {"scheme": "bearer", "token": {"env": "EXAMPLE_TEST_KEY"}},
        "allow_headers": ["Idempotency-Key", "X-Api-Version"],
        "steps": [
            {"id": "create", "method": "POST", "path": "/v1/orders",
             "headers": [{"name": "Idempotency-Key", "value": "order-1"}],
             "form": [{"name": "amount", "value": "2000"}],
             "assertions": [{"op": "status_is", "expected": 200}]},
            {"id": "fetch", "method": "GET", "path": "/v1/orders/{id}",
             "path_params": [{"name": "id", "from": {"step": "create", "pointer": "/id"}}],
             "query": [{"name": "expand[]", "value": "lines"},
                       {"name": "customer", "from": {"step": "create", "pointer": "/customer"}}],
             "assertions": [{"op": "json_equals_capture", "pointer": "/id",
                             "from": {"step": "create", "pointer": "/id"}}]},
            {"id": "update", "method": "POST", "path": "/v1/orders/{id}/notes",
             "path_params": [{"name": "id", "from": {"step": "create", "pointer": "/id"}}],
             "json": {"order": null, "note": "hello"},
             "json_set": [{"pointer": "/order", "from": {"step": "create", "pointer": "/id"}}],
             "assertions": [{"op": "status_is", "expected": 200}]},
            {"id": "list", "method": "GET", "path": "/v1/orders",
             "query": [{"name": "limit", "value": "2"}],
             "paginate": {"cursor": {"last_item": {"items": "/data", "key": "/id"}},
                          "cursor_param": "starting_after", "has_more": "/has_more",
                          "max_pages": 5},
             "assertions": [{"op": "json_items_unique", "pointer": "/data", "key": "/id",
                             "from": [{"step": "fetch", "pointer": "/lines"}],
                             "count_from": {"step": "fetch", "pointer": "/total"}}]}
        ]
    })
}

fn parse(value: &Value) -> Result<Contract, briven_contract::ValidationError> {
    parse_versioned(&serde_json::to_vec(value).expect("serializable"))
}

/// Every issue as its kind and its location text.
fn issues(value: &Value) -> Vec<(IssueKind, String)> {
    match parse(value) {
        Ok(_) => Vec::new(),
        Err(error) => {
            let issues = error.issues().iter();
            issues
                .map(|issue| (issue.kind(), issue.location().to_string()))
                .collect()
        }
    }
}

fn kinds(value: &Value) -> Vec<IssueKind> {
    issues(value).into_iter().map(|(kind, _)| kind).collect()
}

fn at(kind: IssueKind, field: &str) -> Vec<(IssueKind, String)> {
    vec![(kind, format!("field {field}"))]
}

fn with(pointer: &str, replacement: Value) -> Value {
    let mut value = base();
    *value.pointer_mut(pointer).expect("pointer exists") = replacement;
    value
}

/// `base()` with `key` set, added or replaced, in the object at `pointer`.
fn set(pointer: &str, key: &str, replacement: Value) -> Value {
    let mut value = base();
    let object = value.pointer_mut(pointer).and_then(Value::as_object_mut);
    object
        .expect("object exists")
        .insert(key.to_owned(), replacement);
    value
}

fn without(pointer: &str, key: &str) -> Value {
    let mut value = base();
    let object = value.pointer_mut(pointer).and_then(Value::as_object_mut);
    object
        .expect("object exists")
        .remove(key)
        .expect("key exists");
    value
}

/// `base()` with one more step appended.
fn with_step(step: Value) -> Value {
    let mut value = base();
    value["steps"].as_array_mut().expect("steps").push(step);
    value
}

fn pointer(raw: &str) -> JsonPointer {
    JsonPointer::parse(raw).expect("valid pointer")
}

fn capture(step: &str, raw: &str) -> Capture {
    Capture {
        step: step.to_owned(),
        pointer: pointer(raw),
    }
}

// ---------------------------------------------------------------------------
// Format v1 is unchanged
// ---------------------------------------------------------------------------

#[test]
fn v1_contracts_mean_the_same_through_both_entry_points() {
    for bytes in [V1_INVOICE, V1_PAYMENT] {
        let direct = parse_contract(bytes).expect("v1 example is valid");
        let versioned = parse_versioned(bytes).expect("v1 example is valid");
        assert_eq!(direct, versioned);
        assert_eq!(versioned.version(), 1);
        assert_eq!(versioned.target(), "local-demo");
        assert_eq!(versioned.remote_host(), None);
        assert!(versioned.auth().is_none());
        assert!(versioned.allow_headers().is_empty());
        assert_eq!(versioned.max_requests(), versioned.steps().len());
        for step in versioned.steps() {
            assert!(step.headers().is_empty());
            assert!(step.query().is_empty());
            assert!(step.form().is_none());
            assert!(step.json_set().is_empty());
            assert!(step.paginate().is_none());
            let literal = |segment: &Segment| matches!(segment, Segment::Literal(_));
            assert!(step.segments().iter().all(literal));
            let joined: Vec<&str> = step
                .segments()
                .iter()
                .map(|segment| match segment {
                    Segment::Literal(text) => text.as_str(),
                    Segment::Capture(_) => unreachable!("v1 paths are literal"),
                })
                .collect();
            assert_eq!(format!("/{}", joined.join("/")), step.path());
        }
    }
}

#[test]
fn v1_errors_are_the_same_through_both_entry_points() {
    let mut invalid: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
    invalid["id"] = json!("Not A Slug");
    invalid["steps"][0]["path"] = json!("/a?b=c");
    invalid["steps"][1]["assertions"][0]["expected"] = json!(99);
    let invalid = serde_json::to_vec(&invalid).expect("serializable");
    let malformed: [&[u8]; 7] = [
        b"",
        b"{",
        b"[]",
        b"{\"version\": \"1\"}",
        b"{\"version\": 1.0}",
        b"{\"id\": \"x\"}",
        b"{\"version\": 1, \"version\": 1}",
    ];
    for bytes in malformed.into_iter().chain([invalid.as_slice()]) {
        let direct = parse_contract(bytes).expect_err("invalid");
        let versioned = parse_versioned(bytes).expect_err("invalid");
        assert_eq!(direct, versioned, "{}", String::from_utf8_lossy(bytes));
    }
    let oversized = vec![b' '; 64 * 1024 + 1];
    let error = parse_versioned(&oversized).expect_err("oversized");
    assert_eq!(error.issues()[0].kind(), K::TooLarge);
}

#[test]
fn the_v1_entry_point_still_rejects_every_v2_feature() {
    let bytes = serde_json::to_vec(&base()).expect("serializable");
    let error = parse_contract(&bytes).expect_err("v2 is not v1");
    assert!(error.has(K::UnknownField) || error.has(K::UnsupportedVersion));

    let mut v1: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
    v1["version"] = json!(2);
    let bytes = serde_json::to_vec(&v1).expect("serializable");
    let error = parse_contract(&bytes).expect_err("version 2");
    let found: Vec<IssueKind> = error.issues().iter().map(|issue| issue.kind()).collect();
    assert_eq!(found, vec![K::UnsupportedVersion]);

    // A v2 operator and v2 step fields stay invalid in a version 1 contract,
    // through either entry point.
    let mut operator: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
    operator["steps"][0]["assertions"][0] =
        json!({"op": "json_items_unique", "pointer": "/items", "key": "/id"});
    for (field, value) in [
        ("headers", json!([])),
        ("query", json!([])),
        ("form", json!([])),
        ("paginate", json!({})),
        ("path_params", json!([])),
        ("json_set", json!([])),
    ] {
        let mut step: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
        step["steps"][0][field] = value;
        assert_eq!(kinds(&step), vec![K::UnknownField], "{field}");
    }
    assert_eq!(kinds(&operator), vec![K::UnknownField]);
    let mut name_only: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
    name_only["steps"][0]["assertions"][0] = json!({"op": "json_items_unique", "pointer": "/a"});
    assert_eq!(kinds(&name_only), vec![K::UnknownOperator]);
    for (field, value) in [
        ("auth", json!({})),
        ("allow_hosts", json!([])),
        ("allow_headers", json!([])),
    ] {
        let mut top: Value = serde_json::from_slice(V1_INVOICE).expect("JSON");
        top[field] = value;
        assert_eq!(kinds(&top), vec![K::UnknownField], "{field}");
    }
}

// ---------------------------------------------------------------------------
// Version dispatch and the validated model
// ---------------------------------------------------------------------------

#[test]
fn a_full_v2_contract_parses_into_the_typed_model() {
    let contract = parse(&base()).expect("base is valid");
    assert_eq!(contract.version(), 2);
    assert_eq!(contract.id(), "orders");
    assert_eq!(contract.target(), "remote");
    assert_eq!(contract.remote_host(), Some("api.example.com"));
    assert_eq!(
        contract.auth().map(|auth| auth.env()),
        Some("EXAMPLE_TEST_KEY")
    );
    assert_eq!(
        contract.allow_headers(),
        ["idempotency-key", "x-api-version"]
    );
    assert_eq!(contract.max_requests(), 3 + 5);

    let [create, fetch, update, list] = contract.steps() else {
        panic!("four steps");
    };
    assert_eq!(create.method(), Method::Post);
    assert_eq!(create.headers().len(), 1);
    assert_eq!(create.headers()[0].name(), "idempotency-key");
    assert_eq!(create.headers()[0].value(), "order-1");
    let form = create.form().expect("form body");
    assert_eq!(form[0].name(), "amount");
    assert_eq!(form[0].value(), &ParamValue::Literal("2000".to_owned()));
    assert!(create.json().is_none());
    assert_eq!(create.max_requests(), 1);

    assert_eq!(fetch.path(), "/v1/orders/{id}");
    let id = capture("create", "/id");
    let expected = [
        Segment::Literal("v1".to_owned()),
        Segment::Literal("orders".to_owned()),
        Segment::Capture(id.clone()),
    ];
    assert_eq!(fetch.segments(), expected);
    assert_eq!(fetch.query()[0].name(), "expand[]");
    assert_eq!(
        fetch.query()[1].capture(),
        Some(&capture("create", "/customer"))
    );
    assert!(fetch.reads_capture_of("create"));
    assert!(!fetch.reads_capture_of("fetch"));

    assert_eq!(
        update.json(),
        Some(&json!({"order": null, "note": "hello"}))
    );
    assert_eq!(update.json_set()[0].pointer().as_str(), "/order");
    assert_eq!(update.json_set()[0].source(), &id);

    let paginate = list.paginate().expect("paginated");
    let cursor = Cursor::LastItem {
        items: pointer("/data"),
        key: pointer("/id"),
    };
    assert_eq!(paginate.cursor(), &cursor);
    assert_eq!(paginate.cursor_param(), "starting_after");
    assert_eq!(
        paginate.has_more().map(JsonPointer::as_str),
        Some("/has_more")
    );
    assert_eq!(paginate.max_pages(), 5);
    assert_eq!(list.max_requests(), 5);
    assert!(list.reads_capture_of("fetch"));
    let unique = Assertion::JsonItemsUnique {
        pointer: pointer("/data"),
        key: pointer("/id"),
        from: vec![capture("fetch", "/lines")],
        count: Some(ItemCount::Capture(capture("fetch", "/total"))),
    };
    assert_eq!(list.assertions(), std::slice::from_ref(&unique));
    assert_eq!(unique.operator(), "json_items_unique");
    assert_eq!(unique.pointer().map(JsonPointer::as_str), Some("/data"));
}

#[test]
fn a_minimal_v2_contract_needs_none_of_the_new_fields() {
    let minimal = json!({"version": 2, "id": "ping", "target": "local-demo",
        "steps": [{"id": "ping", "method": "GET", "path": "/",
                   "assertions": [{"op": "status_is", "expected": 200}]}]});
    let contract = parse(&minimal).expect("minimal is valid");
    assert_eq!(contract.version(), 2);
    assert_eq!(contract.target(), "local-demo");
    assert_eq!(contract.remote_host(), None);
    assert!(contract.auth().is_none());
    assert_eq!(
        contract.steps()[0].segments(),
        [Segment::Literal(String::new())]
    );
}

#[test]
fn only_versions_one_and_two_are_supported() {
    for version in [0, 3, 20, u64::MAX] {
        let found = issues(&with("/version", json!(version)));
        assert_eq!(found, at(K::VersionNotSupported, "/version"), "{version}");
    }
    assert_eq!(
        K::VersionNotSupported.message(),
        "version must be the integer 1 or 2"
    );
    // A version that is not a non-negative integer selects no grammar: the
    // document is reported exactly as the v1 entry point reports it.
    for version in ["\"2\"", "2.0", "-2", "null", "[2]", "true"] {
        let text = format!(
            r#"{{"version": {version}, "id": "x", "target": "local-demo", "allow_hosts": [], "steps": []}}"#
        );
        let error = parse_versioned(text.as_bytes()).expect_err("unreadable version");
        let found: Vec<IssueKind> = error.issues().iter().map(|issue| issue.kind()).collect();
        assert_eq!(found, vec![K::WrongType], "{version}");
        assert_eq!(
            error,
            parse_contract(text.as_bytes()).expect_err("unreadable version")
        );
        assert!(parse(&with(
            "/version",
            serde_json::from_str(version).expect("JSON")
        ))
        .is_err());
    }
    let missing = br#"{"id": "x", "target": "local-demo", "steps": []}"#;
    let error = parse_versioned(missing).expect_err("no version");
    assert_eq!(error.issues()[0].kind(), K::MissingField);
    assert_eq!(error, parse_contract(missing).expect_err("no version"));
    assert!(parse(&without("", "version")).is_err());
    let duplicate =
        br#"{"version": 2, "version": 2, "id": "x", "target": "local-demo", "steps": []}"#;
    let error = parse_versioned(duplicate).expect_err("duplicate version");
    assert_eq!(error.issues()[0].kind(), K::DuplicateField);
}

#[test]
fn v2_objects_are_strict_at_every_level() {
    let unknown = [
        "",
        "/auth",
        "/auth/token",
        "/steps/0",
        "/steps/0/headers/0",
        "/steps/0/form/0",
        "/steps/1/path_params/0",
        "/steps/1/path_params/0/from",
        "/steps/1/query/1/from",
        "/steps/2/json_set/0",
        "/steps/3/paginate",
        "/steps/3/paginate/cursor",
        "/steps/3/paginate/cursor/last_item",
        "/steps/3/assertions/0",
        "/steps/3/assertions/0/from/0",
        "/steps/3/assertions/0/count_from",
    ];
    for location in unknown {
        let value = set(location, "extra", json!(1));
        assert_eq!(kinds(&value), vec![K::UnknownField], "{location}");
    }
    let null_or_positional = [
        "/allow_hosts",
        "/auth",
        "/auth/token",
        "/allow_headers",
        "/steps/0/headers",
        "/steps/0/headers/0",
        "/steps/0/form",
        "/steps/0/form/0",
        "/steps/0/form/0/value",
        "/steps/1/path_params",
        "/steps/1/path_params/0/from",
        "/steps/1/query",
        "/steps/1/query/1/from",
        "/steps/2/json_set",
        "/steps/2/json_set/0",
        "/steps/3/paginate",
        "/steps/3/paginate/cursor",
        "/steps/3/paginate/cursor/last_item",
        "/steps/3/paginate/has_more",
        "/steps/3/assertions/0/key",
        "/steps/3/assertions/0/from",
        "/steps/3/assertions/0/from/0",
        "/steps/3/assertions/0/count_from",
    ];
    for location in null_or_positional {
        assert_eq!(
            kinds(&with(location, json!(null))),
            vec![K::WrongType],
            "{location}"
        );
    }
    for location in [
        "/auth",
        "/auth/token",
        "/steps/0/headers/0",
        "/steps/3/paginate",
    ] {
        let positional = with(location, json!(["bearer", "x"]));
        assert_eq!(kinds(&positional), vec![K::WrongType], "{location}");
    }
    for (location, wrong) in [
        ("/steps/3/paginate/max_pages", json!("5")),
        ("/steps/3/paginate/max_pages", json!(5.0)),
        ("/steps/3/paginate/max_pages", json!(-1)),
        ("/steps/3/paginate/cursor_param", json!(7)),
        ("/steps/0/headers/0/value", json!(1)),
        ("/steps/0/form/0/value", json!(2000)),
        ("/allow_hosts/0", json!(1)),
    ] {
        assert_eq!(
            kinds(&with(location, wrong.clone())),
            vec![K::WrongType],
            "{location} {wrong}"
        );
    }
}

// ---------------------------------------------------------------------------
// Target, hosts and the secret reference
// ---------------------------------------------------------------------------

#[test]
fn a_remote_target_declares_exactly_one_valid_host() {
    assert_eq!(
        issues(&without("", "allow_hosts")),
        at(K::HostsRequired, "/allow_hosts")
    );
    assert_eq!(
        issues(&with("/allow_hosts", json!([]))),
        at(K::HostCount, "/allow_hosts")
    );
    let two = with(
        "/allow_hosts",
        json!(["api.example.com", "api.example.org"]),
    );
    assert_eq!(issues(&two), at(K::HostCount, "/allow_hosts"));
    assert_eq!(
        issues(&with("/target", json!("local-demo"))),
        at(K::HostsNotAllowed, "/allow_hosts")
    );
    for target in [
        "production",
        "Remote",
        "remote ",
        "https://api.example.com",
        "",
    ] {
        assert_eq!(
            issues(&with("/target", json!(target))),
            at(K::InvalidTargetV2, "/target")
        );
    }
    let rejected = [
        "localhost",
        "API.example.com",
        "api.example.com.",
        "api.example.com:443",
        "api.example.com/v1",
        "https://api.example.com",
        "user:pass@api.example.com",
        "127.0.0.1",
        "10.0.0.5",
        "[::1]",
        "2130706433",
        "*.example.com",
        "api_internal.example.com",
        "",
    ];
    for host in rejected {
        let found = issues(&with("/allow_hosts/0", json!(host)));
        assert_eq!(found, at(K::InvalidHost, "/allow_hosts/0"), "{host:?}");
    }
    // 253 bytes is the longest host name; 254 is refused.
    assert_eq!(MAX_HOST_BYTES, 253);
    let label = "a".repeat(49);
    let longest = format!("{}.com", [label.as_str(); 5].join("."));
    assert_eq!(longest.len(), 253);
    assert!(parse(&with("/allow_hosts/0", json!(longest))).is_ok());
    let too_long = format!("a{longest}");
    assert_eq!(too_long.len(), 254);
    assert_eq!(
        issues(&with("/allow_hosts/0", json!(too_long))),
        at(K::InvalidHost, "/allow_hosts/0")
    );
}

#[test]
fn the_only_credential_is_a_reference_to_an_environment_variable() {
    assert_eq!(
        issues(&with("/auth/scheme", json!("basic"))),
        at(K::UnsupportedAuthScheme, "/auth/scheme")
    );
    for scheme in ["Bearer", "", "token"] {
        assert_eq!(
            kinds(&with("/auth/scheme", json!(scheme))),
            vec![K::UnsupportedAuthScheme]
        );
    }
    for name in [
        "example_test_key",
        "Example",
        "1KEY",
        "A-B",
        "A B",
        "",
        "$HOME",
        "A=B",
    ] {
        let found = issues(&with("/auth/token/env", json!(name)));
        assert_eq!(found, at(K::InvalidEnvName, "/auth/token/env"), "{name:?}");
    }
    // A value can never be written where the reference belongs.
    let literal = with("/auth/token", json!(concat!("sk_", "test_PLANTEDvalue")));
    assert_eq!(kinds(&literal), vec![K::WrongType]);
    for extra in ["value", "secret", "default", "literal"] {
        let value = set(
            "/auth/token",
            extra,
            json!(concat!("sk_", "test_PLANTEDvalue")),
        );
        assert_eq!(kinds(&value), vec![K::UnknownField], "{extra}");
    }
    let value = set("/auth", "value", json!(concat!("sk_", "test_PLANTEDvalue")));
    assert_eq!(kinds(&value), vec![K::UnknownField]);
    assert_eq!(kinds(&without("/auth", "token")), vec![K::MissingField]);
    assert_eq!(kinds(&without("/auth/token", "env")), vec![K::MissingField]);
}

#[test]
fn credentials_cannot_be_smuggled_in_as_literals() {
    let planted = [
        concat!("sk_", "test_PLANTEDvalue"),
        concat!("sk_", "live_PLANTEDvalue"),
        concat!("rk_", "test_PLANTEDvalue"),
        concat!("RK_", "LIVE_PLANTEDvalue"),
        concat!("wh", "sec_PLANTEDvalue"),
        "Bearer PLANTEDvalue",
        "basic UExBTlRFRA==",
    ];
    for secret in planted {
        let header = with("/steps/0/headers/0/value", json!(secret));
        assert_eq!(
            issues(&header),
            at(K::LiteralCredential, "/steps/0/headers/0/value")
        );
        let form = with("/steps/0/form/0/value", json!(secret));
        assert_eq!(
            issues(&form),
            at(K::LiteralCredential, "/steps/0/form/0/value")
        );
        let query = with("/steps/1/query/0/value", json!(secret));
        assert_eq!(
            issues(&query),
            at(K::LiteralCredential, "/steps/1/query/0/value")
        );
        for body in [
            json!({"order": null, "key": secret}),
            json!({"order": null, "deep": [[{"k": secret}]]}),
        ] {
            let found = issues(&with("/steps/2/json", body));
            assert_eq!(found, at(K::LiteralCredential, "/steps/2/json"), "{secret}");
        }
        // No issue ever repeats the literal.
        let error = parse(&with("/steps/0/form/0/value", json!(secret))).expect_err("refused");
        assert!(!format!("{error} {error:?}").contains("PLANTED"));
    }
    let as_key = with(
        "/steps/2/json",
        json!({"order": null, (concat!("sk_", "test_PLANTEDvalue")): 1}),
    );
    assert_eq!(issues(&as_key), at(K::LiteralCredential, "/steps/2/json"));

    // A key marker is refused wherever a contract holds free text, not only
    // in values: identifiers, paths, names, pointers and expected values.
    let markers = [
        concat!("sk_", "test_plantedvalue"),
        concat!("sk_", "live_plantedvalue"),
        concat!("rk_", "test_plantedvalue"),
        concat!("rk_", "live_plantedvalue"),
        concat!("wh", "sec_plantedvalue"),
        // GitHub tokens: the long prefix, and a short prefix with a
        // token-sized run of letters and digits behind it.
        concat!("github", "_pat_plantedvalue"),
        concat!("gh", "p_plantedvalue0123456789abcdef"),
    ];
    for marker in markers {
        let upper = marker.to_ascii_uppercase();
        let pointer = format!("/{marker}");
        let places: Vec<(&str, Value, &str)> = vec![
            ("/id", json!(marker), "/id"),
            // The last step: no other step refers to its id.
            ("/steps/3/id", json!(marker), "/steps/3/id"),
            (
                "/steps/0/path",
                json!(format!("/v1/{marker}/x")),
                "/steps/0/path",
            ),
            (
                "/steps/0/path",
                json!(format!("/v1/{upper}")),
                "/steps/0/path",
            ),
            (
                "/steps/0/form/0/name",
                json!(marker),
                "/steps/0/form/0/name",
            ),
            (
                "/steps/1/query/0/name",
                json!(upper),
                "/steps/1/query/0/name",
            ),
            (
                "/steps/3/paginate/cursor_param",
                json!(marker),
                "/steps/3/paginate/cursor_param",
            ),
            (
                "/steps/3/paginate/has_more",
                json!(pointer),
                "/steps/3/paginate/has_more",
            ),
            (
                "/steps/3/paginate/cursor/last_item/items",
                json!(pointer),
                "/steps/3/paginate/cursor/last_item/items",
            ),
            (
                "/steps/3/paginate/cursor/last_item/key",
                json!(pointer),
                "/steps/3/paginate/cursor/last_item/key",
            ),
            (
                "/steps/3/paginate/cursor",
                json!({"pointer": pointer}),
                "/steps/3/paginate/cursor/pointer",
            ),
            (
                "/steps/1/assertions/0/pointer",
                json!(pointer),
                "/steps/1/assertions/0/pointer",
            ),
            (
                "/steps/1/assertions/0/from/pointer",
                json!(pointer),
                "/steps/1/assertions/0/from/pointer",
            ),
            (
                "/steps/1/path_params/0/from/pointer",
                json!(pointer),
                "/steps/1/path_params/0/from/pointer",
            ),
            (
                "/steps/1/query/1/from/pointer",
                json!(pointer),
                "/steps/1/query/1/from/pointer",
            ),
            (
                "/steps/3/assertions/0/key",
                json!(pointer),
                "/steps/3/assertions/0/key",
            ),
            (
                "/steps/3/assertions/0/pointer",
                json!(pointer),
                "/steps/3/assertions/0/pointer",
            ),
            (
                "/steps/3/assertions/0/from/0/pointer",
                json!(pointer),
                "/steps/3/assertions/0/from/0/pointer",
            ),
            (
                "/steps/3/assertions/0/count_from/pointer",
                json!(pointer),
                "/steps/3/assertions/0/count_from/pointer",
            ),
            (
                "/steps/0/assertions/0",
                json!({"op": "json_equals", "pointer": "/k", "expected": marker}),
                "/steps/0/assertions/0/expected",
            ),
            (
                "/steps/0/assertions/0",
                json!({"op": "json_equals", "pointer": "/k", "expected": {"a": [{upper.as_str(): 1}]}}),
                "/steps/0/assertions/0/expected",
            ),
            (
                "/steps/0/assertions/0",
                json!({"op": "json_exists", "pointer": pointer}),
                "/steps/0/assertions/0/pointer",
            ),
        ];
        for (place, replacement, location) in places {
            let value = with(place, replacement);
            assert_eq!(
                issues(&value),
                at(K::LiteralCredential, location),
                "{marker} at {place}"
            );
            let error = parse(&value).expect_err("refused");
            let text = format!("{error} {error:?}").to_ascii_lowercase();
            assert!(!text.contains("plantedvalue"), "{place}");
        }
        // A placeholder name and a json_set pointer are covered too.
        let mut placeholder = with("/steps/1/path", json!(format!("/v1/orders/{{{marker}}}")));
        placeholder["steps"][1]["path_params"][0]["name"] = json!(marker);
        assert_eq!(
            issues(&placeholder),
            at(K::LiteralCredential, "/steps/1/path")
        );
        let mut json_set = with("/steps/2/json", json!({"order": null, "safe": {"x": 1}}));
        json_set["steps"][2]["json_set"][0]["pointer"] = json!(pointer);
        assert_eq!(
            issues(&json_set),
            at(K::LiteralCredential, "/steps/2/json_set/0/pointer")
        );
    }
    // The name of the variable is a name, not a value: it may say what it holds.
    assert!(parse(&with("/auth/token/env", json!("STRIPE_SK_TEST_KEY"))).is_ok());
    // The scheme rule applies to values a request sends, where it is blunt: a
    // phrase that starts with the word is refused there and accepted in an
    // expected value.
    assert_eq!(
        issues(&with("/steps/0/form/0/value", json!("Basic plan"))),
        at(K::LiteralCredential, "/steps/0/form/0/value")
    );
    let expected = json!({"op": "json_equals", "pointer": "/name", "expected": "Basic plan"});
    assert!(parse(&with("/steps/0/assertions/0", expected)).is_ok());
    let expected = json!({"op": "json_equals", "pointer": "/type", "expected": "Bearer token"});
    assert!(parse(&with("/steps/0/assertions/0", expected)).is_ok());
    // The credential headers themselves can never be set.
    for name in [
        "Authorization",
        "authorization",
        "Proxy-Authorization",
        "Cookie",
    ] {
        let mut value = base();
        value["allow_headers"] = json!(["Idempotency-Key", name]);
        assert_eq!(
            issues(&value),
            at(K::BlockedHeader, "/allow_headers/1"),
            "{name}"
        );
    }
}

// ---------------------------------------------------------------------------
// Headers
// ---------------------------------------------------------------------------

#[test]
fn a_step_header_must_be_on_the_contract_allowlist() {
    let unlisted = with("/steps/0/headers/0/name", json!("X-Request-Id"));
    assert_eq!(
        issues(&unlisted),
        at(K::HeaderNotAllowed, "/steps/0/headers/0/name")
    );
    assert_eq!(
        issues(&without("", "allow_headers")),
        at(K::HeaderNotAllowed, "/steps/0/headers/0/name")
    );
    // Names match without regard to letter case and are stored in lowercase.
    let mut mixed = base();
    mixed["allow_headers"] = json!(["IDEMPOTENCY-KEY"]);
    mixed["steps"][0]["headers"][0]["name"] = json!("idempotency-Key");
    let contract = parse(&mixed).expect("case-insensitive match");
    assert_eq!(contract.allow_headers(), ["idempotency-key"]);
    assert_eq!(contract.steps()[0].headers()[0].name(), "idempotency-key");
}

#[test]
fn blocked_headers_are_refused_even_when_listed() {
    // Every name is written out here, so removing one from the list fails.
    let required = [
        "host",
        "content-length",
        "content-type",
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "authorization",
        "cookie",
        "set-cookie",
        "expect",
        "accept-encoding",
        "content-encoding",
        "x-http-method-override",
        "x-http-method",
        "x-method-override",
    ];
    assert_eq!(BLOCKED_HEADERS, required);
    for blocked in required {
        for name in [blocked.to_string(), blocked.to_ascii_uppercase()] {
            let mut value = base();
            value["allow_headers"] = json!(["Idempotency-Key", name]);
            value["steps"][0]["headers"] = json!([
                {"name": "Idempotency-Key", "value": "order-1"},
                {"name": name, "value": "x"}
            ]);
            let expected = vec![
                (K::BlockedHeader, "field /allow_headers/1".to_owned()),
                (K::BlockedHeader, "field /steps/0/headers/1/name".to_owned()),
            ];
            assert_eq!(issues(&value), expected, "{name}");
        }
    }
    // Not listed at all: still reported as blocked, not merely as unlisted.
    let unlisted = with("/steps/0/headers/0/name", json!("Host"));
    assert_eq!(
        issues(&unlisted),
        at(K::BlockedHeader, "/steps/0/headers/0/name")
    );
}

#[test]
fn header_names_and_values_are_bounded_and_cannot_split_a_request() {
    for name in [
        "",
        "X Bad",
        "X:Bad",
        "X_Bad",
        "1X",
        "-X",
        "X\r\nY",
        "caf\u{e9}",
    ] {
        let listed = with("/allow_headers/1", json!(name));
        assert_eq!(
            issues(&listed),
            at(K::InvalidHeaderName, "/allow_headers/1"),
            "{name:?}"
        );
        let used = with("/steps/0/headers/0/name", json!(name));
        assert_eq!(
            issues(&used),
            at(K::InvalidHeaderName, "/steps/0/headers/0/name")
        );
    }
    let long = "x".repeat(65);
    assert_eq!(
        kinds(&with("/allow_headers/1", json!(long))),
        vec![K::InvalidHeaderName]
    );
    assert!(parse(&with("/allow_headers/1", json!("x".repeat(64)))).is_ok());

    let too_long = "v".repeat(257);
    for value in [
        "",
        " lead",
        "trail ",
        "a\r\nX-Injected: 1",
        "a\nb",
        "a\tb",
        "a\u{0}b",
        "caf\u{e9}",
        too_long.as_str(),
    ] {
        let found = issues(&with("/steps/0/headers/0/value", json!(value)));
        assert_eq!(
            found,
            at(K::InvalidHeaderValue, "/steps/0/headers/0/value"),
            "{value:?}"
        );
    }
    assert!(parse(&with("/steps/0/headers/0/value", json!("v".repeat(256)))).is_ok());
}

#[test]
fn headers_cannot_repeat_or_exceed_the_limit() {
    let repeated = with("/allow_headers/1", json!("IDEMPOTENCY-KEY"));
    assert_eq!(
        issues(&repeated),
        at(K::DuplicateHeader, "/allow_headers/1")
    );
    let twice = with(
        "/steps/0/headers",
        json!([{"name": "Idempotency-Key", "value": "a"}, {"name": "idempotency-key", "value": "b"}]),
    );
    assert_eq!(
        issues(&twice),
        at(K::DuplicateHeader, "/steps/0/headers/1/name")
    );

    let names: Vec<String> = (0..9).map(|n| format!("X-H{n}")).collect();
    assert_eq!(
        issues(&with("/allow_headers", json!(names))).first(),
        at(K::HeaderCount, "/allow_headers").first()
    );
    let mut eight = base();
    eight["allow_headers"] = json!(names[..8]);
    let headers = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|n| json!({"name": format!("X-H{}", n % 8), "value": "v"}))
            .collect()
    };
    eight["steps"][0]["headers"] = json!(headers(8));
    assert!(parse(&eight).is_ok());
    eight["steps"][0]["headers"] = json!(headers(9));
    assert_eq!(
        issues(&eight).first(),
        at(K::HeaderCount, "/steps/0/headers").first()
    );
}

// ---------------------------------------------------------------------------
// Query parameters, form bodies and JSON bodies
// ---------------------------------------------------------------------------

#[test]
fn query_and_form_entries_have_one_value_source() {
    let both = json!({"name": "a", "value": "1", "from": {"step": "create", "pointer": "/id"}});
    for (list, location) in [("query", "/steps/1/query/0"), ("form", "/steps/2/form/0")] {
        let mut value = base();
        value["steps"][2]
            .as_object_mut()
            .expect("step")
            .remove("json");
        value["steps"][2]
            .as_object_mut()
            .expect("step")
            .remove("json_set");
        value["steps"][2]["form"] = json!([{"name": "a", "value": "1"}]);
        assert!(parse(&value).is_ok());
        let step = if list == "query" { 1 } else { 2 };
        value["steps"][step][list][0] = both.clone();
        assert_eq!(issues(&value), at(K::ValueSourceChoice, location));
        value["steps"][step][list][0] = json!({"name": "a"});
        assert_eq!(issues(&value), at(K::ValueSourceChoice, location));
    }
    let long_name = "n".repeat(129);
    for name in ["", "a b", "a\tb", "a\u{0}", "caf\u{e9}", long_name.as_str()] {
        let found = issues(&with("/steps/1/query/0/name", json!(name)));
        assert_eq!(
            found,
            at(K::InvalidParamName, "/steps/1/query/0/name"),
            "{name:?}"
        );
    }
    assert!(parse(&with("/steps/1/query/0/name", json!("n".repeat(128)))).is_ok());
    for name in ["expand[]", "metadata[order_id]", "a.b", "a&b=c"] {
        assert!(
            parse(&with("/steps/1/query/0/name", json!(name))).is_ok(),
            "{name}"
        );
    }
    let long_value = "v".repeat(1025);
    for value in [
        "a\nb",
        "a\r",
        "a\u{0}",
        "a\u{7f}",
        "a\u{85}",
        long_value.as_str(),
    ] {
        let found = issues(&with("/steps/0/form/0/value", json!(value)));
        assert_eq!(
            found,
            at(K::InvalidParamValue, "/steps/0/form/0/value"),
            "{value:?}"
        );
    }
    for value in [
        "",
        "two words",
        "caf\u{e9} & cr\u{e8}me",
        "a=b&c=d",
        &"v".repeat(1024),
    ] {
        assert!(
            parse(&with("/steps/0/form/0/value", json!(value))).is_ok(),
            "{value}"
        );
    }
}

#[test]
fn query_and_form_sizes_are_capped() {
    let entries = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|n| json!({"name": format!("p{n}"), "value": "v"}))
            .collect()
    };
    assert!(parse(&with("/steps/1/query", json!(entries(16)))).is_ok());
    assert_eq!(
        issues(&with("/steps/1/query", json!(entries(17)))),
        at(K::QueryCount, "/steps/1/query")
    );
    assert!(parse(&with("/steps/0/form", json!(entries(32)))).is_ok());
    assert_eq!(
        issues(&with("/steps/0/form", json!(entries(33)))),
        at(K::FormCount, "/steps/0/form")
    );
    // Repeated names are allowed: `expand[]=a&expand[]=b`.
    let repeated = json!([{"name": "expand[]", "value": "a"}, {"name": "expand[]", "value": "b"}]);
    assert!(parse(&with("/steps/1/query", repeated)).is_ok());
}

#[test]
fn bodies_belong_to_post_and_are_never_combined() {
    let on_get = set("/steps/1", "form", json!([{"name": "a", "value": "1"}]));
    assert_eq!(issues(&on_get), at(K::FormNotAllowed, "/steps/1/form"));
    let json_on_get = set("/steps/1", "json", json!({"a": 1}));
    assert_eq!(issues(&json_on_get), at(K::BodyNotAllowed, "/steps/1/json"));
    let both = set("/steps/0", "json", json!({"a": 1}));
    assert_eq!(issues(&both), at(K::BodyConflict, "/steps/0/form"));
    // An empty form is a body with no fields, as some POST endpoints expect.
    assert!(parse(&with("/steps/0/form", json!([]))).is_ok());
}

#[test]
fn captured_json_values_replace_existing_locations_only() {
    assert_eq!(
        issues(&without("/steps/2", "json")),
        at(K::JsonSetWithoutJson, "/steps/2/json_set")
    );
    for target in ["", "/missing", "/order/deeper", "/note/0"] {
        let found = issues(&with("/steps/2/json_set/0/pointer", json!(target)));
        assert_eq!(
            found,
            at(K::JsonSetTarget, "/steps/2/json_set/0/pointer"),
            "{target:?}"
        );
    }
    let invalid = with("/steps/2/json_set/0/pointer", json!("order"));
    assert_eq!(
        issues(&invalid),
        at(K::InvalidPointer, "/steps/2/json_set/0/pointer")
    );

    let from = json!({"step": "create", "pointer": "/id"});
    let mut nested = base();
    nested["steps"][2]["json"] = json!({"order": {"id": null, "lines": [null, null]}});
    let entries = |pointers: &[&str]| -> Vec<Value> {
        pointers
            .iter()
            .map(|p| json!({"pointer": p, "from": from}))
            .collect()
    };
    nested["steps"][2]["json_set"] =
        json!(entries(&["/order/id", "/order/lines/0", "/order/lines/1"]));
    assert!(parse(&nested).is_ok());
    for overlapping in [
        ["/order", "/order/id"],
        ["/order/id", "/order"],
        ["/order/id", "/order/id"],
    ] {
        nested["steps"][2]["json_set"] = json!(entries(&overlapping));
        assert_eq!(
            issues(&nested),
            at(K::JsonSetTarget, "/steps/2/json_set/1/pointer")
        );
    }
    let mut many = base();
    let slots: serde_json::Map<String, Value> =
        (0..9).map(|n| (format!("s{n}"), json!(null))).collect();
    let pointers: Vec<String> = (0..9).map(|n| format!("/s{n}")).collect();
    let pointers: Vec<&str> = pointers.iter().map(String::as_str).collect();
    many["steps"][2]["json"] = Value::Object(slots);
    many["steps"][2]["json_set"] = json!(entries(&pointers[..8]));
    assert!(parse(&many).is_ok());
    many["steps"][2]["json_set"] = json!(entries(&pointers));
    assert_eq!(issues(&many), at(K::JsonSetCount, "/steps/2/json_set"));
}

// ---------------------------------------------------------------------------
// Paths with captured segments
// ---------------------------------------------------------------------------

#[test]
fn v2_paths_are_literal_segments_and_whole_segment_placeholders() {
    let long = format!("/{}", "a".repeat(1024));
    let invalid = [
        "",
        "v1/orders",
        "/v1/{id",
        "/v1/id}",
        "/v1/x{id}",
        "/v1/{id}x",
        "/v1/{ID}",
        "/v1/{}",
        "/v1/{1a}",
        "/v1/{a-b}",
        "/v1/{a}{b}",
        "/v1/a b",
        "/v1/%41",
        "/v1/a?b=c",
        "/v1/a#b",
        "/v1//x",
        "/v1/../x",
        "/v1/./x",
        "/v1/a:b",
        "/v1/a@b",
        "/v1/caf\u{e9}",
        long.as_str(),
    ];
    for path in invalid {
        let found = issues(&with("/steps/0/path", json!(path)));
        assert_eq!(found, at(K::InvalidPathV2, "/steps/0/path"), "{path:?}");
    }
    for path in ["/", "/v1/orders/", "/v1/a-b_c.d~e", "/v1/a-b_c.d~e/"] {
        assert!(parse(&with("/steps/0/path", json!(path))).is_ok(), "{path}");
    }
    assert!(parse(&with("/steps/1/path", json!("/v1/orders/{id}/copies/{id}"))).is_ok());
    let longest = format!("/{}", "a".repeat(1023));
    assert!(parse(&with("/steps/0/path", json!(longest))).is_ok());
    // A placeholder name has at most 32 characters.
    assert_eq!(MAX_PLACEHOLDER_BYTES, 32);
    for (length, valid) in [(32, true), (33, false)] {
        let name = "n".repeat(length);
        let mut value = with("/steps/1/path", json!(format!("/v1/orders/{{{name}}}")));
        value["steps"][1]["path_params"][0]["name"] = json!(name);
        assert_eq!(parse(&value).is_ok(), valid, "{length}");
        if !valid {
            assert_eq!(issues(&value)[0], at(K::InvalidPathV2, "/steps/1/path")[0]);
        }
    }
}

#[test]
fn placeholders_and_path_params_must_match_one_to_one() {
    let unbound = with("/steps/0/path", json!("/v1/orders/{order}"));
    assert_eq!(issues(&unbound), at(K::UnknownPathParam, "/steps/0/path"));
    let unused = with("/steps/1/path", json!("/v1/orders"));
    assert_eq!(
        issues(&unused),
        at(K::UnusedPathParam, "/steps/1/path_params/0/name")
    );
    let misnamed = with("/steps/1/path_params/0/name", json!("order"));
    let expected = vec![
        (
            K::UnusedPathParam,
            "field /steps/1/path_params/0/name".to_owned(),
        ),
        (K::UnknownPathParam, "field /steps/1/path".to_owned()),
    ];
    assert_eq!(issues(&misnamed), expected);

    let from = json!({"step": "create", "pointer": "/id"});
    let params = |names: &[&str]| -> Vec<Value> {
        names
            .iter()
            .map(|name| json!({"name": name, "from": from}))
            .collect()
    };
    let duplicate = with("/steps/1/path_params", json!(params(&["id", "id"])));
    assert_eq!(
        issues(&duplicate),
        at(K::DuplicatePathParam, "/steps/1/path_params/1/name")
    );
    let mut four = with("/steps/1/path", json!("/{a}/{b}/{c}/{d}"));
    four["steps"][1]["path_params"] = json!(params(&["a", "b", "c", "d"]));
    assert!(parse(&four).is_ok());
    let mut five = with("/steps/1/path", json!("/{a}/{b}/{c}/{d}/{e}"));
    five["steps"][1]["path_params"] = json!(params(&["a", "b", "c", "d", "e"]));
    assert_eq!(issues(&five), at(K::PathParamCount, "/steps/1/path_params"));
}

// ---------------------------------------------------------------------------
// Captures in requests
// ---------------------------------------------------------------------------

#[test]
fn request_captures_follow_the_capture_rules() {
    let places = [
        "/steps/1/path_params/0/from",
        "/steps/1/query/1/from",
        "/steps/2/json_set/0/from",
    ];
    for place in places {
        let unknown = with(&format!("{place}/step"), json!("nowhere"));
        assert_eq!(
            issues(&unknown),
            at(K::UnknownCaptureStep, &format!("{place}/step"))
        );
        let forward = with(&format!("{place}/step"), json!("list"));
        assert_eq!(
            issues(&forward),
            at(K::ForwardCapture, &format!("{place}/step"))
        );
        let own = if place.starts_with("/steps/1") {
            "fetch"
        } else {
            "update"
        };
        let itself = with(&format!("{place}/step"), json!(own));
        assert_eq!(
            issues(&itself),
            at(K::ForwardCapture, &format!("{place}/step"))
        );
        let pointer = with(&format!("{place}/pointer"), json!("id"));
        assert_eq!(
            issues(&pointer),
            at(K::InvalidPointer, &format!("{place}/pointer"))
        );
    }
    let form = with(
        "/steps/0/form/0",
        json!({"name": "a", "from": {"step": "create", "pointer": "/id"}}),
    );
    assert_eq!(
        issues(&form),
        at(K::ForwardCapture, "/steps/0/form/0/from/step")
    );
}

#[test]
fn nothing_can_be_captured_from_a_paginated_step() {
    let from = json!({"step": "list", "pointer": "/data/0/id"});
    let get = |extra: Value| -> Value {
        let mut step = json!({"id": "after", "method": "GET", "path": "/v1/after",
            "assertions": [{"op": "status_is", "expected": 200}]});
        step.as_object_mut()
            .expect("step")
            .extend(extra.as_object().expect("object").clone());
        with_step(step)
    };
    let cases = [
        (
            get(json!({"path": "/v1/after/{id}", "path_params": [{"name": "id", "from": from}]})),
            "/steps/4/path_params/0/from/step",
        ),
        (
            get(json!({"query": [{"name": "q", "from": from}]})),
            "/steps/4/query/0/from/step",
        ),
        (
            get(
                json!({"assertions": [{"op": "json_equals_capture", "pointer": "/id", "from": from}]}),
            ),
            "/steps/4/assertions/0/from/step",
        ),
        (
            get(
                json!({"assertions": [{"op": "json_items_unique", "pointer": "/data", "key": "/id", "from": [from]}]}),
            ),
            "/steps/4/assertions/0/from/0/step",
        ),
        (
            get(
                json!({"assertions": [{"op": "json_items_unique", "pointer": "/data", "key": "/id", "count_from": from}]}),
            ),
            "/steps/4/assertions/0/count_from/step",
        ),
        (
            with_step(json!({"id": "after", "method": "POST", "path": "/v1/after",
            "form": [{"name": "q", "from": from}],
            "assertions": [{"op": "status_is", "expected": 200}]})),
            "/steps/4/form/0/from/step",
        ),
        (
            with_step(json!({"id": "after", "method": "POST", "path": "/v1/after",
            "json": {"q": null}, "json_set": [{"pointer": "/q", "from": from}],
            "assertions": [{"op": "status_is", "expected": 200}]})),
            "/steps/4/json_set/0/from/step",
        ),
    ];
    for (value, location) in cases {
        assert_eq!(issues(&value), at(K::CapturePaginated, location));
    }
}

// ---------------------------------------------------------------------------
// Pagination and the request budget
// ---------------------------------------------------------------------------

#[test]
fn pagination_is_for_get_steps_with_a_hard_page_cap() {
    let paginate = base()["steps"][3]["paginate"].clone();
    let on_post = set("/steps/2", "paginate", paginate);
    assert_eq!(
        issues(&on_post),
        at(K::PaginateNotAllowed, "/steps/2/paginate")
    );
    assert_eq!(MAX_PAGES, 20);
    for pages in [0, 21, 255, 256, 1_000_000] {
        let found = issues(&with("/steps/3/paginate/max_pages", json!(pages)));
        assert!(
            found.contains(&(K::PageCap, "field /steps/3/paginate/max_pages".to_owned())),
            "{pages}"
        );
    }
    for pages in [1, 20] {
        assert!(
            parse(&with("/steps/3/paginate/max_pages", json!(pages))).is_ok(),
            "{pages}"
        );
    }
    assert_eq!(
        kinds(&without("/steps/3/paginate", "max_pages")),
        vec![K::MissingField]
    );
    assert_eq!(
        kinds(&without("/steps/3/paginate", "cursor")),
        vec![K::MissingField]
    );
    assert_eq!(
        kinds(&without("/steps/3/paginate", "cursor_param")),
        vec![K::MissingField]
    );
    // `has_more` is optional: a cursor that stops appearing also ends a list.
    assert!(parse(&without("/steps/3/paginate", "has_more")).is_ok());
}

#[test]
fn a_cursor_has_exactly_one_source_and_its_own_parameter() {
    let both = json!({"pointer": "/next", "last_item": {"items": "/data", "key": "/id"}});
    for cursor in [both, json!({})] {
        let found = issues(&with("/steps/3/paginate/cursor", cursor));
        assert_eq!(found, at(K::CursorChoice, "/steps/3/paginate/cursor"));
    }
    let by_pointer = parse(&with(
        "/steps/3/paginate/cursor",
        json!({"pointer": "/next_cursor"}),
    ));
    let by_pointer = by_pointer.expect("pointer cursor is valid");
    let paginate = by_pointer.steps()[3].paginate().expect("paginated");
    assert_eq!(paginate.cursor(), &Cursor::Pointer(pointer("/next_cursor")));

    for (location, value) in [
        ("/steps/3/paginate/cursor/last_item/items", "data"),
        ("/steps/3/paginate/cursor/last_item/key", "id"),
        ("/steps/3/paginate/has_more", "has_more"),
    ] {
        assert_eq!(
            issues(&with(location, json!(value))),
            at(K::InvalidPointer, location)
        );
    }
    let bad = with("/steps/3/paginate/cursor", json!({"pointer": "next"}));
    assert_eq!(
        issues(&bad),
        at(K::InvalidPointer, "/steps/3/paginate/cursor/pointer")
    );

    // The third source is no value at all: numbered pages.
    let numbered = parse(&with(
        "/steps/3/paginate/cursor",
        json!({"page_number": {"items": "/data"}}),
    ));
    let numbered = numbered.expect("a page number cursor is valid");
    let paginate = numbered.steps()[3].paginate().expect("paginated");
    let expected = Cursor::PageNumber {
        items: pointer("/data"),
    };
    assert_eq!(paginate.cursor(), &expected);
    // The empty pointer is the whole body, for an API whose list is an array.
    let whole = with(
        "/steps/3/paginate/cursor",
        json!({"page_number": {"items": ""}}),
    );
    let whole = parse(&whole).expect("the body itself may be the list");
    let paginate = whole.steps()[3].paginate().expect("paginated");
    assert_eq!(
        paginate.cursor(),
        &Cursor::PageNumber { items: pointer("") }
    );
    let page = json!({"items": "/data"});
    for cursor in [
        json!({"page_number": page, "pointer": "/next"}),
        json!({"page_number": page, "last_item": {"items": "/data", "key": "/id"}}),
        json!({"page_number": page, "pointer": "/next",
               "last_item": {"items": "/data", "key": "/id"}}),
    ] {
        let found = issues(&with("/steps/3/paginate/cursor", cursor));
        assert_eq!(found, at(K::CursorChoice, "/steps/3/paginate/cursor"));
    }
    let message = "cursor must have exactly one of `pointer`, `last_item` and `page_number`";
    assert_eq!(K::CursorChoice.message(), message);
    let cursor = |page: Value| with("/steps/3/paginate/cursor", json!({"page_number": page}));
    let location = "/steps/3/paginate/cursor/page_number/items";
    assert_eq!(
        issues(&cursor(json!({"items": "data"}))),
        at(K::InvalidPointer, location)
    );
    let marked = json!({"items": concat!("/sk_", "test_plantedvalue")});
    assert_eq!(issues(&cursor(marked)), at(K::LiteralCredential, location));
    assert_eq!(kinds(&cursor(json!({}))), vec![K::MissingField]);
    assert_eq!(
        kinds(&cursor(json!({"items": "/data", "key": "/id"}))),
        vec![K::UnknownField]
    );
    assert_eq!(
        kinds(&cursor(json!({"items": "/data", "start": 0}))),
        vec![K::UnknownField]
    );
    for wrong in [json!(null), json!("/data"), json!(1), json!(["/data"])] {
        assert!(parse(&cursor(wrong.clone())).is_err(), "{wrong}");
    }
    assert!(parse(&cursor(json!({"items": null}))).is_err());

    let conflict = with("/steps/3/paginate/cursor_param", json!("limit"));
    assert_eq!(
        issues(&conflict),
        at(K::CursorParamConflict, "/steps/3/paginate/cursor_param")
    );
    for name in ["", "a b", "caf\u{e9}"] {
        let found = issues(&with("/steps/3/paginate/cursor_param", json!(name)));
        assert_eq!(
            found,
            at(K::InvalidParamName, "/steps/3/paginate/cursor_param"),
            "{name:?}"
        );
    }
}

#[test]
fn a_run_can_never_send_more_than_the_request_budget() {
    let paged = |id: &str, pages: u64| {
        json!({"id": id, "method": "GET", "path": "/items",
            "paginate": {"cursor": {"pointer": "/next"}, "cursor_param": "cursor", "max_pages": pages},
            "assertions": [{"op": "status_is", "expected": 200}]})
    };
    let contract = |steps: Vec<Value>| json!({"version": 2, "id": "budget", "target": "local-demo", "steps": steps});
    assert_eq!(MAX_RUN_REQUESTS, 50);
    let exact = contract(vec![paged("a", 20), paged("b", 20), paged("c", 10)]);
    assert_eq!(
        parse(&exact).expect("exactly the budget").max_requests(),
        50
    );
    let over = contract(vec![paged("a", 20), paged("b", 20), paged("c", 11)]);
    assert_eq!(issues(&over), at(K::RequestBudget, "/steps"));
    let far_over = contract((0..10).map(|n| paged(&format!("s{n}"), 20)).collect());
    assert_eq!(issues(&far_over), at(K::RequestBudget, "/steps"));
    // An out-of-range cap is reported once, as the cap.
    let capped = contract(vec![paged("a", 1_000)]);
    assert_eq!(
        issues(&capped),
        at(K::PageCap, "/steps/0/paginate/max_pages")
    );
}

// ---------------------------------------------------------------------------
// json_items_unique: validation
// ---------------------------------------------------------------------------

fn unique(fields: Value) -> Value {
    let mut assertion = json!({"op": "json_items_unique", "pointer": "/data", "key": "/id"});
    assertion
        .as_object_mut()
        .expect("object")
        .extend(fields.as_object().expect("object").clone());
    with("/steps/3/assertions/0", assertion)
}

#[test]
fn items_unique_requires_an_array_pointer_and_a_key_pointer() {
    let contract = parse(&unique(json!({}))).expect("pointer and key are enough");
    let expected = Assertion::JsonItemsUnique {
        pointer: pointer("/data"),
        key: pointer("/id"),
        from: Vec::new(),
        count: None,
    };
    assert_eq!(contract.steps()[3].assertions(), [expected]);
    // The empty key pointer identifies an item by its whole value.
    assert!(parse(&unique(json!({"key": ""}))).is_ok());

    let base_assertion = "/steps/3/assertions/0";
    let no_key = without(base_assertion, "key");
    assert_eq!(
        issues(&no_key),
        at(K::MissingOperatorField, "/steps/3/assertions/0/key")
    );
    let no_pointer = without(base_assertion, "pointer");
    assert_eq!(
        issues(&no_pointer),
        at(K::MissingOperatorField, "/steps/3/assertions/0/pointer")
    );
    assert_eq!(
        issues(&unique(json!({"key": "id"}))),
        at(K::InvalidPointer, "/steps/3/assertions/0/key")
    );
    assert_eq!(
        issues(&unique(json!({"expected": 3}))),
        at(K::FieldNotAllowed, "/steps/3/assertions/0/expected")
    );
}

#[test]
fn items_unique_sources_and_counts_are_checked() {
    let from = json!({"step": "fetch", "pointer": "/lines"});
    let single = unique(json!({"from": from}));
    assert_eq!(
        issues(&single),
        at(K::WrongType, "/steps/3/assertions/0/from")
    );
    assert!(parse(&unique(json!({"from": []}))).is_ok());
    let sources = |count: usize| -> Vec<Value> {
        (0..count)
            .map(|n| json!({"step": "fetch", "pointer": format!("/lines/{n}")}))
            .collect()
    };
    assert!(parse(&unique(json!({"from": sources(9)}))).is_ok());
    let ten = unique(json!({"from": sources(10)}));
    assert_eq!(
        issues(&ten),
        at(K::ItemSourceCount, "/steps/3/assertions/0/from")
    );
    // The same array twice would make each of its items a duplicate of itself.
    let twice = unique(json!({"from": [from.clone(), from.clone()]}));
    assert_eq!(
        issues(&twice),
        at(K::DuplicateItemSource, "/steps/3/assertions/0/from/1")
    );
    let thrice = unique(json!({"from": [from.clone(), sources(1)[0].clone(), from.clone()]}));
    assert_eq!(
        issues(&thrice),
        at(K::DuplicateItemSource, "/steps/3/assertions/0/from/2")
    );
    // The same step at two different pointers is two sources.
    assert!(parse(&unique(
        json!({"from": [from.clone(), sources(1)[0].clone()]})
    ))
    .is_ok());

    let unknown = unique(json!({"from": [from, {"step": "nowhere", "pointer": "/x"}]}));
    assert_eq!(
        issues(&unknown),
        at(K::UnknownCaptureStep, "/steps/3/assertions/0/from/1/step")
    );
    let own = unique(json!({"from": [{"step": "list", "pointer": "/x"}]}));
    assert_eq!(
        issues(&own),
        at(K::ForwardCapture, "/steps/3/assertions/0/from/0/step")
    );
    let bad = unique(json!({"from": [{"step": "fetch", "pointer": "x"}]}));
    assert_eq!(
        issues(&bad),
        at(K::InvalidPointer, "/steps/3/assertions/0/from/0/pointer")
    );

    assert_eq!(MAX_EXPECTED_COUNT, 100_000);
    for count in [0, 1, 100_000] {
        let contract = parse(&unique(json!({"expected_count": count}))).expect("in range");
        let Assertion::JsonItemsUnique { count: found, .. } = &contract.steps()[3].assertions()[0]
        else {
            panic!("items unique");
        };
        assert_eq!(found, &Some(ItemCount::Literal(count)));
    }
    for count in [
        json!(100_001),
        json!(-1),
        json!(1.5),
        json!(3.0),
        json!("3"),
        json!(null),
        json!([3]),
    ] {
        let found = issues(&unique(json!({"expected_count": count})));
        assert_eq!(
            found,
            at(
                K::ItemCountOutOfRange,
                "/steps/3/assertions/0/expected_count"
            )
        );
    }
    let both =
        unique(json!({"expected_count": 3, "count_from": {"step": "fetch", "pointer": "/total"}}));
    assert_eq!(
        issues(&both),
        at(K::ItemCountChoice, "/steps/3/assertions/0/count_from")
    );
    let forward = unique(json!({"count_from": {"step": "list", "pointer": "/total"}}));
    assert_eq!(
        issues(&forward),
        at(K::ForwardCapture, "/steps/3/assertions/0/count_from/step")
    );
}

#[test]
fn the_other_operators_keep_their_v1_fields_in_v2() {
    let place = "/steps/0/assertions/0";
    for (assertion, field) in [
        (
            json!({"op": "status_is", "expected": 200, "key": "/id"}),
            "key",
        ),
        (
            json!({"op": "status_is", "expected": 200, "expected_count": 1}),
            "expected_count",
        ),
        (
            json!({"op": "json_exists", "pointer": "/id", "count_from": {"step": "create", "pointer": "/n"}}),
            "count_from",
        ),
        (
            json!({"op": "json_equals", "pointer": "/id", "expected": 1, "key": "/id"}),
            "key",
        ),
        (
            json!({"op": "status_is", "expected": 200, "pointer": "/id"}),
            "pointer",
        ),
        (
            json!({"op": "json_exists", "pointer": "/id", "expected": 1}),
            "expected",
        ),
    ] {
        let found = issues(&with(place, assertion));
        assert_eq!(
            found,
            at(K::FieldNotAllowed, &format!("{place}/{field}")),
            "{field}"
        );
    }
    let listed = with(
        "/steps/1/assertions/0",
        json!({"op": "json_equals_capture", "pointer": "/id", "from": [{"step": "create", "pointer": "/id"}]}),
    );
    assert_eq!(
        issues(&listed),
        at(K::WrongType, "/steps/1/assertions/0/from")
    );
    let unknown = with(
        place,
        json!({"op": "json_items_sorted", "pointer": "/data"}),
    );
    assert_eq!(
        issues(&unknown),
        at(K::UnknownOperator, "/steps/0/assertions/0/op")
    );
    assert_eq!(
        issues(&with(place, json!({"op": "status_is", "expected": 99}))),
        at(K::StatusOutOfRange, "/steps/0/assertions/0/expected")
    );
}

// ---------------------------------------------------------------------------
// Issues never echo input
// ---------------------------------------------------------------------------

#[test]
fn v2_issues_are_fixed_text_that_never_repeats_input() {
    let canary = "CANARYvalue9731";
    let mut value = base();
    value["id"] = json!(format!("Bad Id {canary}"));
    value["target"] = json!(canary);
    value["allow_hosts"] = json!([format!("{canary}.Example.com")]);
    value["auth"] = json!({"scheme": canary, "token": {"env": format!("lower_{canary}")}});
    value["allow_headers"] = json!([format!("Bad Header {canary}")]);
    value["steps"][0]["path"] = json!(format!("/v1/{{{canary}}}"));
    value["steps"][0]["headers"] =
        json!([{"name": format!("X {canary}"), "value": format!("a\r\n{canary}")}]);
    value["steps"][0]["form"] =
        json!([{"name": format!("a b {canary}"), "value": format!("x\n{canary}")}]);
    value["steps"][1]["query"] = json!([{"name": canary, "value": format!("sk_test_{canary}")}]);
    value["steps"][2]["json"] = json!({"order": format!("Bearer {canary}")});
    value["steps"][3]["paginate"]["cursor_param"] = json!(format!("a b {canary}"));
    let error = parse(&value).expect_err("invalid everywhere");
    assert!(error.issues().len() >= 10);
    let text = format!("{error}\n{error:?}");
    assert!(!text.contains(canary), "{text}");
    assert!(!text.to_ascii_lowercase().contains("canary"), "{text}");
    for issue in error.issues() {
        let location = issue.location().to_string();
        let safe = |c: char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '/' | '_' | ',');
        assert!(location.chars().all(safe), "{location}");
    }
}

// ---------------------------------------------------------------------------
// json_items_unique: evaluation
// ---------------------------------------------------------------------------

fn page(body: Value) -> Observation {
    Observation {
        status: 200,
        body: ResponseBody::Json(body),
    }
}

fn items_unique(key: &str, from: Vec<Capture>, count: Option<ItemCount>) -> Assertion {
    Assertion::JsonItemsUnique {
        pointer: pointer("/items"),
        key: pointer(key),
        from,
        count,
    }
}

fn failed(reason: FailureReason) -> AssertionOutcome {
    AssertionOutcome::Failed(reason)
}

/// Page 1 is always `a b c` with a total of 5; `second` is page 2.
fn across_two_pages(second: Value, count: Option<ItemCount>) -> AssertionOutcome {
    let mut captures = Captures::new();
    let first = json!({"items": [{"id": "a"}, {"id": "b"}, {"id": "c"}], "total": 5});
    captures.record_passed_step("page1", &ResponseBody::Json(first));
    let assertion = items_unique("/id", vec![capture("page1", "/items")], count);
    evaluate(&assertion, &page(json!({"items": second})), &captures)
}

fn total() -> Option<ItemCount> {
    Some(ItemCount::Capture(capture("page1", "/total")))
}

#[test]
fn duplicates_and_missing_items_across_pages_are_both_caught() {
    let healthy = json!([{"id": "d"}, {"id": "e"}]);
    assert_eq!(
        across_two_pages(healthy.clone(), total()),
        AssertionOutcome::Passed
    );
    assert_eq!(
        across_two_pages(healthy, Some(ItemCount::Literal(5))),
        AssertionOutcome::Passed
    );

    // The regression from docs/scenarios/pagination.md: c twice, d missing.
    let regressed = json!([{"id": "c"}, {"id": "e"}]);
    assert_eq!(
        across_two_pages(regressed.clone(), total()),
        failed(FailureReason::DuplicateItem)
    );
    assert_eq!(
        across_two_pages(regressed, None),
        failed(FailureReason::DuplicateItem)
    );

    let missing = json!([{"id": "e"}]);
    assert_eq!(
        across_two_pages(missing.clone(), total()),
        failed(FailureReason::ItemCountMismatch)
    );
    assert_eq!(across_two_pages(missing, None), AssertionOutcome::Passed);
    let extra = json!([{"id": "d"}, {"id": "e"}, {"id": "f"}]);
    assert_eq!(
        across_two_pages(extra, total()),
        failed(FailureReason::ItemCountMismatch)
    );
    let within_page = json!([{"id": "d"}, {"id": "d"}]);
    assert_eq!(
        across_two_pages(within_page, None),
        failed(FailureReason::DuplicateItem)
    );
}

#[test]
fn item_arrays_and_keys_must_exist() {
    let captures = Captures::new();
    let by_id = items_unique("/id", Vec::new(), None);
    for (body, reason) in [
        (json!({"items": {"id": "a"}}), FailureReason::NotAnArray),
        (json!({"items": "abc"}), FailureReason::NotAnArray),
        (json!({"items": null}), FailureReason::NotAnArray),
        (json!({"other": []}), FailureReason::ValueMissing),
        (
            json!({"items": [{"id": "a"}, {"name": "b"}]}),
            FailureReason::ItemKeyMissing,
        ),
        (
            json!({"items": [{"id": "a"}, "b"]}),
            FailureReason::ItemKeyMissing,
        ),
        // A structural problem is reported even when a duplicate comes first.
        (
            json!({"items": [{"id": "a"}, {"id": "a"}, {"name": "b"}]}),
            FailureReason::ItemKeyMissing,
        ),
    ] {
        assert_eq!(
            evaluate(&by_id, &page(body.clone()), &captures),
            failed(reason),
            "{body}"
        );
    }
    let not_json = Observation {
        status: 200,
        body: ResponseBody::NotJson,
    };
    assert_eq!(
        evaluate(&by_id, &not_json, &captures),
        failed(FailureReason::BodyNotJson)
    );
    assert_eq!(
        evaluate(&by_id, &page(json!({"items": []})), &captures),
        AssertionOutcome::Passed
    );
    // A key that is present but null identifies an item like any other value.
    let nulls = json!({"items": [{"id": null}, {"id": null}]});
    assert_eq!(
        evaluate(&by_id, &page(nulls), &captures),
        failed(FailureReason::DuplicateItem)
    );
}

#[test]
fn item_keys_compare_like_json_equals() {
    let captures = Captures::new();
    let by_id = items_unique("/id", Vec::new(), Some(ItemCount::Literal(3)));
    // Type-sensitive: 1, 1.0 and "1" are three different keys.
    let distinct = json!({"items": [{"id": 1}, {"id": 1.0}, {"id": "1"}]});
    assert_eq!(
        evaluate(&by_id, &page(distinct), &captures),
        AssertionOutcome::Passed
    );

    let by_id = items_unique("/id", Vec::new(), None);
    let same: [Value; 5] = [
        serde_json::from_str(r#"{"items": [{"id": 1.0}, {"id": 1.00}]}"#).expect("JSON"),
        serde_json::from_str(r#"{"items": [{"id": 1e2}, {"id": 100.0}]}"#).expect("JSON"),
        serde_json::from_str(r#"{"items": [{"id": 0.0}, {"id": -0.0}]}"#).expect("JSON"),
        serde_json::from_str(r#"{"items": [{"id": -0}, {"id": 0.0}]}"#).expect("JSON"),
        serde_json::from_str(
            r#"{"items": [{"id": {"a": 1, "b": [0.0]}}, {"id": {"b": [-0.0], "a": 1}}]}"#,
        )
        .expect("JSON"),
    ];
    for body in same {
        assert_eq!(
            evaluate(&by_id, &page(body.clone()), &captures),
            failed(FailureReason::DuplicateItem),
            "{body}"
        );
    }
    let different: [Value; 4] = [
        serde_json::from_str(r#"{"items": [{"id": 0}, {"id": -0}]}"#).expect("JSON"),
        serde_json::from_str(r#"{"items": [{"id": 100}, {"id": 1e2}]}"#).expect("JSON"),
        json!({"items": [{"id": "a"}, {"id": "A"}, {"id": ["a"]}, {"id": {"a": null}}, {"id": null}, {"id": false}]}),
        json!({"items": [{"id": "a,b"}, {"id": ["a", "b"]}, {"id": "[\"a\",\"b\"]"}]}),
    ];
    for body in different {
        assert_eq!(
            evaluate(&by_id, &page(body.clone()), &captures),
            AssertionOutcome::Passed,
            "{body}"
        );
    }
    // The empty key pointer compares whole items.
    let whole = items_unique("", Vec::new(), None);
    let repeated = json!({"items": [{"id": 1, "n": "x"}, {"n": "x", "id": 1}]});
    assert_eq!(
        evaluate(&whole, &page(repeated), &captures),
        failed(FailureReason::DuplicateItem)
    );
    let scalars = json!({"items": ["a", "b", 1, 1.0]});
    assert_eq!(
        evaluate(&whole, &page(scalars), &captures),
        AssertionOutcome::Passed
    );
}

#[test]
fn item_sources_and_counts_use_the_capture_rules() {
    let body = json!({"items": [{"id": "d"}]});
    let empty = Captures::new();
    let from_page1 = items_unique("/id", vec![capture("page1", "/items")], None);
    assert_eq!(
        evaluate(&from_page1, &page(body.clone()), &empty),
        failed(FailureReason::CaptureUnavailable)
    );
    let counted = items_unique(
        "/id",
        Vec::new(),
        Some(ItemCount::Capture(capture("page1", "/total"))),
    );
    assert_eq!(
        evaluate(&counted, &page(body.clone()), &empty),
        failed(FailureReason::CaptureUnavailable)
    );

    let mut captures = Captures::new();
    let first = json!({"items": [{"id": "a"}], "total": 2, "float": 2.0, "text": "2", "negative": -2, "list": "x"});
    captures.record_passed_step("page1", &ResponseBody::Json(first));
    let from_missing = items_unique("/id", vec![capture("page1", "/absent")], None);
    assert_eq!(
        evaluate(&from_missing, &page(body.clone()), &captures),
        failed(FailureReason::CaptureValueMissing)
    );
    let from_scalar = items_unique("/id", vec![capture("page1", "/list")], None);
    assert_eq!(
        evaluate(&from_scalar, &page(body.clone()), &captures),
        failed(FailureReason::NotAnArray)
    );

    let with_count = |raw: &str| {
        let count = Some(ItemCount::Capture(capture("page1", raw)));
        let assertion = items_unique("/id", vec![capture("page1", "/items")], count);
        evaluate(&assertion, &page(body.clone()), &captures)
    };
    assert_eq!(with_count("/total"), AssertionOutcome::Passed);
    assert_eq!(
        with_count("/absent"),
        failed(FailureReason::CaptureValueMissing)
    );
    // A count is a non-negative integer; nothing else can equal one.
    for raw in ["/float", "/text", "/negative", "/items"] {
        assert_eq!(
            with_count(raw),
            failed(FailureReason::ItemCountMismatch),
            "{raw}"
        );
    }
}

#[test]
fn a_paginated_step_is_evaluated_over_all_of_its_pages() {
    let captures = Captures::new();
    let pages =
        |bodies: &[Value]| -> Vec<Observation> { bodies.iter().cloned().map(page).collect() };
    let three = Some(ItemCount::Literal(3));
    let by_id = items_unique("/id", Vec::new(), three);
    let healthy = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": [{"id": "c"}]}),
    ]);
    assert_eq!(
        evaluate_pages(&by_id, &healthy, &captures),
        AssertionOutcome::Passed
    );
    let overlap = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": [{"id": "b"}, {"id": "c"}]}),
    ]);
    assert_eq!(
        evaluate_pages(&by_id, &overlap, &captures),
        failed(FailureReason::DuplicateItem)
    );
    let short = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": []}),
    ]);
    assert_eq!(
        evaluate_pages(&by_id, &short, &captures),
        failed(FailureReason::ItemCountMismatch)
    );
    let broken = pages(&[json!({"items": [{"id": "a"}]}), json!({"error": "x"})]);
    assert_eq!(
        evaluate_pages(&by_id, &broken, &captures),
        failed(FailureReason::ValueMissing)
    );

    // Every other operator must hold on each page.
    let ok = Assertion::StatusIs { expected: 200 };
    let mut second_fails = healthy.clone();
    second_fails[1].status = 500;
    assert_eq!(
        evaluate_pages(&ok, &healthy, &captures),
        AssertionOutcome::Passed
    );
    assert_eq!(
        evaluate_pages(&ok, &second_fails, &captures),
        failed(FailureReason::StatusMismatch)
    );
    // A failing first page is not forgiven by a passing last page.
    let mut first_fails = healthy.clone();
    first_fails[0].status = 500;
    assert_eq!(
        evaluate_pages(&ok, &first_fails, &captures),
        failed(FailureReason::StatusMismatch)
    );
    let last_only = Assertion::JsonEquals {
        pointer: pointer("/items/0/id"),
        expected: json!("c"),
    };
    assert_eq!(
        evaluate_pages(&last_only, &healthy, &captures),
        failed(FailureReason::ValueMismatch)
    );
    let exists = Assertion::JsonExists {
        pointer: pointer("/items/0"),
    };
    assert_eq!(
        evaluate_pages(&exists, &healthy, &captures),
        AssertionOutcome::Passed
    );
    assert_eq!(
        evaluate_pages(&exists, &short, &captures),
        failed(FailureReason::ValueMissing)
    );
    let equals = Assertion::JsonEquals {
        pointer: pointer("/items/0/id"),
        expected: json!("a"),
    };
    assert_eq!(
        evaluate_pages(&equals, &healthy, &captures),
        failed(FailureReason::ValueMismatch)
    );

    // No pages is never a pass, whatever the operator.
    for assertion in [&by_id, &ok, &exists] {
        assert!(matches!(
            evaluate_pages(assertion, &[], &captures),
            AssertionOutcome::Failed(_)
        ));
    }
    // One page through `evaluate_pages` is `evaluate`.
    let single = &healthy[..1];
    let by_id = items_unique("/id", Vec::new(), Some(ItemCount::Literal(2)));
    assert_eq!(
        evaluate_pages(&by_id, single, &captures),
        evaluate(&by_id, &single[0], &captures)
    );
}

/// A list cut short proves a failure it already holds, and nothing else.
#[test]
fn an_unfinished_list_fails_only_on_what_more_pages_could_not_undo() {
    let mut captures = Captures::new();
    let first = json!({"items": [{"id": "z"}], "total": 3, "text": "three", "minus": -1});
    captures.record_passed_step("page1", &ResponseBody::Json(first));
    let pages =
        |bodies: &[Value]| -> Vec<Observation> { bodies.iter().cloned().map(page).collect() };
    let two = pages(&[json!({"items": [{"id": "a"}, {"id": "b"}]})]);
    let literal = |count: u64| items_unique("/id", Vec::new(), Some(ItemCount::Literal(count)));
    let captured = |pointer: &str| {
        let count = Some(ItemCount::Capture(capture("page1", pointer)));
        items_unique("/id", Vec::new(), count)
    };

    // Fewer items than expected: the rest may be on the pages not read. The
    // same pages as a whole list are a wrong count.
    for assertion in [literal(3), literal(100_000), captured("/total")] {
        assert_eq!(
            evaluate_unfinished(&assertion, &two, &captures),
            AssertionOutcome::Passed
        );
        assert_eq!(
            evaluate_pages(&assertion, &two, &captures),
            failed(FailureReason::ItemCountMismatch)
        );
    }
    // Exactly as many as expected so far is no failure either.
    assert_eq!(
        evaluate_unfinished(&literal(2), &two, &captures),
        AssertionOutcome::Passed
    );
    // More than expected already: no later page can take an item back.
    for assertion in [literal(1), literal(0)] {
        assert_eq!(
            evaluate_unfinished(&assertion, &two, &captures),
            failed(FailureReason::ItemCountMismatch)
        );
    }
    let four = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": [{"id": "c"}, {"id": "d"}]}),
    ]);
    assert_eq!(
        evaluate_unfinished(&captured("/total"), &four, &captures),
        failed(FailureReason::ItemCountMismatch)
    );
    // A count that is not a non-negative integer can never be met.
    for pointer in ["/text", "/minus"] {
        assert_eq!(
            evaluate_unfinished(&captured(pointer), &two, &captures),
            failed(FailureReason::ItemCountMismatch),
            "{pointer}"
        );
    }
    assert_eq!(
        evaluate_unfinished(&captured("/absent"), &two, &captures),
        failed(FailureReason::CaptureValueMissing)
    );

    // A repeated item is a fact whatever follows, also across sources.
    let repeated = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": [{"id": "b"}]}),
    ]);
    assert_eq!(
        evaluate_unfinished(&literal(5), &repeated, &captures),
        failed(FailureReason::DuplicateItem)
    );
    let with_source = items_unique("/id", vec![capture("page1", "/items")], None);
    let again = pages(&[json!({"items": [{"id": "z"}]})]);
    assert_eq!(
        evaluate_unfinished(&with_source, &again, &captures),
        failed(FailureReason::DuplicateItem)
    );
    // So is a page that is not a list, or an item without its key.
    for (body, reason) in [
        (json!({"error": "x"}), FailureReason::ValueMissing),
        (json!({"items": {"id": "a"}}), FailureReason::NotAnArray),
        (
            json!({"items": [{"name": "a"}]}),
            FailureReason::ItemKeyMissing,
        ),
    ] {
        let broken = pages(&[json!({"items": [{"id": "a"}]}), body]);
        assert_eq!(
            evaluate_unfinished(&literal(5), &broken, &captures),
            failed(reason)
        );
    }

    // Every other operator holds or fails on the pages read, as on a whole list.
    let ok = Assertion::StatusIs { expected: 200 };
    let mut second_fails = four.clone();
    second_fails[1].status = 500;
    let mut first_fails = four.clone();
    first_fails[0].status = 500;
    let exists = Assertion::JsonExists {
        pointer: pointer("/items/1"),
    };
    let short = pages(&[
        json!({"items": [{"id": "a"}, {"id": "b"}]}),
        json!({"items": [{"id": "c"}]}),
    ]);
    for (assertion, list) in [
        (&ok, &four),
        (&ok, &second_fails),
        (&ok, &first_fails),
        (&exists, &four),
        (&exists, &short),
    ] {
        assert_eq!(
            evaluate_unfinished(assertion, list, &captures),
            evaluate_pages(assertion, list, &captures)
        );
    }
    assert_eq!(
        evaluate_unfinished(&ok, &second_fails, &captures),
        failed(FailureReason::StatusMismatch)
    );
    assert_eq!(
        evaluate_unfinished(&exists, &short, &captures),
        failed(FailureReason::ValueMissing)
    );
    // Without a count the two evaluations agree on every list.
    let no_count = items_unique("/id", Vec::new(), None);
    for list in [&two, &four, &repeated] {
        assert_eq!(
            evaluate_unfinished(&no_count, list, &captures),
            evaluate_pages(&no_count, list, &captures)
        );
    }
    // No pages is never anything but a failure.
    assert!(matches!(
        evaluate_unfinished(&literal(0), &[], &captures),
        AssertionOutcome::Failed(_)
    ));
}

/// Every reason an assertion can fail with, word for word as
/// docs/result-format.md lists them: the six of format v1 and the four that
/// `json_items_unique` added.
#[test]
fn every_failure_reason_is_a_fixed_sanitized_message() {
    let reasons = [
        (
            FailureReason::StatusMismatch,
            "response status differs from the expected status",
        ),
        (
            FailureReason::BodyNotJson,
            "response body is not valid JSON",
        ),
        (
            FailureReason::ValueMissing,
            "no value exists at the pointer",
        ),
        (
            FailureReason::ValueMismatch,
            "value differs from the expected value",
        ),
        (
            FailureReason::CaptureUnavailable,
            "the referenced step has no captured JSON body",
        ),
        (
            FailureReason::CaptureValueMissing,
            "no value exists at the capture pointer",
        ),
        (FailureReason::NotAnArray, "value is not an array"),
        (
            FailureReason::ItemKeyMissing,
            "an item has no value at the key pointer",
        ),
        (
            FailureReason::DuplicateItem,
            "an item appears more than once",
        ),
        (
            FailureReason::ItemCountMismatch,
            "item count differs from the expected count",
        ),
    ];
    for (reason, message) in reasons {
        assert_eq!(reason.message(), message);
        assert_eq!(reason.to_string(), message);
        assert!(!message.bytes().any(|b| b.is_ascii_digit()));
    }
}

#[test]
fn operators_lists_the_name_of_every_assertion_once() {
    // The match is exhaustive: a new operator does not compile until it has
    // a place here, and the list must then hold its name at that place.
    let position = |assertion: &Assertion| match assertion {
        Assertion::StatusIs { .. } => 0,
        Assertion::JsonEquals { .. } => 1,
        Assertion::JsonExists { .. } => 2,
        Assertion::JsonEqualsCapture { .. } => 3,
        Assertion::JsonItemsUnique { .. } => 4,
    };
    let contract = json!({
        "version": 2, "id": "every-operator", "target": "local-demo",
        "steps": [
            {"id": "first", "method": "GET", "path": "/items",
             "assertions": [{"op": "status_is", "expected": 200}]},
            {"id": "second", "method": "GET", "path": "/items",
             "assertions": [
                {"op": "status_is", "expected": 200},
                {"op": "json_equals", "pointer": "/a", "expected": 1},
                {"op": "json_exists", "pointer": "/a"},
                {"op": "json_equals_capture", "pointer": "/a",
                 "from": {"step": "first", "pointer": "/a"}},
                {"op": "json_items_unique", "pointer": "/items", "key": "/id"}]}],
    });
    let contract = parse_versioned(contract.to_string().as_bytes()).expect("valid");
    let assertions = contract.steps()[1].assertions();
    assert_eq!(assertions.len(), Assertion::OPERATORS.len());
    for (index, assertion) in assertions.iter().enumerate() {
        assert_eq!(position(assertion), index);
        assert_eq!(Assertion::OPERATORS[index], assertion.operator());
    }
    let mut distinct = Assertion::OPERATORS.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), Assertion::OPERATORS.len());
}
