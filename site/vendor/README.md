# Third-party scripts of the site

These three files are copies of files that their authors publish. They are not
Briven's work and are not under Briven's license. Nothing here is edited: each
file is byte for byte the file in the package named below.

| File | Package and version | File in the package | Bytes | SHA-256 |
| --- | --- | --- | --- | --- |
| `gsap.min.js` | npm `gsap` 3.15.1 | `dist/gsap.min.js` | 73357 | `3d1bea374ab1b703cc5c4105358eec63c4465efdc573931dc116e34a0a190c1b` |
| `ScrollTrigger.min.js` | npm `gsap` 3.15.1 | `dist/ScrollTrigger.min.js` | 44683 | `b5bb360661f478f0ff6ffa11500d8ce5e2b6aaf6f7288237cdca3aac9548035a` |
| `lenis.min.js` | npm `lenis` 1.3.32 | `dist/lenis.min.js` | 24636 | `be2b1f28bf56b848ae9e1a43edd0ab44def7f87ecd5268e1f7b6f4efce1a69dc` |

`crates/cli/tests/site.rs` computes the SHA-256 of each file and compares it
with this table, so an edited or replaced file fails the tests until this table
says so. Compressed with gzip at level 9 the three files are 28511, 18028 and
6934 bytes: 53473 bytes together.

The packages were downloaded on 2026-12-19 from the npm registry
(`gsap-3.15.1.tgz`, SHA-256
`c70a3bcf656015f32b4f6456e686034564c90d64280db535cfbd84de4497d988`, and
`lenis-1.3.32.tgz`, SHA-256
`96567f90b652596b8e20a90ed625a1fafad4713781f41142079dcd1d97a61e3e`). Nothing
was installed or run from them; the three files were copied out.

## Licenses

- **GSAP and ScrollTrigger** are owned by Webflow and come under the
  "Standard 'No Charge' GSAP License". It is **not an open source license**: it
  allows use on websites at no charge, forbids use in tools that compete with
  Webflow's visual animation builder, and can be changed by its owner for
  later versions. [LICENSE-gsap.txt](LICENSE-gsap.txt) is a copy of the text as
  retrieved on 2026-12-19; <https://gsap.com/standard-license> is the
  authoritative text. The npm package holds no license file, only this
  reference.
- **Lenis** is under the MIT license. [LICENSE-lenis.txt](LICENSE-lenis.txt)
  is the `LICENSE` file of the package.

## What each one does

Only the home page loads them, for its demo. Every other page runs the
site's own `boot.js` and `main.js` and no library; the 404 page runs no
script at all.

- GSAP runs the timed animations of the demo: the response cards that come
  in, the typed terminal, the checks that tick in, and the ticker.
- ScrollTrigger ties those to the scroll position, and pins the demo while
  its story plays in a wide window.
- Lenis smooths wheel scrolling on the home page. It is not started for a
  visitor who asked the system for reduced motion.

None of them is loaded from another site, and the page's content security
policy would refuse one that was. `lenis.min.js` ends with a comment that names
a source map, `lenis.min.js.map`. That file is not here. Only a browser's
developer tools ask for it, and they get a 404.

## No 3D library

The moving field behind the home page's first screen is drawn with WebGL by
`../scene.js`, a script of the site's own, without a library. Two were
looked at on 2026-12-19 and not taken: `three` 0.187.0, whose WebGL build
is two files of 658,900 and 1,474,799 bytes with no minified file in the
package, and `ogl` 1.0.11, which ships about twenty source modules and no
license file. `../DESIGN.md` gives the reasons and what the choice costs.

## Updating

Replace the file with the one from the new package, update the row above, and
look at the home page in a browser: the animation code in `../home.js` was
written against these versions. Read the license again if GSAP's major or minor version
changes.
