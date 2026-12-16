//! Integration tests for contract format v1 through the public crate API.
//!
//! Inputs are fake, local fixtures. The contract crate has no transport, so
//! every check here is pure: parse, validate and evaluate in memory.

use invariant_contract::assertions::{
    evaluate, AssertionOutcome, Captures, FailureReason, Observation, ResponseBody,
};
use invariant_contract::pointer::{PointerError, MAX_POINTER_BYTES};
use invariant_contract::validation::{
    is_slug, is_valid_path, Assertion, Capture, Location, Method, Step, MAX_ASSERTIONS,
    MAX_CONTRACT_BYTES, MAX_ISSUES, MAX_PATH_BYTES, MAX_SLUG_BYTES, MAX_STEPS,
};
use invariant_contract::{parse_contract, Contract, IssueKind as K, JsonPointer, ValidationError};
use serde_json::{json, Value};

const EXAMPLE: &str = include_str!("../../../examples/invoice.contract.json");
const INVALID: &str = include_str!("../../../examples/fixtures/invalid.json");
const PASSED: AssertionOutcome = AssertionOutcome::Passed;

const NUMERIC: &str = r#"{"version": 1, "id": "numbers", "target": "local-demo", "steps": [
  {"id": "check", "method": "GET", "path": "/numbers", "assertions": [
    {"op": "json_equals", "pointer": "/n", "expected": 1},
    {"op": "json_equals", "pointer": "/n", "expected": 1.0},
    {"op": "json_equals", "pointer": "/n", "expected": 1e2},
    {"op": "json_equals", "pointer": "/n", "expected": 18446744073709551615},
    {"op": "json_equals", "pointer": "/n", "expected": "1"}
  ]}]}"#;

const STRUCTURE: &str = r#"{"version": 1, "id": "structure", "target": "local-demo", "steps": [
  {"id": "check", "method": "GET", "path": "/structure", "assertions": [
    {"op": "json_equals", "pointer": "/o", "expected": {"b": 2, "a": 1}},
    {"op": "json_equals", "pointer": "/l", "expected": [1, 2]},
    {"op": "json_equals", "pointer": "", "expected": {"l": [1, 2], "o": {"a": 1, "b": 2}}}
  ]}]}"#;

const POSITIONAL: &str = r#"[1, "ping", "local-demo", [{"id": "get", "method": "GET",
  "path": "/", "assertions": [{"op": "status_is", "expected": 200}]}]]"#;

fn failed(reason: FailureReason) -> AssertionOutcome {
    AssertionOutcome::Failed(reason)
}

fn example() -> Value {
    serde_json::from_str(EXAMPLE).expect("example file is JSON")
}

fn parse_value(value: &Value) -> Result<Contract, ValidationError> {
    let bytes = serde_json::to_vec(value).expect("serializable");
    parse_contract(&bytes)
}

fn issues_of(result: Result<Contract, ValidationError>) -> Vec<(K, Location)> {
    let Err(error) = result else {
        return Vec::new();
    };
    let pairs = error.issues().iter();
    pairs
        .map(|issue| (issue.kind(), issue.location().clone()))
        .collect()
}

fn issues(value: &Value) -> Vec<(K, Location)> {
    issues_of(parse_value(value))
}

fn kinds(value: &Value) -> Vec<K> {
    let found = issues(value);
    found.into_iter().map(|(kind, _)| kind).collect()
}

fn kinds_of_bytes(bytes: &[u8]) -> Vec<K> {
    let found = issues_of(parse_contract(bytes));
    found.into_iter().map(|(kind, _)| kind).collect()
}

fn field(path: &str) -> Location {
    Location::Field(path.to_owned())
}

#[track_caller]
fn assert_valid(value: &Value) {
    let found = issues(value);
    assert!(found.is_empty(), "unexpected issues: {found:?}");
}

#[track_caller]
fn assert_single(value: &Value, kind: K, path: &str) {
    assert_eq!(issues(value), [(kind, field(path))]);
}

fn with(pointer: &str, replacement: Value) -> Value {
    let mut value = example();
    *value.pointer_mut(pointer).expect("pointer exists") = replacement;
    value
}

fn without(pointer: &str, key: &str) -> Value {
    let mut value = example();
    let object = value.pointer_mut(pointer).and_then(Value::as_object_mut);
    object.expect("object exists").remove(key);
    value
}

fn pointer(raw: &str) -> JsonPointer {
    JsonPointer::parse(raw).expect("valid pointer")
}

