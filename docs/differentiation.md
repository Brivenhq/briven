# How Briven compares with existing API testing tools

**Not benchmarked.** This is a written comparison, first made on 2026-12-16, revised on 2026-12-17 for contract format v2 ([ADR 0010](decisions/0010-contract-v2-remote.md)), on 2026-12-18 after that work was reviewed, and the same day for v0.3 ([ADR 0011](decisions/0011-adoption.md)). No other tool was installed, run or timed for it, and no vendor documentation was fetched. Statements about other tools reflect the author's understanding of their documented features. Check them against current documentation before using this comparison externally. ROADMAP M3 asks for a benchmark against a comparable workflow in existing tools. That benchmark has not been done.

Briven's own remote path has almost no use behind it. The automated tests stay on loopback. The only run against a real API is the founder's run of the Stripe pack against Stripe's test mode, reported on 2026-12-18: four contracts, each passed. A second pack, for GitHub's REST API, has never been run against GitHub. Its handling of a credential was attacked by an AI security reviewer, on loopback, and changed where that found gaps. None of the other tools was examined that way here, so nothing below says they handle credentials worse.

## The question

The demo asks one question: after creating an invoice for 1000 minor units, does retrieving it return the same amount? The regression returns 1001 with the same HTTP status (200) and the same JSON shape, so status checks and schema checks both pass. Can a tool detect that, in CI, from a file in the repository?

Format v2 asks the same kind of question of a real API's test mode. The Stripe pack asks four: does a retrieved PaymentIntent keep its amount, does a replay with the same `Idempotency-Key` return the first object, does a paginated list contain every item exactly once, and does an invoice's total equal its lines.

## Short answer

Yes, existing tools can already do this. **Briven still has no detection capability that Postman/Newman lacks, and almost none that Hurl lacks.** Format v2 mostly closed gaps: headers, query strings, a credential, values carried into later requests and remote HTTPS are things Hurl and Newman have always had. Briven remains much narrower than either.

What differs is what a contract is not allowed to do, what the person running it must confirm, and what a result can contain. Whether those differences matter enough for someone to adopt or pay for Briven is unproven. That is what the M3 interviews must test.

## Tool by tool

### Postman collections run with Newman

What it already does:

- Runs requests in a fixed order from a collection file stored in the repository, from the command line, with a non-zero exit code on failures. It works in any CI, against any URL.
- Chains values between requests: a test script stores a field from one response in a variable, and a later request uses it or compares against it.
- Offers rich assertions (any JavaScript expression with Chai), authentication helpers for many schemes, environments, data-driven iterations, and reporters (CLI, JSON, JUnit, and more as plugins). Postman also offers hosted scheduled monitors.
- Can follow a cursor through any number of pages and check that no item repeats, because a script can loop and keep state.

Where Briven differs:

- **No code in contracts.** A Postman test is JavaScript that the runner executes. Briven contracts are strict JSON with five operators and no expressions. In v2 a captured value can replace one whole query value, form value, path segment or JSON location, and pagination is one bounded loop built into the runner. A contract is validated completely before any request, and an invalid contract makes zero requests. That limits expressiveness. It also makes a contract safe to read and diff, and bounded in what it can do when it comes from someone else.
- **Evidence without values.** Newman reports are built for debugging and can include request and response details, which to the author's understanding can include headers. Briven results never contain bodies, headers, values or the credential, by construction (see [result-format.md](result-format.md)). They record a hash of the exact contract bytes, the runner version and fixed failure categories.
- **Failure versus error.** Briven separates "the API answered and the answer was wrong" (exit 1) from "we could not get or judge an answer" (exit 3). To the author's understanding, Newman uses one failure exit code for both, and CI has to read the report to tell them apart.

### Hurl

What it already does:

- Plain-text files of HTTP requests run in sequence by a single CLI binary (written in Rust on top of libcurl), with **captures** (JSONPath, XPath, headers, regex) and **asserts** that can compare against captured values. This is the closest existing tool to Briven's design, and it also contains no scripts.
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

- Headers, query and form parameters, several authentication schemes, variables injected by the operator, captured values in later URLs and bodies, retries, filters, and many more assert predicates than Briven has. Three of the four Stripe pack checks (amount, idempotent replay, invoice total) are straightforward in Hurl.
- Distinct exit codes for parse errors, runtime errors and assertion errors. JSON, JUnit, TAP and HTML reports. To the author's understanding, recent versions can redact values that the operator marks as secret.

Where Briven differs:

