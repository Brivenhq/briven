# Briven site design system

Everything in `site/` follows this file. Change it first, then the code.
Values that a test checks are marked *(tested)*; the tests are in
`crates/cli/tests/site.rs`.

This is the third version. Feedback round 1 (2026-12-19) replaced the
single near-black page with one rationed accent by a multi-page site with
depth and a full family of colors, and removed the custom cursor. Feedback
round 2 (2026-12-19) kept that direction and asked for two things: a tad
darker, and more practical. Section 2 has the darker palette and where the
glows now are; section 9 has the practical parts. An independent review of
accessibility and of the policy followed it; what it changed is marked
*(review)* below. A last fix round (2026-12-19) took the view transitions
between pages out again: section 7, item 4.

## 0. Plan

**Pages.** Static HTML, folder-style URLs, no build step, no router.

| URL | File | Lead colors | Its reason to exist |
| --- | --- | --- | --- |
| `/` | `index.html` | violet → cyan | The hook: the headline with the install commands under it, the 3D signal field, the interactive demo, when to use Briven, a teaser for each deeper page, and the questions a developer asks before installing. A trailer. |
| `/how-it-works/` | `how-it-works/index.html` | cyan → teal | The whole story, contract → run → compare → exit code, as four steps in their order; then the contract format, the exit codes to look up, and run history. |
| `/contracts/` | `contracts/index.html` | amber → pink | The two contract packs with their real JSON to read, copy and open on GitHub, one of them annotated, the one Stripe test-mode run, and the smallest contract to start from. |
| `/security/` | `security/index.html` | teal → blue | What has to be true before a request leaves the machine, and what a result can never contain. Calm. |
| `/quickstart/` | `quickstart/index.html` | pink → violet | Install, first run, the regression, the exit codes, the GitHub Action, and what to do when a step does not work. Copy buttons. |
| `/status/` | `status/index.html` | blue → violet | What works today, what is early, what has not been done. No dates but the ones the repository records. |
| any other | `404.html` | violet → cyan | Not found, with the way back to every page. |

**3D approach.** One WebGL scene, on the home page only, written by hand
against the WebGL 1 API in `scene.js`: no 3D library. Depth everywhere else
is CSS 3D transforms (section 6).

*Why no library, and what that costs.* The home page may load 350 kB of
JavaScript. `three@0.187.0` ships its WebGL build as `three.module.js`
(658,900 bytes) plus `three.core.js` (1,474,799 bytes), with no minified
file in the package, and "only the modules you need" needs a bundler, which
this site does not have. `ogl@1.0.11` ships source modules only: the scene
would load about twenty files and 150 kB, and the package has no license
file to copy. The scene needs two shader programs, one matrix and two
buffers: `scene.js` is 23,290 bytes of the site's own code, with no license
to track. The cost of that choice: no physically based materials, no
refraction, no shadows and no post-processing pass, so a glass object was
not an option and the scene is light that adds up, not lit surfaces; and
every change to the scene is hand-written GLSL.

**The scene: a signal field.** Luminous strands flow across the hero in
perspective, violet at one side and cyan at the other, like a sheet of
signal seen from just above. Bright green packets travel along them: each
is a response that says `200 OK`. When the demo is switched to *Regressed*,
one strand in six turns red and breaks into steps, and its packets stay
green. That is the product in one picture: the status still says fine, the
behavior does not. The scene stays behind the demo as the page scrolls, so
the switch and the field are seen together.

**Palette.** A dark ink-navy base, six accents, and green and red kept for
*passed* and *regressed*. Hex values in section 2.

**Files.**

```
site/
  index.html  404.html
  how-it-works/index.html  contracts/index.html  security/index.html
  quickstart/index.html    status/index.html
  styles.css      one stylesheet for every page
  boot.js         before first paint: motion classes, intro flag, the bar's
                  backing, failsafe
  main.js         every page but 404: menu, reveals, tilt, parallax, tabs, copy,
                  the list of a long page, the files that open
  home.js         home only: the demo, the ticker (uses GSAP, ScrollTrigger, Lenis)
  scene.js        home only: the WebGL signal field
  favicon.svg  noise.svg
  fonts/          two subset fonts and their licenses
  vendor/         GSAP, ScrollTrigger, Lenis and their licenses
  DESIGN.md  README.md
```

JavaScript per page, before compression *(tested: home at most 350,000
bytes, every other page at most 150,000)*:

| Page | Scripts | Bytes |
| --- | --- | --- |
| Home | `boot.js`, the three libraries, `main.js`, `home.js`, `scene.js` | 209,107 |
| Every other page | `boot.js`, `main.js` | 24,840 |
| 404 | none | 0 |

## 1. Concept: signal with depth

> Your API returned 200. It was still wrong.

Each page is a room of one building. The rooms share walls (the navigation,
the footer, the type, the grid) and differ in light: each has its own pair
of lead colors, its own glow and its own object in the hero.

