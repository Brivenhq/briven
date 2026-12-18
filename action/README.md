# Briven contract check (GitHub Action)

Runs Briven contracts in a GitHub Actions job and fails the job when a contract does not pass.

- It builds `briven` from the source this action is part of, with the pinned toolchain and the committed lockfile. A `briven` binary you already have can be used instead.
- It runs each contract with `briven run`, saves every result with `--history`, and prints what `briven` prints.
- A test-mode key reaches `briven` only through an environment variable that you name with `allow-env`. The key itself is never an input.
- It adds a short Markdown summary to the job summary: one row per contract, and what the saved results say about each contract's behavior. The summary holds no request data, no response data and no key.

**Status: written and tested on one Windows machine on 2026-12-18. It has not run on GitHub yet.** The script was run there with Git's bash, against the local mock, by the tests in `crates/cli/tests/action.rs`. The workflow [`.github/workflows/action-demo.yml`](../.github/workflows/action-demo.yml) runs the action on a GitHub runner; its first run there is the first real proof. See [What has not been verified](#what-has-not-been-verified).

## Use it

Pin the action to a full commit SHA. A branch or tag name can be moved to other code later; a SHA cannot.

### Against a mock that runs in the same job

```yaml
jobs:
  contracts:
    runs-on: ubuntu-24.04
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@<commit SHA>   # your repository, with your contracts
        with:
          persist-credentials: false
      # ... start your API or a mock on a loopback port here ...
      - uses: brivenhq/briven/action@<commit SHA>
        with:
          contracts: |
            contracts/invoice.contract.json
            contracts/payments
          base-url: http://127.0.0.1:8089
```

### Against a real API in test mode

Store the test-mode key as a GitHub secret, put it in an environment variable on the step, and give the action the variable's **name**:

```yaml
      - uses: brivenhq/briven/action@<commit SHA>
        with:
          contracts: contracts/stripe-test
          allow-host: api.stripe.com
          allow-env: STRIPE_TEST_KEY
          https: "true"
        env:
          STRIPE_TEST_KEY: ${{ secrets.STRIPE_TEST_KEY }}
```

