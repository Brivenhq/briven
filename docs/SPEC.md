# Briven — Master Product and Engineering Specification
Version 0.1 | 2026-12-15 | Status: proposed, pre-validation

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
.github/workflows/ci.yml
# later, only after milestone approval:
apps/api/
apps/worker/
apps/web/
migrations/
```
Dependencies: cli -> runner -> contract; mock-api is independent; contract cannot depend on runner or CLI. No network access from assertions. Prefer small modules and explicit types; no unnecessary abstraction or microservices. Use UTC timestamps and monotonic elapsed durations.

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

## 4. Execution semantics
1. Read bounded file, parse, validate full contract. Invalid input makes zero requests.
2. Resolve `local-demo` to explicitly configured loopback origin (default http://127.0.0.1:8089). v0.1 accepts only literal 127.0.0.1 or ::1 and a valid port; no external network access, DNS, proxy, redirects, credentials or URL fragments. Ensure all requests remain at origin. Only local development on trusted machine; do not expose runner as a public service.
3. Execute steps in order; each request timeout 5s, total deadline 30s, max response body 256 KiB enforced while streaming, bounded captured state. Disable automatic retries and redirects. A timeout/connection/body-limit failure is an execution error, not a confirmed provider change. Do not automatically retry writes. All outbound requests use the transport abstraction.
4. Evaluate assertions in order, capture JSON only from successful steps. Stop after failed step; mark remaining steps skipped. A passed step requires every assertion to pass. Do not claim skipped checks passed. No hidden retries or side effects.
5. Produce versioned result, sanitize errors, discard raw bodies after evaluation. No real customer data in fixtures. Cancellation releases resources and exits without a pass.

## 5. CLI and result contract
- `briven validate <contract.json>`: 0 valid, 2 invalid.
- `briven run <contract.json> [--base-url <loopback-origin>] [--format text|json]`: 0 pass, 1 assertion failure, 2 invalid input/usage, 3 execution error. JSON mode emits exactly one JSON document to stdout on all run outcomes after successful argument parsing; parser usage errors may emit stderr. Logs and diagnostics on stderr. Default human text lists step IDs, failed operator, pointer, reason and run summary. No colored output unless supported; no color in JSON. `--help`, `--version`.
- `briven-mock --mode healthy|regression|duplicate-replay --port 8089`: local-only bind, deterministic fixture; no external effects.

Result v1 fields: `schema_version`, `run_id` (UUID), `contract_id` (nullable for invalid input), `contract_sha256` (hash exact input bytes when read successfully), `started_at`, `duration_ms`, `status` (`passed`, `assertion_failed`, `invalid`, `execution_error`), `steps` (ordered list of ID, status, duration, assertions with operator, pointer if relevant, outcome, sanitized reason). No body, headers, or credentials; actual and expected values omitted by default, not merely redacted by keyword. Unknown errors converted to fixed categories. Evidence includes contract hash, runner version, environment label, timestamp; it describes an observation, not cryptographic proof of provider behavior. JSON invalid errors contain generic validation reason without echoing raw inputs. Exit code and result status agree. No secrets in command arguments.

## 6. Acceptance tests and performance targets
M0 foundation: compile workspace, fmt/clippy/tests, documentation and CI; no fake tests. M1 contract: valid and invalid fixtures including unknown fields, duplicate IDs, forward refs, missing/null, escaped pointer, malformed pointer, limits, unsupported methods and path validation. M2 runner: fake transport tests, healthy vs regression fixture, timeout, connection failure, body size limits, redirect disabled, forbidden origin, fail-fast/skipped, malformed JSON, no retry, JSON output/exit codes, no sensitive output. End-to-end tests use dynamically allocated loopback ports and no real internet. Target <2s local healthy workflow on ordinary machine (measure, do not claim before measuring). M3 release: reproducible demo on clean checkout; release packaging and documented limitations. No passing checks may be invented. Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`; report actual command results. If lockfile not yet created, create and commit it before locked CI.

## 7. Future pilot: provider sandbox (not M0–M3)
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
