> This draft was made by `.github/workflows/release.yml`. Replace this text with the release notes before publishing. `docs/releasing.md` explains each check.

Before publishing:

- [ ] Four archives and four `.sha256` files are attached: Linux (`x86_64-unknown-linux-gnu`), macOS (`aarch64-apple-darwin` and `x86_64-apple-darwin`) and Windows (`x86_64-pc-windows-gnu`). A missing pair means that platform's job failed; its log says why.
- [ ] Each archive was downloaded, its checksum compared, and `briven --version` run from it on that platform.
- [ ] `THIRD-PARTY-NOTICES.txt` in each archive was read, with the review that `docs/licensing.md` asks for before binaries are distributed.
- [ ] The README's install section names this version.
