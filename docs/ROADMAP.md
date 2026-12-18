# Briven — Engineering and Validation Roadmap
Version 0.1 | 2026-12-15

## Status (2026-12-18)
M0 and M1 accepted. M2 accepted by the founder at local commit 35ece6d. M3 developer preview engineering committed locally at 229fae7 and awaiting founder review. A founder-authorized demo scenario pack (idempotency scenario, pagination design, LF-pinned contracts) followed at 4a9a94d. The project was then renamed from Invariant to Plumb (ADR 0007), and the repository was prepared for publication: license `MIT OR Apache-2.0`, security policy and contributing guide (ADR 0008). It was later renamed from Plumb to Briven (ADR 0009). Pushed, private, to `brivenhq/briven`; not public. M5–M6 not started.

On 2026-12-17 the founder authorized part of M4 ahead of its gate (ADR 0010): contract format v2, an opt-in remote HTTPS transport and a first contract pack for Stripe test mode, committed locally and not pushed. This is engineering only. The M3 gate is still unmet, so nothing here is evidence of demand. Still open from M4: provider terms have not been checked, and test cleanup is not modeled. That work was merged and pushed as v0.2 on 2026-12-18. The same day the founder reported running the pack against Stripe's test mode with their own test key: all four contracts passed (exit 0 each). The `https` build was compiled on the verification machine that day too.

On 2026-12-18 the founder authorized v0.3, "make it easy to adopt" (ADR 0011), on a local branch that is not pushed. Its first part is run history: `briven run --history <dir>` keeps each value-free result in a local folder, and `briven history <dir>` reports when a contract's behavior changed between runs. Its second part is a composite GitHub Action in `action/` that runs contracts in a CI job and writes a value-free job summary; it was tested outside GitHub and has not run there. Its third part is a release workflow that would build `briven` and `briven-mock` for Windows, Linux and macOS when a version tag is pushed, and attach them with SHA-256 checksums to a draft release; it was written and never run, and no tag or release exists. Its fourth part is a second contract pack, `contracts/github-api/`, with four contracts for issues on GitHub's REST API, a GitHub-shaped mock, pagination by page number, and a rule that sends a GitHub token to `api.github.com` only; it was written from memory of GitHub's documentation and has never been run against GitHub, whose API has no test mode. Its fifth part is a landing page for briven.dev in `site/`, as static HTML and CSS; it was written and not deployed. This is engineering only, like v0.2: the M3 gate is still unmet, and nothing here is evidence of demand. A local history folder is not the hosted run history of M5.

Work in bounded milestones; the founder reviews each gate. Dates are target windows, not guarantees. AI can implement code rapidly but cannot substitute for market evidence or independent security review. Budget figures are planning caps, excluding founder labor and existing AI subscriptions.

## M0 — Foundation (day 1)
Goal: reproducible Rust repository. Create workspace with contract, runner, CLI and mock-api crates, minimal real tests, a pinned stable toolchain, lockfile, README, CI and one ADR describing stack and scope. CLI exposes --help/--version and unfinished commands are explicitly marked; no fake success. No web, database, hosted resources, external API calls or new paid accounts. Gate: fmt, clippy, locked tests pass; clean repo and documented commands. Founder reviews report and diff before proceeding.

## M1 — Contract semantics (days 2–4)
Implement strict JSON v1 data types and validator from SPEC. Add example contract, pure JSON pointer and assertion logic, bounded input, errors, `validate` command and tests. Gate: all specified validation cases; invalid input never reaches transport; contract example parses; output/errors documented. Do not implement cloud or Stripe.

## M2 — Runner and demonstration (days 5–10)
Implement injectable transport, local-only bounded HTTP, ordered execution, cross-step comparisons, fail-fast, result v1, CLI run, mock-api healthy/regression modes. Gate: E2E shows healthy exit 0 vs regression exit 1 with same HTTP status and response shape; execution error distinct; tests for limits, redirects, local-only origin and sanitized reports. No remote requests. Record timings, test results and known gaps. Do not call this proof of real provider reliability.

## M3 — Developer preview (days 11–30)
Package local preview; README quickstart with two terminals, example contract, screenshots/recording if helpful, documented result format, CI demo. Review licensing before open-source publication; confirm name availability before branding spend. Benchmark against a comparable workflow in existing tools, not merely uptime checks. Conduct 10–15 qualified integration engineer conversations in parallel with M0–M3; ask for recent failures, existing tests, cost, response time, reusable assumptions, and whether they would try a pilot. Do not request credentials or proprietary logs. If interviewing adults, use professional channels and guardian support as appropriate.
Gate: at least five independently report recurring costly issues; three agree to test; at least one credible differentiation beyond regular multistep checks. Otherwise pause cloud work and refine the wedge or abandon the thesis. Local preview can still be useful learning work.

