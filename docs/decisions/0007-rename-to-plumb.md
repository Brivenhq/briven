# ADR 0007 — Rename the project from Invariant to Plumb

> The project has since been renamed from Plumb to Briven. Names, URLs and package details below are historical; see [ADR 0009](0009-rename-to-briven.md) for the current ones.

Founder decision, 2026-12-16. Local only, not pushed or published.

## Decision

| Before | After |
| --- | --- |
| Project name Invariant | Plumb (README: "Formerly Invariant") |
| Package `invariant-contract`, crate `invariant_contract` | `plumb-contract`, `plumb_contract` |
| Package `invariant-runner`, crate `invariant_runner` | `plumb-runner`, `plumb_runner` |
| Package `invariant-mock`, binary `invariant-mock`, crate `invariant_mock` | `plumb-mock`, binary `plumb-mock`, crate `plumb_mock` |
| Package `invariant`, binary `invariant` | Package `plumb-api-cli`, binary `plumb-api` |
| Repository URLs | `https://github.com/Plumb-hq/plumb` (repository `plumb` in the `Plumb-hq` organization; the founder confirmed the organization is registered) |

The final preview names supersede the initial CLI names. Install from the checkout with `cargo install --locked --path crates/cli`. All packages keep `publish = false`.

The [Plumb design-system linter](https://github.com/aram-devdocs/plumb) already uses the package `plumb-cli` and the command `plumb`. We kept the Plumb brand and chose an API-specific command so the two tools can coexist. We ship no `plumb` alias.

## What did not change

- Directory names (`crates/cli`, `crates/runner`, `crates/contract`, `crates/mock-api`), versions (0.1.0), dependencies and their versions. `Cargo.lock` was regenerated offline by Cargo, and its only change is the four workspace package names.
- Contract format, semantics, validation messages, result v1 fields and values, and exit codes. No result or JSON field contains the product name. `runner_version` holds only the version (`0.1.0`). `environment` is `local-demo`.
- Human-readable text changed with the name: help and version output (`plumb-api 0.1.0 (plumb-runner 0.1.0, contract format v1)`), usage errors (``see `plumb-api --help` ``), the text-mode hint (``run `plumb-api validate <file>` ``) and mock help. None of these are covered by the result stability promise.
- The engineering controller is untouched: `agents/`, `.invariant-agents/`, the `/.invariant-agents/` ignore rule, and the Node package `invariant-engineering` in `package.json` and `package-lock.json`, which runs the controller's tests. `agents/autonomous.json` still describes the M0 goal with the old crate names, as a historical record.
- Historical documents keep the old name where they describe the past: ADRs 0002–0006 (each now carries a one-line pointer to this ADR), the `START_HERE.md` M0 brief, and the handoff notes.

## Consequences

- Anyone with the old binaries installed should run `cargo uninstall invariant invariant-mock`, then install the new ones.
- The name "Plumb" has not been cleared for trademark, domain or registry use. See [licensing.md](../licensing.md).
