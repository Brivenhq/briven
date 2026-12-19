# Briven site

The site for [briven.dev](https://briven.dev): seven static pages, one stylesheet, four scripts of its own, and copies of three animation libraries and two fonts of other projects. There is no build step, nothing is loaded from another site, and there is no cookie and no analytics. The site keeps one flag in the browser's local storage, so that the intro on the home page plays once.

| File | What it is |
| --- | --- |
| `index.html` | Home: the headline, the WebGL signal field, the interactive demo, and a teaser for each deeper page. |
| `how-it-works/index.html` | A run from contract to exit code, the contract format, exit codes and run history. |
| `contracts/index.html` | The Stripe test-mode pack and the GitHub API pack, with their real JSON and the one Stripe run. |
| `security/index.html` | What has to be true before a request leaves the machine, and what a result never contains. |
| `quickstart/index.html` | Install, first run, the regression, the GitHub Action. |
| `status/index.html` | What works today, what is early, what does not exist yet. |
| `404.html` | The page a host shows for an address that does not exist. It runs no script. |
| `styles.css` | The one stylesheet, for every page. |
| `boot.js` | Runs before the first paint: sets the classes that allow motion, and takes them away again if the next script never starts. |
| `main.js` | Every page but 404: the menu, reveals, tilt, parallax, the walk on "How it works", tabs, copy buttons. |
| `home.js` | Home only: the demo and the ticker. It uses the three libraries. |
| `scene.js` | Home only: the WebGL field behind the first screen, drawn without a library. The page runs it, and starts it again as a worker that does the drawing. |
| `favicon.svg`, `noise.svg` | The tab icon, and the grain that lies over the glows. |
| `fonts/` | Two subset fonts with their licenses. [fonts/README.md](fonts/README.md) |
| `vendor/` | GSAP, ScrollTrigger and Lenis with their licenses. [vendor/README.md](vendor/README.md) |
| `DESIGN.md` | The design system that all of this follows. |

**Not deployed.** The first page was written on 2026-12-18. The site as it is now was made on 2026-12-19 on the branch `site-redesign`. Nothing was published and nothing about briven.dev was changed. Deploying is a step for the founder; the instructions are below.

**The files here are the source.** The pages were first written out by a small script on the author's machine, which put the same navigation and footer into every page and marked up the code blocks. That script is not part of the repository, and nothing here needs it: edit the files directly. A test keeps the navigation and the footer identical on every page, and another compares every block of code with the file it shows.

## What was checked, and what was not

`crates/cli/tests/site.rs` runs with the rest of the test suite (`cargo test -p briven --test site --locked`). It checks that:

- the folder holds the files listed in the test and nothing else, a page is at most 64 KiB and the stylesheet at most 96 KiB, the home page loads at most 350,000 bytes of script before compression and every other page at most 150,000;
- every page has the same navigation and the same footer, with the current page marked once;
- every page carries the content security policy, loads only its own stylesheet, fonts and scripts by addresses that start at the root of the site, and links out only to Briven's repository; the scripts send nothing to any address, start nothing but the scene's own worker, read nothing back from the canvas and store only the one flag;
- the pages use only a fixed list of elements and attributes, which has no image, frame, form, inline style or event handler, and no script is written into a page;
- every element is closed in order; each page has a title and a description of its own, one main heading and no skipped heading level; every `id` is unique, every in-page link and label finds its target, every link and button has a name, and the switch and the tabs carry their roles and states;
- each text color has a contrast of at least 4.5:1 against every surface it is used on (WCAG 2 level AA for normal text), along every gradient, and where the strongest glow lies under it; no color is written outside the palette; each page has lead colors of its own, and none of them is the green or the red that mean passed and regressed;
- transitions and keyframes change only `transform`, `translate`, `rotate`, `scale` and `opacity`, everything stops for a visitor who asked for reduced motion, and nothing is hidden unless a script has started;
- the stylesheet names no pointer but `cursor: pointer` on links, buttons and the two words beside the switch, and no script names a cursor;
- every class on a page has a rule in the stylesheet and every rule is used by a page or set by a script;
- every link inside the site leads to a page and a place that exist, and every link into the repository points at a file, a folder and a heading that exist;
- every command and every line of output on a page is a line of the main README, of a pack's README or of the action's README; every block that shows a file holds exactly the lines it names; the numbers on the pages are counted from the repository;
- the demo on the home page shows what the mock answers and what the `briven` binary prints: the test asks both;
- the heading "4 contracts pass against Stripe test mode" is there, with who ran it and what it does not show, and the times on the contracts page are the figures in the pack's README;
- the statements listed under [Before every deployment](#before-every-deployment) are on the pages word for word;
- the vendored scripts and fonts have the SHA-256 that their READMEs give, and every character on the pages is in the two font files.

The tests start no browser. How the pages look and move was checked by hand on 2026-12-19, in headless Chrome 159 on Windows against a static server on a loopback port. Every other address was routed to a closed port, and each check listed the requests a page made: none went anywhere else.

- **Every page, six ways:** 1440 × 900 and a 390 × 844 touch screen, each as it is, with reduced motion, and with scripts switched off; the six pages, the 404 page and an address that does not exist (48 loads). No request to another address, no failed request, no script error, no report from the content security policy, no page wider than its window. Without scripts and with reduced motion all text is shown.
- **Links and clicks:** the 120 addresses in the pages all answer. 45 clicks from page to page and inside pages all arrived; the 42 between pages ran a view transition, and none did with reduced motion.
- **The demo:** the switch by mouse, by touch, with Space, with Enter and by its two words. The amount, the terminal, the exit code, the status line and the scene follow, at both sizes and with reduced motion.
- **The scene:** drawn by its worker. It is drawn in the page instead when the browser has no `transferControlToOffscreen`, when a worker cannot be started, and when the worker says that it cannot draw. With the GPU switched off (`--disable-gpu --disable-software-rasterizer`) the drawn still stays and nothing is reported as an error. Chrome's `--disable-3d-apis` does not take WebGL away from a worker, so that flag alone shows nothing.
- **The keyboard:** on every page, with and without reduced motion, the skip link is the first stop and leads into the page; every stop shows a ring in the page's color, in view and clear of the bar. Focus on a block that has not come into view yet reveals it.
- **The menu sheet** at 390 px: it opens, takes focus, keeps Tab inside, closes with Escape and gives focus back, and closes when the window grows.
- **Tabs, copy buttons, numbers, notes:** tabs answer to click, tap and the arrow keys; each copy button puts its block on the clipboard and says "Copied"; each number counts up to the figure in the page; the notes beside the annotated contract light their lines.
- **Lighthouse 13.9.1, phone settings, one run per page and three of the home page:**

  | Page | Performance | Accessibility | Best practices | SEO |
  | --- | --- | --- | --- | --- |
  | Home | 90, 99 and 100 (three runs) | 100 | 100 | 92 |
  | How it works, Contracts, Security, Quickstart, Status | 100 | 100 | 100 | 92 |
  | 404 | 100 | 100 | 100 | 54 |

  SEO is 92 because of one audit: Lighthouse fetches `/robots.txt` from inside the page, and the content security policy refuses that request, as it refuses every request a script could make. The 404 page asks search engines not to index it, which that score counts against it.

Not done: no other browser engine was tried (Firefox, Safari, a real phone), so the view transitions between pages, the WebGL scene and its worker are verified in Chrome only. Nobody used the pages with a screen reader. No person with low vision or a motion sensitivity was asked. Printing was not tried. The tests above check structure, color and the names of things, which is not the same as an accessibility review.

## Look at it locally

Every address on the pages starts at the root of the site (`/styles.css`, `/contracts/`), so the pages do not work when opened from the file system. Serve the `site` folder with any static file server on your own machine that answers `/contracts/` with `contracts/index.html`, and open the address it prints. Two that do, if you have them: `python -m http.server --directory site 4173`, or `npx serve site`, which downloads the `serve` package from npm first.

## Before every deployment

The pages describe a project that is still moving. These statements were true on 2026-12-19. Read each one again before you publish, and change the pages and this list together (a test compares them):

> Briven is a 0.1 developer preview with no published release.
> No prebuilt binary and no published release. The release workflow is written and has never run.
> No published crate: installing needs a clone of the repository.
> No prebuilt binary exists yet, so the install builds Briven from source.
> Remote runs: one reported run of the Stripe pack against Stripe's test mode, four contracts, each exit 0, reported by the founder on 2026-12-18.
> No automated test makes a TLS connection. The HTTPS build has been compiled and tested on Windows only.
> The GitHub REST API pack has never been run against GitHub.
> They pass against a GitHub-shaped mock on a loopback port, and they have never been run against GitHub.
> The GitHub Action has not run on GitHub. Its script was tested with Git's bash on Windows.
> Its first run on a GitHub runner will be the first real proof.
> Linux is covered only by a CI job that has not run yet. macOS is unverified.
> The Linux steps are covered only by a CI job that has not run yet, and macOS has not been verified.
> It is a 0.1 developer preview, and only the latest commit receives fixes.
> Four things are written and have never run for real.

Also check these, which no test can:

- **The repository must be public**, or the GitHub links and the `git clone` command on the pages lead visitors to a "not found" page. `docs/ROADMAP.md` records it as private.
- **Private vulnerability reporting must be on** for the repository, or the "Report a vulnerability" link on the security page leads nowhere.
- **The links into the repository point at the `main` branch** (`blob/main/README.md#...`, `tree/main/contracts/...`). The files and headings they name exist in this checkout; they work for visitors once this work is on `main`.
- **The Stripe result is a report, not a record.** The pages say that the founder ran the four contracts on 2026-12-18 and that each passed, and the contracts page gives the time each took. Both come from the founder. Nothing in the repository proves them. Keep the sentences about who ran it and how often.
- **The numbers on the status page are counted by a test**, so they fail the suite when a contract or a fault mode is added. The sentences around them are not.
- The pages name no price, no customer and no user count, and quote nobody. Keep it that way unless there is something true to say.

## Deploy with Cloudflare Pages

These steps were written from memory of Cloudflare's dashboard and documentation and were not tried. Names of settings may differ.

1. In the Cloudflare dashboard, open **Workers & Pages**, create a **Pages** project and connect it to the GitHub repository.
2. Production branch: `main`. Framework preset: **None**. Build command: leave it empty. Build output directory: `site`.
3. Save and deploy. Open the `*.pages.dev` address that Cloudflare shows and click through every page there first.
4. Under **Custom domains**, add `briven.dev`. If the domain's DNS is at Cloudflare, it creates the record; otherwise it shows the record to add at your DNS provider.

After that, every push to `main` publishes the folder again, and Cloudflare builds a preview for other branches unless you turn that off. Without the Git connection, the same folder can be uploaded by hand as a "direct upload" project.

What the pages rely on from the host, as remembered and not tried: a folder with an `index.html` is served at the folder's address with a slash at its end (`/contracts/`), an address without that slash is redirected to it, and `404.html` at the root is shown for any address without a page. The folder also holds `README.md`, `DESIGN.md` and the license texts; a host serves them as files if someone asks for them, and nothing on the pages links to them.

Cloudflare Pages can add response headers from a file named `_headers` in the published folder. None is included, because it could not be tried. Each page already carries its content security policy in a `<meta>` element. Two things only a header can do, and that are therefore not done: forbid other sites to show these pages in a frame (`frame-ancestors`), and tell browsers to cache the fonts and the libraries for long.

## Deploy with GitHub Pages

GitHub Pages publishes a branch's root or its `/docs` folder, and this repository's `docs/` folder is already its documentation. So `site/` is published with a workflow. These steps were written from memory of GitHub's documentation and were not tried.

1. In the repository, open **Settings**, then **Pages**, and set the source to **GitHub Actions**.
2. Add a workflow such as the one below as `.github/workflows/pages.yml`. It is not part of this repository on purpose: once it is on `main`, a push publishes the site.
3. Replace each `<commit SHA>` with the full commit hash of a release of that action, as the other workflows of this repository do. The hashes could not be looked up while this was written.
4. Under **Settings**, **Pages**, **Custom domain**, enter `briven.dev`, add the DNS records that GitHub's documentation lists for an apex domain, and turn on **Enforce HTTPS** when GitHub offers it. Verifying the domain for the account keeps someone else from claiming it.

```yaml
name: Pages

on:
  push:
    branches: [main]
    paths: ["site/**"]
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: pages
  cancel-in-progress: false

jobs:
  deploy:
    runs-on: ubuntu-24.04
    permissions:
      contents: read
      pages: write
      id-token: write
    environment:
      name: github-pages
      url: ${{ steps.deployment.outputs.page_url }}
    steps:
      - uses: actions/checkout@<commit SHA>
        with:
          persist-credentials: false
      - uses: actions/configure-pages@<commit SHA>
      - uses: actions/upload-pages-artifact@<commit SHA>
        with:
          path: site
      - id: deployment
        uses: actions/deploy-pages@<commit SHA>
```

With a private repository, GitHub Pages needs a paid plan, as far as the author remembers.

## For either host

- **`.dev` addresses work over HTTPS only.** Browsers refuse plain HTTP for the whole `.dev` domain, so the site appears only once the host has issued its certificate. Both hosts do that by themselves after the DNS records are right.
- **The site must be served from the root of its domain.** Every page refers to its files and to the other pages by addresses that start at the root. That is true for `briven.dev` and for a `*.pages.dev` address. It is not true for a GitHub Pages project address of the form `<account>.github.io/<repository>/`, where every page would lose its styles, its scripts and its links.
- **Each page names its own address.** Every page but `404.html` has its address on `https://briven.dev` as its canonical address and in its `og:url`. Change them if the site is served somewhere else for good.
- **The content security policy allows only files of the site.** It is a `<meta>` element in every page: scripts, styles, fonts and images load from the site itself and from nowhere else, and no frame loads at all. `404.html` allows no script. A script that a host offers to add for analytics would be blocked by it. To add anything, change the policy in every page and the lists in `crates/cli/tests/site.rs`.
- **The libraries have licenses of their own.** GSAP and ScrollTrigger are not open source; [vendor/README.md](vendor/README.md) says what their license allows. Read it before the site is used for anything but Briven's own pages.
- **Nothing is measured.** There is no analytics, so nobody learns how many people open the site unless the host's own request counts are read.

## Changing the site

Edit the files directly; there is nothing to build. Then run:

```text
cargo test -p briven --test site --locked
```

- The navigation and the footer are written into every page. Change them in all seven, letter for letter; a test compares them.
- A command or an output line on a page must be copied from the main README or a pack's README, not typed again. A block that shows a file says which (`data-file`, `data-lines`) and must hold exactly those lines, each in a `span` with its number (`data-n`); the colors of the code are `span` elements with the short classes of `styles.css` (`k`, `s`, `n`, `b`, `p`, `c`, `f`, `cm`).
- A new color goes into the palette at the top of `styles.css`, into the lists in the test, and into the table in `DESIGN.md`.
- A new file goes into the list of files in the test. A new script also needs a place in the list of what each page loads.
