//! Pure evaluation of the assertion operators.
//!
//! Evaluation has no side effects and performs no I/O. Failure reasons are
//! fixed categories with sanitized messages; actual and expected values are
//! never included. Status assertions do not require a JSON body; JSON
//! assertions against a body that is not valid JSON fail with
//! [`FailureReason::BodyNotJson`].
//!
//! A paginated v2 step observes one response per page. [`evaluate_pages`]
//! applies `status_is`, `json_equals`, `json_exists` and
//! `json_equals_capture` to every page, and `json_items_unique` to the items
//! of all pages together.
//!
//! A list that was not read to its end proves less. [`evaluate_unfinished`]
//! reports only what the pages that were not read could not undo, so a list
//! cut short by a timeout is never reported as a list with items missing.

use std::collections::{HashMap, HashSet};
use std::fmt;

use serde_json::Value;

use crate::pointer::JsonPointer;
use crate::v2::ItemCount;
use crate::validation::{Assertion, Capture};

/// A response body as seen by assertions.
#[derive(Debug, Clone, PartialEq)]
pub enum ResponseBody {
    /// The body parsed as JSON.
    Json(Value),
    /// The body was empty or not valid JSON.
    NotJson,
}

impl ResponseBody {
    /// Classifies raw body bytes. Empty or malformed input is `NotJson`.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        match serde_json::from_slice(bytes) {
            Ok(value) => Self::Json(value),
            Err(_) => Self::NotJson,
        }
    }

    /// The parsed JSON value, if any.
    pub fn json(&self) -> Option<&Value> {
        match self {
            Self::Json(value) => Some(value),
            Self::NotJson => None,
        }
    }
}

/// What one step observed: the HTTP status and the response body.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub status: u16,
    pub body: ResponseBody,
}

/// JSON bodies of earlier steps that passed, keyed by step id.
///
/// Callers must record a step only after every one of its assertions passed;
/// captures from failed steps are not allowed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Captures {
    bodies: HashMap<String, Value>,
}

impl Captures {
    /// An empty set of captures.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the body of a passed step. Non-JSON bodies are not captured.
    pub fn record_passed_step(&mut self, step_id: &str, body: &ResponseBody) {
        if let Some(value) = body.json() {
            self.bodies.insert(step_id.to_owned(), value.clone());
        }
    }

    /// The captured JSON body of `step_id`, if any.
    pub fn body(&self, step_id: &str) -> Option<&Value> {
        self.bodies.get(step_id)
    }
}

/// Result of evaluating one assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssertionOutcome {
    Passed,
    Failed(FailureReason),
}

/// Sanitized category of an assertion failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    /// The response status differs from the expected status.
    StatusMismatch,
    /// A JSON assertion needed a JSON body but the body was not valid JSON.
    BodyNotJson,
    /// No value exists at the pointer in the response body.
    ValueMissing,
    /// The value differs from the expected or captured value.
    ValueMismatch,
    /// The referenced step has no captured JSON body.
    CaptureUnavailable,
    /// No value exists at the capture pointer in the referenced body.
    CaptureValueMissing,
    /// `json_items_unique`: a referenced value is not an array.
    NotAnArray,
    /// `json_items_unique`: an array element has no value at the key pointer.
    ItemKeyMissing,
    /// `json_items_unique`: two items have the same key.
    DuplicateItem,
    /// `json_items_unique`: the number of distinct items is not the expected count.
    ItemCountMismatch,
}

impl FailureReason {
    /// Every failure reason. A reader of stored results uses it to recognize
    /// the fixed texts of this format and to repeat nothing else.
    pub const ALL: [Self; 10] = [
        Self::StatusMismatch,
        Self::BodyNotJson,
        Self::ValueMissing,
        Self::ValueMismatch,
        Self::CaptureUnavailable,
        Self::CaptureValueMissing,
        Self::NotAnArray,
        Self::ItemKeyMissing,
        Self::DuplicateItem,
        Self::ItemCountMismatch,
    ];