fn status(expected: Value) -> Value {
    json!({"op": "status_is", "expected": expected})
}

fn capture_from(step: &str) -> Value {
    let from = json!({"step": step, "pointer": "/id"});
    json!({"op": "json_equals_capture", "pointer": "/id", "from": from})
}

fn get_step(id: &str, assertions: Vec<Value>) -> Value {
    json!({"id": id, "method": "GET", "path": "/invoices/demo", "assertions": assertions})
}

fn contract_with(steps: Vec<Value>) -> Value {
    json!({"version": 1, "id": "generated", "target": "local-demo", "steps": steps})
}

fn numbered_steps(count: usize) -> Value {
    let steps = (0..count).map(|i| get_step(&format!("s{i}"), vec![status(json!(200))]));
    contract_with(steps.collect())
}

fn observe(status: u16, body: &str) -> Observation {
    let body = ResponseBody::from_bytes(body.as_bytes());
    Observation { status, body }
}

fn outcomes(step: &Step, observation: &Observation, captures: &Captures) -> Vec<AssertionOutcome> {
    let assertions = step.assertions().iter();
    assertions
        .map(|assertion| evaluate(assertion, observation, captures))
        .collect()
}

#[test]
fn spec_limits_are_the_documented_constants() {
    assert_eq!(MAX_CONTRACT_BYTES, 65536);
    assert_eq!(MAX_STEPS, 10);
    assert_eq!(MAX_ASSERTIONS, 20);
    assert_eq!(MAX_SLUG_BYTES, 64);
    assert_eq!(MAX_ISSUES, 32);
}

#[test]
fn example_file_is_a_valid_contract() {
    assert!(EXAMPLE.len() < MAX_CONTRACT_BYTES);
    let contract = parse_contract(EXAMPLE.as_bytes()).expect("example is valid");
    assert_eq!(contract.id(), "invoice-roundtrip");
    assert_eq!(contract.version(), 1);
    assert_eq!(contract.target(), "local-demo");
    let steps = contract.steps();
    let ids: Vec<&str> = steps.iter().map(Step::id).collect();
    assert_eq!(ids, ["create", "retrieve"]);
    assert_eq!(steps[0].method(), Method::Post);
    assert_eq!(steps[0].path(), "/invoices");
    let body = json!({"amount_minor": 1000, "currency": "usd"});
    assert_eq!(steps[0].json(), Some(&body));
    assert_eq!(steps[1].method(), Method::Get);
    assert_eq!(steps[1].path(), "/invoices/demo");
    assert_eq!(steps[1].json(), None);
    assert_eq!(steps[0].assertions().len(), 3);
    assert_eq!(steps[1].assertions().len(), 3);
    let status_ok = Assertion::StatusIs { expected: 200 };
    assert_eq!(steps[0].assertions()[0], status_ok);
    assert_eq!(steps[1].assertions()[0], status_ok);
    let from = Capture {
        step: "create".to_owned(),
        pointer: pointer("/id"),
    };
    let capture = Assertion::JsonEqualsCapture {
        pointer: pointer("/id"),
        from,
    };
    assert_eq!(steps[1].assertions()[2], capture);
}

#[test]
fn example_file_matches_the_spec_example() {
    let spec = json!({
        "version": 1,
        "id": "invoice-roundtrip",
        "target": "local-demo",
        "steps": [
            {
                "id": "create",
                "method": "POST",
                "path": "/invoices",
                "json": {"amount_minor": 1000, "currency": "usd"},
                "assertions": [
                    {"op": "status_is", "expected": 200},
                    {"op": "json_equals", "pointer": "/amount_minor", "expected": 1000},
                    {"op": "json_equals", "pointer": "/currency", "expected": "usd"}
                ]
            },
            {
                "id": "retrieve",
                "method": "GET",
                "path": "/invoices/demo",
                "assertions": [
                    {"op": "status_is", "expected": 200},
                    {"op": "json_equals_capture", "pointer": "/amount_minor",
                     "from": {"step": "create", "pointer": "/amount_minor"}},
                    {"op": "json_equals_capture", "pointer": "/id",
                     "from": {"step": "create", "pointer": "/id"}}
                ]
            }
        ]
    });
    assert_eq!(example(), spec);
}

