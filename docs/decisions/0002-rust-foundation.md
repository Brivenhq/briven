# ADR 0002: Rust foundation stack and M0 scope

> Written before the project was renamed from Invariant to Plumb ([ADR 0007](0007-rename-to-plumb.md)) and then to Briven. Names below are historical; see [ADR 0009](0009-rename-to-briven.md) for the current crate and binary names.

- Status: proposed (awaiting founder review at the M0 gate)
- Date: 2026-12-15
- Milestone: M0 only

## Context

The ROADMAP M0 milestone asks for a reproducible Rust workspace with these parts:

- contract, runner, CLI and mock-api crates
- real tests
- a pinned stable toolchain
- a lockfile, README, CI and one ADR

The CLI must expose `--help` and `--version`, and it must mark unfinished commands without faking success. SPEC section 2 names the eventual stack: Tokio, Reqwest with rustls, Serde, Clap, thiserror and tracing. It also fixes the dependency direction: cli -> runner -> contract, with mock-api independent. The M0 assignment also says: no new dependencies, no transport and no external calls.

## Decision

1. **Toolchain:** keep the supplied `rust-toolchain.toml`, which pins `1.100.1-x86_64-pc-windows-gnu` with rustfmt and clippy. Windows is the verified development platform.
2. **Workspace:** four packages, all `0.1.0`, edition 2021, resolver 2 and `publish = false`.
   - `invariant-contract` (library)
   - `invariant-runner` (library)
   - `invariant` (binary)
   - `invariant-mock` (binary)
3. **Dependencies:** std and local paths only. Each path dependency does real work:
   - The runner builds `describe()` from `invariant_contract::format_label()`.
   - The CLI uses the runner's `Command`, `unfinished` and `describe` for parsing, error text and `--version`.
   - `invariant-mock` depends on nothing.
   - `Cargo.lock` is the Cargo-generated file and stays committed.
4. **Unfinished commands:**
   - `validate` (M1), `run` (M2) and mock serving (M2) exit 2 with a clear message on stderr.
   - They read no files, bind no ports and make no requests.
   - Unknown input is not echoed back.
   - A failure to write output exits 3.
5. **Testing:** inline `#[cfg(test)]` unit tests in each crate cover both success and failure paths. CLI logic is a pure `dispatch` function, so it can be tested without starting a process.

## Alternatives considered

**Adding Clap, Serde and thiserror now.**

- Rejected for M0.
- The assignment forbids new dependencies, and none is needed to print help and version text.
- The hand-written parser is small. Whether to replace it with Clap is a separate decision when real arguments arrive. That is a proposal, not an authorization.

**MSVC target instead of GNU.**

- MSVC is the more common Windows target and has broader ecosystem testing.
- GNU avoids needing the Visual Studio Build Tools.
- The supplied pin is kept. Any change is a founder decision.

**Edition 2024.**

- Edition 2021 was supplied and verified.
- Moving later is mechanical and reversible.

**Exit 0 or exit 1 for unfinished commands.**

- Rejected, because that would look like a pass or an assertion failure.
- Exit 2 (usage or invalid) cannot be confused with either.

**Integration tests that start the binaries.**

- Deferred, because `tests/` paths were not authorized for M0.

## Consequences

- The build is fast and has no third-party license or supply-chain surface in M0. The tradeoff is that later milestones add the SPEC dependencies and their lockfile changes, which must be reviewed then.
- There is a known inconsistency for M0: exit 3 means "output write failed", while SPEC defines exit 3 for `run` as an execution error. The smallest reversible fix is to revisit this when `run` is implemented in M2.
- `main`'s exit-code mapping and the exit 3 path have no automated tests yet.
- `invariant-mock` only checks its first argument. Mode and port values are not validated until serving exists.
- Pinning the GNU target means contributors on other platforms need a matching toolchain override, or a later decision to support more targets.
- Nothing in this ADR authorizes M1 or later milestones.
