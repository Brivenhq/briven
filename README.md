# Invariant

Invariant is a planned local, deterministic runner that checks whether an API meets an explicit behavioral contract. `docs/SPEC.md` and `docs/ROADMAP.md` are the source of truth.

**Status: M1 contract semantics, awaiting founder review.** This repository contains:

- a Rust workspace with four crates
- strict parsing and validation of contract format v1, with a 64 KiB input limit
- RFC 6901 JSON pointers and pure evaluation of the four v1 assertion operators
- `invariant validate <file>`
- `--help` and `--version` for both binaries

It does **not** run workflows, send HTTP requests or serve the mock API. `invariant run` and `invariant-mock` serving are still explicitly unfinished. They are planned for M2, and this document does not authorize M2. The name "Invariant" is provisional.

## Workspace layout

| Path | Package | Kind | Depends on |
| --- | --- | --- | --- |
| `crates/contract` | `invariant-contract` | library | `serde` (derive), `serde_json` |
| `crates/runner` | `invariant-runner` | library | `invariant-contract` (path) |
| `crates/cli` | `invariant` (binary `invariant`) | binary | `invariant-runner` (path) |
| `crates/mock-api` | `invariant-mock` (binary `invariant-mock`) | binary | none (std only) |

All packages are version `0.1.0`, edition 2021, `publish = false`, and use workspace resolver 2. The toolchain is pinned in `rust-toolchain.toml` to `1.100.1-x86_64-pc-windows-gnu`, with `rustfmt` and `clippy`.

The only third-party dependencies are `serde` 1.0.230 (with `derive`) and `serde_json` 1.0.157. The founder declared and locked them for `crates/contract` only. `Cargo.lock` also pins their transitive crates: `serde_core`, `serde_derive`, `proc-macro2`, `quote`, `syn`, `unicode-ident`, `itoa`, `memchr` and `zmij`. Do not add or change dependencies, and do not edit `Cargo.lock` by hand.

Decisions:

- [docs/decisions/0002-rust-foundation.md](docs/decisions/0002-rust-foundation.md): stack and M0 scope. This is the historical M0 record. Its "std only" statement is superseded for `invariant-contract` by the locked serde dependencies.
- [docs/decisions/0003-contract-semantics.md](docs/decisions/0003-contract-semantics.md): M1 contract format, validation, pointer and equality semantics.

## Prerequisites (Windows)