#[test]
fn invalid_fixture_reports_duplicate_ids_before_per_step_issues() {
    let error = parse_contract(INVALID.as_bytes()).unwrap_err();
    let expected = [
        (K::InvalidTarget, "/target"),
        (K::DuplicateStepId, "/steps/1/id"),
        (K::UnsupportedMethod, "/steps/0/method"),
        (K::InvalidPath, "/steps/0/path"),
        (K::StatusOutOfRange, "/steps/0/assertions/0/expected"),
        (K::InvalidPointer, "/steps/1/assertions/0/pointer"),
        (K::InvalidPointer, "/steps/1/assertions/0/from/pointer"),
        (K::ForwardCapture, "/steps/1/assertions/0/from/step"),
        (K::FieldNotAllowed, "/steps/2/assertions/0/from"),
    ];
    let wanted: Vec<(K, Location)> = expected
        .iter()
        .map(|(kind, path)| (*kind, field(path)))
        .collect();
    assert_eq!(issues_of(Err(error.clone())), wanted);
    assert!(!error.truncated());
    let text = error.to_string();
    assert!(!text.to_lowercase().contains("canary"));
    assert!(!text.contains("ghost"));
    assert!(!text.contains("PUT"));
    assert!(!text.contains("700"));
    assert!(!text.contains("amount_minor"));
}

#[test]
fn validation_is_deterministic() {
    let first = parse_contract(INVALID.as_bytes()).unwrap_err();
    let second = parse_contract(INVALID.as_bytes()).unwrap_err();
    assert_eq!(first, second);
    assert_eq!(first.to_string(), second.to_string());
    let a = parse_contract(EXAMPLE.as_bytes()).expect("valid");
    let b = parse_contract(EXAMPLE.as_bytes()).expect("valid");
    assert_eq!(a, b);
}

#[test]
fn unknown_fields_are_rejected_at_every_level() {
    let mut top = example();
    top["extra"] = json!(true);
    let mut step = example();
    step["steps"][0]["headers"] = json!({"x": "y"});
    let mut assertion = example();
    assertion["steps"][0]["assertions"][0]["regex"] = json!(".*");
    let mut capture = example();
    capture["steps"][1]["assertions"][1]["from"]["origin"] = json!("x");
    for value in [top, step, assertion, capture] {
        let found = issues(&value);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, K::UnknownField);
        assert!(matches!(found[0].1, Location::Position { .. }));
    }
}

#[test]
fn schema_objects_reject_positional_arrays_and_null_operator_fields() {
    let top = issues_of(parse_contract(POSITIONAL.as_bytes()));
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].0, K::WrongType);
    assert!(matches!(top[0].1, Location::Position { .. }));
    let step = json!(["retrieve", "GET", "/invoices/demo", [status(json!(200))]]);
    let nested = [
        with("/steps/1", step),
        with("/steps/0/assertions/0", json!(["status_is", 200])),
        with(
            "/steps/1/assertions/1/from",
            json!(["create", "/amount_minor"]),
        ),
    ];
    for value in nested {
        let found = issues(&value);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, K::WrongType);
        assert!(matches!(found[0].1, Location::Position { .. }));
    }
    let null_fields = [
        json!({"op": "status_is", "expected": 200, "pointer": null}),
        json!({"op": "status_is", "expected": 200, "from": null}),
        json!({"op": "json_exists", "pointer": "/id", "from": null}),
        json!({"op": "json_equals", "pointer": "/id", "expected": 1, "from": null}),
        json!({"op": "json_exists", "pointer": null}),
    ];
    for assertion in null_fields {
        let value = with("/steps/0/assertions/1", assertion);
        assert_eq!(kinds(&value), [K::WrongType]);
    }
}

#[test]
fn duplicate_fields_are_rejected() {
    let top = br#"{"version": 1, "version": 1, "id": "a", "target": "local-demo", "steps": []}"#;
    assert_eq!(kinds_of_bytes(top), [K::DuplicateField]);
    let step = EXAMPLE.replacen(
        "\"method\": \"GET\"",
        "\"method\": \"GET\", \"method\": \"GET\"",
        1,
    );
    assert_ne!(step, EXAMPLE);
    assert_eq!(kinds_of_bytes(step.as_bytes()), [K::DuplicateField]);
}

