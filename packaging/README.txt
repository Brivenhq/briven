Briven: prebuilt binaries
=========================

This archive holds two programs:

  briven        the contract runner, built with HTTPS support
  briven-mock   a local mock API, for the demos and for trying contracts

Run `briven --help` to see the commands. The documentation, the example
contracts and the contract packs are in the repository:

  https://github.com/brivenhq/briven

This is a developer preview. The contract format and the command line can
still change between releases.

Check the archive you downloaded
--------------------------------

The release page has a `.sha256` file next to each archive. Compare it with
the archive before you unpack it. The README in the repository shows the
commands for Windows, Linux and macOS.

The programs are not code-signed. Windows and macOS may warn about a program
from an unidentified developer when it was downloaded with a browser.

Licenses
--------

  LICENSE-MIT, LICENSE-APACHE
      Briven itself, under MIT OR Apache-2.0 at your option.

  THIRD-PARTY-NOTICES.txt
      The Rust crates that are built into the two programs: name, version,
      declared license and the license files each crate ships.

  RUST-STANDARD-LIBRARY-NOTICES.html
      The copyright notices of the Rust standard library, as the Rust
      toolchain that built the programs ships them.

  COPYING.MinGW-w64-runtime.txt, COPYING.winpthreads.txt,
  COPYING.GCC-RUNTIME-EXCEPTION.txt (Windows archive only)
      The Windows programs are built with the GNU toolchain. Parts of the
      MinGW-w64 runtime, and possibly of winpthreads and of GCC's runtime
      library, are linked into them. GCC's runtime library is covered by the
      GNU General Public License version 3 with the GCC Runtime Library
      Exception in that file, which permits distributing programs built with
      it under other terms. The text of the GPL is at
      https://www.gnu.org/licenses/gpl-3.0.txt
