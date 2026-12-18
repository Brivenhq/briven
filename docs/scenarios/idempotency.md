# Scenario: an idempotent replay creates a duplicate

Status: implemented as a local demo, 2026-12-16. It uses only the four existing v1 operators. No contract semantics changed.

## The failure

A client retries a payment request with the same idempotency key, for example after a timeout. A correct API returns the original payment. Under the regression it creates a second payment, so the customer would be charged twice. The replay still returns HTTP 200 with the same JSON shape and the same amount. Only the payment ID differs.

## How the contract detects it

[`examples/payment-idempotency.contract.json`](../../examples/payment-idempotency.contract.json) sends the identical `POST /payments` twice with `"idempotency_key": "demo-key-1"`. The replay step asserts that its `/id` equals the first step's `/id`:

```json
{"op": "json_equals_capture", "pointer": "/id", "from": {"step": "create", "pointer": "/id"}}
```

Its other checks (`status_is` 200, `json_exists` `/id`, `json_equals` `/amount_minor` 1000) pass in both modes. This makes the point that status, shape and amount are not enough.

| Mock mode | First POST | Replay | Contract |
| --- | --- | --- | --- |
| `healthy` (and `regression`) | creates `pay_1` | returns `pay_1` | passed, exit 0 |
| `duplicate-replay` | creates `pay_1` | creates `pay_2` | `replay` fails `json_equals_capture "/id"`, exit 1 |

The healthy mock also rejects the same key with a different amount or currency with `409 Conflict`. Running the contract again against the same healthy instance passes, because the first step is itself a replay of an existing key.

The result never includes the payment IDs, the key or the amounts (see [result-format.md](../result-format.md)).

## Limitations to state in interviews

- **The key travels in the JSON body.** Most real APIs take it in an `Idempotency-Key` header. Contract v1 cannot send headers (SPEC section 3), so the fixture accepts the key in the body. Contract format v2 (2026-12-17, ADR 0010) can send the header: [`contracts/stripe-test/payment-intent-idempotency.contract.json`](../../contracts/stripe-test/payment-intent-idempotency.contract.json) replays a request with the real `Idempotency-Key` header, and `briven-mock --mode stripe-replay-duplicates` is the matching fault. That contract has been run only against the mock, not against Stripe.
- **The check relies on the API returning a stable resource ID.** That is common for payment APIs but not universal.
- **The fixture is simplified.** It remembers only the most recent key, and it does not model concurrent replays, in-flight requests, key expiry or per-account scoping.
- **It is a sequential local observation.** A passing run does not prove that a real provider is idempotent under concurrency.