#[test]
fn duplicate_step_ids_are_rejected_even_when_not_adjacent() {
    let ok = || vec![status(json!(200))];
    let spaced = contract_with(vec![
        get_step("a", ok()),
        get_step("b", ok()),
        get_step("a", ok()),
    ]);
    assert_single(&spaced, K::DuplicateStepId, "/steps/2/id");
    let triple = contract_with(vec![
        get_step("a", ok()),
        get_step("a", ok()),
        get_step("a", ok()),
    ]);
    let expected = [
        (K::DuplicateStepId, field("/steps/1/id")),
        (K::DuplicateStepId, field("/steps/2/id")),
    ];
    assert_eq!(issues(&triple), expected);
}

#[test]
fn captures_must_refer_to_earlier_steps() {
    let ok = || vec![status(json!(200))];
    let location = "/steps/0/assertions/0/from/step";
    let forward = contract_with(vec![
        get_step("first", vec![capture_from("second")]),
        get_step("second", ok()),
    ]);
    assert_single(&forward, K::ForwardCapture, location);
    let own = contract_with(vec![get_step("only", vec![capture_from("only")])]);
    assert_single(&own, K::ForwardCapture, location);
    let cycle = contract_with(vec![
        get_step("a", vec![capture_from("b")]),
        get_step("b", vec![capture_from("a")]),
    ]);
    assert_single(&cycle, K::ForwardCapture, location);
    let unknown = contract_with(vec![
        get_step("a", ok()),
        get_step("b", vec![capture_from("c")]),
    ]);
    assert_single(
        &unknown,
        K::UnknownCaptureStep,
        "/steps/1/assertions/0/from/step",
    );
    let miscased = contract_with(vec![
        get_step("a", ok()),
        get_step("b", vec![capture_from("A")]),
    ]);
    assert_single(
        &miscased,
        K::UnknownCaptureStep,
        "/steps/1/assertions/0/from/step",
    );
    let backward = contract_with(vec![
        get_step("a", ok()),
        get_step("b", vec![capture_from("a")]),
    ]);
    let contract = parse_value(&backward).expect("backward capture is valid");
    let from = Capture {
        step: "a".to_owned(),
        pointer: pointer("/id"),
    };
    let expected = Assertion::JsonEqualsCapture {
        pointer: pointer("/id"),
        from,
    };
    assert_eq!(contract.steps()[1].assertions()[0], expected);
}

#[test]
fn missing_and_null_are_distinct_in_contracts() {
    let null_expected = with("/steps/0/assertions/1/expected", Value::Null);
    let contract = parse_value(&null_expected).expect("null literal is valid");
    let expected = Assertion::JsonEquals {
        pointer: pointer("/amount_minor"),
        expected: Value::Null,
    };
    assert_eq!(contract.steps()[0].assertions()[1], expected);
    let missing = without("/steps/0/assertions/1", "expected");
    let location = "/steps/0/assertions/1/expected";
    assert_single(&missing, K::MissingOperatorField, location);
    let exists = json!({"op": "json_exists", "pointer": "/id", "expected": null});
    let exists = with("/steps/0/assertions/1", exists);
    assert_single(&exists, K::FieldNotAllowed, location);
    let no_pointer = with("/steps/0/assertions/1", json!({"op": "json_exists"}));
    let pointer_path = "/steps/0/assertions/1/pointer";
    assert_single(&no_pointer, K::MissingOperatorField, pointer_path);
    let null_status = with("/steps/0/assertions/0/expected", Value::Null);
    let status_path = "/steps/0/assertions/0/expected";
    assert_single(&null_status, K::StatusOutOfRange, status_path);
    assert_eq!(kinds(&without("", "id")), [K::MissingField]);
    assert_eq!(kinds(&with("/id", Value::Null)), [K::WrongType]);
    let null_pointer = with("/steps/0/assertions/1/pointer", Value::Null);
    assert!(parse_value(&null_pointer).is_err());
    let null_from = with("/steps/1/assertions/1/from", Value::Null);
    assert!(parse_value(&null_from).is_err());
}

