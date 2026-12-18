# Contributing to Briven

Briven is an early developer preview (v0.1, local by default). Small, focused pull requests are the easiest to review.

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

Run the tests for the whole workspace. `cargo test -p briven` alone fails one test in a clean checkout, because that test runs the demo script and needs the `briven-mock` binary, which only the workspace build puts next to `briven`.

`scripts/demo.sh` (or `scripts/demo.ps1` on Windows) runs every demo scenario against a healthy and a regressed mock.

The tests in `crates/cli/tests/action.rs` run the GitHub Action's script with bash. On Windows they use the bash of Git for Windows, or the one named in `BRIVEN_TEST_BASH`. They fail, and are not skipped, when there is none.

## Ground rules

- Tests exercise real behavior, including failures. Do not weaken assertions, skip tests or add `allow` attributes to silence Clippy.
- Tests and demos use loopback networking and fake data only. Never add real credentials, customer data or calls to external services. That includes test-mode keys: a contract names an environment variable, and tests plant made-up values. No test may contact a remote host, also not in a build with the `https` feature.
- Write a made-up key or token in pieces, for example `concat!("sk_", "test_", "PLANTEDvalue")` or `concat!("gh", "p_", "PLANTEDvalue")`, so that no file holds text shaped like a real key. Secret scanners cannot tell a planted value from a leaked one, and a push can be blocked because of it.
- A new output field, text line or fixed reason must be added to the shape checks in `crates/cli/tests/v2.rs` and to [docs/result-format.md](docs/result-format.md). Those checks fail on anything a result is not documented to hold, which is what keeps response data and credentials out.
- Keep dependencies minimal. Explain any new dependency in the pull request, and commit the resulting `Cargo.lock` change.
- Contract files (`*.contract.json`, including those under `contracts/`) and JSON under `examples/` must stay LF. `.gitattributes` enforces this because result hashes cover the exact bytes. It does the same for `action/*.sh`, because bash runs that script on every platform.
- The action's script gets every input through an environment variable. Never put a `${{ … }}` expression that can hold text from outside the workflow file (an input, a file or branch name, a title, a secret) into the text of a `run:` step: GitHub pastes its value into the script before bash reads it, so such text could run as code. Pass it through `env:` instead. The only expressions in `run:` text in this repository are constants of a job's own matrix, in `ci.yml`. Pin every action a workflow uses to a full commit SHA.

## License

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as in the [README](README.md#license) (`MIT OR Apache-2.0`), without any additional terms or conditions.
