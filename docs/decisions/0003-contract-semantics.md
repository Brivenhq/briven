# ADR 0003: Contract format v1 semantics (M1)

> Written before the project was renamed from Invariant to Plumb ([ADR 0007](0007-rename-to-plumb.md)) and then to Briven. Names below are historical; see [ADR 0009](0009-rename-to-briven.md) for the current crate and binary names.

- Status: proposed (awaiting founder review at the M1 gate)
- Date: 2026-12-16 (decision 9 added on the same date after security review)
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

A security review of the work in progress found a separate problem. On Windows, opening a contract path such as `\\server\share\c.json` makes the operating system contact a remote file server, and device paths such as `\\.\pipe\x` open something that is not a local file. SPEC treats contract input as untrusted, forbids external network access in v0.1, and requires validation to make no requests.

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
   - Syntax and shape errors from serde stop at the first issue. Semantic checks cover version, contract ID, target and step count first. The validator then checks duplicate step IDs across the contract before visiting each step and its assertions in array order. This keeps diagnostics deterministic even when a later duplicate precedes an earlier step's method error in the report. The limit is 32 issues with a truncation flag.
   - serde data errors are mapped to `UnknownField`, `MissingField`, `DuplicateField` or `WrongType` by message prefix.
   - An explicit `null` for `pointer` or `from` is a wrong-type parse error, reported by line and column, not `FieldNotAllowed`.
   - JSON nested more than serde_json's recursion limit (128 levels) is a syntax issue.
3. **Limits beyond SPEC.**
   - Request paths and JSON pointers are capped at 1024 bytes each.
   - The CLI states this limit in both diagnostics. This clarifies why a syntactically valid pointer can fail validation while preserving issue kinds, field locations and exit codes.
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
   - It exits 2 for an invalid contract, an unreadable file (including a directory or a rejected network or device path), or a usage error, with a sanitized list or fixed message on stderr.
   - It exits 3 if output cannot be written.
   - Arguments stay OS strings. The contract path is opened exactly as given, even when it is not valid Unicode, so lossy conversion can never redirect validation to a different file. A command name that is not valid Unicode is unrecognized.
   - SPEC does not define unreadable input. It is treated as invalid input (2), not as an execution error.
   - `run` stays unfinished and exits 2.
9. **Contract path locality.**
   - Before any open, `load_contract` calls `is_network_or_device_path`, a lexical check on the path's raw OS characters that never touches the filesystem.
   - It rejects any path whose first two characters are both separators (`\` or `/`, in any combination). This covers UNC (`\\server\share`), extended UNC (`\\?\UNC\`), verbatim (`\\?\`) and device (`\\.\`) paths, with forward-slash and mixed forms. It also rejects the NT object prefix `\??\` or `/??/`.
   - A rejected path maps to the existing `LoadError::Unreadable`, so the CLI prints the same fixed message and exits 2. There is no public error or exit-code change; the only new public item is the predicate itself.
   - The prefix rules apply on every platform. On Windows, also reject reserved DOS device stems in ordinary components before opening. Check ASCII case-insensitively before an extension or stream suffix, ignoring trailing spaces in the stem. This prevents console and port access through ordinary-looking filenames. Unix retains valid local names such as `nul.json`.
   - Ordinary relative, drive-letter, rooted (`\dir\file`) and non-Unicode local paths are still opened exactly as given.
   - Tests prove rejection happens before any open. Runner unit tests use an injected opener that panics if called. CLI integration tests point prefixed paths only at the real local example file, after a plain-path control run, so no test can reach the network.

## Alternatives considered

- **serde internally tagged enum for operators (`#[serde(tag = "op")]`).** Rejected. It cannot be combined with `deny_unknown_fields` reliably. Its errors also echo variant names and stop at the first problem. A flat raw struct with hand-checked operator fields gives complete, sanitized issue lists.
- **Numeric equality by value (treating `1 == 1.0`).** Rejected for v1. It would diverge from serde_json, need custom comparison code, and blur integer minor units with floats. The tradeoff is that an API returning `1000.0` where the contract expects `1000` fails. This is intended and documented.
- **Normalizing `-0` to the integer `0`.** Rejected. It would need custom number handling on top of serde_json. A response of `-0` is unusual for minor-unit amounts, and the serde_json behavior is documented and tested instead.
- **`arbitrary_precision` feature.** Rejected. It changes a locked dependency's features. Large integers are rare in v1 contracts, which use minor-unit integers.
- **Percent-decoding paths and then validating.** Rejected. Decoding adds ambiguity, such as encoded dot segments and slashes. A strict allowlist is simpler and reversible: allowing more characters later does not break existing contracts.
- **Echoing offending values in errors for usability.** Rejected. SPEC requires that invalid-input errors do not echo raw input.
- **Converting arguments to UTF-8 strings.** Rejected. Lossy conversion replaces invalid sequences with U+FFFD and could validate a different file than the one named.
- **Exit 3 for unreadable files.** Rejected. SPEC reserves 3 for `run` execution errors, and a missing contract file is an input problem.
- **Canonicalizing the contract path, then checking it.** Rejected. Canonicalization asks the operating system to resolve the path, which can itself contact a share or open a device, so it defeats the purpose of the check.
- **Parsing `std::path::Prefix` on Windows only.** Rejected. It applies only on Windows, misses forward-slash and mixed forms on other platforms, and makes behaviour differ between platforms. A two-character lexical rule is simpler and gives the same result everywhere.
- **Allowing `\\?\C:\...` verbatim drive paths.** Rejected. Verbatim paths skip Windows path normalization, and telling safe verbatim forms apart from unsafe ones adds complexity. Users can pass the plain drive-letter form instead.
- **A dedicated error message for rejected paths.** Rejected for M1. It would add a public `LoadError` variant and new CLI output. Reusing the fixed unreadable message keeps the interface unchanged. The cost is that the message is less specific; README troubleshooting covers it.

## Consequences

- Validation is deterministic and has no side effects. It can be reused by `run` in M2 before any request is made. The "invalid input never reaches transport" gate holds by construction in M1, because there is no transport. M2 must prove it with fake-transport tests.
- Mapping serde errors by message prefix depends on serde_json's error text. That is stable while `Cargo.lock` is unchanged, and must be re-checked when serde_json is upgraded. Only the first shape error is reported.
- The `-0` behavior also depends on serde_json's number parser and must be re-checked on upgrade; a test covers it.
- Duplicate keys nested inside `expected` or `json` literals are accepted, and the last value wins. Duplicate keys in schema objects are rejected.
- The extra 1024-byte limits and the path character set are product decisions the founder may revise. Loosening them later is backward compatible.
- Contract path locality is enforced lexically only. It cannot detect mapped or `subst` network drives, symbolic links or junctions. The local filesystem and its drive mappings are treated as trusted, which matches SPEC's "local development on a trusted machine".
- On Unix, paths starting with `//` or `/\` are rejected, although POSIX would usually treat them as local. This is accepted so that behaviour is the same on every platform.
- Contributors must keep the checkout on a local drive letter. A Windows integration test fails with an explicit message otherwise.
- The locked serde stack adds third-party license and supply-chain surface. License review is still a manual task.
- Nothing in this ADR authorizes M2 or later milestones.