    /// Fixed, sanitized description of the failure.
    pub fn message(self) -> &'static str {
        match self {
            Self::StatusMismatch => "response status differs from the expected status",
            Self::BodyNotJson => "response body is not valid JSON",
            Self::ValueMissing => "no value exists at the pointer",
            Self::ValueMismatch => "value differs from the expected value",
            Self::CaptureUnavailable => "the referenced step has no captured JSON body",
            Self::CaptureValueMissing => "no value exists at the capture pointer",
            Self::NotAnArray => "value is not an array",
            Self::ItemKeyMissing => "an item has no value at the key pointer",
            Self::DuplicateItem => "an item appears more than once",
            Self::ItemCountMismatch => "item count differs from the expected count",
        }
    }
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Evaluates one assertion against an observation and earlier captures.
pub fn evaluate(
    assertion: &Assertion,
    observation: &Observation,
    captures: &Captures,
) -> AssertionOutcome {
    outcome(evaluate_one(
        assertion,
        std::slice::from_ref(observation),
        captures,
        true,
    ))
}

/// Evaluates one assertion against every page a step observed, in order.
///
/// `json_items_unique` reads the items of all pages as one list; every other
/// operator must hold for each page. A step always observes at least one page:
/// an empty slice fails rather than passing with nothing checked.
pub fn evaluate_pages(
    assertion: &Assertion,
    pages: &[Observation],
    captures: &Captures,
) -> AssertionOutcome {
    if pages.is_empty() {
        return AssertionOutcome::Failed(FailureReason::BodyNotJson);
    }
    outcome(evaluate_one(assertion, pages, captures, true))
}

/// Evaluates one assertion against the pages of a list that was not read to
/// its end, in order.
///
/// A failure is one that more pages could not undo, and it fails exactly as
/// in [`evaluate_pages`]: an operator that does not hold on a page that was
/// read, a missing array or item key, a repeated item, a count that is not an
/// integer, or more distinct items than `json_items_unique` expects. Fewer
/// distinct items than expected is not a failure here, because the missing
/// items may be on the pages that were not read.
///
/// [`AssertionOutcome::Passed`] therefore means only that the pages read hold
/// no failure. It is not a pass of the assertion, and a caller must not
/// report it as one.
pub fn evaluate_unfinished(
    assertion: &Assertion,
    pages: &[Observation],
    captures: &Captures,
) -> AssertionOutcome {
    if pages.is_empty() {
        return AssertionOutcome::Failed(FailureReason::BodyNotJson);
    }
    outcome(evaluate_one(assertion, pages, captures, false))
}

fn outcome(result: Result<(), FailureReason>) -> AssertionOutcome {
    match result {
        Ok(()) => AssertionOutcome::Passed,
        Err(reason) => AssertionOutcome::Failed(reason),
    }
}

/// `complete` says whether `pages` are the whole list.
fn evaluate_one(
    assertion: &Assertion,
    pages: &[Observation],
    captures: &Captures,
    complete: bool,
) -> Result<(), FailureReason> {
    if let Assertion::JsonItemsUnique {
        pointer,
        key,
        from,
        count,
    } = assertion
    {
        let sources = ItemSources { pointer, from };
        let count = count.as_ref().map(|count| (count, complete));
        return items_unique(pages, &sources, key, count, captures);
    }
    pages
        .iter()
        .try_for_each(|page| evaluate_page(assertion, page, captures))
}

fn evaluate_page(
    assertion: &Assertion,
    observation: &Observation,
    captures: &Captures,
) -> Result<(), FailureReason> {
    match assertion {
        Assertion::StatusIs { expected } => check(
            observation.status == *expected,
            FailureReason::StatusMismatch,
        ),
        Assertion::JsonEquals { pointer, expected } => json_target(observation, pointer)
            .and_then(|actual| check(actual == expected, FailureReason::ValueMismatch)),
        Assertion::JsonExists { pointer } => json_target(observation, pointer).map(|_| ()),
        Assertion::JsonEqualsCapture { pointer, from } => {
            equals_capture(observation, pointer, from, captures)
        }
        Assertion::JsonItemsUnique { .. } => {
            let page = std::slice::from_ref(observation);
            evaluate_one(assertion, page, captures, true)
        }
    }
}

/// The arrays `json_items_unique` reads: one in each page of this step, and
/// one in each earlier step named by `from`.
struct ItemSources<'a> {
    pointer: &'a JsonPointer,
    from: &'a [Capture],
}