- Windows with PowerShell (Windows PowerShell 5.1 or PowerShell 7).
- [rustup](https://rustup.rs/) installed and on `PATH`.
- The pinned toolchain. Install it explicitly so builds do not depend on rustup auto-install behaviour:

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
```

- The first build needs the crates listed in `Cargo.lock`. Cargo downloads them from crates.io unless they are already in the local Cargo cache.

Run every command below from the repository root. The root contains `Cargo.toml` and `rust-toolchain.toml`.

```powershell
rustc --version   # expected to report 1.100.1
cargo --version
```

## Build and check

```powershell
cargo build --workspace --locked
```

The gate checks from SPEC section 6:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

Each check exits with code 0 (`$LASTEXITCODE -eq 0`) when it succeeds.

These counts come from reading the source. They have not been confirmed by a test run. The CLI tests for non-Unicode paths are compiled only on Windows and Unix:

| Crate | Inline unit tests | Integration tests |
| --- | --- | --- |
| contract | 46 (`lib`, `pointer`, `assertions`, `validation`) | 34 (`crates/contract/tests/contract.rs`) |
| runner | 15 | none |
| cli | 18 | 16 (`crates/cli/tests/validate.rs`, runs the real binary) |
| mock-api | 8 | none |

Tests that need files on disk create them in the system temp directory, and only with exclusive creation. An existing file with the same name is never overwritten: the test picks another name. Tests delete only files they created. A regression test in the runner and in the CLI integration tests checks that a pre-existing file survives unchanged.

**Verification status:** this README does not claim that any check passed. The controller runs the checks and records the real results in the M1 report for founder review. A Windows CI workflow (`.github/workflows/ci.yml`) is prepared separately. No hosted CI run is claimed.

## Validating a contract

After `cargo build`, run the binary directly. That way `$LASTEXITCODE` holds the program's own exit code.

The valid example (`examples/invoice.contract.json`, identical to the SPEC section 3 example):

```powershell
.\target\debug\invariant.exe validate .\examples\invoice.contract.json; $LASTEXITCODE
```

Expected output:

```text
valid: contract `invoice-roundtrip` with 2 step(s)
0
```

The summary goes to stdout and nothing is written to stderr.

The deliberately invalid fixture (`examples/fixtures/invalid.json`):

```powershell
.\target\debug\invariant.exe validate .\examples\fixtures\invalid.json; $LASTEXITCODE
```

Expected output is on stderr (stdout is empty), followed by exit code 2:

```text
error: contract is invalid
  - field /target: target must be `local-demo`
  - field /steps/1/id: step id repeats an earlier step id
  - field /steps/0/method: method must be GET or POST
  - field /steps/0/path: path must be a literal relative path starting with `/` using only letters, digits, `-._~` and `/`, without empty or dot segments
  - field /steps/0/assertions/0/expected: expected status must be an integer from 100 to 599
  - field /steps/1/assertions/0/pointer: invalid JSON pointer (RFC 6901)
  - field /steps/1/assertions/0/from/pointer: invalid JSON pointer (RFC 6901)
  - field /steps/1/assertions/0/from/step: capture must refer to an earlier step
  - field /steps/2/assertions/0/from: field is not allowed for this operator
```

How error output is built:

- Every message is a fixed string.
- A location is either `contract`, `line N, column M` (from the JSON parser), or `field <pointer>` built only from schema field names and array indexes.
- Values, unknown field names and file paths from the input are never echoed.
- At most 32 issues are listed. If there are more, the list ends with `  - further issues were omitted`.
- Malformed JSON, wrong types (including an array where an object is required, or `null` for `pointer` or `from`), unknown, missing and duplicate fields stop parsing. Only that first issue is reported, by line and column. Semantic issues (target, slugs, limits, paths, pointers, captures and similar) are all collected together.

Other fixed outputs (stderr, exit 2):

| Situation | stderr |
| --- | --- |
| File missing, a directory, or unreadable | `error: the contract file could not be read; nothing was validated` |
| File larger than 65536 bytes | `error: contract is invalid` then `  - contract: contract exceeds the 65536-byte limit` |
| Zero or more than one path | ``error: `validate` expects exactly one contract file path; see `invariant --help` `` |

Validation only reads the file. It reads at most 65537 bytes, so oversized files are rejected without being read in full, and it never modifies the file. The contract path is passed to the operating system exactly as given, even if it is not valid Unicode; it is never converted, so it cannot be redirected to a similarly named file. M1 contains no transport code, so validation cannot make network requests.

### Unfinished commands

```powershell
.\target\debug\invariant.exe run .\examples\invoice.contract.json; $LASTEXITCODE   # 2
# stderr: error: `run` is not implemented yet (planned for M2); no contract was read and no requests were made
.\target\debug\invariant-mock.exe --mode healthy --port 8089; $LASTEXITCODE           # 2
# stderr: error: serving is not implemented yet (planned for M2); no port was bound
```

`--help` and `--version` for both binaries exit 0. Expected version output:

```text
invariant 0.1.0 (invariant-runner 0.1.0, contract format v1)
invariant-mock 0.1.0
```

### Exit codes in M1

| Code | Meaning |
| --- | --- |
| 0 | `--help`/`-h`, `--version`/`-V`, or `validate` found a valid contract |
| 1 | Never produced in M1. Reserved for `run` assertion failures in M2 |
| 2 | Invalid or unreadable contract; usage error (missing or unknown command, wrong argument count, extra arguments after help or version); unfinished `run` or mock serving |
| 3 | Writing to stdout or stderr failed |

Commands are case-sensitive. Unknown commands and options, including command names that are not valid Unicode, are rejected without being echoed.

## Contract format v1 (summary)

SPEC section 3 is authoritative. ADR 0003 explains the choices.

- The top level must have exactly `version` (the integer `1`), `id` (a slug), `target` (the literal `local-demo`) and `steps` (1 to 10). Unknown fields are rejected at every level.
- The contract, each step, each assertion and each `from` must be a JSON object. Positional arrays in their place are rejected.
- Slugs match `[a-z][a-z0-9_-]{0,63}`. Step ids must be unique.
- Each step has `id`, `method` (`GET` or `POST`, exact case), `path`, an optional `json` body, and `assertions` (1 to 20).
  - A `json` body is allowed only for `POST`, and an explicit `null` counts as a body.
- Paths start with `/` and use only ASCII letters, digits, `-`, `.`, `_`, `~` and `/`. They have no empty interior segments, no `.` or `..` segments, and are at most 1024 bytes. This rules out queries, fragments, origins and percent-encoding.
- Operators:
  - `status_is`: `expected`, an integer from 100 to 599.
  - `json_equals`: `pointer` and `expected`. `expected: null` is a valid literal.
  - `json_exists`: `pointer` only.
  - `json_equals_capture`: `pointer` and `from` (`step`, `pointer`).
  - A field that belongs to a different operator is rejected. `pointer` and `from` are never allowed to be `null`.
- Pointers follow RFC 6901: empty, or starting with `/`. `~` must be followed by `0` or `1`. At most 1024 bytes.
- `from.step` must name an earlier step. Self, forward, cyclic and unknown references are rejected.

### Equality and numeric semantics

JSON comparisons use `serde_json::Value` equality: structural and type-sensitive, with no coercion between strings, numbers or booleans.

- Objects compare without regard to key order. Arrays compare element by element, in order.
- A number written without a fraction or exponent is an integer. Any number with a fraction or exponent is a 64-bit float. Integers equal only integers, and floats equal only floats:
  - `1` does not equal `1.0`
  - `1.0` equals `1.00` and `1e0`
  - `1e2` equals `100.0`, but not `100`
- Exception: serde_json parses `-0` (no fraction or exponent) as a float negative zero, not an integer. Floats compare by IEEE value, so `-0` equals `0.0` and `-0.0`, but does not equal `0`.
- Integers outside the 64-bit range are parsed as floats and may lose precision. For example, 2^64 does not equal `18446744073709551615`.
- Monetary values in v1 are integers in minor units, such as `"amount_minor": 1000`. Decimal rounding is not part of v0.1.
- `json_exists` passes for a JSON `null` and fails for a missing value. `json_equals` with `expected: null` fails on a missing value.
- JSON assertions against an empty or non-JSON body fail with `response body is not valid JSON`. `status_is` does not need a JSON body.

In M1 these semantics exist only as pure library functions with tests. Nothing evaluates them against a live response until M2.

## Troubleshooting

| Symptom | Recovery |
| --- | --- |
| `toolchain '1.100.1-x86_64-pc-windows-gnu' is not installed` | Run the `rustup toolchain install` command above. Do not edit `rust-toolchain.toml`. |
| Linker or `dlltool` errors | Confirm that the GNU toolchain installed completely (`rustup component list --toolchain 1.100.1-x86_64-pc-windows-gnu --installed`). Report the exact error rather than switching to MSVC without approval. |
| Cargo cannot download crates | Check network access to crates.io. Do not change dependency versions or delete `Cargo.lock` to work around it. |
| `--locked` fails because the lock file needs updating | Do not regenerate `Cargo.lock`. Compare the manifests with the lockfile and report the difference for review. |
| A contract you wrote reports `line 1, column 1: input is not well-formed UTF-8 JSON` | The file probably starts with a UTF-8 byte-order mark, or is UTF-16. Windows PowerShell 5.1 writes a BOM with `Set-Content -Encoding UTF8` and UTF-16 with `>`, and both are rejected. Re-save it without a BOM, for example `[System.IO.File]::WriteAllText("$PWD\my.contract.json", $text)`, or in PowerShell 7 use `Set-Content -Encoding utf8NoBOM`. |
| `the contract file could not be read` | Check that the path exists, is a file rather than a directory, and is readable. The path is deliberately not printed. |
| `cargo fmt --check` reports a diff | Run `cargo fmt --all`, review the diff, then check again. |
| Clippy warnings | Fix the code. Do not add `allow` attributes or drop `-D warnings`. |

## Known M1 gaps

- No check has been run yet. The test counts above come from reading the source.
- There is no runtime proof that invalid input makes zero requests, because M1 has no transport. M2 must test this with a fake transport.
- Shape and syntax errors report only the first problem. Their classification depends on the start of serde_json's error messages, which is stable while `Cargo.lock` is unchanged.
- Duplicate keys nested inside an `expected` or `json` literal are not rejected; the last value wins.
- The exit 3 output-failure path has no automated test.
- Some crate manifest descriptions and the `invariant-mock` help text still say "M0 foundation".
- Licenses of the locked dependencies have not been reviewed in this milestone.

## Still to do by hand

- Controller: run the three gate checks, review the diff, and make a local commit only if the founder requests one.
- Founder: review the M1 report, the diff, ADR 0003 (path character set, numeric semantics, error model), and the licenses of serde, serde_json and their transitive crates. Then decide whether to authorize M2. This README does not authorize any later milestone.
- Before relying on CI: review and pin the actions in the separately prepared workflow, and confirm a real CI run.