- **Machine-oriented format.** Briven contracts are JSON with a versioned, strict schema (unknown fields are rejected), designed to be generated, stored as immutable versions and hashed. Hurl's format is designed for people to write. This only matters if contracts are exchanged and versioned between organizations, which is the unproven network thesis (SPEC section 9).
- **Evidence without values.** Hurl's reports are for debugging and can include actual values and response data. Redaction there depends on telling the tool which values are secret. Briven's result has no field that could hold a value, so there is nothing to redact.
- **The file cannot widen its own reach.** To the author's understanding, a Hurl file can name any number of URLs and can set per-request options such as following redirects or skipping certificate verification. A Briven v2 contract declares exactly one host, which the operator must repeat on the command line, and it has no way to follow a redirect, use a proxy, change TLS verification, retry or override the request method with a header. Like Hurl, it can use only a variable the operator names (`--allow-env`). One run confirms one host and one variable, and `briven validate` lists each step's method and path before anything is confirmed.
- **Following a list to its end.** To the author's understanding, Hurl has no loop, so a file fetches a fixed number of pages, and it has no assert that items are distinct across several responses. Briven's `paginate` follows a cursor up to a hard cap and `json_items_unique` checks all pages as one list. This is the one check in the pack that is awkward in Hurl. It is a small difference.
- **A test-mode guard.** Briven refuses a credential that is recognizably live (`sk_live_…`), for `api.stripe.com` accepts only test-key prefixes, and sends a key with those prefixes only for a contract that declares that host. Since v0.3 it binds GitHub tokens and `api.github.com` to each other in the same way, although those are real credentials: GitHub has no test mode. Neither Hurl nor Newman does this, to the author's understanding. It is a narrow guard that cannot recognize unmarked keys and knows two providers.
- **The credential stays in its header.** A Hurl file or a Postman script can place any variable, including a secret, anywhere in a request; that is what variables are for. A Briven contract has no way to refer to the secret at all. The one indirect route, capturing a response that echoes the key and placing that value in a later request, is refused before the request is sent, for the key as it is, percent-encoded or JSON-escaped. A differently transformed echo is not recognized.

### Schemathesis

What it already does:

- Generates many requests from an OpenAPI or GraphQL schema (property-based testing). It checks for server errors, responses that do not match the schema, undocumented status codes and similar conformance failures. It can also chain operations statefully using OpenAPI links, and accepts custom checks written in Python.

Where Briven differs:

- **Different question.** Schemathesis asks "does the API conform to its schema under many inputs?" The demo regression is schema-conformant by design: same status, same types. To the author's understanding, the built-in checks would not flag it. Catching it needs a custom Python check or a stateful test written for this property.
- Briven asks one explicit, author-chosen behavioral question with fixed inputs, and records the answer. The two are complementary. Briven does no input generation and no schema validation.

### Uptime and synthetic monitors

This covers uptime services such as UptimeRobot, Pingdom and Better Stack, and synthetic monitoring such as Checkly and Datadog Synthetics.

What they already do:

- Uptime services run scheduled single requests, checking status, response time and sometimes a keyword, with alerting. They would not catch the demo regression: status and shape are unchanged, and the amount is only wrong relative to an earlier request.
- Synthetic monitoring products run **multistep API checks** with value passing and assertions, on a schedule, from hosted locations, with alerting, dashboards, history and secret storage. Checkly in particular offers monitoring as code (SPEC section 1). These catch regressions like the demo's today, against real remote APIs, continuously.

Where Briven differs:

- Today: a command you run yourself. No scheduling, no alerting, no hosting. Since v0.3 there is a local run history: results kept as files in a folder, and a report of when a contract's behavior changed between runs ([history.md](history.md)). That is a folder on one machine, not the hosted history, dashboards and alerting these products have. There is also a GitHub Action that runs contracts in a CI job ([action/README.md](../action/README.md)); it was tested outside GitHub and has not run there. A CI job runs when the repository changes, not when the API does, so it is not monitoring either. On operational capability, Briven is still far behind them.
- In principle: scripts-free portable contracts and value-free evidence that could be shared across organizations and independently reproduced (SPEC section 9). Nothing implements sharing, reproduction or any network effect.

## Capability summary (from documentation knowledge, not tested)