/// Structural problems (a missing array, a non-array, an item without a key)
/// are reported before a duplicate, and a duplicate before a wrong count, so
/// one duplicated item and one missing item never cancel out.
///
/// `count` is the expected count and whether the pages are the whole list.
/// On part of a list only too many items are a wrong count.
fn items_unique(
    pages: &[Observation],
    sources: &ItemSources<'_>,
    key: &JsonPointer,
    count: Option<(&ItemCount, bool)>,
    captures: &Captures,
) -> Result<(), FailureReason> {
    let mut seen = HashSet::new();
    let mut repeated = false;
    for page in pages {
        let items = json_target(page, sources.pointer)?;
        repeated |= collect_keys(items, key, &mut seen)?;
    }
    for source in sources.from {
        let items = captured(source, captures)?;
        repeated |= collect_keys(items, key, &mut seen)?;
    }
    check(!repeated, FailureReason::DuplicateItem)?;
    let Some((count, complete)) = count else {
        return Ok(());
    };
    let expected = match count {
        ItemCount::Literal(expected) => Some(*expected),
        ItemCount::Capture(source) => captured(source, captures)?.as_u64(),
    };
    let distinct = u64::try_from(seen.len()).ok();
    let matches = match (expected, distinct) {
        (Some(expected), Some(distinct)) if !complete => distinct <= expected,
        (expected, distinct) => expected.is_some() && expected == distinct,
    };
    check(matches, FailureReason::ItemCountMismatch)
}

/// Adds the key of every element of `items` to `seen`. Returns whether any
/// key was already there.
fn collect_keys(
    items: &Value,
    key: &JsonPointer,
    seen: &mut HashSet<String>,
) -> Result<bool, FailureReason> {
    let items = items.as_array().ok_or(FailureReason::NotAnArray)?;
    let mut repeated = false;
    for item in items {
        let value = key.resolve(item).ok_or(FailureReason::ItemKeyMissing)?;
        let mut canonical = String::new();
        write_canonical(value, &mut canonical);
        repeated |= !seen.insert(canonical);
    }
    Ok(repeated)
}

/// Writes a text form that is equal for two values exactly when they are
/// equal under `json_equals`: type-sensitive, object keys in sorted order
/// whatever order the map iterates in, and both float zeros written as one.
fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Number(number) if number.as_f64() == Some(0.0) && number.is_f64() => {
            out.push_str("0.0");
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            out.push_str(&value.to_string());
        }
        Value::Array(items) => {
            out.push('[');
            for item in items {
                write_canonical(item, out);
                out.push(',');
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            out.push('{');
            for (name, item) in entries {
                out.push_str(&Value::String(name.clone()).to_string());
                out.push(':');
                write_canonical(item, out);
                out.push(',');
            }
            out.push('}');
        }
    }
}

fn captured<'a>(source: &Capture, captures: &'a Captures) -> Result<&'a Value, FailureReason> {
    let body = captures
        .body(&source.step)
        .ok_or(FailureReason::CaptureUnavailable)?;
    source
        .pointer
        .resolve(body)
        .ok_or(FailureReason::CaptureValueMissing)
}

fn check(condition: bool, reason: FailureReason) -> Result<(), FailureReason> {
    if condition {
        Ok(())
    } else {
        Err(reason)
    }
}

fn json_target<'a>(
    observation: &'a Observation,
    pointer: &JsonPointer,
) -> Result<&'a Value, FailureReason> {
    let body = observation.body.json().ok_or(FailureReason::BodyNotJson)?;
    pointer.resolve(body).ok_or(FailureReason::ValueMissing)
}

