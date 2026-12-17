# Contributing to Briven

Briven is an early developer preview (v0.1, local only). Small, focused pull requests are the easiest to review.

## Before you start

- For anything beyond a small fix, open an issue first. [docs/SPEC.md](docs/SPEC.md) and [docs/ROADMAP.md](docs/ROADMAP.md) define behavior and scope.
- Changes to the contract format, the result format or exit codes need an issue and a short architecture decision record in [docs/decisions/](docs/decisions/).
- Report security vulnerabilities privately as described in [SECURITY.md](SECURITY.md), not in issues or pull requests.

## Build and check

The Rust toolchain is pinned in `rust-toolchain.toml`. On Windows, see [Prerequisites (Windows)](README.md#prerequisites-windows) in the README. Before opening a pull request, run:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

`scripts/demo.sh` (or `scripts/demo.ps1` on Windows) runs every demo scenario against a healthy and a regressed mock.

## Ground rules

- Tests exercise real behavior, including failures. Do not weaken assertions, skip tests or add `allow` attributes to silence Clippy.
- Tests and demos use loopback networking and fake data only. Never add real credentials, customer data or calls to external services.
- Keep dependencies minimal. Explain any new dependency in the pull request, and commit the resulting `Cargo.lock` change.
- Contract files and JSON under `examples/` must stay LF. `.gitattributes` enforces this because result hashes cover the exact bytes.

## License

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as in the [README](README.md#license) (`MIT OR Apache-2.0`), without any additional terms or conditions.
