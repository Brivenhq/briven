# Standalone engineering acceptance

**Passed for supervised, documentation-only tooling on Windows.** The next decision is founder authorization for M0. No product milestone was started. No push or deployment was performed.

## Evidence

The baseline commit on main was 1c52e60. The pending files before checkpointing consisted of the orchestration work. A filename and content review found only synthetic matches for the credential and identity patterns checked. Runtime state stayed ignored. All 37 tests passed before checkpoint 4bd2583.

A six-assignment sequence for each of two documentation-only jobs left no room for a correction under the twelve-assignment cap. Fix 5dc3f6c omits the two initial author roles with no writable paths in a budget-constrained standalone tooling queue. It retains planning, documentation implementation, automated testing, the three-repair cap and both independent reviews. The original tests and a regression for this constraint passed, 38 in total.

The exact temporary configuration is available with `git show e658f9c:agents/autonomous.json`. The session had 25 minutes, 12 assignments, 250000 reported tokens, 300 seconds per request, and only the two named tooling approvals. All roles used the official standalone Codex CLI with separate read-only processes.

One invocation of `npm.cmd run autonomous` executed session `cf8eae0d-5f30-4256-8397-7a9c6d45510f` from 2026-12-16 00:38:44.827 to 00:42:34.489 UTC. It used 10 assignments and 194731 reported tokens. The controller stopped at awaiting-founder with approved-queue-complete.

| Job | Evidence | Automatic local commit |
| --- | --- | --- |
| [Operator card](autonomous-quickstart.md) | The initial draft deliberately omitted cancellation and recovery. A real reviewer requested the missing guidance. A software engineer supplied the correction. Tests reran and two fresh reviewers approved the corrected digest. | e75c957 |
| [Report interpretation](reading-reports.md) | The next job started 218 ms after the first commit without human message transfer. The new guide passed tests, code review and security review. A subsequent supervised documentation edit clarified that assignments is a count. | fdd86b8 |

All three automated suite invocations returned 0. The saved UUID report and session.json matched. All ten actor IDs were distinct. Both reviewed digests matched the saved file contents and committed blobs. The second job started from the first commit. Testing of timeouts, descendant termination, cancellation, quota exhaustion, safe restart and uncertain dispatch used local fixtures. The live queue was allowed to finish uninterrupted.

This establishes short standalone execution and controller-driven handoffs. It does not establish eight-hour reliability, Claude availability, independent human security certification, or successful Rust compilation. The product SPEC, ROADMAP and provider adapters were unchanged.

## Normal operation

Read the [operating manual](../../agents/AUTONOMOUS.md). Use the tracked [configuration](../../agents/autonomous.json) from a clean trusted checkout. Its defaults are 480 minutes, 15 assignments, 250000 reported tokens, 300 seconds per request, all six roles set to codex and an empty approvals array. Never copy the acceptance queue into a fresh checkout to run unattended.

In Windows PowerShell at the repository root, check the local environment and run the local preflight.

```powershell
node --version
git status --short --branch
codex.cmd login status
npm.cmd test
npm.cmd run autonomous:smoke
```

After explicit founder authorization, place only the approved job in the active approvals array, review the file and commit the authorization locally before starting. The standalone runner requires a clean worktree. Execute these commands in order, checking outcomes before continuing.

```powershell
git diff -- agents/autonomous.json
git add -- agents/autonomous.json
git commit -m "Record founder-authorized engineering scope"
git status --short
npm.cmd run autonomous
```

Use `npm.cmd run autonomous:status` in another terminal to monitor. Use `npm.cmd run autonomous:stop` to request cancellation. Inspect the report, index, Git history and worktree before retrying. Rerun the same command with unchanged configuration only at a confirmed safe recovery boundary. Do not reuse a halted ID. After completion, remove spent approvals and checkpoint the empty queue. Keep the private UUID reports locally.

## Proposed product gates

[Proposed M0–M2 configuration](proposed-m0-m2.json) is a planning template. Every entry has approved set to false. It is deliberately invalid for execution until the founder approves work. Select **one milestone at a time**. Copy the selected entry only, set approved to true only with explicit permission, and confirm scope against the current tree. Later proposals include earlier paths because workers receive only scoped source. Recheck paths and size limits at each gate.

- **M0** requires verified Rust toolchain and dependency versions, offline availability, an actual Cargo-generated lockfile, four crates, CI, documentation and passing SPEC checks. CI under .github is protected and requires separate supervised setup. The restricted agents cannot provision the toolchain or generate a lockfile by running shell commands. Resolve those prerequisites under M0 authorization.
- **M1** requires founder acceptance of M0 first. Verify strict contract validation, pointers, assertions and validation CLI behavior without transport.
- **M2** requires founder acceptance of M1 first. Verify bounded loopback execution, the healthy and regression fixtures, sanitized results and timing evidence.

A tooling acceptance pass does not grant any of these approvals.
