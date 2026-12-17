# Result format v1

`briven run <contract.json> --format json` writes exactly one JSON document, followed by a newline, to stdout on every run outcome once the arguments have been parsed. Usage errors in the arguments go to stderr instead, with exit 2 and no JSON document. The default `--format text` output is for people. It is not covered by the stability promise below.

This document describes runner `0.1.0` (`schema_version` 1). SPEC section 5 is authoritative where they differ.

## Example from an actual run

This is the regression run from the README quickstart. It was captured on 2026-12-16 on Windows against the regression mock on port 8089 (then named `invariant-mock`); later renames changed no field. It is pretty-printed here; the CLI writes it on one line. The process exited with code 1.

```json
{
  "schema_version": 1,
  "run_id": "13589a44-2953-4199-b728-20623e06372c",
  "contract_id": "invoice-roundtrip",
  "contract_sha256": "68ca0220c728d6784b137257379e0f51bd1599325fb8374f13e7429a0ff5b156",
  "started_at": "2026-12-16T23:42:22.8618643Z",
  "runner_version": "0.1.0",
  "environment": "local-demo",
  "duration_ms": 3,
  "status": "assertion_failed",
  "reason": null,
  "steps": [
    {
      "id": "create",
      "status": "passed",
      "duration_ms": 2,
      "assertions": [
        {"operator": "status_is", "outcome": "passed", "reason": null},
        {"operator": "json_equals", "pointer": "/amount_minor", "outcome": "passed", "reason": null},
        {"operator": "json_equals", "pointer": "/currency", "outcome": "passed", "reason": null}
      ],
      "reason": null
    },
    {
      "id": "retrieve",
      "status": "assertion_failed",
      "duration_ms": 0,
      "assertions": [
        {"operator": "status_is", "outcome": "passed", "reason": null},
        {"operator": "json_equals_capture", "pointer": "/amount_minor", "outcome": "failed", "reason": "value differs from the expected value"},
        {"operator": "json_equals_capture", "pointer": "/id", "outcome": "passed", "reason": null}
      ],
      "reason": null
    }
  ]
}
```

The healthy run of the same contract had `"status": "passed"`, every assertion `"passed"`, and exit 0.

An invalid input produces a short document. This one was captured from `--base-url http://localhost:8089` (exit 2):

```json
{"schema_version":1,"run_id":"dd53cfd5-1869-4215-abae-a68a20dc14dc","contract_id":null,"contract_sha256":"68ca0220c728d6784b137257379e0f51bd1599325fb8374f13e7429a0ff5b156","started_at":"2026-12-16T23:42:22.9066543Z","runner_version":"0.1.0","environment":"local-demo","duration_ms":0,"status":"invalid","reason":"forbidden origin","steps":[]}
```

