# Briven site

The site for [briven.dev](https://briven.dev): seven static pages, one stylesheet, four scripts of its own, and copies of three animation libraries and two fonts of other projects. There is no build step, nothing is loaded from another site, and there is no cookie and no analytics. The site keeps three notes in the browser and sends them nowhere: a flag in local storage, so that the intro on the home page plays once, and in session storage, until the tab is closed, the system a visitor picked in a code tab and whether they paused the motion.

| File | What it is |
| --- | --- |
| `index.html` | Home: the headline with the install commands under it, the WebGL signal field, the interactive demo, when to use Briven, a teaser for each deeper page, and seven questions with their answers. |
| `how-it-works/index.html` | A run from contract to exit code in four steps, the contract format, the exit codes to look up, and run history. |
| `contracts/index.html` | The Stripe test-mode pack and the GitHub API pack: every contract to read, copy and open on GitHub, one explained line by line, the one Stripe run, and the smallest contract to start from. |
| `security/index.html` | What has to be true before a request leaves the machine, and what a result never contains. |
| `quickstart/index.html` | Install, first run, the regression, the exit codes, the GitHub Action, and what to do when a step does not work. |
| `status/index.html` | What works today, what is early, what does not exist yet. |
| `404.html` | The page a host shows for an address that does not exist. It runs no script. |
| `styles.css` | The one stylesheet, for every page. |
| `boot.js` | Runs before the first paint: sets the classes that allow motion, and takes them away again if the next script never starts. |
| `main.js` | Every page but 404: the menu, reveals, tilt, parallax, tabs, copy buttons, the marks of the sections, the list of a long page, the box that pauses motion, and the colors of a contract file that is opened. |
| `home.js` | Home only: the demo and the ticker. It uses the three libraries. |
| `scene.js` | Home only: the WebGL field behind the first screen, drawn without a library. The page runs it, and starts it again as a worker that does the drawing. |
| `favicon.svg`, `noise.svg` | The tab icon, and the grain that lies over the glows. |
| `fonts/` | Two subset fonts with their licenses. [fonts/README.md](fonts/README.md) |
| `vendor/` | GSAP, ScrollTrigger and Lenis with their licenses. [vendor/README.md](vendor/README.md) |
| `DESIGN.md` | The design system that all of this follows. |

**Not deployed.** The first page was written on 2026-12-18. The site as it is now was made on 2026-12-19 on the branch `site-redesign`, in three steps: the redesign, a first round of feedback (several pages, depth, color, the system cursor) and a second (a darker base, and the practical parts: the install commands on the first screen, the questions, the lists of the long pages, the exit codes, the contract files, troubleshooting, the footer), which ended with a review of accessibility and what it found put right. Nothing was published and nothing about briven.dev was changed. Deploying is a step for the founder; the instructions are below.

**The files here are the source.** The pages were first written out by a small script on the author's machine, which put the same navigation and footer into every page and marked up the code blocks. That script is not part of the repository, and nothing here needs it: edit the files directly. A test keeps the navigation and the footer identical on every page, and another compares every block of code with the file it shows.

## What was checked, and what was not

`crates/cli/tests/site.rs` runs with the rest of the test suite (`cargo test -p briven --test site --locked`). It checks that:

- the folder holds the files listed in the test and nothing else, a page is at most 64 KiB plus the contract files it holds whole and the stylesheet at most 96 KiB, the home page loads at most 350,000 bytes of script before compression and every other page at most 150,000;
- every page has the same navigation and the same footer, with the current page marked once; the footer has its three columns of links, and each link into the repository names a file and a heading that exist;
- every page carries the content security policy, loads only its own stylesheet, fonts and scripts by addresses that start at the root of the site, and links out only to Briven's repository; the scripts send nothing to any address, start nothing but the scene's own worker, read nothing back from the canvas and store only the three notes that the footer names;
- the pages use only a fixed list of elements and attributes, which has no image, frame, form, inline style or event handler, and no script is written into a page; the one form control is the box in every footer that pauses motion;
- every element is closed in order; each page has a title and a description of its own, one main heading and no skipped heading level; every heading has an `id`, every `id` is unique, every in-page link and label finds its target, every link and button has a name of its own that contains the words on it, and the switch and the tabs carry their roles and states;
- every copy button says what it copies and has a block to copy; every numbered section has a mark that links to it; each long page lists its sections, as a rail and as a list that opens; the seven questions are there, each a `details` element that opens without a script;
- each text color has a contrast of at least 4.5:1 against every surface it is used on (WCAG 2 level AA for normal text), along every gradient, and where the strongest glow lies under it; every one of those figures holds under the grain as well, whose file and opacity the test pins; a page has glows behind its first screen and its closing lines and nowhere else, and nothing else is lit by more than 28%; no color is written outside the palette; each page has lead colors of its own, and none of them is the green or the red that mean passed and regressed;
- transitions and keyframes change only `transform`, `translate`, `rotate`, `scale` and `opacity`, everything stops for a visitor who asked for reduced motion, and nothing is hidden unless a script has started; the intro is over within 1.5 seconds, takes no click, and ends when the visitor presses a key, clicks, taps or scrolls;
- no page and no rule asks for a view transition: when a page loads, its main region alone comes in, once, in 450 ms (it fades and rises 12 px; on the home page, where the demo is pinned, it only fades); the bar, its backing and the grain have no animation, and `boot.js` sets the bar's backing from the scroll position before the first paint;
- every animation that loops reads one property, which the box in the footer sets to `paused`, with a script and without one; the ticker and the field of the home page hear the same box;
- the menu button is named by the word it shows; a copy that the browser refuses is said in words the page holds; a link to a section lands its label below the bars; the list that opens gives the keyboard to the section that was picked, and back to its bar on Escape; and what a background alone shows has a rule of its own for a system that forces its colors;
- the stylesheet names no pointer but `cursor: pointer` on links, buttons, the line that opens a question or a file, and the two words beside the switch, and no script names a cursor;
- every class on a page has a rule in the stylesheet and every rule is used by a page or set by a script;
- every link inside the site leads to a page and a place that exist, and every link into the repository points at a file, a folder and a heading that exist;
- every command and every line of output on a page is a line of the main README, of a pack's README or of the action's README; every block that shows a file holds exactly the lines it names, and a contract that the contracts page holds whole is the file byte for byte; the numbers on the pages are counted from the repository;
- what a visitor copies and looks up is what Briven does: the commands on the first screen are the first lines of the README's quickstart; the exit codes are the same four rows on both pages that show them, with the README's names; each contract's card copies that file and links to it; the smallest contract on the contracts page is written to a scratch folder and run with the real binary, and prints what the page says; each answer to a question and each row of the troubleshooting list is tied to a sentence of the repository's documents;
- the demo on the home page shows what the mock answers and what the `briven` binary prints: the test asks both; and the answers arrive by themselves once the demo is seen, in a wide window as in a narrow one;
- a block of code wraps a long line under its own indentation and breaks only a piece that is longer than a row, so that nothing is cut off in a narrow window; a window's title breaks between words, and a path in it between its folder and its file;
- the heading "4 contracts pass against Stripe test mode" is there, with who ran it and what it does not show, and the times on the contracts page are the figures in the pack's README;
- the statements listed under [Before every deployment](#before-every-deployment) are on the pages word for word;
- the vendored scripts and fonts have the SHA-256 that their READMEs give, and every character on the pages is in the two font files.

The tests start no browser. How the pages look and move was checked by hand on 2026-12-19, in headless Chrome 159 on Windows against a static server on a loopback port. Every other address was routed to a closed port, and each check listed the requests a page made: none went anywhere else.

- **Every page, six ways:** 1440 × 900 and a 390 × 844 touch screen, each as it is, with reduced motion, and with scripts switched off; the six pages, the 404 page and an address that does not exist (48 loads). No request to another address, no failed request, no script error, no report from the content security policy, no page wider than its window. Without scripts and with reduced motion all text is shown.
- **Links and clicks:** the 120 addresses in the pages all answer. 45 clicks from page to page and inside pages all arrived. (The 42 between pages ran a view transition then; the site has none since the last fix round.)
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

The figures in this list are those of round 1. Round 2 (a darker palette, practical content) was looked at in the same browser at 320, 390 and 1440 px, with a check of where every line of code wraps, and Lighthouse ran once per page on it: Performance, Accessibility and Best practices 100 on all seven pages, SEO as in the table. The last fix round then replaced the view transitions between pages by a load animation of `<main>` and moved the bar's backing to `boot.js`. At the founder's request neither was looked at in a browser, and Lighthouse was not run again: he checks them himself.

Not done: no other browser engine was tried (Firefox, Safari, a real phone), so the WebGL scene and its worker are verified in Chrome only. Nobody used the pages with a screen reader. No person with low vision or a motion sensitivity was asked. Printing was not tried. The tests above check structure, color and the names of things, which is not the same as an accessibility review.

## Look at it locally

Every address on the pages starts at the root of the site (`/styles.css`, `/contracts/`), so the pages do not work when opened from the file system. Serve the `site` folder with any static file server on your own machine that answers `/contracts/` with `contracts/index.html`, and open the address it prints. Two that do, if you have them: `python -m http.server --directory site 4173`, or `npx serve site`, which downloads the `serve` package from npm first.

## Before every deployment

The pages describe a project that is still moving. These statements were true on 2026-12-19. Read each one again before you publish, and change the pages and this list together (a test compares them):

> Briven is a 0.1 developer preview with no published release.
> No prebuilt binary and no published release. The release workflow is written and has never run.
> No published crate: installing needs a clone of the repository.
> No prebuilt binary exists yet, so the install builds Briven from source.
> No prebuilt binary exists yet, so this builds Briven from source.
> Briven is a 0.1 developer preview with no published release, and installing it needs a clone of the repository.
> The remote path has one reported run behind it.
> The Stripe pack has one reported run behind it. The GitHub pack has never been run against GitHub.
> That action was tested outside GitHub. It has not run on a GitHub runner yet.
> Briven is a command-line program that runs on your machine, and no hosted service exists.
> There is nothing to buy and no account to create.
> Briven is not a monitor.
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
- A script holds no word that a visitor reads. What a button says after a copy is its `data-done` or the hidden text inside it, and what the page says when a copy is refused is `data-failed` and `data-failed-link` on the status line at the end of the main region.
- A copy button copies the code of the window it stands in, or the element that its `data-from` names. A contract file that a page holds whole is marked `data-whole` and must be the repository's file byte for byte.
- An animation that never ends (`infinite`) also needs `animation-play-state: var(--loops);`, so that the box in the footer stops it. A script that moves something without end listens for `briven:still` on the document, as `home.js` and `scene.js` do.
- A footer link into the repository must name a file and a heading that exist; the test's list of the three columns is where to add one.
- The grain (`noise.svg`, and its opacity on `body::after`) lays white over everything, text included, and takes contrast from every pair. The test knows how much (`GRAIN`, 4.5%) and pins both. Whoever changes either has to measure that share again on a rendered page and change the three together, with the tables in `DESIGN.md`.
- The stylesheet is within 60 bytes of its limit of 96 KiB and the site's own scripts within 100 bytes of theirs. An addition has to remove something, a comment for example, or raise a limit openly.