Green and red are not decoration. **Green is what the API says about
itself** (`200 OK`, `passed`); **red is what Briven found** (`1001`,
`assertion_failed`). No lead color, gradient, glow or syntax color is green
or red *(tested)*, so the demo still reads at a glance. A color is never
the only carrier of a meaning: the words say it too.

No logos of other companies, no photographs, no numbers that the
repository cannot back.

## 2. Color *(tested: every pair in the tables is at least 4.5:1)*

Dark only; the site does not follow the system color scheme.

**A dark site with colored light in it.** Round 2 asked for "neon in a
dark room, not purple wallpaper". Four things changed, and nothing else:

- The base is darker: the three surfaces, the hairline, the shadow and the
  two washes lost about a fifth of their lightness. Text and accents kept
  their values, so every contrast rose.
- The glows are where a page has something to light: one aurora behind
  the first screen and a weaker one behind the closing lines *(tested)*.
  No numbered section holds a glow any more; there the page is the canvas,
  and color comes from headline gradients, code, card edges and marks.
- The glows are smaller and weaker. The three circles of a first screen
  were 62vmax wide each and are 54, 42 and 32vmax; its strongest point
  went from 0.602 of a glow's color to 0.480; and its light as a whole
  (strength times area, summed over the three) is about 40% of what it
  was. The sheet of the menu went from 56% to 28%, and the light at the
  corner of a card from 30% to 28%.
- The grain is fainter: 24% opacity, and was 30%. The grain is white, so
  it lifts a dark canvas more than it lifts anything else. Under it
  `--bg` is drawn as about `rgb(17, 19, 32)`; in round 1 it was drawn as
  about `rgb(21, 23, 40)`. That is the canvas a visitor sees, and it lost
  a fifth of its lightness (12.1% to 9.6%, measured on the rendered
  pages). With the old grain the darker tokens would have taken off an
  eighth.

| Token | Round 1 | Round 2 |
| --- | --- | --- |
| `--bg` | `#080a1c` | `#060816` |
| `--bg-1` | `#0e1128` | `#0b0e20` |
| `--bg-2` | `#161a3a` | `#12152e` |
| `--line` | `#222850` | `#1e2448` |
| `--shadow` | `#02030b` | `#010207` |
| `--ok-wash` | `#183236` | `#13282b` |
| `--bad-wash` | `#351e34` | `#2a182a` |

The palette now:

| Token | Value | Role |
| --- | --- | --- |
| `--bg` | `#060816` | Canvas: dark ink-navy, never flat black. |
| `--bg-1` | `#0b0e20` | Raised surface: cards, windows. |
| `--bg-2` | `#12152e` | Second step: wells, chips, hover fill. |
| `--line` | `#1e2448` | Hairline. Decorative. |
| `--line-2` | `#343c72` | Stronger hairline. Decorative. |
| `--shadow` | `#010207` | The color of shadows. Never under text. |
| `--text` | `#f4f5ff` | Headings and primary text. |
| `--text-2` | `#b9bee0` | Running text. |
| `--text-3` | `#8d93bf` | Labels, metadata, edges of controls. |
| `--violet` | `#a78bfa` | Accent. |
| `--blue` | `#6ea8ff` | Accent. |
| `--cyan` | `#22d3ee` | Accent. |
| `--teal` | `#2dd4bf` | Accent. |
| `--pink` | `#f472d0` | Accent. |
| `--amber` | `#fbb040` | Accent. |
| `--ok` | `#4ade80` | Passed, `200 OK`. Reserved. |
| `--bad` | `#ff6170` | Regressed, `assertion_failed`. Reserved. |
| `--ok-wash` | `#13282b` | A dark green: badge fill. |
| `--bad-wash` | `#2a182a` | A dark red: failing line, switch when on. |
| `--violet-deep` | `#7c3aed` | The color of a violet glow. Never text. |
| `--blue-deep` | `#2460e4` | The color of a blue glow. Never text. |
| `--cyan-deep` | `#07758b` | The color of a cyan glow. Never text. |
| `--teal-deep` | `#0b7970` | The color of a teal glow. Never text. |
| `--pink-deep` | `#d0258e` | The color of a pink glow. Never text. |
| `--amber-deep` | `#b45209` | The color of an amber glow. Never text. |

**Lead colors.** A class on `<html>` gives each page a pair of lead colors,
a third for accents, and the glow of each *(tested)*. Navigation marker,
primary button, section numbers, progress line, focus ring and card edges
read `--lead-a`, `--lead-b` and `--lead-c`; glows read `--glow-a`,
`--glow-b` and `--glow-c`, which are the deeper color of each lead. A
teaser card on the home page carries the class of the page it leads to.

| Class | Page | `--lead-a` → `--lead-b` | `--lead-c` |
| --- | --- | --- | --- |
| `t-home` | Home, 404 | violet → cyan | pink |
| `t-how` | How it works | cyan → teal | blue |
| `t-contracts` | Contracts | amber → pink | violet |
| `t-security` | Security | teal → blue | cyan |
| `t-quickstart` | Quickstart | pink → violet | blue |
| `t-status` | Status | blue → violet | cyan |

