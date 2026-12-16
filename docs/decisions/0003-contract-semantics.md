# ADR 0003: Contract format v1 semantics (M1)

- Status: proposed (awaiting founder review at the M1 gate)
- Date: 2026-12-16
- Milestone: M1 only

## Context

ROADMAP M1 requires the following, with no transport:

- strict JSON v1 data types and a validator
- an example contract
- pure JSON pointer and assertion logic
- bounded input with documented errors
- a `validate` command
- tests for every SPEC section 6 M1 case

SPEC section 3 also asks for a documented and tested choice of numeric equality consistent with serde_json, including how `1` and `1.0` compare.

The founder declared and locked `serde` (with `derive`) and `serde_json` for `crates/contract` only. No other dependency is allowed. ADR 0002 records the M0 "std only" state. This ADR supersedes that statement for `invariant-contract` only.

## Decision

1. **Parsing.**
   - Input larger than 65536 bytes is rejected before parsing.
   - Bytes are deserialized with serde derive into private raw structs that use `deny_unknown_fields` at every level.
   - The contract, each step, each assertion and each `from` must be a JSON object; a positional array in their place is a wrong-type error.
   - A semantic pass then builds a typed `Contract`. Only `parse_contract` can construct it, so a `Contract` value is always fully validated.
   - The runner's `load_contract` reads at most 65537 bytes and validates them completely.
2. **Error model.**
   - An issue is a fixed `IssueKind` message plus a location. The location is either the whole document, a parser line and column, or a pointer built only from schema field names and indexes.
   - Raw values, unknown field names and file paths are never echoed.
   - Syntax and shape errors from serde stop at the first issue. Semantic issues are collected in document order, capped at 32, with a truncation flag.
   - serde data errors are mapped to `UnknownField`, `MissingField`, `DuplicateField` or `WrongType` by message prefix.
   - An explicit `null` for `pointer` or `from` is a wrong-type parse error, reported by line and column, not `FieldNotAllowed`.
   - JSON nested more than serde_json's recursion limit (128 levels) is a syntax issue.
3. **Limits beyond SPEC.**
   - Request paths and JSON pointers are capped at 1024 bytes each.
   - These caps bound memory and output. They are not required by SPEC.
4. **Paths.**
   - A path must start with `/` and may use only ASCII letters, digits, `-`, `.`, `_`, `~` and `/`.
   - Empty interior segments and `.` or `..` segments are rejected. A trailing `/` is allowed.
   - This allowlist makes queries, fragments, origins, backslashes and percent-encoding (including encoded dot segments) impossible. Rejecting them does not depend on parsing them.
5. **Pointers.**
   - Pointers follow RFC 6901 and are parsed and unescaped at validation time. `~1` decodes to `/`, then `~0` decodes to `~`, so `~01` means the key `~1`.
   - Resolution returns `None` for a missing value and `Some(null)` for a present JSON null.
   - Array indexes must be canonical decimal. `-`, signs and leading zeros never resolve.
6. **Equality and numbers.**
   - JSON values compare with `serde_json::Value` equality, built without `arbitrary_precision`. This gives structural, type-sensitive comparison with no coercion. Object key order is ignored and array order matters.
   - Numbers keep the representation serde_json parses. Integers (no fraction or exponent) and floats are different kinds:
     - `1 != 1.0`
     - `1.0 == 1.00 == 1e0`
     - `1e2 == 100.0`, but `1e2 != 100`
   - Exception: serde_json parses `-0` (no fraction or exponent) as the float negative zero. Floats compare by IEEE value, so `-0 == 0.0 == -0.0`, but `-0 != 0`.
   - Integers outside the 64-bit range become floats.
   - Money in v1 is integers in minor units.
7. **Assertions.**
   - `evaluate` is pure and returns `Passed` or a fixed `FailureReason`. It never carries actual or expected values.
   - `status_is` ignores the body. JSON operators fail with `BodyNotJson` when the body is empty or malformed.
   - Captures are read from a `Captures` map that the caller fills only with the JSON bodies of steps that passed. A missing source body is `CaptureUnavailable`, and a missing value at the source pointer is `CaptureValueMissing`.
   - Each operator accepts only its own fields. A field from another operator is `FieldNotAllowed`. An explicit `expected: null` is a literal, not a missing field.
8. **CLI.**
   - `invariant validate <file>` prints a one-line summary on stdout and exits 0 when the contract is valid.
   - It exits 2 for an invalid contract, an unreadable file (including a directory), or a usage error, with a sanitized list or fixed message on stderr.
   - It exits 3 if output cannot be written.
   - Arguments stay OS strings. The contract path is opened exactly as given, even when it is not valid Unicode, so lossy conversion can never redirect validation to a different file. A command name that is not valid Unicode is unrecognized.
   - SPEC does not define unreadable input. It is treated as invalid input (2), not as an execution error.
   - `run` stays unfinished and exits 2.

## Alternatives considered

- **serde internally tagged enum for operators (`#[serde(tag = "op")]`).** Rejected. It cannot be combined with `deny_unknown_fields` reliably. Its errors also echo variant names and stop at the first problem. A flat raw struct with hand-checked operator fields gives complete, sanitized issue lists.
- **Numeric equality by value (treating `1 == 1.0`).** Rejected for v1. It would diverge from serde_json, need custom comparison code, and blur integer minor units with floats. The tradeoff is that an API returning `1000.0` where the contract expects `1000` fails. This is intended and documented.
- **Normalizing `-0` to the integer `0`.** Rejected. It would need custom number handling on top of serde_json. A response of `-0` is unusual for minor-unit amounts, and the serde_json behavior is documented and tested instead.
- **`arbitrary_precision` feature.** Rejected. It changes a locked dependency's features. Large integers are rare in v1 contracts, which use minor-unit integers.
- **Percent-decoding paths and then validating.** Rejected. Decoding adds ambiguity, such as encoded dot segments and slashes. A strict allowlist is simpler and reversible: allowing more characters later does not break existing contracts.
- **Echoing offending values in errors for usability.** Rejected. SPEC requires that invalid-input errors do not echo raw input.
- **Converting arguments to UTF-8 strings.** Rejected. Lossy conversion replaces invalid sequences with U+FFFD and could validate a different file than the one named.
- **Exit 3 for unreadable files.** Rejected. SPEC reserves 3 for `run` execution errors, and a missing contract file is an input problem.

## Consequences

- Validation is deterministic and has no side effects. It can be reused by `run` in M2 before any request is made. The "invalid input never reaches transport" gate holds by construction in M1, because there is no transport. M2 must prove it with fake-transport tests.
- Mapping serde errors by message prefix depends on serde_json's error text. That is stable while `Cargo.lock` is unchanged, and must be re-checked when serde_json is upgraded. Only the first shape error is reported.
- The `-0` behavior also depends on serde_json's number parser and must be re-checked on upgrade; a test covers it.
- Duplicate keys nested inside `expected` or `json` literals are accepted, and the last value wins. Duplicate keys in schema objects are rejected.
- The extra 1024-byte limits and the path character set are product decisions the founder may revise. Loosening them later is backward compatible.
- The locked serde stack adds third-party license and supply-chain surface. License review is still a manual task.
- Nothing in this ADR authorizes M2 or later milestones.
