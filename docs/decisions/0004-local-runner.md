# ADR 0004 — Local workflow execution and evidence

> Written before the project was renamed from Invariant to Plumb ([ADR 0007](0007-rename-to-plumb.md)) and then to Briven. Names below are historical; see [ADR 0009](0009-rename-to-briven.md) for the current crate and binary names.

M2, proposed for founder review. M1 contract semantics and the existing CLI validation interface stay intact.

## Decisions

- Keep the contract crate pure. Runner validates bounded file bytes and the literal origin before calling a transport with a validated step. A recording fake verifies that invalid input makes zero calls. Only runner owns HTTP behavior.
- Accept HTTP on the two literal loopback addresses only. Construct the URL from a checked socket address and the M1 request path. Reqwest has default features off, a rejecting DNS resolver, no proxy, no redirects, no retries and no idle reuse. TLS, including rustls, has no role in this HTTP-only scope. Revisit the client configuration before any separately approved HTTPS work.
- Use a current-thread Tokio runtime. Race every attempt against cancellation, five seconds per request and a shared 30-second monotonic deadline. Drop unfinished futures and release sockets. Cancellation cannot undo a POST already received by the fixture. A cancellation pending when the last step completes still ends the run as an execution error, never a pass. Read chunks under the 256 KiB cap even without a declared length. Local file loading precedes the workflow timer and assumes trusted regular files.
- Evaluate all assertions of a received step in order so one unsuccessful check does not hide other results. Stop at the first failed step. Retain only successful JSON bodies referenced by later steps. The ten-step limit bounds retained documents to nine. Parsed JSON and transient clones can occupy more memory than the bounded wire bytes.
- Emit only typed result fields. Fixed categories replace transport and validation details. A contract hash covers the exact complete file, including whitespace. A rejected oversized prefix is never hashed as a complete file. UUID v4 identifies runs. UTC is for display, monotonic elapsed time for durations. Contract-authored pointers and IDs appear in reports. Text escapes pointer control characters.
- Keep OS-native CLI arguments and the existing parser. A larger CLI framework would duplicate a small command surface. Axum serves two routes on 127.0.0.1 with a separate state per instance. It uses a 64 KiB request limit and a single replaceable invoice. Regression adds one minor unit on retrieval only. Port zero permits isolated tests.
- New direct crates are Tokio, Reqwest, sha2, uuid, time and Axum. Reuse Serde and serde_json. The lockfile records tested versions. Windows GNU needs the MinGW assembler and dlltool on PATH. Release license obligations and hosted CI review are separate from this local gate.

## Evidence boundary

The example distinguishes a controlled semantic difference from a connection failure. It makes no claims about external providers, concurrent billing operations or production idempotency. No M3 work is authorized by this decision.
