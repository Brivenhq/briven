# ADR 0008 — Preparing the repository for publication

> The project has since been renamed from Plumb to Briven. Names, URLs and package details below are historical; see [ADR 0009](0009-rename-to-briven.md) for the current ones.

Founder-authorized, 2026-12-16. Local only, not pushed.

## Decisions

- **License: `MIT OR Apache-2.0`** (founder decision), copyright 2026 David Rudoy. `LICENSE-MIT` and `LICENSE-APACHE` hold the standard texts, and every crate declares `license = "MIT OR Apache-2.0"`. The Apache text is unchanged except that the appendix's boilerplate copyright line is filled in. Contributions are inbound under the same terms. [licensing.md](../licensing.md) records the reasons and the alternatives considered.
- **Vulnerability reports go through GitHub private vulnerability reporting** ([SECURITY.md](../../SECURITY.md)). No personal email address is published. The feature must be enabled in the repository's settings before the link works.
- **[CONTRIBUTING.md](../../CONTRIBUTING.md)** states the scope process, the checks to run (the SPEC gates: fmt, clippy with `-D warnings` and `--locked`, and locked tests) and the inbound license clause. Whether to require a Developer Certificate of Origin or a contributor license agreement is still open.
- **CI also runs when only `.gitattributes` changes**, because it decides the bytes that contract hashes cover.
- The crates stay `publish = false`. Publishing to crates.io is a separate decision (the name `plumb` is taken there; see [ADR 0007](0007-rename-to-plumb.md)).

## Consequences

- Distributing prebuilt binaries still needs a third-party notices file ([licensing.md](../licensing.md)).
- Whether the engineering controller (`agents/`) and its local-state references stay in the public repository is a separate founder decision. Nothing was moved or removed here.
