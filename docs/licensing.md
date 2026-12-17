# Project license and dependency licenses

Status: the founder chose the project license `MIT OR Apache-2.0` on 2026-12-16 ([below](#project-license)). The dependency inventory is unchanged. This is an engineering inventory, not legal advice. Get qualified legal review, with guardian support where applicable, before any open-source publication.

## Method

- `cargo metadata --offline --locked --format-version 1` on the committed `Cargo.lock`, run once for the whole graph and once each with `--filter-platform` for `x86_64-pc-windows-gnu`, `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`.
- The license column is the SPDX expression that each crate declares in its own `Cargo.toml`. The license texts were not read line by line. A scan of the local Cargo cache found a license file in every crate except `r-efi`, which is not compiled for any of the three platforms. No crate ships a `NOTICE` file.
- No tool was installed (for example `cargo-deny` or `cargo-about`), and no network was used. No security advisory database was checked.
- npm: `package.json` and `package-lock.json` declare no dependencies. The Node tooling in `agents/` uses only Node built-ins.

## Summary

The lockfile has 110 external crates: 8 direct and 102 transitive. Every declared license is permissive. None is copyleft in a way that applies, and no crate has an unknown or missing license expression.

| Declared expression | Crates |
| --- | ---: |
| `MIT OR Apache-2.0` / `Apache-2.0 OR MIT` | 65 |
| `MIT` | 21 |
| `Unicode-3.0` | 18 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` (`unicode-ident`) | 1 |
| `MIT AND BSD-3-Clause` (`matchit`) | 1 |
| `Apache-2.0` (`sync_wrapper`) | 1 |
| `Unlicense OR MIT` (`memchr`) | 1 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` (`wasi`, not compiled here) | 1 |
| `MIT OR Apache-2.0 OR LGPL-2.1-or-later` (`r-efi`, not compiled here) | 1 |

Points worth attention:

- **Unicode-3.0** (18 crates from the ICU4X project such as `icu_normalizer` and `zerovec`, plus `unicode-ident`). The ICU4X crates come from `reqwest` → `url` → `idna`. `unicode-ident` is used by `proc-macro2` while compiling macros and is not linked into the binaries. Unicode-3.0 is a permissive license. It requires its copyright and permission notice to accompany copies of the data or software.
- **`matchit`** (Axum's router, used only by the mock) is `MIT AND BSD-3-Clause`. Both notices must be reproduced, and BSD-3-Clause adds a non-endorsement clause.
- **`sync_wrapper`** is Apache-2.0 only. A binary distribution must include the Apache-2.0 text. The crate ships no NOTICE file, so there is no NOTICE content to propagate.
- **`r-efi`** offers LGPL-2.1-or-later only as one alternative. It is in the lockfile for UEFI targets and is not compiled for Windows, Linux or macOS.
- Eleven crates in the lockfile (`bumpalo`, `js-sys`, `r-efi`, `rustversion`, `wasi`, five `wasm-bindgen*` crates and `web-sys`) are compiled for none of the three desktop platforms. They are listed for completeness because they are in `Cargo.lock`.

## Components outside Cargo metadata

- **Rust standard library**, linked into every binary: `MIT OR Apache-2.0`.
- **Windows GNU target runtime.** Binaries built with `x86_64-pc-windows-gnu` statically link parts of the MinGW-w64 runtime and `libgcc`. These ship with the Rust toolchain's `rust-mingw` component. `libgcc` is GPL-3.0 with the GCC Runtime Library Exception, which permits distribution of compiled programs under any license. The MinGW-w64 runtime is under a mix of permissive licenses (ZPL-2.1, MIT-style and public domain). Before distributing Windows binaries, confirm exactly what is linked and include the required notices.
- **Build tools only.** `target/m2-tools` holds MSYS2 UCRT64 packages used to build on this machine: binutils (GPL-3.0-or-later and others), gettext runtime, libiconv (LGPL-2.1-or-later), zlib and zstd. They run the assembler and linker. They are not linked into Briven binaries and are not part of the repository (`target/` is ignored), so they create no obligation for Briven's source or binaries. Do not redistribute them with Briven.

## What distribution would require

Publishing source under a permissive license creates no obligations from these dependencies. Distributing **binaries** (a release archive or installer) requires a third-party notices file with the license texts and copyright notices of every compiled crate: MIT, Apache-2.0, BSD-3-Clause and Unicode-3.0 texts. It also needs the MinGW and libgcc notices for Windows GNU builds. A generator such as `cargo-about` could produce that file. Installing it is a new tool and would need approval.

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

- **Trademark and names.** The name "Briven" (formerly Plumb, and before that Invariant) has not been trademark-cleared (SPEC section 1). The website is briven.dev. The founder reported the crates.io name `briven` as available; that was not checked from this repository, and the packages stay `publish = false`. No license grants trademark rights. Clear the name, including registry conflicts, before any branding.
- **Contributions.** Decide between a Developer Certificate of Origin and a contributor license agreement before accepting outside contributions.
- **The contract format specification.** Consider a documentation license such as CC-BY-4.0 for the format text, so third parties can implement it.

## Full inventory

"Platforms" shows where the crate is compiled: Windows (`x86_64-pc-windows-gnu`), Linux (`x86_64-unknown-linux-gnu`) and macOS (`aarch64-apple-darwin`). "Direct" names the workspace packages that depend on the crate directly. `(dev)` marks a test-only dependency. The `briven` package also has a test-only dependency on the workspace's own `briven-mock`, which is not listed because it is not external.

| Crate | Version | Declared license | Relationship | Platforms |
| --- | --- | --- | --- | --- |
| `atomic-waker` | 1.1.2 | `Apache-2.0 OR MIT` | transitive | all three |
| `axum` | 0.8.9 | `MIT` | direct: `briven-mock` | all three |
| `axum-core` | 0.5.6 | `MIT` | transitive | all three |
| `base64` | 0.23.1 | `MIT OR Apache-2.0` | transitive | all three |
| `bitflags` | 2.13.2 | `MIT OR Apache-2.0` | transitive | all three |
| `block-buffer` | 0.12.2 | `MIT OR Apache-2.0` | transitive | all three |
| `bumpalo` | 3.20.4 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `bytes` | 1.12.2 | `MIT` | transitive | all three |
| `cfg-if` | 1.0.5 | `MIT OR Apache-2.0` | transitive | all three |
| `cpufeatures` | 0.3.2 | `MIT OR Apache-2.0` | transitive | all three |
| `crypto-common` | 0.2.2 | `MIT OR Apache-2.0` | transitive | all three |
| `deranged` | 0.5.9 | `MIT OR Apache-2.0` | transitive | all three |
| `digest` | 0.11.3 | `MIT OR Apache-2.0` | transitive | all three |
| `displaydoc` | 0.2.7 | `MIT OR Apache-2.0` | transitive | all three |
| `errno` | 0.3.15 | `MIT OR Apache-2.0` | transitive | Linux, macOS only |
| `form_urlencoded` | 1.2.3 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-channel` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-core` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-task` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `futures-util` | 0.3.34 | `MIT OR Apache-2.0` | transitive | all three |
| `getrandom` | 0.4.4 | `MIT OR Apache-2.0` | transitive | all three |
| `http` | 1.6.0 | `MIT OR Apache-2.0` | transitive | all three |
| `http-body` | 1.1.0 | `MIT` | transitive | all three |
| `http-body-util` | 0.1.5 | `MIT` | transitive | all three |
| `httparse` | 1.10.1 | `MIT OR Apache-2.0` | transitive | all three |
| `httpdate` | 1.0.4 | `MIT OR Apache-2.0` | transitive | all three |
| `hybrid-array` | 0.4.16 | `MIT OR Apache-2.0` | transitive | all three |
| `hyper` | 1.13.1 | `MIT` | transitive | all three |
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
| `js-sys` | 0.3.107 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `libc` | 0.2.191 | `MIT OR Apache-2.0` | transitive | all three |
| `litemap` | 0.8.3 | `Unicode-3.0` | transitive | all three |
| `log` | 0.4.35 | `MIT OR Apache-2.0` | transitive | all three |
| `matchit` | 0.8.4 | `MIT AND BSD-3-Clause` | transitive | all three |
| `memchr` | 2.8.4 | `Unlicense OR MIT` | transitive | all three |
| `mime` | 0.3.18 | `MIT OR Apache-2.0` | transitive | all three |
| `mio` | 1.2.6 | `MIT` | transitive | all three |
| `num-conv` | 0.2.2 | `MIT OR Apache-2.0` | transitive | all three |
| `percent-encoding` | 2.3.2 | `MIT OR Apache-2.0` | transitive | all three |
| `pin-project-lite` | 0.2.19 | `Apache-2.0 OR MIT` | transitive | all three |
| `potential_utf` | 0.1.6 | `Unicode-3.0` | transitive | all three |
| `powerfmt` | 0.2.1 | `MIT OR Apache-2.0` | transitive | all three |
| `proc-macro2` | 1.0.107 | `MIT OR Apache-2.0` | transitive | all three |
| `quote` | 1.0.47 | `MIT OR Apache-2.0` | transitive | all three |
| `r-efi` | 7.2.0 | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | transitive | none (WebAssembly or UEFI targets only) |
| `reqwest` | 0.13.5 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `rustversion` | 1.0.23 | `MIT OR Apache-2.0` | transitive | none (WebAssembly or UEFI targets only) |
| `serde` | 1.0.230 | `MIT OR Apache-2.0` | direct: `briven-contract`, `briven-mock`, `briven-runner` | all three |
| `serde_core` | 1.0.230 | `MIT OR Apache-2.0` | transitive | all three |
| `serde_derive` | 1.0.230 | `MIT OR Apache-2.0` | transitive | all three |
| `serde_json` | 1.0.157 | `MIT OR Apache-2.0` | direct: `briven`, `briven-contract`, `briven-mock`, `briven-runner` | all three |
| `serde_path_to_error` | 0.1.20 | `MIT OR Apache-2.0` | transitive | all three |
| `sha2` | 0.11.3 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `signal-hook-registry` | 1.4.9 | `MIT OR Apache-2.0` | transitive | Linux, macOS only |
| `slab` | 0.4.12 | `MIT` | transitive | all three |
| `smallvec` | 1.16.6 | `MIT OR Apache-2.0` | transitive | all three |
| `socket2` | 0.6.7 | `MIT OR Apache-2.0` | transitive | all three |
| `stable_deref_trait` | 1.2.1 | `MIT OR Apache-2.0` | transitive | all three |
| `syn` | 3.0.10 | `MIT OR Apache-2.0` | transitive | all three |
| `sync_wrapper` | 1.0.3 | `Apache-2.0` | transitive | all three |
| `synstructure` | 0.14.0 | `MIT` | transitive | all three |
| `time` | 0.3.55 | `MIT OR Apache-2.0` | direct: `briven-runner` | all three |
| `time-core` | 0.1.9 | `MIT OR Apache-2.0` | transitive | all three |
| `time-macros` | 0.2.32 | `MIT OR Apache-2.0` | transitive | all three |
| `tinystr` | 0.8.5 | `Unicode-3.0` | transitive | all three |
| `tokio` | 1.54.2 | `MIT` | direct: `briven`, `briven-mock`, `briven-runner`, `briven-runner` (dev) | all three |
| `tokio-macros` | 2.7.2 | `MIT` | transitive | all three |
| `tower` | 0.5.3 | `MIT` | transitive | all three |
| `tower-http` | 0.6.11 | `MIT` | transitive | all three |
| `tower-layer` | 0.3.3 | `MIT` | transitive | all three |
| `tower-service` | 0.3.3 | `MIT` | transitive | all three |
| `tracing` | 0.1.45 | `MIT` | transitive | all three |
| `tracing-core` | 0.1.37 | `MIT` | transitive | all three |
| `try-lock` | 0.2.5 | `MIT` | transitive | all three |
| `typenum` | 1.20.1 | `MIT OR Apache-2.0` | transitive | all three |
| `unicode-ident` | 1.0.27 | `(MIT OR Apache-2.0) AND Unicode-3.0` | transitive | all three |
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
| `windows-link` | 0.2.1 | `MIT OR Apache-2.0` | transitive | Windows only |
| `windows-sys` | 0.61.2 | `MIT OR Apache-2.0` | transitive | Windows only |
| `writeable` | 0.6.4 | `Unicode-3.0` | transitive | all three |
| `yoke` | 0.8.4 | `Unicode-3.0` | transitive | all three |
| `yoke-derive` | 0.8.4 | `Unicode-3.0` | transitive | all three |
| `zerofrom` | 0.1.8 | `Unicode-3.0` | transitive | all three |
| `zerofrom-derive` | 0.1.8 | `Unicode-3.0` | transitive | all three |
| `zerotrie` | 0.2.5 | `Unicode-3.0` | transitive | all three |
| `zerovec` | 0.11.9 | `Unicode-3.0` | transitive | all three |
| `zerovec-derive` | 0.11.7 | `Unicode-3.0` | transitive | all three |
| `zmij` | 1.0.23 | `MIT` | transitive | all three |
