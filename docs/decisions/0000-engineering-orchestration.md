# ADR 0000 — Local engineering orchestration

Accepted for pre-M0 developer tooling only.

The project needs repeatable delegation on Windows while the product remains deterministic and free of AI dependencies. PowerShell 5.1 here restricts script execution. Use a dependency-free Node controller called directly from PowerShell. Keep provider calls in the trusted host, separate from task selection and verification. A native Codex parent relays assignments and responses. An in-process adapter can drive the same transitions automatically. This avoids requiring a model SDK, external service or local credentials. The tradeoff is that unattended AI work requires a capable host.

Use one serial writer and separate fresh reviews of a single tested digest. Share a three-repair budget between test and review failures. Fail closed on mismatches and preserve the founder gate. Serial review costs time but simplifies ownership and invalidation. Agent identity is attested by the host. Human review remains necessary.

Preserve Git HEAD plus scoped bytes locally instead of creating commits, staging or stashing user work. Keep state and short project notes ignored. This permits manual comparison and recovery of bytes, including new files. It requires a trusted worktree, local disk space and deliberate retention. Never put sensitive files in scope. Existing product contracts, roadmap and approval rules stay unchanged.
