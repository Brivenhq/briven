# Releasing prebuilt binaries

**Status: written on 2026-12-18 and never run.** There is no tag and no release. `.github/workflows/release.yml` has not been executed anywhere, and no YAML parser was available to check its syntax. Two of its steps were run by hand on the Windows verification machine: the tag check and the packaging step. Everything else in it is unverified. See [What nobody has checked](#what-nobody-has-checked) before the first tag.

Added in v0.3 ([ADR 0011](decisions/0011-adoption.md)).

## What the workflow does

Pushing a tag of the form `v<major>.<minor>.<patch>` starts `.github/workflows/release.yml`. Nothing else starts it.

1. **`draft` job** (Ubuntu). It stops unless the tag is exactly the `version` that all four crates declare and the tagged commit is on `main`. It stops if a release for the tag already exists, so a second run can never change a published release. Then it creates a **draft** release with the text of `packaging/RELEASE-NOTES-TEMPLATE.md`.
2. **`build` jobs**, one per platform. Each installs the pinned Rust release, runs the whole test suite with the `https` feature, builds `briven` and `briven-mock` in release mode with `--locked` and the `https` feature, and packages them. Before uploading, it runs the packaged `briven` against the packaged mock: the healthy mode must exit 0 and the regression mode must exit 1. Then it attaches the archive and its checksum file to the draft, after checking that the release is still a draft.

| Runner | Target | Archive |
| --- | --- | --- |
| `windows-2025` | `x86_64-pc-windows-gnu` | `briven-<version>-x86_64-pc-windows-gnu.zip` |
| `ubuntu-24.04` | `x86_64-unknown-linux-gnu` | `briven-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| `macos-15` | `aarch64-apple-darwin` | `briven-<version>-aarch64-apple-darwin.tar.gz` |
| `macos-15-intel` | `x86_64-apple-darwin` | `briven-<version>-x86_64-apple-darwin.tar.gz` |

The Windows archive is a zip written by Windows' own `tar` (`System32\tar.exe`). The others are gzip-compressed tar files.

Each archive has a `<archive>.sha256` file next to it, in the form `sha256sum -c` and `shasum -a 256 -c` read: the hex digest, two spaces, the file name.

The workflow publishes nothing. A person reads the draft and publishes it by hand, or deletes it.

### What is in an archive

One folder, `briven-<version>-<target>`, with:

| File | What it is |
| --- | --- |
| `briven`, `briven-mock` (`.exe` on Windows) | The two programs. `briven` is built with HTTPS support. |
| `README.txt` | What the programs are, where the documentation is, and that the files are not code-signed. |
| `LICENSE-MIT`, `LICENSE-APACHE` | Briven's own license. |
| `THIRD-PARTY-NOTICES.txt` | Name, version, declared license and license files of every crate compiled into the binaries for that target. `scripts/third-party-notices.sh` writes it during the build. |
| `RUST-STANDARD-LIBRARY-NOTICES.html` | The notices file that the Rust distribution ships for its standard library. |
| `COPYING.*.txt` (Windows only) | License texts of the MinGW-w64 runtime, winpthreads and the GCC runtime library exception, from `packaging/windows-gnu-runtime/`. Parts of these are linked into a `windows-gnu` binary. |

`scripts/third-party-notices.sh` stops the build if a crate's sources are not where Cargo unpacks them, if a crate ships no license file, or if a crate declares a license identifier that is not on the script's list of permissive licenses. So a dependency with a new kind of license cannot enter a release unnoticed; it does not replace reading the notices. `crates/cli/tests/notices.rs` runs the script in the test step of every build job, and [licensing.md](licensing.md#release-archives) says what the script collects and what was checked.

## Before the first release

These are decisions and checks for the founder. None of them was made by the engineering sessions.

1. **Choose the version.** All four crates declare `0.1.0`, and the tag must be that version, so a tag `v0.1.0` would work as the code stands. The README says it is undecided whether contract format v2 makes the next version `0.2.0`; "v0.3" is the name of a body of work, not a crate version. To change the version, edit `version` in the four `crates/*/Cargo.toml` files, run `cargo check --workspace` once without `--locked` so that `Cargo.lock` follows, and update the places that pin `0.1.0`: tests in `crates/cli/src/main.rs`, `crates/cli/src/history.rs`, `crates/cli/tests/run.rs`, `crates/cli/tests/v2.rs`, `crates/mock-api/src/main.rs` and `crates/runner/src/lib.rs`, and the examples in `README.md` and `docs/result-format.md`. Then run every gate.
2. **Finish the licensing review** in [licensing.md](licensing.md). A release archive distributes the compiled dependencies, which the source repository does not. 32 crates that the `https` feature brings in for Linux and macOS were never read, because they are not in the local Cargo cache. The notices script will fail a build over a missing license file or an unknown license identifier, but nobody has read those crates' terms. Read the `THIRD-PARTY-NOTICES.txt` of each archive in the draft before publishing.
3. **Read the workflow once**, and check the commit hash of `actions/checkout` in it against the action's repository. It is the hash CI already uses; it could not be checked from a machine without network access.
4. **Private repository cost.** macOS runners are billed at a multiple of Linux minutes on private repositories. Each release runs two macOS jobs that build and test.

## How to release

1. Merge everything to `main` and wait for CI.
2. Tag the commit and push the tag:

   ```text
   git tag v<version> <commit on main>
   git push origin v<version>
   ```

3. Watch the `Release` workflow. If the `draft` job fails, nothing was created. If a build job fails, the draft exists with fewer files; delete the draft (and the tag, if the commit must change) and start again.
4. Check the draft before publishing:
   - It has eight files: four archives and four `.sha256` files.
   - Download each archive with its checksum file, check the checksum, unpack it, and run `briven --version` and `briven --help` on a machine of that platform. The help text must say `Remote HTTPS in this build: available`.
   - Read `THIRD-PARTY-NOTICES.txt` in each archive.
   - Replace the checklist in the release notes with real notes.
5. Publish the draft by hand. To withdraw it instead, delete the draft and the tag.

After the first release, remove "available after the first release" from the install section of the README and replace `X.Y.Z` in its examples.

## What nobody has checked

- **The workflow has never run.** Its YAML was not parsed. The tag filter, the job outputs, the matrix and the `gh` commands are written from knowledge of GitHub Actions, not from a run.
- **Runner labels.** `ubuntu-24.04` and `windows-2025` are the labels CI already uses. `macos-15` (Apple silicon) and `macos-15-intel` are assumed to exist and to have those architectures; the first step of each job fails if the runner's host is not the expected target.
- **A C compiler on each runner.** The `https` build compiles C code. The workflow prints `gcc --version` on Windows and `cc --version` elsewhere and fails if there is none; whether `gcc` on `windows-2025` is a MinGW-w64 build that works with the `windows-gnu` toolchain is assumed. The same build was made on the verification machine with GCC 16.2.0 from MSYS2. The Windows job also needs `objdump` and Windows' own `tar.exe`; the packaging step fails if either is missing.
- **Linux and macOS builds.** Briven has never been built with the `https` feature on Linux or macOS, and never at all on macOS. The test suite has never run on Linux or macOS: CI tests on Windows and runs only the demo on Linux. One test is compiled only on Unix and has therefore never run at all. The tests of the action run its script with the system's bash, which on macOS is version 3.2; the script is written for that version and has never run with it. A first release run may therefore fail in the test step, before anything is built.
- **The notices script on Linux and macOS.** It ran for the Windows target only (114 crates). For other targets Cargo needs crates that are not in the local cache.
- **`COPYRIGHT-library.html`.** The package step copies it from the toolchain's `share/doc/rust/` folder. It is there in the Windows toolchain; its place in the Linux and macOS toolchains is assumed.
- **`gh release view` on a draft.** The workflow looks a draft release up by its tag. That this works for a draft, with the job's token, is assumed.
- **The Linux binary needs glibc.** It is linked on Ubuntu 24.04 and will need a C library at least as new as that system's. There is no static (musl) build.
- **What was run by hand**, on the Windows verification machine on 2026-12-18. Each step's text was taken from the workflow file and started the way a runner starts it (`bash --noprofile --norc -eo pipefail`, with Git's bash).
  - The tag check, in a scratch clone of this repository. `v0.1.0` on the tip of `main` was accepted. A tag with another version, tags that are not `v<major>.<minor>.<patch>`, and `v0.1.0` on a commit that is not on `main` were refused.
  - The packaging step, with release binaries built there with the `https` feature and with `RUNNER_TEMP` written with backslashes, as on a Windows runner. It wrote the archive and its checksum file. The checksum verified with `sha256sum -c`, with `shasum -a 256 -c` and with PowerShell's `Get-FileHash`. `Expand-Archive` unpacked the archive, the unpacked programs ran, and the names inside the zip use `/`. The programs import only DLLs that Windows 10 and later ship (`KERNEL32`, `ntdll`, `WS2_32`, `USERENV`, `crypt32`, `bcryptprimitives` and the `api-ms-win-*` sets). That is the C runtime the verification machine's compiler links; a runner's compiler may link another one.
  - Every `run:` block passes `bash -n`.

  The steps that install the toolchain, open the draft and attach the files were not run.

## What the release does not do

- **No code signing and no notarization.** Windows SmartScreen and macOS Gatekeeper will warn or refuse on first start. The checksum shows that a download is the file that was built; it does not show who built it.
- **No build provenance attestation and no SBOM.** Each would need another action or service.
- **No publication to crates.io.** `publish = false` stays on every crate.
- **No package manager** (Homebrew, winget, apt) and no installer.
- **No ARM builds for Linux or Windows.**
- **No reproducible-build claim.** Two builds of the same tag were never compared.