**Measured contrast** (WCAG 2), each color as text on the three surfaces
and on the two washes:

| Text | on `--bg` | on `--bg-1` | on `--bg-2` | on `--ok-wash` | on `--bad-wash` |
| --- | --- | --- | --- | --- | --- |
| `--text` | 18.36 | 17.63 | 16.51 | 14.17 | 15.33 |
| `--text-2` | 10.91 | 10.48 | 9.81 | 8.42 | 9.11 |
| `--text-3` | 6.70 | 6.43 | 6.02 | 5.17 | 5.59 |
| `--violet` | 7.32 | 7.03 | 6.58 | | |
| `--blue` | 8.26 | 7.93 | 7.43 | | |
| `--cyan` | 11.02 | 10.58 | 9.91 | | |
| `--teal` | 10.70 | 10.28 | 9.62 | | |
| `--pink` | 7.75 | 7.44 | 6.96 | | |
| `--amber` | 10.80 | 10.37 | 9.71 | | |
| `--ok` | 11.43 | 10.98 | 10.28 | 8.82 | |
| `--bad` | 6.83 | 6.55 | 6.14 | | 5.70 |

Every figure is higher than in round 1, because the surfaces are darker
and the text is not. `--bg` as text on an accent, as on a filled button or
the navigation marker, is 6.83 or more. `--line-2` on `--bg` is 1.93, which
is why no text has the color of a hairline.

**As drawn.** The grain lies over the text and over the surface alike, and
lays 4.4% white over both on average (measured on the rendered pages). That
takes between 2% and 12% off a figure, most where the surface is lightest.
The test takes every pair in this section both ways, plain and under 4.5%
white, and each is at least 4.5:1 *(tested)*. Under the grain:

| Text | on `--bg` | on `--bg-1` | on `--bg-2` | on `--ok-wash` | on `--bad-wash` |
| --- | --- | --- | --- | --- | --- |
| `--text` | 17.05 | 16.12 | 14.84 | 12.49 | 13.62 |
| `--text-2` | 10.40 | 9.84 | 9.06 | 7.62 | 8.31 |
| `--text-3` | 6.57 | 6.21 | 5.72 | 4.81 | 5.25 |
| `--violet` | 7.12 | 6.73 | 6.20 | | |
| `--blue` | 7.98 | 7.54 | 6.94 | | |
| `--cyan` | 10.41 | 9.85 | 9.07 | | |
| `--teal` | 10.14 | 9.58 | 8.82 | | |
| `--pink` | 7.46 | 7.05 | 6.49 | | |
| `--amber` | 10.26 | 9.70 | 8.94 | | |
| `--ok` | 10.80 | 10.21 | 9.41 | 7.91 | |
| `--bad` | 6.58 | 6.22 | 5.73 | | 5.26 |

`--bg` as text on an accent is 6.58 or more under the grain. These are
figures for the mean of the grain: a single pixel of it is lighter or
darker than that, as the pixels of any texture are.

Gradients are measured along their whole length, at eleven points
*(tested)*. As text on the surface with the least contrast (`--bg-2`), and
as a fill under `--bg` text:

| Pair | Gradient text, lowest | `--bg` text on the gradient, lowest |
| --- | --- | --- |
| violet → cyan | 6.58 | 7.32 |
| cyan → teal | 9.62 | 10.70 |
| amber → pink | 6.96 | 7.75 |
| teal → blue | 7.43 | 8.26 |
| pink → violet | 6.56 | 7.29 |
| blue → violet | 6.58 | 7.32 |

Under the grain the lowest of these are 6.18 and 7.09.

**Glows.** A glow is a circle of a deeper color that fades to nothing at
its rim, and text stands on it without a panel. Where a glow is strongest,
the canvas under the text is a mix of the glow's color and `--bg`. How
strong that is: the share of the color at the middle of the circle (60% for
the strongest of the three) times the opacity of the glow *(tested, with
these numbers)*:

| Kind | Strength | Where |
| --- | --- | --- |
| hero | 0.480 | Behind the first screen of a page: three circles, the largest behind the hero's object. |
| low | 0.300 | Behind the closing lines of a page, and on the 404 page: two circles. |

A page has these two and no other *(tested)*. Round 1 had a third kind,
at the edge of most sections; it is gone, and no numbered section holds a
glow. On the home page the field of the first screen stays in the window
while the demo passes, as before.

Two rules follow, and both are tested for every glow color:

- **R1.** `--text` and `--text-2` keep 4.5:1 on the strongest hero glow
  (under the grain 9.55 and 5.83 or more).
- **R2.** `--text-3` keeps 4.5:1 on a low glow (under the grain 4.77 or
  more). It does not on a hero glow, so on a first screen `--text-3`
  stands only on a surface (a card, a window, the bar), never on the open
  canvas.

