# Result format v1

`briven run <contract.json> --format json` writes exactly one JSON document, followed by a newline, to stdout on every run outcome once the arguments have been parsed. The document is ASCII: a character outside ASCII, which only a pointer written in the contract can bring in, appears as a `\uXXXX` escape. Usage errors in the arguments go to stderr instead, with exit 2 and no JSON document. The default `--format text` output is for people. It is not covered by the stability promise below.

`briven run … --history <dir>` saves this same document, byte for byte, as one file per run, whichever format the run printed. [history.md](history.md) describes the folder and the report `briven history` builds from it.

This document describes runner `0.1.0` (`schema_version` 1). SPEC section 5 is authoritative where they differ.

Contract format v2 ([ADR 0010](decisions/0010-contract-v2-remote.md)) added two optional fields, one operator and several fixed reasons within `schema_version` 1. They are marked **v2** below. v0.3 ([ADR 0011](decisions/0011-adoption.md)) added two more fixed reasons, for GitHub tokens, and no field; they are marked **since v0.3**. The result of a v1 contract has exactly the fields and values it had before. Its bytes differ in one case: a pointer with characters outside ASCII is now written with `\uXXXX` escapes, which parse to the same string.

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

## Example with format v2 fields

This is the Stripe pack's pagination contract run against the local Stripe-shaped mock in its `stripe-page-overlap` mode, with `--base-url`, `--allow-env STRIPE_TEST_KEY` and a fake key. It was captured on 2026-12-17 (local time) on Windows and pretty-printed. The process exited with code 1. The first four steps, which passed, are left out here.

```json
{
  "schema_version": 1,
  "run_id": "6684f6cc-8716-41a6-9d17-9c7988b5dd83",
  "contract_id": "stripe-invoice-item-pagination",
  "contract_sha256": "81ee8385f8b45594457c03abae21bb79e098423fa191caaf493c6f02b73e7142",
  "started_at": "2026-12-18T03:08:57.2029752Z",
  "runner_version": "0.1.0",
  "environment": "local-demo",
  "duration_ms": 7,
  "status": "assertion_failed",
  "reason": null,
  "steps": [
    {
      "id": "one-page",
      "status": "passed",
      "duration_ms": 0,
      "assertions": [
        {"operator": "status_is", "outcome": "passed", "reason": null},
        {"operator": "json_equals", "pointer": "/object", "outcome": "passed", "reason": null},
        {"operator": "json_equals", "pointer": "/has_more", "outcome": "passed", "reason": null},
        {"operator": "json_items_unique", "pointer": "/data", "outcome": "passed", "reason": null}
      ],
      "reason": null
    },
    {
      "id": "paged",
      "status": "assertion_failed",
      "duration_ms": 1,
      "pages": 2,
      "assertions": [
        {"operator": "status_is", "outcome": "passed", "reason": null},
        {"operator": "json_equals", "pointer": "/object", "outcome": "passed", "reason": null},
        {"operator": "json_items_unique", "pointer": "/data", "outcome": "failed", "reason": "an item appears more than once"}
      ],
      "reason": null
    }
  ]
}
```

The run used a mock, so `environment` is `local-demo` and there is no `host`, although the contract's target is `remote`. The document does not contain the key, the variable's name, the customer or item IDs, the cursor, or the query strings.

The same contract with no flags is refused before any request (exit 2):

```json
{"schema_version":1,"run_id":"11e01c86-7001-4745-b90e-5a662cc4a7ff","contract_id":null,"contract_sha256":"81ee8385f8b45594457c03abae21bb79e098423fa191caaf493c6f02b73e7142","started_at":"2026-12-18T03:08:57.2292855Z","runner_version":"0.1.0","environment":"local-demo","duration_ms":0,"status":"invalid","reason":"remote host not confirmed","steps":[]}
```

No result with `"environment": "remote"` is shown: this document's examples all come from loopback runs, and no result of the founder's run against Stripe's test mode is kept in the repository. In such a result `environment` is `remote` and `"host": "api.stripe.com"` follows it.

## Top-level fields

Every field except `host` is always present. A field that has no value is `null`, never missing. `host` is the one exception: it is omitted when it does not apply.