#[test]
fn missing_and_null_are_distinct_in_responses() {
    let document = json!({"n": null});
    assert_eq!(pointer("/n").resolve(&document), Some(&Value::Null));
    assert_eq!(pointer("/absent").resolve(&document), None);
    assert_eq!(pointer("/n/deeper").resolve(&document), None);
    let body = observe(200, r#"{"n": null}"#);
    let captures = Captures::new();
    let exists = Assertion::JsonExists {
        pointer: pointer("/n"),
    };
    assert_eq!(evaluate(&exists, &body, &captures), PASSED);
    let absent = Assertion::JsonExists {
        pointer: pointer("/absent"),
    };
    let missing = failed(FailureReason::ValueMissing);
    assert_eq!(evaluate(&absent, &body, &captures), missing);
    let null_equals = Assertion::JsonEquals {
        pointer: pointer("/absent"),
        expected: Value::Null,
    };
    assert_eq!(evaluate(&null_equals, &body, &captures), missing);
}

#[test]
fn escaped_pointers_select_literal_keys() {
    let assertion = json!({"op": "json_equals", "pointer": "/a~1b/m~0n", "expected": 5});
    let value = with("/steps/0/assertions/1", assertion);
    let contract = parse_value(&value).expect("escaped pointer is valid");
    let parsed = &contract.steps()[0].assertions()[1];
    let selected = parsed.pointer().expect("json assertion has a pointer");
    assert_eq!(selected.as_str(), "/a~1b/m~0n");
    assert_eq!(selected.parts(), ["a/b", "m~n"]);
    let body = observe(200, r#"{"a/b": {"m~n": 5}, "a": {"b": 6}}"#);
    assert_eq!(evaluate(parsed, &body, &Captures::new()), PASSED);
    let document = json!({"a/b": 5, "a": {"b": 6}, "~1": 7, "": 8});
    assert_eq!(pointer("/a/b").resolve(&document), Some(&json!(6)));
    assert_eq!(pointer("/~01").parts(), ["~1"]);
    assert_eq!(pointer("/~01").resolve(&document), Some(&json!(7)));
    assert_eq!(pointer("/").resolve(&document), Some(&json!(8)));
    assert_eq!(pointer("").resolve(&document), Some(&document));
}

#[test]
fn malformed_pointers_are_rejected_in_contracts() {
    for raw in [
        "amount_minor",
        "#/amount_minor",
        " /a",
        "/a~",
        "/a~2",
        "/~a",
    ] {
        let value = with("/steps/0/assertions/1/pointer", json!(raw));
        assert_single(&value, K::InvalidPointer, "/steps/0/assertions/1/pointer");
        let source = with("/steps/1/assertions/1/from/pointer", json!(raw));
        let location = "/steps/1/assertions/1/from/pointer";
        assert_single(&source, K::InvalidPointer, location);
    }
    let missing = PointerError::MissingLeadingSlash;
    assert_eq!(JsonPointer::parse("amount"), Err(missing));
    assert_eq!(JsonPointer::parse("/a~2"), Err(PointerError::InvalidEscape));
}

#[test]
fn pointer_length_limit_is_inclusive() {
    let max = format!("/{}", "a".repeat(MAX_POINTER_BYTES - 1));
    let over = format!("/{}", "a".repeat(MAX_POINTER_BYTES));
    assert!(JsonPointer::parse(&max).is_ok());
    assert_eq!(JsonPointer::parse(&over), Err(PointerError::TooLong));
    assert_valid(&with("/steps/0/assertions/1/pointer", json!(max)));
    let value = with("/steps/0/assertions/1/pointer", json!(over));
    assert_single(&value, K::InvalidPointer, "/steps/0/assertions/1/pointer");
}

#[test]
fn size_limit_is_inclusive_and_checked_before_parsing() {
    let mut bytes = EXAMPLE.as_bytes().to_vec();
    bytes.resize(MAX_CONTRACT_BYTES, b' ');
    assert!(parse_contract(&bytes).is_ok());
    bytes.push(b' ');
    let error = parse_contract(&bytes).unwrap_err();
    assert_eq!(error.issues().len(), 1);
    assert_eq!(error.issues()[0].kind(), K::TooLarge);
    assert_eq!(error.issues()[0].location(), &Location::Document);
    let garbage = vec![b'x'; MAX_CONTRACT_BYTES + 1];
    assert_eq!(kinds_of_bytes(&garbage), [K::TooLarge]);
}

#[test]
fn step_count_limits_are_inclusive() {
    assert_valid(&numbered_steps(1));
    assert_valid(&numbered_steps(MAX_STEPS));
    assert_single(&numbered_steps(MAX_STEPS + 1), K::StepCount, "/steps");
    assert_single(&numbered_steps(0), K::StepCount, "/steps");
}

#[test]
fn assertion_count_limits_are_inclusive() {
    let path = "/steps/0/assertions";
    let max = vec![status(json!(200)); MAX_ASSERTIONS];
    assert_valid(&with(path, Value::Array(max)));
    let over = vec![status(json!(200)); MAX_ASSERTIONS + 1];
    assert_single(&with(path, Value::Array(over)), K::AssertionCount, path);
    assert_single(&with(path, json!([])), K::AssertionCount, path);
}

#[test]
fn slug_limits_and_pattern_are_enforced() {
    let max = "a".repeat(MAX_SLUG_BYTES);
    let over = "a".repeat(MAX_SLUG_BYTES + 1);
    assert!(is_slug(&max));
    assert!(!is_slug(&over));
    assert_valid(&with("/id", json!(max.clone())));
    assert_valid(&with("/steps/1/id", json!(max)));
    assert_single(&with("/id", json!(over.clone())), K::InvalidSlug, "/id");
    let step = with("/steps/1/id", json!(over));
    assert_single(&step, K::InvalidSlug, "/steps/1/id");
    for bad in ["", "Invoice", "1abc", "-a", "_a", "a.b", "a b", "caf\u{e9}"] {
        assert!(!is_slug(bad));
        assert_single(&with("/id", json!(bad)), K::InvalidSlug, "/id");
    }
    for good in ["a", "a1", "a-b_c", "z9-"] {
        assert!(is_slug(good));
    }
}

#[test]
fn version_and_target_are_exact() {
    for version in [json!(2), json!(0)] {
        assert_single(
            &with("/version", version),
            K::UnsupportedVersion,
            "/version",
        );
    }
    for version in [json!(1.0), json!("1"), json!(-1), Value::Null, json!(true)] {
        assert_eq!(kinds(&with("/version", version)), [K::WrongType]);
    }
    for target in ["production", "LOCAL-DEMO", "local-demo ", ""] {
        let value = with("/target", json!(target));
        assert_single(&value, K::InvalidTarget, "/target");
    }
}

#[test]
fn only_get_and_post_are_supported() {
    let path = "/steps/1/method";
    for method in [
        "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "get", "Post", "", " GET",
    ] {
        assert_single(&with(path, json!(method)), K::UnsupportedMethod, path);
    }
    assert_valid(&with(path, json!("POST")));
    assert_eq!(kinds(&with(path, json!(1))), [K::WrongType]);
}

#[test]
fn json_body_is_only_allowed_for_post() {
    let get_with_body = with("/steps/0/method", json!("GET"));
    assert_single(&get_with_body, K::BodyNotAllowed, "/steps/0/json");
    let mut null_body = example();
    null_body["steps"][1]["json"] = Value::Null;
    assert_single(&null_body, K::BodyNotAllowed, "/steps/1/json");
    assert_valid(&without("/steps/0", "json"));
}

#[test]
fn paths_are_literal_and_relative() {
    let max = format!("/{}", "a".repeat(MAX_PATH_BYTES - 1));
    let over = format!("/{}", "a".repeat(MAX_PATH_BYTES));
    let bad = [
        "invoices",
        "",
        " /invoices",
        "//evil.example/x",
        "http://127.0.0.1:8089/x",
        "/invoices?id=1",
        "/invoices#top",
        "/a/../b",
        "/../b",
        "/./a",
        "/a/.",
        "/a/..",
        "/a//b",
        "/a%2Fb",
        "/%2e%2e/b",
        "/a b",
        "/a\\b",
        "/a\tb",
        "/a@b",
        "/a:b",
        "/caf\u{e9}",
        over.as_str(),
    ];
    for path in bad {
        assert!(!is_valid_path(path));
        let value = with("/steps/0/path", json!(path));
        assert_single(&value, K::InvalidPath, "/steps/0/path");
    }
    let good = [
        "/",
        "/invoices",
        "/invoices/",
        "/invoices/demo",
        "/v1/a-b_c.d~e",
    ];
    for path in good.into_iter().chain([max.as_str()]) {
        assert!(is_valid_path(path));
        assert_valid(&with("/steps/0/path", json!(path)));
    }
}

#[test]
fn status_codes_are_integers_from_100_to_599() {
    let path = "/steps/0/assertions/0/expected";
    for code in [100, 200, 599] {
        assert_valid(&with(path, json!(code)));
    }
    let bad = [
        json!(99),
        json!(600),
        json!(0),
        json!(-200),
        json!(65736),
        json!(200.0),
        json!(2e2),
        json!("200"),
        json!(true),
        json!([200]),
    ];
    for code in bad {
        assert_single(&with(path, code), K::StatusOutOfRange, path);
    }
}

#[test]
fn malformed_json_is_rejected() {
    assert_eq!(kinds_of_bytes(b""), [K::Syntax]);
    assert_eq!(kinds_of_bytes(b"{"), [K::Syntax]);
    assert_eq!(kinds_of_bytes(b"{\"version\": 1,}"), [K::Syntax]);
    assert_eq!(kinds_of_bytes(&[0xff, 0xfe, 0x00]), [K::Syntax]);
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(EXAMPLE.as_bytes());
    assert_eq!(kinds_of_bytes(&bom), [K::Syntax]);
    let trailing = format!("{EXAMPLE} {{}}");
    assert_eq!(kinds_of_bytes(trailing.as_bytes()), [K::Syntax]);
    assert_eq!(kinds_of_bytes(b"[]"), [K::WrongType]);
    assert_eq!(kinds_of_bytes(b"null"), [K::WrongType]);
}

#[test]
fn json_nesting_depth_is_bounded() {
    let nested = |depth: usize| {
        let mut value = json!([]);
        for _ in 0..depth {
            value = Value::Array(vec![value]);
        }
        value
    };
    assert_valid(&with("/steps/0/json", nested(50)));
    assert_eq!(kinds(&with("/steps/0/json", nested(200))), [K::Syntax]);
}

#[test]
fn issue_list_is_capped_and_marked_truncated() {
    let bad = || vec![status(json!(700)); MAX_ASSERTIONS];
    let steps = (0..MAX_STEPS).map(|i| get_step(&format!("s{i}"), bad()));
    let error = parse_value(&contract_with(steps.collect())).unwrap_err();
    assert_eq!(error.issues().len(), MAX_ISSUES);
    assert!(error.truncated());
    let all_status = error
        .issues()
        .iter()
        .all(|i| i.kind() == K::StatusOutOfRange);
    assert!(all_status);
    let first = field("/steps/0/assertions/0/expected");
    assert_eq!(error.issues()[0].location(), &first);
    let last = field("/steps/1/assertions/11/expected");
    assert_eq!(error.issues()[MAX_ISSUES - 1].location(), &last);
}

#[test]
fn validation_errors_never_echo_input() {
    let mut cases = vec![
        with("/target", json!("canary-target")),
        with("/id", json!("Canary")),
        with("/steps/0/method", json!("CANARY")),
        with("/steps/0/path", json!("/canary/../x")),
        with("/steps/0/path", json!(["canary"])),
        with("/steps/0/assertions/0/op", json!("canary_op")),
        with("/steps/0/assertions/0/expected", json!("canary")),
        with("/steps/0/assertions/1/pointer", json!("canary")),
        with("/steps/1/assertions/1/from/step", json!("canary")),
    ];
    let mut unknown = example();
    unknown["canary_field"] = json!("canary-value");
    cases.push(unknown);
    for case in &cases {
        let error = parse_value(case).unwrap_err();
        let display = error.to_string().to_lowercase();
        let debug = format!("{error:?}").to_lowercase();
        assert!(!display.contains("canary"), "echoed: {display}");
        assert!(!debug.contains("canary"), "echoed: {debug}");
    }
}

#[test]
fn numeric_equality_follows_serde_json_representation() {
    let contract = parse_contract(NUMERIC.as_bytes()).expect("numeric contract is valid");
    let assertions = contract.steps()[0].assertions();
    let captures = Captures::new();
    let check =
        |index: usize, body: &str| evaluate(&assertions[index], &observe(200, body), &captures);
    let mismatch = failed(FailureReason::ValueMismatch);
    assert_eq!(check(0, r#"{"n": 1}"#), PASSED);
    assert_eq!(check(0, r#"{"n": 1.0}"#), mismatch);
    assert_eq!(check(0, r#"{"n": "1"}"#), mismatch);
    assert_eq!(check(0, r#"{"n": true}"#), mismatch);
    assert_eq!(check(1, r#"{"n": 1.00}"#), PASSED);
    assert_eq!(check(1, r#"{"n": 1e0}"#), PASSED);
    assert_eq!(check(1, r#"{"n": 1}"#), mismatch);
    assert_eq!(check(2, r#"{"n": 100.0}"#), PASSED);
    assert_eq!(check(2, r#"{"n": 100}"#), mismatch);
    assert_eq!(check(3, r#"{"n": 18446744073709551615}"#), PASSED);
    assert_eq!(check(3, r#"{"n": 18446744073709551616}"#), mismatch);
    assert_eq!(check(4, r#"{"n": "1"}"#), PASSED);
    assert_eq!(check(4, r#"{"n": 1}"#), mismatch);
}

#[test]
fn objects_ignore_key_order_and_arrays_keep_order() {
    let contract = parse_contract(STRUCTURE.as_bytes()).expect("structure contract is valid");
    let step = &contract.steps()[0];
    let captures = Captures::new();
    let ordered = observe(200, r#"{"o": {"a": 1, "b": 2}, "l": [1, 2]}"#);
    assert_eq!(outcomes(step, &ordered, &captures), [PASSED; 3]);
    let reversed = observe(200, r#"{"l": [2, 1], "o": {"a": 1, "b": 2}}"#);
    let mismatch = failed(FailureReason::ValueMismatch);
    assert_eq!(
        outcomes(step, &reversed, &captures),
        [PASSED, mismatch, mismatch]
    );
    let extra = observe(200, r#"{"o": {"a": 1, "b": 2, "c": 3}, "l": [1, 2]}"#);
    assert_eq!(
        outcomes(step, &extra, &captures),
        [mismatch, PASSED, mismatch]
    );
}

#[test]
fn example_detects_semantic_regression_with_same_status_and_shape() {
    let contract = parse_contract(EXAMPLE.as_bytes()).expect("example is valid");
    let [create, retrieve] = contract.steps() else {
        panic!("example has two steps");
    };
    let body = r#"{"id": "inv_demo", "amount_minor": 1000, "currency": "usd"}"#;
    let created = observe(200, body);
    let mut captures = Captures::new();
    assert_eq!(outcomes(create, &created, &captures), [PASSED; 3]);
    captures.record_passed_step(create.id(), &created.body);
    let healthy = observe(200, body);
    assert_eq!(outcomes(retrieve, &healthy, &captures), [PASSED; 3]);
    let changed = r#"{"id": "inv_demo", "amount_minor": 1001, "currency": "usd"}"#;
    let regression = observe(200, changed);
    let mismatch = failed(FailureReason::ValueMismatch);
    let result = outcomes(retrieve, &regression, &captures);
    assert_eq!(result, [PASSED, mismatch, PASSED]);
    assert!(!format!("{result:?}").contains("1001"));
    let stringly = r#"{"id": "inv_demo", "amount_minor": "1000", "currency": "usd"}"#;
    let coerced = observe(200, stringly);
    assert_eq!(
        outcomes(retrieve, &coerced, &captures),
        [PASSED, mismatch, PASSED]
    );
}

#[test]
fn captures_from_a_failed_step_are_unavailable() {
    let contract = parse_contract(EXAMPLE.as_bytes()).expect("example is valid");
    let [create, retrieve] = contract.steps() else {
        panic!("example has two steps");
    };
    let body = r#"{"id": "inv_demo", "amount_minor": 1000, "currency": "usd"}"#;
    let failed_create = observe(500, body);
    let captures = Captures::new();
    let status = failed(FailureReason::StatusMismatch);
    assert_eq!(
        outcomes(create, &failed_create, &captures),
        [status, PASSED, PASSED]
    );
    assert_eq!(captures.body("create"), None);
    let unavailable = failed(FailureReason::CaptureUnavailable);
    let result = outcomes(retrieve, &observe(200, body), &captures);
    assert_eq!(result, [PASSED, unavailable, unavailable]);
}

#[test]
fn non_json_bodies_fail_only_json_assertions() {
    let contract = parse_contract(EXAMPLE.as_bytes()).expect("example is valid");
    let create = &contract.steps()[0];
    let captures = Captures::new();
    let not_json = failed(FailureReason::BodyNotJson);
    for body in ["<html>oops</html>", "", "{\"amount_minor\": 10"] {
        let observation = observe(200, body);
        assert_eq!(observation.body, ResponseBody::NotJson);
        let result = outcomes(create, &observation, &captures);
        assert_eq!(result, [PASSED, not_json, not_json]);
    }
}

#[test]
fn failure_reasons_are_fixed_sanitized_messages() {
    let reasons = [
        FailureReason::StatusMismatch,
        FailureReason::BodyNotJson,
        FailureReason::ValueMissing,
        FailureReason::ValueMismatch,
        FailureReason::CaptureUnavailable,
        FailureReason::CaptureValueMissing,
    ];
    for reason in reasons {
        let message = reason.to_string();
        assert_eq!(message, reason.message());
        assert!(!message.is_empty());
        assert!(!message.chars().any(|c| c.is_ascii_digit()));
    }
}
