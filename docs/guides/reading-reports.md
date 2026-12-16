# Reading autonomous reports

## Check the latest report

Open Windows PowerShell in the repository root with Node 26 and npm installed. Git is required to inspect the working tree and local commits.

```powershell
npm.cmd run autonomous:status
```

Inspect these six fields in the latest report.

| Field | What to check |
| --- | --- |
| `status` | Current session state |
| `reason` | Why the session reached that state |
| `assignments` | Number of agent assignments dispatched |
| `tokens` | Reported token usage |
| `jobs` | Job progress and outcomes |
| `logs` | Diagnostic details for troubleshooting |

## Decide what to do next

- **`idle`** means there are no pending approvals. Wait for founder approval before starting new work.
- **`awaiting-founder`** means the approved queue is complete. Review local commits before granting new approvals.
- **`stopped`** means work halted. Inspect `reason` and `logs`, then check the working tree and recent commits.

```powershell
git status
git log -5 --oneline
```

For stopped work, compare the Git results with the reported assignments and jobs. Preserve existing changes and resolve any uncertainty through manual review. Never automatically retry uncertain work or reuse a halted approval ID. Any further work requires fresh founder approval.

## Inspect local reports

The following JSON reports are **private and unencrypted**. Keep them local and avoid sharing their raw contents.

- `.invariant-agents/session.json`
- `.invariant-agents/<session-id>.json` (replace `<session-id>` with the relevant session ID)

If the status command fails, confirm the repository root and check the installed tools before inspecting the local reports.

```powershell
node --version
npm.cmd --version
```

Confirm that Node reports version 26 and npm returns a version. If the session outcome remains unclear, leave the work paused for manual review.

See the [autonomous tooling guide](../../agents/AUTONOMOUS.md) for the full operating procedure.
