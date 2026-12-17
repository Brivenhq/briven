# ADR 0009 — Rename the project from Plumb to Briven

Founder decision, 2026-12-17. Local only, not pushed or published.

## Decision

| Before | After |
| --- | --- |
| Project name Plumb | Briven (README: "Formerly Plumb (and before that, Invariant)") |
| Package `plumb-contract`, crate `plumb_contract` | `briven-contract`, `briven_contract` |
| Package `plumb-runner`, crate `plumb_runner` | `briven-runner`, `briven_runner` |
| Package `plumb-mock`, binary `plumb-mock`, crate `plumb_mock` | `briven-mock`, binary `briven-mock`, crate `briven_mock` |
| Package `plumb-api-cli`, binary `plumb-api` | Package `briven`, binary `briven` |
| Repository URLs `https://github.com/Plumb-hq/plumb` | `https://github.com/briven-hq/briven` |
| No website | `https://briven.dev` |

The founder's instruction named the CLI's old names as `plumb-cli` and `plumb`. Those were the initial Plumb names; commit d1946f1 had already changed them to `plumb-api-cli` and `plumb-api` (ADR 0007). Both map to `briven`.

The `-api` suffix existed only to avoid the Plumb design-system linter's `plumb` command (ADR 0007). It is dropped. The founder reported the crates.io name `briven` as available. No registry, domain or command-collision check was made from this repository (no external calls during local preview). All packages keep `publish = false`.

The `briven-hq` GitHub organization does not exist yet. The URLs in the README and in [SECURITY.md](../../SECURITY.md) point to where the repository will be. The vulnerability-report link works only once the repository exists and private vulnerability reporting is enabled (ADR 0008).

Install from the checkout with `cargo install --locked --path crates/cli` and `cargo install --locked --path crates/mock-api`. Remove the binaries with `cargo uninstall briven briven-mock`.

## What did not change

- Directory names (`crates/cli`, `crates/runner`, `crates/contract`, `crates/mock-api`), versions (0.1.0), dependencies and their versions. Cargo updated `Cargo.lock` offline. The only change is the four workspace package names, which moved because the file is sorted.
- Contract format, semantics, validation messages, result v1 fields and values, and exit codes. **No result or JSON field carries the product name**: field names are generic, `runner_version` holds only the version (`0.1.0`), and `environment` is `local-demo`. Nothing was left unrenamed for compatibility.
- Human-readable text changed with the name, as in ADR 0007. That covers help and version output (`briven 0.1.0 (briven-runner 0.1.0, contract format v1)`), usage errors (``see `briven --help` ``), the text-mode hint (``run `briven validate <file>` ``), and the mock's help and version (`briven-mock 0.1.0`). None of these are covered by the result stability promise.
- The engineering controller is untouched: `agents/`, `.invariant-agents/`, the `/.invariant-agents/` ignore rule, and the Node package `invariant-engineering` in `package.json` and `package-lock.json`.
- The license texts name only the copyright holder, not the project, so `LICENSE-MIT` and `LICENSE-APACHE` are unchanged.
- Historical documents keep the names they were written with: ADRs 0002–0008, the `START_HERE.md` M0 brief and the handoff notes. ADRs 0002–0008 and `START_HERE.md` now carry a one-line pointer to this ADR. The 2026-12-16 capture in [result-format.md](../result-format.md) records that it was taken with `invariant-mock`; ADR 0007 had wrongly renamed it to `plumb-mock`.

## Consequences

- Anyone with the Plumb preview installed should run `cargo uninstall plumb-api-cli plumb-mock`, then install the new binaries.
- The name "Briven" has not been trademark-cleared. See [licensing.md](../licensing.md).
- Creating the `briven-hq` organization and repository, enabling private vulnerability reporting there, and any crates.io publication remain separate founder actions.
