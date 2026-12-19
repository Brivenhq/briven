# Fonts of the site

Two typefaces, each as one variable WOFF2 file that holds only the characters
the pages use. Both are under the SIL Open Font License 1.1. Neither license
file declares a Reserved Font Name, so a subset may keep the family's name.

| File | Family | Made from | Bytes | SHA-256 |
| --- | --- | --- | --- | --- |
| `geist-latin.woff2` | Geist, weights 400 to 700 | npm `geist` 1.10.0, `dist/fonts/geist-sans/Geist-Variable.ttf` | 13164 | `242cccd098858c0f62f5097320f51133eca784025be2275692bdb2b1251cb425` |
| `jetbrains-mono-latin.woff2` | JetBrains Mono, weights 400 to 700 | JetBrains Mono 2.304 release archive, `fonts/variable/JetBrainsMono[wght].ttf` | 9788 | `7f9229d522e0d34acca24d28cedeac61e246ec33ff443eea719fa5eefd6e6ed1` |

- [OFL-Geist.txt](OFL-Geist.txt): copyright 2023 Vercel, in collaboration with
  basement.studio. It is the `LICENSE.txt` of the `geist` package.
- [OFL-JetBrainsMono.txt](OFL-JetBrainsMono.txt): copyright 2020 The JetBrains
  Mono Project Authors. It is the `OFL.txt` of the release archive.

`crates/cli/tests/site.rs` compares the SHA-256 of both files with this table,
and checks that every character on the pages is in the list below.

## What the subsets hold

Characters, the same for both files:

- U+0020 to U+007E, the printable ASCII characters;
- U+00A0, U+00A9, U+00B7, U+00D7;
- U+2013, U+2014, U+2018, U+2019, U+201C, U+201D, U+2022, U+2026;
- U+2190, U+2191, U+2192, U+2193, U+2194, U+2197;
- U+2260, U+2713.

OpenType features that were kept: for Geist `case`, `ccmp`, `kern`, `liga`,
`locl` and `tnum`; for JetBrains Mono `ccmp`, `locl` and `zero`. JetBrains
Mono's coding ligatures are left out on purpose: a terminal on the page shows
the characters that were typed. The weight axis is cut to 400 to 700, and
hinting is removed.

A character outside the list is drawn in a fallback font, which shows. Add the
character to the subset instead of using it without one.

## Making them again

The files were made on 2026-12-19 with `subset-font` 2.10.0 (which uses
`harfbuzzjs` 1.6.4), from the two source files above (SHA-256
`7f57c0a648bad24a125960ce59b4e646c9ee9ebcdaf4b36f4eeca32eb54d847a` and
`662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016`), with these
options: `targetFormat: 'woff2'`, the character list above as the text,
`keepFeatures` as listed, `variationAxes: { wght: { min: 400, max: 700 } }`,
`preserveNameIds: [0, 13, 14]` and `noHinting: true`. Run again on the same day
with the same inputs, the tool wrote the same bytes. The tool is not part of
this repository and is not needed to build or serve the site.
