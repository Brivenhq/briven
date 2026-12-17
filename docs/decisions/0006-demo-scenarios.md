# ADR 0006 — Demo scenario pack

Proposed for founder review, 2026-12-16. Its purpose is more convincing interview demos without new product scope. Contract format v1, runner semantics and result v1 are unchanged.

## Decisions

- **Idempotency is expressed with existing operators.** The replayed POST's `/id` must equal the first POST's `/id` (`json_equals_capture`). No operator was added. The mock takes the idempotency key in the JSON body, because contract v1 cannot send headers. Real APIs usually use an `Idempotency-Key` header, so this demo does not show that Invariant can test a real provider's idempotency today. See [docs/scenarios/idempotency.md](../scenarios/idempotency.md).
- **New mock mode `duplicate-replay` on a new `/payments` route.** The SPEC section 3 invoice routes behave exactly as before in `healthy` and `regression` modes. Each mode breaks at most one scenario, and a test runs every contract against every mode. Payment state is bounded to one remembered key and one counter per instance. The same key with a different payload returns `409 Conflict` in healthy mode.
- **Pagination is a design only.** One proposed operator, `json_items_unique`, covers both duplicate and missing items across pages. Nothing is implemented. See [docs/scenarios/pagination.md](../scenarios/pagination.md).
- **LF is pinned for contracts.** `.gitattributes` sets `eol=lf` for `examples/**` and `*.contract.json`, so result `contract_sha256` values for the examples match on Windows and Linux. A test asserts LF-only examples and pins both example hashes. Without the attributes it failed in a fresh Windows clone with `core.autocrlf=true`: the invoice example got 28 CR bytes and hash `4300…` instead of `68ca…`.

## Consequences

- The SPEC was not edited, because it is the founder's document. Two one-line amendments are proposed:
  - Section 3 says the mock stores a single test invoice and "intentionally does not model real billing idempotency". Proposed addition: "It also serves `POST /payments` with a body `idempotency_key`, remembering only the most recent key, as a simplified idempotency demo; this is not a model of real billing idempotency."
  - Section 5 documents `invariant-mock --mode healthy|regression`. Proposed: `--mode healthy|regression|duplicate-replay`.
- The CI demo job comment in the protected `.github/workflows/ci.yml` still says "two-mode demo script". The job itself needed no change because it runs the scripts. The comment was left alone because this change was not authorized to edit that file.
- The demo scripts and the CI demo job now run four checks (two scenarios, healthy and regressed) instead of two.