| Glow color | `--text`, hero | `--text-2`, hero | `--text-3`, hero | `--text-3`, low |
| --- | --- | --- | --- | --- |
| `--violet-deep` | 11.30 | 6.72 | 4.12 (not used) | 5.21 |
| `--blue-deep` | 10.96 | 6.51 | 4.00 (not used) | 5.11 |
| `--cyan-deep` | 10.92 | 6.49 | 3.98 (not used) | 5.11 |
| `--teal-deep` | 10.86 | 6.46 | 3.96 (not used) | 5.10 |
| `--pink-deep` | 10.72 | 6.37 | 3.91 (not used) | 5.13 |
| `--amber-deep` | 10.81 | 6.43 | 3.94 (not used) | 5.12 |

The same colors light a corner of a card and the sheet of the menu, at 28%
at most *(tested)*: `--text-3` under such a light is 4.94 or more on
`--bg-1` and 5.23 or more on `--bg`, and under the grain 4.61 and 4.89.
At 30%, which it was, the first of these fell to 4.49 under the grain.
Nothing is lit more strongly than that outside a first screen.

**What the tests cannot see** is how the glows, the scene and the text
actually overlap in a browser. That was measured on the rendered pages: a
script took a screenshot of each page with its text hidden, sampled the
pixels behind every piece of text, and compared them with the text's color
and opacity. `site/README.md` says what was measured and when.

Rules:

- A color is written once, in the palette at the top of `styles.css`.
  Everywhere else is `var(--token)`, or `color-mix()` of tokens with
  `transparent` for glows, glass and shadows. *(tested)*
- **Gradient text.** Headlines carry the page's gradient on the words that
  matter. The fallback is solid `--text`: the gradient is applied only
  inside `@supports (background-clip: text)`. A gradient runs from the
  first lead color to the second, never to a third *(tested)*.
- **Text over the scene.** The signal field is drawn behind the first two
  sections of the home page. Text there stands on a mist of `--bg` (a soft
  band behind the headline and behind the header of the demo) or on a
  panel.
- **Syntax colors**, the same on every page: keys `--violet`, strings
  `--cyan`, numbers `--amber`, `true`, `false` and `null` `--pink`,
  punctuation `--text-3`; in shell blocks the program `--cyan`, options
  `--violet`, arguments `--text`, comments `--text-3`. Never green or red.
- **Glows drift** slowly behind every first screen and every closing; they
  stand still with reduced motion.
- **Surfaces.** A card runs from `--bg-2` at one corner to `--bg-1`, and
  a window is `--bg-1` glass. Both have a crisp 1 px edge of `--line-2`
  and a faint lit top edge, which is what makes them stand off the canvas
  now that it is darker. Under a mouse the edge of a card brightens in the
  page's lead colors.
- **Grain.** `noise.svg`, a tile of SVG turbulence, lies over each page at
  24% opacity so that the gradients do not band *(tested)*. It is white
  and nothing else, so it is also a thin veil: the contrast figures above
  are given with it. It is a local file, so the content security policy
  needs nothing new for it.
- Interactive edges that carry meaning (the switch, focus rings) use
  `--text-3` or brighter: at least 3:1 against what is next to them.

## 3. Type

Two families, both open (SIL Open Font License 1.1), self-hosted as subsets
in `fonts/` with their license texts. No other font is loaded.

| Family | File | Used for |
| --- | --- | --- |
| **Geist** (variable, 400–700) | `fonts/geist-latin.woff2` | Display and text. |
| **JetBrains Mono** (variable, 400–700) | `fonts/jetbrains-mono-latin.woff2` | Code, terminal output, labels, numbers of sections. |

Display type is medium (500), never bold, with tight tracking and a line
height at or below 1. `font-display: swap`, with fallback faces whose
metrics are adjusted so that the swap does not move the layout.

| Step | Size | Used for |
| --- | --- | --- |
| `wordmark` | 27vw | Footer wordmark |
| `display` | `clamp(2.75rem, min(9vw, 15.5vh), 10.5rem)` | Home headline. It also follows the window's height, so that the headline and the buttons fit a short window. |
| `title-xl` | `clamp(2.5rem, 7.4vw, 8rem)` | Headline of every other page, closing headline |
| `title` | `clamp(2rem, 4.9vw, 4.75rem)` | Section headline (`h2`) |
| `heading` | `clamp(1.25rem, 1.7vw, 1.75rem)` | Card and column heading (`h3`) |
| `lead` | `clamp(1.125rem, 1.5vw, 1.5rem)` | Subheads, introductions |
| `body` | 1.0625rem (17 px) | Running text |
| `small` | 0.9375rem (15 px) | Notes, footer, text inside a small card |
| `label` | 0.8125rem (13 px), uppercase, mono, +0.08em | Eyebrows, metadata, tabs, buttons |
| `code` | 0.875rem mono (0.8125rem below 640 px and in the four steps) | Code, JSON, terminal |

Round 2 raised running text from 16 px to 17 px and the mono labels from
11 px and 12 px to 13 px, and gave the labels `--text-2` where they had
`--text-3`: no label is smaller than 12 px, and a label on the open canvas
is 10.9:1. A paragraph is three sentences at most and starts with its
point.

