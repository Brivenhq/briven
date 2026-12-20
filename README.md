# Briven

Formerly Plumb (and before that, Invariant). See [ADR 0009](docs/decisions/0009-rename-to-briven.md). Website: [briven.dev](https://briven.dev).

Briven checks an API against an explicit JSON contract. The demo catches a changed invoice amount even though both requests still return HTTP 200 with the same JSON shape. With `--history`, each result is kept in a local folder, and `briven history` reports when a contract that passed began to fail. See [SPEC](docs/SPEC.md) and [ROADMAP](docs/ROADMAP.md).

**Developer preview. Local by default.** Out of the box, Briven talks only to a loopback port. Use fake data and trusted local services. The demo performs a real POST to a loopback port. It provides no evidence about any external provider. No crate is published and no prebuilt binary has been released; you install from a checkout ([Install](#install)).

Contract format v2 can also check a real API in its sandbox or test mode over HTTPS, with a key taken from an environment variable. That path is opt-in at build time and on the command line. The founder has run the Stripe pack against Stripe's test mode and reported that all four contracts passed. A second pack, for issues in a test repository on GitHub's REST API, is included and has not been run against GitHub. See [Real APIs in test mode](#real-apis-in-test-mode-contract-format-v2).

## Quickstart: catch the 1000 vs 1001 regression

You need two terminals in a clone of this repository. The mock invoice API runs in the first, and `briven` runs in the second. The example contract creates an invoice for 1000 minor units and then checks that retrieving it returns the same amount. In regression mode, the mock returns 1001 with the same status and JSON shape.

Prerequisites: Git, [rustup](https://rustup.rs/), network access to crates.io for the first build, and on Windows the GNU binutils described in [Prerequisites (Windows)](#prerequisites-windows). With those in place, the steps below take a few minutes. Measured on the Windows verification machine with crates already in the Cargo cache: installing both binaries from a fresh clone took 17.2 s and 15.2 s, and the two runs below took under 2 s together. Downloading the crates and toolchain for the first time is not included in that figure and depends on your connection.

### Windows (PowerShell)

Terminal 1: install both binaries from the checkout and start the healthy mock.

```powershell
git clone https://github.com/brivenhq/briven.git briven
cd briven
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
cargo install --locked --path crates/cli
cargo install --locked --path crates/mock-api
briven-mock --mode healthy --port 8089
```

The mock prints its origin once it is listening, and keeps running:

```text
http://127.0.0.1:8089
```

Terminal 2, in the same `briven` directory:

```powershell
briven run examples/invoice.contract.json; $LASTEXITCODE
```

```text
create: passed
retrieve: passed
run: passed in 3 ms
0
```

Back in terminal 1, stop the mock with Ctrl+C and start it in regression mode:

```powershell
briven-mock --mode regression --port 8089
```

Terminal 2, the same command again:

```powershell
briven run examples/invoice.contract.json; $LASTEXITCODE
```

```text
create: passed
retrieve: assertion_failed
  json_equals_capture "/amount_minor": value differs from the expected value
run: assertion_failed in 3 ms
1
```

That is the regression: both responses were HTTP 200 with the same fields and types, but the retrieved `amount_minor` no longer equals the created one. The output names the step, operator and pointer, never the values. Add `--format json` for the machine-readable result described in [docs/result-format.md](docs/result-format.md).

Stop the mock with Ctrl+C when you are done. To remove the binaries: `cargo uninstall briven briven-mock`. If you installed the earlier Plumb preview, remove it with `cargo uninstall plumb-api-cli plumb-mock`.

### macOS and Linux (bash or zsh)

`rust-toolchain.toml` pins the Windows GNU host toolchain used for local verification. On macOS and Linux, use the same Rust release for your own host by adding `+1.100.1` to each `cargo` command:

```bash
git clone https://github.com/brivenhq/briven.git briven
cd briven
rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
cargo +1.100.1 install --locked --path crates/cli
cargo +1.100.1 install --locked --path crates/mock-api
briven-mock --mode healthy --port 8089
```

In terminal 2:

```bash
briven run examples/invoice.contract.json; echo $?
```

Then restart the mock with `--mode regression` and run the same command. The output is the same as on Windows: exit 0, then exit 1. Only the durations differ. The Linux path is exercised by the CI demo job. It was not run locally, and macOS has not been verified.

## Install

**From a checkout, with Cargo. This works today.** No crate is published, so `cargo install` needs a clone of this repository:

```text
cargo install --locked --path crates/cli
cargo install --locked --path crates/mock-api
```

The [quickstart](#quickstart-catch-the-1000-vs-1001-regression) above has the whole sequence for Windows, macOS and Linux, with the Rust toolchain to install first. A binary installed this way cannot open an HTTPS connection. For remote runs, add `--features https` to the first command; that build needs a C compiler (see [Real APIs in test mode](#real-apis-in-test-mode-contract-format-v2)).

### Prebuilt binaries (available after the first release)

**No release exists yet, so the downloads in this subsection do not work today.** The workflow that would build these files is written and has never run; see [docs/releasing.md](docs/releasing.md). Once a release is published, it will have one archive per platform and a `.sha256` file next to each archive:

| Platform | Archive |
| --- | --- |
| Windows, x86-64 | `briven-X.Y.Z-x86_64-pc-windows-gnu.zip` |
| Linux, x86-64, glibc | `briven-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| macOS, Apple silicon | `briven-X.Y.Z-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `briven-X.Y.Z-x86_64-apple-darwin.tar.gz` |

`X.Y.Z` stands for a released version: replace it in the commands below. An archive unpacks into one folder with `briven`, built with HTTPS support, and `briven-mock`, Briven's license, and the notices of the code that is compiled into the two programs.

Windows (PowerShell):

```powershell
$version = 'X.Y.Z'
$name = "briven-$version-x86_64-pc-windows-gnu"
$base = "https://github.com/brivenhq/briven/releases/download/v$version"
Invoke-WebRequest "$base/$name.zip" -OutFile "$name.zip" -UseBasicParsing
Invoke-WebRequest "$base/$name.zip.sha256" -OutFile "$name.zip.sha256" -UseBasicParsing
$expected = (Get-Content "$name.zip.sha256").Split(' ')[0]
$actual = (Get-FileHash "$name.zip" -Algorithm SHA256).Hash.ToLower()
if ($actual -ne $expected) { throw 'checksum mismatch: do not use this file' }
Expand-Archive "$name.zip" -DestinationPath .
& ".\$name\briven.exe" --version
```

Linux (bash):

```bash
version=X.Y.Z
target=x86_64-unknown-linux-gnu
base="https://github.com/brivenhq/briven/releases/download/v$version"
curl -fsSLO "$base/briven-$version-$target.tar.gz"
curl -fsSLO "$base/briven-$version-$target.tar.gz.sha256"
sha256sum -c "briven-$version-$target.tar.gz.sha256"
tar -xzf "briven-$version-$target.tar.gz"
"./briven-$version-$target/briven" --version
```

On macOS (bash or zsh), set `target` to `aarch64-apple-darwin` for Apple silicon or to `x86_64-apple-darwin` for Intel, and check the file with `shasum -a 256 -c` in place of `sha256sum -c`.

Stop if the checksum step does not print `OK`, or throws on Windows. Then run the two programs where they are, or copy them to a folder on your `PATH`. The archive holds no contracts: the quickstart's `examples/invoice.contract.json` and the packs under `contracts/` come from a clone of this repository, which then needs no Rust toolchain.

What a download does and does not give you:

- **The checksum shows that the download is complete and is the file the release build produced.** It comes from the same page as the archive, so it does not show who built it. The binaries are not code-signed or notarized: Windows SmartScreen and macOS Gatekeeper may warn or refuse to start them.
- **The Linux binary will need glibc** at least as new as that of Ubuntu 24.04, where the workflow builds it. There is no static build, and no ARM build for Linux or Windows.
- **These commands were tried without the downloads.** The checksum and unpacking commands were run on the Windows verification machine: the PowerShell ones, and `sha256sum -c` and `shasum -a 256 -c`, on an archive that the release workflow's packaging step produced when run by hand, and `tar -xzf` on a stand-in archive. The download addresses follow GitHub's form for release files and point at nothing until a release exists. Nothing was tried on Linux or macOS.

## Scenarios: healthy versus regressed, side by side

Each scenario is one example contract and one mock mode that breaks exactly what it checks. In every regressed mode the API still answers HTTP 200 with the same JSON shape; only behavior changes.

| Scenario | Contract | Healthy mock | Regressed mock | What the contract catches |
| --- | --- | --- | --- | --- |
| Amount changes on read | `examples/invoice.contract.json` | `--mode healthy`: exit 0 | `--mode regression`: exit 1 | Retrieval returns 1001 for an invoice created with 1000 (`json_equals_capture "/amount_minor"`). |
| Idempotent replay | `examples/payment-idempotency.contract.json` | `--mode healthy`: exit 0 | `--mode duplicate-replay`: exit 1 | Replaying a POST with the same idempotency key creates a second payment instead of returning the first (`json_equals_capture "/id"`). See [docs/scenarios/idempotency.md](docs/scenarios/idempotency.md). |
| Duplicate or missing items across pages | `contracts/stripe-test/invoice-item-pagination.contract.json` (format v2) | `--mode stripe`: exit 0 | `--mode stripe-page-overlap` or `--mode stripe-page-gap`: exit 1 | Following the cursor returns one item on two pages, or leaves one item on no page (`json_items_unique "/data"`). See [docs/scenarios/pagination.md](docs/scenarios/pagination.md). |

Each contract passes against the other scenario's regressed mode, because it checks only its own scenario. A test (`crates/cli/tests/demo.rs`) runs both example contracts against every v1 mode and asserts this.

The pagination scenario is one of four format v2 contracts in the Stripe test-mode pack, which has its own mock modes. `crates/cli/tests/v2.rs` runs every pack contract against every Stripe-shaped mode and asserts that each fault fails exactly one contract. See [Real APIs in test mode](#real-apis-in-test-mode-contract-format-v2).

The GitHub REST API pack has a pagination contract of its own, for a list that is read by page number, and three more contracts. `crates/cli/tests/github.rs` runs them against every GitHub-shaped mock mode in the same way. The demo scripts do not run that pack.

To try the idempotency scenario by hand, follow the quickstart with `examples/payment-idempotency.contract.json` and `--mode duplicate-replay` instead.

### Run every scenario with one command

`scripts/demo.ps1` (verified with Windows PowerShell 5.1; PowerShell 7 is untested) and `scripts/demo.sh` (bash; verified in Git Bash on Windows) do the following:

- build both binaries with the lockfile;
- for each scenario, start the mock on a free port in healthy mode and then in the regressed mode, run the scenario's contract against each, and stop the mock;
- print the results side by side.

There are seven scenarios: the two above, and the four contracts of the Stripe test-mode pack against the local Stripe-shaped mock. The pagination contract runs twice, once against a repeated item and once against a dropped one. Nothing contacts Stripe or any other remote host.

The pack's runs use a fake key that the scripts set for the `briven` process only. If your shell already has a key in `STRIPE_TEST_KEY`, the scripts do not use it and do not print it; `crates/cli/tests/scripts.rs` runs the script of the platform with such a key planted and checks both. The mock processes and the two v1 runs still inherit your environment. None of them reads the variable.

The scripts run the binaries from Cargo's target directory: `CARGO_TARGET_DIR` when it is set, `target/` otherwise.

They exit 0 only if every healthy run exits 0 and every regressed run exits 1.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/demo.ps1
```

```bash
RUSTUP_TOOLCHAIN=1.100.1 bash scripts/demo.sh   # on Windows Git Bash, omit RUSTUP_TOOLCHAIN
```

Excerpts of the actual output of `scripts/demo.ps1 -NoBuild` on Windows, 2026-12-17 (the ports are chosen by the system). The first scenario, the two pagination scenarios (without the second one's healthy run, which repeats the first) and the closing table are shown; the other four scenarios print in the same form.

```text
#### scenario: amount changes on read (examples/invoice.contract.json)

== healthy: briven-mock at http://127.0.0.1:49567
> briven run examples/invoice.contract.json --base-url http://127.0.0.1:49567
create: passed
retrieve: passed
run: passed in 3 ms
exit code: 0

== regression: briven-mock at http://127.0.0.1:49570
> briven run examples/invoice.contract.json --base-url http://127.0.0.1:49570
create: passed
retrieve: assertion_failed
  json_equals_capture "/amount_minor": value differs from the expected value
run: assertion_failed in 3 ms
exit code: 1
```

```text
#### scenario: stripe list uniqueness (contracts/stripe-test/invoice-item-pagination.contract.json)

== stripe: briven-mock at http://127.0.0.1:49609
> briven run contracts/stripe-test/invoice-item-pagination.contract.json --base-url http://127.0.0.1:49609 --allow-env STRIPE_TEST_KEY
customer: passed
item-a: passed
item-b: passed
item-c: passed
one-page: passed
paged: passed (2 pages)
run: passed in 6 ms
exit code: 0

== stripe-page-overlap: briven-mock at http://127.0.0.1:49617
> briven run contracts/stripe-test/invoice-item-pagination.contract.json --base-url http://127.0.0.1:49617 --allow-env STRIPE_TEST_KEY
customer: passed
item-a: passed
item-b: passed
item-c: passed
one-page: passed
paged: assertion_failed (2 pages)
  json_items_unique "/data": an item appears more than once
run: assertion_failed in 7 ms
exit code: 1
```

The same contract against a mock that drops an item instead of repeating one:

```text
== stripe-page-gap: briven-mock at http://127.0.0.1:53125
> briven run contracts/stripe-test/invoice-item-pagination.contract.json --base-url http://127.0.0.1:53125 --allow-env STRIPE_TEST_KEY
customer: passed
item-a: passed
item-b: passed
item-c: passed
one-page: passed
paged: assertion_failed (2 pages)
  json_items_unique "/data": item count differs from the expected count
run: assertion_failed in 6 ms
exit code: 1
```

```text
== side by side (expected: healthy exit 0, regressed exit 1)
scenario                  healthy   regressed (mock mode)                  verdict
amount changes on read    exit 0    exit 1 (regression)                    as expected
idempotent replay         exit 0    exit 1 (duplicate-replay)              as expected
stripe amount integrity   exit 0    exit 1 (stripe-amount-drift)           as expected
stripe idempotent replay  exit 0    exit 1 (stripe-replay-duplicates)      as expected
stripe list uniqueness    exit 0    exit 1 (stripe-page-overlap)           as expected
stripe list completeness  exit 0    exit 1 (stripe-page-gap)               as expected
stripe invoice total      exit 0    exit 1 (stripe-invoice-total-drift)    as expected
demo passed: every scenario passes when healthy and is caught when regressed
```

## Run history: when did the behavior change?

Add `--history <dir>` to a run, and Briven also saves that run's result as one file in the folder. `briven history <dir>` reads the folder and reports, per contract, the runs it finds and every change between them: a contract or a step that passed before and fails now, or the reverse, with the start times of both runs.

With the mock from the quickstart running in `healthy` mode, then restarted in `regression` mode:

```powershell
briven run examples/invoice.contract.json --history .briven-history; $LASTEXITCODE   # 0
# restart the mock with --mode regression
briven run examples/invoice.contract.json --history .briven-history; $LASTEXITCODE   # 1
briven history .briven-history
```

Output of an actual run on the Windows verification machine:

```text
history: 2 result(s) read

invoice-roundtrip (local-demo): 2 run(s)
  now: assertion_failed since 2026-12-18T14:04:23.0151622Z (1 judged run(s))
    failing step retrieve:
      assertion 2 (json_equals_capture): value differs from the expected value
  changed at 2026-12-18T14:04:23.0151622Z: passed -> assertion_failed (previous judged run 2026-12-18T14:04:22.9878213Z)
    step retrieve: passed -> assertion_failed
      assertion 2 (json_equals_capture): passed -> failed (value differs from the expected value)
  runs, newest first:
    2026-12-18T14:04:23.0151622Z  assertion_failed
    2026-12-18T14:04:22.9878213Z  passed
```

- **What is stored.** Exactly the document `--format json` prints, one file per run. It has no field for response values, request values or the credential, so a history folder holds none of them. It holds ids and pointers from the contract, the hash of the file that was run, the host of a remote run, the run id, times and durations, page counts, versions, and operators, statuses and fixed reasons ([docs/history.md](docs/history.md#what-is-saved) has the full list).
- **What counts as a change.** A run is *judged* when the API answered and the answers were checked (`passed` or `assertion_failed`). Each judged run is compared with the judged run before it, for the same contract in the same environment. A run that could not be completed (`execution_error`) is listed and never compared, so a network failure between two passes is not a change.
- **Safe to share a folder between runs.** A result appears under its final name only when it is complete, so runs that write at the same time do not disturb each other, and a report never reads half a file. A report opens only files with the names Briven gives results. Files that are cut short, edited into something else, saved under another name or not results at all are skipped and counted, and nothing in them is printed.
- **Exit codes.** `briven history` exits 0 when it printed a report, whatever the report shows. Gate a CI job on the exit code of `briven run`; use the report to see what changed and since when. `--format json` gives the report as one JSON document, and `--format markdown` as Markdown for a CI job summary.

[docs/history.md](docs/history.md) has the details: file names, the report's JSON and Markdown forms, limits, and what a history folder cannot tell you.

## Run contracts in CI (GitHub Action)

`action/` holds a composite GitHub Action that builds Briven, runs the contracts you name, saves each result with `--history`, fails the job when a contract does not exit 0, and adds a value-free summary to the job summary.

**It has not run on GitHub yet.** It was written and tested on the Windows verification machine on 2026-12-18; its tests run the action's script with Git's bash against the local mock. `.github/workflows/action-demo.yml` uses the action against the mock on a GitHub runner, and its first run there will be the first real proof.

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

- **The key is never an input.** It comes from a GitHub secret into an environment variable of the step, and the action is given only the variable's name. `briven run` is started with that variable; the toolchain installation, the build, the history report and the script's helper tools are started without it. That is a precaution, not isolation.
- **Your repository does not configure the build.** Cargo is started in the Briven source, so a `.cargo/config.toml` in your working directory is not read, and the Rust and Cargo variables of the job's environment are not passed to the build.
- **The job fails on exit 1, 2 or 3** of any contract. Every contract is still run, and each exit code is in the log and in the summary.
- **The summary** has one row per contract (its path, a fixed phrase and the exit code) and the output of `briven history --format markdown`. It holds no request data, no response data and no key.
- **No other action is used**, and nothing is downloaded except the pinned Rust toolchain, if the runner lacks it, and the crates in `Cargo.lock`.

[action/README.md](action/README.md) has the inputs, the outputs, an example summary, what to do to keep a key secret, and what has not been verified.

## Real APIs in test mode (contract format v2)

Contract format v2 adds what a real API needs: request headers and query strings, form bodies, a bearer token, values captured from one response and used in the next request, pagination by cursor or by page number, and the `json_items_unique` operator. Format v1 contracts are unaffected. [Contract format v2 (summary)](#contract-format-v2-summary) lists the fields, and [ADR 0010](docs/decisions/0010-contract-v2-remote.md) explains the choices.

**Status.** The automated tests cover this section on loopback only: with fake transports, real local sockets, a Stripe-shaped mock and a GitHub-shaped mock. No test contacts a remote host. The GitHub pack has never been run against GitHub. On 2026-12-18 the founder reported running the four contracts of the Stripe pack against Stripe's test mode with their own test key: each passed (exit 0). That is one run per contract on one account; it was the founder's run, and no result of it is kept in this repository. On 2026-12-19 the founder added how long each run took; [contracts/stripe-test/README.md](contracts/stripe-test/README.md) has those figures. The same day the `https` build was compiled on the Windows verification machine, and the lint and test gates pass there with the feature on. They still make no TLS connection. A run against any other API is an experiment.

### What has to be true before a request leaves your machine

1. The binary was built with `--features https`. The default build contains no TLS code and refuses every remote run.
2. The contract says `"target": "remote"` and names exactly one host in `allow_hosts`.
3. You pass `--allow-host` with that same host.
4. If the contract has `auth`, you pass `--allow-env` with the name of the variable it reads.

Each of the two options is given once, so one run confirms one host and one variable. If anything is missing, the run ends with exit 2 and a fixed reason, before any request and before the variable is read.

`briven validate <file>` shows what you would be confirming, without making a request or reading the variable: the host, the variable's name, the headers the contract may set, the most requests it can send, and each step's method and path. It does not show header, query or body values; read the contract for those.

```powershell
briven validate contracts/stripe-test/payment-intent-idempotency.contract.json
```

```text
valid: contract `stripe-payment-intent-idempotency` with 3 step(s)
  format: v2
  target: remote, https://api.stripe.com (a run needs --allow-host api.stripe.com)
  secret: bearer token from environment variable STRIPE_TEST_KEY (a run needs --allow-env STRIPE_TEST_KEY)
  headers: idempotency-key
  requests: at most 3
  steps:
    first: POST /v1/payment_intents
    replay: POST /v1/payment_intents
    retrieve: GET /v1/payment_intents/{id}
```

A remote run is then bounded:

- HTTPS on port 443 to that one host, with certificate verification always on. No option turns it off.
- No redirects, no proxies (proxy environment variables are ignored) and no retries.
- 5 seconds per request, 30 seconds per run, at most 50 requests per run, at least 250 ms between requests, and 256 KiB per response.
- A DNS answer that is not a public address (loopback, private, link-local and similar) is refused, so a host name cannot steer the run into your local network.

### Secrets

A contract never contains a secret. It names an environment variable:

```json
"auth": {"scheme": "bearer", "token": {"env": "STRIPE_TEST_KEY"}}
```

- The variable is read once, after every other check has passed, and only if you passed `--allow-env STRIPE_TEST_KEY`. A contract cannot make Briven read a variable you did not name.
- The value is sent only as the `Authorization: Bearer` header. It is never logged and never part of a result or an error message, even when the API echoes it back: a result is built from fixed strings and names written in the contract, and has no field that response data could fill.
- An API that echoes the key cannot get it sent on either. Before each request, Briven looks for the key in the request's path, query, headers and body, as it is, percent-encoded and JSON-escaped. If a captured value would put it there, the request is not sent and the run ends with `request would carry the secret outside the Authorization header` (exit 3). A key that comes back transformed in some other way, for example base64-encoded, is not recognized.
- A key that is recognizably live is refused before any request: any value with a part `live`, `prod` or `production` between `_`, `-` or `.`, such as `sk_live_…`. Briven cannot recognize a live key from a provider that does not mark them, so using a test key remains your responsibility.
- Stripe test keys and Stripe's host belong together. A contract for `api.stripe.com` accepts only `sk_test_…` and `rk_test_…`, also against a mock, and a key of that shape is refused by a contract for any other host. A contract you did not write cannot send your Stripe test key somewhere else, even if you confirm its host.
- GitHub tokens and GitHub's API host belong together in the same way. A contract for `api.github.com` accepts only a value that starts with `github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_`, also against a mock, and a value of that shape is refused by a contract for any other host. A GitHub token is a real credential, not a test-mode key, so more is refused for other hosts: a longer value that holds such a token, either after a character that is not a letter or a digit, for example a clone URL with a token in it, or anywhere when 20 or more letters or digits follow the prefix. Briven checks how the value starts and where it is going. It does not know what the token may do; you decide that when you create it.
- A contract with `auth` and `"target": "local-demo"` needs `--base-url`. A key is never sent to the default port, where any local program could be listening.
- A contract whose text holds a Stripe key marker (`sk_live_`, `sk_test_`, `rk_live_`, `rk_test_`, `whsec_`) or a GitHub token marker (`github_pat_`, or `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_` followed by 20 or more letters or digits) is invalid, wherever the marker is: a path, a name, a pointer, a value. A literal header, query, form or JSON body value that starts with `Bearer ` or `Basic ` is invalid too. This catches a pasted Stripe key, GitHub token or `Authorization` value. It is not a secret scanner, and it does not recognize other providers' keys.
- The value stays in the process's memory and environment for the length of the run. Briven does not protect against other programs running as you.

### The Stripe test-mode pack

`contracts/stripe-test/` holds four contracts: create-then-retrieve amount integrity, `Idempotency-Key` replay, list pagination completeness and invoice total consistency. [contracts/stripe-test/README.md](contracts/stripe-test/README.md) describes them, the assumptions they make about Stripe, and what they leave behind in a test account. They were written from knowledge of Stripe's public documentation, which could not be opened while they were written. On 2026-12-18 the founder reported that all four passed against Stripe's test mode (exit 0 each).

Against the local Stripe-shaped mock, in the default build. Start the mock in one terminal:

```powershell
briven-mock --mode stripe --port 8089
```

In another terminal (PowerShell; in bash use `export STRIPE_TEST_KEY=sk_test_mock_briven_local_only`). The key is a fake that only the mock accepts:

```powershell
$env:STRIPE_TEST_KEY = 'sk_test_mock_briven_local_only'
briven run contracts/stripe-test/invoice-item-pagination.contract.json --base-url http://127.0.0.1:8089 --allow-env STRIPE_TEST_KEY; $LASTEXITCODE
```

```text
customer: passed
item-a: passed
item-b: passed
item-c: passed
one-page: passed
paged: passed (2 pages)
run: passed in 7 ms
0
```

Restart the mock with `--mode stripe-page-overlap` and the same command exits 1 with `json_items_unique "/data": an item appears more than once`. With `--mode stripe-page-gap` it exits 1 with `item count differs from the expected count`. The other fault modes are `stripe-amount-drift`, `stripe-replay-duplicates` and `stripe-invoice-total-drift`; each fault mode breaks exactly one contract of the pack.

Against Stripe's test mode, with your own test key. This needs a C compiler on `PATH` for the one-time HTTPS build (see [Prerequisites](#prerequisites-windows)):

```powershell
cargo build --locked -p briven --features https
$env:STRIPE_TEST_KEY = [System.Net.NetworkCredential]::new('', (Read-Host 'Stripe test key' -AsSecureString)).Password
.\target\debug\briven.exe run contracts\stripe-test\payment-intent-amount.contract.json --allow-host api.stripe.com --allow-env STRIPE_TEST_KEY; $LASTEXITCODE
```

```bash
cargo build --locked -p briven --features https
read -r -s -p 'Stripe test key: ' STRIPE_TEST_KEY && export STRIPE_TEST_KEY
./target/debug/briven run contracts/stripe-test/payment-intent-amount.contract.json --allow-host api.stripe.com --allow-env STRIPE_TEST_KEY; echo $?
```

A remote run prints `remote host: api.stripe.com` as its first line. If the first step fails `status_is`, the key was probably rejected: Stripe's 401 is an ordinary response to Briven, which never prints status codes or error bodies.

### The GitHub REST API pack

`contracts/github-api/` holds four contracts for issues in a repository you own: create-then-retrieve integrity, adding the same label twice, the comment count of an issue against its comment list, and pagination completeness by page number. [contracts/github-api/README.md](contracts/github-api/README.md) describes them, the setup they need, every assumption they make about GitHub, and what each run leaves in the repository.

Two things differ from the Stripe pack:

- **It has never been run against GitHub.** The contracts and the mock were written from memory of GitHub's documentation, which could not be opened while they were written. The tests show that the contracts and the mock agree with each other.
- **GitHub's API has no test mode.** A real run uses a real token and creates real issues, comments and labels, which format v2 cannot remove. Use a fine-grained token that is restricted to one test repository, as the pack's README describes.

Against the local GitHub-shaped mock, in the default build. Start the mock in one terminal:

```powershell
briven-mock --mode github --port 8089
```

In another terminal (PowerShell; in bash use `export GITHUB_TOKEN=github_pat_mock_briven_local_only`). The token is a fake that only the mock accepts. It replaces a `GITHUB_TOKEN` that this shell session already has:

```powershell
$env:GITHUB_TOKEN = 'github_pat_mock_briven_local_only'
briven run contracts/github-api/issue-pagination.contract.json --base-url http://127.0.0.1:8089 --allow-env GITHUB_TOKEN; $LASTEXITCODE
```

Output from an actual run (the duration varies):

```text
user: passed
anchor: passed
label: passed
issue-a: passed
issue-b: passed
issue-c: passed
one-page: passed
paged: passed (3 pages)
run: passed in 11 ms
0
```

Restart the mock with `--mode github-page-gap` and the same command exits 1 with `paged: assertion_failed (2 pages)` and `json_items_unique "": item count differs from the expected count`: one issue is on no page. The other fault modes are `github-title-drift`, `github-label-duplicates` and `github-comment-count-drift`; each fails one contract of the pack and no other.

A run against GitHub itself needs the `https` build, `--allow-host api.github.com` and `--allow-env GITHUB_TOKEN`. Do the setup in the pack's README first.


## If something goes wrong

| Output | Meaning |
| --- | --- |
| `run: execution_error (connection failed)`, exit 3 | Nothing is listening at the origin. Start the mock first, or pass its origin with `--base-url`. On Windows this takes about 2 seconds because Windows retries a refused connection. |
| `run: invalid (contract file unreadable)`, exit 2 | The path does not name a readable local file. Run from the repository root. |
| `run: invalid (invalid contract)`, exit 2 | Run `briven validate <file>` to list the issues. |
| `run: invalid (forbidden origin)`, exit 2 | `--base-url` must be `http://127.0.0.1:<port>` or `http://[::1]:<port>`. Hostnames such as `localhost` are rejected. |
| `error: local mock server failed`, exit 3 | The mock could not bind, usually because port 8089 is in use. Start the mock with another port, for example `--port 8090`, and pass `--base-url http://127.0.0.1:8090` to `briven run`. |
| `run: invalid (remote host not confirmed)`, exit 2 | The contract's target is `remote`. Pass `--allow-host <host>` to reach the host it declares, or `--base-url` to use a local mock. |
| `run: invalid (secret environment variable not confirmed)`, exit 2 | The contract reads a key from an environment variable. `briven validate <file>` shows its name. Pass `--allow-env <NAME>`. |
| `run: invalid (secret environment variable not set)`, exit 2 | The confirmed variable is unset or empty in the shell that runs `briven`. |
| `run: invalid (remote transport unavailable)`, exit 2 | The binary was built without HTTPS. Rebuild with `--features https`, or use `--base-url` with a local mock. |
| `run: invalid (live credential refused)` or `(credential is not a test-mode key for this host)`, exit 2 | A key that is marked as live is never sent. For `api.stripe.com` the key must start with `sk_test_` or `rk_test_`. |
| `run: invalid (credential is a test-mode key for another host)`, exit 2 | The variable holds a Stripe test key, and the contract does not declare `api.stripe.com`. Briven sends a Stripe key only to Stripe's host or to a mock standing in for it. |
| `run: invalid (credential is not a token for this host)`, exit 2 | The contract declares `api.github.com`, and the variable does not hold a value that starts like a GitHub token (`github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_`). |
| `run: invalid (credential is a token for another host)`, exit 2 | The variable holds a GitHub token, alone or inside a longer value such as a URL, and the contract does not declare `api.github.com`. Briven sends a GitHub token only to GitHub's API host or to a mock standing in for it. |
| `run: invalid (loopback origin not confirmed)`, exit 2 | The contract sends a key and its target is `local-demo`. Pass `--base-url` with the loopback origin that should receive it. |
| `error: expected run <file> …` after repeating an option, exit 2 | Every option is given at most once. One run confirms one host and one variable. |
| `run: execution_error (request would carry the secret outside the Authorization header)`, exit 3 | A response held the key, and a later step would have placed that value in its path, query or body. The request was not sent. The API or mock echoes credentials, or the contract captures the wrong field. |
| The first step of a remote run fails `status_is`, exit 1 | Often a rejected key. The API's 401 or 403 is an ordinary response, and Briven never prints status codes or error bodies. Check the key and its permissions. |
| `run: execution_error (page limit exceeded)` or `(pagination cursor unavailable)`, exit 3 | A paginated list could not be read to its end. Raise `max_pages` (at most 20), or check the `paginate` pointers against a real response. The pages that were read were checked, and nothing on them failed. |
| `error: the history directory could not be created, is not a directory or cannot be written to; nothing was run`, exit 2 | The `--history` value names a file, a place that cannot be created, a folder in which no file can be created, or a network or device path. Nothing was sent. Pass a folder on a local drive that you may write to. |
| `error: the result could not be saved to the history directory`, exit 3 after a pass | The run finished and its result was printed, but the history file could not be written, for example because the folder was removed or the disk is full. A failed run keeps its own exit code. |
| `error: the history directory could not be read`, exit 2 | `briven history` was given a path that is not a readable local folder. It does not create one. |
| `history: … N file(s) skipped` | The folder holds `.json` files that a report does not use: cut short, edited, renamed or saved under another name than Briven gave them, a second result of a run already read, or something else. They are ignored; nothing in them is shown. |

## Workspace layout

| Path | Package | Kind | Depends on |
| --- | --- | --- | --- |
| `crates/contract` | `briven-contract` | library | `serde` (derive), `serde_json` |
| `crates/runner` | `briven-runner` | library | `briven-contract`, Tokio, Reqwest, Serde, serde_json, sha2, time, uuid |
| `crates/cli` | `briven` (binary `briven`) | binary | `briven-runner`, Tokio, serde_json; tests only: `briven-mock` |
| `crates/mock-api` | `briven-mock` (binary `briven-mock`) | library and binary | Axum, Tokio, Serde, serde_json |

All packages are version `0.1.0`, edition 2021, `publish = false`, and use workspace resolver 2. The toolchain is pinned in `rust-toolchain.toml` to `1.100.1-x86_64-pc-windows-gnu`, with `rustfmt` and `clippy`.

`briven-runner` and `briven` have one optional cargo feature, `https`, which is off by default. It enables Reqwest's rustls support for remote runs and adds 18 crates to a Windows build, including the C library `aws-lc-sys`. Without it nothing in the build can open a TLS connection. `contracts/stripe-test/` holds the Stripe test-mode contract pack and `contracts/github-api/` the GitHub REST API pack.

`site/` holds the site for briven.dev: seven static HTML pages, one stylesheet and four scripts of its own, with copies of three animation libraries and two fonts of other projects, and no build step. Nothing in this repository deploys it. [site/README.md](site/README.md) has the instructions and the list of statements to re-read before each deployment, and [site/DESIGN.md](site/DESIGN.md) is its design system ([ADR 0012](docs/decisions/0012-site-redesign.md)).

See Cargo.lock for resolved versions. [ADR 0004](docs/decisions/0004-local-runner.md) records M2 transport, evidence and dependency decisions. [ADR 0005](docs/decisions/0005-developer-preview.md) records the M3 changes, and [ADR 0006](docs/decisions/0006-demo-scenarios.md) the demo scenario pack. [ADR 0007](docs/decisions/0007-rename-to-plumb.md) and [ADR 0009](docs/decisions/0009-rename-to-briven.md) record the renames, and [ADR 0008](docs/decisions/0008-publication-preparation.md) the publication preparation. [ADR 0010](docs/decisions/0010-contract-v2-remote.md) records contract format v2 and opt-in remote HTTPS, and [ADR 0011](docs/decisions/0011-adoption.md) the v0.3 work: run history, the GitHub Action in `action/`, the release workflow, the GitHub REST API pack and the landing page in `site/`. [docs/licensing.md](docs/licensing.md) lists every dependency license, and [docs/differentiation.md](docs/differentiation.md) compares Briven with existing tools.

Decisions:

- [docs/decisions/0002-rust-foundation.md](docs/decisions/0002-rust-foundation.md): stack and M0 scope. This is the historical M0 record. Its "std only" statement is superseded for `briven-contract` by the locked serde dependencies.
- [docs/decisions/0003-contract-semantics.md](docs/decisions/0003-contract-semantics.md): M1 contract format, validation, pointer and equality semantics, and contract path locality.

## Prerequisites (Windows)

- Windows with PowerShell (Windows PowerShell 5.1 or PowerShell 7).
- [rustup](https://rustup.rs/) installed and on `PATH`.
- The pinned toolchain. Install it explicitly so builds do not depend on rustup auto-install behaviour:

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal --component rustfmt,clippy
```

- Install x86_64 MinGW-w64 GNU binutils with both `dlltool.exe` and `as.exe` on PATH. MSYS2 UCRT64 binutils 2.47 was tested. The pinned Rust distribution alone lacked the assembler on the verified machine. Check with `Get-Command dlltool.exe, as.exe`. If they are unpacked in a folder rather than installed, add that folder to `PATH` for the session, for example `$env:PATH += ';C:\path\to\ucrt64\bin'`.
- The first build needs the crates listed in `Cargo.lock`. Cargo downloads them from crates.io unless they are already in the local Cargo cache.
- Only for `--features https` (remote runs): a C compiler on `PATH`, because that build compiles `aws-lc-sys`. For this toolchain that means MinGW-w64 GCC, for example the MSYS2 package `mingw-w64-ucrt-x86_64-gcc`; check with `Get-Command gcc.exe`. On the verification machine this build was made with GCC 16.2.0 from MSYS2 UCRT64 (`C:\msys64\ucrt64\bin` on `PATH`), without CMake or NASM. Another version of `aws-lc-sys` or another target may ask for one of them; its error message says which. Without a C compiler the build stops with `failed to find tool "gcc.exe"`. The default build needs none of this.
- Git for Windows, for its `bash.exe`. The test suite runs the GitHub Action's script (`action/briven-check.sh`) with it. The tests find it through `git --exec-path`, or take the bash named in the environment variable `BRIVEN_TEST_BASH`. Without a bash, the tests in `crates/cli/tests/action.rs` fail with a message that says so; they are not skipped.
- Keep the checkout on a local drive letter such as `C:\`, not on a network share (`\\server\share`). Contract paths on a share are rejected by design, and a Windows CLI integration test fails with an explicit message if the repository is not on a drive letter.

Run every command below from the repository root. The root contains `Cargo.toml` and `rust-toolchain.toml`.

```powershell
rustc --version   # expected to report 1.100.1
cargo --version
```

## Build and check

```powershell
cargo build --workspace --locked
```

The gate checks from SPEC section 6:

```powershell
cargo fmt --all -- --check
cargo check --workspace --all-targets --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Each check exits with code 0 (`$LASTEXITCODE -eq 0`) when it succeeds.

The workspace tests use fake responses and dynamic loopback ports. No test runs a nested `cargo build`. The CLI end-to-end test (`crates/cli/tests/demo.rs`) runs the real `briven` binary, which Cargo locates through `CARGO_BIN_EXE_briven`, against the mock fixture served in-process on a fresh port. The mock's own test (`crates/mock-api/tests/demo.rs`) runs the real `briven-mock` binary. The demo scripts and the CI demo job run both binaries together, and `crates/cli/tests/scripts.rs` runs the platform's demo script with the binaries of the test run. That test needs `briven-mock` built next to `briven`, which `cargo test --workspace` does; `cargo test -p briven` in a clean checkout fails it with a message that says so. The connection-failure test holds a bound, non-listening socket for its whole duration, so the refused port can never be reused by another process mid-test.

Tests that need files on disk create them in the system temp directory, and only with exclusive creation. An existing file with the same name is never overwritten: the test picks another name. Tests delete only files they created. The action suite and the notices tests are the exception: each of their tests works in a folder of its own under Cargo's directory for test files (`CARGO_TARGET_TMPDIR`, inside the build folder), which it empties before it starts. A regression test in the runner and in the CLI integration tests checks that a pre-existing file survives unchanged.

The network and device path tests use no network:

- Runner unit tests pass synthetic host-named paths (for example `\\server\share\contract.json`) through an injected opener that panics if it is ever called. This proves rejection happens before any open.
- CLI integration tests use the real local example file with and without verbatim, device, NT-object and mixed-separator prefixes. Host-named shares appear only in synthetic runner tests.

The format v2 suites (`crates/contract/tests/v2.rs`, `crates/runner/tests/v2.rs`, `crates/cli/tests/v2.rs` and `crates/mock-api/tests/stripe.rs`) follow the same rules. They plant a fake key in the environment of every run and assert that it appears in no output: on passing runs, assertion failures, every rejection, every transport failure, and against a local server that echoes the key back. The key is searched for whole, in every eight-character piece, and in hex, decimal and base64 forms, and the search is itself tested against outputs that do hold it. Because a search cannot find what it does not expect, the CLI suite also checks the shape of every result: a JSON result may hold only the documented fields, with values that are fixed strings, names from the contract, a UUID, a timestamp, a hash or a count, and every text line must be one of the documented lines. The suites also assert that a rejected run sends nothing and reads no variable, that redirects are never followed, that an echoed key is not sent on in a later request, that a run leaves no file behind, and that the mock returns and prints no part of a key it was given. No test contacts a remote host. In a build with the `https` feature, the tests that would do so skip themselves, so the TLS handshake itself has no automated test.

The GitHub pack suites (`crates/cli/tests/github.rs` and `crates/mock-api/tests/github.rs`, with the token cases in `crates/runner/tests/v2.rs` and `crates/runner/src/secret.rs`) follow the same rules with a made-up token. The CLI suite runs every contract of the pack against every GitHub-shaped mode and compares the whole JSON result with the one that the contract and the fault predict. The text result is compared word for word for the eight runs that differ in kind: each contract against the healthy mode and against its own fault. A separate test writes out what each contract sends and asserts, step by step, so a contract that lost a check fails the suite, and another takes one made-up token of each of GitHub's six kinds through the contract reader, the runner and the mock. It also checks that a value shaped like a GitHub token is sent by no contract but one for `api.github.com`, alone or inside a longer value; that such a contract sends nothing else; what the first request of each contract carries on the wire; that a response which names the token as the login does not get it sent on in a path; and that the history files and reports of pack runs hold no token. None of these tests contacts GitHub.

The site has a suite of its own (`crates/cli/tests/site.rs`). It reads the files in `site/` and checks that every page has the same navigation and footer and loads only files of the site, under a content security policy that would refuse anything else; that the pages use only a fixed list of elements and attributes, with no image, frame, form, inline style or inline script; that every element is closed and every link and label finds its target; that each text color keeps a contrast of at least 4.5:1 on every surface, gradient and glow it stands on; that motion changes only `transform` and `opacity`, and that a visitor can pause what loops; that the vendored scripts and fonts are the bytes their authors published; and that every command, output line, contract line and number on the pages is one that this README, a pack's README or a file of the repository has. It runs the demo of the home page against the mock and the `briven` binary, and it writes the smallest contract of the contracts page to a scratch folder and runs the two commands beside it. It starts no browser, so it does not test how the pages look or move.

The run history suite (`crates/cli/tests/history.rs`, with unit tests in `crates/cli/src/history.rs`) runs the real binary with `--history` against in-process mocks. It checks that a pass followed by a regression is reported with the times of both runs, and the reverse; that a saved file is the JSON result byte for byte; that cut-off, edited, oversized, renamed, repeated and foreign files are skipped and that a canary written into them never appears in a report; that 16 runs started at once leave exactly 16 complete files and that nothing has a result's name while that result is being written; that a folder which takes no file stops the run before any request; and that a planted key is in no history file and no report after passing, failing, refused and transport-failure runs. As for results, the shape of every report is checked too: each JSON field and each text or Markdown line must be one the report is documented to produce.

The action suite (`crates/cli/tests/action.rs`) runs `action/briven-check.sh` with bash the way the composite action does: inputs in environment variables, a runner temp folder, a step summary file and an output file. With the real binary and in-process mocks it checks the exit code, the outputs and the summary for a pass and a regression; that a planted key reaches `briven run` through the named variable and appears in no log, summary, output or history file; that an input that cannot be used stops the step before anything runs; and that a file name with shell or Markdown syntax in it is neither run nor shown. With stand-ins for `briven`, `rustup`, `cargo` and the script's helper tools it checks each exit code's wording; that `briven run` is the only program given the key; the exact toolchain and build commands; that the build is started in the Briven source without the cargo configuration and the Rust and Cargo variables of the job; and that the output of each run stands between a `::stop-commands::` line and the line that ends it. It does not run GitHub Actions: how GitHub itself loads the action is checked only by `.github/workflows/action-demo.yml`, which has not run yet.

The notices tests (`crates/cli/tests/notices.rs`) run `scripts/third-party-notices.sh`, which writes the third-party notices of a release archive. Four of them give the script a stand-in for `cargo` and a made-up registry folder, and compare what it writes with the exact expected text: each crate once, with its declared license and the license files it ships, whatever the letter case of their names, and without Briven's own crates. They check that a crate whose sources are missing, a crate without a license file and a license identifier that is not on the script's list each stop the script with nothing written, and that the script takes a target name and nothing else. A fifth test runs the script with the real `cargo`, for the crates of the test run's own build. It is compiled only with `--features briven/https`: the script lists the crates of an HTTPS build and reads their sources from Cargo's cache, where they are only after such a build.

The CLI suite also verifies exit 3 when a closed output pipe prevents writing either a valid result or an invalid contract diagnostic. Local verification is separate from hosted CI. The local handoff is in `.invariant-agents/handoff-2026-12-16.md` on the audited checkout.

## Validating a contract

After `cargo build`, run the binary directly. That way `$LASTEXITCODE` holds the program's own exit code.

The valid example (`examples/invoice.contract.json`, identical to the SPEC section 3 example):

```powershell
.\target\debug\briven.exe validate .\examples\invoice.contract.json; $LASTEXITCODE
```

Expected output:

```text
valid: contract `invoice-roundtrip` with 2 step(s)
0
```

The summary goes to stdout and nothing is written to stderr.

The deliberately invalid fixture (`examples/fixtures/invalid.json`):

```powershell
.\target\debug\briven.exe validate .\examples\fixtures\invalid.json; $LASTEXITCODE
```

Expected output is on stderr (stdout is empty), followed by exit code 2:

```text
error: contract is invalid
  - field /target: target must be `local-demo`
  - field /steps/1/id: step id repeats an earlier step id
  - field /steps/0/method: method must be GET or POST
  - field /steps/0/path: path must be at most 1024 bytes, start with `/` and use only ASCII letters, digits, `-._~` and `/`, without empty interior or dot segments
  - field /steps/0/assertions/0/expected: expected status must be an integer from 100 to 599
  - field /steps/1/assertions/0/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes
  - field /steps/1/assertions/0/from/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes
  - field /steps/1/assertions/0/from/step: capture must refer to an earlier step
  - field /steps/2/assertions/0/from: field is not allowed for this operator
```

How error output is built:

- Every message is a fixed string.
- A location is either `contract`, `line N, column M` (from the JSON parser), or `field <pointer>` built only from schema field names and array indexes.
- Values, unknown field names and file paths from the input are never echoed.
- At most 32 issues are listed. If there are more, the list ends with `  - further issues were omitted`.
- Semantic checks report contract fields and step count first, then duplicate step IDs, then each step and its assertions in array order.
- Malformed JSON, wrong types (including an array where an object is required, or `null` for `pointer` or `from`), unknown, missing and duplicate fields stop parsing. Only that first issue is reported, by line and column. Semantic issues (target, slugs, limits, paths, pointers, captures and similar) are all collected together.

Other fixed outputs (stderr, exit 2):

| Situation | stderr |
| --- | --- |
| File missing, a directory, or unreadable | `error: the contract file could not be read; nothing was validated` |
| Path names a network, device or verbatim location (see below) | `error: the contract file could not be read; nothing was validated` |
| File larger than 65536 bytes | `error: contract is invalid` then `  - contract: contract exceeds the 65536-byte limit` |
| Zero or more than one path | ``error: `validate` expects exactly one contract file path; see `briven --help` `` |

Validation only reads the file. It reads at most 65537 bytes, so oversized files are rejected without being read in full, and it never modifies the file. The validate command never constructs an HTTP client.

### Network and device paths are rejected

Before any file is opened, the contract path is checked lexically, on its raw characters and without asking the operating system. It is rejected if:

- its first two characters are both separators, `\` or `/`, in any combination. This covers UNC shares (`\\server\share\...`), extended UNC (`\\?\UNC\...`), verbatim paths (`\\?\C:\...`), the device namespace (`\\.\...`, for example `\\.\pipe\...`), and their forward-slash and mixed forms such as `//server/share`, `//?/C:/...`, `\/server` or `/\.\...`;
- it starts with the NT object prefix `\??\` or `/??/`.

On Windows, the loader also rejects path components named `CON`, `CONIN$`, `CONOUT$`, `PRN`, `AUX`, `NUL`, `COM1` through `COM9` or `LPT1` through `LPT9`, including superscript digits ¹, ² and ³. Case, trailing spaces, extensions and stream suffixes do not make these names safe to open.

A rejected path produces the same fixed "could not be read" message and exit 2 as a missing file, and the path is never printed. Because no open is attempted, a rejected path never makes Windows contact a file server or open a device.

Ordinary local paths are passed to the operating system exactly as given, even if they are not valid Unicode. They are never converted, so they cannot be redirected to a similarly named file. Accepted forms include `contract.json`, `.\contract.json`, `contracts\contract.json`, `C:\contracts\contract.json`, `C:/contracts/contract.json` and `\contracts\contract.json` (rooted on the current drive).

```powershell
# Rejected before any open; exit 2, fixed message, no network access:
.\target\debug\briven.exe validate "\\?\$PWD\examples\invoice.contract.json"; $LASTEXITCODE   # 2
# Accepted: the same file through a plain path:
.\target\debug\briven.exe validate "$PWD\examples\invoice.contract.json"; $LASTEXITCODE        # 0
```

The check is lexical only. It cannot detect mapped drives, `subst` drives, symbolic links or junctions. Use a trusted local filesystem. The prefix rules apply on all platforms, so Unix paths starting with `//` or `/\` are also rejected.

## Run options

```text
briven run <contract.json> [--base-url <loopback-origin>] [--format text|json]
                           [--allow-host <host>] [--allow-env <NAME>]
                           [--history <dir>]
briven history <dir> [--format text|json|markdown]
```

Every option is given at most once; repeating one is a usage error. `--allow-host` and `--allow-env` apply to format v2 contracts. `--allow-host <host>` confirms the HTTPS host a `remote` contract declares; it is rejected for a `local-demo` or v1 contract and together with `--base-url`. For a `remote` contract, `--base-url` alone runs it against a local mock instead. `--allow-env <NAME>` confirms the environment variable a contract's `auth` reads; no other variable is ever read. A contract with `auth` runs only when the option names exactly its variable. For a contract without `auth`, a well-formed name changes nothing. See [Real APIs in test mode](#real-apis-in-test-mode-contract-format-v2).

`--history <dir>` also saves the result as a file in `<dir>`, which is created if it does not exist. The folder is checked before the contract is read, by creating and removing an empty file in it: if it cannot be used then, nothing is run (exit 2). If the result cannot be saved after the run, stderr says so, and a run that passed exits 3 instead of 0. `briven history <dir>` reports the saved runs and what changed between them; it sends nothing and writes nothing. See [Run history](#run-history-when-did-the-behavior-change) and [docs/history.md](docs/history.md).

The default origin is `http://127.0.0.1:8089`. Supply only `http://127.0.0.1:<port>` or `http://[::1]:<port>` with port 1–65535, without a trailing slash. Hostnames, proxy settings, credentials, redirects and retries are unsupported. A redirect is evaluated as the original response. The request limit is 5 seconds including streaming, the workflow limit is 30 seconds and each response is capped at 256 KiB. A response that arrives within the limits is always evaluated, so an assertion failure is reported as exit 1 even if the 30-second limit passes during evaluation. The mock binds 127.0.0.1 only. `--port 0` selects an available port and the mock prints the chosen origin. Modes are `healthy`, `regression` (invoice retrieval adds one minor unit) and `duplicate-replay` (a payment replay with the same idempotency key creates a new payment). A POST to `/invoices` replaces the single in-memory invoice. `/payments` remembers the most recent idempotency key. The Stripe-shaped modes `stripe`, `stripe-amount-drift`, `stripe-replay-duplicates`, `stripe-page-overlap`, `stripe-page-gap` and `stripe-invoice-total-drift` serve a separate set of routes for the Stripe pack. They require a bearer token that starts with `sk_test_` or `rk_test_`, never return or print the `Authorization` value, and keep at most 512 objects of each kind in memory. They do return fields that a request set, such as a description, as Stripe's documented responses do. They imitate documented response shapes; they are not Stripe.

| Exit | Meaning |
| --- | --- |
| 0 | Help, version, valid contract, passed run or history report |
| 1 | Assertion failure |
| 2 | Usage, invalid origin or invalid/unreadable input, a refused host, variable or credential, or a history folder that cannot be used or read |
| 3 | Execution error, cancellation during execution, server or output failure, or a passed run whose result could not be saved with `--history` |

Text is the default output. With `--format json`, a parsed run command emits a single JSON document on stdout, including for invalid input and execution errors. Parser usage errors go to stderr. [docs/result-format.md](docs/result-format.md) documents result v1 field by field, with the exit codes and the proposed stability promise. No response bodies, headers, actual values or expected values are included. IDs and pointers are visible, so never put sensitive information in them. The JSON document is ASCII: a pointer with other characters is written with `\uXXXX` escapes.

For invalid input, the text output names the category without echoing the input: `contract file unreadable`, `invalid contract`, `forbidden origin` or one of the format v2 reasons listed in [docs/result-format.md](docs/result-format.md), followed by a fixed hint.

Commands are case-sensitive. Unknown commands and options, including command names that are not valid Unicode, are rejected without being echoed.

## Contract format v1 (summary)

SPEC section 3 is authoritative. ADR 0003 explains the choices.

- The top level must have exactly `version` (the integer `1`), `id` (a slug), `target` (the literal `local-demo`) and `steps` (1 to 10). Unknown fields are rejected at every level.
- The contract, each step, each assertion and each `from` must be a JSON object. Positional arrays in their place are rejected.
- Slugs match `[a-z][a-z0-9_-]{0,63}`. Step ids must be unique.
- Each step has `id`, `method` (`GET` or `POST`, exact case), `path`, an optional `json` body, and `assertions` (1 to 20).
  - A `json` body is allowed only for `POST`, and an explicit `null` counts as a body.
- Paths start with `/` and use only ASCII letters, digits, `-`, `.`, `_`, `~` and `/`. They have no empty interior segments, no `.` or `..` segments, and are at most 1024 bytes. This rules out queries, fragments, origins and percent-encoding.
- Operators:
  - `status_is`: `expected`, an integer from 100 to 599.
  - `json_equals`: `pointer` and `expected`. `expected: null` is a valid literal.
  - `json_exists`: `pointer` only.
  - `json_equals_capture`: `pointer` and `from` (`step`, `pointer`).
  - A field that belongs to a different operator is rejected. `pointer` and `from` are never allowed to be `null`.
- Pointers follow RFC 6901: empty, or starting with `/`. `~` must be followed by `0` or `1`. At most 1024 bytes.
- `from.step` must name an earlier step. Self, forward, cyclic and unknown references are rejected.

### Equality and numeric semantics

JSON comparisons use `serde_json::Value` equality: structural and type-sensitive, with no coercion between strings, numbers or booleans.

- Objects compare without regard to key order. Arrays compare element by element, in order.
- A number written without a fraction or exponent is an integer. Any number with a fraction or exponent is a 64-bit float. Integers equal only integers, and floats equal only floats:
  - `1` does not equal `1.0`
  - `1.0` equals `1.00` and `1e0`
  - `1e2` equals `100.0`, but not `100`
- Exception: serde_json parses `-0` (no fraction or exponent) as a float negative zero, not an integer. Floats compare by IEEE value, so `-0` equals `0.0` and `-0.0`, but does not equal `0`.
- Integers outside the 64-bit range are parsed as floats and may lose precision. For example, 2^64 does not equal `18446744073709551615`.
- Monetary values in v1 are integers in minor units, such as `"amount_minor": 1000`. Decimal rounding is not part of v0.1.
- `json_exists` passes for a JSON `null` and fails for a missing value. `json_equals` with `expected: null` fails on a missing value.
- JSON assertions against an empty or non-JSON body fail with `response body is not valid JSON`. `status_is` does not need a JSON body.

Only successful steps supply captures. Status-only assertions work even when the body is not JSON.

## Contract format v2 (summary)

SPEC section 3A is authoritative. ADR 0010 explains the choices. Everything in the v1 summary above still applies; a v2 contract starts with `"version": 2`, and a v1 contract cannot use any of the following.

```json
{
  "version": 2,
  "id": "orders-roundtrip",
  "target": "remote",
  "allow_hosts": ["api.example.com"],
  "auth": {"scheme": "bearer", "token": {"env": "EXAMPLE_TEST_KEY"}},
  "allow_headers": ["Idempotency-Key"],
  "steps": [
    {
      "id": "create",
      "method": "POST",
      "path": "/v1/orders",
      "headers": [{"name": "Idempotency-Key", "value": "order-check-1"}],
      "form": [{"name": "amount", "value": "1000"}],
      "assertions": [{"op": "status_is", "expected": 200}, {"op": "json_exists", "pointer": "/id"}]
    },
    {
      "id": "retrieve",
      "method": "GET",
      "path": "/v1/orders/{id}",
      "path_params": [{"name": "id", "from": {"step": "create", "pointer": "/id"}}],
      "query": [{"name": "expand", "value": "items"}],
      "assertions": [
        {"op": "json_equals_capture", "pointer": "/amount", "from": {"step": "create", "pointer": "/amount"}}
      ]
    }
  ]
}
```

(The example is illustrative. `api.example.com` is not a real API.)

- **Target.** `local-demo`, or `remote` with exactly one host in `allow_hosts`: a lowercase DNS name with no scheme, port, path or IP address.
- **`auth`.** Only `{"scheme": "bearer", "token": {"env": "NAME"}}`, with `NAME` matching `[A-Z][A-Z0-9_]{0,63}`.
- **Headers.** A step's `headers` (at most 8 literal `{name, value}` pairs) may use only names listed in the contract's `allow_headers` (at most 8). These can never be set, listed or not: `Host`, `Content-Length`, `Content-Type`, `Connection`, `Keep-Alive`, `Proxy-Authenticate`, `Proxy-Authorization`, `Proxy-Connection`, `TE`, `Trailer`, `Transfer-Encoding`, `Upgrade`, `Authorization`, `Cookie`, `Set-Cookie`, `Expect`, `Accept-Encoding`, `Content-Encoding`, `X-HTTP-Method-Override`, `X-HTTP-Method` and `X-Method-Override`.
- **`query`** (at most 16) and **`form`** (at most 32, POST only, not together with `json`). Each entry is `{name, value}` or `{name, from: {step, pointer}}`.
- **Path placeholders.** A whole path segment may be `{name}`, filled by a `path_params` entry (at most 4).
- **`json_set`** (at most 8): `{pointer, from}` replaces an existing location in the `json` body with a captured value.
- **Captured values in requests** come from earlier steps that passed. In a path, query or form they must be a non-empty string or an integer of at most 1024 bytes. They are percent-encoded, and `.` or `..` is refused as a path segment. There is no string interpolation: a captured value always replaces one whole value.
- **`paginate`** (GET only): `cursor` is `{"pointer": "/next"}`, `{"last_item": {"items": "/data", "key": "/id"}}` or, for pages numbered from 1, `{"page_number": {"items": "/data"}}`, where `items` is the page's array and `""` means the whole body; `cursor_param` names the query parameter that carries the cursor or the page number; `has_more` optionally points to a boolean; `max_pages` is 1 to 20. Numbered pages are requested until one is empty, and that empty page counts as a page, so `max_pages` must be at least one more than the number of pages that hold items. A list that is not read to its end never passes: the pages that were read are still checked, a failure found on them is reported (exit 1), and otherwise the step is an execution error (exit 3). A paginated step cannot be a capture source, for a request or for an assertion.
- **`json_items_unique`**: `pointer` (an array), `key` (a pointer into each item), optional `from` (up to 9 different arrays from earlier steps) and at most one of `expected_count` and `count_from`. On a paginated step it checks all pages as one list. [docs/scenarios/pagination.md](docs/scenarios/pagination.md) has the details.
- **Request budget.** Each step counts as one request, or as `max_pages` if it paginates. A contract that could send more than 50 requests is invalid.
- **Literal credentials.** `sk_live_`, `sk_test_`, `rk_live_`, `rk_test_`, `whsec_` or `github_pat_` anywhere in the contract's text makes it invalid, except in the name of the `auth` variable. So does `ghp_`, `gho_`, `ghu_`, `ghs_` or `ghr_` followed by 20 or more letters or digits. So does a literal header, query, form or JSON body value that starts with `Bearer ` or `Basic `, which also refuses an ordinary phrase such as `Basic plan`.

## Troubleshooting

| Symptom | Recovery |
| --- | --- |
| `toolchain '1.100.1-x86_64-pc-windows-gnu' is not installed` | Run the `rustup toolchain install` command above. Do not edit `rust-toolchain.toml`. |
| Linker or `dlltool` errors | Confirm that the GNU toolchain installed completely (`rustup component list --toolchain 1.100.1-x86_64-pc-windows-gnu --installed`). Report the exact error rather than switching to MSVC without approval. |
| Cargo cannot download crates | Check network access to crates.io. Do not change dependency versions or delete `Cargo.lock` to work around it. |
| `--locked` fails because the lock file needs updating | Do not regenerate `Cargo.lock`. Compare the manifests with the lockfile and report the difference for review. |
| A contract you wrote reports `line 1, column 1: input is not well-formed UTF-8 JSON` | The file probably starts with a UTF-8 byte-order mark, or is UTF-16. Windows PowerShell 5.1 writes a BOM with `Set-Content -Encoding UTF8` and UTF-16 with `>`, and both are rejected. Re-save it without a BOM, for example `[System.IO.File]::WriteAllText("$PWD\my.contract.json", $text)`, or in PowerShell 7 use `Set-Content -Encoding utf8NoBOM`. |
| `the contract file could not be read` | Check that the path exists, is a file rather than a directory, and is readable. The path is deliberately not printed. |
| `could not be read` for a path that starts with `\\`, `//`, `\\?\` or `\??\` | This is intended. Copy the contract to a local drive and pass a plain path such as `C:\work\my.contract.json` or `.\my.contract.json`. If a tool produced a `\\?\` path, for example from path canonicalization, remove that prefix. Do not work around the guard. |
| Windows CLI test fails with `the repository must be on a local drive letter` | Move the checkout from a network share to a local drive such as `C:\` and run the checks again. |
| `cargo fmt --check` reports a diff | Run `cargo fmt --all`, review the diff, then check again. |
| Clippy warnings | Fix the code. Do not add `allow` attributes or drop `-D warnings`. |

## Limitations

- The lexical path checks rely on trusted local drives and links.
- A rejected network or device path reuses the generic "could not be read" message. This is less specific than a dedicated message, but the output stays fixed and the CLI is unchanged.
- Shape and syntax errors report only the first problem. Their classification depends on the start of serde_json's error messages, which is stable while `Cargo.lock` is unchanged.
- Duplicate keys nested inside an `expected` or `json` literal are not rejected; the last value wins.
- Dependency licenses are listed in [docs/licensing.md](docs/licensing.md) from Cargo metadata. A release archive would carry a third-party notices file that a script collects from the license files the crates ship. That is collection, not a legal review, and the review that document asks for is still open.
- No prebuilt binary exists. The release workflow is written and has never run; two of its steps were run by hand on Windows. Its archives would not be code-signed, and the Linux and macOS builds it would make have never been made. See [docs/releasing.md](docs/releasing.md).
- `contract_sha256` hashes exact bytes. `.gitattributes` keeps JSON files under `examples/` and every `*.contract.json` file LF on all platforms, so the examples hash identically on Windows and Linux (`crates/runner/tests/examples.rs` checks this). A contract stored under another name can still be converted by Git and hash differently.
- Linux is covered only by the CI demo job, which has not run yet. macOS is unverified.
- Remote runs have very little use behind them: one reported run of the Stripe pack against Stripe's test mode (four contracts, each exit 0, reported by the founder on 2026-12-18). No automated test makes a TLS connection, because no test contacts a remote host. The `https` build has been compiled and tested on the Windows verification machine only; Linux and macOS builds of it have not been made. Dependency licenses for that build were reviewed for Windows only ([docs/licensing.md](docs/licensing.md)).
- Format v2 is deliberately narrow: GET and POST only, so a contract cannot delete what it creates; bearer tokens only; one host and one secret per contract; no arithmetic, numeric comparison or pattern matching; no assertions on response headers; no per-run unique values; at most 10 steps and 50 requests.
- Live-key refusal recognizes marked keys such as `sk_live_…`. It cannot recognize a live key from a provider that does not mark them, or one written in a way the rule does not expect, such as `skLive…` or `prd_…`. For Stripe only the prefix is checked, not the rest of the key.
- The GitHub REST API pack has never been run against GitHub: it and its mock were written from memory of GitHub's documentation. GitHub has no test mode, so a real run needs a real token and leaves real issues, comments and labels in the test repository. Briven binds a GitHub token to `api.github.com` by its prefix and cannot check what the token may do. A token that is itself encoded is not recognized as one. Neither is a prefix inside a longer value that follows a letter or a digit and has fewer than 20 letters or digits behind it.
- The check that keeps an echoed key out of later requests recognizes the key as it is, percent-encoded and JSON-escaped. It does not recognize a key that an API returns in another form.
- A result says whether each check passed. A contract that compares a response value with a literal therefore learns whether they are equal, which lets a contract confirm a guess of a whole echoed value, never read a part of it.
- Responses are held in memory until a step is evaluated. The bounds are 256 KiB per response, 20 pages per step and 50 requests per run; the security review measured a peak near 500 MB in a debug build for a list built to be as expensive as possible.
- On Windows, environment variable names are not case-sensitive, so `--allow-env STRIPE_TEST_KEY` also reads a variable set as `stripe_test_key`.
- `contract_sha256` is reported for any readable file, whether or not it is a contract. Do not pass `briven` a file that holds a short secret.
- The remote resolver accepts only public addresses, so a host reachable only through NAT64 or a private network cannot be used as a remote target.
- `briven --version` still says `contract format v1`, and packages are still `0.1.0`. Whether format v2 makes this 0.2.0 is undecided.
- Run history is a folder of files on one machine. It is not tamper-evident: whoever can write to the folder can add, change or remove results. Briven never deletes history files, compares only consecutive judged runs (no trends, no flakiness detection), and orders runs by the clock of the machine that made them. A report reads only files with the names Briven gave them, and at most the 10,000 newest of those.
- The GitHub Action has not run on GitHub. Its script was tested with Git's bash on Windows, outside GitHub Actions. It builds Briven in every job, which takes a few minutes and is not cached, and it keeps history only for the length of one job unless you save the folder yourself. See [action/README.md](action/README.md#what-has-not-been-verified).

- Local file loading assumes ordinary files on a trusted machine. Execution deadlines apply to the workflow after file loading. Hosted CI has not been verified.

## License

Copyright 2026 David Rudoy.

Briven is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

That does not cover the files of other projects that the site in `site/` serves. [site/vendor/README.md](site/vendor/README.md) names three animation libraries: Lenis is under the MIT license, and GSAP with its ScrollTrigger plugin is under GSAP's own "no charge" license, which is not an open source license. [site/fonts/README.md](site/fonts/README.md) names two fonts under the SIL Open Font License 1.1. Each file's license text is next to it.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions. See [CONTRIBUTING.md](CONTRIBUTING.md), and report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).
