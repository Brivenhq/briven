# Briven — Master Product and Engineering Specification
Version 0.1 | 2026-12-15 | Status: proposed, pre-validation
Amended 2026-12-17 (founder-authorized, ADR 0010): sections 3A and 4A add contract format v2 and opt-in remote execution. Sections 2, 5, 6 and 7 were updated to match. Revised 2026-12-18 after independent code and security review (ADR 0010, "Changes after review"). Format v1 and its results are unchanged, with one exception that a v1 contract can reach: JSON output now escapes non-ASCII characters (section 5).

## 1. Mission and boundaries
Briven (formerly Plumb, and before that Invariant) continuously measures whether external APIs satisfy explicit behavioral contracts. The long-term thesis is a shared, independent compatibility evidence network. The v0.1 product is a local, deterministic test runner; it is not a proof of arbitrary software correctness, a production proxy, a security scanner, or an AI wrapper. All tests target owned or explicitly authorized systems. The name is provisional and has not been trademark-cleared. The website is briven.dev.

### Customer and hypothesis
Initial customer: a small B2B SaaS integration team maintaining a billing integration. Buyer: engineering lead. User: integration engineer. Hypothesis: versioned, reusable behavioral contracts and reproducible evidence reduce integration investigation time beyond existing CI and synthetic monitoring. Checkly already offers multistep checks and monitoring as code; contract testing tools also exist. A test runner alone is not a defensible business. Test whether reuse and independently confirmed observations create incremental value.

### Success and non-goals
First release: one local demo, one declarative contract format, one CLI, no cloud requirement. Detect a controlled semantic regression while HTTP status and schema remain unchanged. Prove repeatability and intelligible failure evidence. No dashboard, billing, AI, public registry, distributed execution, production credentials, arbitrary user scripts, or provider-specific integrations in the first milestone. Do not claim a sandbox observation proves production behavior.

## 2. Architecture and technology choices
Rust stable (pin tested toolchain), Cargo workspace, Tokio, Reqwest with rustls, Serde/serde_json, Clap, thiserror, tracing. Use JSON first: no YAML parser or general expression interpreter until needed. Keep network transport behind a trait; assertion and contract validation logic must be pure and testable. Future cloud: Axum + SQLx + PostgreSQL, Next.js/TypeScript/Tailwind and a managed identity provider; a PostgreSQL job queue is sufficient at pilot scale. Use Docker Compose for local cloud development only when required. Pin actual compatible dependency versions and commit lockfiles after running tests; no guessed versions. Use maintained packages and review their licenses. No graph DB, Redis, Kafka, Kubernetes, or AI model in MVP.