## M4 — Authorized sandbox adapter (days 31–45, conditional)
Partly started early by founder decision; see Status and ADR 0010. The generic format v2 with one confirmed host per contract stands in for the adapter described here. The gate below is unchanged and not yet met.

Choose provider from interview evidence; Stripe sandbox is one candidate. Verify terms, use only test-mode access with adult help where required, choose fixed operations and allowlisted destinations, explicit test setup/cleanup, no live writes. Add documented error classes and compare behavior across authorized test environments. Security review before any remote execution. Gate: reproducible meaningful behavior checks, safe test lifecycle, no sensitive evidence, no unsupported provider-wide claims. If sandboxes cannot model the reported failure, reconsider approach.

## M5 — Private hosted alpha (days 46–75, conditional)
Build Axum API + SQLx/Postgres migrations + managed authentication, workspace RBAC, versioned contracts and evidence, scheduler with transactional enqueue and worker leases, fixed sandbox adapter, basic Next.js dashboard, bounded quotas. No arbitrary URLs, custom scripts or public registry. Threat model, tenant isolation and egress tests, secret manager, backup restore and cost caps before any external customer access. Gate: clean install, concurrency tests, cross-tenant tests, controlled worker crash behavior, independent security review, documented deletion/retention and rollback. Start with one private design partner. Human approval required for deployment and external spending.

## M6 — Paid pilot (days 76–90, conditional)
Add simple incident dedupe, managed email alerts, onboarding and limited evidence export. Pilot with up to 5–10 organizations. Use manual invoicing or supported payment provider only with appropriate guardian-supported contracts and account setup; no payment integration before demand. Ask for concrete paid commitments, measure setup time, meaningful detections, time saved, false positives and run costs. Initial price hypothesis $49–$299/month; test rather than assume. Gate: three active pilots, at least two willing to pay (stretch five paying by day 90); clear evidence of measurable benefit. If nobody will pay after repeated qualified pilots, stop expanding.

## Year 1 — Product-market fit experiments
Targets, not predictions: 25 paying organizations, $90K ARR stretch; stable onboarding, reproducible contract libraries for 2–5 providers, pilot retention and measured customer ROI. Keep monthly infra under $100 before revenue where feasible; cap spending and avoid unapproved scaling. A meaningful milestone is 2+ independent organizations reusing one contract and receiving useful independently reproduced evidence. No public compatibility claims without review and consent. If shared evidence is not useful, reassess the venture-scale thesis even if isolated monitoring sells.

## Years 3, 5, 10 — Conditional expansion
Year 3: provider participation, opt-in compatibility registry, private runners, evidence API, enterprise controls and standardization only if demand supports them. Year 5: wider cross-provider dependency coverage and enterprise distribution. Year 10: possible global interoperability network and machine-readable tool reliability evidence. Billion-dollar valuation is an aspirational outcome, not forecast. Expand on retention, margin and genuine cross-customer utility, not a timeline alone.

## Validation scorecard
- Interviews: count qualified engineers with a recent incident and measurable cost; distinguish opinions from observed work.
- Differentiation: compare setup and investigation time to existing multistep monitoring/test workflows. Do not claim unique technical capability without evidence.
- Activation: time from install to first meaningful contract run; target <10 minutes locally.
- Reliability: distinguish failure/error/unknown; track actionable vs noisy alerts and why. Do not optimize vanity run counts.
- Commercial: pilots started, paid conversions, continued use, gross costs; compare real willingness to pay to hypothesized price.
- Network: number of independent organizations benefiting from same verified contract/finding; record consent and independent reproduction.

## Budget (initial $0–$500, not quotes)
Local development + public repo CI: $0 target. Optional domain $15–$50 after name review; private pilot compute/database $0–$100/month target; test provider costs $0–$50 where permitted; reserve $200 for unexpected items. Existing AI subscription excluded; usage-based coding charges must be tracked. No paid ads, cloud services or subscriptions without approval. Do not exceed $500 until evidence justifies it; total initial ceiling $2,500 only after founder and guardian review where applicable.

## AI milestone completion protocol
For each milestone: read SPEC/ROADMAP/CLAUDE.md; inspect repository and current status; propose small plan; implement only that milestone; run real tests; review diff for safety, scope and quality; update README/ADR if needed; report files changed, tests and exact results, demo steps, tradeoffs, open defects and recommended next milestone. Stop at gate. No autonomous deployment, remote push, paid signup, secrets, account changes, or destructive commands. Founder reviews and approves progression. A separate reviewer (human and/or independent AI) should evaluate key changes; AI approval is not a security certification.