| Capability | Briven (format v2) | Newman | Hurl | Schemathesis | Synthetic monitors |
| --- | --- | --- | --- | --- | --- |
| Detect the 1000 vs 1001 demo regression in CI | yes | yes (JS test) | yes | custom check needed | yes (multistep) |
| Values carried between steps | yes, into assertions and requests | yes (scripts) | yes (captures) | yes (links) | yes |
| Arbitrary code in test files | no, by design | yes (JavaScript) | no | Python hooks and checks | yes in most (JavaScript) |
| Remote URLs | one declared HTTPS host per contract, confirmed on the command line; opt-in build; run against one real API so far (Stripe test mode, by the founder) | yes, any | yes, any | yes | yes |
| Headers and query strings | yes (headers from a declared allowlist) | yes | yes | yes | yes |
| Authentication | bearer token only | many schemes | several schemes | yes | yes |
| Variables and environments | no (one secret, no other variables) | yes | yes | yes | yes |
| Methods | GET and POST | all | all | all | all |
| Follow a cursor to the end of a list | yes, at most 20 pages | yes (script loop) | fixed page count (as understood) | no | yes in most (script) |
| Assert items are distinct across pages | yes (`json_items_unique`) | yes (script) | not built in (as understood) | no | yes in most (script) |
| Arithmetic, comparisons, patterns in assertions | no | yes | yes | yes | yes |
| Input generation and fuzzing | no | no | no | yes | no |
| Scheduling, alerting, hosted runs | no | Postman monitors | no | no | yes |
| History of runs and when behavior changed | local files and a report (`briven history`); no retention policy, no alerting | per-run reports; history in Postman's cloud (as understood) | not built in (as understood) | not built in (as understood) | yes, hosted, with dashboards and alerting |
| Results that never include values, bodies or the credential | yes, by construction | no | no (redaction of marked secrets, as understood) | no | no |
| Hash of the exact test file in every result | yes | no | no | no | not known |
| Assertion failure distinct from execution error | yes (exit 1 vs 3) | report only (as understood) | yes | yes | yes (in UI) |
| Validation of the whole file before any request | yes | partly | yes (parse) | yes (schema load) | varies |
| Test file cannot change TLS verification, redirects or proxy | yes | collection and CLI settings | per-request options exist (as understood) | n/a | n/a |
| Refuses recognizable live credentials | yes (narrow) | no (as understood) | no (as understood) | no | no |
| Test file cannot place the credential outside its header | yes; an echoed key is refused in three encodings | no (variables go anywhere) | no (variables go anywhere) | n/a | varies |

## Where Briven is actually different, today

1. **The contract cannot execute anything.** Strict JSON, five operators, whole-value substitution only, one bounded loop, full validation before the first request, zero requests on invalid input. Hurl shares most of this. Newman, Checkly and Schemathesis hooks do not.
2. **Evidence is value-free by construction**, now also when a credential is in play, and pinned to exact input bytes and runner version, with fixed failure categories. None of the compared tools aims at this. It matters only if results are shared with someone who should not see the data.
3. **The operator's command line is the boundary.** A contract cannot reach a host or read a variable the operator did not name, and cannot loosen TLS, follow redirects, use a proxy or retry. With format v2 this is no longer only a design for a future hosted runner: it is what makes it reasonable to run a contract written by someone else against your own test account. Nobody has yet said they want to do that.
4. **A built-in list-completeness check.** One declarative operator plus bounded cursor-following. Scripts do this easily; Hurl, as understood, does not.
5. **Narrow guards on the credential**: live keys that are marked as such are refused, a Stripe test key goes only to a contract for Stripe's host and a GitHub token only to one for GitHub's API host, and the key cannot be sent outside the `Authorization` header in a form the runner recognizes.

## Where it is not different

- **Detection.** Everything the Stripe pack checks, a Newman collection can check, and Hurl can check all but the pagination case with comparable effort. Synthetic monitors do the same continuously, against live APIs, with alerting.
- **Expressiveness.** Briven is behind every compared tool: two methods, one authentication scheme, no variables, no arithmetic (the pack's invoice total is a number its author added up), no response-header assertions, no cleanup of what a run creates, at most 10 steps.
- **Maturity.** The compared tools are used daily against real APIs. Briven's remote path has one reported run behind it, the Stripe pack against Stripe's test mode, and its `https` build has been compiled on one machine. The review of this work found a way to make Briven send a key in a URL, and a paginated step that reported a regression as an infrastructure error; both are fixed, and both are the kind of defect that years of use have removed from the older tools.
- **Ecosystem, reporting formats and operations.** No change.

## Implications for the M3 gate

ROADMAP M3 requires "at least one credible differentiation beyond regular multistep checks". On technology alone, this comparison still does **not** establish one. Points 1 to 5 are candidates only if interviewed integration engineers say that sharing contracts or evidence across teams or companies, without exposing data or credentials, solves a costly recurring problem. Until then, describe Briven as a constrained, evidence-oriented multistep checker, not as a new detection capability. Format v2 makes the demo more concrete (a real provider's test mode instead of a toy mock), which may help those conversations. It is not itself evidence of demand.

Run history (v0.3) closes a small part of the operational gap and is not a differentiator: every hosted monitor has had history for years. The one thing specific to Briven is that its history holds no values either (point 2).

Next step toward a benchmark, which needs founder approval because it means installing other tools and using a Stripe test key: express the Stripe pack in Hurl and in a Newman collection, then measure time to first failing run, lines written, what each report reveals, and what each tool does with the key, on the same machine.
