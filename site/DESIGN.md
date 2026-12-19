# Briven site design system

Everything in `site/` follows this file. Change it first, then the code.
Values that a test checks are marked *(tested)*; the tests are in
`crates/cli/tests/site.rs`.

This is the second version. Feedback round 1 (2026-12-19) replaced the
single near-black page with one rationed accent by a multi-page site with
depth and a full family of colors, and removed the custom cursor.

## 0. Plan

**Pages.** Static HTML, folder-style URLs, no build step, no router.

| URL | File | Lead colors | Its reason to exist |
| --- | --- | --- | --- |
| `/` | `index.html` | violet → cyan | The hook: the headline, the 3D signal field, the interactive demo, and a teaser for each deeper page. A trailer. |
| `/how-it-works/` | `how-it-works/index.html` | cyan → teal | The whole story, contract → run → compare → exit code, as a walk through four stations; then the contract format, exit codes and run history. |
| `/contracts/` | `contracts/index.html` | amber → pink | The two contract packs with their real JSON, annotated, and the one Stripe test-mode run. |
| `/security/` | `security/index.html` | teal → blue | What has to be true before a request leaves the machine, and what a result can never contain. Calm. |
| `/quickstart/` | `quickstart/index.html` | pink → violet | Install, first run, the regression, the GitHub Action. Copy buttons. |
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
buffers: `scene.js` is 23,643 bytes of the site's own code, with no license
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

**Palette.** A deep indigo base, six accents, and green and red kept for
*passed* and *regressed*. Hex values in section 2.

**Files.**

```
site/
  index.html  404.html
  how-it-works/index.html  contracts/index.html  security/index.html
  quickstart/index.html    status/index.html
  styles.css      one stylesheet for every page
  boot.js         before first paint: motion classes, intro flag, failsafe
  main.js         every page but 404: menu, reveals, tilt, parallax, the walk, tabs, copy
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
| Home | `boot.js`, the three libraries, `main.js`, `home.js`, `scene.js` | 206,601 |
| Every other page | `boot.js`, `main.js` | 22,087 |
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

| Token | Value | Role |
| --- | --- | --- |
| `--bg` | `#080a1c` | Canvas: deep indigo, never flat black. |
| `--bg-1` | `#0e1128` | Raised surface: cards, windows. |
| `--bg-2` | `#161a3a` | Second step: wells, chips, hover fill. |
| `--line` | `#222850` | Hairline. Decorative. |
| `--line-2` | `#343c72` | Stronger hairline. Decorative. |
| `--shadow` | `#02030b` | The color of shadows. Never under text. |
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
| `--ok-wash` | `#183236` | Green at 16% on `--bg-1`: badge fill. |
| `--bad-wash` | `#351e34` | Red at 16% on `--bg-1`: failing line, switch when on. |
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
| `--text` | 18.08 | 17.13 | 15.57 | 12.50 | 13.96 |
| `--text-2` | 10.75 | 10.19 | 9.26 | 7.43 | 8.30 |
| `--text-3` | 6.59 | 6.25 | 5.68 | 4.56 | 5.09 |
| `--violet` | 7.21 | 6.83 | 6.21 | | |
| `--blue` | 8.13 | 7.71 | 7.01 | | |
| `--cyan` | 10.85 | 10.29 | 9.35 | | |
| `--teal` | 10.54 | 9.99 | 9.08 | | |
| `--pink` | 7.63 | 7.23 | 6.57 | | |
| `--amber` | 10.64 | 10.08 | 9.16 | | |
| `--ok` | 11.26 | 10.67 | 9.70 | 7.78 | |
| `--bad` | 6.72 | 6.37 | 5.79 | | 5.19 |

`--bg` as text on an accent, as on a filled button or the navigation
marker, is 6.72 or more. `--line-2` on `--bg` is 1.90, which is why no text
has the color of a hairline.

Gradients are measured along their whole length, at eleven points
*(tested)*. As text on the surface with the least contrast (`--bg-2`), and
as a fill under `--bg` text:

| Pair | Gradient text, lowest | `--bg` text on the gradient, lowest |
| --- | --- | --- |
| violet → cyan | 6.21 | 7.21 |
| cyan → teal | 9.08 | 10.54 |
| amber → pink | 6.57 | 7.63 |
| teal → blue | 7.01 | 8.13 |
| pink → violet | 6.18 | 7.18 |
| blue → violet | 6.21 | 7.21 |

**Glows.** A glow is a circle of a deeper color that fades to nothing at
its rim, and text stands on it without a panel. Where a glow is strongest,
the canvas under the text is a mix of the glow's color and `--bg`. How
strong that is: the share of the color at the middle of the circle (86% for
the strongest of the three) times the opacity of the glow *(tested, with
these numbers)*:

| Kind | Strength | Where |
| --- | --- | --- |
| hero | 0.602 | Behind the first screen of a page. |
| low | 0.361 | Behind a section that holds small text on the open canvas; the 404 page. |
| side | 0.292 | At the edge of a section. |

Two rules follow, and both are tested for every glow color:

- **R1.** `--text` and `--text-2` keep 4.5:1 on the strongest hero glow.
- **R2.** `--text-3` keeps 4.5:1 on a low and on a side glow. It does not on
  a hero glow, so on a first screen `--text-3` stands only on a surface
  (a card, a window, the bar), never on the open canvas.

| Glow color | `--text`, hero | `--text-2`, hero | `--text-3`, hero | `--text-3`, low | `--text-3`, side |
| --- | --- | --- | --- | --- | --- |
| `--violet-deep` | 9.32 | 5.54 | 3.40 (not used) | 4.73 | 5.14 |
| `--blue-deep` | 8.98 | 5.34 | 3.27 (not used) | 4.62 | 5.04 |
| `--cyan-deep` | 8.94 | 5.31 | 3.26 (not used) | 4.62 | 5.05 |
| `--teal-deep` | 8.87 | 5.28 | 3.24 (not used) | 4.61 | 5.04 |
| `--pink-deep` | 8.62 | 5.12 | 3.14 (not used) | 4.62 | 5.08 |
| `--amber-deep` | 8.77 | 5.21 | 3.20 (not used) | 4.63 | 5.08 |

The same colors light a corner of a card, at 30% at most: `--text-3` on
`--bg-1` under such a light is 4.66 or more *(tested)*. The sheet of the
menu is lit at 56%, below a hero glow, and its small text is `--text-2`
(5.50 or more).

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
- **Glows drift** slowly behind every hero and behind key sections; they
  stand still with reduced motion.
- **Grain.** `noise.svg`, a tile of SVG turbulence, lies over each page at
  low opacity so that the gradients do not band. It is a local file, so
  the content security policy needs nothing new for it.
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
| `body` | 1rem | Running text |
| `small` | 0.875rem | Notes, footer |
| `label` | 0.75rem, uppercase, mono, +0.08em | Eyebrows, metadata, tabs, buttons |
| `code` | 0.875rem mono (0.8125rem below 640 px) | Code, JSON, terminal |

## 4. Space and layout

Base unit 4 px. Steps: `4 · 8 · 12 · 16 · 24 · 32 · 48 · 64 · 96 · 128 · 192`.

| Thing | Value |
| --- | --- |
| Page gutter | `clamp(1.25rem, 4vw, 4rem)` |
| Content width | at most 1680 px, centered |
| Section padding, top and bottom | `clamp(5rem, 8.5vw, 9.5rem)` |
| Inside a card | 24 px |
| Reading measure | at most 62 characters for running text |

Designed at 390 px, 768 px, 1440 px and 1920 px. Below 1024 px the
navigation is a full-screen sheet. The demo is pinned, and the walk on
`/how-it-works/` flies, only in a window at least 1024 px wide and 688 px
tall; the demo is pinned only for a mouse, and is a tap on the switch
everywhere else.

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
  rotating up from the floor (16° about the x axis) inside a parent with
  `perspective`, and on a wide window some rest at a slight angle.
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
- **The walk** on `/how-it-works/`: four stations stand one behind the
  other along the z axis over a floor of lines, and scrolling moves the
  camera from one to the next. The camera always rests at a station: past
  the middle between two it moves on to the next, so no scroll position
  leaves two stations half shown. The station at the camera is flat and
  sharp; the ones behind it are hazed panels that show only their number
  and name. Without the space for it (narrow, short, reduced motion, no
  script) the stations are four cards in a column.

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
| `--ease-in-out` | `cubic-bezier(0.65, 0.05, 0, 1)` | Wipes, the intro, the switch, the walk |

Durations: 150 ms press, 250 ms hover, 400 ms switch and tabs, 900 ms to
1100 ms a reveal and a move of the walk. Stagger 80 ms.

1. **Only `transform`, its parts `translate`, `rotate` and `scale`, and
   `opacity` are animated or transitioned.** *(tested)* A change of color
   is two stacked layers cross-fading.
2. Text enters line by line from behind a mask. Windows rotate up from the
   floor. Cards rise and settle. Each thing enters once.
3. Above the fold nothing waits for a script: the navigation, the hero
   text and the glows enter with CSS animations.