fn equals_capture(
    observation: &Observation,
    pointer: &JsonPointer,
    from: &Capture,
    captures: &Captures,
) -> Result<(), FailureReason> {
    let actual = json_target(observation, pointer)?;
    check(
        actual == captured(from, captures)?,
        FailureReason::ValueMismatch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    /// The position of a reason in [`FailureReason::ALL`]. The match has no
    /// wildcard, so a new reason does not compile until it is placed here.
    fn position(reason: FailureReason) -> usize {
        match reason {
            FailureReason::StatusMismatch => 0,
            FailureReason::BodyNotJson => 1,
            FailureReason::ValueMissing => 2,
            FailureReason::ValueMismatch => 3,
            FailureReason::CaptureUnavailable => 4,
            FailureReason::CaptureValueMissing => 5,
            FailureReason::NotAnArray => 6,
            FailureReason::ItemKeyMissing => 7,
            FailureReason::DuplicateItem => 8,
            FailureReason::ItemCountMismatch => 9,
        }
    }

    #[test]
    fn all_lists_every_failure_reason_once_with_a_distinct_text() {
        for (index, reason) in FailureReason::ALL.into_iter().enumerate() {
            assert_eq!(position(reason), index);
        }
        let mut texts: Vec<&str> = FailureReason::ALL.iter().map(|r| r.message()).collect();
        texts.sort_unstable();
        texts.dedup();
        assert_eq!(texts.len(), 10);
    }

    fn pointer(raw: &str) -> JsonPointer {
        JsonPointer::parse(raw).expect("valid pointer")
    }

    fn observed(body: &[u8]) -> Observation {
        Observation {
            status: 200,
            body: ResponseBody::from_bytes(body),
        }
    }

    fn equals(raw: &str, expected: Value) -> Assertion {
        Assertion::JsonEquals {
            pointer: pointer(raw),
            expected,
        }
    }

    fn exists(raw: &str) -> Assertion {
        Assertion::JsonExists {
            pointer: pointer(raw),
        }
    }

    fn capture(raw: &str, step: &str, source: &str) -> Assertion {
        let from = Capture {
            step: step.to_owned(),
            pointer: pointer(source),
        };
        Assertion::JsonEqualsCapture {
            pointer: pointer(raw),
            from,
        }
    }

    fn run(assertion: &Assertion, observation: &Observation) -> AssertionOutcome {
        evaluate(assertion, observation, &Captures::new())
    }

    fn failed(reason: FailureReason) -> AssertionOutcome {
        AssertionOutcome::Failed(reason)
    }

    const PASSED: AssertionOutcome = AssertionOutcome::Passed;

    #[test]
    fn status_is_compares_exact_code() {
        let assertion = Assertion::StatusIs { expected: 200 };
        assert_eq!(run(&assertion, &observed(b"{}")), PASSED);
        let created = Observation {
            status: 201,
            body: ResponseBody::NotJson,
        };
        let outcome = run(&assertion, &created);
        assert_eq!(outcome, failed(FailureReason::StatusMismatch));
    }

    #[test]
    fn status_is_does_not_require_json() {
        let assertion = Assertion::StatusIs { expected: 200 };
        assert_eq!(run(&assertion, &observed(b"<html>")), PASSED);
        assert_eq!(run(&assertion, &observed(b"")), PASSED);
    }

    #[test]
    fn json_assertions_fail_on_non_json_body() {
        let body = observed(b"<html>not json</html>");
        assert_eq!(body.body, ResponseBody::NotJson);
        let not_json = failed(FailureReason::BodyNotJson);
        assert_eq!(run(&equals("/a", json!(1)), &body), not_json);
        assert_eq!(run(&exists("/a"), &body), not_json);
        assert_eq!(run(&exists("/a"), &observed(b"")), not_json);
    }

    #[test]
    fn integers_and_floats_are_distinct() {
        let mismatch = failed(FailureReason::ValueMismatch);
        let integer = observed(br#"{"n": 1}"#);
        assert_eq!(run(&equals("/n", json!(1)), &integer), PASSED);
        assert_eq!(run(&equals("/n", json!(1.0)), &integer), mismatch);
        let float = observed(br#"{"n": 1.00}"#);
        assert_eq!(run(&equals("/n", json!(1.0)), &float), PASSED);
        assert_eq!(run(&equals("/n", json!(1)), &float), mismatch);
        let exponent = observed(br#"{"n": 1e2}"#);
        assert_eq!(run(&equals("/n", json!(100.0)), &exponent), PASSED);
        assert_eq!(run(&equals("/n", json!(100)), &exponent), mismatch);
    }

    #[test]
    fn negative_zero_without_fraction_is_a_float() {
        let mismatch = failed(FailureReason::ValueMismatch);
        let negative = observed(br#"{"n": -0}"#);
        let is_float = negative
            .body
            .json()
            .is_some_and(|value| value["n"].is_f64());
        assert!(is_float);
        assert_eq!(run(&equals("/n", json!(0.0)), &negative), PASSED);
        assert_eq!(run(&equals("/n", json!(0)), &negative), mismatch);
        let zero = observed(br#"{"n": 0}"#);
        assert_eq!(run(&equals("/n", json!(0)), &zero), PASSED);
        assert_eq!(run(&equals("/n", json!(0.0)), &zero), mismatch);
    }

    #[test]
    fn strings_and_numbers_are_not_coerced() {
        let body = observed(br#"{"amount_minor": "1000"}"#);
        let outcome = run(&equals("/amount_minor", json!(1000)), &body);
        assert_eq!(outcome, failed(FailureReason::ValueMismatch));
    }

    #[test]
    fn objects_ignore_key_order_and_arrays_keep_order() {
        let body = observed(br#"{"o": {"a": 1, "b": 2}, "l": [1, 2]}"#);
        assert_eq!(run(&equals("/o", json!({"b": 2, "a": 1})), &body), PASSED);
        assert_eq!(run(&equals("/l", json!([1, 2])), &body), PASSED);
        let reordered = run(&equals("/l", json!([2, 1])), &body);
        assert_eq!(reordered, failed(FailureReason::ValueMismatch));
    }

    #[test]
    fn null_is_present_and_missing_is_not() {
        let body = observed(br#"{"n": null}"#);
        assert_eq!(run(&exists("/n"), &body), PASSED);
        assert_eq!(run(&equals("/n", Value::Null), &body), PASSED);
        let missing = failed(FailureReason::ValueMissing);
        assert_eq!(run(&exists("/absent"), &body), missing);
        assert_eq!(run(&equals("/absent", Value::Null), &body), missing);
    }

    #[test]
    fn escaped_pointer_selects_literal_keys() {
        let body = observed(br#"{"a/b": {"m~n": 5}}"#);
        assert_eq!(run(&equals("/a~1b/m~0n", json!(5)), &body), PASSED);
    }

    #[test]
    fn capture_compares_with_earlier_passed_step() {
        let mut captures = Captures::new();
        let created = ResponseBody::Json(json!({"amount_minor": 1000, "id": "inv_1"}));
        captures.record_passed_step("create", &created);
        let assertion = capture("/amount_minor", "create", "/amount_minor");
        let healthy = observed(br#"{"amount_minor": 1000}"#);
        assert_eq!(evaluate(&assertion, &healthy, &captures), PASSED);
        let regression = observed(br#"{"amount_minor": 1001}"#);
        let outcome = evaluate(&assertion, &regression, &captures);
        assert_eq!(outcome, failed(FailureReason::ValueMismatch));
    }

    #[test]
    fn capture_requires_a_recorded_json_body() {
        let assertion = capture("/id", "create", "/id");
        let body = observed(br#"{"id": "inv_1"}"#);
        let unavailable = failed(FailureReason::CaptureUnavailable);
        assert_eq!(run(&assertion, &body), unavailable);
        let mut captures = Captures::new();
        captures.record_passed_step("create", &ResponseBody::NotJson);
        assert_eq!(captures.body("create"), None);
        assert_eq!(evaluate(&assertion, &body, &captures), unavailable);
    }

    #[test]
    fn capture_reports_missing_values_on_either_side() {
        let mut captures = Captures::new();
        captures.record_passed_step("create", &ResponseBody::Json(json!({"id": null})));
        let source_missing = capture("/id", "create", "/absent");
        let body = observed(br#"{"id": null}"#);
        let outcome = evaluate(&source_missing, &body, &captures);
        assert_eq!(outcome, failed(FailureReason::CaptureValueMissing));
        let target_missing = capture("/absent", "create", "/id");
        let outcome = evaluate(&target_missing, &body, &captures);
        assert_eq!(outcome, failed(FailureReason::ValueMissing));
        let both_null = capture("/id", "create", "/id");
        assert_eq!(evaluate(&both_null, &body, &captures), PASSED);
    }

    #[test]
    fn failure_messages_are_fixed_and_sanitized() {
        let reason = FailureReason::ValueMismatch;
        assert_eq!(reason.to_string(), "value differs from the expected value");
    }
}
