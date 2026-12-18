# License texts for the Windows GNU runtime

Briven's Windows binaries are built for `x86_64-pc-windows-gnu`. That build links parts of the MinGW-w64 runtime into each program, and can link parts of winpthreads and of GCC's runtime library (`libgcc`). These are not Rust crates, so `scripts/third-party-notices.sh` does not see them. The release workflow copies the three files in this folder into the Windows archive.

| File | What it covers | Copied from |
| --- | --- | --- |
| `COPYING.MinGW-w64-runtime.txt` | The notices that the MinGW-w64 project asks to be included with a program that is statically linked against its runtime. | MSYS2 package `mingw-w64-ucrt-x86_64-crt` 14.0.0.r777.g38da246f8-2 |
| `COPYING.winpthreads.txt` | The winpthreads library. | MSYS2 package `mingw-w64-ucrt-x86_64-winpthreads` 14.0.0.r777.g38da246f8-2 |
| `COPYING.GCC-RUNTIME-EXCEPTION.txt` | The GCC Runtime Library Exception 3.1, under which `libgcc` may be linked into programs that are distributed under other terms. | MSYS2 package `mingw-w64-ucrt-x86_64-gcc` 16.2.0-7 |

The files are unchanged copies, taken on 2026-12-18 from the compiler installation that was used to check the `https` build on Windows. They are the texts of those projects and are not covered by Briven's own license.

A GitHub runner has its own copy of MinGW-w64 and GCC, in a version this project does not choose. The license terms of these components have been stable across versions, but nobody has compared the runner's copies with these files. That comparison, and the review that [`docs/licensing.md`](../../docs/licensing.md) asks for, are part of checking a draft release: see [`docs/releasing.md`](../../docs/releasing.md).