4. **Between pages** the browser's cross-document view transition is on
   (`@view-transition { navigation: auto; }`) *(tested)*: the old page
   sinks back and fades, the new one rises, and three parts keep their
   place under names of their own: the bar's background (`nav-back`), the
   bar (`nav`) and the marker of the current page (`nav-marker`), which
   slides to the new page's link. Browsers without it navigate as usual.
   There is no router.
5. One pinned scene on the site: the demo on the home page.
6. Smooth scrolling (Lenis) is on the home page only and eases wheel input
   only.

**`prefers-reduced-motion: reduce`**: no intro, no view transition, no
smooth scrolling, no pinning, no tilt, no parallax, no drifting glows, no
typing, no counting, no walk, no running WebGL animation. Everything is in
its final state from the first frame, and every control still works.

**No JavaScript**: the same final state. States that hide something exist
only under classes that `boot.js` sets *(tested)*, and `boot.js` removes
them again if `main.js` has not started after four seconds.

**No custom cursor.** The system cursor is never hidden or replaced.
Links, buttons and the two words beside the switch use `cursor: pointer`;
those are the only `cursor` declarations in the stylesheet *(tested)*, and
no script names a cursor. Hover feedback is on the element: a lift, a
glow, an edge in the lead colors, an underline, a tilt. No button is
magnetic.

## 8. Content security policy

Every page that runs scripts has this policy *(tested)*, and no page
loosens it:

```
default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'
```

- Feedback round 1 added nothing to it. The WebGL scene needs no `blob:`,
  no `data:` and no `'unsafe-eval'`; its worker is the site's own
  `scene.js`, which `script-src 'self'` covers; the grain and the tab
  icon are files of the site; view transitions are CSS.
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
tall, glass over the page once it has scrolled. Logo left, to `/`. Five
page links in `label` style; the link of the current page has
`aria-current="page"` and stands on a pill in the lead colors. GitHub
right. Below 1024 px the links are a full-screen sheet behind a `Menu`
button (`aria-expanded`, the rest of the page inert, Escape closes it and
returns focus): numbered links in display type that rise one after
another, and the sheet lifts away when it closes. Opening it moves focus
to its first link, because the links stand before the button in the
document. The two buttons of the bar are 44 px tall.

**Footer.** The same on every page *(tested)*: the page links, the license,
what the site stores, and the wordmark `BRIVEN` as wide as the page.

**Button.** 48 px tall (44 px in the bar), radius 10 px, `label` type. Primary: the lead
gradient under `--bg` text, with a glow of the lead colors below it that
grows on hover. Secondary: glass with a 1 px edge. Hover lifts by 2 px;
press scales to 0.97. Focus: 2 px `--lead-b` outline, 3 px offset.

**Section header.** A number in the lead gradient (`02`), the count
(`/04`) and the section's name in `label` style, then the `h2`.

**Window.** See Depth. A bar with three dots and a title in `label` style.
On the quickstart, a `Copy` button that reads `Copied` with a check for
1600 ms while a polite live region says so. A line that is longer than its
window goes on in the next row, under its own indentation: nothing is cut
off and nothing scrolls sideways.

**Code from a file.** A block that shows lines of a file of the repository
holds exactly those lines *(tested)*, with the number each has in the file
(`data-n`, drawn by the stylesheet).

**Response card, status badge, switch, rolling number, terminal.** The
badge stays green in both states, the switch is a `button` with
`role="switch"`, the amount's last digit rolls and turns red, and the
terminal types the command and prints the output that the page already
holds. The script holds no command and no output. *(tested)*

**Annotated code** (`/contracts/`). The file's text, unchanged *(tested)*,
with notes beside it that name the lines they explain; pointing at a note
lights its lines.

**Teaser card** (home). A tilt card in the colors of the page it leads to.

**Statistic.** A number that counts up once, a `label`, one line of text.
Only numbers that the repository backs *(tested)*. A number that is a
name, such as a port, stands still.

**Tabs.** `role="tablist"`, arrow keys, one tab stop. Without scripts both
panels are shown, each under its heading.

**Scroll cue.** A pill at the foot of the home page's first screen, on a
surface of its own so that its small type keeps its contrast over the
scene.

**Intro.** First visit, home page only: the canvas covers the page, the
wordmark's letters rise, the cover lifts. Under 1.2 s, CSS only. A flag in
local storage (`briven:intro`) skips it afterwards; nothing else is stored.

## 10. Voice

Short declarative sentences. Say what was checked, by whom and when. Every
command and every line of output is copied from the repository. No "trusted
by", no testimonial, no logo wall, no user count, no price, no superlative.
Where something has not been run, the page says so.
