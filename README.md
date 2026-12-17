# Briven

Formerly Plumb (and before that, Invariant). See [ADR 0009](docs/decisions/0009-rename-to-briven.md). Website: [briven.dev](https://briven.dev).

Briven checks a local API against an explicit JSON contract. The demo catches a changed invoice amount even though both requests still return HTTP 200 with the same JSON shape. See [SPEC](docs/SPEC.md) and [ROADMAP](docs/ROADMAP.md).

**M3 developer preview.** Local only. Use fake data and trusted local services. The demo performs a real POST to a loopback port. It provides no evidence about any external provider. No crate is published; you install from a checkout.

## Quickstart: catch the 1000 vs 1001 regression

You need two terminals in a clone of this repository. The mock invoice API runs in the first, and `briven` runs in the second. The example contract creates an invoice for 1000 minor units and then checks that retrieving it returns the same amount. In regression mode, the mock returns 1001 with the same status and JSON shape.

Prerequisites: Git, [rustup](https://rustup.rs/), network access to crates.io for the first build, and on Windows the GNU binutils described in [Prerequisites (Windows)](#prerequisites-windows). With those in place, the steps below take a few minutes. Measured on the Windows verification machine with crates already in the Cargo cache: installing both binaries from a fresh clone took 17.2 s and 15.2 s, and the two runs below took under 2 s together. Downloading the crates and toolchain for the first time is not included in that figure and depends on your connection.

### Windows (PowerShell)

Terminal 1: install both binaries from the checkout and start the healthy mock.

```powershell
git clone https://github.com/briven-hq/briven.git briven
cd briven
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
cargo install --locked --path crates/cli
cargo install --locked --path crates/mock-api
briven-mock --mode healthy --port 8089
```

The mock prints its origin once it is listening, and keeps running:

```text
http://127.0.0.1:8089
```

Terminal 2, in the same `briven` directory:

```powershell
briven run examples/invoice.contract.json; $LASTEXITCODE
```

```text
create: passed
retrieve: passed
run: passed in 3 ms
0
```

Back in terminal 1, stop the mock with Ctrl+C and start it in regression mode:

```powershell
briven-mock --mode regression --port 8089
```

Terminal 2, the same command again:

```powershell
briven run examples/invoice.contract.json; $LASTEXITCODE
```

```text
create: passed
retrieve: assertion_failed
  json_equals_capture "/amount_minor": value differs from the expected value
run: assertion_failed in 3 ms
1
```

That is the regression: both responses were HTTP 200 with the same fields and types, but the retrieved `amount_minor` no longer equals the created one. The output names the step, operator and pointer, never the values. Add `--format json` for the machine-readable result described in [docs/result-format.md](docs/result-format.md).

Stop the mock with Ctrl+C when you are done. To remove the binaries: `cargo uninstall briven briven-mock`. If you installed the earlier Plumb preview, remove it with `cargo uninstall plumb-api-cli plumb-mock`.

### macOS and Linux (bash or zsh)

`rust-toolchain.toml` pins the Windows GNU host toolchain used for local verification. On macOS and Linux, use the same Rust release for your own host by adding `+1.100.1` to each `cargo` command:

```bash
git clone https://github.com/briven-hq/briven.git briven
cd briven
rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
cargo +1.100.1 install --locked --path crates/cli
cargo +1.100.1 install --locked --path crates/mock-api
briven-mock --mode healthy --port 8089
```

In terminal 2:

```bash
briven run examples/invoice.contract.json; echo $?
```

Then restart the mock with `--mode regression` and run the same command. The output is the same as on Windows: exit 0, then exit 1. Only the durations differ. The Linux path is exercised by the CI demo job. It was not run locally, and macOS has not been verified.

## Scenarios: healthy versus regressed, side by side

Each scenario is one example contract and one mock mode that breaks exactly what it checks. In every regressed mode the API still answers HTTP 200 with the same JSON shape; only behavior changes.

| Scenario | Contract | Healthy mock | Regressed mock | What the contract catches |
| --- | --- | --- | --- | --- |
| Amount changes on read | `examples/invoice.contract.json` | `--mode healthy`: exit 0 | `--mode regression`: exit 1 | Retrieval returns 1001 for an invoice created with 1000 (`json_equals_capture "/amount_minor"`). |
| Idempotent replay | `examples/payment-idempotency.contract.json` | `--mode healthy`: exit 0 | `--mode duplicate-replay`: exit 1 | Replaying a POST with the same idempotency key creates a second payment instead of returning the first (`json_equals_capture "/id"`). See [docs/scenarios/idempotency.md](docs/scenarios/idempotency.md). |
| Duplicate or missing items across pages | design only | | | Needs one new operator. See [docs/scenarios/pagination.md](docs/scenarios/pagination.md). Not implemented. |

Each contract passes against the other scenario's regressed mode, because it checks only its own scenario. A test (`crates/cli/tests/demo.rs`) runs every contract against every mode and asserts this.

To try the idempotency scenario by hand, follow the quickstart with `examples/payment-idempotency.contract.json` and `--mode duplicate-replay` instead.

### Run every scenario with one command

`scripts/demo.ps1` (verified with Windows PowerShell 5.1; PowerShell 7 is untested) and `scripts/demo.sh` (bash; verified in Git Bash on Windows) do the following:

- build both binaries with the lockfile;
- for each scenario, start the mock on a free port in healthy mode and then in the regressed mode, run the scenario's contract against each, and stop the mock;
- print the results side by side.

They exit 0 only if every healthy run exits 0 and every regressed run exits 1.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/demo.ps1
```

```bash
RUSTUP_TOOLCHAIN=1.100.1 bash scripts/demo.sh   # on Windows Git Bash, omit RUSTUP_TOOLCHAIN
```

Actual output of `scripts/demo.ps1 -NoBuild` on Windows (the ports are chosen by the system):

```text
#### scenario: amount changes on read (examples/invoice.contract.json)

== healthy: briven-mock at http://127.0.0.1:61686
> briven run examples/invoice.contract.json --base-url http://127.0.0.1:61686
create: passed
retrieve: passed
run: passed in 3 ms
exit code: 0

== regression: briven-mock at http://127.0.0.1:61689
> briven run examples/invoice.contract.json --base-url http://127.0.0.1:61689
create: passed
retrieve: assertion_failed
  json_equals_capture "/amount_minor": value differs from the expected value
run: assertion_failed in 3 ms
exit code: 1

#### scenario: idempotent replay (examples/payment-idempotency.contract.json)

== healthy: briven-mock at http://127.0.0.1:61692
> briven run examples/payment-idempotency.contract.json --base-url http://127.0.0.1:61692
create: passed
replay: passed
run: passed in 2 ms
exit code: 0

== duplicate-replay: briven-mock at http://127.0.0.1:61695
> briven run examples/payment-idempotency.contract.json --base-url http://127.0.0.1:61695
create: passed
replay: assertion_failed
  json_equals_capture "/id": value differs from the expected value
run: assertion_failed in 3 ms
exit code: 1

== side by side (expected: healthy exit 0, regressed exit 1)
scenario                 healthy   regressed (mock mode)            verdict
amount changes on read   exit 0    exit 1 (regression)              as expected
idempotent replay        exit 0    exit 1 (duplicate-replay)        as expected
demo passed: every scenario passes when healthy and is caught when regressed
```

## If something goes wrong

| Output | Meaning |
| --- | --- |
| `run: execution_error (connection failed)`, exit 3 | Nothing is listening at the origin. Start the mock first, or pass its origin with `--base-url`. On Windows this takes about 2 seconds because Windows retries a refused connection. |
| `run: invalid (contract file unreadable)`, exit 2 | The path does not name a readable local file. Run from the repository root. |
| `run: invalid (invalid contract)`, exit 2 | Run `briven validate <file>` to list the issues. |
| `run: invalid (forbidden origin)`, exit 2 | `--base-url` must be `http://127.0.0.1:<port>` or `http://[::1]:<port>`. Hostnames such as `localhost` are rejected. |
| `error: local mock server failed`, exit 3 | The mock could not bind, usually because port 8089 is in use. Start the mock with another port, for example `--port 8090`, and pass `--base-url http://127.0.0.1:8090` to `briven run`. |

## Workspace layout

| Path | Package | Kind | Depends on |
| --- | --- | --- | --- |
| `crates/contract` | `briven-contract` | library | `serde` (derive), `serde_json` |
| `crates/runner` | `briven-runner` | library | `briven-contract`, Tokio, Reqwest, Serde, serde_json, sha2, time, uuid |
| `crates/cli` | `briven` (binary `briven`) | binary | `briven-runner`, Tokio, serde_json; tests only: `briven-mock` |
| `crates/mock-api` | `briven-mock` (binary `briven-mock`) | library and binary | Axum, Tokio, Serde, serde_json |

All packages are version `0.1.0`, edition 2021, `publish = false`, and use workspace resolver 2. The toolchain is pinned in `rust-toolchain.toml` to `1.100.1-x86_64-pc-windows-gnu`, with `rustfmt` and `clippy`.

See Cargo.lock for resolved versions. [ADR 0004](docs/decisions/0004-local-runner.md) records M2 transport, evidence and dependency decisions. [ADR 0005](docs/decisions/0005-developer-preview.md) records the M3 changes, and [ADR 0006](docs/decisions/0006-demo-scenarios.md) the demo scenario pack. [ADR 0007](docs/decisions/0007-rename-to-plumb.md) and [ADR 0009](docs/decisions/0009-rename-to-briven.md) record the renames, and [ADR 0008](docs/decisions/0008-publication-preparation.md) the publication preparation. [docs/licensing.md](docs/licensing.md) lists every dependency license, and [docs/differentiation.md](docs/differentiation.md) compares Briven with existing tools.

Decisions:

- [docs/decisions/0002-rust-foundation.md](docs/decisions/0002-rust-foundation.md): stack and M0 scope. This is the historical M0 record. Its "std only" statement is superseded for `briven-contract` by the locked serde dependencies.
- [docs/decisions/0003-contract-semantics.md](docs/decisions/0003-contract-semantics.md): M1 contract format, validation, pointer and equality semantics, and contract path locality.

## Prerequisites (Windows)

- Windows with PowerShell (Windows PowerShell 5.1 or PowerShell 7).
- [rustup](https://rustup.rs/) installed and on `PATH`.
- The pinned toolchain. Install it explicitly so builds do not depend on rustup auto-install behaviour:

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
```

- Install x86_64 MinGW-w64 GNU binutils with both `dlltool.exe` and `as.exe` on PATH. MSYS2 UCRT64 binutils 2.47 was tested. The pinned Rust distribution alone lacked the assembler on the verified machine. Check with `Get-Command dlltool.exe, as.exe`. If they are unpacked in a folder rather than installed, add that folder to `PATH` for the session, for example `$env:PATH += ';C:\path\to\ucrt64\bin'`.
- The first build needs the crates listed in `Cargo.lock`. Cargo downloads them from crates.io unless they are already in the local Cargo cache.
- Keep the checkout on a local drive letter such as `C:\`, not on a network share (`\\server\share`). Contract paths on a share are rejected by design, and a Windows CLI integration test fails with an explicit message if the repository is not on a drive letter.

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
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Each check exits with code 0 (`$LASTEXITCODE -eq 0`) when it succeeds.

The workspace tests use fake responses and dynamic loopback ports. No test runs a nested `cargo build`. The CLI end-to-end test (`crates/cli/tests/demo.rs`) runs the real `briven` binary, which Cargo locates through `CARGO_BIN_EXE_briven`, against the mock fixture served in-process on a fresh port. The mock's own test (`crates/mock-api/tests/demo.rs`) runs the real `briven-mock` binary. The demo scripts and the CI demo job run both binaries together. The connection-failure test holds a bound, non-listening socket for its whole duration, so the refused port can never be reused by another process mid-test.

Tests that need files on disk create them in the system temp directory, and only with exclusive creation. An existing file with the same name is never overwritten: the test picks another name. Tests delete only files they created. A regression test in the runner and in the CLI integration tests checks that a pre-existing file survives unchanged.

The network and device path tests use no network:

- Runner unit tests pass synthetic host-named paths (for example `\\server\share\contract.json`) through an injected opener that panics if it is ever called. This proves rejection happens before any open.
- CLI integration tests use the real local example file with and without verbatim, device, NT-object and mixed-separator prefixes. Host-named shares appear only in synthetic runner tests.

The CLI suite also verifies exit 3 when a closed output pipe prevents writing either a valid result or an invalid contract diagnostic. Local verification is separate from hosted CI. The local handoff is in `.invariant-agents/handoff-2026-12-16.md` on the audited checkout.

## Validating a contract

After `cargo build`, run the binary directly. That way `$LASTEXITCODE` holds the program's own exit code.

The valid example (`examples/invoice.contract.json`, identical to the SPEC section 3 example):

```powershell
.\target\debug\briven.exe validate .\examples\invoice.contract.json; $LASTEXITCODE
```

Expected output:

```text
valid: contract `invoice-roundtrip` with 2 step(s)
0
```

The summary goes to stdout and nothing is written to stderr.

The deliberately invalid fixture (`examples/fixtures/invalid.json`):

```powershell
.\target\debug\briven.exe validate .\examples\fixtures\invalid.json; $LASTEXITCODE
```

Expected output is on stderr (stdout is empty), followed by exit code 2:

```text
error: contract is invalid
  - field /target: target must be `local-demo`
  - field /steps/1/id: step id repeats an earlier step id
  - field /steps/0/method: method must be GET or POST
  - field /steps/0/path: path must be at most 1024 bytes, start with `/` and use only ASCII letters, digits, `-._~` and `/`, without empty interior or dot segments
  - field /steps/0/assertions/0/expected: expected status must be an integer from 100 to 599
  - field /steps/1/assertions/0/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes
  - field /steps/1/assertions/0/from/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes
  - field /steps/1/assertions/0/from/step: capture must refer to an earlier step
  - field /steps/2/assertions/0/from: field is not allowed for this operator
```

How error output is built:

- Every message is a fixed string.
- A location is either `contract`, `line N, column M` (from the JSON parser), or `field <pointer>` built only from schema field names and array indexes.
- Values, unknown field names and file paths from the input are never echoed.
- At most 32 issues are listed. If there are more, the list ends with `  - further issues were omitted`.
- Semantic checks report contract fields and step count first, then duplicate step IDs, then each step and its assertions in array order.
- Malformed JSON, wrong types (including an array where an object is required, or `null` for `pointer` or `from`), unknown, missing and duplicate fields stop parsing. Only that first issue is reported, by line and column. Semantic issues (target, slugs, limits, paths, pointers, captures and similar) are all collected together.

Other fixed outputs (stderr, exit 2):

| Situation | stderr |
| --- | --- |
| File missing, a directory, or unreadable | `error: the contract file could not be read; nothing was validated` |
| Path names a network, device or verbatim location (see below) | `error: the contract file could not be read; nothing was validated` |
| File larger than 65536 bytes | `error: contract is invalid` then `  - contract: contract exceeds the 65536-byte limit` |
| Zero or more than one path | ``error: `validate` expects exactly one contract file path; see `briven --help` `` |

Validation only reads the file. It reads at most 65537 bytes, so oversized files are rejected without being read in full, and it never modifies the file. The validate command never constructs an HTTP client.

### Network and device paths are rejected

Before any file is opened, the contract path is checked lexically, on its raw characters and without asking the operating system. It is rejected if:

- its first two characters are both separators, `\` or `/`, in any combination. This covers UNC shares (`\\server\share\...`), extended UNC (`\\?\UNC\...`), verbatim paths (`\\?\C:\...`), the device namespace (`\\.\...`, for example `\\.\pipe\...`), and their forward-slash and mixed forms such as `//server/share`, `//?/C:/...`, `\/server` or `/\.\...`;
- it starts with the NT object prefix `\??\` or `/??/`.

On Windows, the loader also rejects path components named `CON`, `CONIN$`, `CONOUT$`, `PRN`, `AUX`, `NUL`, `COM1` through `COM9` or `LPT1` through `LPT9`, including superscript digits ¹, ² and ³. Case, trailing spaces, extensions and stream suffixes do not make these names safe to open.

A rejected path produces the same fixed "could not be read" message and exit 2 as a missing file, and the path is never printed. Because no open is attempted, a rejected path never makes Windows contact a file server or open a device.

Ordinary local paths are passed to the operating system exactly as given, even if they are not valid Unicode. They are never converted, so they cannot be redirected to a similarly named file. Accepted forms include `contract.json`, `.\contract.json`, `contracts\contract.json`, `C:\contracts\contract.json`, `C:/contracts/contract.json` and `\contracts\contract.json` (rooted on the current drive).

```powershell
# Rejected before any open; exit 2, fixed message, no network access:
.\target\debug\briven.exe validate "\\?\$PWD\examples\invoice.contract.json"; $LASTEXITCODE   # 2
# Accepted: the same file through a plain path:
.\target\debug\briven.exe validate "$PWD\examples\invoice.contract.json"; $LASTEXITCODE        # 0
```

The check is lexical only. It cannot detect mapped drives, `subst` drives, symbolic links or junctions. Use a trusted local filesystem. The prefix rules apply on all platforms, so Unix paths starting with `//` or `/\` are also rejected.

## Run options

```text
briven run <contract.json> [--base-url <loopback-origin>] [--format text|json]
```

The default origin is `http://127.0.0.1:8089`. Supply only `http://127.0.0.1:<port>` or `http://[::1]:<port>` with port 1–65535, without a trailing slash. Hostnames, proxy settings, credentials, redirects and retries are unsupported. A redirect is evaluated as the original response. The request limit is 5 seconds including streaming, the workflow limit is 30 seconds and each response is capped at 256 KiB. A response that arrives within the limits is always evaluated, so an assertion failure is reported as exit 1 even if the 30-second limit passes during evaluation. The mock binds 127.0.0.1 only. `--port 0` selects an available port and the mock prints the chosen origin. Modes are `healthy`, `regression` (invoice retrieval adds one minor unit) and `duplicate-replay` (a payment replay with the same idempotency key creates a new payment). A POST to `/invoices` replaces the single in-memory invoice. `/payments` remembers the most recent idempotency key.

| Exit | Meaning |
| --- | --- |
| 0 | Help, version, valid contract or passed run |
| 1 | Assertion failure |
| 2 | Usage, invalid origin or invalid/unreadable input |
| 3 | Execution error, cancellation during execution, server or output failure |

Text is the default output. With `--format json`, a parsed run command emits a single JSON document on stdout, including for invalid input and execution errors. Parser usage errors go to stderr. [docs/result-format.md](docs/result-format.md) documents result v1 field by field, with the exit codes and the proposed stability promise. No response bodies, headers, actual values or expected values are included. IDs and pointers are visible, so never put sensitive information in them.

For invalid input, the text output names the category without echoing the input: `contract file unreadable`, `invalid contract` or `forbidden origin`, followed by a fixed hint.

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

Only successful steps supply captures. Status-only assertions work even when the body is not JSON.

## Troubleshooting

| Symptom | Recovery |
| --- | --- |
| `toolchain '1.100.1-x86_64-pc-windows-gnu' is not installed` | Run the `rustup toolchain install` command above. Do not edit `rust-toolchain.toml`. |
| Linker or `dlltool` errors | Confirm that the GNU toolchain installed completely (`rustup component list --toolchain 1.100.1-x86_64-pc-windows-gnu --installed`). Report the exact error rather than switching to MSVC without approval. |
| Cargo cannot download crates | Check network access to crates.io. Do not change dependency versions or delete `Cargo.lock` to work around it. |
| `--locked` fails because the lock file needs updating | Do not regenerate `Cargo.lock`. Compare the manifests with the lockfile and report the difference for review. |
| A contract you wrote reports `line 1, column 1: input is not well-formed UTF-8 JSON` | The file probably starts with a UTF-8 byte-order mark, or is UTF-16. Windows PowerShell 5.1 writes a BOM with `Set-Content -Encoding UTF8` and UTF-16 with `>`, and both are rejected. Re-save it without a BOM, for example `[System.IO.File]::WriteAllText("$PWD\my.contract.json", $text)`, or in PowerShell 7 use `Set-Content -Encoding utf8NoBOM`. |
| `the contract file could not be read` | Check that the path exists, is a file rather than a directory, and is readable. The path is deliberately not printed. |
| `could not be read` for a path that starts with `\\`, `//`, `\\?\` or `\??\` | This is intended. Copy the contract to a local drive and pass a plain path such as `C:\work\my.contract.json` or `.\my.contract.json`. If a tool produced a `\\?\` path, for example from path canonicalization, remove that prefix. Do not work around the guard. |
| Windows CLI test fails with `the repository must be on a local drive letter` | Move the checkout from a network share to a local drive such as `C:\` and run the checks again. |
| `cargo fmt --check` reports a diff | Run `cargo fmt --all`, review the diff, then check again. |
| Clippy warnings | Fix the code. Do not add `allow` attributes or drop `-D warnings`. |

## Limitations

- The lexical path checks rely on trusted local drives and links.
- A rejected network or device path reuses the generic "could not be read" message. This is less specific than a dedicated message, but the output stays fixed and the CLI is unchanged.
- Shape and syntax errors report only the first problem. Their classification depends on the start of serde_json's error messages, which is stable while `Cargo.lock` is unchanged.
- Duplicate keys nested inside an `expected` or `json` literal are not rejected; the last value wins.
- Dependency licenses are listed in [docs/licensing.md](docs/licensing.md) from Cargo metadata. Distributing prebuilt binaries would also need a third-party notices file, which does not exist yet.
- `contract_sha256` hashes exact bytes. `.gitattributes` keeps JSON files under `examples/` and every `*.contract.json` file LF on all platforms, so the examples hash identically on Windows and Linux (`crates/runner/tests/examples.rs` checks this). A contract stored under another name can still be converted by Git and hash differently.
- Linux is covered only by the CI demo job, which has not run yet. macOS is unverified.

- Local file loading assumes ordinary files on a trusted machine. Execution deadlines apply to the workflow after file loading. Hosted CI has not been verified.

## License

Copyright 2026 David Rudoy.

Briven is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions. See [CONTRIBUTING.md](CONTRIBUTING.md), and report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).
