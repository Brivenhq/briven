# Briven landing page

The page for [briven.dev](https://briven.dev): two HTML files and one stylesheet. There is no build step, no JavaScript, no font or image to download, nothing loaded from another site, no cookie and no analytics.

| File | What it is |
| --- | --- |
| `index.html` | The page. |
| `styles.css` | Its stylesheet, with a light and a dark color scheme that follow the visitor's system setting. |
| `404.html` | The page a host shows for an address that does not exist. |

**Not deployed.** These files were written on 2026-12-18. Nothing was published and nothing about briven.dev was changed. Deploying is a step for the founder; the instructions are below.

## What was checked, and what was not

`crates/cli/tests/site.rs` runs with the rest of the test suite (`cargo test -p briven --test site --locked`). It checks that:

- the folder holds these four files and nothing else, and the page with its stylesheet is at most 32 KiB;
- the pages use only a fixed list of elements and attributes, which has no script, image, frame, form, inline style or event handler, and link to no stylesheet but their own;
- every element is closed in order, each page has one main heading and skips no heading level, every `id` is unique, every in-page link and label finds its target, and every link has text;
- each text color has a contrast of at least 4.5:1 against the background it is used on, in both color schemes (WCAG 2 level AA for normal text), and no color is written outside the two palettes;
- every class on a page has a rule in the stylesheet and every rule is used;
- every outside address on the page is one the main README also has, and every link into the repository points at a file and a heading that exist;
- every command and every line of output on the page is a line of the main README or part of `examples/invoice.contract.json`;
- the heading "4 contracts pass against Stripe test mode" is there, with who ran it and what it does not show;
- the statements listed under [Before every deployment](#before-every-deployment) are on the page word for word.

The page was also rendered on 2026-12-18 in headless Microsoft Edge on Windows, with the browser's network access turned off: from the file system at 1280 pixels wide in the light and the dark color scheme, in a frame at 390 and 320 pixels wide, and from a loopback server, where `404.html` was also shown for an address that does not exist. The screenshots were looked at once and are not kept.

Not done: no other browser was tried (Firefox, Safari, a phone), nobody used the page with a keyboard only or with a screen reader, no accessibility checker was run, and printing was not tried. The tests above check structure and color, which is not the same as an accessibility review.

## Look at it locally

Open `site/index.html` in a browser. It works from the file system.

`404.html` refers to `/styles.css` and `/` from the root of the site, because a host can show it for an address at any depth. Opened from the file system it therefore appears without its styles. To see it as a host would serve it, serve the `site` folder with any static file server on your own machine.

## Before every deployment

The page describes a project that is still moving. These statements were true on 2026-12-18. Read each one again before you publish, and change the page and this list together (a test compares them):

> Briven is a developer preview. No crate is published and no prebuilt binary has been released.
> Prebuilt binaries will be available after the first release.
> The only run against a real API so far is the Stripe test-mode run described above.
> A second contract pack, for issues on GitHub's REST API, is in the repository. It has not been run against GitHub.
> The repository has a GitHub Action that runs contracts in a CI job. It has not run on GitHub yet.
> The steps were verified on Windows.

Also check these, which no test can:

- **The repository must be public**, or the GitHub links and the `git clone` command on the page lead visitors to a "not found" page.
- **The links into the repository point at the `main` branch** (`blob/main/README.md#...`). The headings they name exist in this checkout; they work for visitors once this work is on `main`.
- **The Stripe result is a report, not a record.** The page says that the founder ran the four contracts on 2026-12-18 and that each passed. Nothing in the repository proves it. Keep the sentence about who ran it and how often.
- The page names no version, no price, no customer and no user count, and quotes nobody. Keep it that way unless there is something true to say.

## Deploy with Cloudflare Pages

These steps were written from memory of Cloudflare's dashboard and were not tried. Names of settings may differ.

1. In the Cloudflare dashboard, open **Workers & Pages**, create a **Pages** project and connect it to the GitHub repository.
2. Production branch: `main`. Framework preset: **None**. Build command: leave it empty. Build output directory: `site`.
3. Save and deploy. Open the `*.pages.dev` address that Cloudflare shows and read the page there first.
4. Under **Custom domains**, add `briven.dev`. If the domain's DNS is at Cloudflare, it creates the record; otherwise it shows the record to add at your DNS provider.

After that, every push to `main` publishes the folder again, and Cloudflare builds a preview for other branches unless you turn that off. Without the Git connection, the same folder can be uploaded by hand as a "direct upload" project.

Cloudflare Pages can add response headers from a file named `_headers` in the published folder. None is included, because it could not be tried. The page already carries its content security policy in a `<meta>` element.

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

- **`.dev` addresses work over HTTPS only.** Browsers refuse plain HTTP for the whole `.dev` domain, so the page appears only once the host has issued its certificate. Both hosts do that by themselves after the DNS records are right.
- **The site must be served from the root of its domain.** `404.html` uses root addresses. That is true for `briven.dev` and for a `*.pages.dev` address. It is not true for a GitHub Pages project address of the form `<account>.github.io/<repository>/`, where the 404 page would lose its styles and its link home.
- **The page names its own address.** `index.html` has `https://briven.dev/` as its canonical address and in its `og:url`. Change both if the page is served somewhere else for good.
- **The content security policy allows nothing but this stylesheet.** It is a `<meta>` element in both pages: no script runs, and no image, font or frame loads. A script that a host offers to add for analytics would be blocked by it. To add anything, change the policy in both pages and the lists in `crates/cli/tests/site.rs`.
- **Nothing is measured.** There is no analytics, so nobody learns how many people open the page unless the host's own request counts are read.

## Changing the page

Edit the files directly; there is nothing to build. Then run:

```text
cargo test -p briven --test site --locked
```

A command or an output line on the page must be copied from the main README, not typed again. A new color goes into both palettes at the top of `styles.css` and into the list of pairs in the test, with the background it is used on.