| Field | Type | Meaning |
| --- | --- | --- |
| `schema_version` | integer | Always `1` for this format. |
| `run_id` | string | Random UUID v4 (36 characters, lowercase, hyphenated). It is new for every run. It is not derived from the contract. |
| `contract_id` | string or `null` | The contract's `id`. `null` whenever `status` is `invalid`, even if the file parsed. |
| `contract_sha256` | string or `null` | Lowercase hex SHA-256 of the exact bytes read from the contract file, including whitespace and line endings. `null` when the file could not be read or was larger than 65,536 bytes. Present for invalid contracts and forbidden origins. |
| `started_at` | string | UTC wall-clock start time in RFC 3339, ending in `Z`. The number of fractional-second digits varies by platform. Use it for display and ordering, not for duration. |
| `runner_version` | string | Version of the `briven-runner` crate that produced the result. |
| `environment` | string | Where the observation was made. `local-demo`: a loopback origin, including a `remote` contract pointed at a local mock with `--base-url`. `remote` (**v2**): the contract's confirmed HTTPS host. An `invalid` result always says `local-demo`, because no request was made. |
| `host` | string, optional | **v2.** The confirmed remote host, for example `api.stripe.com`. Present only when `environment` is `remote`; otherwise omitted, not `null`. |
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
| `pages` | integer, optional | **v2.** How many responses a step with `paginate` received, from 1 to its `max_pages`. When a later page could not be fetched, it counts the pages that were read. Omitted for every other step, for skipped steps and when the step's first request failed. |
| `assertions` | array | One entry per assertion, in contract order. Every assertion of an evaluated step is reported, even after one fails. Empty for `skipped` and `execution_error` steps. On a paginated step an assertion is reported once for all pages. **v2:** on a paginated step whose list was not read to its end, only failed assertions are listed; see [Unfinished lists](#unfinished-lists). |
| `reason` | string or `null` | The fixed execution-error category for an `execution_error` step, otherwise `null`. |

Execution stops at the first step that does not pass. Every later step is reported as `skipped` with no assertions. A skipped check was never run, so it is never counted as passed.

## Assertion fields

| Field | Type | Meaning |
| --- | --- | --- |
| `operator` | string | `status_is`, `json_equals`, `json_exists`, `json_equals_capture` or (**v2**) `json_items_unique`. |
| `pointer` | string | The RFC 6901 pointer from the contract. **Omitted** (not `null`) for `status_is`, which has no pointer. For `json_items_unique` it is the pointer to the array; its `key`, `from` and counts are not reported. |
| `outcome` | string | `passed` or `failed`. |
| `reason` | string or `null` | A fixed failure reason when `outcome` is `failed`, otherwise `null`. |

## Run status and exit codes

Exit code and `status` agree, except when a result could not be written or saved, as the last two rows of the table state.

| Exit | `status` | When |
| --- | --- | --- |
| 0 | `passed` | Every step ran and every assertion passed. |
| 1 | `assertion_failed` | A response was received and evaluated, and at least one assertion failed. |
| 2 | `invalid` | The contract file was unreadable or invalid, or `--base-url` was not allowed. **v2:** or the destination, the host, the secret's variable or the credential was refused. No request was made, and for every reason listed before `secret environment variable not set` below, no environment variable was read. |
| 2 | (no document) | Command-line usage error, reported on stderr. With `--history`, also a history folder that could not be created, is not a folder or takes no file; nothing was run. |
| 3 | `execution_error` | A request could not be completed or evaluated: connection failure, timeout, deadline, oversized response, HTTP failure or cancellation. **v2:** or a captured value could not be placed in a request, a request would have carried the secret outside its header, or a paginated list could not be read to its end. |
| 3 | (document may be missing) | The result could not be written to stdout. |
| 3 | `passed` | Only with `--history`: the run passed and its result was printed, but the file could not be saved, which stderr says. A run with any other status keeps its own exit code when saving fails. |

### Unfinished lists

**v2.** A paginated list is unfinished when it could not be read to its end: a page did not say how to continue, `max_pages` responses were read, or a page after the first could not be fetched. An unfinished list is never shown as passed, and what was read is still evaluated.

- Only a failure that more pages could not undo is reported: a check that failed on a page that was read, an item without its key, a repeated item, or more distinct items than the expected count. Fewer items than the expected count is not a failure of a list that was cut short.
- If there is such a failure, the step is `assertion_failed` (exit 1). Its `assertions` hold the failed checks only. A check that did not fail is left out, because it was not evaluated on the whole list.
- If there is none, the step is `execution_error` (exit 3) with the reason the list stopped and no assertions.

So a regression that is visible on the first page is reported as a regression even when a later page times out, and a timeout in the middle of a list is never reported as missing items.

An assertion failure always wins over the time limits. Once a response has been received, it is evaluated, and its outcome stands even if the 30-second run deadline passes during or after evaluation. The deadline gives exit 3 only when it stops a response from being received or a later step from being sent. A cancellation (Ctrl+C) that arrives before the run would pass gives exit 3, never exit 0.

`skipped` appears only on steps, never as a run status.

## Fixed reasons

Reasons are fixed English strings chosen by the runner. They never contain input or response data.

| Where | Status | Reason |
| --- | --- | --- |
| run | `invalid` | `contract file unreadable`: missing, a directory, unreadable, or a network, device or verbatim path |
| run | `invalid` | `invalid contract`: over 65,536 bytes or not a valid v1 or v2 contract (`briven validate <file>` lists the issues) |
| run | `invalid` | `forbidden origin`: `--base-url` is not `http://127.0.0.1:<port>` or `http://[::1]:<port>` |
| run | `invalid` | **v2** `invalid allowed host`: the `--allow-host` value is not a lowercase DNS name |
| run | `invalid` | **v2** `remote host not confirmed`: the contract's target is `remote`, and neither `--allow-host` with its host nor `--base-url` was given |
| run | `invalid` | **v2** `contract declares no remote host`: `--allow-host` was given for a `local-demo` or v1 contract |
| run | `invalid` | **v2** `conflicting destination options`: `--base-url` and `--allow-host` were given together |
| run | `invalid` | **v2** `loopback origin not confirmed`: a `local-demo` contract with `auth` was run without `--base-url`. A secret is not sent to the default origin. |
| run | `invalid` | **v2** `remote transport unavailable`: this binary was built without the `https` feature |
| run | `invalid` | **v2** `invalid allowed environment variable`: the `--allow-env` value is not a variable name |
| run | `invalid` | **v2** `secret environment variable not confirmed`: the contract has `auth`, and `--allow-env` does not name its variable |
| run | `invalid` | **v2** `secret environment variable not set`: the confirmed variable is unset or empty |
| run | `invalid` | **v2** `secret value unusable`: the value is not 1 to 512 visible ASCII characters |
| run | `invalid` | **v2** `live credential refused`: a part of the value, split at `_`, `-` and `.`, is `live`, `prod` or `production`, for example `sk_live_…` |
| run | `invalid` | **v2** `credential is not a test-mode key for this host`: a contract for `api.stripe.com` got a value that does not start with `sk_test_` or `rk_test_` |
| run | `invalid` | **v2** `credential is a test-mode key for another host`: a value that starts with `sk_test_` or `rk_test_` was given to a contract that does not declare `api.stripe.com` |
| run | `invalid` | **v2, since v0.3** `credential is not a token for this host`: a contract for `api.github.com` got a value that does not start with `github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_` |
| run | `invalid` | **v2, since v0.3** `credential is a token for another host`: a value that starts with one of those prefixes, or holds one right after a character that is not a letter or a digit, or holds one that 20 or more letters or digits follow, was given to a contract that does not declare `api.github.com` |
| run and step | `execution_error` | `connection failed` |
| run and step | `execution_error` | `request timed out` (5 seconds per request) |
| run and step | `execution_error` | `run deadline exceeded` (30 seconds per run) |
| run and step | `execution_error` | `response exceeds 256 KiB` |
| run and step | `execution_error` | `HTTP exchange failed` |
| run and step | `execution_error` | `run cancelled` |
| run and step | `execution_error` | **v2** `captured value unusable in request`: a value needed for a path, query, form or JSON body is missing, is not a string or integer, is empty or over 1024 bytes, or is `.` or `..` as a path segment. The request was not sent. |
| run and step | `execution_error` | **v2** `request would carry the secret outside the Authorization header`: a captured value put the secret, as it is, percent-encoded or JSON-escaped, into the request's path, query, headers or body. The request was not sent. |
| run and step | `execution_error` | **v2** `pagination cursor unavailable`: a page did not say how to continue. It was not JSON, `has_more` was not a boolean, `has_more` was true without a cursor, the items were not an array, the last item of a page that is not empty had no key value, or the cursor was not a string or integer of at most 1024 bytes. |
| run and step | `execution_error` | **v2** `page limit exceeded`: `max_pages` responses were read and the list had not ended |
| run | `execution_error` | `runtime unavailable` (the CLI could not start its async runtime) |
| assertion | `failed` | `response status differs from the expected status` |
| assertion | `failed` | `response body is not valid JSON` |
| assertion | `failed` | `no value exists at the pointer` |
| assertion | `failed` | `value differs from the expected value` |
| assertion | `failed` | `the referenced step has no captured JSON body` |
| assertion | `failed` | `no value exists at the capture pointer` |
| assertion | `failed` | **v2** `value is not an array` |
| assertion | `failed` | **v2** `an item has no value at the key pointer` |
| assertion | `failed` | **v2** `an item appears more than once` |
| assertion | `failed` | **v2** `item count differs from the expected count` |

## What is never included

- Request or response bodies, headers, status codes, cookies or credentials.
- Actual or expected values. They are left out by design, not redacted by keyword.
- The base URL or the contract file path.
- Operating-system error text.
- **v2:** the credential, in whole or in part, and the name of the environment variable it came from; header, query and form values; captured values and pagination cursors; `--allow-host` and `--allow-env` values that were refused.

The credential is kept out by construction, not by filtering. A result is built from fixed strings and contract-authored names, and no field of it is ever filled from a response, a request or the environment. An API that echoes the credential back in a body, a header or a status line therefore cannot get it into a result or onto the screen. The text format is produced from the same fields. The tests check this in two ways: a planted key is searched for in every output, whole, in every eight-character piece and in hex, decimal and base64 forms, and every JSON result and text line is checked to hold only the fields and fixed strings listed in this document.

One thing a result does say about response data is whether a check passed. A contract that compares a response value with a literal therefore learns whether the two are equal, as any test does. If an API echoes a credential, a contract can confirm a guess of the whole value this way, never a part of it.

What is included comes from the contract author: the contract `id`, step `id`s and assertion `pointer`s. For a remote run it also includes the `host`, which the contract declared and the command line confirmed. Do not put sensitive information in them; format v2 refuses a contract whose text holds a Stripe key marker such as `sk_test_` (SPEC section 3A), and format v1 has no such check. The text format escapes control characters in pointers. The JSON format escapes control characters, DEL and every character outside ASCII.

The result describes one local observation. It is not cryptographic proof of any provider's behavior. `contract_sha256` identifies the exact input bytes, and is produced for any file that could be read, whether or not it is a contract. A Git checkout that converts line endings (for example `core.autocrlf=true` on Windows) produces different bytes and therefore a different hash for the same contract text. The repository's `.gitattributes` keeps `examples/` and `*.contract.json` files LF, so the example contracts hash identically on every platform.

## Stability promise (proposed for founder review)

Within `schema_version` 1:

- Existing fields keep their names, types and meaning. None are removed.
- The `status` and `outcome` values listed here keep their meaning, and exit codes keep their mapping to `status`.
- New fields may be added. Consumers must ignore fields they do not recognize. Format v2 used this: it added `host` and `pages`.
- New fixed `reason` strings may be added, for example for a new failure category. Consumers should treat an unknown reason as an opaque string and rely on `status` for decisions.
- Key order inside an object is not part of the format.

A change that breaks any of these promises increments `schema_version`. The human text format, timing values, and the exact wording of hints may change in any release.

This is a developer preview (runner 0.1.0). The promise above is the proposed contract for consumers from M3 onward. The founder has not yet approved it as a public commitment.
