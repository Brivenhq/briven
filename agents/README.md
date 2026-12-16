# Invariant engineering controller

For the unattended npm commands, provider configuration, local commits and recovery, see [Standalone engineering runner](AUTONOMOUS.md). The instructions below cover the original host-driven workflow.

This local tool coordinates one founder-authorized task at a time. It does not start any product milestone on installation. See [ADR 0000](../docs/decisions/0000-engineering-orchestration.md).

## Windows PowerShell

Use a trusted repository root with an existing Git HEAD, an empty index of staged changes, and this project's .gitignore. Use Node with the built-in test runner and Git with --no-lazy-fetch. Tested versions are Node 26.15.0, Git for Windows 2.56.1 and Windows PowerShell 5.1. No npm install, API keys, policy changes or separate model CLI are needed.

```powershell
node --version
git --version
git status --short -uall
node --test agents/*.test.mjs
```

The tests use synthetic data and temporary Git repositories. Their local fixture commits never enter the project history.

For automatic native delegation ask the Codex parent to orchestrate a specific authorized goal with [the bridge](providers/codex.md). The controller selects the next assignment. The host supplies actual agents. For manual operation these are the same commands the host uses, shown with a tooling example on an otherwise clean checkout.

```powershell
$run = node agents/cli.mjs start tooling 'Check the engineering guide' agents/README.md | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Inspect controller output before continuing' }
$task = $run.task
$task
# After the worker returns, set $actor, $verdict and $summary from its real result.
$active = node agents/cli.mjs status | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $active.runId -ne $task.runId -or $active.task.id -ne $task.id) {
    throw 'Assignment changed or unavailable. Reconcile before replying.'
}
$run = node agents/cli.mjs reply $task.id $actor $verdict $summary | ConvertFrom-Json
$run.status
# To abandon an active run, interrupt its worker and use node agents/cli.mjs stop
```

Supply a stable unique agent identifier, `pass` or `blocked` (reviewers may also return `changes`), and a single-line sanitized summary of 1–1200 characters. Use only safe public project text in arguments, which can appear in shell history. While the status is `running`, repeat from `$task = $run.task` for each new assignment. A pending task survives a restart. Reconcile it with the same worker before replying. Never duplicate a dispatch. A stale task ID sent to the CLI stops the active run. Exit 0 indicates running or awaiting-founder, 1 stopped, 2 invocation or storage error. Inspect status, reason, events and the Git diff before accepting a result. Terminal reports refer to the recorded digest only.

## Controls

- Start explicitly names tooling or an individually founder-approved M0 through M3 and all permitted files. No milestone chaining. Approval and role ownership are enforced by the supervising human and host. The controller checks the overall scope at checkpoints. Include every dirty path only if relevant and authorized. Use forward slashes, ASCII letters, numbers, dots, underscores and hyphens. Maximum 128 files, 240 characters per path, 2 MiB combined. No links, ignored paths, staged changes, secrets or Git metadata.
- The lead plans, software engineer implements, testing engineer writes tests, documentation engineer documents. The controller runs fixed checks without a shell. Tooling runs agents/*.test.mjs and requires a passing test. Product plans require local Rust tooling, dependencies and lockfile for the SPEC fmt, clippy and locked tests. Cargo uses offline mode. Checks execute trusted local project code with inherited permissions. Use a sandbox with no secrets or outbound access. Inspect code before allowing execution. This controller supplies no OS isolation.
- Each passing candidate receives separate code and security reviews. A change request or nonzero test exit routes evidence back to software engineering and restarts checks and reviews. Three corrections maximum across all causes. Only the current digest qualifies. No raw check output is retained. Reproduce locally using the fixed command listed in events. Blocked work, stale or malformed replies, changed HEAD, read-only drift, unavailable checks, controller errors or budget exhaustion stop progress.
- Defaults are 15 assignments and 30 minutes per run. In-process plans may set maxTasks from 1–20 and minutes from 1–60. Checks have a 120-second timeout each and a 1 MiB output limit. Git inspection has a 10-second timeout per call. Deadlines are checked at transitions. Stop also requires interrupting any running worker in the host. These are dispatch bounds, not token or billing meters. Do not enable paid or external use.
- Local .invariant-agents/current.json records milestone, pending task, counters, decisions and test evidence. New starts archive the previous run by UUID and carry up to five goal, plan and outcome summaries. Digest-named JSON checkpoints preserve HEAD and exact scoped bytes in base64 (null means absent). Compare manually with the worktree. There is no automatic restore, stage, commit, push or cleanup. Keep this unencrypted folder private. Review and retire obsolete local records manually. Filename screening cannot detect secrets inside a file.
- On resume or reply, the controller checks the saved checkpoint against the active run's HEAD, paths and digest. A missing or corrupt checkpoint stops the run with `checkpoint-or-check-error`. Inspect the local records and worktree before seeking founder review. Status alone does not compare live files or authenticate the records. Only use a trusted local state directory.
- One coordinator per trusted worktree. SQLite locks prevent concurrent state writes and release on process exit. If interrupted, inspect status and the worktree. Interrupted checks stop instead of replaying. Do not edit state to bypass limits or continue an uncertain operation.

## Provider interface

A trusted host can import `run(root, plan, provider)` from workflow.mjs. Pass an absolute repository root and a plan with milestone, goal, files and optional limits. The provider supplies a name and async delegate(task, signal). It must honor cancellation, maintain sandbox restrictions, use distinct real reviewers and return { id, actor, status, summary }. The controller generates the task ID, role, cycle, prompt, digest, HEAD, file scope, deadline, goal, context and memory. Reviewers receive current check evidence without other verdicts. See workflow.test.mjs for an executable local adapter example.

The native host uses CLI commands `start`, `status`, `reply` and `stop` across processes. These share the same transitions with `run`. If a provider responds or fails after another run has replaced its own, the in-process `run` rejects with `Run replaced` and leaves the new assignment intact. Discard the late result. Add eligible adapters in trusted host code after review. No dynamic plugin loading, credential handling or network transport is built in. Treat provider input and saved history as data. Identity is reported by the host and cannot be independently authenticated here. Separate human review is still required.