**A known limit** *(review)*. The steps from `lead` up are fluid: they
follow the window's width down to a floor in `rem`, so the browser's zoom
enlarges them late. By the tokens, from a window 1440 px wide: running
text, labels and code double at 200% zoom; a subhead and a card's heading
are twice their size at 250%, and a section headline at 500%; the
headline of a page (107 px to begin with) reaches 1.9 times at 500%, the
most a browser offers, and the home headline 1.7 times. WCAG 1.4.4 read
strictly asks every text to reach 200%. The oversized headlines of the
brief are kept as they are, and this is the price.

## 4. Space and layout

Base unit 4 px. Steps: `4 · 8 · 12 · 16 · 24 · 32 · 48 · 64 · 96 · 128 · 192`.

| Thing | Value |
| --- | --- |
| Page gutter | `clamp(1.25rem, 4vw, 4rem)` |
| Content width | at most 1680 px, centered |
| Section padding, top and bottom | `clamp(4rem, 6.5vw, 7rem)` |
| Inside a card | 24 px |
| Reading measure | at most 68 characters for running text |

Designed at 390 px, 768 px, 1440 px and 1920 px. Below 1024 px the
navigation is a full-screen sheet. The demo is pinned only in a window at
least 1024 px wide and 688 px tall, and only for a mouse; it is a tap on
the switch everywhere else. Nothing else on the site is pinned.

Round 2 took a quarter off the space between sections and made the first
screen of a deeper page 88% of the window's height at most, so that the
next section shows under it. No section leaves a window's height empty: a
block that enters from below takes its place in the layout from the start
and turns about its top edge, so a tall one never waits out of sight.

**A long page** (`/how-it-works/`, `/contracts/`, `/security/`,
`/quickstart/`) has a list of its sections *(tested)*. From 1280 px it is
a rail at the right of the sections, 216 px wide, that stays in the window
and marks the section being read. Below that it is one line under the bar,
"On this page" with the name of the section being read, that opens into
the list. The list drops over the page and moves nothing; taking a link
closes it and hands the keyboard to the section, and Escape closes it and
hands the keyboard back to the line *(tested, review)*. Both lists are
named "On this page": only one of them is ever shown.

**Two columns.** Where text stands beside a window of code, the shorter
of the two stays in the window while the taller passes (from 1280 px, in
a window at least 640 px tall). Before, a short text left a blank column
beside a long file: on `/contracts/` 608 px of it.

**Where a link lands** *(tested, review)*. A section that a link leads to
stops with its label 16 px below what stays at the top of the window: the
bar (`scroll-padding-top: 5rem`), and on a long page below 1280 px the bar
and the line under it (`7.5rem`). A section gives back the room above its
label (`scroll-margin-top: calc(1rem - var(--section))`). In a window
lower than 480 px the line under the bar does not follow the page, so
that two bars never take a third of the window. The section being read is
the last one that began above a line three tenths down the window, or, in
a low window, just under where a link lands one.

## 5. Shape

| Radius | Used for |
| --- | --- |
| 6 px | Chips, badges, inline code |
| 10 px | Buttons, tabs, the copy button |
| 18 px | Cards, windows |
| 999 px | The switch, the navigation marker, pills |

Borders are 1 px. Icons are drawn on a 24 px grid with a 1.5 px stroke.

## 6. Depth

The page is a space, not a sheet.

- **Windows.** Code blocks, the terminal and the response cards are
  *windows*: `--bg-1` glass with a lit top edge, a 1 px edge, and two
  shadows of `--shadow` (a tight one and a wide one). They enter by
  turning up about their top edge (12° about the x axis) inside a parent
  with `perspective`, and on a wide window some rest at a slight angle.
- **Tilt.** A card under a mouse leans toward the pointer: at most 7° on
  each axis *(tested: 8° at most)*, with a light that follows the pointer
  and an edge in the lead colors. It eases back when the pointer leaves.
  Off for touch, for reduced motion and in forced colors.
- **Layers.** Glows and hero objects carry a depth; `main.js` moves each at
  its own share of the scroll distance (parallax), with `transform` only.
- **Hero objects.** Each page has one, drawn with CSS 3D, and it leans with
  the pointer by at most 6°: the stations of a pipeline (`/how-it-works/`),
  contract cards stacked in space (`/contracts/`), a turning wireframe
  shield (`/security/`), two terminal windows (`/quickstart/`), three
  plates (`/status/`). The home page has the WebGL field.
- **The four steps** on `/how-it-works/`: contract, run, compare, exit
  code, one under the other along a line that fills as each step comes
  into the window, each with its words at the left and a window of real
  code or output at the right. Round 1 flew a camera through four stations
  in a pinned scene; it left a large empty panel under short steps, so
  round 2 replaced it with steps of their own height. The hero's pipeline
  keeps the idea of a path in space.

**The WebGL field** (`scene.js`):