Proposed repository (create only milestone-required directories):
```
Cargo.toml
Cargo.lock
rust-toolchain.toml
CLAUDE.md
README.md
docs/
  SPEC.md
  ROADMAP.md
  decisions/
crates/
  contract/       # data types, strict validation, selectors, assertions
  runner/         # workflow execution and injectable transport
  cli/            # package briven, binary briven
  mock-api/       # local controlled demonstration, later kept as test fixture
examples/
  invoice.contract.json
  fixtures/
contracts/
  stripe-test/    # format v2 contract pack for Stripe test mode (section 3A)
.github/workflows/ci.yml
# later, only after milestone approval:
apps/api/
apps/worker/
apps/web/
migrations/
```
Dependencies: cli -> runner -> contract; mock-api is independent; contract cannot depend on runner or CLI. No network access from assertions. Prefer small modules and explicit types; no unnecessary abstraction or microservices. Use UTC timestamps and monotonic elapsed durations. TLS is compiled only with the `https` cargo feature of `briven-runner` and `briven` (Reqwest's rustls support, which needs a C compiler to build); the default build is loopback-only.

## 3. Contract format v1
JSON object, strict deserialization (reject unknown fields). Required: `version` (integer 1), `id` (stable slug), `target` (literal `local-demo` for v0.1), `steps` (1–10). Each step: unique slug `id`, `method` (GET or POST), literal relative `path` starting `/` (no origin, query, fragment or dot segments in v0.1), optional `json` body for POST, nonempty `assertions` (max 20). Slug pattern `[a-z][a-z0-9_-]{0,63}`. File cap 64 KiB. No dynamic URLs, headers, authentication, arbitrary commands, or expressions. Treat input as untrusted. Contract validation is complete before any request.

Assertion operators (exact field names, tagged by `op`):
- `status_is`: `expected` integer 100–599.
- `json_equals`: `pointer` (RFC 6901), `expected` JSON literal.
- `json_exists`: `pointer`; JSON null counts as present, missing does not.
- `json_equals_capture`: `pointer`, `from` object with earlier `step` and `pointer`.

A capture is a read from an earlier successful step's JSON body held in memory, not a separately declared variable. No forward references, cycles or captures from failed steps. Validate pointer syntax including escaping; distinguish missing and null. JSON equality is structural and type-sensitive, without string/number coercion. v1 monetary values are integers in minor units; decimal rounding is not part of v0.1. Objects compare without key ordering; arrays preserve order. Choose and document numeric equality semantics consistent with serde_json, including 1 vs 1.0; test the choice. If a JSON assertion needs invalid/non-JSON response data, classify as assertion failure with sanitized reason; status-only assertions do not require JSON.

Example (illustrative and supported by the required mock API):
```json
{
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
        {"op": "json_equals_capture", "pointer": "/amount_minor", "from": {"step": "create", "pointer": "/amount_minor"}},
        {"op": "json_equals_capture", "pointer": "/id", "from": {"step": "create", "pointer": "/id"}}
      ]
    }
  ]
}
```
The mock stores a single test invoice in memory per instance. Healthy GET returns amount 1000; regression mode GET returns 1001 (same field types, structure and 200 status). Both modes create the same record; repeat POST replaces the demo record. This artificial fixture intentionally does not model real billing idempotency or concurrency. It also serves `POST /payments` with a body `idempotency_key`, remembering only the most recent key, as a simplified idempotency demo; this is not a model of real billing idempotency. Use isolated instances for parallel tests.

## 3A. Contract format v2 (2026-12-17, ADR 0010)
`"version": 2` selects format v2. A `"version": 1` document is parsed by the v1 rules above, unchanged, and a v2 field in it is an unknown field. Every v1 rule still holds in v2: strict JSON objects, unknown fields rejected at every level, explicit `null` rejected for optional fields, the same slugs, limits and operators, the 64 KiB file cap, and complete validation before any request. Nothing in a contract is executed or interpolated.

Top level: `version` (integer 2), `id`, `target` (`local-demo` or `remote`), `steps` (1–10), and optionally:
- `allow_hosts`: required when `target` is `remote` and forbidden otherwise. Exactly one host: a lowercase DNS name of at most 253 bytes with at least two labels, whose last label starts with a letter. No scheme, port, path, userinfo, wildcard or IP address.
- `auth`: `{"scheme": "bearer", "token": {"env": "NAME"}}` with `NAME` matching `[A-Z][A-Z0-9_]{0,63}`. A contract holds the name of an environment variable, never a secret value.
- `allow_headers`: at most 8 header names that steps may send.

Step fields added to v1's `id`, `method`, `path`, `json` and `assertions`:
- `path` may contain whole-segment placeholders `{name}` (`[a-z][a-z0-9_]{0,31}`). Each is bound by one `path_params` entry `{name, from: {step, pointer}}` (at most 4). An unbound placeholder or an unused entry is invalid.
- `headers`: at most 8 literal `{name, value}` pairs. A name matches `[A-Za-z][A-Za-z0-9-]{0,63}`, must be listed in `allow_headers` (compared without regard to case) and must not repeat. Never allowed, even when listed: `Host`, `Content-Length`, `Content-Type`, `Connection`, `Keep-Alive`, `Proxy-Authenticate`, `Proxy-Authorization`, `Proxy-Connection`, `TE`, `Trailer`, `Transfer-Encoding`, `Upgrade`, `Authorization`, `Cookie`, `Set-Cookie`, `Expect`, `Accept-Encoding`, `Content-Encoding`, and the method overrides `X-HTTP-Method-Override`, `X-HTTP-Method` and `X-Method-Override`, so a request is always the GET or POST the contract shows. A value is 1–256 visible ASCII characters; spaces are allowed inside it only.
- `query`: at most 16 entries, each `{name, value}` or `{name, from: {step, pointer}}`, sent in order. A name is 1–128 visible ASCII characters without spaces. A literal value is at most 1024 bytes without control characters.
- `form`: at most 32 entries of the same shape, POST only, sent as `application/x-www-form-urlencoded`. Not together with `json`.
- `json_set`: at most 8 `{pointer, from}` entries. Each replaces an existing location below the root of the `json` body with a captured value, which keeps its JSON type. Entries must not overlap.
- `paginate` (GET only): `cursor`, either `{"pointer": p}` for a cursor field or `{"last_item": {"items": p, "key": p}}` for a key of the page's last item; `cursor_param`, the query parameter that carries the cursor, which must not repeat a `query` name; optional `has_more`, a pointer to a boolean; `max_pages` (1–20).

Captured values come only from earlier steps that passed and do not paginate. That holds for requests (`path_params`, `query`, `form`, `json_set`) and for assertions (`json_equals_capture.from`, `json_items_unique.from` and `count_from`): a reference to a paginated step is invalid. In a path, query or form, a captured value must be a non-empty string or an integer of at most 1024 bytes. It is percent-encoded except for the RFC 3986 unreserved characters, and a path value of `.` or `..` is refused. A value that cannot be used ends the step as an execution error before its request is sent.

On the wire a v2 request carries the headers the step lists, `Authorization` if the contract has `auth`, the content type of its body, and what the HTTP client adds itself: `Host`, `Accept: */*` and `Content-Length`. A POST without body bytes (no `json` and no `form`, or an empty `form`) is sent with `Content-Length: 0`. No `User-Agent` is sent. A v1 request is byte for byte what it was.

Two rules catch a credential pasted into a contract. Both make the contract invalid, and neither is a secret scanner: a key without one of these marks is not recognized.
- Key markers. No text of a v2 contract may hold `sk_live_`, `sk_test_`, `rk_live_`, `rk_test_` or `whsec_`, in any letter case. That covers identifiers, paths and their placeholder names, query and form names and values, header values, `cursor_param`, every pointer, and the strings and object keys of JSON bodies and of expected values. The one exception is the variable name in `auth`, which is a name and not a value.
- Authentication schemes. A literal header, query, form or JSON body value, or JSON body key, must not start with `Bearer ` or `Basic `, in any letter case. The rule is blunt on purpose: it also refuses an ordinary phrase such as `Basic plan` in those places.

Operator added in v2:
- `json_items_unique`: `pointer` (an array in this response), `key` (a pointer applied to each item; `""` is the whole item), optional `from` (0–9 arrays captured from earlier steps), and at most one of `expected_count` (integer 0–100000) and `count_from` (`{step, pointer}` to an integer). The entries of `from` must differ from one another. It passes when every referenced value is an array, every item has a value at `key`, no key value appears twice across all arrays under v1 JSON equality, and the number of distinct keys equals the count when one is given. On a paginated step all pages form one list. Every other operator must hold on every page. Section 4A item 6 says what is reported when a list could not be read to its end.

Request budget: a step counts as 1 request, or as `max_pages` if it paginates. A contract whose steps could send more than 50 requests is invalid.

## 4. Execution semantics
1. Read bounded file, parse, validate full contract. Invalid input makes zero requests.
2. Resolve `local-demo` to explicitly configured loopback origin (default http://127.0.0.1:8089). v0.1 accepts only literal 127.0.0.1 or ::1 and a valid port; no external network access, DNS, proxy, redirects, credentials or URL fragments. This remains the default; section 4A defines the only exception. Ensure all requests remain at origin. Only local development on trusted machine; do not expose runner as a public service.
3. Execute steps in order; each request timeout 5s, total deadline 30s, max response body 256 KiB enforced while streaming, bounded captured state. Disable automatic retries and redirects. A timeout/connection/body-limit failure is an execution error, not a confirmed provider change. Do not automatically retry writes. All outbound requests use the transport abstraction.
4. Evaluate assertions in order, capture JSON only from successful steps. Stop after failed step; mark remaining steps skipped. A passed step requires every assertion to pass. Do not claim skipped checks passed. No hidden retries or side effects.
5. Produce versioned result, sanitize errors, discard raw bodies after evaluation. No real customer data in fixtures. Cancellation releases resources and exits without a pass.

## 4A. Remote execution and secrets (format v2, opt-in)
The default is unchanged: loopback only. A request leaves the machine only when all of these hold: the binary was built with the `https` cargo feature; the contract's `target` is `remote`; `--allow-host` names the one host in its `allow_hosts`; and, if the contract has `auth`, `--allow-env` names its variable. Each of the two options is given at most once, so one run confirms one host and one variable, and a confirmation meant for one contract cannot serve another. Checks run in this order and the first failure ends the run as `invalid` (exit 2) with no request: contract, the `--allow-host` value, destination, transport capability, the `--allow-env` value, variable confirmation, then the secret (set, usable, not marked live, right kind of key for the host). The variable is read once, after everything before it has passed.

1. Destination. `local-demo` (and every v1 contract) runs against `--base-url` or the default loopback origin; `--allow-host` with such a contract is rejected. A `local-demo` contract with `auth` needs `--base-url`: a secret is never sent to the default origin, where whatever listens on that port would receive it without having been named. A `remote` contract runs against a loopback mock when `--base-url` is given without `--allow-host`, against its declared host when `--allow-host` names that host without `--base-url`, and is rejected otherwise, including when both are given.
2. Remote transport. HTTPS only, port 443, HTTP/1.1, one host per run. Certificate and host name verification are the TLS library's defaults and cannot be changed by any option. No redirects (a redirect response is evaluated as the response), no proxy (proxy environment variables are ignored), no retries, no connection reuse. The 5-second request limit, 30-second run limit and 256 KiB streamed response cap of section 4 apply. The resolver answers only for the confirmed host and discards every address that is not public unicast (loopback, private, shared, link-local, unique-local, multicast, reserved and documentation ranges), so the run fails rather than contact such an address. The request URL is built from the confirmed host and the encoded target, and is refused if parsing changes it.
3. Rate limits. At most 50 requests per run, fixed by the contract before the first request (section 3A). Requests to a remote host start at least 250 ms apart. Loopback runs are not paced. The 30-second run limit is the tighter bound for a slow host: 50 paced requests fit only if they average under about 600 ms each, and a run that does not fit ends as `run deadline exceeded`.
4. Secrets. The variable named by `auth` is read only if `--allow-env` names exactly that variable, once, after every other check. The value must be 1–512 visible ASCII characters. It is sent only as `Authorization: Bearer <value>` and is never logged, never placed in a result and never echoed in an error: results and errors are fixed strings with no field that could hold it. An API that echoes the credential in its response cannot get it printed, because response data is never printed. It cannot get it sent on either: before a request is sent, its target, header names and values and body are searched for the secret as it is, percent-encoded and JSON-escaped, and a request that holds it anywhere but the `Authorization` header is not sent. The step ends as an execution error, `request would carry the secret outside the Authorization header`. This check finds those three forms only; a value that an API returns transformed, for example base64-encoded or cut in pieces, is not recognized.
5. Test-mode credentials only. A value is refused if any of its parts, split at `_`, `-` and `.`, is `live`, `prod` or `production` in any letter case (for example `sk_live_…`, also behind a test prefix). Stripe test keys and `api.stripe.com` are bound to each other: a contract whose host is `api.stripe.com` accepts only a value that starts with `sk_test_` or `rk_test_`, including when it runs against a mock, and a value of that shape is refused by a contract for any other host or for `local-demo`. A provider that does not mark live credentials cannot be detected, nor can a live key written in a way these rules do not expect; using a test credential remains the operator's responsibility.
6. Pagination. The runner requests the first page, then follows the cursor in `cursor_param` until `has_more` is `false`, or no cursor is found when `has_more` is absent, or `max_pages` responses have been read. With a `last_item` cursor, an empty page ends the list unless `has_more` says there is more, and a page with items whose last item has no key value does not end it: that list cannot be followed. A list that was not read to its end is never a pass, whether the cursor was unusable, the cap was reached or a later page could not be fetched. The pages that were read are still evaluated, and only what more pages could not undo is reported: a check that failed on a page that was read, an item without its key, a repeated item, or more distinct items than the count allows. Fewer items than the count is not a failure of a list that was cut short. If such a failure exists, it is the outcome (exit 1) and the checks that did not fail are left out of the result, not shown as passed. Otherwise the step is an execution error (exit 3) with the reason the list stopped, `pagination cursor unavailable`, `page limit exceeded` or the transport failure, and it lists no checks. A step whose first request fails has no pages and is an execution error as in section 4.
7. Memory. Responses are parsed in memory and all pages of a list are held until the step is evaluated. The bounds are 256 KiB per response, 20 pages per step and 50 requests per run. The security review measured a peak near 500 MB in a debug build for 20 pages of 255 KiB of very small items under `json_items_unique`, so an API under test can make a run use that much.
8. Environment. On Windows, environment variable names are not case-sensitive, so `--allow-env STRIPE_TEST_KEY` also reads a variable set as `stripe_test_key`. In an `https` build on Linux, the certificate roots are those the TLS library loads from the system, which is believed to include `SSL_CERT_FILE` and `SSL_CERT_DIR` when they are set; this has not been verified, because no Linux `https` build has been made (ADR 0010).

A remote result describes one observation of a test-mode API. It is not evidence about the provider's production behavior (section 1).

## 5. CLI and result contract
- `briven validate <contract.json>`: 0 valid, 2 invalid. For a v2 contract the summary also lists what a run would reach, read and send: target and host, the secret's variable name, allowed headers, the most requests it can send, and each step's method and path. It does not list header, query or body values.
- `briven run <contract.json> [--base-url <loopback-origin>] [--format text|json] [--allow-host <host>] [--allow-env <NAME>] [--history <dir>]`: 0 pass, 1 assertion failure, 2 invalid input/usage or a refused host or credential, 3 execution error. Every option is given at most once; a repeated option is a usage error. JSON mode emits exactly one JSON document to stdout on all run outcomes after successful argument parsing; parser usage errors may emit stderr. The JSON document is ASCII: any other character, which only a contract's pointer can bring in, is written as a `\uXXXX` escape, so a result cannot carry invisible or direction-changing characters into a log. It parses to the same value as before. Logs and diagnostics on stderr. Default human text lists step IDs, failed operator, pointer, reason and run summary. No colored output unless supported; no color in JSON. `--help`, `--version`.
- `--history <dir>` (v0.3, ADR 0011) also saves the result in a local folder: one file per run, holding exactly the document `--format json` prints, whichever format was printed. Nothing else is stored, so a history folder holds no response data, no request data and no credential. The file name is built from the result's own `started_at` and `run_id`, never from anything a contract, a response or the command line contains. The folder is created if missing and is made ready before the contract is read, and an empty file is created in it and removed again as a check: if the folder cannot be used at that moment, the command ends like a usage error (exit 2, a fixed message on stderr, no result document) and nothing is sent. Paths written as network, device or verbatim paths are refused as for a contract path, and so is a value that starts with `--`. A file is written under a temporary name and renamed when complete, so a reader never sees part of a result and concurrent runs into one folder do not disturb each other. If the result cannot be saved after the run, stderr says so and a run that would exit 0 exits 3; any other run keeps its exit code. Exit code and result status therefore differ in two cases: this one, and a result that could not be written to stdout (exit 3 whatever the status).
- `briven history <dir> [--format text|json]` (v0.3): reads the saved results and reports, per contract and environment, the runs, the current status and since when, and every behavior change between consecutive judged runs. A run is judged when its status is `passed` or `assertion_failed`; runs that ended as `execution_error` or `invalid` are listed and never compared. A change gives both statuses, the start times of both runs, the steps that differ and the assertions that differ, identified by position and operator, and says when the contract's bytes differ between the two runs. A step that fails in both runs with lists of checks that cannot be compared one by one is reported as not compared. Exit 0 when a report was printed, whatever it shows; 2 for a usage error or a folder that cannot be read; 3 when the report could not be written to stdout. It sends nothing, reads no environment variable and writes nothing. The folder is untrusted input: only regular files are opened, and only under the names that saving gives results; a file is used only if it holds a complete result document of at most 1 MiB and its name is the name of that result; at most the 10,000 with the newest names are read, and a report repeats from a file only slugs, host names, timestamps, run ids, digests and the fixed words of the result format. Any other reason or operator is replaced by a fixed placeholder, and pointers are not shown. `docs/history.md` documents the reports, including the JSON form (`history_version` 1).
- `briven-mock --mode healthy|regression|duplicate-replay --port 8089`: local-only bind, deterministic fixture; no external effects.
- `briven-mock --mode stripe|stripe-amount-drift|stripe-replay-duplicates|stripe-page-overlap|stripe-page-gap|stripe-invoice-total-drift --port 8089`: a Stripe-shaped fixture for the `contracts/stripe-test` pack, with the same local-only bind. Each fault mode breaks one behavior while status and JSON shape stay the same. It imitates Stripe's response shapes as its author knows them from the documentation, which was not opened while it was written; it is not Stripe.

Result v1 fields: `schema_version`, `run_id` (UUID), `contract_id` (nullable for invalid input), `contract_sha256` (hash exact input bytes when read successfully), `started_at`, `duration_ms`, `status` (`passed`, `assertion_failed`, `invalid`, `execution_error`), `steps` (ordered list of ID, status, duration, assertions with operator, pointer if relevant, outcome, sanitized reason). No body, headers, or credentials; actual and expected values omitted by default, not merely redacted by keyword. Unknown errors converted to fixed categories. Evidence includes contract hash, runner version, environment label, timestamp; it describes an observation, not cryptographic proof of provider behavior. JSON invalid errors contain generic validation reason without echoing raw inputs. Exit code and result status agree, with the one exception stated for `--history`. No secrets in command arguments.

Format v2 adds to result v1 without changing `schema_version`: `environment` is `remote` for a run against a confirmed host, with the host in an optional top-level `host`; a paginated step has `pages`, the number of responses it read, unless its first request failed; `json_items_unique` appears as an operator; and there are further fixed reasons. A result for a v1 contract has exactly the fields it had before. The secret, its variable's name, header values, query values and form values never appear. `contract_sha256` is the hash of whatever file was read, also when that file is not a contract; a file that holds a short secret and nothing else should not be passed to `briven`.

## 6. Acceptance tests and performance targets
M0 foundation: compile workspace, fmt/clippy/tests, documentation and CI; no fake tests. M1 contract: valid and invalid fixtures including unknown fields, duplicate IDs, forward refs, missing/null, escaped pointer, malformed pointer, limits, unsupported methods and path validation. M2 runner: fake transport tests, healthy vs regression fixture, timeout, connection failure, body size limits, redirect disabled, forbidden origin, fail-fast/skipped, malformed JSON, no retry, JSON output/exit codes, no sensitive output. End-to-end tests use dynamically allocated loopback ports and no real internet. Target <2s local healthy workflow on ordinary machine (measure, do not claim before measuring). M3 release: reproducible demo on clean checkout; release packaging and documented limitations. No passing checks may be invented. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`; report actual command results. If lockfile not yet created, create and commit it before locked CI.

Format v2 and remote execution (2026-12-17): v1 documents parse and report identically through the versioned entry point; every v2 field has valid and invalid cases; a planted secret appears in no output on any path, including rejected runs, assertion failures, transport failures and an API that echoes it, and is checked for whole, in part and in common encodings; a result has only the fields and fixed strings of its format, so nothing derived from a secret has a place to go; an echoed secret is not sent on in a later request; nothing is sent and no variable is read on any rejected run; redirects are never followed; pagination follows the cursor, stops at the cap and never passes an unfinished list; remote requests are paced. All of it is tested with fake transports and loopback sockets. No test contacts a remote host, so the TLS path itself has no automated test; it is exercised only by a manual run with a test-mode key.

Run history (v0.3, 2026-12-18): a pass followed by a failure is reported as a change with the start times of both runs, and so is the reverse; a saved file is byte-identical to the JSON result of its run; corrupted, partial, oversized, duplicated and foreign files are skipped and counted, and nothing in them is repeated; concurrent runs into one folder each leave exactly one complete file, and while a result is being written nothing has its final name and a report reads nothing of it; a planted secret appears in no history file and no report on passing, failing, refused and transport-failure runs; a folder that cannot be created, is not a folder or takes no file stops the run before any request; a result that cannot be saved is never an exit 0; a report holds only the fields and fixed strings of its format.

## 7. Future pilot: provider sandbox (not M0–M3)
Status 2026-12-17: the founder authorized a generic, opt-in remote path ahead of this section (sections 3A and 4A, ADR 0010), with a first contract pack for Stripe test mode. It uses one confirmed host per contract instead of the provider-specific adapters preferred below. On 2026-12-18 the founder reported running the pack against Stripe's test mode: all four contracts passed (exit 0 each). Still open from this section: provider terms and test-data retention have not been checked, and test cleanup is not modeled (format v2 cannot delete what it creates). The rest of this section is unchanged and still governs any hosted pilot.

After customer interviews and local demo, choose one authorized billing sandbox; Stripe is a candidate, not a committed dependency. Use official sandbox test credentials only, with adult help for account/contract requirements. No live payments, real customer data or production mutations. Prefer provider-specific adapters with fixed operation allowlists and restricted credential scopes; model test setup/cleanup and rate limits explicitly. Never share secret values with AI or commit them. Sandbox and production observations are distinct. Before remote checks, require security review, fixed approved origins, HTTPS, verified TLS, no redirects/proxies, destination validation and network egress restrictions, per-run limits and abuse controls. Provider terms and test data retention must be checked. Do not let customers specify arbitrary remote URLs in the hosted pilot. Later support customer-hosted runners for sensitive environments only after separate threat modeling.

## 8. Hosted pilot architecture (conditional)
One API service and one background worker; web UI calls API. Managed identity provider verifies session/token server-side. Workspace membership and role checked on every operation; never trust client-provided tenant identity. Store contracts as immutable versions; runs reference exact version, environment and runner version. Worker claims jobs with lease and transactional locking; retry only safe scheduler operations, not uncertain side-effecting API writes. Interrupted external writes become unknown outcome requiring review. Schedules have unique (schedule_id, due_at) enqueue key. Enforce per-workspace quotas and concurrency, global budget ceilings, backoff and cancellation. Initial targets: 10 design partners, up to 1,000 runs/day; 30-day evidence retention default; test restore and tenant isolation before pilots. No SLA or production guarantee yet.

Data model (design outline, implement only on approved milestone):
- workspaces(id, name, created_at); memberships(workspace_id, external_user_id, role).
- contracts(id, workspace_id, name); contract_versions(id, workspace_id, contract_id, version, document, hash, created_at).
- environments(id, workspace_id, adapter, label, credential_reference); never store plaintext secret in app database.
- schedules(id, workspace_id, contract_version_id, environment_id, interval_seconds, next_run_at, enabled).
- jobs(id, workspace_id, schedule_id nullable, due_at, state, lease_until, attempts, run_id); uniqueness for scheduled enqueue.
- runs(id, workspace_id, contract_version_id, environment_id, status, started_at, finished_at, evidence_json, runner_version).
- incidents(id, workspace_id, contract_id, environment_id, state, first_seen, last_seen); notifications(id, workspace_id, incident_id, dedupe_key, state).
Use composite tenant-scoped foreign keys where appropriate, constraints/indexes, parameterized SQL and defense-in-depth row-level policies where practical. Job state transitions and incident deduplication must be tested under concurrency. Separate worker and API database privileges; audit access and administrative actions without recording secrets. Encrypt transport and stored data; managed secret storage, rotation, deletion/export, backups and restore exercises. No raw response storage by default. Do not implement billing until a paying design partner and guardian-supported business/payment setup exist.

Proposed authenticated API: POST/GET /v1/contracts; POST /v1/contracts/{id}/versions; POST /v1/runs (202 with ID); GET /v1/runs/{id}; GET /v1/runs with pagination; POST/PATCH /v1/schedules; GET /v1/incidents. All route contracts need OpenAPI, explicit errors, tenant checks and integration tests before deployment. Dashboard: contracts list and editor, run history and failure detail, scheduling, incident view, account settings. Start with email notifications through a managed provider; no arbitrary callback URLs.

## 9. Network thesis (research, not promised functionality)
Define portable public contract IDs/version hashes and normalized provider/environment/version context. Evidence sharing is opt-in, reviewed and minimized; no private response data, tenant names, credentials or private URLs. Separate observation from independently reproduced finding. Never equate a single failure with a provider-wide incident. Account-specific changes, regional rollout, test failures and eventual consistency can defeat generalization. Require a controlled reproduction before publishing a finding; give providers a correction process. Measure contract reuse, confirmed shared findings and investigation time saved. Do not monetize a public trust score or claim certification before methodology and legal review. No blockchain required. A graph may initially be relational tables.

## 10. Quality, operations, and risk
- No real credentials, personal data, unauthorized endpoints, production write calls, or deployment without explicit approval.
- Use fake data; threat model remote execution, tenant isolation, secret handling, abuse, cost and false positives. External request handling requires defense in depth (OWASP reference below).
- Track architecture decisions (context, alternatives, decision, consequences). Prefer reversible choices. Keep dependencies lean. Separate unit, integration, E2E tests. Pin CI actions to reviewed immutable revisions and minimize permissions; no secrets for untrusted PRs. Check dependencies and licenses.
- Before hosted launch: authz tests, egress tests, backup/restore, quotas, monitoring, failure modes, deletion policy and independent security review. Human review is mandatory for sensitive systems even if AI writes everything.
- Primary business risks: competitors already provide workflow monitoring; customers may not pay; sandbox behavior may not generalize; shared evidence may be too sparse or private. Validate before adding infrastructure.

## References checked 2026-12-15
- Checkly API monitoring and multistep capabilities: https://www.checklyhq.com/product/api-monitoring/ and https://feedback.checklyhq.com/changelog/multistep-checks-ga
- Stripe sandbox guidance: https://support.stripe.com/questions/how-do-i-test-my-integration-when-test-mode-isnt-available?locale=en-GB
- OWASP server-side request forgery prevention: https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html
- SQLx Rust documentation: https://docs.rs/sqlx/latest/sqlx/
- JSON Pointer standard: https://www.rfc-editor.org/rfc/rfc6901
