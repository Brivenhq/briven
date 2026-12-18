# Project license and dependency licenses

Status: the founder chose the project license `MIT OR Apache-2.0` on 2026-12-16 ([below](#project-license)). The dependency inventory was extended on 2026-12-17 for the optional `https` feature (ADR 0010). **It is incomplete for that feature**: 32 crates that the feature put into `Cargo.lock` could not be read, and only the Windows build of it was examined. See [The `https` feature](#the-https-feature). On 2026-12-18 a script was added that collects the notices for a release archive ([Release archives](#release-archives)); it does not complete the inventory or the review. This is an engineering inventory, not legal advice. Get qualified legal review, with guardian support where applicable, before any open-source publication.

## Method

- `cargo metadata --offline --locked --format-version 1` on the committed `Cargo.lock`, run once for the whole graph and once each with `--filter-platform` for `x86_64-pc-windows-gnu`, `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`. This decides the "Platforms" column for the default build. `cargo metadata` does not apply feature resolution, so it can list an optional crate that is not compiled: `cargo tree` shows that `time-macros` is not compiled in the default Windows build. The table keeps the `cargo metadata` result, which errs toward listing more.
- For the `https` feature: `cargo tree --workspace --features briven/https --target x86_64-pc-windows-gnu --offline --locked`, with all edge kinds and with `-e normal`, compared with the same command without the feature. This was possible for Windows only. For Linux and macOS, Cargo needs crates that are not in the local cache and stops (`failed to download` for `openssl-probe` and `core-foundation`), and no network was used to fetch them.
- The license column is the SPDX expression that each crate declares in its own `Cargo.toml`. The license texts were not read line by line. A scan of the local Cargo cache found a license file in every crate that is present there except `r-efi`, which is not compiled for any of the three platforms. One cached crate ships a notices file: `cfg_aliases` (`NOTICES.md`), which is in the lockfile but not compiled in any Windows build.
- No tool was installed (for example `cargo-deny` or `cargo-about`), and no network was used for the inventory. No security advisory database was checked.
- npm: `package.json` and `package-lock.json` declare no dependencies. The Node tooling in `agents/` uses only Node built-ins.

## Summary

The lockfile has 175 external crates: 8 direct and 167 transitive. They fall into three groups.

1. **The default build: 110 crates, unchanged.** These are the crates that were in the lockfile before 2026-12-17, at the same versions. 99 are compiled on at least one of the three desktop platforms (97 on each), and 11 on none. Every declared license is permissive, none is copyleft in a way that applies, and no crate has an unknown or missing license expression.
2. **The `https` feature on Windows: 18 more crates**, all read. 12 are linked into the binary and 6 are used only while building. All declared licenses are permissive. See [The `https` feature](#the-https-feature).
3. **In the lockfile but not compiled in any Windows build: 47 more crates.** Enabling Reqwest's `rustls` feature put them into `Cargo.lock` for other platforms and for optional features that Briven does not enable. 15 were read and are permissive. **32 could not be read**, because they are not in the local Cargo cache. Some of them are compiled in a Linux or macOS `https` build.

Declared licenses of the 99 crates compiled in a default build:

| Declared expression | Crates |
| --- | ---: |
| `MIT OR Apache-2.0` / `Apache-2.0 OR MIT` | 56 |
| `MIT` | 21 |
| `Unicode-3.0` | 18 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` (`unicode-ident`) | 1 |
| `MIT AND BSD-3-Clause` (`matchit`) | 1 |
| `Apache-2.0` (`sync_wrapper`) | 1 |
| `Unlicense OR MIT` (`memchr`) | 1 |

The 11 crates of the first group that are compiled on none of the three platforms declare `MIT OR Apache-2.0` (9), `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` (`wasi`) and `MIT OR Apache-2.0 OR LGPL-2.1-or-later` (`r-efi`).

Points worth attention:

- **Unicode-3.0** (18 crates from the ICU4X project such as `icu_normalizer` and `zerovec`, plus `unicode-ident`). The ICU4X crates come from `reqwest` → `url` → `idna`. `unicode-ident` is used by `proc-macro2` while compiling macros and is not linked into the binaries. Unicode-3.0 is a permissive license. It requires its copyright and permission notice to accompany copies of the data or software.
- **`matchit`** (Axum's router, used only by the mock) is `MIT AND BSD-3-Clause`. Both notices must be reproduced, and BSD-3-Clause adds a non-endorsement clause.
- **`sync_wrapper`** is Apache-2.0 only. A binary distribution must include the Apache-2.0 text. The crate ships no NOTICE file, so there is no NOTICE content to propagate.
- **`r-efi`** offers LGPL-2.1-or-later only as one alternative. It is in the lockfile for UEFI targets and is not compiled for Windows, Linux or macOS.
- Eleven crates in the lockfile (`bumpalo`, `js-sys`, `r-efi`, `rustversion`, `wasi`, five `wasm-bindgen*` crates and `web-sys`) are compiled for none of the three desktop platforms. They are listed for completeness because they are in `Cargo.lock`.

## The `https` feature

`briven-runner` and `briven` have an optional cargo feature, `https`, that enables Reqwest's `rustls` feature (ADR 0010). It is off by default, so the default build compiles none of the crates in this section. The founder approved Reqwest's rustls support on 2026-12-17. No other dependency was added.

**Listed from metadata, not from a build.** What follows comes from `cargo tree` and from the crates' manifests. When it was written, on 2026-12-17, the verification machine had no C compiler and the feature had never been compiled there. It was compiled there on 2026-12-18 (ADR 0011); the list was not derived again from that build.

Crates a Windows `https` build adds (18):

| Crate | Version | Declared license | Use |
| --- | --- | --- | --- |
| `aws-lc-rs` | 1.20.0 | `ISC AND (Apache-2.0 OR ISC)` | linked |
| `aws-lc-sys` | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | linked (C library) |
| `hyper-rustls` | 0.27.11 | `Apache-2.0 OR ISC OR MIT` | linked |
| `once_cell` | 1.21.4 | `MIT OR Apache-2.0` | linked |
| `rustls` | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | linked |
| `rustls-pki-types` | 1.16.0 | `MIT OR Apache-2.0` | linked |
| `rustls-platform-verifier` | 0.7.1 | `MIT OR Apache-2.0` | linked |
| `rustls-webpki` | 0.103.17 | `ISC` | linked |
| `subtle` | 2.6.1 | `BSD-3-Clause` | linked |
| `tokio-rustls` | 0.26.6 | `MIT OR Apache-2.0` | linked |
| `untrusted` | 0.9.0 | `ISC` | linked |
| `zeroize` | 1.9.2 | `Apache-2.0 OR MIT` | linked |
| `cc` | 1.14.0 | `MIT OR Apache-2.0` | build time only |
| `cmake` | 0.1.58 | `MIT OR Apache-2.0` | build time only |
| `dunce` | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | build time only |
| `find-msvc-tools` | 0.1.18 | `MIT OR Apache-2.0` | build time only |
| `jobserver` | 0.1.36 | `MIT OR Apache-2.0` | build time only |
| `shlex` | 2.0.1 | `MIT OR Apache-2.0` | build time only |

Points worth attention:

- **`aws-lc-sys` is C code.** It builds and statically links AWS-LC, a cryptography library written in C and assembly. This is the first non-Rust library in a Briven binary, and it is why the build needs a C compiler. Its license expression is a conjunction: a binary that contains it must reproduce the ISC, Apache-2.0, MIT and BSD-3-Clause notices that its `LICENSE` file lists. That file was not read line by line.
- **ISC** (`rustls-webpki`, `untrusted`, and part of `aws-lc-rs`) and **BSD-3-Clause** (`subtle`) are permissive. Both require the copyright notice to be reproduced, and BSD-3-Clause adds a non-endorsement clause.
- **Certificates come from the operating system.** `rustls-platform-verifier` verifies server certificates with the platform's own verifier and trust store. On Windows it uses the already-listed `windows-sys`.
- **32 crates were not read.** They are in the lockfile for this feature on other platforms, and they are not in the local Cargo cache: `android_system_properties`, `core-foundation`, `core-foundation-sys`, `jni`, `jni-macros`, `jni-sys`, `jni-sys-macros`, `openssl-probe`, `pkg-config`, `rustc_version`, `rustls-native-certs`, `rustls-platform-verifier-android`, `schannel`, `security-framework`, `security-framework-sys`, `semver`, `simd_cesu8`, `simdutf8`, `syn` 2.0.119, `web-time`, `webpki-root-certs`, eight `windows_*` 0.52.6 crates, `windows-link` 0.100.0, `windows-sys` 0.52.0 and `windows-targets` 0.52.6. The certificate verifier's manifest shows that a Linux build compiles `rustls-native-certs`, and a macOS build `core-foundation`, `core-foundation-sys`, `security-framework` and `security-framework-sys`; Cargo's errors show that the Linux build also needs `openssl-probe`. The complete lists for those platforms were not determined. Read these licenses, with network access, before building or distributing an `https` binary for Linux or macOS.
- **15 crates were read but are not compiled on Windows**: `cfg_aliases` (`MIT`), `chacha20`, `getrandom` 0.2.17, `quinn`, `quinn-proto`, `quinn-udp`, `rand`, `rand_core`, `rand_pcg`, `thiserror`, `thiserror-impl` (all `MIT OR Apache-2.0`), `rustc-hash` (`Apache-2.0 OR MIT`), `lru-slab` (`MIT OR Apache-2.0 OR Zlib`), `tinyvec` (`Zlib OR Apache-2.0 OR MIT`) and `ring` (`Apache-2.0 AND ISC`). Most belong to Reqwest's HTTP/3 support, which Briven does not enable. Whether a Linux or macOS `https` build compiles any of them was not determined.
- **No advisory check.** A TLS stack is security-sensitive, and no advisory database was consulted for these versions.

## Components outside Cargo metadata

- **Rust standard library**, linked into every binary: `MIT OR Apache-2.0`.
- **Windows GNU target runtime.** Binaries built with `x86_64-pc-windows-gnu` statically link parts of the MinGW-w64 runtime and `libgcc`. These ship with the Rust toolchain's `rust-mingw` component. `libgcc` is GPL-3.0 with the GCC Runtime Library Exception, which permits distribution of compiled programs under any license. The MinGW-w64 runtime is under a mix of permissive licenses (ZPL-2.1, MIT-style and public domain). Before distributing Windows binaries, confirm exactly what is linked and include the required notices.
- **Build tools only.** `target/m2-tools` holds MSYS2 UCRT64 packages used to build on this machine: binutils (GPL-3.0-or-later and others), gettext runtime, libiconv (LGPL-2.1-or-later), zlib and zstd. They run the assembler and linker. They are not linked into Briven binaries and are not part of the repository (`target/` is ignored), so they create no obligation for Briven's source or binaries. Do not redistribute them with Briven.

## What distribution would require

Publishing source under a permissive license creates no obligations from these dependencies. Distributing **binaries** (a release archive or installer) requires a third-party notices file with the license texts and copyright notices of every compiled crate: MIT, Apache-2.0, BSD-3-Clause and Unicode-3.0 texts. A binary built with the `https` feature also needs the ISC text and the notices of AWS-LC (`aws-lc-sys`), and for Linux or macOS the 32 unread crates must be reviewed first. It also needs the MinGW and libgcc notices for Windows GNU builds. Since 2026-12-18 the release workflow collects these files itself, without a new tool: see [Release archives](#release-archives).

## Release archives

Added on 2026-12-18 (ADR 0011). No archive has been built by the release workflow, and none has been published.

The release workflow (`.github/workflows/release.yml`, described in [releasing.md](releasing.md)) puts the notices into each archive when it packages the binaries:

| File in the archive | Where it comes from |
| --- | --- |
| `LICENSE-MIT`, `LICENSE-APACHE` | Briven's own license, from the repository root. |
| `THIRD-PARTY-NOTICES.txt` | Written by `scripts/third-party-notices.sh` for the archive's target. |
| `RUST-STANDARD-LIBRARY-NOTICES.html` | The file `share/doc/rust/COPYRIGHT-library.html` of the Rust toolchain that built the binaries. |
| `COPYING.MinGW-w64-runtime.txt`, `COPYING.winpthreads.txt`, `COPYING.GCC-RUNTIME-EXCEPTION.txt` (Windows only) | `packaging/windows-gnu-runtime/`. Unchanged copies of the files that the MSYS2 packages of the MinGW-w64 runtime, winpthreads and GCC install; that folder's README names the package versions. |

What the script does:

- It asks `cargo tree`, with the locked dependencies, for the normal and build dependencies of `briven` with the `https` feature and of `briven-mock`, for one target. Test dependencies are not part of a binary and are left out. Build dependencies are listed although most are not linked in, because that errs toward saying more.
- For each crate it writes the name and version, the license expression the crate declares, the address of its source, and every license file the crate ships: files in the crate's folder whose names begin with `LICENSE`, `LICENCE`, `COPYING`, `COPYRIGHT`, `NOTICE`, `UNLICENSE` or `PATENTS` in any letter case, and everything in a `LICENSES`, `licenses` or `license` folder.
- It fails, and the release build with it, when a crate's sources are not in Cargo's cache, when a crate ships no such file, and when a crate declares an identifier that is not one of `MIT`, `Apache-2.0`, `ISC`, `BSD-3-Clause`, `Unicode-3.0`, `Unlicense`, `MIT-0`, `CC0-1.0` and `Zlib`. Every identifier in an expression must be on the list, also one that is only an alternative. To add an identifier, read that license, record it in this document, and then add it to the list in the script.

What was checked, and what was not:

- **Windows: run.** For `x86_64-pc-windows-gnu` the script lists 114 crates. Their declared expressions are `MIT OR Apache-2.0` or `Apache-2.0 OR MIT` (63), `MIT` (21), `Unicode-3.0` (18), `ISC` (2), `Apache-2.0 OR ISC OR MIT` (2), and one each of `Apache-2.0`, `BSD-3-Clause`, `MIT AND BSD-3-Clause`, `Unlicense OR MIT`, `(MIT OR Apache-2.0) AND Unicode-3.0`, `CC0-1.0 OR MIT-0 OR Apache-2.0`, `ISC AND (Apache-2.0 OR ISC)` and the expression of `aws-lc-sys` given [above](#the-https-feature). A search of the top folder of each of those 114 crates found no file with a name that suggests a license, a notice or a list of authors and that the script does not take.
- **Linux and macOS: not run.** Cargo needs crates that are not in the local cache. A build for those platforms compiles some of the 32 crates that were never read. The script's list of identifiers stops an unexpected license; it does not replace reading the ones that pass.
- **The texts were not read.** The script copies files. Nobody checked that each crate's files match its declared license, or that they cover code a crate brings along. `aws-lc-sys` contains the C library AWS-LC; the script includes that crate's license files as shipped.
- **The Windows GNU runtime.** Which parts of the MinGW-w64 runtime, winpthreads and `libgcc` a build links was not determined, so the texts of all three are included. A GitHub runner has its own MinGW-w64 and GCC, in versions this project does not choose; their license files were not compared with the copies in `packaging/windows-gnu-runtime/`. The GPL text itself is not in the archive: the runtime library exception is what permits distributing a program linked with `libgcc` under other terms, and that reading was not reviewed by a lawyer.
- **`crates/cli/tests/notices.rs`** checks the script's rules with a stand-in for `cargo` and a made-up registry folder: the exact text it writes for a crate, and that it stops over missing sources, a missing license file and an identifier that is not on the list. One more test runs the script with the real `cargo` for the host target and checks the form of its output; it runs only in a build with the `https` feature.

This is collection, not review. Before the first release is published: finish the review this document asks for, read `THIRD-PARTY-NOTICES.txt` in each archive of the draft, and read the licenses of the crates that only the Linux and macOS builds compile.

## Project license

**Decision (founder, 2026-12-16): `MIT OR Apache-2.0`**, at the user's option, for the whole repository: the Rust crates, documentation and scripts. Copyright 2026 David Rudoy.

- [`LICENSE-MIT`](../LICENSE-MIT) is the standard MIT text with that copyright line.
- [`LICENSE-APACHE`](../LICENSE-APACHE) is the standard Apache License 2.0 text. It is byte-identical to the copy shipped by 28 crates in the local Cargo cache, except that the appendix's boilerplate line `Copyright [yyyy] [name of copyright owner]` is filled in with the same copyright.
- Every crate's `Cargo.toml` declares `license = "MIT OR Apache-2.0"`. The crates stay `publish = false`.
- Contributions are accepted under the same terms (the inbound clause in the README's License section and in [CONTRIBUTING.md](../CONTRIBUTING.md)).

Reasons recorded when it was recommended:

1. **Ecosystem fit.** This is the Rust project's own license and the most common choice among the dependencies (65 of 110). Users and companies already accept it, so adoption needs no legal review beyond what they have done for their existing Rust dependencies.
2. **Patent grant without losing compatibility.** Apache-2.0 gives users an explicit patent license and patent-retaliation protection. MIT as an alternative keeps compatibility with GPL-2.0-only projects, which Apache-2.0 alone lacks.
3. **It fits the product thesis.** SPEC section 9 bets on contracts and a format reused across organizations. A permissive license on the runner and contract format lowers the cost of adopting and embedding the format. The value is meant to come from shared evidence and hosted operation, not from restricting the local runner.
4. **It keeps options open.** A future hosted service (SPEC section 8) can remain proprietary and separate. Permissive licensing of the local preview does not force the hosted code's license.

Alternatives considered:

- **Apache-2.0 only.** Equally strong on patents. It is slightly less compatible (GPL-2.0-only), and some contributors and companies prefer MIT. It would have suited a preference for a single, explicit license with patent terms.
- **MIT only.** Simplest, but it has no explicit patent grant.
- **AGPL-3.0 or another copyleft license.** It would deter a competitor from hosting a fork without sharing changes, but it discourages the reuse and embedding the network thesis depends on. Many companies forbid AGPL dependencies.
- **Source-available licenses** (BSL, Elastic License 2.0, FSL). They protect a future hosted business more strongly, but they are not open source. They could weaken trust in a neutral, shared compatibility-evidence format.

Separate decisions that a license does not settle:

- **Trademark and names.** The name "Briven" (formerly Plumb, and before that Invariant) has not been trademark-cleared (SPEC section 1). The founder owns briven.dev, registered the `brivenhq` GitHub organization and checked that the crates.io name `briven` is free; the packages stay `publish = false`. No license grants trademark rights. Clear the trademark before any branding.
- **Contributions.** Decide between a Developer Certificate of Origin and a contributor license agreement before accepting outside contributions.
- **The contract format specification.** Consider a documentation license such as CC-BY-4.0 for the format text, so third parties can implement it.

## Full inventory

"Platforms" shows where the crate is compiled: Windows (`x86_64-pc-windows-gnu`), Linux (`x86_64-unknown-linux-gnu`) and macOS (`aarch64-apple-darwin`). For crates that only the `https` feature brings in, it says so, and whether the crate is used only at build time; "not on Windows" marks a crate that is in the lockfile for that feature but that no Windows build compiles. "Direct" names the workspace packages that depend on the crate directly. `(dev)` marks a test-only dependency. The `briven` package also has a test-only dependency on the workspace's own `briven-mock`, which is not listed because it is not external.

| Crate | Version | Declared license | Relationship | Platforms |
| --- | --- | --- | --- | --- |
| `android_system_properties` | 0.1.7 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `atomic-waker` | 1.1.2 | `Apache-2.0 OR MIT` | transitive | all three |
| `aws-lc-rs` | 1.20.0 | `ISC AND (Apache-2.0 OR ISC)` | transitive | `https` builds only (Windows checked) |
| `aws-lc-sys` | 0.48.0 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | transitive | `https` builds only (Windows checked) |
| `axum` | 0.8.9 | `MIT` | direct: `briven-mock` | all three |
| `axum-core` | 0.5.6 | `MIT` | transitive | all three |
| `base64` | 0.23.1 | `MIT OR Apache-2.0` | transitive | all three |
| `bitflags` | 2.13.2 | `MIT OR Apache-2.0` | transitive | all three |
| `block-buffer` | 0.12.2 | `MIT OR Apache-2.0` | transitive | all three |
| `bumpalo` | 3.20.4 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `bytes` | 1.12.2 | `MIT` | transitive | all three |
| `cc` | 1.14.0 | `MIT OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `cfg_aliases` | 0.2.2 | `MIT` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `cfg-if` | 1.0.5 | `MIT OR Apache-2.0` | transitive | all three |
| `chacha20` | 0.10.2 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `cmake` | 0.1.58 | `MIT OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `core-foundation` | 0.10.1 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `core-foundation-sys` | 0.8.7 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `cpufeatures` | 0.3.2 | `MIT OR Apache-2.0` | transitive | all three |
| `crypto-common` | 0.2.2 | `MIT OR Apache-2.0` | transitive | all three |
| `deranged` | 0.5.9 | `MIT OR Apache-2.0` | transitive | all three |
| `digest` | 0.11.3 | `MIT OR Apache-2.0` | transitive | all three |
| `displaydoc` | 0.2.7 | `MIT OR Apache-2.0` | transitive | all three |
| `dunce` | 1.0.5 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `errno` | 0.3.15 | `MIT OR Apache-2.0` | transitive | Linux and macOS only |
| `find-msvc-tools` | 0.1.18 | `MIT OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `form_urlencoded` | 1.2.3 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-channel` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-core` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-task` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-util` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `getrandom` | 0.2.17 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `getrandom` | 0.4.4 | `MIT OR Apache-2.0` | transitive | all three |
| `http` | 1.6.0 | `MIT OR Apache-2.0` | transitive | all three |
| `http-body` | 1.1.0 | `MIT` | transitive | all three |
| `http-body-util` | 0.1.5 | `MIT` | transitive | all three |
| `httparse` | 1.10.1 | `MIT OR Apache-2.0` | transitive | all three |
| `httpdate` | 1.0.4 | `MIT OR Apache-2.0` | transitive | all three |
| `hybrid-array` | 0.4.16 | `MIT OR Apache-2.0` | transitive | all three |
| `hyper` | 1.13.1 | `MIT` | transitive | all three |
| `hyper-rustls` | 0.27.11 | `Apache-2.0 OR ISC OR MIT` | transitive | `https` builds only (Windows checked) |
| `hyper-util` | 0.1.22 | `MIT` | transitive | all three |
| `icu_collections` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_locale_core` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_normalizer` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_normalizer_data` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_properties` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_properties_data` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `icu_provider` | 2.4.0 | `Unicode-3.0` | transitive | all three |
| `idna` | 1.1.0 | `MIT OR Apache-2.0` | transitive | all three |
| `idna_adapter` | 1.2.2 | `Apache-2.0 OR MIT` | transitive | all three |
| `ipnet` | 2.12.3 | `MIT OR Apache-2.0` | transitive | all three |
| `itoa` | 1.0.19 | `MIT OR Apache-2.0` | transitive | all three |
| `jni` | 0.22.5 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `jni-macros` | 0.22.5 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `jni-sys` | 0.4.1 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `jni-sys-macros` | 0.4.1 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `jobserver` | 0.1.36 | `MIT OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `js-sys` | 0.3.107 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `libc` | 0.2.191 | `MIT OR Apache-2.0` | transitive | all three |
| `litemap` | 0.8.3 | `Unicode-3.0` | transitive | all three |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | transitive | all three |
| `lru-slab` | 0.1.3 | `MIT OR Apache-2.0 OR Zlib` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `matchit` | 0.8.4 | `MIT AND BSD-3-Clause` | transitive | all three |
| `memchr` | 2.8.4 | `Unlicense OR MIT` | transitive | all three |
| `mime` | 0.3.18 | `MIT OR Apache-2.0` | transitive | all three |
| `mio` | 1.2.6 | `MIT` | transitive | all three |
| `num-conv` | 0.2.2 | `MIT OR Apache-2.0` | transitive | all three |
| `once_cell` | 1.21.4 | `MIT OR Apache-2.0` | transitive | `https` builds only (Windows checked) |
| `openssl-probe` | 0.2.2 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `percent-encoding` | 2.3.2 | `MIT OR Apache-2.0` | transitive | all three |
| `pin-project-lite` | 0.2.19 | `Apache-2.0 OR MIT` | transitive | all three |
| `pkg-config` | 0.3.34 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `potential_utf` | 0.1.6 | `Unicode-3.0` | transitive | all three |
| `powerfmt` | 0.2.1 | `MIT OR Apache-2.0` | transitive | all three |
| `proc-macro2` | 1.0.107 | `MIT OR Apache-2.0` | transitive | all three |
| `quinn` | 0.11.12 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `quinn-proto` | 0.11.19 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `quinn-udp` | 0.5.16 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `quote` | 1.0.47 | `MIT OR Apache-2.0` | transitive | all three |
| `r-efi` | 7.2.0 | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | transitive | none (WebAssembly or UEFI targets only) |
| `rand` | 0.10.5 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rand_core` | 0.10.1 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rand_pcg` | 0.10.3 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `reqwest` | 0.13.5 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `ring` | 0.17.14 | `Apache-2.0 AND ISC` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rustc_version` | 0.4.1 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rustc-hash` | 2.1.5 | `Apache-2.0 OR MIT` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rustls` | 0.23.49 | `Apache-2.0 OR ISC OR MIT` | transitive | `https` builds only (Windows checked) |
| `rustls-native-certs` | 0.8.5 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rustls-pki-types` | 1.16.0 | `MIT OR Apache-2.0` | transitive | `https` builds only (Windows checked) |
| `rustls-platform-verifier` | 0.7.1 | `MIT OR Apache-2.0` | transitive | `https` builds only (Windows checked) |
| `rustls-platform-verifier-android` | 0.2.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `rustls-webpki` | 0.103.17 | `ISC` | transitive | `https` builds only (Windows checked) |
| `rustversion` | 1.0.23 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `schannel` | 0.1.31 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `security-framework` | 3.7.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `security-framework-sys` | 2.17.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `semver` | 1.0.28 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | direct: `briven-contract`, `briven-mock`, `briven-runner` | all three |
| `serde_core` | 1.0.230 | `MIT OR Apache-2.0` | transitive | all three |
| `serde_derive` | 1.0.230 | `MIT OR Apache-2.0` | transitive | all three |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | direct: `briven-contract`, `briven-mock`, `briven-runner`, `briven` | all three |
| `serde_path_to_error` | 0.1.20 | `MIT OR Apache-2.0` | transitive | all three |
| `sha2` | 0.11.3 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `shlex` | 2.0.1 | `MIT OR Apache-2.0` | transitive | `https` builds only, at build time (Windows checked) |
| `signal-hook-registry` | 1.4.9 | `MIT OR Apache-2.0` | transitive | Linux and macOS only |
| `simd_cesu8` | 1.2.1 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `simdutf8` | 0.1.5 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `slab` | 0.4.12 | `MIT` | transitive | all three |
| `smallvec` | 1.16.6 | `MIT OR Apache-2.0` | transitive | all three |
| `socket2` | 0.6.7 | `MIT OR Apache-2.0` | transitive | all three |
| `stable_deref_trait` | 1.2.1 | `MIT OR Apache-2.0` | transitive | all three |
| `subtle` | 2.6.1 | `BSD-3-Clause` | transitive | `https` builds only (Windows checked) |
| `syn` | 2.0.119 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `syn` | 3.0.10 | `MIT OR Apache-2.0` | transitive | all three |
| `sync_wrapper` | 1.0.3 | `Apache-2.0` | transitive | all three |
| `synstructure` | 0.14.0 | `MIT` | transitive | all three |
| `thiserror` | 2.0.21 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `thiserror-impl` | 2.0.21 | `MIT OR Apache-2.0` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `time` | 0.3.55 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `time-core` | 0.1.9 | `MIT OR Apache-2.0` | transitive | all three |
| `time-macros` | 0.2.32 | `MIT OR Apache-2.0` | transitive | all three |
| `tinystr` | 0.8.5 | `Unicode-3.0` | transitive | all three |
| `tinyvec` | 1.13.3 | `Zlib OR Apache-2.0 OR MIT` | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `tokio` | 1.54.2 | `MIT` | direct: `briven-mock`, `briven-runner`, `briven-runner` (dev), `briven` | all three |
| `tokio-macros` | 2.7.2 | `MIT` | transitive | all three |
| `tokio-rustls` | 0.26.6 | `MIT OR Apache-2.0` | transitive | `https` builds only (Windows checked) |
| `tower` | 0.5.3 | `MIT` | transitive | all three |
| `tower-http` | 0.6.11 | `MIT` | transitive | all three |
| `tower-layer` | 0.3.3 | `MIT` | transitive | all three |
| `tower-service` | 0.3.3 | `MIT` | transitive | all three |
| `tracing` | 0.1.45 | `MIT` | transitive | all three |
| `tracing-core` | 0.1.37 | `MIT` | transitive | all three |
| `try-lock` | 0.2.5 | `MIT` | transitive | all three |
| `typenum` | 1.20.1 | `MIT OR Apache-2.0` | transitive | all three |
| `unicode-ident` | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | transitive | all three |
| `untrusted` | 0.9.0 | `ISC` | transitive | `https` builds only (Windows checked) |
| `url` | 2.5.9 | `MIT OR Apache-2.0` | transitive | all three |
| `utf_types` | 1.0.0 | `Apache-2.0 OR MIT` | transitive | all three |
| `utf8_iter` | 1.1.0 | `Apache-2.0 OR MIT` | transitive | all three |
| `uuid` | 1.29.3 | `Apache-2.0 OR MIT` | direct: `briven-runner` | all three |
| `want` | 0.3.2 | `MIT` | transitive | all three |
| `wasi` | 0.11.1+wasi-snapshot-preview1 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | transitive | none (WebAssembly or UEFI targets only) |
| `wasm-bindgen` | 0.2.130 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `wasm-bindgen-futures` | 0.4.80 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `wasm-bindgen-macro` | 0.2.130 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `wasm-bindgen-macro-support` | 0.2.130 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `wasm-bindgen-shared` | 0.2.130 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `web-sys` | 0.3.107 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `web-time` | 1.1.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `webpki-root-certs` | 1.0.12 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_aarch64_gnullvm` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_aarch64_msvc` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_i686_gnu` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_i686_gnullvm` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_i686_msvc` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_x86_64_gnu` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_x86_64_gnullvm` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows_x86_64_msvc` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows-link` | 0.100.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows-link` | 0.2.1 | `MIT OR Apache-2.0` | transitive | Windows only |
| `windows-sys` | 0.52.0 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `windows-sys` | 0.61.2 | `MIT OR Apache-2.0` | transitive | Windows only |
| `windows-targets` | 0.52.6 | not read (crate not in the local Cargo cache) | transitive | not on Windows; Linux and macOS `https` builds not determined |
| `writeable` | 0.6.4 | `Unicode-3.0` | transitive | all three |
| `yoke` | 0.8.4 | `Unicode-3.0` | transitive | all three |
| `yoke-derive` | 0.8.4 | `Unicode-3.0` | transitive | all three |
| `zerofrom` | 0.1.8 | `Unicode-3.0` | transitive | all three |
| `zerofrom-derive` | 0.1.8 | `Unicode-3.0` | transitive | all three |
| `zeroize` | 1.9.2 | `Apache-2.0 OR MIT` | transitive | `https` builds only (Windows checked) |
| `zerotrie` | 0.2.5 | `Unicode-3.0` | transitive | all three |
| `zerovec` | 0.11.9 | `Unicode-3.0` | transitive | all three |
| `zerovec-derive` | 0.11.7 | `Unicode-3.0` | transitive | all three |
| `zmij` | 1.0.23 | `MIT` | transitive | all three |