- One strand is a triangle strip whose shape is computed in the vertex
  shader; the fragment shader gives it a soft edge, and blending adds
  light where strands meet, which reads as bloom without a second pass.
  Soft points drift in the same space.
- 60 strands; 34 on touch screens. Device pixel ratio is capped at 2, at
  1.5 on touch screens. If the first frames take too long, the canvas
  drops to ratio 1.
- It renders only while the hero or the demo is on screen and the tab is
  visible (`IntersectionObserver`, `visibilitychange`).
- **It is drawn off the page's thread.** Asking a browser for a WebGL
  context holds the calling thread until the GPU process answers, which
  took about half a second in a browser that had just started. So the page
  hands the canvas to a worker (`transferControlToOffscreen`), and the
  worker is `scene.js` again: one file, run in both places. The page
  sends the worker numbers only (the size, how far the page has scrolled,
  the pointer, the demo's mode, whether to run), and the worker answers
  with one of three words: `shown`, `hidden` or `none`. A browser
  that cannot draw from a worker draws in the page, as before.
- It follows the pointer with a small tilt and the scroll with a slow rise
  of the camera.
- **It is linked to the demo.** `home.js` announces each change of the
  switch (`briven:mode`), and the field answers: calm violet and cyan when
  *Healthy*; when *Regressed* a shock runs through it and one strand in
  six turns red and breaks into steps.
- **Fallback.** Under the canvas lies a still drawn in the page itself
  (an SVG of strands over the glows). It is what a visitor sees without
  WebGL, without scripts, or while the scene loads. With reduced motion
  the scene draws single frames, never a running animation: one on load
  and one when the demo is switched.
- It needs nothing new from the content security policy: shaders are
  strings compiled by the GPU driver, there is no texture and no `blob:`,
  and the worker is a file of the site, which `script-src 'self'` already
  allows (a policy without `worker-src` falls back to it). The script
  reads nothing back from the canvas *(tested)*.

## 7. Motion

Motion explains the story or confirms an action.

| Token | Value | Used for |
| --- | --- | --- |
| `--ease-out` | `cubic-bezier(0.16, 1, 0.3, 1)` | Entrances, hover, tilt |
| `--ease-in-out` | `cubic-bezier(0.65, 0.05, 0, 1)` | Wipes, the intro, the switch |

Durations: 150 ms press, 250 ms hover, 400 ms switch and tabs, 900 ms to
1100 ms a reveal. Stagger 80 ms.

1. **Only `transform`, its parts `translate`, `rotate` and `scale`, and
   `opacity` are animated or transitioned.** *(tested)* A change of color
   is two stacked layers cross-fading.
2. Text enters line by line from behind a mask. Windows rotate up from the
   floor. Cards rise and settle. Each thing enters once.
3. Above the fold nothing waits for a script: the navigation, the hero
   text and the glows enter with CSS animations.
4. **Between pages nothing is animated** *(tested)*. The site had the
   browser's cross-document view transition. While it ran, the bar was
   shown as a picture and its text went soft, so the last fix round took
   it out, with every `view-transition-name`. A page loads as pages do,
   and its `<main>` alone comes in, once: 450 ms, `--ease-out`, opacity
   0 to 1 and a rise of 12 px. On the home page it only fades: the demo
   is pinned to the window, and a `<main>` that moves would take that
   pin over and shift what the script measures. The bar, its backing and
   the grain never animate on navigation. `boot.js` sets the backing
   from the scroll position (`is-stuck` on `<html>`), so it is right at
   the first paint: it comes at once and fades only when it goes. There
   is no router.
5. One pinned scene on the site: the demo on the home page.
6. Smooth scrolling (Lenis) is on the home page only and eases wheel input
   only.

**`prefers-reduced-motion: reduce`**: no intro, no load animation, no
smooth scrolling, no pinning, no tilt, no parallax, no drifting glows, no
typing, no counting, no running WebGL animation. Everything is in its
final state from the first frame, and every control still works.

**Pause motion** *(tested, review)*. A visitor who has not asked the
system for reduced motion can still stop what moves by itself without
end (WCAG 2.2.2): the footer of every page has a box, *Pause motion*.
Twelve rules of the stylesheet loop (the glows, the objects of the
heroes, the scroll cue, the caret, the light on the switch), and each
reads `animation-play-state: var(--loops)`. `--loops` is `running` on
`html` and `paused` under `html.still`, a class that `main.js` sets
from the box, and under `html:has(.pause-box:checked)`, which needs no
script: so the box also works on the 404 page and with scripts off. With
scripts the ticker of the home page stops, the field draws one frame and
stands, and the choice is kept for the visit. What a visitor starts (the
demo, a tab, a tilt, a count) is not paused: it ends by itself. Under
reduced motion the box is not shown, because nothing is left to pause.

**No JavaScript**: the same final state. States that hide something exist
only under classes that `boot.js` sets *(tested)*, and `boot.js` removes
them again if `main.js` has not started after four seconds.

**No custom cursor.** The system cursor is never hidden or replaced.
Links, buttons, the line that opens a question or a file (`summary`) and
the two words beside the switch use `cursor: pointer`; those are the only
`cursor` declarations in the stylesheet *(tested)*, and
no script names a cursor. Hover feedback is on the element: a lift, a
glow, an edge in the lead colors, an underline, a tilt. No button is
magnetic.

## 8. Content security policy

Every page that runs scripts has this policy *(tested)*, and no page
loosens it:

```
default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'
```

- Feedback round 2 added nothing to it. A copy button copies text that is
  on the page, so the contracts page holds seven contract files whole
  instead of fetching them: fetching would need `connect-src`. The files
  are plain text in the page, colored by `main.js` when one is opened,
  with `createElement` and `textContent` and no HTML from a string.
  The choice of a system in a code tab is kept in session storage, which
  no directive governs; so is, since the review, whether the visitor
  paused the motion.
- Feedback round 1 added nothing to it. The WebGL scene needs no `blob:`,
  no `data:` and no `'unsafe-eval'`; its worker is the site's own
  `scene.js`, which `script-src 'self'` covers; the grain and the tab
  icon are files of the site; the view transitions it had then were CSS.
- A policy in a `meta` element binds the page, not a worker: a worker
  takes its policy from the HTTP headers of its own file, and this site
  sends none. So the worker is held by what the file does, not by the
  policy: `scene.js` names no address and calls nothing that sends
  *(tested, with the other scripts)*. Sending the same policy as an HTTP
  header would bind the worker too; that is a setting of the host, not a
  file of this site.
- `style-src 'self'` refuses a `style` attribute in a page. No page has
  one *(tested)*: a line number is written as `data-n` and drawn by the
  stylesheet, and what a script changes it changes through the element's
  `style` object, which the policy allows.
- `404.html` runs no script, so its policy has no `script-src` at all:
  `default-src 'none'` refuses every script there. The price: on the 404
  page the navigation is plain links on a small screen (no menu sheet),
  and nothing tilts or counts.
- A `<meta>` policy cannot set `frame-ancestors`; that needs a header from
  the host, which is not part of this repository.

## 9. Components

**Navigation.** The same markup on every page *(tested)*. Fixed, 64 px
tall, glass over the page once it has scrolled, which `boot.js` says
before the first paint *(tested)*. Logo left, to `/`. Five
page links in `label` style; the link of the current page has
`aria-current="page"` and stands on a pill in the lead colors. GitHub
right. Below 1024 px the links are a full-screen sheet behind a `Menu`
button (`aria-expanded`, the rest of the page inert, Escape closes it and
returns focus): numbered links in display type that rise one after
another, and the sheet lifts away when it closes. Opening it moves focus
to its first link, because the links stand before the button in the
document. The button is named by the word it shows, `Menu` or `Close`:
the other word is hidden from assistive technology too *(tested,
review)*. The two buttons of the bar are 44 px tall.

**Footer.** The same on every page *(tested)*. Three columns of links,
each a list under a title: *Product* (the pages and the questions),
*Resources* (the README, the contract format, the result format, run
history, the GitHub Action, the comparison with other tools, the security
policy, the form for reporting a vulnerability) and *Project* (GitHub,
Status, the roadmap, contributing, the two licenses). Every link leads to
a file or a heading that the repository has *(tested)*; it has no changelog
and no release, so the footer links none. Beside the columns: the license,
what the site keeps in the browser, and the box that pauses motion
(section 7): a real checkbox, see-through over a drawn one of 18 px, in a
label that is its name and a target 36 px tall *(tested)*. Under them the
wordmark `BRIVEN`, as wide as the page.

**Button.** 48 px tall (44 px in the bar), radius 10 px, `label` type. Primary: the lead
gradient under `--bg` text, with a glow of the lead colors below it that
grows on hover. Secondary: glass with a 1 px edge. Hover lifts by 2 px;
press scales to 0.97. Focus: 2 px `--lead-b` outline, 3 px offset.

**Section header.** A number in the lead gradient (`02`), the count
(`/04`) and the section's name in `label` style, then the `h2`. At the
end of the label stands the section's **mark**: a `#` in a 28 px box
inside a 44 px target, a link to the section itself *(tested)*. Clicking it
goes there and copies the address, and "Link copied" shows under it for
1600 ms. The mark is a drawing, and the link's name is "Link to this
section" with the section's name. Every heading of every page has an `id`
*(tested)*, so any of them can be linked to.

**Window.** See Depth. A bar with three dots and a title in `label` style.
A line that is longer than its window goes on in the next row, under its
own indentation: nothing is cut off and nothing scrolls sideways. A word
that is longer than a row, such as the address in `git clone` on a narrow
phone, breaks where the row ends; until round 2's last pass it ran out
of the window and was cut off there. A title breaks between words. Where
its longest word does not fit beside a button, the button goes under it.

**Copy button.** On the home page, the contracts page and the quickstart.
It reads `Copy` (or `Copy JSON` on a contract's card) and, for 1600 ms
after a copy, `Copied` with a check, while a polite live region at the end
of the main region says so. Its name starts with the word on it and says
what is copied, and no two on a page have the same name *(tested)*. It
copies the code of the window it stands in, or the block it names with
`data-from`; the words it shows and says are on the page, not in the
script *(tested)*. Where the browser refuses the clipboard, or has none,
the live region says so for six seconds in words the page holds, and the
text is left selected for the keyboard, in a file that is opened first.
For the mark of a section it says that the address is in the address
bar. One line says every copy and one timer empties it *(tested,
review)*.

**Command block** (home, first screen). The install commands, the first
four lines of the README's quickstart *(tested)*, in a window with a tab
for each kind of system and a copy button, beside the headline's
subhead. Under the subhead two buttons, *Get started* (to the quickstart)
and *View on GitHub*, and one line of facts: open source, Rust CLI, runs
locally, MIT OR Apache-2.0.

**When to use it** (home). Four small cards, each one situation and a link
to the page that says more, and one line on when Briven is not the tool.

**Questions** (home, `/#faq`, linked from every footer). Seven questions,
each a `details` element with its `summary`, so they open without a
script *(tested)*; a plus that turns to a minus. The answers say what the
repository's documents say, with what they concede *(tested)*, and each
ends in a link to the page that has the rest.

**Exit codes** (`/how-it-works/`, `/quickstart/`). The same four rows on
both pages *(tested)*: the code as a large figure (green for 0, red for 1,
no color for 2 and 3), the name the README gives it, what it means, and
beside that what a CI job does with it.

**Contract card** (`/contracts/`). As before, and now with two actions:
*Copy JSON*, which copies the whole file, and *View on GitHub*, which
leads to it. Under each pack's cards its files open one by one
(`details`), each whole *(tested)*; one is explained line by line
instead. *Write your own* shows the smallest contract that checks
something, which is in no file of the repository: the tests run it and the
two commands under it with the real binary *(tested)*.

**Troubleshooting** (`/quickstart/`). A list of what a visitor sees and
what to do about it, nine rows. Every message it quotes is one the README
quotes *(tested)*.

**Code from a file.** A block that shows lines of a file of the repository
holds exactly those lines *(tested)*, with the number each has in the file
(`data-n`, drawn by the stylesheet).

**Response card, status badge, switch, rolling number, terminal.** The
badge stays green in both states, the switch is a `button` with
`role="switch"`, the amount's last digit rolls and turns red, and the
terminal types the command and prints the output that the page already
holds. The script holds no command and no output. *(tested)* Once the
stage is seen, the command is typed and the answers arrive by themselves,
so no card and no terminal stands empty while the stage comes in
*(tested)*. Where the stage is pinned, the scroll moves the three beats of
the story on, over 1.7 windows of scrolling (round 2 took a quarter off).

**Annotated code** (`/contracts/`). The file's text, unchanged *(tested)*,
with notes beside it that name the lines they explain; pointing at a note
lights its lines.

**Teaser card** (home). A tilt card in the colors of the page it leads to.

**Statistic.** A number that counts up once, a `label`, one line of text.
Only numbers that the repository backs *(tested)*. A number that is a
name, such as a port, stands still. A number and its unit are two words.
Six of them stand in one row only from 1760 px, where each has room for
its unit beside the rail of a long page; below that in two rows of three
*(tested, review)*.

**Tabs.** `role="tablist"`, arrow keys, one tab stop. Without scripts both
panels are shown, each under its heading or the title of its window. The
tabs for the two kinds of system, on the home page and in the quickstart,
move together and start on the visitor's own system; a choice is kept in
session storage (`briven:os`) until the tab of the browser is closed
*(tested)*.

**Scroll cue.** A pill at the foot of the home page's first screen, in a
window at least 1024 px wide and 800 px tall, on a surface of its own so
that its small type keeps its contrast over the scene. It fades as the
page moves, and faded out it is hidden from the keyboard as well
*(tested, review)*.

**Intro.** First visit, home page only: the canvas covers the page, the
wordmark's letters rise, the cover lifts. Under 1.2 s, CSS only, and it
takes no click while it covers the page. It ends at once when the visitor
presses a key, clicks, taps or scrolls *(tested)*. A flag in local storage
(`briven:intro`) skips it afterwards. That flag, the choice of a system
in a code tab (`briven:os`) and whether the motion is paused
(`briven:still`) are the three things the site keeps in a browser
*(tested)*, the last two for the visit only, and the footer of every page
says so.

**Forced colors** *(tested, review)*. A system that forces its own colors
takes every background away. What a background alone showed is drawn
again in the system's colors: the page the visitor is on and the tab that
is picked (`Highlight`), the thumb of the switch, the plus of a question,
the check of the box. Gradient text is plain text, the section being read
is underlined in the list, and the field is not drawn.

## 10. Voice

Short declarative sentences. Say what was checked, by whom and when. Every
command and every line of output is copied from the repository. No "trusted
by", no testimonial, no logo wall, no user count, no price, no superlative.
Where something has not been run, the page says so.
