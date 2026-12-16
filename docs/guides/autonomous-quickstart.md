# Autonomous tooling quickstart

Open Windows PowerShell at the root of a clean Git repository. Confirm that Node.js 26 and Git are installed and that you are already signed in to Codex.

## 1. Run the local smoke test

```powershell
npm.cmd run autonomous:smoke
```

The smoke test uses local fake providers and a disposable Git repository.

## 2. Check status

```powershell
npm.cmd run autonomous:status
```

Review the latest report before proceeding.

## 3. Start approved jobs

```powershell
npm.cmd run autonomous
```

Only founder-approved jobs in `agents/autonomous.json` may run. The runner stays idle when the approval list is empty.

## 4. Request cancellation and check recovery

```powershell
npm.cmd run autonomous:stop
```

This requests cancellation. Before retrying, recheck the latest report and Git working tree.

```powershell
npm.cmd run autonomous:status
git status
```

See the [autonomous tooling guide](../../agents/AUTONOMOUS.md) for further details.