Neither document contains the amounts (1000 or 1001), the currency, the invoice ID value, the base URL, the contract path, or any header or body. That is by design. See [What is never included](#what-is-never-included).

## Top-level fields

All fields are always present. A field that has no value is `null`, never missing.

| Field | Type | Meaning |
| --- | --- | --- |
| `schema_version` | integer | Always `1` for this format. |
| `run_id` | string | Random UUID v4 (36 characters, lowercase, hyphenated). It is new for every run. It is not derived from the contract. |
| `contract_id` | string or `null` | The contract's `id`. `null` whenever `status` is `invalid`, even if the file parsed. |
| `contract_sha256` | string or `null` | Lowercase hex SHA-256 of the exact bytes read from the contract file, including whitespace and line endings. `null` when the file could not be read or was larger than 65,536 bytes. Present for invalid contracts and forbidden origins. |
| `started_at` | string | UTC wall-clock start time in RFC 3339, ending in `Z`. The number of fractional-second digits varies by platform. Use it for display and ordering, not for duration. |
| `runner_version` | string | Version of the `briven-runner` crate that produced the result. |
| `environment` | string | Always `local-demo` in v0.1. It labels where the observation was made. |
| `duration_ms` | integer | Whole milliseconds from a monotonic clock, from just after the file was read to the end of the run. |
| `status` | string | `passed`, `assertion_failed`, `invalid` or `execution_error`. See [Run status and exit codes](#run-status-and-exit-codes). |
| `reason` | string or `null` | A fixed category for `invalid` and `execution_error` runs. `null` for `passed` and `assertion_failed`. Details of an assertion failure are on its assertion. |
| `steps` | array | One entry per contract step, in contract order. Empty when `status` is `invalid`. |

## Step fields

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | string | The step's `id` from the contract. |
| `status` | string | `passed`, `assertion_failed`, `execution_error` or `skipped`. |
| `duration_ms` | integer | Monotonic milliseconds for this step's request and evaluation. `0` for skipped steps. |
| `assertions` | array | One entry per assertion, in contract order. Every assertion of an evaluated step is reported, even after one fails. Empty for `skipped` and `execution_error` steps. |
| `reason` | string or `null` | The fixed execution-error category for an `execution_error` step, otherwise `null`. |

Execution stops at the first step that does not pass. Every later step is reported as `skipped` with no assertions. A skipped check was never run, so it is never counted as passed.

## Assertion fields

| Field | Type | Meaning |
| --- | --- | --- |
| `operator` | string | `status_is`, `json_equals`, `json_exists` or `json_equals_capture`. |
| `pointer` | string | The RFC 6901 pointer from the contract. **Omitted** (not `null`) for `status_is`, which has no pointer. |
| `outcome` | string | `passed` or `failed`. |
| `reason` | string or `null` | A fixed failure reason when `outcome` is `failed`, otherwise `null`. |

## Run status and exit codes

Exit code and `status` always agree.

| Exit | `status` | When |
| --- | --- | --- |
| 0 | `passed` | Every step ran and every assertion passed. |
| 1 | `assertion_failed` | A response was received and evaluated, and at least one assertion failed. |
| 2 | `invalid` | The contract file was unreadable or invalid, or `--base-url` was not allowed. No request was made. |
| 2 | (no document) | Command-line usage error, reported on stderr. |
| 3 | `execution_error` | A request could not be completed or evaluated: connection failure, timeout, deadline, oversized response, HTTP failure or cancellation. |
| 3 | (document may be missing) | The result could not be written to stdout. |

An assertion failure always wins over the time limits. Once a response has been received, it is evaluated, and its outcome stands even if the 30-second run deadline passes during or after evaluation. The deadline gives exit 3 only when it stops a response from being received or a later step from being sent. A cancellation (Ctrl+C) that arrives before the run would pass gives exit 3, never exit 0.

`skipped` appears only on steps, never as a run status.

## Fixed reasons

Reasons are fixed English strings chosen by the runner. They never contain input or response data.

| Where | Status | Reason |
| --- | --- | --- |
| run | `invalid` | `contract file unreadable`: missing, a directory, unreadable, or a network, device or verbatim path |
| run | `invalid` | `invalid contract`: over 65,536 bytes or not a valid v1 contract (`briven validate <file>` lists the issues) |
| run | `invalid` | `forbidden origin`: `--base-url` is not `http://127.0.0.1:<port>` or `http://[::1]:<port>` |
| run and step | `execution_error` | `connection failed` |
| run and step | `execution_error` | `request timed out` (5 seconds per request) |
| run and step | `execution_error` | `run deadline exceeded` (30 seconds per run) |
| run and step | `execution_error` | `response exceeds 256 KiB` |
| run and step | `execution_error` | `HTTP exchange failed` |
| run and step | `execution_error` | `run cancelled` |
| run | `execution_error` | `runtime unavailable` (the CLI could not start its async runtime) |
| assertion | `failed` | `response status differs from the expected status` |
| assertion | `failed` | `response body is not valid JSON` |
| assertion | `failed` | `no value exists at the pointer` |
| assertion | `failed` | `value differs from the expected value` |
| assertion | `failed` | `the referenced step has no captured JSON body` |
| assertion | `failed` | `no value exists at the capture pointer` |

## What is never included

- Request or response bodies, headers, status codes, cookies or credentials.
- Actual or expected values. They are left out by design, not redacted by keyword.
- The base URL or the contract file path.
- Operating-system error text.

What is included comes from the contract author: the contract `id`, step `id`s and assertion `pointer`s. Do not put sensitive information in them. The text format escapes control characters in pointers. JSON escaping covers them in the JSON format.

The result describes one local observation. It is not cryptographic proof of any provider's behavior. `contract_sha256` identifies the exact input bytes. A Git checkout that converts line endings (for example `core.autocrlf=true` on Windows) produces different bytes and therefore a different hash for the same contract text. The repository's `.gitattributes` keeps `examples/` and `*.contract.json` files LF, so the example contracts hash identically on every platform.

## Stability promise (proposed for founder review)

Within `schema_version` 1:

- Existing fields keep their names, types and meaning. None are removed.
- The `status` and `outcome` values listed here keep their meaning, and exit codes keep their mapping to `status`.
- New fields may be added. Consumers must ignore fields they do not recognize.
- New fixed `reason` strings may be added, for example for a new failure category. Consumers should treat an unknown reason as an opaque string and rely on `status` for decisions.
- Key order inside an object is not part of the format.

A change that breaks any of these promises increments `schema_version`. The human text format, timing values, and the exact wording of hints may change in any release.

This is a developer preview (runner 0.1.0). The promise above is the proposed contract for consumers from M3 onward. The founder has not yet approved it as a public commitment.
