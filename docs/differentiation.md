# How Invariant compares with existing API testing tools

**Not benchmarked.** This is a written comparison, 2026-12-16. No other tool was installed, run or timed for it, and no vendor documentation was fetched. Statements about other tools reflect the author's understanding of their documented features. Check them against current documentation before using this comparison externally. ROADMAP M3 asks for a benchmark against a comparable workflow in existing tools. That benchmark has not been done.

## The question

The demo asks one question: after creating an invoice for 1000 minor units, does retrieving it return the same amount? The regression returns 1001 with the same HTTP status (200) and the same JSON shape, so status checks and schema checks both pass. Can a tool detect that, in CI, from a file in the repository?

## Short answer

Yes, several existing tools can already do this. **At M3, Invariant has no detection capability that Hurl or Postman/Newman lack.** Its contract language is narrower than either. What differs is mostly what Invariant refuses to do (scripts, arbitrary URLs, recording values) and the shape of its evidence. Whether those differences matter enough for someone to adopt or pay for Invariant is unproven. That is what the M3 interviews must test.

## Tool by tool

### Postman collections run with Newman

What it already does:

- Runs requests in a fixed order from a collection file stored in the repository, from the command line, with a non-zero exit code on failures. It works in any CI.
- Chains values between requests: a test script stores a field from one response in a variable, and a later request's test compares against it. The 1000 vs 1001 check takes a few lines of JavaScript.
- Offers rich assertions (any JavaScript expression with Chai), authentication helpers, environments, data-driven iterations, and reporters (CLI, JSON, JUnit, and more as plugins). Postman also offers hosted scheduled monitors.

Where Invariant differs:

- **No code in contracts.** A Postman test is JavaScript that the runner executes. Invariant contracts are strict JSON with four operators and no expressions. They are validated completely before any request, and an invalid contract makes zero requests. That limits expressiveness. It also makes contracts safe to accept from another party and easy to diff, review and machine-check.
- **Evidence without values.** Newman reports are built for debugging and can include request and response details. Invariant results never contain bodies, headers or values by construction (see [result-format.md](result-format.md)). They record a hash of the exact contract bytes, the runner version and fixed failure categories.
- **Failure versus error.** Invariant separates "the API answered and the answer was wrong" (exit 1) from "we could not get or judge an answer" (exit 3). To the author's understanding, Newman uses one failure exit code for both, and CI has to read the report to tell them apart.

### Hurl

What it already does:

- Plain-text files of HTTP requests run in sequence by a single CLI binary (written in Rust on top of libcurl), with **captures** (JSONPath, XPath, headers, regex) and **asserts** that can compare against captured values. This is the closest existing tool to Invariant's design.
- The 1000 vs 1001 check is about ten lines of Hurl (illustrative, not run):

  ```hurl
  POST http://127.0.0.1:8089/invoices
  {"amount_minor": 1000, "currency": "usd"}
  HTTP 200
  [Captures]
  amount: jsonpath "$.amount_minor"

  GET http://127.0.0.1:8089/invoices/demo
  HTTP 200
  [Asserts]
  jsonpath "$.amount_minor" == {{amount}}
  ```

- Distinct exit codes for parse errors, runtime errors and assertion errors. JSON, JUnit, TAP and HTML reports. Variables, headers, authentication, query parameters, retries, filters, and many more assert predicates than Invariant has.

Where Invariant differs:

- **Machine-oriented format.** Invariant contracts are JSON with a versioned, strict schema (unknown fields are rejected), designed to be generated, stored as immutable versions and hashed. Hurl's format is designed for people to write. This only matters if contracts are exchanged and versioned between organizations, which is the unproven network thesis (SPEC section 9).
- **Evidence without values.** Hurl's reports are for debugging and, to the author's understanding, can include actual values and response data. Invariant's result format cannot.
- **A closed network envelope.** Hurl will call any URL its file names, follow redirects if asked, and use proxies. Invariant v0.1 accepts only literal loopback origins and refuses DNS, proxies, redirects and retries. This is a *restriction*, not a feature for a developer on a laptop. It is the property a hosted, multi-tenant runner would need against server-side request forgery (SPEC section 7). It is not useful until that runner exists.

### Schemathesis

What it already does:

- Generates many requests from an OpenAPI or GraphQL schema (property-based testing). It checks for server errors, responses that do not match the schema, undocumented status codes and similar conformance failures. It can also chain operations statefully using OpenAPI links, and accepts custom checks written in Python.

Where Invariant differs:

- **Different question.** Schemathesis asks "does the API conform to its schema under many inputs?" The demo regression is schema-conformant by design: same status, same types. To the author's understanding, the built-in checks would not flag it. Catching it needs a custom Python check or a stateful test written for this property.
- Invariant asks one explicit, author-chosen behavioral question with fixed inputs, and records the answer. The two are complementary. Invariant does no input generation and no schema validation.

### Uptime and synthetic monitors

This covers uptime services such as UptimeRobot, Pingdom and Better Stack, and synthetic monitoring such as Checkly and Datadog Synthetics.

What they already do:

- Uptime services run scheduled single requests, checking status, response time and sometimes a keyword, with alerting. They would not catch the demo regression: status and shape are unchanged, and the amount is only wrong relative to an earlier request.
- Synthetic monitoring products run **multistep API checks** with value passing and assertions, on a schedule, from hosted locations, with alerting, dashboards and history. Checkly in particular offers monitoring as code (SPEC section 1). These can catch the demo regression today, against real remote APIs, which Invariant cannot do at all yet.

Where Invariant differs:

- Today: local only, no scheduling, no alerting, no hosting. On operational capability, Invariant is far behind these products.
- In principle: scripts-free portable contracts and value-free evidence that could be shared across organizations and independently reproduced (SPEC section 9). Nothing in M3 implements sharing, reproduction or any network effect.

## Capability summary (from documentation knowledge, not tested)

| Capability | Invariant 0.1 | Newman | Hurl | Schemathesis | Synthetic monitors |
| --- | --- | --- | --- | --- | --- |
| Detect the 1000 vs 1001 demo regression in CI | yes | yes (JS test) | yes | custom check needed | yes (multistep) |
| Values carried between steps | yes (`json_equals_capture`) | yes (scripts) | yes (captures) | yes (links) | yes |
| Arbitrary code in test files | no, by design | yes (JavaScript) | no | Python hooks and checks | yes in most (JavaScript) |
| Remote or arbitrary URLs | no (loopback only) | yes | yes | yes | yes |
| Auth, headers, query strings, variables | no | yes | yes | yes | yes |
| Input generation and fuzzing | no | no | no | yes | no |
| Scheduling, alerting, hosted runs | no | Postman monitors | no | no | yes |
| Results that never include values or bodies | yes, by construction | no | no | no | no |
| Hash of the exact test file in every result | yes | no | no | no | not known |
| Assertion failure distinct from execution error | yes (exit 1 vs 3) | report only (as understood) | yes | yes | yes (in UI) |
| Validation of the whole file before any request | yes | partly | yes (parse) | yes (schema load) | varies |

## Where Invariant is actually different, today

1. **The contract cannot execute anything.** Strict JSON, four operators, full validation before the first request, zero requests on invalid input. Hurl shares most of this. Newman, Checkly and Schemathesis hooks do not.
2. **Evidence is value-free by construction** and pinned to exact input bytes and runner version, with fixed failure categories. None of the compared tools aims at this. It matters only if results are shared with someone who should not see the data.
3. **A deliberately closed network envelope.** Loopback only, no DNS, proxy, redirect or retry, writes never resent. This is a design for a future hosted runner, not a benefit to a local user today.

## Where it is not different

- Detecting this regression: Hurl and Newman do it with comparable effort, and synthetic monitors do it against live remote APIs.
- Expressiveness, ecosystem, reporting formats and operations: Invariant is behind all of the compared tools.

## Implications for the M3 gate

ROADMAP M3 requires "at least one credible differentiation beyond regular multistep checks". On technology alone, this comparison does **not** establish one. Points 1 to 3 are candidates only if interviewed integration engineers say that sharing contracts or evidence across teams or companies, without exposing data, solves a costly recurring problem. Until then, describe Invariant as a constrained, evidence-oriented multistep checker, not as a new detection capability.

Next step toward a benchmark, which needs founder approval because it means installing other tools: express the demo contract in Hurl and in a Newman collection, then measure time to first failing run, lines written and what each report reveals, on the same machine and mock.