`briven` applies the same rules as on your own machine: the contract must declare the host, `allow-host` must name the same host, `allow-env` must name the variable the contract reads, and a key that is marked live is refused. See the main [README](../README.md#real-apis-in-test-mode-contract-format-v2).

The GitHub REST API pack (`contracts/github-api`, with `allow-host: api.github.com` and `allow-env: GITHUB_TOKEN`) needs a token of its own, and GitHub has no test mode. Store a fine-grained personal access token that is restricted to the test repository as a secret under another name, and map it on the step: `GITHUB_TOKEN: ${{ secrets.BRIVEN_GITHUB_PAT }}`. Do not map the workflow's own `secrets.GITHUB_TOKEN`: each contract first asks GitHub who the token's user is, which is understood to fail for that token. The pack has not been run against GitHub, in a workflow or anywhere else; read [its README](../contracts/github-api/README.md) first.

## Inputs

| Input | Required | Meaning |
| --- | --- | --- |
| `contracts` | yes | Contract files, one per line, relative to the working directory. A line that names a folder stands for every `*.contract.json` file directly inside it, in name order. At most 50 files. The paths are shown in the log and in the summary. |
| `base-url` | no | Loopback origin of an API or mock in the same job, such as `http://127.0.0.1:8089`. Passed to `briven run --base-url`. |
| `allow-host` | no | The HTTPS host the contracts declare, such as `api.stripe.com`. Passed to `--allow-host`. Needs `https: "true"`, or a `briven-bin` that was built with HTTPS support. |
| `allow-env` | no | The **name** of the environment variable that holds the key: an uppercase letter, then up to 63 uppercase letters, digits or underscores. Passed to `--allow-env`. Anything else stops the step before any command runs. |
| `https` | no | `"true"` builds Briven with HTTPS support, which needs a C compiler on the runner. Default `"false"`. |
| `history-dir` | no | Folder for the saved results. Default: `briven-history` in the runner's temporary directory, which lasts for one job. The path is written to the step's outputs. |
| `briven-bin` | no | Path to a `briven` binary to use. A name without a folder means the file of that name in the working directory. When the input is empty, the action builds one. |

Every contract in one use of the action gets the same options. Use the action once per API if your contracts need different ones.

## Outputs

| Output | Meaning |
| --- | --- |
| `failed` | Number of contracts that did not exit 0. |
| `history-dir` | The folder that holds the saved results. |
| `summary-file` | A file with the Markdown this use added to the job summary. Each use of the action writes it into a new folder of its own in the runner's temporary directory. |

The outputs are written after the last contract has run. They are meant for steps that run when the action succeeded or when you set `continue-on-error: true`; whether GitHub keeps the outputs of a failed step was not checked.

## When the job fails

The step fails when at least one contract does not exit 0. Each contract's exit code is in the log and in the summary:

| `briven run` exit code | Summary says |
| --- | --- |
| 0 | passed |
| 1 | assertion failed |
| 2 | invalid or refused; nothing was sent |
| 3 | could not be completed |
| anything else | briven ended abnormally |

The step's own exit code is 1 when a contract did not pass, and 2 when an input cannot be used or Briven could not be built. In the second case no contract is run.

## The job summary

For a contract that passed in an earlier step of the job and fails now, the summary looks like this:

```markdown
### Briven contract check

| Contract | Result | Exit code |
| --- | --- | --- |
| `examples/invoice.contract.json` | assertion failed | 1 |

1 contract(s) run: 0 passed, 1 did not pass.

#### Run history

2 result(s) read.

| Contract | Environment | Runs | Latest run | Behavior now | Since |
| --- | --- | --- | --- | --- | --- |
| `invoice-roundtrip` | `local-demo` | 2 | `assertion_failed` | `assertion_failed` | `2026-12-18T13:51:04.4143484Z` |

Failing now:

- `invoice-roundtrip` (`local-demo`), step `retrieve`, assertion 2 (`json_equals_capture`): value differs from the expected value

Behavior changes between judged runs, newest first:

- `invoice-roundtrip` (`local-demo`) at `2026-12-18T13:51:04.4143484Z`: `passed` -> `assertion_failed` (previous judged run `2026-12-18T13:51:03.8793724Z`)
  - step `retrieve`: `passed` -> `assertion_failed`
    - assertion 2 (`json_equals_capture`): passed -> failed (value differs from the expected value)
```

The first part is written by the action: the contract's path, a fixed phrase and the exit code. A path is shown only when it consists of letters, digits and `._/-` and is at most 200 characters long; any other path is shown as `contract 3 (path not shown)`, so a file name cannot add Markdown, HTML or a link to the summary. On a Windows runner a backslash in a path is shown as a slash.

The second part is the output of `briven history <dir> --format markdown` ([docs/history.md](../docs/history.md)). It repeats only contract and step ids, host names, timestamps and the fixed words of the result format. It never holds a response value, a request value, a pointer from a contract, the name of the key's variable or the key. It covers every result in the history folder, so a second use of the action in the same job also reports what the first one saved.

The two parts have different sources. The table is this step's own result: the exit code of each `briven run`. The run history says what the files in the history folder say. If you restore that folder from a cache or an artifact, whoever could write to it decides what the second part shows, including a made-up result dated in the future that then counts as the newest run. The step's exit code and the table do not depend on the folder.

When the history report cannot be made, or is longer than 800,000 bytes, the summary says so in one sentence and the step's result does not change.

## Keeping a key secret

What the action does:

- No input is pasted into shell text. Inputs reach the script as environment variables, so a contract path or any other input cannot run as code.
- `allow-env` must be a variable name. A value that is not one, such as a key pasted there by mistake, stops the step with a fixed message that does not repeat it. The check looks at the form only: a key that consists of uppercase letters, digits and underscores alone would pass it and be used as a name on command lines, which are not printed.
- `briven run` is the only program started with the key's variable in its environment. Every other program is started without it: the toolchain installation, the build (which runs the build scripts of third-party crates), the history report and the small tools the script uses. This keeps the key away from the build by default. It is not isolation: the variable stays in the environment of the step's shell, and a hostile program in the same job could look for it there. To keep the key out of the step that builds altogether, see [Building without the key](#building-without-the-key).
- The build does not take its configuration from your repository. Cargo is started in the Briven source, so a `.cargo/config.toml` in your working directory is not read. The variables that change what `rustup` and `cargo` do are removed for these two programs: `RUSTFLAGS`, `RUSTDOCFLAGS`, `RUSTC`, every `RUSTC_*`, every `CARGO_*` except `CARGO_HOME`, and every `RUSTUP_*` except `RUSTUP_HOME`. Cargo still reads the configuration of the Rust installation (`CARGO_HOME`). The rest of the job's environment is passed on as it is: `PATH` decides which `rustup` is started, and with `https: "true"` the build uses the variables that name the C compiler, such as `CC` and `CFLAGS`. A step that ran earlier in the job and changed these can change the build.
- While `briven run` prints, GitHub is told to read no workflow command from the log, with `::stop-commands::` and a random word. A failing assertion is printed with its pointer, which is text the contract's author chose. The word is made from the random name of the folder that holds the step's summary and from bash's `$RANDOM`, which is not a cryptographic source. A contract is written before the job starts and would have to contain the word.
- Nothing the action prints or writes is built from the key. `briven` reads the key, sends it only in the `Authorization` header to the confirmed host, and writes no result, history file or message that holds it.
- Two inputs are shown as they are: the paths in `contracts`, in the log and the summary, and `history-dir`, in the step's outputs. A key pasted into one of them by mistake would be shown there. No other input is printed.

What you must do:

- Pass the key with `env:` from a GitHub secret, as shown above. Never put it in `with:`, in a contract file or in the repository.
- Use a test-mode key with the fewest permissions the contracts need.
- Give the step no other secret. Only the variable named by `allow-env` is kept from the build; anything else in the step's `env:` is visible to every program the step starts.
- Pin this action, and every other action in the job, to a commit SHA that you have looked at.
- Do not run a job that has the key on code you do not control. A workflow triggered by `pull_request_target`, or one that checks out a fork's code, lets that code read the job's secrets. Contracts are data, but a contract chooses which requests are sent with the key to the confirmed host.
- Give the job no more than `permissions: contents: read`.

GitHub also masks a registered secret in the log. That is a second line of defense and does not cover a transformed copy of the value.

On a Windows runner, bash treats the names of environment variables as case-sensitive and Windows does not. If the step sets the variable under a name that differs from `allow-env` only in letter case, the build and the history report still see it. Use the same spelling in both places.

## Keeping history between jobs

The default history folder is deleted with the job, so the summary compares only the runs of that job. To see when behavior changed from one workflow run to the next, set `history-dir` to a folder that you save and restore yourself, for example with a cache or artifact action that you pin and trust. The action does not do this: it uses no other action.

History files are value-free, but they do show which contracts ran, when, against which host and with what outcome. Treat a saved history folder as you would treat the job log.

## What it needs on the runner

- bash, and `mktemp`, `wc`, `cat` and `rm`. GitHub's Linux, macOS and Windows runners have them.
- To build: `rustup`. The action installs the Rust release that `rust-toolchain.toml` pins, with `rustup toolchain install`, if the runner does not have it, and starts that release's cargo with `rustup run`. That download is the only thing the action fetches besides the crates in `Cargo.lock`.
- On a Windows runner the pinned release is the one for the GNU host (`x86_64-pc-windows-gnu`). It needs MinGW-w64 binutils with `dlltool.exe` and `as.exe` on `PATH`, and MinGW-w64 GCC for `https: "true"`; the main [README](../README.md#prerequisites-windows) describes this for a developer machine. Whether GitHub's Windows images provide them was not checked.
- If your runners reach Rust downloads or crates only through a mirror that is set with environment variables such as `RUSTUP_DIST_SERVER` or `CARGO_REGISTRIES_*`, the build cannot use it, because the action removes those variables for its own `rustup` and `cargo` calls. Configure the mirror in the Rust installation's own `config.toml`, or pass `briven-bin`.
- With `https: "true"`: a C compiler, because the TLS library is C code.

The build takes a few minutes and is not cached between jobs. Once prebuilt binaries have been released, a job can download one, check its SHA-256 and pass it as `briven-bin`; the commands are in the [install section of the README](../README.md#prebuilt-binaries-available-after-the-first-release). No release exists yet.

### Building without the key

The build runs the build scripts of third-party crates, in the same step that later has the key. The action starts them without the key's variable, which is a precaution and not a wall. For a wall, build in a step that has no secret at all and give this action the binary:

```yaml
      - name: Build briven (no secret in this step)
        shell: bash
        env:
          # The release that rust-toolchain.toml names at that commit. The file
          # pins it for a Windows host; this is the same release for the
          # runner's own host.
          RUSTUP_TOOLCHAIN: "1.100.1"
        run: |
          git clone https://github.com/brivenhq/briven "$RUNNER_TEMP/briven-src"
          git -C "$RUNNER_TEMP/briven-src" checkout --detach <commit SHA>
          rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --no-self-update
          cd "$RUNNER_TEMP/briven-src"
          cargo build --release --locked -p briven --features https
      - uses: brivenhq/briven/action@<commit SHA>
        with:
          contracts: contracts/stripe-test
          allow-host: api.stripe.com
          allow-env: STRIPE_TEST_KEY
          briven-bin: ${{ runner.temp }}/briven-src/target/release/briven
        env:
          STRIPE_TEST_KEY: ${{ secrets.STRIPE_TEST_KEY }}
```

This example was written, not run. It is for a Linux or macOS runner: on a Windows runner leave `RUSTUP_TOOLCHAIN` out, and the binary is `briven.exe`.

## What has not been verified

- Nothing here has run on a GitHub runner. That covers the build on Linux, macOS and Windows runners, `GITHUB_STEP_SUMMARY` and `GITHUB_OUTPUT` as GitHub provides them, and how a composite action receives the `env:` of the step that uses it.
- That GitHub reads no workflow command between `::stop-commands::` and the closing word was written from memory of GitHub's documentation and not seen on a runner. The tests check only that the script prints these lines around the output of each run.
- Whether GitHub masks a registered secret in the file behind `summary-file` was not checked. Masking applies to the log.
- The `https` build inside the action has not been run anywhere. The same `cargo build` was made by hand on Windows.
- The demo workflow runs on one Linux runner. Its first run will say nothing about macOS or Windows runners.
- A real `rustup toolchain install` by the script. The tests use stand-ins for `rustup` and `cargo`. The rest of the build path was run for real once, on the Windows machine on 2026-12-18: the script found the installed pinned toolchain, built Briven with `rustup run` in 17 seconds from a working directory whose `.cargo/config.toml` and environment named a compiler wrapper that does not exist, and ran a contract against the local mock with exit code 0.
- The script was tested with Git's bash 5 on Windows. It is written for bash 3.2, which macOS runners have, but was not run with it.
