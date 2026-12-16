# Invariant

Invariant checks a local API against an explicit JSON contract. The demo catches a changed invoice amount even though both requests still return HTTP 200 with the same JSON shape. See [SPEC](docs/SPEC.md) and [ROADMAP](docs/ROADMAP.md).

**M2 local runner.** Use fake data and trusted local services only. The demo performs a real POST to a loopback port. It provides no evidence about an external provider.

## Workspace layout

| Path | Package | Kind | Depends on |
| --- | --- | --- | --- |
| `crates/contract` | `invariant-contract` | library | `serde` (derive), `serde_json` |
| `crates/runner` | `invariant-runner` | library | `invariant-contract`, Tokio, Reqwest, Serde, serde_json, sha2, time, uuid |
| `crates/cli` | `invariant` (binary `invariant`) | binary | `invariant-runner`, Tokio, serde_json |
| `crates/mock-api` | `invariant-mock` (binary `invariant-mock`) | binary | Axum, Tokio, Serde, serde_json |

All packages are version `0.1.0`, edition 2021, `publish = false`, and use workspace resolver 2. The toolchain is pinned in `rust-toolchain.toml` to `1.100.1-x86_64-pc-windows-gnu`, with `rustfmt` and `clippy`.

See Cargo.lock for resolved versions. [ADR 0004](docs/decisions/0004-local-runner.md) records M2 transport, evidence and dependency decisions.

Decisions:

- [docs/decisions/0002-rust-foundation.md](docs/decisions/0002-rust-foundation.md): stack and M0 scope. This is the historical M0 record. Its "std only" statement is superseded for `invariant-contract` by the locked serde dependencies.
- [docs/decisions/0003-contract-semantics.md](docs/decisions/0003-contract-semantics.md): M1 contract format, validation, pointer and equality semantics, and contract path locality.

## Prerequisites (Windows)

- Windows with PowerShell (Windows PowerShell 5.1 or PowerShell 7).
- [rustup](https://rustup.rs/) installed and on `PATH`.
- The pinned toolchain. Install it explicitly so builds do not depend on rustup auto-install behaviour:

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
```

- Install x86_64 MinGW-w64 GNU binutils with both `dlltool.exe` and `as.exe` on PATH. MSYS2 UCRT64 binutils 2.47 was tested. The pinned Rust distribution alone lacked the assembler on the verified machine. Check with `Get-Command dlltool.exe, as.exe`.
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

The workspace tests use fake responses and dynamic loopback ports. The demo test builds the CLI offline with the same lockfile and launches both binaries. Run the full workspace build first to populate the Cargo cache.

Tests that need files on disk create them in the system temp directory, and only with exclusive creation. An existing file with the same name is never overwritten: the test picks another name. Tests delete only files they created. A regression test in the runner and in the CLI integration tests checks that a pre-existing file survives unchanged.

The network and device path tests use no network:

- Runner unit tests pass synthetic host-named paths (for example `\\server\share\contract.json`) through an injected opener that panics if it is ever called. This proves rejection happens before any open.
- CLI integration tests use the real local example file with and without verbatim, device, NT-object and mixed-separator prefixes. Host-named shares appear only in synthetic runner tests.

The CLI suite also verifies exit 3 when a closed output pipe prevents writing either a valid result or an invalid contract diagnostic. Local verification is separate from hosted CI. The local handoff is in `.invariant-agents/handoff-2026-12-16.md` on the audited checkout.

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
| Zero or more than one path | ``error: `validate` expects exactly one contract file path; see `invariant --help` `` |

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
.\target\debug\invariant.exe validate "\\?\$PWD\examples\invoice.contract.json"; $LASTEXITCODE   # 2
# Accepted: the same file through a plain path:
.\target\debug\invariant.exe validate "$PWD\examples\invoice.contract.json"; $LASTEXITCODE        # 0
```

The check is lexical only. It cannot detect mapped drives, `subst` drives, symbolic links or junctions. Use a trusted local filesystem. The prefix rules apply on all platforms, so Unix paths starting with `//` or `/\` are also rejected.

## Run the local demo

In PowerShell, start the mock and wait for it to print its origin.

```powershell
.\target\debug\invariant-mock.exe --mode healthy --port 8089
```

In a second terminal at the repository root, run the example.

```powershell
.\target\debug\invariant.exe run examples/invoice.contract.json
$LASTEXITCODE
```

Both steps pass and the exit code is 0. Stop the mock with Ctrl+C, start it with `--mode regression` on the same port and repeat the run. Creation still returns 1000. Retrieval returns 1001. The failed check is `json_equals_capture` at `/amount_minor`, exit 1. Both modes use HTTP 200 and the same response shape. A POST replaces the single invoice. The mock binds 127.0.0.1 only. Port 0 selects an available port.

```powershell
.\target\debug\invariant.exe run examples/invoice.contract.json --base-url http://127.0.0.1:8089 --format json
```

The default origin is `http://127.0.0.1:8089`. Supply only `http://127.0.0.1:<port>` or `http://[::1]:<port>` with port 1–65535, without a trailing slash. Hostnames, proxy settings, credentials, redirects and retries are unsupported. A redirect is evaluated as the original response. The request limit is 5 seconds including streaming, the workflow limit is 30 seconds and each response is capped at 256 KiB.

| Exit | Meaning |
| --- | --- |
| 0 | Help, version, valid contract or passed run |
| 1 | Assertion failure |
| 2 | Usage, invalid origin or invalid/unreadable input |
| 3 | Execution error, cancellation during execution, server or output failure |

### Result v1

Text is the default. With `--format json`, a parsed run command emits a single stdout document. Parser usage errors go to stderr. The report includes `schema_version`, UUID `run_id`, `contract_id`, SHA-256 of exact contract bytes in `contract_sha256`, UTC `started_at`, `duration_ms`, `runner_version`, `environment`, `status`, `reason` and ordered `steps`. Status is `passed`, `assertion_failed`, `invalid` or `execution_error`. Invalid inputs have a null ID. Unreadable and oversized inputs have no complete hash.

Steps report ID, status, duration, reason and ordered assertions with operator, applicable pointer, outcome and fixed failure reason. A failed step stops execution. Later steps are skipped and have no assertion results. No response bodies, headers, actual values or expected values are included. IDs and pointers are visible, so never put sensitive information in them.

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
- Cargo license metadata was inspected locally. A review of license texts and distribution obligations remains open.

- Local file loading assumes ordinary files on a trusted machine. Execution deadlines apply to the workflow after file loading. Hosted CI has not been verified.
