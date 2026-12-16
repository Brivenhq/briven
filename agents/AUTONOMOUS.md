# Standalone engineering runner

The empty approval queue is intentional. No product work runs until the founder explicitly approves a job. Read [ADR 0001](../docs/decisions/0001-standalone-orchestration.md) before enabling unattended execution.

## Commands

From the repository root in Windows PowerShell 5.1 use npm.cmd to avoid the PowerShell npm shim on machines with restricted script execution. The same scripts work with npm run in a shell where npm resolves normally.

```powershell
npm.cmd run autonomous:smoke
npm.cmd run autonomous:status
npm.cmd run autonomous
npm.cmd run autonomous:stop
npm.cmd test
```

Smoke uses isolated disposable Git history and fake providers, including a review finding, correction, independent re-review, verification and local commit. It does not touch product files. The status command prints the latest report, including any smoke run. Stop requests cancellation of the current session. Exit 0 means idle, completed, or a successful control command. Exit 1 means stopped and 2 means invocation or controller failure. Check the reported status.

For a single live request, explicitly authorize use of an existing eligible ChatGPT login and run these commands from the normal local host.

```powershell
codex.cmd login status
npm.cmd run autonomous:smoke -- --live
```

Live smoke runs the local smoke first, then sends only a random task ID and synthetic arithmetic challenge to the official CLI with a 60-second limit. It checks the ID, numeric answer, status, empty edits and findings, and reported usage. It consumes account usage. No interactive Codex host is needed. Do not paste credentials into configuration or use a paid fallback.

## Prerequisites and trust

- Use an isolated, trusted local clone with a clean worktree, a committed configuration, a Git identity and no ongoing Git operations. Inspect Git hooks and filters. Do not use this automation on an untrusted checkout or with secrets in files or history. Keep the controller, Git, PATH and approval file under human control. Do not run as administrator.
- Tested tooling includes Node 26.15.0, npm 11.21.3, Git for Windows 2.56.1, Windows PowerShell 5.1 and Codex CLI 0.178.0. No npm dependencies. The Windows launcher requires the standard 64-bit .NET Framework v4 compiler under SystemRoot and permission to run the temporary executable. There is no fallback to an uncontained worker.
- Each Codex call uses a fresh read-only ephemeral [codex exec](https://developers.openai.com/codex/noninteractive/) process, standard input, JSONL events, a fixed output schema and disabled shell tools in an empty directory. Resolution uses the standard per-user global npm binary layout or codex.exe on PATH. Existing local ChatGPT authentication is required. The controller does not read credentials or forward API-key environment variables.
- The optional [Claude Code](https://code.claude.com/docs/en/headless) adapter expects a separately eligible and configured claude.exe on PATH, print mode, JSON schema support and no-tool operation. No Claude installation or live Claude verification was performed. Only enable after independently confirming permissions, account eligibility and usage terms. No implicit fallback.
- Scoped text, the original snapshot, project instructions, SPEC, ROADMAP and role-specific history can be sent to the configured providers. Review eligibility and confidentiality before enabling any job. Keep private material out of the worktree. The allowlist and summary filters cannot reliably identify embedded secrets.
- Product checks additionally require a functioning Codex Windows sandbox, a pinned Rust toolchain and local Cargo dependencies. Cargo commands run offline in a disposable candidate copy, with workspace writes confined by the sandbox. A nested sandbox may fail to initialize. Stop and verify the host. Never relax sandboxing to make tests pass. Tooling checks run the trusted agents/*.test.mjs suite directly. Only documentation is writable in tooling mode.

## Approval file and provider selection

Edit [autonomous.json](autonomous.json) as a human. Each of the six role names maps to codex or claude independently. Each assignment launches a fresh process. Reviews receive only the candidate, original source, authorized goal, guidance and matching check evidence. A review response cannot contain edits. A writer can propose only complete UTF-8 replacements for exact approved paths. Changes and findings travel as data using [the response schema](providers/response.json). Corrections get the prior reports and check evidence. The controller rejects unknown fields, duplicate paths and unauthorized edits.

The following example describes the shape of **one** approvals entry. It is not active.

```json
{
  "id": "guide-revision-001",
  "approved": true,
  "milestone": "tooling",
  "goal": "Write a short guide to interpreting a local verification report.",
  "files": ["docs/guides/verification.md"]
}
```

Each unique ID grants one specific job and a local commit after successful checks and two approvals. List only explicitly approved work. Queue consecutive M0 through M3 entries in roadmap order or use a tooling-only queue. No automatic discovery, mixing or M4+ execution. Review gates that need human judgment still require people. Use one entry when prior-gate review is required. M0 is not authorized here.

The exact writable paths are limited by policy.mjs. Documentation includes README.md and markdown under docs/guides and docs/decisions. Product jobs additionally support standard Cargo manifests, Cargo.lock, rust-toolchain.toml, Rust source and integration tests under crates and JSON examples. Policy, automation, hidden directories, CI and standing instructions stay protected. Controller changes require separate human-supervised work. No deletion or arbitrary command requests. Include the required context files in the reviewed scope. The source packet is limited to 512 KiB and replacements to 256 KiB each. Checkpoints allow 128 paths and 2 MiB. A job with no changes stops without an empty commit.

## Limits, evidence and recovery

- Default session limits are 480 minutes, 15 assignments, 250000 reported tokens and 300 seconds per provider call. Allowed maxima are 480 minutes, 200 assignments, 10000000 tokens and 1800 seconds. A job has at most 15 assignments and three corrections total. Every correction invalidates both reviews. Checks allow 120 seconds each and process output is bounded to 1 MiB. Usage limits stop subsequent calls. A single call can exceed the remaining tokens. No cost guarantee is implied.
- .invariant-agents/session.json and a session UUID JSON report record timing, status, limits, assignments, findings, edited paths, verification, digests, commits and stop reasons. The jobs array includes goals and per-role reports. Logs are persisted at transitions. The synthetic field is the separate mock report. The live field records the probe. Files stay local, unencrypted and ignored. Retain the state for replay protection. Raw model transcripts and test output are not logged.
- One runner may own the worktree. The OS releases the controller lock on crash. Rerun the same command with the same config to resume at a safe boundary. It preserves the deadline, assignments, usage and checkpoint. A changed config, missing checkpoint or uncertain in-flight dispatch, check or commit requires reconciliation. Inspect status, Git HEAD, index, scoped files and provider usage. Resolve discrepancies manually. Halted IDs cannot restart. Only the founder can grant a new ID. No automatic reset, stash, cleanup of user work or retry of ambiguous writes.
- Stop writes a session-specific marker. Workers poll it every 100 ms. A Windows Job Object closes the child tree on cancellation or launcher exit and monitors its parent. A synchronous Git operation already underway may finish before the stop is observed. Inspect the final report and index, especially around a local commit. No automatic push or deployment.
- A successful live probe verifies transport only. See [supervised acceptance](../docs/guides/engineering-acceptance.md) for the tested scope and the inactive milestone proposal. A full product build and overnight endurance remain unverified.
