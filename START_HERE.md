# Briven (formerly Plumb, and before that Invariant) — start here

_Historical M0 kickoff brief. It describes the project under its original name, Invariant; see [ADR 0007](docs/decisions/0007-rename-to-plumb.md) and [ADR 0009](docs/decisions/0009-rename-to-briven.md)._

1. Create a new empty project directory or use this extracted folder as your project directory. Keep `CLAUDE.md` at repository root and the two specifications under `docs/`.
2. Open the directory in your coding agent. If using a terminal with Claude Code already installed and configured, run `claude` in the directory. Codex can use the same files; explicitly instruct it to read CLAUDE.md or copy that file to AGENTS.md for Codex conventions. No installation or account access has been performed for you.
3. Paste this first prompt:

---
You are the senior founding engineer implementing Invariant. Read CLAUDE.md, docs/SPEC.md and docs/ROADMAP.md in full. Inspect the repository and installed tooling. Implement milestone M0 ONLY: the minimal Rust workspace foundation with the four proposed crates, a pinned compatible stable toolchain, Cargo.lock, minimal meaningful smoke tests, CLI help/version, README, CI, and one short architecture decision record. Do not implement the contract engine or runner yet. Do not add a web app, database, external API, account, paid service, or deploy anything. Do not claim unfinished commands work.

Before changing code, state your concise plan and any material assumptions. Then implement and run real verification commands: cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace --locked. Review your diff and dependency choices. If tooling or network access blocks a check, explain exactly what failed and do not claim it passed. Do not commit or push unless I explicitly request it.

When complete, provide the changed files, actual commands/results, acceptance checklist, known issues, and the recommended next step. Stop after M0 and wait for my approval.
---

4. Send the completion report and relevant diffs to an independent reviewer before moving to M1. Never send secrets. For later milestones, authorize one milestone by ID; do not ask the agent to build the entire platform at once.

This is a planning starter kit, not implemented software. It has not been compiled or tested. The working name and customer demand have not been validated. The initial mock design and JSON contract format are deliberate simplifying decisions.
