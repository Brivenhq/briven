//! The site in `site/` is static files that need no build: seven pages, one
//! stylesheet, four scripts of the site's own, and three scripts and two
//! fonts of other projects.
//!
//! These tests hold the folder to what `site/README.md` and `site/DESIGN.md`
//! say about it. Every page has the same navigation and footer. The pages
//! load nothing but their own files, under a content security policy that
//! would refuse anything else. They are well formed and can be used without
//! sight or a mouse. Their colors keep enough contrast, also where a glow
//! lies under the text. Motion changes only `transform`, `opacity` and the
//! three properties that are a transform's parts, and stops when the visitor
//! asks. The pointer is the system's own. The files of other projects are
//! the bytes their authors published. Links lead somewhere. And what the
//! pages say about Briven is what the README, the contracts, the mock and
//! the `briven` binary say.
//!
//! Nothing here starts a browser, so how the pages look and move is not
//! tested: `site/README.md` says how that was checked.

use briven_mock::Mode;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// A page of the site.
struct Page {
    /// Its file, from `site/`.
    file: &'static str,
    /// Its address on the site, which is also how its links are written. The
    /// 404 page has none: a host shows it for any address without a page.
    url: Option<&'static str>,
    /// The class on its root element, which gives the page its lead colors.
    theme: &'static str,
}

/// The pages. A folder with an `index.html` is served at the folder's name,
/// so no address ends in `.html`.
const PAGES: [Page; 7] = [
    Page {
        file: "index.html",
        url: Some("/"),
        theme: "t-home",
    },
    Page {
        file: "how-it-works/index.html",
        url: Some("/how-it-works/"),
        theme: "t-how",
    },
    Page {
        file: "contracts/index.html",
        url: Some("/contracts/"),
        theme: "t-contracts",
    },
    Page {
        file: "security/index.html",
        url: Some("/security/"),
        theme: "t-security",
    },
    Page {
        file: "quickstart/index.html",
        url: Some("/quickstart/"),
        theme: "t-quickstart",
    },
    Page {
        file: "status/index.html",
        url: Some("/status/"),
        theme: "t-status",
    },
    Page {
        file: "404.html",
        url: None,
        theme: "t-home",
    },
];

const HOME: &str = "index.html";
const NOT_FOUND: &str = "404.html";

/// The links of the navigation bar, in their order: what each reads and
/// where it leads. The logo leads to the home page.
const NAVIGATION: [(&str, &str); 5] = [
    ("How it works", "/how-it-works/"),
    ("Contracts", "/contracts/"),
    ("Security", "/security/"),
    ("Quickstart", "/quickstart/"),
    ("Status", "/status/"),
];

/// Where the site is served. Only `canonical` and `og:url` name it.
const ORIGIN: &str = "https://briven.dev";
const REPOSITORY: &str = "https://github.com/brivenhq/briven";
const EXAMPLE: &str = "examples/invoice.contract.json";

/// The columns of the footer, in their order: each one's title, and what
/// its links read and where they lead. A link that starts with `blob/` is a
/// file of the repository as GitHub shows it; the test of the links checks
/// that the file, and the heading if the link names one, is there.
const FOOTER: [(&str, &[(&str, &str)]); 3] = [
    (
        "Product",
        &[
            ("Home", "/"),
            ("How it works", "/how-it-works/"),
            ("Contracts", "/contracts/"),
            ("Security", "/security/"),
            ("Quickstart", "/quickstart/"),
            ("FAQ", "/#faq"),
        ],
    ),
    (
        "Resources",
        &[
            ("README", "blob/main/README.md"),
            (
                "Contract format",
                "blob/main/README.md#contract-format-v2-summary",
            ),
            ("Result format", "blob/main/docs/result-format.md"),
            ("Run history", "blob/main/docs/history.md"),
            ("GitHub Action", "blob/main/action/README.md"),
            (
                "Comparison with other tools",
                "blob/main/docs/differentiation.md",
            ),
            ("Security policy", "blob/main/SECURITY.md"),
            ("Report a vulnerability", "security/advisories/new"),
        ],
    ),
    (
        "Project",
        &[
            ("GitHub", ""),
            ("Status", "/status/"),
            ("Roadmap", "blob/main/docs/ROADMAP.md"),
            ("Contributing", "blob/main/CONTRIBUTING.md"),
            ("MIT license", "blob/main/LICENSE-MIT"),
            ("Apache License 2.0", "blob/main/LICENSE-APACHE"),
        ],
    ),
];

/// The pages with more sections than a screen shows at once. Each has a
/// list of its sections: a rail beside them on a wide window, and a list
/// that opens under the bar on a narrow one.
const LONG_PAGES: [&str; 4] = [
    "how-it-works/index.html",
    "contracts/index.html",
    "security/index.html",
    "quickstart/index.html",
];

/// The pages with a button that copies: commands on the home page and in
/// the quickstart, and contracts on the contracts page.
const COPY_PAGES: [&str; 3] = [
    "index.html",
    "contracts/index.html",
    "quickstart/index.html",
];

/// What the box in every footer is called.
const PAUSE_NAME: &str = "Pause motion";

/// The pages with tabs for the two kinds of system, and the id of the first
/// tab's panel on each.
const TAB_PAGES: [&str; 2] = ["index.html", "quickstart/index.html"];

/// What the pages say about what they keep in the browser. Every page says
/// it, in its footer.
const KEPT_IN_THE_BROWSER: &str = "This site sets no cookies, runs no analytics and loads nothing \
     from other sites: its scripts and fonts are served from this site. It keeps three notes in \
     your browser and sends them nowhere: a flag in local storage, so that the intro on the \
     home page plays once, and in session storage, until you close the tab, the system you \
     picked in a code tab and whether you paused the motion.";

/// Every file of the site, by its path from `site/`. A new file fails a test
/// until this list has it.
const FILES: &[&str] = &[
    "404.html",
    "DESIGN.md",
    "README.md",
    "boot.js",
    "contracts/index.html",
    "favicon.svg",
    "fonts/OFL-Geist.txt",
    "fonts/OFL-JetBrainsMono.txt",
    "fonts/README.md",
    "fonts/geist-latin.woff2",
    "fonts/jetbrains-mono-latin.woff2",
    "home.js",
    "how-it-works/index.html",
    "index.html",
    "main.js",
    "noise.svg",
    "quickstart/index.html",
    "scene.js",
    "security/index.html",
    "status/index.html",
    "styles.css",
    "vendor/LICENSE-gsap.txt",
    "vendor/LICENSE-lenis.txt",
    "vendor/README.md",
    "vendor/ScrollTrigger.min.js",
    "vendor/gsap.min.js",
    "vendor/lenis.min.js",
];

/// A page that runs scripts runs only the site's own.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
     font-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'";

/// The 404 page has no script, and its policy allows none.
const NOT_FOUND_POLICY: &str = "default-src 'none'; style-src 'self'; font-src 'self'; \
     img-src 'self'; base-uri 'none'; form-action 'none'";

/// The scripts of the home page in the order it loads them, and whether each
/// waits for the document (`defer`). It is the one page with the demo and
/// the WebGL scene, so the one page that loads the three libraries.
const HOME_SCRIPTS: [(&str, bool); 7] = [
    ("/boot.js", false),
    ("/vendor/gsap.min.js", true),
    ("/vendor/ScrollTrigger.min.js", true),
    ("/vendor/lenis.min.js", true),
    ("/main.js", true),
    ("/home.js", true),
    ("/scene.js", true),
];

/// The scripts of every other page but the 404 page, which has none.
const PAGE_SCRIPTS: [(&str, bool); 2] = [("/boot.js", false), ("/main.js", true)];

/// The scripts that the site's authors wrote.
const OWN_SCRIPTS: [&str; 4] = ["boot.js", "main.js", "home.js", "scene.js"];

/// How many bytes of JavaScript a page may load, before compression: the
/// home page, and every other page.
const HOME_SCRIPT_BYTES: usize = 350_000;
const PAGE_SCRIPT_BYTES: usize = 150_000;

/// Every element a page may use. An image, a frame, a form, an inline style
/// sheet or an embedded object is not among them, so adding one fails a test
/// until this list says so. The one `input` is the box in the footer that
/// pauses motion, which a test holds to exactly that.
const ELEMENTS: &[&str] = &[
    "a",
    "body",
    "button",
    "canvas",
    "circle",
    "code",
    "dd",
    "defs",
    "details",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "g",
    "h1",
    "h2",
    "h3",
    "h4",
    "head",
    "header",
    "html",
    "input",
    "label",
    "li",
    "linearGradient",
    "link",
    "main",
    "meta",
    "nav",
    "ol",
    "p",
    "path",
    "pre",
    "rect",
    "script",
    "section",
    "span",
    "stop",
    "strong",
    "summary",
    "svg",
    "text",
    "title",
    "ul",
];

/// Elements without content and without a closing tag.
const VOID: [&str; 3] = ["input", "link", "meta"];

/// What a drawing is made of. These stand inside `svg` and nowhere else, and
/// nothing else stands inside `svg`.
const DRAWING: [&str; 8] = [
    "circle",
    "defs",
    "g",
    "linearGradient",
    "path",
    "rect",
    "stop",
    "text",
];

/// Elements that may stand inside a paragraph, a heading, a link or a button.
/// A box and its label are phrasing too; neither may stand in a link or in a
/// button, which the reading of a page checks.
const PHRASING: [&str; 7] = ["a", "code", "input", "label", "span", "strong", "svg"];

/// Elements that hold text and phrasing elements only.
const TEXT_LEVEL: [&str; 16] = [
    "a",
    "button",
    "code",
    "dd",
    "dt",
    "figcaption",
    "h1",
    "h2",
    "h3",
    "h4",
    "label",
    "p",
    "pre",
    "span",
    "strong",
    "summary",
];

/// Every attribute a page may use. `style` and the `on...` handlers are not
/// among them.
const ATTRIBUTES: &[&str] = &[
    "aria-checked",
    "aria-controls",
    "aria-current",
    "aria-expanded",
    "aria-hidden",
    "aria-label",
    "aria-labelledby",
    "aria-live",
    "aria-selected",
    "as",
    "charset",
    "class",
    "content",
    "crossorigin",
    "cx",
    "cy",
    "d",
    "data-depth",
    "data-done",
    "data-failed",
    "data-failed-link",
    "data-file",
    "data-fixed",
    "data-from",
    "data-lenis-prevent",
    "data-lines",
    "data-mode",
    "data-n",
    "data-note",
    "data-os",
    "data-page",
    "data-reveal",
    "data-side",
    "data-state",
    "data-step",
    "data-tilt",
    "data-whole",
    "data-written",
    "defer",
    "gradientUnits",
    "height",
    "href",
    "http-equiv",
    "id",
    "lang",
    "name",
    "offset",
    "preserveAspectRatio",
    "property",
    "r",
    "rel",
    "role",
    "rx",
    "src",
    "stroke",
    "tabindex",
    "text-anchor",
    "type",
    "viewBox",
    "width",
    "x",
    "x1",
    "x2",
    "y",
    "y1",
    "y2",
];

/// The colors of text.
const TEXT_COLORS: [&str; 3] = ["text", "text-2", "text-3"];

/// The surfaces that text stands on.
const SURFACES: [&str; 3] = ["bg", "bg-1", "bg-2"];

/// The accents. Each has a deeper color of its own that only glows have.
const ACCENTS: [&str; 6] = ["violet", "blue", "cyan", "teal", "pink", "amber"];

/// The two colors with a meaning: passed and regressed. Each has a wash.
const SIGNALS: [&str; 2] = ["ok", "bad"];

/// Colors of hairlines and shadows. They carry no text and no meaning of
/// their own.
const DECORATIVE: [&str; 3] = ["line", "line-2", "shadow"];

/// The properties that a theme sets: three lead colors and three glows.
const THEME_PROPERTIES: [&str; 6] = ["lead-a", "lead-b", "lead-c", "glow-a", "glow-b", "glow-c"];

/// What each theme sets them to: the names of palette colors. The 404 page
/// has the home page's theme, and "Status" has one of its own.
const THEMES: [(&str, [&str; 6]); 6] = [
    (
        "t-home",
        [
            "violet",
            "cyan",
            "pink",
            "violet-deep",
            "cyan-deep",
            "pink-deep",
        ],
    ),
    (
        "t-how",
        [
            "cyan",
            "teal",
            "blue",
            "cyan-deep",
            "teal-deep",
            "blue-deep",
        ],
    ),
    (
        "t-contracts",
        [
            "amber",
            "pink",
            "violet",
            "amber-deep",
            "pink-deep",
            "violet-deep",
        ],
    ),
    (
        "t-security",
        [
            "teal",
            "blue",
            "cyan",
            "teal-deep",
            "blue-deep",
            "cyan-deep",
        ],
    ),
    (
        "t-quickstart",
        [
            "pink",
            "violet",
            "blue",
            "pink-deep",
            "violet-deep",
            "blue-deep",
        ],
    ),
    (
        "t-status",
        [
            "blue",
            "violet",
            "cyan",
            "blue-deep",
            "violet-deep",
            "cyan-deep",
        ],
    ),
];

/// Custom properties that a rule sets for the rules below it, and the
/// selectors that may set each.
const LOCAL_PROPERTIES: [(&str, &[&str]); 3] = [
    ("hang", &[".l, .r", ".h2", ".h4", ".h6", ".h8", ".h9"]),
    // How much of that a row uses: all of it, and at most six columns on a
    // narrow screen.
    ("in", &[".l, .r", ".l, .r"]),
    (
        "loops",
        &["html", "html.still", "html:has(.pause-box:checked)"],
    ),
];

/// Custom properties that `main.js` sets on an element, and that the
/// stylesheet reads with a value to fall back on.
const SCRIPT_PROPERTIES: [&str; 5] = ["gx", "gy", "py", "rx", "ry"];

/// WCAG 2 level AA for text of normal size.
const MIN_CONTRAST: f64 = 4.5;

/// The share of white that the grain lays over a page, on average. A layer
/// of noise lies over everything a page shows, text and surface alike, and
/// takes a little contrast from every pair. The share follows from two
/// things that a test pins: the grain is white with an alpha of 0.6 times
/// the noise less 0.12, which averages 0.18, and it is drawn at 24% opacity.
/// That gives 4.3%; measured on rendered pages it was 4.38%
/// (`site/README.md` says how). This is that figure, rounded up.
const GRAIN: f64 = 0.045;

/// Classes that are in the stylesheet and on no page, because a script of
/// the site sets them. Each must be named in a script of the site.
const SCRIPT_CLASSES: &[&str] = &[
    "beat-rail",
    "ch",
    "count",
    "demo-on",
    "field-on",
    "intro-on",
    "is-caret",
    "is-closing",
    "is-current",
    "is-done",
    "is-idle",
    "is-in",
    "is-on",
    "is-open",
    "is-pinned",
    "is-placed",
    "is-stuck",
    "is-tilting",
    "js",
    "menu-open",
    "motion",
    "progress",
    "roll",
    "roll-bad",
    "roll-col",
    "roll-glow",
    "roll-layer",
    "roll-window",
    "sr",
    "still",
    "tl",
];

/// Classes that Lenis sets on the root element.
const LENIS_CLASSES: [&str; 3] = ["lenis", "lenis-smooth", "lenis-stopped"];

/// The only properties that a transition or a keyframe may change:
/// `transform`, the three properties that are parts of a transform, and
/// `opacity`. None of them makes the browser lay a page out again.
const MOVING: [&str; 5] = ["opacity", "rotate", "scale", "transform", "translate"];

/// The characters the two font files hold, as ranges of code points.
/// `site/fonts/README.md` has the same list.
const IN_THE_FONTS: [(u32, u32); 14] = [
    (0x20, 0x7e),
    (0xa0, 0xa0),
    (0xa9, 0xa9),
    (0xb7, 0xb7),
    (0xd7, 0xd7),
    (0x2013, 0x2014),
    (0x2018, 0x2019),
    (0x201c, 0x201d),
    (0x2022, 0x2022),
    (0x2026, 0x2026),
    (0x2190, 0x2194),
    (0x2197, 0x2197),
    (0x2260, 0x2260),
    (0x2713, 0x2713),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A file of the repository as text with `\n` line ends, however Git checked
/// it out.
fn text(relative: &str) -> String {
    let path = root().join(relative);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{relative}: {error}"));
    text.replace("\r\n", "\n")
}

/// A file of the repository exactly as it is on disk.
fn bytes(relative: &str) -> Vec<u8> {
    fs::read(root().join(relative)).unwrap_or_else(|error| panic!("{relative}: {error}"))
}

/// One piece of a page: a tag, or the text between two tags.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Open {
        name: String,
        attributes: BTreeMap<String, String>,
    },
    Close(String),
    Text(String),
}

/// The name of an element or of an attribute: letters, digits and hyphens.
/// SVG's `linearGradient` and `viewBox` have a capital. Which names a page
/// may use is on the lists above, letter for letter.
fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Replaces the four entities these pages use. Any other `&` is a panic.
fn unescape(page: &str, raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let (entity, replacement) = [
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&amp;", '&'),
            ("&quot;", '"'),
        ]
        .into_iter()
        .find(|(entity, _)| tail.starts_with(entity))
        .unwrap_or_else(|| panic!("{page}: an `&` that is not one of the four entities"));
        out.push(replacement);
        rest = &tail[entity.len()..];
    }
    out.push_str(rest);
    out
}

/// Reads the inside of an opening tag: a name, then `name="value"` attributes
/// separated by one space.
fn open(page: &str, inside: &str) -> Piece {
    let (name, mut rest) = inside.split_once(' ').unwrap_or((inside, ""));
    assert!(is_name(name), "{page}: unreadable tag `<{inside}>`");
    let mut attributes = BTreeMap::new();
    while !rest.is_empty() {
        let (key, more) = rest
            .split_once("=\"")
            .unwrap_or_else(|| panic!("{page}: <{name}> has an attribute without a quoted value"));
        let (value, more) = more
            .split_once('"')
            .unwrap_or_else(|| panic!("{page}: <{name} {key}> has an unclosed value"));
        assert!(is_name(key), "{page}: <{name}> has the attribute `{key}`");
        let repeated = attributes.insert(key.to_owned(), unescape(page, value));
        assert!(repeated.is_none(), "{page}: <{name}> repeats `{key}`");
        rest = match more.strip_prefix(' ') {
            Some(next) if !next.is_empty() => next,
            None if more.is_empty() => "",
            _ => panic!("{page}: <{name}> has stray text after `{key}`"),
        };
    }
    Piece::Open {
        name: name.to_owned(),
        attributes,
    }
}

/// Splits a page into tags and text, and checks that every element is closed
/// in order and stands where it may.
///
/// It reads only the HTML these pages are written in: a doctype, names as
/// the lists above have them, double-quoted attribute values without `<` or
/// `>`, four entities, no comments. A page it cannot read fails the test
/// instead of going unchecked.
fn pieces(page: &str) -> Vec<Piece> {
    let html = text(&format!("site/{page}"));
    let mut rest = html
        .strip_prefix("<!DOCTYPE html>\n")
        .unwrap_or_else(|| panic!("{page}: starts with the doctype"));
    let mut pieces = Vec::new();
    while !rest.is_empty() {
        let Some(tag) = rest.strip_prefix('<') else {
            let end = rest.find('<').unwrap_or(rest.len());
            assert!(!rest[..end].contains('>'), "{page}: a bare `>` in text");
            pieces.push(Piece::Text(unescape(page, &rest[..end])));
            rest = &rest[end..];
            continue;
        };
        let end = tag
            .find('>')
            .unwrap_or_else(|| panic!("{page}: a tag is never closed"));
        let inside = &tag[..end];
        assert!(!inside.contains('<'), "{page}: `<` inside a tag");
        rest = &tag[end + 1..];
        pieces.push(match inside.strip_prefix('/') {
            Some(name) => {
                assert!(is_name(name), "{page}: unreadable tag `</{name}>`");
                Piece::Close(name.to_owned())
            }
            None => open(page, inside),
        });
    }

    let mut stack: Vec<&str> = Vec::new();
    for piece in &pieces {
        match piece {
            Piece::Open { name, attributes } => {
                let name = name.as_str();
                assert!(ELEMENTS.contains(&name), "{page}: <{name}> is not allowed");
                for key in attributes.keys() {
                    let known = ATTRIBUTES.contains(&key.as_str());
                    assert!(known, "{page}: <{name} {key}> is not allowed");
                }
                if stack.contains(&"svg") {
                    let part = DRAWING.contains(&name);
                    assert!(part, "{page}: <{name}> inside a drawing");
                } else {
                    let part = DRAWING.contains(&name);
                    assert!(!part, "{page}: <{name}> outside a drawing");
                    let text_only = stack.iter().any(|open| TEXT_LEVEL.contains(open));
                    assert!(
                        !text_only || PHRASING.contains(&name),
                        "{page}: <{name}> inside text content ({stack:?})"
                    );
                }
                let control = |name: &str| matches!(name, "a" | "button");
                let used = |name: &str| control(name) || matches!(name, "input" | "label");
                assert!(
                    !used(name) || !stack.iter().any(|open| control(open)),
                    "{page}: a link, a button, a box or a label inside a link or a button"
                );
                assert!(
                    name != "label" || !stack.contains(&"label"),
                    "{page}: a label inside a label"
                );
                if !VOID.contains(&name) {
                    stack.push(name);
                }
            }
            Piece::Close(name) => {
                let innermost = stack.pop();
                assert_eq!(innermost, Some(name.as_str()), "{page}: </{name}>");
            }
            Piece::Text(text) => {
                let in_body = stack.contains(&"body") || stack.contains(&"title");
                assert!(
                    in_body || text.trim().is_empty(),
                    "{page}: text outside the body: {text:?}"
                );
                // A script element with text inside would be an inline script.
                assert!(
                    !stack.contains(&"script") || text.is_empty(),
                    "{page}: a script written into the page"
                );
            }
        }
    }
    assert!(stack.is_empty(), "{page}: never closed: {stack:?}");
    pieces
}

/// One element of a page.
#[derive(Debug, Clone)]
struct Element {
    name: String,
    attributes: BTreeMap<String, String>,
    /// The text inside it, with the text of every element inside it.
    text: String,
    /// Where the element it stands in is, in the list of the page's elements.
    parent: Option<usize>,
}

impl Element {
    fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes.get(key).map(String::as_str)
    }

    fn has_class(&self, class: &str) -> bool {
        self.attribute("class")
            .is_some_and(|classes| classes.split_whitespace().any(|each| each == class))
    }

    /// The name assistive technology reads: the label if it has one, else its
    /// text.
    fn label(&self) -> String {
        match self.attribute("aria-label") {
            Some(label) => flat(label),
            None => flat(&self.text),
        }
    }
}

/// The elements of a page in document order.
fn elements(page: &str) -> Vec<Element> {
    let mut found: Vec<Element> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for piece in pieces(page) {
        match piece {
            Piece::Open { name, attributes } => {
                let void = VOID.contains(&name.as_str());
                found.push(Element {
                    name,
                    attributes,
                    text: String::new(),
                    parent: stack.last().copied(),
                });
                if !void {
                    stack.push(found.len() - 1);
                }
            }
            Piece::Close(_) => {
                stack.pop();
            }
            Piece::Text(text) => {
                for at in &stack {
                    found[*at].text.push_str(&text);
                }
            }
        }
    }
    found
}

/// Whether the element at `at` stands inside an element that `test` accepts.
fn inside(elements: &[Element], at: usize, test: impl Fn(&Element) -> bool) -> bool {
    let mut parent = elements[at].parent;
    while let Some(index) = parent {
        if test(&elements[index]) {
            return true;
        }
        parent = elements[index].parent;
    }
    false
}

/// The elements with a class, in document order, with where each is.
fn with_class<'a>(elements: &'a [Element], class: &str) -> Vec<(usize, &'a Element)> {
    elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.has_class(class))
        .collect()
}

/// The text of the one element with `class` inside the element at `within`.
fn text_in(elements: &[Element], within: usize, class: &str) -> String {
    let found: Vec<String> = with_class(elements, class)
        .into_iter()
        .filter(|(at, _)| {
            inside(elements, *at, |parent| {
                std::ptr::eq(parent, &elements[within])
            })
        })
        .map(|(_, element)| flat(&element.text))
        .collect();
    assert_eq!(found.len(), 1, "one `{class}` in the element");
    found.into_iter().next().expect("one")
}

/// Text with every run of white space as one space.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a reader of the page sees, as one line.
fn visible(page: &str) -> String {
    let elements = elements(page);
    let body = elements
        .iter()
        .find(|element| element.name == "body")
        .unwrap_or_else(|| panic!("{page}: has a body"));
    flat(&body.text)
}

/// A file without its `/* ... */` comments.
fn without_comments(source: &str) -> String {
    let mut out = String::new();
    let mut rest = source;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find("*/").expect("a comment is closed");
        rest = &rest[start + end + 2..];
    }
    out.push_str(rest);
    out
}

fn stylesheet() -> String {
    without_comments(&text("site/styles.css"))
}

/// A script of the site without its comments.
fn script(name: &str) -> String {
    without_comments(&text(&format!("site/{name}")))
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The site's own scripts, without their comments, one after the other.
fn own_scripts() -> String {
    let scripts: Vec<String> = OWN_SCRIPTS.iter().map(|name| script(name)).collect();
    scripts.join("\n")
}

/// The scripts a page loads, in order, and whether each waits for the
/// document.
fn scripts_of(page: &Page) -> Vec<(&'static str, bool)> {
    match page.file {
        HOME => HOME_SCRIPTS.to_vec(),
        NOT_FOUND => Vec::new(),
        _ => PAGE_SCRIPTS.to_vec(),
    }
}

/// Whether `name` stands in `source` as a whole word: not as a part of a
/// longer name.
fn has_word(source: &str, name: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    source.match_indices(name).any(|(at, _)| {
        let before = source[..at].chars().next_back();
        let after = source[at + name.len()..].chars().next();
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// One rule of the stylesheet.
#[derive(Debug, Clone, PartialEq)]
struct Rule {
    /// The `@media`, `@supports` and `@keyframes` rules it stands in, from
    /// the outermost in.
    within: Vec<String>,
    /// Its selector with every run of white space as one space. For a rule
    /// that holds declarations of its own, such as `@font-face`, its name.
    selector: String,
    /// Its declarations in their order: property and value.
    declarations: Vec<(String, String)>,
}

impl Rule {
    /// The value the rule gives a property, if it names it. Where it names
    /// it twice, the last one is the one that holds.
    fn get(&self, property: &str) -> Option<&str> {
        let found = self.declarations.iter().rev();
        let mut found = found.filter(|(name, _)| name == property);
        found.next().map(|(_, value)| value.as_str())
    }
}

/// The rules of a stylesheet without comments, in their order.
///
/// It reads only the CSS this stylesheet is written in: rules of
/// declarations that each end with `;`, inside `@media`, `@supports` and
/// `@keyframes` or outside them. A stylesheet it cannot read fails the test.
fn rules(css: &str) -> Vec<Rule> {
    let mut found = Vec::new();
    let mut within: Vec<String> = Vec::new();
    let mut open: Option<Rule> = None;
    let mut text = String::new();
    let mut quote: Option<char> = None;
    for c in css.chars() {
        if let Some(closing) = quote {
            text.push(c);
            if c == closing {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                text.push(c);
            }
            '{' => {
                let head = flat(&text);
                text.clear();
                assert!(open.is_none(), "`{head}` stands inside a rule");
                assert!(!head.is_empty(), "a rule without a selector");
                let group = ["@media ", "@supports ", "@keyframes "]
                    .iter()
                    .any(|at| head.starts_with(at));
                if group {
                    within.push(head);
                } else {
                    open = Some(Rule {
                        within: within.clone(),
                        selector: head,
                        declarations: Vec::new(),
                    });
                }
            }
            ';' => {
                let declaration = flat(&text);
                text.clear();
                let rule = open
                    .as_mut()
                    .unwrap_or_else(|| panic!("`{declaration}` stands in no rule"));
                let (property, value) = declaration
                    .split_once(": ")
                    .unwrap_or_else(|| panic!("{}: `{declaration}`", rule.selector));
                rule.declarations
                    .push((property.to_owned(), value.to_owned()));
            }
            '}' => {
                let rest = flat(&text);
                assert!(rest.is_empty(), "`{rest}` does not end with `;`");
                match open.take() {
                    Some(rule) => found.push(rule),
                    None => {
                        let closed = within.pop();
                        assert!(closed.is_some(), "a `}}` that closes nothing");
                    }
                }
            }
            c => text.push(c),
        }
    }
    assert!(
        open.is_none() && within.is_empty(),
        "a rule is never closed"
    );
    assert!(
        quote.is_none() && text.trim().is_empty(),
        "text after the rules"
    );
    found
}

/// The value a rule gives a property that it must name.
fn declared<'a>(rule: &'a Rule, property: &str) -> &'a str {
    rule.get(property)
        .unwrap_or_else(|| panic!("{}: no `{property}`", rule.selector))
}

/// The value that the one rule with this selector outside every `@media`
/// gives a property.
fn value_of<'a>(rules: &'a [Rule], selector: &str, property: &str) -> &'a str {
    let found: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.selector == selector && rule.within.is_empty())
        .filter(|rule| rule.get(property).is_some())
        .collect();
    assert_eq!(found.len(), 1, "one rule gives `{selector}` its {property}");
    declared(found[0], property)
}

/// The parts of a value that commas separate, not counting the commas
/// inside brackets.
fn parts(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0;
    for (at, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1).expect("a `)` closes a `(`"),
            ',' if depth == 0 => {
                parts.push(value[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(value[start..].trim());
    parts
}

/// The tokens of the stylesheet: the custom properties of `:root`, name and
/// value. Each is defined once, and no other rule sets one again.
fn tokens(css: &str) -> BTreeMap<String, String> {
    let rules = rules(css);
    let mut tokens = BTreeMap::new();
    for rule in rules.iter().filter(|rule| rule.selector == ":root") {
        assert!(rule.within.is_empty(), "the tokens hold for every window");
        for (property, value) in &rule.declarations {
            let name = property
                .strip_prefix("--")
                .expect("`:root` holds tokens only");
            let repeated = tokens.insert(name.to_owned(), value.clone());
            assert!(repeated.is_none(), "--{name} is defined twice");
        }
    }
    for rule in rules.iter().filter(|rule| rule.selector != ":root") {
        for (property, _) in &rule.declarations {
            let again = property
                .strip_prefix("--")
                .is_some_and(|name| tokens.contains_key(name));
            assert!(!again, "{}: sets the token {property} again", rule.selector);
        }
    }
    tokens
}

/// The colors among the custom properties. A color is written as `#rrggbb`.
fn palette(css: &str) -> BTreeMap<String, [u8; 3]> {
    let mut colors = BTreeMap::new();
    for (name, value) in tokens(css) {
        let Some(hex) = value.strip_prefix('#') else {
            for literal in ["#", "rgb(", "rgba(", "hsl(", "hsla("] {
                assert!(!value.contains(literal), "--{name} holds a color");
            }
            continue;
        };
        assert!(hex.len() == 6, "--{name} is not written as #rrggbb");
        let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex digits");
        colors.insert(name, [channel(0), channel(2), channel(4)]);
    }
    colors
}

fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

/// A color that is a mix of two palette colors: its red, green and blue from
/// 0 to 255, not rounded.
type Mixed = [f64; 3];

fn exact(color: [u8; 3]) -> Mixed {
    color.map(f64::from)
}

/// `share` of the color `top` over the color `under`, as a browser paints a
/// color of that opacity, and as `color-mix(in srgb, ...)` mixes two.
fn mix(top: Mixed, share: f64, under: Mixed) -> Mixed {
    [0, 1, 2].map(|at| top[at] * share + under[at] * (1.0 - share))
}

/// Relative luminance as WCAG 2 defines it.
fn luminance(color: Mixed) -> f64 {
    let linear = |channel: f64| {
        let value = channel / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

fn contrast_of(a: Mixed, b: Mixed) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    contrast_of(exact(a), exact(b))
}

/// The contrast of two colors as a page draws them: the lower of the plain
/// figure and the figure under the grain, which lays white over both.
fn drawn(a: Mixed, b: Mixed) -> f64 {
    let grained = |color: Mixed| mix([255.0; 3], GRAIN, color);
    contrast_of(a, b).min(contrast_of(grained(a), grained(b)))
}

/// The fragment GitHub gives a Markdown heading: lowercase, spaces as hyphens,
/// and nothing else but letters, digits, hyphens and underscores.
fn slug(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// The fragments of a Markdown file's headings, without what is in code blocks.
fn heading_slugs(markdown: &str) -> BTreeSet<String> {
    let mut in_code = false;
    let mut slugs = BTreeSet::new();
    for line in markdown.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
        } else if !in_code && line.starts_with('#') {
            slugs.insert(slug(line.trim_start_matches('#').trim()));
        }
    }
    slugs
}

/// SHA-256 (FIPS 180-4) as lowercase hex, for the files that are kept byte for
/// byte. The last test checks it against published values.
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
    let bits = u64::try_from(data.len()).expect("a length") * 8;
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bits.to_be_bytes());

    let (blocks, rest) = message.as_chunks::<64>();
    assert!(rest.is_empty(), "the padded message is whole blocks");
    for block in blocks {
        let mut words = [0u32; 64];
        let (fours, _) = block.as_chunks::<4>();
        for (word, four) in words.iter_mut().zip(fours) {
            *word = u32::from_be_bytes(*four);
        }
        for at in 16..64 {
            let (x, y) = (words[at - 15], words[at - 2]);
            let small0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let small1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            words[at] = words[at - 16]
                .wrapping_add(small0)
                .wrapping_add(words[at - 7])
                .wrapping_add(small1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for (constant, word) in K.iter().zip(words.iter()) {
            let big1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let first = h
                .wrapping_add(big1)
                .wrapping_add(choice)
                .wrapping_add(*constant)
                .wrapping_add(*word);
            let big0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let second = big0.wrapping_add(majority);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(first);
            d = c;
            c = b;
            b = a;
            a = first.wrapping_add(second);
        }
        for (kept, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *kept = kept.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

/// The rows of a table that pins files: the file's name, its size in bytes
/// and its SHA-256, from a README of five columns.
fn pinned(readme: &str) -> Vec<(String, usize, String)> {
    text(readme)
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line
                .trim()
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            let name = cells.first()?.strip_prefix('`')?.strip_suffix('`')?;
            let hash = cells.last()?.strip_prefix('`')?.strip_suffix('`')?;
            if cells.len() != 5 || hash.len() != 64 {
                return None;
            }
            let size = cells[3].parse().expect("a size in bytes");
            Some((name.to_owned(), size, hash.to_owned()))
        })
        .collect()
}

/// The demo mock, served in this process on a loopback port of its own.
/// Dropping it stops the server thread.
struct Fixture {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn start(mode: Mode) -> Self {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                let stopped = async {
                    while !stopped.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                };
                tokio::select! {
                    served = briven_mock::serve(listener, mode) => served.unwrap(),
                    () = stopped => (),
                }
            });
        });
        Self {
            addr,
            stop,
            thread: Some(thread),
        }
    }

    /// One request on a connection of its own: the status line and the body
    /// of the answer.
    fn ask(&self, method: &str, path: &str, json: Option<&str>) -> (String, String) {
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.addr
        );
        if let Some(json) = json {
            request.push_str("Content-Type: application/json\r\n");
            request.push_str(&format!("Content-Length: {}\r\n", json.len()));
        }
        request.push_str("\r\n");
        request.push_str(json.unwrap_or(""));

        let mut stream = TcpStream::connect(self.addr).expect("the mock listens");
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .expect("a timeout");
        stream.write_all(request.as_bytes()).expect("the request");
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("the answer");
        let (head, body) = answer.split_once("\r\n\r\n").expect("a head and a body");
        let status = head.lines().next().expect("a status line");
        (status.to_owned(), body.to_owned())
    }

    /// Runs the real `briven` binary with the example contract against this
    /// mock: its exit code and what it printed.
    fn run(&self) -> (Option<i32>, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_briven"))
            .args([
                "run",
                &format!("../../{EXAMPLE}"),
                "--base-url",
                &format!("http://{}", self.addr),
            ])
            .output()
            .expect("briven runs");
        assert!(output.stderr.is_empty(), "briven wrote to stderr");
        (
            output.status.code(),
            String::from_utf8(output.stdout).expect("text"),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let joined = thread.join();
            if !std::thread::panicking() {
                joined.expect("fixture thread");
            }
        }
    }
}

/// The files under a folder of the site, by their path from `site/`.
fn list(folder: &Path, prefix: &str, found: &mut Vec<String>) {
    for entry in fs::read_dir(folder).expect("a folder of the site") {
        let entry = entry.expect("entry");
        let name = entry.file_name().into_string().expect("name");
        let path = format!("{prefix}{name}");
        // Notes and screenshots from designing the page. Git ignores the
        // folder (the test below checks that), so it is in no checkout.
        if path == "_research" {
            continue;
        }
        if entry.file_type().expect("a file type").is_dir() {
            list(&entry.path(), &format!("{path}/"), found);
        } else {
            found.push(path);
        }
    }
}

/// The files of the repository that a page holds whole, for a visitor to open
/// and copy: each one's path, and its text as the page has it.
fn held_whole(page: &str) -> Vec<(String, String)> {
    elements(page)
        .iter()
        .filter(|element| element.attributes.contains_key("data-whole"))
        .map(|element| {
            assert_eq!(
                element.name, "pre",
                "{page}: a whole file stands in a block"
            );
            let path = element.attribute("data-file");
            let path = path.unwrap_or_else(|| panic!("{page}: a whole file of no name"));
            (path.to_owned(), element.text.clone())
        })
        .collect()
}

/// The files with a name ending in `.contract.json` under a folder of the
/// repository, at any depth.
fn contracts(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).expect("a folder of contracts") {
        let entry = entry.expect("entry");
        let name = entry.file_name().into_string().expect("name");
        if entry.file_type().expect("a file type").is_dir() {
            found.extend(contracts(&entry.path()));
        } else if name.ends_with(".contract.json") {
            found.push(name);
        }
    }
    found.sort();
    found
}

#[test]
fn the_site_is_static_files_that_need_no_build() {
    let mut found = Vec::new();
    list(&root().join("site"), "", &mut found);
    found.sort();
    assert_eq!(found, FILES);
    let ignored = text(".gitignore")
        .lines()
        .any(|line| line == "/site/_research/");
    assert!(ignored, "Git ignores site/_research/");

    // No file is made from another: no package manifest, no bundler
    // configuration, no source map.
    for name in FILES {
        for built in ["package.json", ".map", ".ts", ".scss", "node_modules"] {
            assert!(!name.contains(built), "{name} suggests a build step");
        }
    }

    // A page is a file of its own, and its address is the folder it is in:
    // no address ends in `.html`, and nothing has to rewrite one.
    let written: Vec<&&str> = FILES
        .iter()
        .filter(|name| name.ends_with(".html"))
        .collect();
    assert_eq!(
        written.len(),
        PAGES.len(),
        "every page is on the list above"
    );
    for page in &PAGES {
        assert!(FILES.contains(&page.file), "{}", page.file);
        match page.url {
            Some("/") => assert_eq!(page.file, HOME),
            Some(url) => {
                assert!(url.starts_with('/') && url.ends_with('/'), "{url}");
                assert_eq!(page.file, format!("{}index.html", &url[1..]));
            }
            None => assert_eq!(page.file, NOT_FOUND),
        }
    }

    // The site grew from one page to seven with one stylesheet for all of
    // them, so the limit that held one page and its stylesheet together now
    // holds each: a page, and the stylesheet that the browser keeps for the
    // next page.
    //
    // The contracts page also holds seven contracts whole, for a visitor to
    // open and copy. A page may be larger by the files it holds whole and
    // by nothing else: what the page itself says stays under the limit. The
    // test of commands and output checks that each is its file, byte for
    // byte.
    let size = |name: &str| text(&format!("site/{name}")).len();
    for page in &PAGES {
        let bytes = size(page.file);
        let held: usize = held_whole(page.file)
            .iter()
            .map(|(path, _)| text(path).trim_end().len())
            .sum();
        assert_eq!(
            held > 0,
            page.file == "contracts/index.html",
            "{}: files held whole",
            page.file
        );
        assert!(
            bytes <= 64 * 1024 + held,
            "{} is {bytes} bytes, {held} of them files it holds whole",
            page.file
        );
    }
    let sheet = size("styles.css");
    assert!(sheet <= 96 * 1024, "the stylesheet is {sheet} bytes");

    // site/vendor/README.md gives the three vendored scripts as 53473 bytes
    // when compressed, and the last test pins their bytes. The site's own
    // scripts are counted as they are, before compression, so all
    // JavaScript stays under 120 kB compressed, whatever the compression
    // achieves.
    let own: usize = OWN_SCRIPTS.iter().map(|name| size(name)).sum();
    assert!(
        own + 53_473 <= 120_000,
        "the site's own scripts are {own} bytes"
    );
    assert!(text("site/vendor/README.md").contains("53473 bytes together"));

    // What a page loads, before compression. Only the home page loads the
    // libraries, the demo and the scene.
    for page in &PAGES {
        let loaded: usize = scripts_of(page)
            .iter()
            .map(|(src, _)| size(&src[1..]))
            .sum();
        let limit = if page.file == HOME {
            HOME_SCRIPT_BYTES
        } else {
            PAGE_SCRIPT_BYTES
        };
        assert!(
            loaded <= limit,
            "{} loads {loaded} bytes of script",
            page.file
        );
    }
    let everywhere: Vec<&str> = PAGE_SCRIPTS.iter().map(|(src, _)| *src).collect();
    for (src, _) in HOME_SCRIPTS {
        let shared = everywhere.contains(&src);
        let for_home = src.starts_with("/vendor/") || matches!(src, "/home.js" | "/scene.js");
        assert!(
            shared != for_home,
            "{src} is for every page or for the home page"
        );
    }
}

#[test]
fn every_page_has_the_same_navigation_and_footer() {
    // Nothing builds the site, so the bar and the footer are written into
    // every page. They are the same text everywhere, but for the mark on the
    // link to the page that is shown.
    let part = |file: &str, open: &str, close: &str| -> String {
        let html = text(&format!("site/{file}"));
        assert_eq!(html.matches(open).count(), 1, "{file}: one `{open}`");
        let start = html.find(open).expect("counted");
        let length = html[start..]
            .find(close)
            .unwrap_or_else(|| panic!("{file}: `{close}`"));
        html[start..start + length + close.len()].replace(" aria-current=\"page\"", "")
    };
    let bar = |file: &str| part(file, "<header class=\"nav\">", "</header>");
    let footer = |file: &str| part(file, "<footer class=\"footer\">", "</footer>");
    assert!(bar(HOME).len() > 500 && footer(HOME).len() > 500);
    for page in &PAGES {
        assert_eq!(bar(page.file), bar(HOME), "{}: the bar", page.file);
        assert_eq!(footer(page.file), footer(HOME), "{}: the footer", page.file);
    }

    let named = |links: &[(&str, &str)]| -> Vec<(String, String)> {
        links
            .iter()
            .map(|(name, href)| ((*name).to_owned(), (*href).to_owned()))
            .collect()
    };
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let in_bar = |at: usize| inside(&elements, at, |parent| parent.name == "header");
        let links_in = |within: usize| -> Vec<(String, String)> {
            elements
                .iter()
                .enumerate()
                .filter(|(at, element)| {
                    element.name == "a"
                        && inside(&elements, *at, |parent| {
                            std::ptr::eq(parent, &elements[within])
                        })
                })
                .map(|(_, link)| (flat(&link.text), link.attributes["href"].clone()))
                .collect()
        };
        let bars = elements.iter().filter(|element| element.name == "header");
        assert_eq!(bars.count(), 1, "{file}: one bar");

        // The logo leads home.
        let brands = with_class(&elements, "brand");
        assert_eq!(brands.len(), 1, "{file}: one logo");
        let (at, brand) = brands[0];
        assert!(
            brand.name == "a" && in_bar(at),
            "{file}: the logo is a link"
        );
        assert_eq!(brand.attribute("href"), Some("/"), "{file}");
        assert_eq!(brand.label(), "Briven, home page", "{file}");

        // The links to the other pages stand in a landmark with a name.
        let landmark = elements
            .iter()
            .position(|element| element.attribute("id") == Some("nav-links"))
            .unwrap_or_else(|| panic!("{file}: the links of the bar"));
        assert_eq!(elements[landmark].name, "nav", "{file}");
        assert_eq!(elements[landmark].attribute("aria-label"), Some("Pages"));
        assert!(in_bar(landmark), "{file}");
        assert_eq!(links_in(landmark), named(&NAVIGATION), "{file}");

        // The source is one step away from every page.
        let to_source = elements.iter().enumerate().any(|(at, element)| {
            element.name == "a"
                && in_bar(at)
                && element.attribute("href") == Some(REPOSITORY)
                && flat(&element.text) == "GitHub"
        });
        assert!(to_source, "{file}: the bar links to the repository");

        // The page that is shown is marked once, on the link in the bar that
        // leads to it. The 404 page is at no address, so nothing is marked.
        let marked: Vec<(usize, &Element)> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| element.attributes.contains_key("aria-current"))
            .collect();
        match page.url {
            None => assert!(marked.is_empty(), "{file}: no link is marked"),
            Some(url) => {
                assert_eq!(marked.len(), 1, "{file}: one link is marked");
                let (at, link) = marked[0];
                assert_eq!(link.attribute("aria-current"), Some("page"), "{file}");
                assert_eq!(link.name, "a", "{file}");
                assert_eq!(link.attribute("href"), Some(url), "{file}: the mark");
                assert!(in_bar(at), "{file}: the mark is in the bar");
            }
        }

        // The footer has three columns of links, each a list under a title
        // of its own that names it: the pages, the documents in the
        // repository, and the project.
        let footers: Vec<usize> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| {
                element.name == "nav" && element.attribute("aria-label") == Some("Footer")
            })
            .map(|(at, _)| at)
            .collect();
        assert_eq!(footers.len(), 1, "{file}: one footer navigation");
        let in_footer = |at: usize| inside(&elements, at, |parent| parent.name == "footer");
        assert!(in_footer(footers[0]), "{file}: the footer's links");
        let address = |href: &str| -> String {
            if href.starts_with('/') {
                href.to_owned()
            } else if href.is_empty() {
                REPOSITORY.to_owned()
            } else {
                format!("{REPOSITORY}/{href}")
            }
        };
        let columns: Vec<(usize, &Element)> = elements
            .iter()
            .enumerate()
            .filter(|(at, element)| {
                element.name == "ul"
                    && inside(&elements, *at, |parent| {
                        std::ptr::eq(parent, &elements[footers[0]])
                    })
            })
            .collect();
        assert_eq!(columns.len(), FOOTER.len(), "{file}: the footer's columns");
        let mut all = Vec::new();
        for ((at, column), (title, links)) in columns.iter().zip(FOOTER) {
            let named_by = column.attribute("aria-labelledby");
            let heading = elements
                .iter()
                .find(|element| named_by.is_some() && element.attribute("id") == named_by)
                .unwrap_or_else(|| panic!("{file}: the footer column {title} has a title"));
            assert_eq!(heading.name, "h2", "{file}: {title}");
            assert_eq!(flat(&heading.text), title, "{file}");
            let wanted: Vec<(String, String)> = links
                .iter()
                .map(|(name, href)| ((*name).to_owned(), address(href)))
                .collect();
            assert_eq!(links_in(*at), wanted, "{file}: the footer column {title}");
            all.extend(wanted);
        }
        assert_eq!(links_in(footers[0]), all, "{file}: the footer's links");
        // It names every page, the home page too, and the source.
        for other in PAGES.iter().filter_map(|other| other.url) {
            assert!(
                all.iter().any(|(_, href)| href == other),
                "{file}: the footer leads to {other}"
            );
        }
        for (name, href) in named(&NAVIGATION) {
            assert!(
                all.contains(&(name.clone(), href)),
                "{file}: the footer calls a page what the bar calls it: {name}"
            );
        }
        assert!(all.contains(&("GitHub".to_owned(), REPOSITORY.to_owned())));
        // And every page says what the site keeps in the visitor's browser.
        let notes: Vec<String> = with_class(&elements, "footer-text")
            .into_iter()
            .filter(|(at, _)| in_footer(*at))
            .map(|(_, note)| flat(&note.text))
            .collect();
        assert_eq!(notes.len(), 2, "{file}: the footer's two notes");
        assert_eq!(
            notes[0],
            "Briven is open source under the MIT license or the Apache License 2.0, at your \
             option. Source, documentation and issues: github.com/brivenhq/briven.",
            "{file}"
        );
        assert_eq!(notes[1], KEPT_IN_THE_BROWSER, "{file}");
    }

    // The bar has every page with an address but the home page.
    let addressed: Vec<&str> = PAGES
        .iter()
        .filter_map(|page| page.url)
        .filter(|url| *url != "/")
        .collect();
    let linked: Vec<&str> = NAVIGATION.iter().map(|(_, href)| *href).collect();
    assert_eq!(addressed, linked);
}

#[test]
fn a_page_loads_its_own_files_and_nothing_else() {
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        // `pieces` already refused every element and attribute that is not
        // on the lists above: no image, frame, form, inline style or event
        // handler can be on a page, and no script can be written into one.

        let links: Vec<(&str, &str)> = elements
            .iter()
            .filter(|element| element.name == "link")
            .map(|element| {
                (
                    element.attributes["rel"].as_str(),
                    element.attributes["href"].as_str(),
                )
            })
            .collect();
        // Every address starts at the root of the site, so that a page in a
        // folder, and the 404 page at any depth, find the same files.
        let canonical = page.url.map(|url| format!("{ORIGIN}{url}"));
        let mut expected: Vec<(&str, &str)> = Vec::new();
        if let Some(canonical) = &canonical {
            expected.push(("canonical", canonical));
        }
        expected.extend([
            ("icon", "/favicon.svg"),
            ("preload", "/fonts/geist-latin.woff2"),
            ("preload", "/fonts/jetbrains-mono-latin.woff2"),
            ("stylesheet", "/styles.css"),
        ]);
        assert_eq!(links, expected, "{file}");
        for element in elements.iter().filter(|element| element.name == "link") {
            if element.attribute("rel") == Some("preload") {
                // Without these three a browser fetches the font twice.
                assert_eq!(element.attribute("as"), Some("font"), "{file}");
                assert_eq!(element.attribute("type"), Some("font/woff2"), "{file}");
                assert_eq!(element.attribute("crossorigin"), Some("anonymous"));
            }
        }

        let scripts: Vec<(&str, bool)> = elements
            .iter()
            .filter(|element| element.name == "script")
            .map(|element| {
                let named: Vec<&str> = element.attributes.keys().map(String::as_str).collect();
                assert!(
                    named == ["src"] || named == ["defer", "src"],
                    "{file}: a script with {named:?}"
                );
                (
                    element.attributes["src"].as_str(),
                    element.attributes.contains_key("defer"),
                )
            })
            .collect();
        assert_eq!(scripts, scripts_of(page), "{file}");

        let policies: Vec<(usize, &str)> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| element.attributes.contains_key("http-equiv"))
            .map(|(at, element)| (at, element.attributes["content"].as_str()))
            .collect();
        // A page without a script has a policy that allows none.
        let policy = if scripts.is_empty() {
            NOT_FOUND_POLICY
        } else {
            POLICY
        };
        assert_eq!(policies.len(), 1, "{file}: one policy");
        assert_eq!(policies[0].1, policy, "{file}");
        assert_eq!(
            elements[policies[0].0].attribute("http-equiv"),
            Some("Content-Security-Policy")
        );
        // The policy stands before everything that loads a file.
        let first_load = elements
            .iter()
            .position(|element| matches!(element.name.as_str(), "link" | "script"))
            .expect("a page loads its stylesheet");
        assert!(policies[0].0 < first_load, "{file}: the policy comes first");

        for element in &elements {
            if let Some(href) = element.attribute("href") {
                assert!(!href.starts_with("//"), "{file}: href `{href}`");
                let (path, _) = href.split_once('#').unwrap_or((href, ""));
                let here = href.starts_with('#');
                let page_of_the_site = PAGES.iter().any(|page| page.url == Some(path));
                let file_of_the_site =
                    path.starts_with('/') && FILES.contains(&path.trim_start_matches('/'));
                // Out of the site lead only links to Briven's repository,
                // and the page's own address on briven.dev in its head.
                let repository = href == REPOSITORY || href.starts_with(&format!("{REPOSITORY}/"));
                let own_address = element.name == "link" && canonical.as_deref() == Some(href);
                assert!(
                    here || page_of_the_site || file_of_the_site || repository || own_address,
                    "{file}: href `{href}`"
                );
            }
            if let Some(src) = element.attribute("src") {
                assert_eq!(element.name, "script", "{file}: src on <{}>", element.name);
                let own = src.starts_with('/') && FILES.contains(&src.trim_start_matches('/'));
                assert!(own, "{file}: src `{src}`");
            }
            // An address in a `content` attribute is the page's own.
            if let Some(content) = element.attribute("content") {
                if content.contains("://") {
                    assert_eq!(element.attribute("property"), Some("og:url"), "{file}");
                    assert_eq!(Some(content), canonical.as_deref(), "{file}");
                }
            }
        }
    }

    let css = stylesheet();
    for loader in ["@import", "image-set(", "expression(", "@namespace"] {
        assert!(!css.contains(loader), "the stylesheet has `{loader}`");
    }
    // The stylesheet stands at the root of the site, so these are files of
    // the site for a page at any depth.
    let urls: Vec<&str> = css
        .split("url(")
        .skip(1)
        .map(|part| part.split_once(')').expect("url(...) is closed").0)
        .collect();
    assert_eq!(
        urls,
        [
            "fonts/geist-latin.woff2",
            "fonts/jetbrains-mono-latin.woff2",
            "noise.svg"
        ]
    );
    for url in urls {
        assert!(FILES.contains(&url), "the stylesheet loads `{url}`");
    }

    // The site's own scripts name no address and use nothing that sends or
    // stores, with three exceptions: the flag that says the intro has
    // played, the system a visitor picked in a code tab, and the scene's
    // words with the worker that draws it, further down.
    let own = own_scripts();
    for banned in [
        "http://",
        "https://",
        "//",
        "fetch(",
        "XMLHttpRequest",
        "WebSocket",
        "EventSource",
        "sendBeacon",
        "import(",
        "importScripts",
        "eval(",
        "Function(",
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "document.cookie",
        "indexedDB",
        "serviceWorker",
        "SharedWorker",
        "BroadcastChannel",
        "MessageChannel",
        "createElement('script')",
        "setAttribute('style'",
        "location.href",
        "location.assign",
        "location.replace",
        "window.open",
        "toDataURL",
        "toBlob",
        "readPixels",
    ] {
        assert!(!own.contains(banned), "a script of the site has `{banned}`");
    }
    let stored = |kind: &str| -> Vec<&str> {
        own.match_indices(kind)
            .map(|(at, _)| {
                let rest = &own[at..];
                &rest[..rest.find(')').expect("a call") + 1]
            })
            .collect()
    };
    assert_eq!(
        stored("localStorage"),
        [
            "localStorage.getItem('briven:intro')",
            "localStorage.setItem('briven:intro', '1')"
        ]
    );
    // The second and the third note are kept for the visit only, and each
    // is one of two digits: which of the two tabs was picked, and whether
    // the box that pauses motion is checked. Nothing a visitor typed or read
    // is in any note.
    assert_eq!(
        stored("sessionStorage"),
        [
            "sessionStorage.setItem('briven:os', index ? '1' : '0')",
            "sessionStorage.getItem('briven:os')",
            "sessionStorage.getItem('briven:still')",
            "sessionStorage.setItem('briven:still', box.checked ? '1' : '0')"
        ]
    );
    assert_eq!(own.matches("Storage").count(), 6, "six calls, and no other");
    // Only the first script touches the flag and only the second the tab
    // and the box, and every page tells its visitors about all three.
    for name in OWN_SCRIPTS {
        let source = script(name);
        assert_eq!(source.contains("localStorage"), name == "boot.js", "{name}");
        assert_eq!(
            source.contains("sessionStorage"),
            name == "main.js",
            "{name}"
        );
    }
    for page in &PAGES {
        assert!(
            visible(page.file).contains(KEPT_IN_THE_BROWSER),
            "{}",
            page.file
        );
    }
    // What is read back is used only if it is one of the two digits.
    assert!(script("main.js").contains("kept === '0' || kept === '1' ? Number(kept) : "));
    assert!(script("main.js").contains("set(kept === '1' || (kept !== '0' && box.checked));"));

    // The scene draws on a canvas of the page and reads nothing back from
    // it: the one WebGL context is asked for in the scene's script.
    for name in OWN_SCRIPTS {
        let asks = script(name).contains("getContext(");
        assert_eq!(asks, name == "scene.js", "{name}");
    }

    // Asking for that context can hold a thread for a long time, so the
    // scene hands its canvas to a worker, and the worker is the scene's own
    // file again. Nothing else on the site starts a worker or sends a
    // message, and these two speak only to each other: the page sends where
    // it stands, and the worker answers with one of three words.
    for name in OWN_SCRIPTS {
        let source = script(name);
        let speaks = ["Worker", "postMessage", "onmessage"]
            .iter()
            .any(|word| source.contains(word));
        assert_eq!(speaks, name == "scene.js", "{name}");
    }
    let scene = script("scene.js");
    let calls = |name: &str| -> Vec<&str> {
        let mut calls = Vec::new();
        for (at, _) in scene.match_indices(name) {
            let start = scene[..at]
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '.'))
                .map_or(0, |before| before + 1);
            let rest = &scene[start..];
            calls.push(&rest[..rest.find([';', '{']).expect("a statement")]);
        }
        calls
    };
    assert_eq!(
        calls("postMessage("),
        [
            "self.postMessage(what)",
            "worker.postMessage(state())",
            "worker.postMessage(said, [said.canvas])"
        ]
    );
    assert_eq!(calls("Worker("), ["Worker(file)"]);
    assert!(scene.contains("worker = new Worker(file);"));
    assert!(scene.contains("var file = document.currentScript && document.currentScript.src;"));
    let told: BTreeSet<&str> = calls("tell(").into_iter().collect();
    assert_eq!(
        told,
        [
            "tell('hidden')",
            "tell('none')",
            "tell('shown')",
            "tell(event.data)",
            "tell(what) "
        ]
        .into()
    );
    // What the page sends is numbers and three flags, the third of which
    // says that the visitor paused the motion; the first message adds the
    // canvas and what never changes. No text of the page is in it.
    assert!(scene.contains(
        "var said = { place: [along, left * left * (3 - 2 * left)], aim: [aimX, aimY], \
         mode: mode, run: inView && !document.hidden, still: root.classList.contains('still') };"
    ));
    for read in [
        "textContent",
        "innerText",
        ".value",
        "getAttribute",
        "dataset",
    ] {
        assert!(!scene.contains(read), "scene.js reads `{read}`");
    }
    let canvases = |file: &str| {
        elements(file)
            .iter()
            .filter(|element| element.name == "canvas")
            .count()
    };
    for page in &PAGES {
        let wanted = usize::from(page.file == HOME);
        assert_eq!(canvases(page.file), wanted, "{}", page.file);
    }

    // The tab icon is a drawing without a script or a link, in three colors
    // of the palette.
    let colors = palette(&css);
    let icon = text("site/favicon.svg");
    for banned in [
        "<script",
        "href",
        "<image",
        "<foreignObject",
        "url(",
        "style",
    ] {
        assert!(!icon.contains(banned), "the tab icon has `{banned}`");
    }
    let used: BTreeSet<&str> = icon
        .match_indices('#')
        .map(|(at, _)| &icon[at..at + 7])
        .collect();
    let named: BTreeSet<String> = ["bg", "violet", "cyan"]
        .into_iter()
        .map(|name| hex(colors[name]))
        .collect();
    assert_eq!(used, named.iter().map(String::as_str).collect());

    // The grain that lies over every page is a drawing of noise: no script,
    // no link, no color of its own, and its one reference is to itself.
    let grain = text("site/noise.svg");
    for banned in [
        "<script",
        "href",
        "<image",
        "<foreignObject",
        "style",
        "#0",
        "#f",
    ] {
        assert!(!grain.contains(banned), "the grain has `{banned}`");
    }
    let references: Vec<&str> = grain
        .split("url(")
        .skip(1)
        .map(|part| part.split_once(')').expect("url(...) is closed").0)
        .collect();
    assert_eq!(references, ["#n"]);
    assert!(grain.contains("<filter id=\"n\""));
}

#[test]
fn a_page_is_well_formed_and_usable_without_sight_or_a_mouse() {
    let mut titles_seen = BTreeSet::new();
    let mut descriptions_seen = BTreeSet::new();
    // What the script copies: the block that a button names, or the one it
    // stands in; and for the mark of a section, which stands in none, the
    // mark's own address. Without the last case a mark copied the first
    // code of its page, which a check in a browser found.
    let copying = script("main.js");
    for line in [
        "var block = button.closest('.code');",
        "var code = from ? document.getElementById(from) : block ? one('code', block) : null;",
        "write(code ? code.textContent : button.href).then(",
    ] {
        assert!(copying.contains(line), "main.js has: {line}");
    }
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let named = |wanted: &'static str| {
            elements
                .iter()
                .filter(move |element| element.name == wanted)
        };
        let meta = |key: &str, name: &str| -> Option<String> {
            let found: Vec<&Element> = named("meta")
                .filter(|element| element.attribute(key) == Some(name))
                .collect();
            assert!(found.len() <= 1, "{file}: <meta {key}=\"{name}\"> twice");
            found
                .first()
                .map(|element| element.attributes["content"].clone())
        };

        let html: Vec<_> = named("html").collect();
        assert_eq!(html.len(), 1, "{file}");
        assert_eq!(html[0].attribute("lang"), Some("en"));
        // The root says which page it is: its lead colors, on a long page
        // that a second bar stands under the first, and on the home page
        // that the first script may play the intro.
        let class = if LONG_PAGES.contains(&file) {
            format!("{} long", page.theme)
        } else {
            page.theme.to_owned()
        };
        assert_eq!(html[0].attribute("class"), Some(class.as_str()), "{file}");
        let marked_home = html[0].attribute("data-page");
        assert_eq!(marked_home, (file == HOME).then_some("home"), "{file}");

        // A title and a description of its own, for a tab, a bookmark and a
        // search result.
        let titles: Vec<_> = named("title").collect();
        assert_eq!(titles.len(), 1, "{file}");
        let title = flat(&titles[0].text);
        assert!(title.contains("Briven"), "{file}: the title");
        assert!((10..=70).contains(&title.len()), "{file}: `{title}`");
        assert!(
            titles_seen.insert(title.clone()),
            "two pages are titled `{title}`"
        );
        let description =
            meta("name", "description").unwrap_or_else(|| panic!("{file}: a description"));
        assert!(
            (40..=180).contains(&description.len()),
            "{file}: the description has {} characters",
            description.len()
        );
        assert!(
            descriptions_seen.insert(description.clone()),
            "two pages are described as `{description}`"
        );
        // A page with an address says the same to a preview; the 404 page
        // asks not to be listed and offers no preview.
        match page.url {
            Some(url) => {
                assert_eq!(meta("property", "og:type").as_deref(), Some("website"));
                assert_eq!(meta("property", "og:url"), Some(format!("{ORIGIN}{url}")));
                assert_eq!(meta("property", "og:title"), Some(title), "{file}");
                assert_eq!(meta("property", "og:description"), Some(description));
                assert_eq!(meta("name", "robots"), None, "{file}");
            }
            None => {
                assert_eq!(meta("name", "robots").as_deref(), Some("noindex"));
                let preview =
                    named("meta").any(|element| element.attributes.contains_key("property"));
                assert!(!preview, "{file}: no preview");
            }
        }
        let viewport = named("meta").any(|element| {
            element.attribute("name") == Some("viewport")
                && element.attributes["content"] == "width=device-width, initial-scale=1"
        });
        assert!(
            viewport,
            "{file}: the page fits a small screen and can be zoomed"
        );

        // One main heading, and no level is skipped on the way down.
        let levels: Vec<u8> = elements
            .iter()
            .filter_map(|element| element.name.strip_prefix('h')?.parse().ok())
            .collect();
        assert_eq!(
            levels.iter().filter(|level| **level == 1).count(),
            1,
            "{file}"
        );
        assert_eq!(levels[0], 1, "{file}: the first heading is the main one");
        for pair in levels.windows(2) {
            assert!(pair[1] <= pair[0] + 1, "{file}: heading levels {levels:?}");
        }
        let main_heading = named("h1").next().expect("counted");
        assert!(
            !flat(&main_heading.text).is_empty(),
            "{file}: the main heading"
        );
        // Every heading has an id of its own, so that a link can lead to
        // it. That no two are the same is checked with all ids, below.
        let mut headings = 0;
        for heading in &elements {
            if !matches!(heading.name.as_str(), "h1" | "h2" | "h3" | "h4") {
                continue;
            }
            headings += 1;
            let id = heading.attribute("id").unwrap_or("");
            assert!(
                !id.is_empty() && !id.starts_with(|c: char| c.is_ascii_digit()),
                "{file}: the heading `{}` has the id `{id}`",
                flat(&heading.text)
            );
        }
        assert_eq!(
            headings,
            levels.len(),
            "{file}: every heading was looked at"
        );

        // Ids are unique, and whatever refers to one finds it.
        let ids: Vec<&str> = elements
            .iter()
            .filter_map(|element| element.attribute("id"))
            .collect();
        let distinct: BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(ids.len(), distinct.len(), "{file}: an id is used twice");
        for element in &elements {
            for key in ["aria-labelledby", "aria-controls"] {
                for id in element.attribute(key).unwrap_or("").split_whitespace() {
                    assert!(distinct.contains(id), "{file}: {key} `{id}`");
                }
            }
            if let Some(fragment) = element.attribute("href").and_then(|h| h.strip_prefix('#')) {
                assert!(distinct.contains(fragment), "{file}: #{fragment}");
            }
            if element.name == "section" {
                let labelled = element.attributes.contains_key("aria-labelledby");
                assert!(labelled, "{file}: a section without a name");
            }
            // The order of the page is the order of the keyboard.
            if let Some(tabindex) = element.attribute("tabindex") {
                assert_eq!(tabindex, "-1", "{file}: tabindex `{tabindex}`");
            }
        }

        // One main region. Every link says where it goes, and links with the
        // same words go to the same place.
        let mains: Vec<_> = named("main").collect();
        assert_eq!(mains.len(), 1, "{file}");
        assert_eq!(mains[0].attribute("id"), Some("main"));
        let mut destinations: BTreeMap<String, &str> = BTreeMap::new();
        for link in named("a") {
            let href = link.attribute("href");
            let href = href.unwrap_or_else(|| panic!("{file}: a link without href"));
            let label = link.label();
            assert!(!label.is_empty(), "{file}: a link without text");
            // What a sighted visitor reads on it is part of its name.
            assert!(label.contains(&flat(&link.text)), "{file}: `{label}`");
            let other = destinations.insert(label.clone(), href);
            assert!(
                other.is_none_or(|other| other == href),
                "{file}: two links read `{label}`"
            );
        }

        // Every button is a button, has a name of its own, and that name
        // starts with the words on it.
        let mut button_names = BTreeSet::new();
        for button in named("button") {
            assert_eq!(button.attribute("type"), Some("button"), "{file}");
            let name = match button.attribute("aria-labelledby") {
                Some(ids) => ids
                    .split_whitespace()
                    .map(|id| {
                        let labels = elements.iter().find(|e| e.attribute("id") == Some(id));
                        flat(&labels.expect("checked above").text)
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
                None => button.label(),
            };
            assert!(!name.is_empty(), "{file}: a button without a name");
            assert!(
                button_names.insert(name.clone()),
                "{file}: two buttons read `{name}`"
            );
        }

        // A button that copies says what it copies: its name starts with
        // the word on it, and no two on a page have the same name (checked
        // above). The word it shows after a copy is on the page, hidden
        // from assistive technology, which hears it from the status place.
        // And what it copies is on the page: the code of the window it
        // stands in, or the block that it names.
        let copies = with_class(&elements, "copy");
        assert_eq!(
            !copies.is_empty(),
            COPY_PAGES.contains(&file),
            "{file}: buttons that copy"
        );
        for (at, button) in &copies {
            assert_eq!(button.name, "button", "{file}: what copies is a button");
            let name = button.attribute("aria-label");
            let name = name.unwrap_or_else(|| panic!("{file}: a copy button without a label"));
            let word = text_in(&elements, *at, "copy-idle");
            assert!(
                word == "Copy" || word == "Copy JSON",
                "{file}: a copy button reads `{word}`"
            );
            assert!(
                name.starts_with(&format!("{word} ")) && name.len() > word.len() + 8,
                "{file}: `{name}` starts with `{word}` and says what is copied"
            );
            let faces: Vec<&Element> = elements
                .iter()
                .enumerate()
                .filter(|(inner, _)| {
                    inside(&elements, *inner, |parent| std::ptr::eq(parent, *button))
                })
                .map(|(_, face)| face)
                .filter(|face| face.name == "span")
                .collect();
            assert_eq!(faces.len(), 2, "{file}: `{name}` has two faces");
            assert!(faces[0].has_class("copy-idle") && faces[1].has_class("copy-done"));
            assert_eq!(faces[0].attribute("aria-hidden"), None, "{file}");
            assert_eq!(faces[1].attribute("aria-hidden"), Some("true"), "{file}");
            assert_eq!(flat(&faces[1].text), "Copied", "{file}: `{name}`");
            let source = match button.attribute("data-from") {
                Some(id) => elements
                    .iter()
                    .position(|element| element.attribute("id") == Some(id))
                    .unwrap_or_else(|| panic!("{file}: `{name}` copies #{id}, which is not there")),
                None => {
                    let window = elements
                        .iter()
                        .enumerate()
                        .filter(|(_, window)| window.has_class("code"))
                        .filter(|(_, window)| {
                            inside(&elements, *at, |parent| std::ptr::eq(parent, *window))
                        })
                        .map(|(window, _)| window)
                        .next_back()
                        .unwrap_or_else(|| panic!("{file}: `{name}` stands in no window"));
                    elements
                        .iter()
                        .enumerate()
                        .position(|(inner, element)| {
                            element.name == "code"
                                && inside(&elements, inner, |parent| {
                                    std::ptr::eq(parent, &elements[window])
                                })
                        })
                        .unwrap_or_else(|| panic!("{file}: `{name}` has no code to copy"))
                }
            };
            assert_eq!(elements[source].name, "code", "{file}: `{name}`");
            assert!(
                !elements[source].text.trim().is_empty(),
                "{file}: `{name}` copies nothing"
            );
            // A block that is copied is in a block of code, so that it
            // keeps its line breaks.
            let block = elements[source].parent.expect("a parent");
            assert_eq!(elements[block].name, "pre", "{file}: `{name}`");
        }

        // Every numbered section has a mark at the end of its label: a link
        // to the section itself, which a script also copies. Its name says
        // what it is and which section it means, the mark itself is a
        // drawing, and the words shown after a copy are on the page.
        let marks = with_class(&elements, "anchor");
        let mut numbered = 0;
        for (at, section) in elements.iter().enumerate() {
            if section.name != "section" || !section.has_class("section") {
                continue;
            }
            numbered += 1;
            let id = section.attribute("id");
            let id = id.unwrap_or_else(|| panic!("{file}: a numbered section without an id"));
            let own: Vec<&Element> = marks
                .iter()
                .filter(|(inner, _)| {
                    inside(&elements, *inner, |parent| std::ptr::eq(parent, section))
                })
                .map(|(_, mark)| *mark)
                .collect();
            assert_eq!(own.len(), 1, "{file}: #{id} has one mark");
            let mark = own[0];
            assert_eq!(mark.name, "a", "{file}: #{id}");
            assert_eq!(mark.attribute("href"), Some(format!("#{id}").as_str()));
            let label = text_in(&elements, at, "label-name");
            assert_eq!(
                mark.attribute("aria-label"),
                Some(format!("Link to this section: {label}").as_str()),
                "{file}: #{id}"
            );
            assert!(
                mark.text.is_empty(),
                "{file}: the mark of #{id} is a drawing"
            );
            assert_eq!(mark.attribute("data-done"), Some("Link copied"), "{file}");
            // It stands in no window of code, so the script takes its
            // address and not a block.
            let place = marks
                .iter()
                .find(|(_, other)| std::ptr::eq(*other, mark))
                .map(|(inner, _)| *inner)
                .expect("the mark is one of the marks");
            assert!(
                !inside(&elements, place, |parent| parent.has_class("code")),
                "{file}: the mark of #{id} stands in a window of code"
            );
        }
        assert_eq!(
            marks.len(),
            numbered,
            "{file}: a mark for every numbered section"
        );
        assert_eq!(
            numbered > 0,
            page.url.is_some(),
            "{file}: every page with an address has numbered sections"
        );
        let done = elements
            .iter()
            .filter(|element| element.attributes.contains_key("data-done"))
            .count();
        assert_eq!(
            done,
            marks.len(),
            "{file}: only a mark has words for a copy"
        );

        // A list without bullets keeps its meaning for screen readers that
        // drop it together with the bullets.
        for list in elements
            .iter()
            .filter(|element| matches!(element.name.as_str(), "ul" | "ol"))
        {
            assert_eq!(list.attribute("role"), Some("list"), "{file}: a list");
        }

        // Every drawing is decoration: what it shows is also said in words
        // next to it. The canvas of the scene is too. Nothing that is hidden
        // from assistive technology can take the keyboard focus.
        for (at, element) in elements.iter().enumerate() {
            if element.name == "svg" {
                assert_eq!(element.attribute("aria-hidden"), Some("true"), "{file}");
                assert!(element.attributes.contains_key("viewBox"), "{file}");
            }
            if element.name == "canvas" {
                let hidden = inside(&elements, at, |parent| {
                    parent.attribute("aria-hidden") == Some("true")
                });
                assert!(hidden, "{file}: the canvas is decoration");
                assert!(element.text.is_empty(), "{file}: a canvas with text");
            }
            if let Some(hidden) = element.attribute("aria-hidden") {
                assert_eq!(hidden, "true", "{file}: aria-hidden is `true` or absent");
            }
            if matches!(element.name.as_str(), "a" | "button") {
                let hidden = element.attribute("aria-hidden").is_some()
                    || inside(&elements, at, |parent| {
                        parent.attribute("aria-hidden").is_some()
                    });
                assert!(
                    !hidden,
                    "{file}: a hidden <{}> can be focused",
                    element.name
                );
            }
        }

        // Places where a script announces a change are empty until it does.
        // The home page announces the switch. A page with something that
        // copies, a button or the mark of a section, announces the copy in
        // one place at the end of its main region. The 404 page has
        // neither, and no script, and announces nothing.
        for element in &elements {
            if element.attribute("role") == Some("status") {
                assert!(element.text.is_empty(), "{file}: a status with text");
            }
            if let Some(live) = element.attribute("aria-live") {
                assert_eq!(live, "polite", "{file}");
                assert_eq!(element.attribute("role"), Some("status"), "{file}");
            }
        }
        let announced = elements
            .iter()
            .filter(|element| element.attribute("role") == Some("status"))
            .count();
        let switches = elements
            .iter()
            .filter(|element| element.attribute("role") == Some("switch"))
            .count();
        let copying = !copies.is_empty() || !marks.is_empty();
        assert_eq!(switches, usize::from(file == HOME), "{file}: the switch");
        assert_eq!(copying, page.url.is_some(), "{file}: something copies");
        assert_eq!(announced, switches + usize::from(copying), "{file}");
        let places = with_class(&elements, "copy-status");
        assert_eq!(places.len(), usize::from(copying), "{file}");
        for (at, place) in places {
            assert_eq!(place.attribute("role"), Some("status"), "{file}");
            assert!(
                inside(&elements, at, |parent| parent.name == "main"),
                "{file}: the copy is announced in the main region"
            );
        }

        // The first link of every page skips the navigation.
        let first_link = named("a").next().expect("a link");
        assert_eq!(first_link.attributes["href"], "#main", "{file}");
        assert_eq!(flat(&first_link.text), "Skip to content", "{file}");

        // The menu button says what it opens and that it is closed. On the
        // 404 page, which runs no script, the stylesheet never shows it.
        let menus = with_class(&elements, "menu-toggle");
        assert_eq!(menus.len(), 1, "{file}");
        assert_eq!(menus[0].1.attribute("aria-expanded"), Some("false"));
        assert_eq!(menus[0].1.attribute("aria-controls"), Some("nav-links"));
    }
    let css = stylesheet();
    let rules = rules(&css);
    let displays: Vec<(&str, &str)> = rules
        .iter()
        .filter(|rule| rule.selector.contains(".menu-toggle"))
        .filter_map(|rule| Some((rule.selector.as_str(), rule.get("display")?)))
        .collect();
    assert_eq!(
        displays,
        [
            (".menu-toggle", "none"),
            ("html.js .menu-toggle", "inline-grid")
        ]
    );

    let elements = elements(HOME);

    // The demo's toggle is a switch: a button with a state and a name.
    let switches: Vec<_> = elements
        .iter()
        .filter(|element| element.attribute("role") == Some("switch"))
        .collect();
    assert_eq!(switches.len(), 1);
    assert_eq!(switches[0].name, "button");
    assert_eq!(switches[0].attribute("aria-checked"), Some("false"));
    assert!(switches[0].attributes.contains_key("aria-labelledby"));

    // The tabs, on the home page and in the quickstart: on each, one list
    // for the two kinds of system, one selected tab, and each tab and its
    // panel name each other. The list is marked as the choice of a system,
    // so that the script moves both pages' tabs together and keeps the
    // choice for the visit.
    let mut systems = Vec::new();
    for file in TAB_PAGES {
        let elements = self::elements(file);
        let lists: Vec<&Element> = elements
            .iter()
            .filter(|element| element.attribute("role") == Some("tablist"))
            .collect();
        assert_eq!(lists.len(), 1, "{file}: one list of tabs");
        assert_eq!(lists[0].attribute("aria-label"), Some("Operating system"));
        assert_eq!(lists[0].attribute("data-os"), Some(""), "{file}");
        let tabs: Vec<_> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| element.attribute("role") == Some("tab"))
            .collect();
        assert_eq!(tabs.len(), 2, "{file}");
        let selected: Vec<_> = tabs
            .iter()
            .filter(|(_, tab)| tab.attribute("aria-selected") == Some("true"))
            .collect();
        assert_eq!(selected.len(), 1, "{file}: one tab is selected");
        for (at, tab) in &tabs {
            assert_eq!(tab.name, "button", "{file}: a tab is a button");
            let in_list = inside(&elements, *at, |parent| std::ptr::eq(parent, lists[0]));
            assert!(in_list, "{file}: a tab stands in the named tab list");
            let chosen = tab.attribute("aria-selected") == Some("true");
            assert_eq!(tab.attribute("tabindex").is_none(), chosen, "one tab stop");
            let panel = elements
                .iter()
                .find(|element| element.attribute("id") == tab.attribute("aria-controls"))
                .expect("checked above");
            assert_eq!(panel.attribute("role"), Some("tabpanel"));
            assert_eq!(panel.attribute("aria-labelledby"), tab.attribute("id"));
            assert_eq!(panel.has_class("is-active"), chosen, "the shown panel");
            // Without scripts both panels are shown, each under words of
            // its own that name the system: a heading in the quickstart,
            // and on the home page, where the headline is the only heading
            // of the first screen, the title of the window.
            let within =
                |index: usize| inside(&elements, index, |parent| std::ptr::eq(parent, panel));
            let system = flat(&tab.text);
            if file == HOME {
                let titles: Vec<String> = with_class(&elements, "window-title")
                    .into_iter()
                    .filter(|(index, _)| within(*index))
                    .map(|(_, title)| flat(&title.text))
                    .collect();
                assert_eq!(titles.len(), 1, "{file}: a panel has one title");
                assert!(
                    titles[0].starts_with(&format!("Install on {system} (")),
                    "{file}: `{}` names {system}",
                    titles[0]
                );
            } else {
                let heading = elements
                    .iter()
                    .enumerate()
                    .find(|(index, element)| element.name == "h3" && within(*index));
                let heading = heading.expect("a panel has a heading").1;
                assert!(flat(&heading.text).starts_with(&system), "{file}");
            }
            systems.push(system);
        }
    }
    // Both pages name the two kinds of system with the same words, in the
    // same order, so that the one choice means the same on both.
    assert_eq!(
        systems,
        ["Windows", "macOS and Linux", "Windows", "macOS and Linux"]
    );
    // No other page has tabs.
    for page in &PAGES {
        let tabs = self::elements(page.file)
            .iter()
            .filter(|element| element.attribute("role") == Some("tab"))
            .count();
        assert_eq!(tabs > 0, TAB_PAGES.contains(&page.file), "{}", page.file);
    }

    // The questions on the home page, and the lists of the long pages,
    // open and close without a script: each is a `details` element whose
    // first child is its `summary`, and nothing is open in the markup.
    for page in &PAGES {
        let file = page.file;
        let elements = self::elements(file);
        for (at, element) in elements.iter().enumerate() {
            assert!(
                !element.attributes.contains_key("open"),
                "{file}: opened in the markup"
            );
            if element.name == "summary" {
                let parent = &elements[element.parent.expect("a parent")];
                assert_eq!(parent.name, "details", "{file}: a summary of nothing");
                assert!(!flat(&element.text).is_empty(), "{file}: an empty summary");
            }
            if element.name != "details" {
                continue;
            }
            let children: Vec<&Element> = elements
                .iter()
                .filter(|child| child.parent == Some(at))
                .collect();
            assert!(children.len() >= 2, "{file}: a `details` holds something");
            assert_eq!(
                children[0].name, "summary",
                "{file}: the summary comes first"
            );
            let summaries = children.iter().filter(|child| child.name == "summary");
            assert_eq!(summaries.count(), 1, "{file}: one summary");
        }
    }

    // The questions. Each is asked in a summary and answered under it, in
    // sentences that are checked against the repository's documents by the
    // test of statements, below. They stand in a numbered section of the
    // home page that the footer of every page links to.
    let elements = self::elements(HOME);
    let section = elements
        .iter()
        .position(|element| element.name == "section" && element.attribute("id") == Some("faq"))
        .expect("the home page has the questions");
    let questions = with_class(&elements, "faq-item");
    assert_eq!(questions.len(), 7, "seven questions");
    let mut asked = Vec::new();
    for (at, item) in &questions {
        assert_eq!(item.name, "details");
        assert!(inside(&elements, *at, |parent| {
            std::ptr::eq(parent, &elements[section])
        }));
        let children: Vec<&Element> = elements
            .iter()
            .filter(|child| child.parent == Some(*at))
            .collect();
        assert_eq!(children.len(), 2, "a question and its answer");
        let question = flat(&children[0].text);
        assert!(question.ends_with('?'), "`{question}` is a question");
        assert!(children[1].has_class("faq-answer"));
        assert!(
            flat(&children[1].text).len() >= 80,
            "`{question}` has an answer"
        );
        asked.push(question);
    }
    assert_eq!(
        asked,
        [
            "How is this different from Postman and Newman, Hurl, or contract testing like Pact?",
            "Does it need my production keys?",
            "Does anything get sent to Briven, or to a server?",
            "Which APIs work?",
            "Can I run it in CI?",
            "Is it free?",
            "Is it production-ready?",
        ]
    );
    assert!(FOOTER[0].1.contains(&("FAQ", "/#faq")));

    // The list of a long page: every numbered section of the page, in its
    // order, under the name its label has, twice: as a rail for a wide
    // window and as a list that opens for a narrow one. The stylesheet
    // shows one of the two. The other pages have no list.
    for page in &PAGES {
        let file = page.file;
        let elements = self::elements(file);
        let lists: Vec<(usize, &Element)> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| {
                element.name == "nav" && element.attribute("aria-label") == Some("On this page")
            })
            .collect();
        let sections: Vec<(String, String)> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| element.name == "section" && element.has_class("section"))
            .map(|(at, section)| {
                (
                    format!("#{}", section.attributes["id"]),
                    text_in(&elements, at, "label-name"),
                )
            })
            .collect();
        // On every page the sections are numbered in their order, out of
        // how many the page has.
        let numbers = with_class(&elements, "num");
        let totals = with_class(&elements, "of");
        assert_eq!(numbers.len(), sections.len(), "{file}: a number each");
        assert_eq!(totals.len(), sections.len(), "{file}: out of how many");
        for (at, (number, of)) in numbers.into_iter().zip(totals).enumerate() {
            assert_eq!(flat(&number.1.text), format!("{:02}", at + 1), "{file}");
            assert_eq!(
                flat(&of.1.text),
                format!("/{:02}", sections.len()),
                "{file}"
            );
        }
        if !LONG_PAGES.contains(&file) {
            assert!(lists.is_empty(), "{file}: a list of sections");
            assert!(with_class(&elements, "toc-drop").is_empty(), "{file}");
            continue;
        }
        assert!(sections.len() >= 4, "{file}: a long page");
        // Both have the same name. Only one of them is shown at a time,
        // so a reader never meets two landmarks called alike, and neither
        // name says how the list looks.
        let labels: Vec<&str> = lists
            .iter()
            .map(|(_, list)| list.attributes["aria-label"].as_str())
            .collect();
        assert_eq!(labels, ["On this page", "On this page"], "{file}");
        for (at, list) in &lists {
            let links: Vec<(String, String)> = elements
                .iter()
                .enumerate()
                .filter(|(inner, link)| {
                    link.name == "a"
                        && inside(&elements, *inner, |parent| std::ptr::eq(parent, *list))
                })
                .map(|(inner, link)| {
                    // The number before a name is decoration; the name is
                    // what is left of the link's text.
                    let number = text_in(&elements, inner, "toc-num");
                    let name = flat(&link.text);
                    let name = name.strip_prefix(number.as_str()).expect("a number");
                    (link.attributes["href"].clone(), name.trim().to_owned())
                })
                .collect();
            assert_eq!(links, sections, "{file}: the list of sections");
            // The first is the one that opens, the second the rail.
            let opens = inside(&elements, *at, |parent| {
                parent.name == "details" && parent.has_class("toc-drop")
            });
            assert_eq!(opens, *at == lists[0].0, "{file}");
            assert_eq!(!opens, list.has_class("toc"), "{file}");
        }
    }
    let shown = |selector: &str, within: &[&str]| -> Option<&str> {
        rules
            .iter()
            .find(|rule| rule.selector == selector && rule.within == within)
            .and_then(|rule| rule.get("display"))
    };
    assert_eq!(shown(".toc", &[]), Some("none"));
    assert_eq!(shown(".toc", &["@media (min-width: 80em)"]), Some("grid"));
    assert_eq!(
        shown(".toc-drop", &["@media (min-width: 80em)"]),
        Some("none")
    );
}

#[test]
fn text_keeps_its_contrast_on_every_surface() {
    let css = stylesheet();
    let colors = palette(&css);
    let rules = rules(&css);
    let wash = |name: &str| format!("{name}-wash");
    let deep = |name: &str| format!("{name}-deep");

    // The grain. One layer lies over everything a page shows: white, with
    // an alpha that the matrix of noise.svg takes from the noise, drawn at
    // the opacity below. `GRAIN` is the share of white that this lays over
    // a page on average, and every figure of this test is taken as a page
    // draws it: plain, and under the grain. Whoever changes the matrix or
    // the opacity has to measure that share again.
    let grain = text("site/noise.svg");
    assert!(
        grain.contains("<feColorMatrix values=\"0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0.6 0 0 0 -0.12\"/>")
    );
    let layers: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.selector == "body::after")
        .collect();
    assert_eq!(layers.len(), 1, "one rule draws the grain");
    assert!(layers[0].within.is_empty());
    let layer: Vec<(&str, &str)> = layers[0]
        .declarations
        .iter()
        .map(|(property, value)| (property.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        layer,
        [
            ("content", "\"\""),
            ("position", "fixed"),
            ("z-index", "70"),
            ("inset", "0"),
            ("background-image", "url(noise.svg)"),
            ("background-size", "240px 240px"),
            ("opacity", "0.24"),
            ("pointer-events", "none"),
        ]
    );
    // The matrix gives the grain an alpha of 0.6 times the noise less 0.12,
    // and the noise averages one half: 0.18. Times the opacity, that is the
    // share of white; the test's figure is that, rounded up.
    let opacity: f64 = value_of(&rules, "body::after", "opacity")
        .parse()
        .expect("the opacity of the grain is a number");
    let share = opacity * (0.6 * 0.5 - 0.12);
    assert!(
        share < GRAIN && GRAIN < share + 0.005,
        "the grain lays {share:.4} white over a page, and the test takes {GRAIN}"
    );
    // The grain takes contrast from light text on a dark surface and from
    // dark text on a light one, and it gives none to a pair that has none.
    let (black, white) = ([0.0; 3], [255.0; 3]);
    assert!(drawn(black, white) < contrast_of(black, white));
    assert!(drawn(white, black) < contrast_of(white, black));
    assert!(drawn(black, white) > 19.0, "and it takes little");
    assert!((drawn(white, white) - 1.0).abs() < 1e-9);

    // Every pair of a text color and the surface it is used on. A filled
    // button has the canvas color as its text. The two colors with a
    // meaning also stand on a wash of their own: a badge, a failing line.
    let mut pairs: Vec<(String, String)> = Vec::new();
    for text in TEXT_COLORS {
        for surface in SURFACES {
            pairs.push((text.to_owned(), surface.to_owned()));
        }
        for signal in SIGNALS {
            pairs.push((text.to_owned(), wash(signal)));
        }
    }
    for color in ACCENTS.iter().chain(&SIGNALS) {
        for surface in SURFACES {
            pairs.push(((*color).to_owned(), surface.to_owned()));
        }
        pairs.push(("bg".to_owned(), (*color).to_owned()));
    }
    for signal in SIGNALS {
        pairs.push((signal.to_owned(), wash(signal)));
    }
    pairs.push(("bg".to_owned(), "text".to_owned()));

    // Every color is one that a pair checks, a glow, or a hairline.
    let names: BTreeSet<String> = colors.keys().cloned().collect();
    let mut checked: BTreeSet<String> = pairs
        .iter()
        .flat_map(|(text, background)| [text.clone(), background.clone()])
        .collect();
    checked.extend(ACCENTS.iter().map(|name| deep(name)));
    checked.extend(DECORATIVE.iter().map(|name| (*name).to_owned()));
    assert_eq!(names, checked);

    for (text, background) in &pairs {
        let ratio = drawn(exact(colors[text]), exact(colors[background]));
        assert!(
            ratio >= MIN_CONTRAST,
            "--{text} on --{background} is {ratio:.2}:1 as it is drawn"
        );
    }

    // The measure itself: black on white is 21:1, and a color has no
    // contrast with itself.
    assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-9);
    assert!((contrast([18, 52, 86], [18, 52, 86]) - 1.0).abs() < 1e-9);
    // A known failure: #777777 on white is below 4.5:1.
    assert!(contrast([0x77, 0x77, 0x77], [255, 255, 255]) < MIN_CONTRAST);
    // The hairlines would fail as text, which is why no text has their color.
    assert!(contrast(colors["line-2"], colors["bg"]) < MIN_CONTRAST);
    // A mix is the share of each color: half black on white is mid gray, and
    // nothing of a color leaves what is under it.
    assert_eq!(mix([0.0; 3], 0.5, [255.0; 3]), [127.5; 3]);
    assert_eq!(mix([9.0; 3], 0.0, [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);

    // Gradients. A headline, a filled button and a few marks run from a
    // theme's first lead color to its second, and from no other color: every
    // point of that run keeps the contrast, as text on each surface and as
    // the fill under text in the canvas color.
    let mut runs = 0;
    for rule in &rules {
        for (property, value) in &rule.declarations {
            if !value.contains("linear-gradient(") || !value.contains("var(--lead-") {
                continue;
            }
            runs += 1;
            assert!(
                !value.contains("var(--lead-c)"),
                "{}: {property} runs to a third color",
                rule.selector
            );
        }
    }
    assert!(runs >= 10, "the stylesheet has gradients to check");
    for (theme, values) in THEMES {
        let (from, to) = (exact(colors[values[0]]), exact(colors[values[1]]));
        assert_ne!(values[0], values[1], "{theme}: a gradient needs two colors");
        for step in 0..=10 {
            let point = mix(to, f64::from(step) / 10.0, from);
            for surface in SURFACES {
                let ratio = drawn(point, exact(colors[surface]));
                assert!(
                    ratio >= MIN_CONTRAST,
                    "{theme}: the gradient at {step}/10 on --{surface} is {ratio:.2}:1"
                );
            }
            let ratio = drawn(exact(colors["bg"]), point);
            assert!(
                ratio >= MIN_CONTRAST,
                "{theme}: --bg on the gradient at {step}/10 is {ratio:.2}:1"
            );
        }
    }

    // Glows. A glow is a circle of a deeper color that fades to nothing at
    // its rim; where it is strongest, the canvas under the text is a mix of
    // the two. How strong: the share of the color at the middle, times the
    // opacity of the glow.
    let opacity = |selector: &str| -> f64 {
        let value = value_of(&rules, selector, "opacity");
        value
            .parse()
            .unwrap_or_else(|_| panic!("{selector}: opacity `{value}`"))
    };
    let share = |value: &str, name: &str| -> f64 {
        let (_, rest) = value
            .split_once(&format!("color-mix(in srgb, var(--{name}) "))
            .unwrap_or_else(|| panic!("a mix of --{name} in `{value}`"));
        let (percent, rest) = rest.split_once('%').expect("a share in percent");
        assert!(
            rest.starts_with(", transparent)"),
            "--{name} is mixed with nothing"
        );
        percent.parse::<f64>().expect("a number") / 100.0
    };
    let mut strongest: f64 = 0.0;
    for name in ["glow-a", "glow-b", "glow-c"] {
        let value = value_of(&rules, &format!(".{name}"), "background");
        assert!(
            value.starts_with("radial-gradient(closest-side, "),
            "{value}"
        );
        assert!(value.ends_with(", transparent)"), "{value}");
        strongest = strongest.max(share(value, name));
    }
    let hero = opacity(".glow") * strongest;
    let low = opacity(".aurora.low .glow") * strongest;
    // Since the second round of feedback a first screen is lit by less than
    // half of a glow's color, and nothing else by more than 30%.
    assert!(low < hero && hero < 0.5, "{low} {hero}");
    assert!(low <= 0.3, "{low}");

    // Where the glows are. A page has one aurora at full strength, behind
    // its first screen, and a weaker one behind its closing lines. The 404
    // page, which is one screen, has the weaker one alone. No numbered
    // section holds one: there the page is the dark canvas, and its color
    // comes from what stands on it. (On the home page the field of the
    // first screen stays in the window while the demo passes; the demo
    // holds no glow of its own.)
    assert!(!css.contains(".aurora.side"), "no glow beside a section");
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let first_section = elements
            .iter()
            .position(|element| element.name == "section" && element.has_class("section"));
        let (mut strong, mut weak) = (0, 0);
        for (at, aurora) in with_class(&elements, "aurora") {
            let hidden = aurora.attribute("aria-hidden") == Some("true")
                || inside(&elements, at, |parent| {
                    parent.attribute("aria-hidden") == Some("true")
                });
            assert!(hidden, "{file}: an aurora is decoration");
            let in_section = inside(&elements, at, |parent| {
                parent.name == "section" && parent.has_class("section")
            });
            assert!(!in_section, "{file}: a glow behind a numbered section");
            let glows = with_class(&elements, "glow")
                .into_iter()
                .filter(|(inner, _)| {
                    inside(&elements, *inner, |parent| std::ptr::eq(parent, aurora))
                })
                .count();
            if aurora.has_class("low") {
                weak += 1;
                assert_eq!(glows, 2, "{file}: a weaker aurora has two glows");
                let closing = inside(&elements, at, |parent| {
                    parent.has_class("closing") || parent.has_class("lost")
                });
                assert!(
                    closing,
                    "{file}: the weaker aurora is behind the last lines"
                );
            } else {
                strong += 1;
                assert_eq!(glows, 3, "{file}: an aurora has three glows");
                assert!(
                    first_section.is_none_or(|first| at < first),
                    "{file}: the aurora is behind the first screen"
                );
            }
        }
        assert_eq!(strong, usize::from(page.url.is_some()), "{file}");
        assert_eq!(weak, 1, "{file}");
        let glows = with_class(&elements, "glow").len();
        assert_eq!(
            glows,
            3 * strong + 2 * weak,
            "{file}: no glow outside an aurora"
        );
    }
    let canvas = exact(colors["bg"]);
    let on_glow = |text: &str, accent: &str, strength: f64, under: Mixed| {
        let surface = mix(exact(colors[&deep(accent)]), strength, under);
        drawn(exact(colors[text]), surface)
    };
    let mut small_text_fails_somewhere = false;
    for accent in ACCENTS {
        // Behind a page's first screen the glows are at full strength: the
        // two brighter text colors keep AA on them.
        for text in ["text", "text-2"] {
            let ratio = on_glow(text, accent, hero, canvas);
            assert!(
                ratio >= MIN_CONTRAST,
                "--{text} on the strongest --{accent}-deep glow is {ratio:.2}:1"
            );
        }
        // Behind the closing lines they are weaker, so that the dimmest
        // text color keeps AA on them too.
        let ratio = on_glow("text-3", accent, low, canvas);
        assert!(
            ratio >= MIN_CONTRAST,
            "--text-3 on a low --{accent}-deep glow is {ratio:.2}:1"
        );
        small_text_fails_somewhere |= on_glow("text-3", accent, hero, canvas) < MIN_CONTRAST;
    }
    // Which is why site/DESIGN.md keeps the dimmest text color off the open
    // canvas of a first screen.
    assert!(small_text_fails_somewhere);

    // The same colors light a corner of a card and the sheet of the menu.
    // A light of at most 28% is weak enough for the dimmest text on the
    // card's surface as a page draws it, under the grain, and no light is
    // stronger: since the second round of feedback the sheet of the menu
    // is at that limit too. (At 30% the dimmest text on a lit card was
    // 4.49:1 under the grain.) Its text is checked again below.
    let mut lights = 0;
    let mut sheet: f64 = 0.0;
    for rule in &rules {
        if matches!(rule.selector.as_str(), ".glow-a" | ".glow-b" | ".glow-c") {
            continue;
        }
        for (property, value) in &rule.declarations {
            if !value.contains("var(--glow-") {
                assert!(!property.starts_with("--glow-") || rule.selector.starts_with(".t-"));
                continue;
            }
            if property.starts_with("--") {
                continue;
            }
            for name in ["glow-a", "glow-b", "glow-c"] {
                let mixed = format!("color-mix(in srgb, var(--{name}) ");
                for (at, _) in value.match_indices(&mixed) {
                    lights += 1;
                    let strength = share(&value[at..], name);
                    assert!(strength <= 0.28, "{}: a light of {strength}", rule.selector);
                    if rule.selector == "html.js .nav-links" {
                        sheet = sheet.max(strength);
                    }
                    for accent in ACCENTS {
                        for surface in ["bg", "bg-1"] {
                            let ratio = on_glow("text-3", accent, strength, exact(colors[surface]));
                            assert!(
                                ratio >= MIN_CONTRAST,
                                "{}: --text-3 on --{surface} lit by --{accent}-deep is {ratio:.2}:1",
                                rule.selector
                            );
                        }
                    }
                }
            }
            let counted = value.matches("var(--glow-").count();
            let mixes = value.matches("color-mix(in srgb, var(--glow-").count();
            assert_eq!(
                counted, mixes,
                "{}: a glow color that is not mixed",
                rule.selector
            );
        }
    }
    assert!(lights >= 4, "the stylesheet has lights to check");

    // The sheet of the menu. Its links have the first text color and their
    // numbers the second, which keep AA on its light. The link of the page
    // that is shown has the page's second lead color: it is display type,
    // for which AA asks 3:1.
    assert!(sheet > 0.2, "the sheet of the menu is lit");
    for accent in ACCENTS {
        for text in ["text", "text-2"] {
            let ratio = on_glow(text, accent, sheet, canvas);
            assert!(
                ratio >= MIN_CONTRAST,
                "--{text} on the sheet lit by --{accent}-deep is {ratio:.2}:1"
            );
        }
    }
    let on_sheet: Vec<(&str, &str)> = rules
        .iter()
        .filter(|rule| rule.selector.starts_with("html.js .nav-links"))
        .filter_map(|rule| Some((rule.selector.as_str(), rule.get("color")?)))
        .collect();
    assert_eq!(
        on_sheet,
        [
            ("html.js .nav-links a", "var(--text)"),
            ("html.js .nav-links a::before", "var(--text-2)"),
            (
                "html.js .nav-links a[aria-current=\"page\"]",
                "var(--lead-b)"
            ),
        ]
    );
    let link = rules
        .iter()
        .find(|rule| rule.selector == "html.js .nav-links a")
        .expect("found above");
    assert!(
        declared(link, "font").starts_with("500 clamp(2rem, "),
        "large text"
    );
    for (theme, values) in THEMES {
        for glow in [values[3], values[4]] {
            let surface = mix(exact(colors[glow]), sheet, canvas);
            let ratio = drawn(exact(colors[values[1]]), surface);
            assert!(
                ratio >= 3.0,
                "{theme}: the link of the shown page on the sheet is {ratio:.2}:1"
            );
        }
    }

    // No color is written anywhere but in the palette.
    for rule in &rules {
        for (property, value) in &rule.declarations {
            if rule.selector == ":root" && property.starts_with("--") {
                continue;
            }
            for literal in ["#", "rgb(", "rgba(", "hsl(", "hsla(", "oklch(", "lab("] {
                assert!(
                    !value.contains(literal),
                    "a color outside the palette: {property}: {value}"
                );
            }
        }
    }

    // The site has one look. It does not follow the system's color scheme,
    // and it tells the browser so. The color of the browser's own bars is
    // the canvas color.
    assert!(!css.contains("prefers-color-scheme"));
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let meta = |name: &str| {
            let found = elements
                .iter()
                .find(|element| element.attribute("name") == Some(name));
            found
                .unwrap_or_else(|| panic!("{file}: <meta name=\"{name}\">"))
                .attributes["content"]
                .clone()
        };
        assert_eq!(meta("color-scheme"), "dark", "{file}");
        assert_eq!(meta("theme-color"), hex(colors["bg"]), "{file}");
    }

    // site/DESIGN.md gives every token with the value the stylesheet has.
    let design = text("site/DESIGN.md");
    for (name, color) in &colors {
        let row = format!("| `--{name}` | `{}` |", hex(*color));
        assert!(design.contains(&row), "site/DESIGN.md has {row}");
    }
    for (name, value) in tokens(&css) {
        let written = name.starts_with("ease-") || name.starts_with("fs-");
        if written || matches!(name.as_str(), "gutter" | "section") {
            assert!(
                design.contains(&format!("`{value}`")),
                "site/DESIGN.md has the value of --{name}: {value}"
            );
        }
    }
    // And how strong the glows are, as this test measured them.
    for (kind, strength) in [("hero", hero), ("low", low)] {
        let row = format!("| {kind} | {strength:.3} |");
        assert!(design.contains(&row), "site/DESIGN.md has {row}");
    }
    assert!(
        !design.contains("| side |"),
        "site/DESIGN.md has no third kind"
    );
}

#[test]
fn every_page_has_lead_colors_of_its_own() {
    let css = stylesheet();
    let colors = palette(&css);
    let rules = rules(&css);

    // A theme is a class that names three lead colors and three glows, each
    // a color of the palette. Green and red are no theme's: they mean
    // passed and regressed wherever they are.
    for (theme, values) in THEMES {
        let selector = format!(".{theme}");
        let set: Vec<&Rule> = rules
            .iter()
            .filter(|rule| rule.selector == selector)
            .collect();
        assert_eq!(set.len(), 1, "one rule for {selector}");
        assert!(
            set[0].within.is_empty(),
            "{selector} holds for every window"
        );
        let declared: Vec<(String, String)> = THEME_PROPERTIES
            .iter()
            .zip(values)
            .map(|(property, value)| (format!("--{property}"), format!("var(--{value})")))
            .collect();
        assert_eq!(set[0].declarations, declared, "{selector}");
        for (at, value) in values.iter().enumerate() {
            assert!(colors.contains_key(*value), "{selector}: --{value}");
            let lead = at < 3;
            assert_eq!(ACCENTS.contains(value), lead, "{selector}: --{value}");
            assert!(
                !SIGNALS.iter().any(|signal| value.starts_with(signal)),
                "{selector}: --{value} is a color with a meaning"
            );
        }
        // The three leads are three colors, and each glow is the deeper
        // color of its lead.
        let leads: BTreeSet<&str> = values[..3].iter().copied().collect();
        assert_eq!(leads.len(), 3, "{selector}");
        for at in 0..3 {
            assert_eq!(values[at + 3], format!("{}-deep", values[at]), "{selector}");
        }
    }
    // No two themes lead with the same pair of colors.
    let leads: BTreeSet<(&str, &str)> = THEMES
        .iter()
        .map(|(_, values)| (values[0], values[1]))
        .collect();
    assert_eq!(leads.len(), THEMES.len());
    // Nothing else sets a theme's properties, so a page's colors are the
    // ones its root names.
    for rule in &rules {
        let theme = THEMES
            .iter()
            .any(|(theme, _)| rule.selector == format!(".{theme}"));
        for (property, _) in &rule.declarations {
            let of_a_theme = property
                .strip_prefix("--")
                .is_some_and(|name| THEME_PROPERTIES.contains(&name));
            assert!(!of_a_theme || theme, "{}: sets {property}", rule.selector);
        }
    }

    // Every page with an address has a theme of its own, on its root and on
    // nothing else of the page but cards that lead to another page.
    let own: BTreeSet<&str> = PAGES
        .iter()
        .filter(|page| page.url.is_some())
        .map(|page| page.theme)
        .collect();
    assert_eq!(own.len(), PAGES.len() - 1);
    assert_eq!(own, THEMES.iter().map(|(theme, _)| *theme).collect());
    for page in &PAGES {
        let elements = elements(page.file);
        for (at, element) in elements.iter().enumerate() {
            let themes: Vec<&str> = element
                .attribute("class")
                .unwrap_or("")
                .split_whitespace()
                .filter(|class| class.starts_with("t-"))
                .collect();
            if element.name == "html" {
                assert_eq!(themes, [page.theme], "{}", page.file);
                continue;
            }
            for theme in themes {
                assert!(own.contains(theme), "{}: `{theme}`", page.file);
                // A card in another page's colors leads to that page.
                let target = PAGES
                    .iter()
                    .find(|other| other.theme == theme && other.url.is_some());
                let target = target.expect("a theme of a page").url.expect("an address");
                let leads_there = element.attribute("href") == Some(target)
                    || elements.iter().enumerate().any(|(inner, link)| {
                        link.attribute("href") == Some(target)
                            && inside(&elements, inner, |parent| {
                                std::ptr::eq(parent, &elements[at])
                            })
                    });
                assert!(
                    leads_there,
                    "{}: a `{theme}` card leads to {target}",
                    page.file
                );
            }
        }
    }
}

#[test]
fn motion_changes_only_transform_and_opacity_and_stops_when_asked() {
    let css = stylesheet();
    let rules = rules(&css);

    // Transitions.
    assert!(!css.contains("transition-property"));
    let mut transitions = 0;
    for rule in &rules {
        for (property, value) in &rule.declarations {
            if property != "transition" {
                // A rule may say when a transition starts. What moves, and
                // for how long, is in the shorthand alone.
                let allowed = property == "transition-delay" || !property.starts_with("transition");
                assert!(allowed, "{}: {property}: {value}", rule.selector);
                continue;
            }
            transitions += 1;
            if value == "none !important" || value == "none" {
                continue;
            }
            for part in parts(value) {
                let moved = part.split(' ').next().expect("a property");
                assert!(MOVING.contains(&moved), "a transition of `{moved}`");
            }
        }
    }
    assert!(transitions >= 10, "the stylesheet has transitions to check");

    // Keyframes: what each changes, and that each is used.
    let mut defined = BTreeSet::new();
    for rule in &rules {
        let Some(name) = rule
            .within
            .last()
            .and_then(|at| at.strip_prefix("@keyframes "))
        else {
            continue;
        };
        defined.insert(name.to_owned());
        for (property, value) in &rule.declarations {
            assert!(
                MOVING.contains(&property.as_str()),
                "@keyframes {name}: {property}: {value}"
            );
        }
    }
    let mut played = BTreeSet::new();
    for rule in &rules {
        for (property, value) in &rule.declarations {
            if property != "animation" && property != "animation-name" {
                continue;
            }
            for part in parts(value) {
                let name = part.split(' ').next().expect("a name");
                if name != "none" {
                    played.insert(name.to_owned());
                }
            }
        }
    }
    assert_eq!(played, defined, "keyframes that are played and defined");
    assert!(!defined.is_empty());

    // Nothing else moves by itself: no scroll-driven animation, no smooth
    // scrolling by the stylesheet, and `will-change` only for what moves.
    for banned in [
        "animation-timeline",
        "scroll-timeline",
        "view-timeline",
        "scroll-behavior: smooth",
    ] {
        assert!(!css.contains(banned), "the stylesheet has `{banned}`");
    }
    for rule in &rules {
        for (property, value) in &rule.declarations {
            if property == "will-change" {
                for part in parts(value) {
                    assert!(
                        MOVING.contains(&part),
                        "{}: will-change {part}",
                        rule.selector
                    );
                }
            }
        }
    }

    // A visitor who asked the system for reduced motion gets none: the
    // stylesheet stops its own, and every script reads the same setting.
    let reduced: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.within == ["@media (prefers-reduced-motion: reduce)"])
        .collect();
    // With nothing left that moves, the box that pauses motion has nothing
    // to do, and is the one other thing this setting changes.
    assert_eq!(reduced.len(), 2, "two rules for reduced motion");
    assert_eq!(reduced[0].selector, "*, *::before, *::after");
    assert_eq!(reduced[1].selector, ".footer-motion");
    assert_eq!(
        reduced[1].declarations,
        [("display".to_owned(), "none".to_owned())]
    );
    for (property, value) in [
        ("animation", "none !important"),
        ("transition", "none !important"),
        ("scroll-behavior", "auto !important"),
    ] {
        assert_eq!(
            declared(reduced[0], property),
            value,
            "reduced motion: {property}"
        );
    }
    for name in OWN_SCRIPTS {
        let source = script(name);
        assert!(
            source.contains("'(prefers-reduced-motion: reduce)'"),
            "{name} reads the setting"
        );
    }

    // Between two pages nothing is animated: the browser loads the next
    // page as it always did. The site once had the browser cross-fade the
    // two pages (a cross-document view transition), which showed the bar
    // as a picture for the length of the move, and its text went soft. So
    // the stylesheet asks for no such transition and names nothing for
    // one, no page asks for one, and no script makes a move of its own.
    assert!(!css.contains("view-transition"), "a view transition");
    for page in &PAGES {
        let source = text(&format!("site/{}", page.file));
        assert!(!source.contains("view-transition"), "{}", page.file);
    }
    let own = own_scripts();
    for router in [
        "startViewTransition",
        "pushState",
        "replaceState",
        "popstate",
        "navigation.navigate",
    ] {
        assert!(!own.contains(router), "a script of the site has `{router}`");
    }
    // What a page does when it is loaded: its main region comes in once,
    // in under half a second, and only for a visitor who has not asked for
    // reduced motion. It fades in and rises by 12 px. The animation has no
    // fill mode, so it ends: one that held its last frame would keep the
    // region a layer of its own for good, and what is pinned to the window
    // inside it would be pinned to the region instead.
    let no_preference = ["@media (prefers-reduced-motion: no-preference)"];
    let of_main: Vec<&Rule> = rules
        .iter()
        .filter(|rule| {
            let main = rule
                .selector
                .split(", ")
                .any(|part| part == "main" || part.ends_with(" main"));
            let animated = rule
                .declarations
                .iter()
                .any(|(property, _)| property.starts_with("animation"));
            main && animated
        })
        .collect();
    assert_eq!(of_main.len(), 2, "two rules animate a main region");
    let (every, at_home) = (of_main[0], of_main[1]);
    assert_eq!(every.selector, "main");
    assert_eq!(every.within, no_preference);
    assert_eq!(
        every.declarations,
        [(
            "animation".to_owned(),
            "main-in 450ms var(--ease-out)".to_owned()
        )]
    );
    let frames = |name: &str| -> Vec<&Rule> {
        let within = format!("@keyframes {name}");
        rules
            .iter()
            .filter(|rule| rule.within == [within.as_str()])
            .collect()
    };
    let rise = frames("main-in");
    assert_eq!(rise.len(), 1, "main-in has one step");
    assert_eq!(rise[0].selector, "from");
    assert_eq!(
        rise[0].declarations,
        [
            ("opacity".to_owned(), "0".to_owned()),
            ("transform".to_owned(), "translateY(12px)".to_owned()),
        ]
    );
    // On the home page the region only fades. The demo there is pinned to
    // the window by the home page's script, and a region that moves would
    // take over that pin while it moves and shift what the script measures.
    assert_eq!(at_home.selector, "[data-page=\"home\"] main");
    assert_eq!(at_home.within, no_preference);
    assert_eq!(
        at_home.declarations,
        [("animation-name".to_owned(), "main-fade".to_owned())]
    );
    let fade = frames("main-fade");
    assert_eq!(fade.len(), 1, "main-fade has one step");
    assert_eq!(fade[0].selector, "from");
    assert_eq!(
        fade[0].declarations,
        [("opacity".to_owned(), "0".to_owned())]
    );
    assert!(script("home.js").contains("pin: true,"));
    // The bar, its backing and the grain take no part in that. The bar
    // does not stand in the main region, and neither does the intro of the
    // home page, which covers the whole window with the bar; and no rule
    // gives the bar, its backing or the grain an animation.
    for page in &PAGES {
        let elements = elements(page.file);
        for class in ["nav", "intro"] {
            let found = with_class(&elements, class);
            let wanted = usize::from(class == "nav" || page.file == HOME);
            assert_eq!(found.len(), wanted, "{}: `{class}`", page.file);
            for (at, _) in found {
                assert!(
                    !inside(&elements, at, |parent| parent.name == "main"),
                    "{}: `{class}` stands in the main region",
                    page.file
                );
            }
        }
    }
    for rule in &rules {
        let of_the_bar = rule.selector.split(", ").any(|part| {
            part == "body::after"
                || part.contains(".nav::before")
                || part.ends_with(".nav")
                || part.ends_with(".nav-bar")
        });
        if !of_the_bar {
            continue;
        }
        for (property, value) in &rule.declarations {
            assert!(
                !property.starts_with("animation"),
                "{}: {property}: {value}",
                rule.selector
            );
        }
    }
    // The bar's backing is right at the first paint. The first script of a
    // page, which runs before anything is painted, says from where the
    // page stands whether the backing is there, and keeps saying so, for
    // every visitor: before it reads the setting for reduced motion and
    // leaves. No other script does. The backing comes at once, so a page
    // that opens further down never shows it coming, and fades only when
    // it goes.
    let first = script("boot.js");
    let sticks = "  function stick() {\n    \
                  root.classList.toggle('is-stuck', window.scrollY > 12);\n  }\n  \
                  stick();\n  \
                  window.addEventListener('scroll', stick, { passive: true });\n";
    let stuck = first.find(sticks).expect("boot.js sets `is-stuck`");
    let leaves = first.find("return;").expect("boot.js leaves early");
    assert!(stuck < leaves, "boot.js sets `is-stuck` before it leaves");
    for name in ["main.js", "home.js", "scene.js"] {
        assert!(!script(name).contains("is-stuck"), "{name} has `is-stuck`");
    }
    assert_eq!(value_of(&rules, ".nav::before", "opacity"), "0");
    assert_eq!(
        value_of(&rules, ".nav::before", "transition"),
        "opacity 300ms var(--ease-out)"
    );
    let shown = ".is-stuck .nav::before, .nav.is-open::before";
    assert_eq!(value_of(&rules, shown, "opacity"), "1");
    assert_eq!(
        value_of(&rules, ".is-stuck .nav::before", "transition"),
        "none"
    );

    // What the home page's script moves: positions, scale and opacity, and
    // nothing that makes the browser lay the page out or paint it again on
    // every frame.
    let home = script("home.js");
    for moved in ["x:", "y:", "scale:", "scaleX:", "scaleY:", "opacity:"] {
        assert!(has_word(&home, moved), "home.js animates `{moved}`");
    }
    for costly in [
        "width:",
        "height:",
        "top:",
        "left:",
        "right:",
        "bottom:",
        "margin",
        "padding",
        "background",
        "color:",
        "borderColor",
        "boxShadow",
        "filter:",
        "clipPath",
        "fontSize",
        "letterSpacing",
        "borderRadius",
    ] {
        assert!(!has_word(&home, costly), "home.js animates `{costly}`");
    }
    assert!(has_word("{ width: 1 }", "width:") && !has_word("(min-width: 64em)", "width:"));
    // The other scripts animate with no library. What `main.js` writes on an
    // element is a custom property for the stylesheet's own transforms, the
    // scale of the progress line, and, when a page with notes is laid out,
    // where each note stands.
    for name in ["boot.js", "main.js", "scene.js"] {
        let source = script(name);
        for library in ["gsap", "ScrollTrigger", "Lenis"] {
            assert!(!source.contains(library), "{name} uses {library}");
        }
    }
    let main = script("main.js");
    let written: BTreeSet<&str> = main
        .match_indices(".style.")
        .map(|(at, _)| {
            let rest = &main[at + ".style.".len()..];
            let end = rest.find(['(', ' ']).expect("a call or an assignment");
            let call = rest[end..].starts_with('(');
            let quoted = rest[end + 2..].split('\'').next().expect("a name");
            if call && rest[end..].starts_with("('--") {
                &rest[..end]
            } else if call {
                &rest[..end + 2 + quoted.len()]
            } else {
                &rest[..end]
            }
        })
        .collect();
    assert_eq!(
        written,
        [
            "minHeight",
            "removeProperty",
            "removeProperty('min-height",
            "removeProperty('top",
            "setProperty",
            "top",
            "transform",
        ]
        .into()
    );
    for name in ["boot.js", "home.js", "scene.js"] {
        assert!(!script(name).contains(".style."), "{name} writes a style");
    }

    // Starting states that hide something exist only under classes that the
    // first script sets, so a page without scripts shows everything.
    let boot = script("boot.js");
    for class in ["'js'", "'motion'", "'demo-on'", "'intro-on'"] {
        assert!(boot.contains(class), "boot.js sets {class}");
    }
    // And the first script takes them away again when the second never
    // starts, for every visitor: the timer is set before anything returns.
    let timer = boot.find("setTimeout").expect("boot.js sets a timer");
    let leaves = boot.find("return;").expect("boot.js leaves early");
    assert!(timer < leaves, "the timer is set first");
    assert!(boot.contains("root.classList.remove('js', 'motion', 'demo-on', 'intro-on')"));
    // The second script does the same at once when its setup fails, and the
    // home page's script when a library is missing or its setup fails.
    assert!(main.contains(
        "root.classList.remove('js', 'motion', 'live', 'demo-on', 'intro-on', 'menu-open');"
    ));
    assert!(main.contains("rescue();\n    throw error;"));
    assert!(home.contains("root.classList.remove('demo-on', 'staged');"));
    assert!(home.contains("rescue();\n    throw error;"));
    // The intro of the home page never keeps a visitor from reading. It
    // covers the page for less than a second and a half, and takes no click
    // while it does; no delay that it puts on the first screen is longer;
    // and it ends at once when the visitor presses a key, clicks, taps or
    // scrolls. That it plays once in a browser is the flag in local
    // storage, which another test pins.
    let milliseconds = |value: &str| -> Vec<u32> {
        value
            .split(' ')
            .filter_map(|part| part.strip_suffix("ms")?.parse().ok())
            .collect()
    };
    let intro = rules
        .iter()
        .find(|rule| rule.selector == "html.intro-on .intro")
        .expect("the intro has a rule");
    assert_eq!(declared(intro, "pointer-events"), "none");
    let cover = milliseconds(declared(intro, "animation"));
    assert_eq!(cover.len(), 2, "the intro leaves after a delay");
    assert!(
        cover.iter().sum::<u32>() <= 1500,
        "the intro takes {cover:?}"
    );
    let mut waiting = 0;
    for rule in &rules {
        if !rule.selector.starts_with("html.intro-on ") {
            continue;
        }
        if let Some(delay) = rule.get("animation-delay") {
            waiting += 1;
            assert_eq!(milliseconds(delay).len(), 1, "{}: {delay}", rule.selector);
            assert!(milliseconds(delay)[0] <= 1500, "{}: {delay}", rule.selector);
        }
    }
    assert!(waiting >= 3, "the first screen waits for the intro");
    assert!(boot.contains(
        "['keydown', 'pointerdown', 'wheel', 'touchstart', 'scroll'].forEach(function (name) {"
    ));
    assert!(boot.contains("root.classList.remove('intro-on');"));
    assert!(boot.contains("{ once: true, passive: true, capture: true }"));
    assert_eq!(
        milliseconds("intro-out 450ms var(--ease-in-out) 700ms both"),
        [450, 700]
    );

    // A rule that hides something at the start names one of those classes.
    for rule in &rules {
        let hides = rule.get("opacity") == Some("0") || rule.get("visibility") == Some("hidden");
        let reveal = rule.selector.contains("[data-reveal");
        if hides && reveal {
            assert!(
                rule.selector
                    .split(", ")
                    .all(|each| each.starts_with("html.js.motion ")),
                "{}: hides before a script has run",
                rule.selector
            );
        }
    }
}

#[test]
fn what_moves_by_itself_can_be_paused() {
    let css = stylesheet();
    let rules = rules(&css);

    // Every page has one box, in its footer, and it is the only form
    // control of the site: a plain checkbox inside its label. So it has a
    // name, a state and a key of its own, also where no script runs.
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let of = |name: &str| -> Vec<usize> {
            elements
                .iter()
                .enumerate()
                .filter(|(_, element)| element.name == name)
                .map(|(at, _)| at)
                .collect()
        };
        let (boxes, labels) = (of("input"), of("label"));
        assert_eq!(boxes.len(), 1, "{file}: one box");
        assert_eq!(labels.len(), 1, "{file}: one label");
        let input = &elements[boxes[0]];
        let label = &elements[labels[0]];
        let attributes: Vec<(&str, &str)> = input
            .attributes
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            attributes,
            [("class", "pause-box"), ("type", "checkbox")],
            "{file}: a checkbox, unchecked, that sends nothing anywhere"
        );
        assert_eq!(input.parent, Some(labels[0]), "{file}: the box is labelled");
        assert_eq!(label.attribute("class"), Some("pause"), "{file}");
        assert_eq!(flat(&label.text), PAUSE_NAME, "{file}");
        assert!(
            inside(&elements, boxes[0], |parent| parent.name == "footer"),
            "{file}: the box is in the footer"
        );
        // The box that is drawn comes right after the real one, which the
        // rules for a checked and for a focused box rely on. It is a
        // drawing, so nothing reads it out.
        let mark = &elements[boxes[0] + 1];
        assert!(mark.has_class("pause-mark"), "{file}");
        assert_eq!(mark.parent, input.parent, "{file}");
        assert_eq!(mark.attribute("aria-hidden"), Some("true"), "{file}");
        // The paragraph around them is what a visitor who asked the system
        // for reduced motion does not get: nothing is left to pause. Its
        // class is its own, and not the one a script sets on the root.
        let line = &elements[label.parent.expect("a paragraph")];
        assert_eq!(line.name, "p", "{file}");
        assert_eq!(line.attribute("class"), Some("footer-motion"), "{file}");
    }
    assert!(SCRIPT_CLASSES.contains(&"motion"));

    // The real box is see-through over the drawn one and stays where the
    // keyboard and assistive technology find it. Checked and focused are
    // both drawn on the mark.
    let real: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.selector == ".pause-box")
        .collect();
    assert_eq!(real.len(), 1);
    assert_eq!(declared(real[0], "opacity"), "0");
    for hides in ["display", "visibility", "clip-path", "pointer-events"] {
        assert!(real[0].get(hides).is_none(), ".pause-box: {hides}");
    }
    assert_eq!(
        value_of(&rules, ".pause-box:checked + .pause-mark", "background"),
        "var(--lead-b)"
    );
    assert_eq!(
        value_of(&rules, ".pause-box:focus-visible + .pause-mark", "outline"),
        "2px solid var(--lead-b)"
    );
    assert_eq!(value_of(&rules, ".pause", "min-height"), "2.25rem");

    // Every loop of the stylesheet reads one property, and nothing else
    // does. The property says `running` until the box is checked: with
    // scripts through a class on the root, which is how the choice holds on
    // the next page, and without them through the box itself. The two are
    // rules of their own, so that a browser that cannot read the second
    // still reads the first.
    let mut loops = 0;
    for rule in &rules {
        let endless = rule
            .declarations
            .iter()
            .any(|(property, value)| property == "animation" && value.contains("infinite"));
        assert_eq!(
            rule.get("animation-play-state"),
            endless.then_some("var(--loops)"),
            "{}: a loop can be paused, and only a loop reads --loops",
            rule.selector
        );
        loops += usize::from(endless);
    }
    assert_eq!(loops, 12, "the loops of the stylesheet");
    assert_eq!(css.matches("var(--loops)").count(), loops);
    assert!(
        !css.contains("animation-iteration-count"),
        "a loop is written in the shorthand, where this test finds it"
    );
    for (selector, state) in [
        ("html", "running"),
        ("html.still", "paused"),
        ("html:has(.pause-box:checked)", "paused"),
    ] {
        assert_eq!(value_of(&rules, selector, "--loops"), state, "{selector}");
    }

    // With scripts the box sets the class, says so to the scripts that move
    // things themselves, and keeps the choice for the visit. What is read
    // back counts only if it is one of the two digits.
    let main = script("main.js");
    for line in [
        "var box = one('.pause-box');",
        "kept = window.sessionStorage.getItem('briven:still');",
        "box.checked = on;",
        "root.classList.toggle('still', on);",
        "document.dispatchEvent(new CustomEvent('briven:still'));",
        "set(kept === '1' || (kept !== '0' && box.checked));",
        "box.addEventListener('change', function () {",
        "window.sessionStorage.setItem('briven:still', box.checked ? '1' : '0');",
    ] {
        assert!(main.contains(line), "main.js has: {line}");
    }
    // The ticker of the home page does not advance while the class is set.
    let home = script("home.js");
    for line in [
        "var still = root.classList.contains('still');",
        "document.addEventListener('briven:still', function () {",
        "still = root.classList.contains('still');",
        "if (!inView || !width || still) {",
    ] {
        assert!(home.contains(line), "home.js has: {line}");
    }
    // The field asks for no further frame, and draws one frame as it stands
    // when the demo changes its mode, as it does for reduced motion.
    let scene = script("scene.js");
    for line in [
        "document.addEventListener('briven:still', say);",
        "still = said.still;",
        "if (!running || still) {",
        "if (reduce || still) {",
    ] {
        assert!(scene.contains(line), "scene.js has: {line}");
    }
    // Those are all the scripts that say the name, each of them spelled so.
    for name in OWN_SCRIPTS {
        let source = script(name);
        assert_eq!(
            source.contains("briven:still"),
            name != "boot.js",
            "{name}: hears the box"
        );
    }
}

#[test]
fn a_control_says_what_it_is_and_what_it_did() {
    let css = stylesheet();
    let rules = rules(&css);
    let main = script("main.js");
    let home = script("home.js");
    let within = |selector: &str, media: &[&str], property: &str| -> Option<String> {
        let found: Vec<&Rule> = rules
            .iter()
            .filter(|rule| rule.selector == selector && rule.within == media)
            .filter(|rule| rule.get(property).is_some())
            .collect();
        assert!(
            found.len() <= 1,
            "{selector} in {media:?}: {property} twice"
        );
        found
            .first()
            .map(|rule| declared(rule, property).to_owned())
    };

    // The menu button shows one of two words and is named by the one it
    // shows: the page hides the second from assistive technology, and the
    // script turns the two around when the sheet opens.
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        let button = with_class(&elements, "menu-toggle")[0].0;
        let words: Vec<(String, Option<&str>)> = with_class(&elements, "menu-label")
            .into_iter()
            .map(|(at, word)| {
                assert_eq!(elements[at].parent, Some(button), "{file}");
                (flat(&word.text), word.attribute("aria-hidden"))
            })
            .collect();
        assert_eq!(
            words,
            [
                ("Menu".to_owned(), None),
                ("Close".to_owned(), Some("true"))
            ],
            "{file}"
        );
        assert!(elements[button].attribute("aria-label").is_none(), "{file}");
    }
    for line in [
        "var words = all('.menu-label', toggle);",
        "words[0].setAttribute('aria-hidden', String(open));",
        "words[1].setAttribute('aria-hidden', String(!open));",
    ] {
        assert!(main.contains(line), "main.js has: {line}");
    }

    // The scroll cue fades as the page moves. Faded out, it is also out of
    // the keyboard's way: GSAP's `autoAlpha` hides what it brings to zero.
    assert!(home.contains(
        "gsap.to(element, { autoAlpha: 0, ease: 'none', \
         scrollTrigger: { start: 0, end: 240, scrub: true } });"
    ));
    assert_eq!(home.matches("one('.scroll-cue')").count(), 1);

    // A copy that the browser refuses is said too, in the words the page
    // has for it: for a block, which is then left selected for the
    // keyboard, and for the address of a section. No script holds those
    // words, and none falls back on a command that browsers are dropping.
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        for (_, place) in with_class(&elements, "copy-status") {
            for (key, said) in [
                (
                    "data-failed",
                    "Not copied. The text is selected instead: copy it with the keyboard.",
                ),
                (
                    "data-failed-link",
                    "Not copied. The address is in the address bar.",
                ),
            ] {
                assert_eq!(place.attribute(key), Some(said), "{file}: {key}");
            }
        }
    }
    for line in [
        "if (navigator.clipboard && navigator.clipboard.writeText) {",
        "return Promise.reject(new Error('no clipboard'));",
        "var file = code && code.closest('details');",
        "range.selectNodeContents(code);",
        "file.addEventListener('toggle', pick, { once: true });",
        "say(status.getAttribute(code ? 'data-failed' : 'data-failed-link'), 6000);",
    ] {
        assert!(main.contains(line), "main.js has: {line}");
    }
    let own = own_scripts();
    for gone in ["execCommand", "Not copied"] {
        assert!(!own.contains(gone), "a script of the site has `{gone}`");
    }
    // One line says every copy, and one timer empties it, so that an
    // earlier copy cannot empty what a later one said.
    assert_eq!(main.matches("status.textContent = ").count(), 2);
    assert!(main.contains("window.clearTimeout(clearing);"));

    // A link to a section lands its label just below what stays at the top
    // of the window: one bar, and on a long page in a narrow window two. In
    // a window too low for two the second bar does not follow the page.
    assert_eq!(
        within(".section[id]", &[], "scroll-margin-top").as_deref(),
        Some("calc(1rem - var(--section))")
    );
    assert_eq!(
        within("html", &[], "scroll-padding-top").as_deref(),
        Some("5rem")
    );
    let narrow = "@media (max-width: 79.99em)";
    let low = "@media (max-width: 79.99em) and (max-height: 30em)";
    assert_eq!(
        within("html.js.long", &[narrow], "scroll-padding-top").as_deref(),
        Some("7.5rem")
    );
    assert_eq!(
        within("html.js.long", &[low], "scroll-padding-top").as_deref(),
        Some("5rem")
    );
    assert_eq!(
        within(".toc-drop", &[low], "position").as_deref(),
        Some("static")
    );
    assert_eq!(css.matches("scroll-padding-top").count(), 3);
    assert_eq!(css.matches("scroll-margin-top").count(), 1);

    // The list that opens: taking a link closes it and hands the focus to
    // the section, so the keyboard goes on from what was asked for; Escape
    // closes it and hands the focus back to its bar. Neither moves the
    // page. The section shows no ring: it was not asked for by itself.
    for line in [
        "target.tabIndex = -1;",
        "target.focus({ preventScroll: true });",
        "if (event.key === 'Escape' && drop.open) {",
        "one('summary', drop).focus({ preventScroll: true });",
    ] {
        assert!(main.contains(line), "main.js has: {line}");
    }
    assert_eq!(
        within(".section:focus", &[], "outline").as_deref(),
        Some("none")
    );
    // The section being read is found from where a link lands one, which
    // the script reads from the page and does not repeat as a number.
    assert!(main.contains("window.getComputedStyle(root).scrollPaddingTop"));
    assert!(main.contains("link.setAttribute('aria-current', 'location');"));
    assert!(main.contains("link.removeAttribute('aria-current');"));

    // The six limits stand in one row only where each has room for its
    // unit next to the rail: before that, in two rows of three.
    let columns = |media: &[&str]| within(".stats.six", media, "grid-template-columns");
    assert_eq!(
        columns(&["@media (min-width: 110em)"]).as_deref(),
        Some("repeat(6, minmax(0, 1fr))")
    );
    let six = rules
        .iter()
        .filter(|rule| {
            rule.get("grid-template-columns")
                .is_some_and(|columns| columns.starts_with("repeat(6,"))
        })
        .count();
    assert_eq!(six, 1, "six columns in one place");
    assert_eq!(
        within(
            ".stats",
            &["@media (min-width: 48em)"],
            "grid-template-columns"
        )
        .as_deref(),
        Some("repeat(3, minmax(0, 1fr))")
    );

    // A visitor whose system forces its own colors loses every background
    // of the page. What a background alone showed is drawn again in the
    // system's colors: the page the visitor is on, the tab that is picked,
    // the thumb of the switch, the plus of a question, the check of the
    // box. Text that was a gradient is plain text, and the field, which is
    // light on a canvas, is not drawn.
    let forced: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.within == ["@media (forced-colors: active)"])
        .collect();
    let selectors: Vec<&str> = forced.iter().map(|rule| rule.selector.as_str()).collect();
    assert_eq!(
        selectors,
        [
            ".grad, .wordmark, .lock-num, .step-num, .stat-number, .stat-number .count",
            ".tab[aria-selected=\"true\"], .nav-links a[aria-current=\"page\"]",
            ".tab[aria-selected=\"true\"]::before, .nav-links a[aria-current=\"page\"]::after",
            ".switch-thumb",
            ".toc-list a[aria-current]",
            ".faq-item summary::after",
            ".faq-item[open] summary::after",
            ".pause-box:checked + .pause-mark",
            ".pause-box:checked + .pause-mark::after",
            ".field-canvas",
        ]
    );
    // In those rules a color is one of the system's, by its name.
    const SYSTEM: [&str; 4] = ["ButtonText", "CanvasText", "Highlight", "HighlightText"];
    let mut named = BTreeSet::new();
    for rule in &forced {
        for (property, value) in &rule.declarations {
            assert!(!value.contains("var(--"), "{}: {property}", rule.selector);
            for word in value.split(|c: char| !c.is_ascii_alphabetic()) {
                if SYSTEM.contains(&word) {
                    named.insert(word);
                }
            }
        }
    }
    assert_eq!(named, SYSTEM.into());
    assert_eq!(css.matches("forced-colors").count(), 1);
}

#[test]
fn the_words_of_two_elements_do_not_touch() {
    // Two elements that stand side by side, or one under the other, are
    // laid out with room between them. Read aloud, copied or found by a
    // search they are text, and there "In CI" and "Fail the job" are one
    // word unless the page has a space between them. So wherever a tag
    // stands between two letters or digits, white space stands there too.
    // Code is exempt: its colored parts touch because the code does. So is
    // the one word that the intro splits into its letters.
    let mut joints = 0;
    for page in &PAGES {
        let file = page.file;
        // The open elements: the name of each, and whether what it holds
        // is exempt.
        let mut stack: Vec<(String, bool)> = Vec::new();
        // The last character of the text so far, and whether a tag has
        // come since. Nothing before the body counts, and code starts anew.
        let mut last: Option<char> = None;
        let mut tag_since = false;
        for piece in pieces(file) {
            match piece {
                Piece::Open { name, attributes } => {
                    let letters = attributes
                        .get("class")
                        .is_some_and(|class| class.split(' ').any(|each| each == "intro-word"));
                    let exempt = letters || matches!(name.as_str(), "pre" | "code" | "svg");
                    if !VOID.contains(&name.as_str()) {
                        stack.push((name, exempt));
                    }
                    tag_since = true;
                }
                Piece::Close(_) => {
                    stack.pop();
                    tag_since = true;
                }
                Piece::Text(text) => {
                    let read = stack.iter().any(|(name, _)| name == "body");
                    let exempt = stack.iter().any(|(_, exempt)| *exempt);
                    if !read || exempt {
                        last = None;
                        tag_since = false;
                        continue;
                    }
                    let first = text.chars().next().expect("text is not empty");
                    if tag_since {
                        joints += 1;
                        let touch = last.is_some_and(|before| before.is_ascii_alphanumeric())
                            && first.is_ascii_alphanumeric();
                        let shown: String = text.chars().take(24).collect();
                        assert!(
                            !touch,
                            "{file}: no space between two elements, before `{shown}`"
                        );
                    }
                    last = text.chars().next_back();
                    tag_since = false;
                }
            }
        }
    }
    assert!(joints > 1000, "the pages have joints to check: {joints}");
}

#[test]
fn the_pointer_is_the_systems_own() {
    let css = stylesheet();
    let rules = rules(&css);

    // The stylesheet names one pointer, the hand, on what can be pressed:
    // links, buttons, the line that opens a question or a file, and the two
    // words beside the demo's switch. Everything else has the pointer the
    // visitor's system gives it.
    let pointers: Vec<(&str, &str)> = rules
        .iter()
        .filter_map(|rule| Some((rule.selector.as_str(), rule.get("cursor")?)))
        .collect();
    assert_eq!(
        pointers,
        [
            ("a", "pointer"),
            ("button", "pointer"),
            ("summary", "pointer"),
            (".mode-side", "pointer")
        ]
    );
    assert!(!css.contains("cursor: none") && !css.contains("cursor:none"));
    assert_eq!(css.matches("cursor").count(), pointers.len());

    // No script draws a pointer of its own or hides the system's, and no
    // page holds an element for one.
    for name in OWN_SCRIPTS {
        let source = text(&format!("site/{name}")).to_lowercase();
        assert!(!source.contains("cursor"), "{name} names a cursor");
    }
    for page in &PAGES {
        for element in elements(page.file) {
            for key in ["class", "id"] {
                let value = element.attribute(key).unwrap_or("").to_lowercase();
                assert!(
                    !value.contains("cursor"),
                    "{}: {key}=\"{value}\"",
                    page.file
                );
            }
        }
    }
    for name in FILES {
        let image = [".cur", ".ani", ".png", ".gif"]
            .iter()
            .any(|kind| name.ends_with(kind));
        assert!(!image && !name.to_lowercase().contains("cursor"), "{name}");
    }

    // A button that leans toward the pointer leans by a few pixels at most,
    // and a card by a few degrees.
    let main = script("main.js");
    assert!(!main.contains("magnet"), "main.js has no magnetic buttons");
    for page in &PAGES {
        for element in elements(page.file) {
            if let Some(most) = element.attribute("data-tilt") {
                let degrees: u8 = most.parse().expect("degrees");
                assert!(
                    (1..=8).contains(&degrees),
                    "{}: a tilt of {degrees}",
                    page.file
                );
            }
        }
    }
    assert!(main.contains("getAttribute('data-tilt')"));
}

#[test]
fn the_pages_the_stylesheet_and_the_scripts_use_the_same_names() {
    let css = stylesheet();
    let rules = rules(&css);

    // Class names in selectors.
    let mut styled = BTreeSet::new();
    for rule in &rules {
        // A step of a keyframe is a share of the time, not a selector.
        let step = rule.within.iter().any(|at| at.starts_with("@keyframes "));
        if step || rule.selector.starts_with('@') {
            continue;
        }
        for part in rule.selector.split('.').skip(1) {
            let name: String = part
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            styled.insert(name);
        }
    }

    let mut used = BTreeSet::new();
    let mut data = BTreeSet::new();
    for page in &PAGES {
        for element in elements(page.file) {
            let classes = element.attribute("class").unwrap_or("");
            used.extend(classes.split_whitespace().map(str::to_owned));
            data.extend(
                element
                    .attributes
                    .keys()
                    .filter(|key| key.starts_with("data-"))
                    .cloned(),
            );
        }
    }
    let by_script: BTreeSet<String> = SCRIPT_CLASSES
        .iter()
        .chain(LENIS_CLASSES.iter())
        .map(|name| (*name).to_owned())
        .collect();
    assert!(
        used.is_disjoint(&by_script),
        "a class that scripts set is written on a page"
    );
    let expected: BTreeSet<String> = used.union(&by_script).cloned().collect();
    assert_eq!(
        expected, styled,
        "classes on the pages and in the stylesheet"
    );

    // A class that a script sets is one that a script names.
    let own = own_scripts();
    for name in SCRIPT_CLASSES {
        assert!(has_word(&own, name), "no script of the site names `{name}`");
    }
    let lenis = text("site/vendor/lenis.min.js");
    for name in LENIS_CLASSES {
        assert!(has_word(&lenis, name), "Lenis does not name `{name}`");
    }
    // And a state that a script names is one the stylesheet knows.
    for (at, _) in own.match_indices("'is-") {
        let name = own[at + 1..].split('\'').next().expect("a name");
        assert!(styled.contains(name), "`{name}` has no rule");
    }
    assert!(has_word("a 'roll-layer roll-bad' b", "roll-bad"));
    assert!(!has_word("a 'scroll' b", "roll"));

    // An attribute that a page writes for a script or for the stylesheet is
    // one that a script or the stylesheet reads: in a selector, or as the
    // text it writes before a line. Five are read by these tests alone:
    // they say which lines of which file a block of code shows, that a
    // block holds a file whole, that a block was written for the page and
    // what it is, and which step of the example contract a response card of
    // the demo shows.
    for name in &data {
        let read = css.contains(&format!("[{name}"))
            || css.contains(&format!("attr({name})"))
            || has_word(&own, name)
            || (name == "data-lenis-prevent" && lenis.contains(name.as_str()))
            || matches!(
                name.as_str(),
                "data-file" | "data-lines" | "data-step" | "data-whole" | "data-written"
            );
        assert!(read, "nothing reads `{name}`");
    }
    // Every way of coming in that a page asks for is one the stylesheet has.
    for page in &PAGES {
        for element in elements(page.file) {
            if let Some(kind) = element.attribute("data-reveal") {
                let rule = format!("[data-reveal=\"{kind}\"]");
                assert!(css.contains(&rule), "{}: no rule for {rule}", page.file);
            }
        }
    }

    // Every variable that is read is one that is defined, and the reverse.
    // Three kinds are defined: the tokens of `:root`, each once; the
    // properties of a theme, in each theme's rule; and the few that a rule
    // sets for the rules below it. A fourth kind is set by `main.js` on an
    // element, and read with a value to fall back on.
    let mut defined: BTreeSet<String> = tokens(&css).into_keys().collect();
    defined.extend(THEME_PROPERTIES.iter().map(|name| (*name).to_owned()));
    for (name, selectors) in LOCAL_PROPERTIES {
        let setters: Vec<&str> = rules
            .iter()
            .filter(|rule| rule.get(&format!("--{name}")).is_some())
            .map(|rule| rule.selector.as_str())
            .collect();
        assert_eq!(setters, selectors, "the rules that set --{name}");
        defined.insert(name.to_owned());
    }
    for rule in &rules {
        for (property, _) in &rule.declarations {
            if let Some(name) = property.strip_prefix("--") {
                assert!(defined.contains(name), "{}: sets --{name}", rule.selector);
            }
        }
    }
    let main = script("main.js");
    let mut read = BTreeSet::new();
    for part in css.split("var(--").skip(1) {
        let inside = part.split_once(')').expect("var(...) is closed").0;
        let (name, fallback) = match inside.split_once(", ") {
            Some((name, _)) => (name, true),
            None => (inside, false),
        };
        let by_script = SCRIPT_PROPERTIES.contains(&name);
        assert_eq!(fallback, by_script, "var(--{inside})");
        if !by_script {
            read.insert(name.to_owned());
        }
    }
    assert_eq!(read, defined, "variables that are read and defined");
    for name in SCRIPT_PROPERTIES {
        assert!(
            css.contains(&format!("var(--{name}, ")),
            "nothing reads --{name}"
        );
        assert!(
            main.contains(&format!("setProperty('--{name}'")),
            "main.js does not set --{name}"
        );
    }
    let set: BTreeSet<&str> = own
        .match_indices("setProperty('--")
        .map(|(at, _)| {
            let rest = &own[at + "setProperty('--".len()..];
            rest.split('\'').next().expect("a name")
        })
        .collect();
    assert_eq!(set, SCRIPT_PROPERTIES.into());
}

#[test]
fn every_link_leads_to_something_that_exists() {
    let readme = text("README.md");
    let places: BTreeMap<&str, BTreeSet<String>> = PAGES
        .iter()
        .map(|page| {
            let ids = elements(page.file)
                .iter()
                .filter_map(|element| element.attribute("id").map(str::to_owned))
                .collect();
            (page.file, ids)
        })
        .collect();

    let mut outside = BTreeSet::new();
    let mut reached = BTreeSet::new();
    for page in &PAGES {
        let file = page.file;
        for element in elements(file) {
            let address = match element.name.as_str() {
                "meta" if element.attribute("property") == Some("og:url") => {
                    element.attributes.get("content")
                }
                _ => element.attributes.get("href"),
            };
            let Some(address) = address else {
                continue;
            };
            if address.starts_with("https://") {
                outside.insert(address.clone());
                continue;
            }
            if element.name == "link" {
                // A file of the site: the test of what a page loads has it.
                continue;
            }
            // A link inside the site: a page, and a place on it if the link
            // names one.
            assert_eq!(element.name, "a", "{file}: href on <{}>", element.name);
            let (path, fragment) = address.split_once('#').unwrap_or((address, ""));
            let target = if path.is_empty() {
                page
            } else {
                let found = PAGES.iter().find(|other| other.url == Some(path));
                found.unwrap_or_else(|| panic!("{file}: `{address}` is no page"))
            };
            assert!(
                fragment.is_empty() || places[target.file].contains(fragment),
                "{file}: `{address}`: no such place on {}",
                target.file
            );
            if !std::ptr::eq(target, page) {
                reached.insert(target.file);
            }
        }
    }
    // Every page with an address is linked from another page.
    for page in PAGES.iter().filter(|page| page.url.is_some()) {
        assert!(
            reached.contains(page.file),
            "nothing links to {}",
            page.file
        );
    }

    assert!(readme.contains(ORIGIN) && readme.contains(REPOSITORY));
    let security = text("SECURITY.md");
    for address in &outside {
        // The pages send a visitor nowhere but to Briven's own repository,
        // and nowhere in it that is not there. The address of a page on
        // briven.dev is in that page's head alone.
        if let Some(path) = address.strip_prefix(ORIGIN) {
            let own = PAGES.iter().any(|page| page.url == Some(path));
            assert!(own, "{address} is no page of the site");
            continue;
        }
        let rest = address
            .strip_prefix(REPOSITORY)
            .unwrap_or_else(|| panic!("{address} leads out of the site and its repository"));
        if rest.is_empty() {
            continue;
        }
        if let Some(file) = rest.strip_prefix("/blob/main/") {
            let (path, fragment) = file.split_once('#').unwrap_or((file, ""));
            assert!(root().join(path).is_file(), "{address}: no such file");
            if !fragment.is_empty() {
                let slugs = heading_slugs(&text(path));
                assert!(slugs.contains(fragment), "{address}: no such heading");
            }
        } else if let Some(folder) = rest.strip_prefix("/tree/main/") {
            assert!(root().join(folder).is_dir(), "{address}: no such folder");
        } else {
            // Any other address is one that the repository's own documents
            // give, such as the form for reporting a vulnerability.
            let known = readme.contains(address.as_str()) || security.contains(address.as_str());
            assert!(known, "{address} is not an address the repository gives");
        }
    }
    let report = format!("{REPOSITORY}/security/advisories/new");
    assert!(outside.contains(&report) && security.contains(&report));

    // The slugs are GitHub's: these two are links the README itself uses.
    assert_eq!(slug("Prerequisites (Windows)"), "prerequisites-windows");
    assert!(readme.contains("(#quickstart-catch-the-1000-vs-1001-regression)"));
    assert_eq!(
        slug("Quickstart: catch the 1000 vs 1001 regression"),
        "quickstart-catch-the-1000-vs-1001-regression"
    );

    // The 404 page leads home, to every other page and to the source, and
    // asks not to be indexed.
    let lost = elements(NOT_FOUND);
    let main = lost
        .iter()
        .position(|element| element.name == "main")
        .expect("a main region");
    for wanted in PAGES.iter().filter_map(|page| page.url) {
        let found = lost.iter().enumerate().any(|(at, element)| {
            element.name == "a"
                && element.attribute("href") == Some(wanted)
                && inside(&lost, at, |parent| std::ptr::eq(parent, &lost[main]))
        });
        assert!(found, "the 404 page leads to {wanted}");
    }
    for wanted in ["/", REPOSITORY] {
        let found = lost
            .iter()
            .any(|element| element.name == "a" && element.attribute("href") == Some(wanted));
        assert!(found, "the 404 page links to {wanted}");
    }
    let unlisted = lost.iter().any(|element| {
        element.attribute("name") == Some("robots") && element.attributes["content"] == "noindex"
    });
    assert!(unlisted);
    assert!(visible(NOT_FOUND).contains("There is no page at this address."));
}

/// The lines `first-last` of a file of the repository, or its one line
/// `first`, counted from 1, without the indentation that all of them share.
fn extract(file: &str, range: &str) -> Vec<String> {
    let source = text(file);
    let all: Vec<&str> = source.lines().collect();
    let number = |written: &str| -> usize {
        written
            .parse()
            .unwrap_or_else(|_| panic!("{file}: lines `{range}`"))
    };
    let (first, last) = match range.split_once('-') {
        Some((first, last)) => (number(first), number(last)),
        None => (number(range), number(range)),
    };
    assert!(
        1 <= first && first <= last && last <= all.len(),
        "{file} has no lines {range}"
    );
    let lines = &all[first - 1..last];
    let indent = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or_else(|| panic!("{file}: lines {range} are empty"));
    lines
        .iter()
        .map(|line| line.get(indent..).unwrap_or("").to_owned())
        .collect()
}

#[test]
fn the_pages_show_commands_and_output_as_the_repository_has_them() {
    let home = elements(HOME);
    let page = visible(HOME);
    let readme = text("README.md");

    // Nothing of a command or of a file is cut off, in a window of any
    // width. A line that is longer than its window goes on in the next row,
    // and a word that is longer than a row breaks where the row ends: the
    // block says so, and the code inside it takes the block's word and has
    // none of its own. (It had: the address in `git clone` ran out of its
    // window on a narrow phone and was cut off there.)
    let css = stylesheet();
    let rules = rules(&css);
    assert_eq!(value_of(&rules, ".window pre", "white-space"), "pre-wrap");
    assert_eq!(value_of(&rules, ".window pre", "overflow-wrap"), "anywhere");
    assert_eq!(value_of(&rules, "pre code", "overflow-wrap"), "inherit");
    // A line that wraps goes on two columns in from its own first
    // character, and never left of it: each line is a box as wide as its
    // block, pushed in by its indentation and two columns, with its first
    // row pulled back by as much. A numbered line leaves room for its
    // number as well. (They did not: a wrapped row of a command started at
    // the left edge, where it read as a command of its own.)
    assert_eq!(value_of(&rules, ".l, .r", "display"), "inline-block");
    assert_eq!(value_of(&rules, ".l, .r", "width"), "100%");
    assert_eq!(value_of(&rules, ".l, .r", "--hang"), "0ch");
    assert_eq!(value_of(&rules, ".l, .r", "--in"), "var(--hang)");
    assert_eq!(
        value_of(&rules, ".l, .r", "padding-left"),
        "calc(var(--in) + 2ch)"
    );
    assert_eq!(
        value_of(&rules, ".l, .r", "text-indent"),
        "calc(-2ch - var(--in))"
    );
    assert_eq!(
        value_of(&rules, ".l", "padding-left"),
        "calc(3.5em + var(--in) + 2ch)"
    );
    // On a narrow screen a row keeps at most six columns of its
    // indentation, so that a deep line still has room, and keeps the two.
    let narrow: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.within == ["@media (max-width: 39.99em)"])
        .filter(|rule| rule.selector == ".l, .r" || rule.selector == ".l")
        .collect();
    assert_eq!(narrow.len(), 2, "the rules for rows on a narrow screen");
    assert_eq!(declared(narrow[0], "--in"), "min(var(--hang), 6ch)");
    assert_eq!(
        declared(narrow[1], "padding-left"),
        "calc(3em + var(--in) + 2ch)"
    );
    for rule in &rules {
        let row = rule
            .selector
            .split(", ")
            .any(|part| part == ".l" || part == ".r");
        if row {
            for property in ["text-indent", "padding-left"] {
                if let Some(value) = rule.get(property) {
                    assert!(
                        value.contains("var(--in)"),
                        "{}: {property}: {value} forgets the indentation",
                        rule.selector
                    );
                }
            }
        }
    }
    // A piece of a line goes to the next row whole and starts where that
    // row starts: an option with its value, a name with hyphens, a path.
    // Only one that is longer than a row breaks inside. (`--profile
    // minimal --` ended a row, and `component` began the next.)
    assert_eq!(value_of(&rules, ".u", "display"), "inline-block");
    assert_eq!(value_of(&rules, ".u", "max-width"), "100%");
    assert_eq!(value_of(&rules, ".u", "text-indent"), "0");
    for rule in &rules {
        let block = rule
            .selector
            .split(", ")
            .any(|part| part == "pre" || part.ends_with(" pre") || part.contains("pre "));
        // One block is a drawing and not text to read: the cards in the
        // first screen of the contracts page, which a screen reader does
        // not get. The page shows the same files, whole, further down.
        if !block || rule.selector == ".o-card pre" {
            continue;
        }
        for (property, value) in &rule.declarations {
            let cuts = match property.as_str() {
                "overflow-wrap" => value == "normal",
                "white-space" => value != "pre-wrap",
                "word-break" => value == "keep-all",
                "overflow" | "overflow-x" | "text-overflow" => true,
                _ => false,
            };
            assert!(
                !cuts,
                "{}: {property}: {value} cuts a block off",
                rule.selector
            );
        }
    }
    let mut drawn_cards = 0;
    for page in &PAGES {
        let elements = elements(page.file);
        for (at, _) in with_class(&elements, "o-card") {
            drawn_cards += 1;
            let hidden = inside(&elements, at, |parent| {
                parent.has_class("object") && parent.attribute("aria-hidden") == Some("true")
            });
            assert!(hidden, "{}: a drawn card is not text to read", page.file);
        }
    }
    assert_eq!(drawn_cards, 3, "the cards of one first screen");
    // A window's title breaks between words, and where its longest word
    // does not fit beside a button, the button goes under it, at the right.
    assert_eq!(value_of(&rules, ".window-bar", "flex-wrap"), "wrap");
    assert_eq!(value_of(&rules, ".window-title", "flex"), "1 1 0");
    assert_eq!(value_of(&rules, ".window-title", "max-width"), "100%");
    assert_eq!(
        value_of(&rules, ".window-title", "overflow-wrap"),
        "break-word"
    );
    // Only there: beside a link on a card the button stands where the text
    // starts.
    assert_eq!(value_of(&rules, ".window-bar .copy", "margin-left"), "auto");
    for rule in &rules {
        if rule.selector != ".window-bar .copy" {
            let pushed = rule.get("margin-left") == Some("auto")
                && rule
                    .selector
                    .split(", ")
                    .any(|part| part.ends_with(".copy"));
            assert!(!pushed, "{}: pushes a copy button aside", rule.selector);
        }
    }
    // The name of a file on a window is written as the file is, which
    // capitals would not do, and breaks between its folder and its name.
    assert_eq!(value_of(&rules, ".path", "text-transform"), "none");
    assert_eq!(value_of(&rules, ".path", "letter-spacing"), "0");
    let mut paths = 0;
    for page in &PAGES {
        let elements = elements(page.file);
        for (at, title) in with_class(&elements, "window-title") {
            let text = flat(&title.text);
            let names_a_file = [".json", ".yml"].iter().any(|end| {
                text.split([' ', ','])
                    .next()
                    .is_some_and(|word| word.ends_with(end))
            });
            assert_eq!(
                title.has_class("path"),
                names_a_file,
                "{}: the window named {text}",
                page.file
            );
            if !names_a_file {
                continue;
            }
            paths += 1;
            let pieces: Vec<String> = elements
                .iter()
                .enumerate()
                .filter(|(inner, piece)| {
                    piece.has_class("u")
                        && inside(&elements, *inner, |parent| {
                            std::ptr::eq(parent, &elements[at])
                        })
                })
                .map(|(_, piece)| flat(&piece.text))
                .collect();
            assert_eq!(pieces.concat(), text, "{}: {text}, in pieces", page.file);
            let folders = text.matches('/').count();
            assert_eq!(pieces.len(), 1 + usize::from(folders > 0), "{text}");
            if folders > 0 {
                assert!(
                    pieces[0].ends_with('/'),
                    "{text}: the folder, then the name"
                );
                assert!(
                    !pieces[1].contains('/'),
                    "{text}: the folder, then the name"
                );
            }
        }
    }
    assert!(paths >= 8, "windows that name a file: {paths}");

    // The result against Stripe's test mode, in the founder's words, as a
    // heading of its own under a section heading that says "test mode", with
    // who ran it and what it does not show.
    let heading = |level: &str| -> Vec<String> {
        home.iter()
            .filter(|element| element.name == level)
            .map(|element| flat(&element.text))
            .collect()
    };
    let stripe = "4 contracts pass against Stripe test mode";
    assert!(heading("h3").iter().any(|heading| heading == stripe));
    // On the page that reports the run, it is the heading of the section.
    let reported = elements("contracts/index.html")
        .iter()
        .any(|element| element.name == "h2" && flat(&element.text) == stripe);
    assert!(reported, "the contracts page has the heading: {stripe}");
    let section = "Verified against Stripe's real API. In test mode.";
    assert!(heading("h2").iter().any(|heading| heading == section));
    for said in [
        "Reported by Briven's founder on 2026-12-18",
        "It is one run per contract, on one account.",
        "It says nothing about Stripe's production behavior.",
        "It is not evidence about any external provider.",
        "this page sends no request.",
        // What the demo's story says about its two runs.
        "The run ends with exit code 1.",
    ] {
        assert!(page.contains(said), "the page says: {said}");
    }
    // The README reports the same run.
    assert!(readme.contains("On 2026-12-18 the founder reported running the four contracts"));
    // The four checks on the page are the four contracts of the pack, each
    // under the name the README's table of scenarios gives it.
    let ticks = with_class(&home, "tick");
    let mut names: Vec<String> = Vec::new();
    for (at, tick) in &ticks {
        let path = text_in(&home, *at, "tick-file");
        assert!(root().join(&path).is_file(), "{path}: no such file");
        let name = path
            .strip_prefix("contracts/stripe-test/")
            .expect("the pack");
        names.push(name.to_owned());
        let called = flat(&tick.text);
        let called = called
            .strip_suffix(path.as_str())
            .expect("a name, then the file");
        let scenario = format!("\nstripe {} ", called.trim().to_lowercase());
        assert!(
            readme.contains(&scenario),
            "the README has no scenario{scenario}"
        );
    }
    names.sort_unstable();
    assert_eq!(names, contracts(&root().join("contracts/stripe-test")));

    // Every line of every command and output on every page is a line of the
    // repository's documents: nothing is retyped from memory. A block that
    // shows a file says which lines of it, and holds exactly those. The
    // cards with JSON on the home page are held to the mock by the next
    // test.
    let mut documents = BTreeSet::new();
    for name in [
        "README.md",
        "action/README.md",
        "contracts/github-api/README.md",
        "contracts/stripe-test/README.md",
    ] {
        documents.extend(text(name).lines().map(|line| line.trim_end().to_owned()));
    }
    let mut shown = Vec::new();
    let mut extracts = BTreeMap::new();
    let mut wholes: Vec<(&str, String)> = Vec::new();
    // What a row says about how far its line is indented, and what it
    // should say.
    let hang_of = |line: &Element| -> Vec<String> {
        line.attribute("class")
            .unwrap_or("")
            .split_whitespace()
            .filter(|class| {
                class.len() > 1
                    && class.starts_with('h')
                    && class[1..].bytes().all(|b| b.is_ascii_digit())
            })
            .map(str::to_owned)
            .collect()
    };
    let hang_for = |line: &str| -> Vec<String> {
        match line.len() - line.trim_start().len() {
            0 => Vec::new(),
            indent => vec![format!("h{indent}")],
        }
    };
    let mut rows_checked = 0;
    let mut options_checked = 0;
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        for (at, element) in elements.iter().enumerate() {
            // The name on a window that shows a file is the file's. The one
            // window with a contract that was written for the page has the
            // name that the commands beside it use: the test of what a
            // visitor copies checks that.
            let window_of = |inner: usize| {
                elements.iter().enumerate().position(|(outer, window)| {
                    window.has_class("window")
                        && inside(&elements, inner, |parent| {
                            std::ptr::eq(parent, &elements[outer])
                        })
                })
            };
            let for_the_page = window_of(at).is_some_and(|window| {
                elements.iter().enumerate().any(|(inner, block)| {
                    block.attributes.contains_key("data-written")
                        && window_of(inner) == Some(window)
                })
            });
            if element.has_class("window-title") && !for_the_page {
                let title = flat(&element.text);
                if title.ends_with(".json") || title.ends_with(".yml") {
                    assert!(
                        root().join(&title).is_file(),
                        "{file}: a window named {title}"
                    );
                }
            }
            if element.name != "pre" || element.has_class("json") {
                continue;
            }
            // Each line of a block is a row of its own, which says how far
            // it is indented, so that a row it wraps into starts under its
            // own first character: a numbered row (`l`) where the block
            // shows lines of a file with their numbers, a plain one (`r`)
            // everywhere else. Three kinds of block have no rows: a file
            // that is held whole, which is text until a script colors it;
            // the terminal of the demo, whose lines a script shows one by
            // one; and a card that is part of a drawing.
            let within = |class: &str| -> Vec<&Element> {
                elements
                    .iter()
                    .enumerate()
                    .filter(|(inner, line)| {
                        line.has_class(class)
                            && inside(&elements, *inner, |parent| std::ptr::eq(parent, element))
                    })
                    .map(|(_, line)| line)
                    .collect()
            };
            let plain = within("r");
            let without_rows = element.attributes.contains_key("data-whole")
                || inside(&elements, at, |parent| {
                    parent.has_class("run") || parent.has_class("object")
                });
            if without_rows || !within("l").is_empty() {
                assert!(plain.is_empty(), "{file}: plain rows where there are none");
                if without_rows {
                    assert!(within("l").is_empty(), "{file}: numbered rows there");
                    assert!(within("u").is_empty(), "{file}: pieces there");
                }
            } else {
                let written: Vec<&str> = element
                    .text
                    .split('\n')
                    .filter(|line| !line.is_empty())
                    .collect();
                assert_eq!(plain.len(), written.len(), "{file}: a row for each line");
                for (row, line) in plain.iter().zip(written) {
                    assert_eq!(row.text, line, "{file}: a row holds its line");
                    assert_eq!(hang_of(row), hang_for(line), "{file}: {line}");
                    rows_checked += 1;
                }
                // An option in a command is never broken after its dashes:
                // it is a piece that goes to the next row whole, with the
                // value after it if it has one.
                for (inner, option) in elements.iter().enumerate() {
                    if option.has_class("f")
                        && inside(&elements, inner, |parent| std::ptr::eq(parent, element))
                    {
                        assert!(
                            inside(&elements, inner, |parent| parent.has_class("u")),
                            "{file}: the option {} can break",
                            option.text
                        );
                        options_checked += 1;
                    }
                }
            }
            // A block that was written for the page is in no document. It
            // says so, and the test of what a visitor copies runs it.
            if element.attributes.contains_key("data-written") {
                assert!(
                    element.attribute("data-file").is_none(),
                    "{file}: written for the page, and a file"
                );
                continue;
            }
            // A block that holds a file whole holds all of it, byte for
            // byte, but for the line end after its last line.
            if element.attributes.contains_key("data-whole") {
                let source = element.attribute("data-file").expect("which file");
                assert!(
                    element.attribute("data-lines").is_none(),
                    "{file}: a whole file, and lines of it"
                );
                assert_eq!(
                    element.text,
                    text(source).trim_end_matches('\n'),
                    "{file}: {source}, whole"
                );
                wholes.push((file, source.to_owned()));
                continue;
            }
            let lines: Vec<&str> = element.text.split('\n').collect();
            let numbered: Vec<&Element> = elements
                .iter()
                .enumerate()
                .filter(|(inner, line)| {
                    line.has_class("l")
                        && inside(&elements, *inner, |parent| std::ptr::eq(parent, element))
                })
                .map(|(_, line)| line)
                .collect();
            let Some(source) = element.attribute("data-file") else {
                assert!(
                    element.attribute("data-lines").is_none(),
                    "{file}: lines of no file"
                );
                assert!(numbered.is_empty(), "{file}: numbered lines of no file");
                for line in lines.iter().map(|line| line.trim_end()) {
                    assert!(
                        documents.contains(line),
                        "{file}: not in the repository's documents: {line}"
                    );
                    shown.push(line.to_owned());
                }
                continue;
            };
            let range = element.attribute("data-lines").expect("which lines");
            let expected = extract(source, range);
            assert_eq!(lines, expected, "{file}: {source}, lines {range}");
            *extracts.entry(file).or_insert(0) += 1;
            // The title of its window, if the window has one that names a
            // file, names this file, and the lines if it names lines.
            let window = elements.iter().enumerate().find(|(_, window)| {
                window.has_class("window")
                    && inside(&elements, at, |parent| std::ptr::eq(parent, *window))
            });
            if let Some((window, _)) = window {
                let titles: Vec<String> = with_class(&elements, "window-title")
                    .into_iter()
                    .filter(|(title, _)| {
                        inside(&elements, *title, |parent| {
                            std::ptr::eq(parent, &elements[window])
                        })
                    })
                    .map(|(_, title)| flat(&title.text))
                    .filter(|title| title.contains('/'))
                    .collect();
                let lines = match range.split_once('-') {
                    Some((first, last)) => format!(", lines {first} to {last}"),
                    None => format!(", line {range}"),
                };
                for title in titles {
                    let rest = title.strip_prefix(source);
                    let named = rest.is_some_and(|rest| rest.is_empty() || rest == lines);
                    assert!(
                        named,
                        "{file}: a window named `{title}` shows {source}{lines}"
                    );
                }
            }
            // Numbered lines carry the numbers they have in the file, and a
            // line that is indented says by how much, for where a row that
            // it wraps into starts.
            if numbered.is_empty() {
                continue;
            }
            assert_eq!(numbered.len(), expected.len(), "{file}: {source}");
            let first: usize = range
                .split('-')
                .next()
                .expect("a first line")
                .parse()
                .expect("a number");
            for (offset, line) in numbered.iter().enumerate() {
                assert_eq!(
                    line.attribute("data-n"),
                    Some((first + offset).to_string().as_str())
                );
                assert_eq!(line.text, expected[offset], "{file}: {source}");
                assert_eq!(
                    hang_of(line),
                    hang_for(&line.text),
                    "{file}: {source}, line {}",
                    first + offset
                );
            }
        }
    }
    // The pages show code in rows, and commands with options.
    assert!(rows_checked >= 140, "rows that were read: {rows_checked}");
    assert!(
        options_checked >= 30,
        "options that were read: {options_checked}"
    );
    // A terminal that is drawn outside a block of code, as the one the demo
    // types into and the two of the quickstart's first screen, holds lines
    // of the same documents: after a prompt a command, with or without the
    // part that prints the exit code, and under it output.
    let mut drawn = 0;
    for page in &PAGES {
        let elements = elements(page.file);
        for (at, line) in elements.iter().enumerate() {
            let in_terminal = |parent: &Element| parent.has_class("terminal-body");
            if line.name != "p" || !inside(&elements, at, in_terminal) {
                continue;
            }
            let text = flat(&line.text);
            let known = if line.has_class("prompt") {
                ["", "; $LASTEXITCODE", "; echo $?"]
                    .iter()
                    .any(|rest| documents.contains(&format!("{text}{rest}")))
            } else {
                documents.contains(&text)
            };
            assert!(known, "{}: a terminal shows: {text}", page.file);
            drawn += 1;
        }
    }
    assert!(drawn >= 7, "the pages have terminals to check");

    // The contracts page holds every contract of the two packs whole: seven
    // as a file to open, and the one that it explains line by line as all
    // of that file's lines, which the loop above compared with the file.
    let mut packed = BTreeSet::new();
    for pack in ["stripe-test", "github-api"] {
        for name in contracts(&root().join("contracts").join(pack)) {
            packed.insert(format!("contracts/{pack}/{name}"));
        }
    }
    let annotated = "contracts/stripe-test/payment-intent-idempotency.contract.json";
    let held: BTreeSet<String> = wholes.iter().map(|(_, source)| source.clone()).collect();
    assert_eq!(held.len(), wholes.len(), "no file is held twice");
    for (file, source) in &wholes {
        assert_eq!(*file, "contracts/index.html", "{source} is held whole");
    }
    assert!(
        packed.remove(annotated),
        "the pack has the explained contract"
    );
    assert_eq!(held, packed);
    let all_lines = format!("1-{}", text(annotated).lines().count());
    let explained = elements("contracts/index.html").iter().any(|element| {
        element.attribute("data-file") == Some(annotated)
            && element.attribute("data-lines") == Some(all_lines.as_str())
    });
    assert!(explained, "{annotated} is shown from line {all_lines}");

    // The pages that explain contracts show the contracts themselves.
    assert_eq!(extracts.get(HOME), Some(&1));
    assert!(extracts["how-it-works/index.html"] >= 8);
    assert!(extracts["contracts/index.html"] >= 5);
    assert_eq!(
        extract(EXAMPLE, "23"),
        ["{\"op\": \"json_equals_capture\", \"pointer\": \"/amount_minor\", \"from\": {\"step\": \"create\", \"pointer\": \"/amount_minor\"}},"]
    );
    assert_eq!(extract("Cargo.toml", "1-2").len(), 2);

    for needed in [
        "git clone https://github.com/brivenhq/briven.git briven",
        "cargo install --locked --path crates/cli",
        "cargo install --locked --path crates/mock-api",
        "cargo +1.100.1 install --locked --path crates/cli",
        "briven-mock --mode healthy --port 8089",
        "briven-mock --mode regression --port 8089",
        "briven run examples/invoice.contract.json; $LASTEXITCODE",
        "briven run examples/invoice.contract.json; echo $?",
        "retrieve: passed",
        "retrieve: assertion_failed",
        "  json_equals_capture \"/amount_minor\": value differs from the expected value",
    ] {
        assert!(
            shown.iter().any(|line| line == needed),
            "the site shows: {needed}"
        );
    }

    // The command in the terminal of the demo is the README's command,
    // without the part that prints the exit code. The exit codes the page
    // names are the ones the README shows after each run.
    let readme_lines: BTreeSet<&str> = readme.lines().map(str::trim_end).collect();
    let typed: Vec<String> = with_class(&home, "cmd")
        .into_iter()
        .map(|(_, element)| flat(&element.text))
        .collect();
    assert_eq!(typed, [format!("briven run {EXAMPLE}")]);
    assert!(readme_lines.contains(format!("{}; $LASTEXITCODE", typed[0]).as_str()));
    let runs = with_class(&home, "run");
    assert_eq!(runs.len(), 2);
    for (at, run) in runs {
        let state = run.attribute("data-state").expect("a run has a state");
        let (run_line, code) = match state {
            "healthy" => ("run: passed in 3 ms", "0"),
            "regressed" => ("run: assertion_failed in 3 ms", "1"),
            other => panic!("a run for `{other}`"),
        };
        assert_eq!(text_in(&home, at, "exit-code"), format!("exit code {code}"));
        assert!(run.text.trim_end().ends_with(run_line));
        assert!(readme.contains(&format!("{run_line}\n{code}\n```")));
    }

    // The scripts hold no command, no output and no number of the demo: what
    // moves on a page is what is written on the page.
    for name in OWN_SCRIPTS {
        let source = text(&format!("site/{name}"));
        assert!(source.is_ascii(), "{name} holds only ASCII");
        for word in [
            "passed",
            "assertion_failed",
            "json_equals",
            "amount_minor",
            "cargo",
            "git clone",
            "briven run",
            "briven-mock",
            "exit code",
            "1001",
            "Copied",
            "invoice",
        ] {
            assert!(!source.contains(word), "{name} holds `{word}`");
        }
    }

    // The link to the source is on every page.
    for page in &PAGES {
        let to_repository = elements(page.file)
            .iter()
            .any(|element| element.name == "a" && element.attribute("href") == Some(REPOSITORY));
        assert!(to_repository, "{} links to the repository", page.file);
    }

    // The contracts page gives the founder's run of the Stripe pack contract
    // by contract: passed, exit 0, and the time. The pack's README records
    // the same figures as the founder's, and that no result file is kept.
    let shown = elements("contracts/index.html");
    let pack = text("contracts/stripe-test/README.md");
    assert!(pack.contains("On 2026-12-18 the founder reported running all four contracts"));
    assert!(pack.contains("No result of it is kept in this repository"));
    let stripe: BTreeSet<String> = contracts(&root().join("contracts/stripe-test"))
        .into_iter()
        .collect();
    let github: BTreeSet<String> = contracts(&root().join("contracts/github-api"))
        .into_iter()
        .collect();
    let mut reported = BTreeSet::new();
    let mut listed = BTreeSet::new();
    for (at, _) in with_class(&shown, "pack-card") {
        let name = text_in(&shown, at, "pack-file");
        assert!(listed.insert(name.clone()), "{name} has two cards");
        let within =
            |inner: usize| inside(&shown, inner, |parent| std::ptr::eq(parent, &shown[at]));
        let results: Vec<usize> = with_class(&shown, "result")
            .into_iter()
            .filter(|(inner, _)| within(*inner))
            .map(|(inner, _)| inner)
            .collect();
        if github.contains(&name) {
            // Never run against GitHub, so there is no result to show.
            assert!(
                results.is_empty(),
                "{name}: a result of a run that never was"
            );
            continue;
        }
        assert!(stripe.contains(&name), "{name} is in no pack");
        assert_eq!(results.len(), 1, "{name}: one result");
        assert_eq!(
            text_in(&shown, results[0], "result-word"),
            "passed",
            "{name}"
        );
        let facts: Vec<String> = with_class(&shown, "result-fact")
            .into_iter()
            .filter(|(inner, _)| within(*inner))
            .map(|(_, fact)| flat(&fact.text))
            .collect();
        assert_eq!(facts.first().map(String::as_str), Some("exit 0"), "{name}");
        let time = facts.last().expect("a time");
        assert!(time.ends_with(" ms"), "{name}: {time}");
        let stem = name.strip_suffix(".contract.json").expect("a contract");
        let recorded = match &facts[1..facts.len() - 1] {
            [] => format!("`{stem}` {time}"),
            [pages] => format!("`{stem}` {time} ({pages})"),
            more => panic!("{name}: {more:?}"),
        };
        assert!(
            pack.contains(&recorded),
            "the pack's README has: {recorded}"
        );
        reported.insert(name);
    }
    assert_eq!(
        reported, stripe,
        "one result for each contract of the Stripe pack"
    );
    let all: BTreeSet<String> = stripe.union(&github).cloned().collect();
    assert_eq!(listed, all, "one card for each contract of the two packs");
    let said = visible("contracts/index.html");
    for needed in [
        "One run against Stripe's test mode.",
        "The times shown are the founder's figures for that run.",
        "No result file of it is kept in the repository.",
        "they have never been run against GitHub.",
    ] {
        assert!(said.contains(needed), "the contracts page says: {needed}");
    }
}

#[test]
fn the_demo_on_the_page_is_what_the_mock_and_briven_do() {
    let elements = elements(HOME);
    let contract: Value = serde_json::from_str(&text(EXAMPLE)).expect("the example is JSON");
    let steps = contract["steps"].as_array().expect("steps");
    let step = |id: &str| {
        let found = steps.iter().find(|step| step["id"] == id);
        found.unwrap_or_else(|| panic!("the example has the step `{id}`"))
    };
    let request = |id: &str| {
        let step = step(id);
        let (method, path) = (step["method"].as_str(), step["path"].as_str());
        format!("{} {}", method.expect("method"), path.expect("path"))
    };
    let created = serde_json::to_string(&step("create")["json"]).expect("a body");

    // What the mock answers in each mode, asked the way the contract asks.
    let answers = |mode: Mode| {
        let mock = Fixture::start(mode);
        let create = mock.ask("POST", "/invoices", Some(&created));
        let retrieve = mock.ask("GET", "/invoices/demo", None);
        (create, retrieve)
    };
    let (healthy_create, healthy_retrieve) = answers(Mode::Healthy);
    let (regressed_create, regressed_retrieve) = answers(Mode::Regression);
    assert_eq!(request("create"), "POST /invoices");
    assert_eq!(request("retrieve"), "GET /invoices/demo");

    // The three cards: the request line, the status and the body of each are
    // the mock's, character for character once the page's line breaks and
    // indentation are taken out.
    let cards = with_class(&elements, "response");
    assert_eq!(cards.len(), 3);
    let mut seen = Vec::new();
    for (at, card) in cards {
        let step = card.attribute("data-step").expect("a card has a step");
        let state = card.attribute("data-state");
        let (status, body) = match (step, state) {
            ("create", None) => &healthy_create,
            ("retrieve", Some("healthy")) => &healthy_retrieve,
            ("retrieve", Some("regressed")) => &regressed_retrieve,
            other => panic!("a card for {other:?}"),
        };
        assert_eq!(text_in(&elements, at, "request"), request(step));
        let badge = text_in(&elements, at, "badge");
        assert_eq!(status.strip_prefix("HTTP/1.1 "), Some(badge.as_str()));
        let shown: String = text_in(&elements, at, "json").split(' ').collect();
        assert_eq!(&shown, body, "the card for {step} {state:?}");
        seen.push((step, state));
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 3, "one card per answer");

    // "Same status. Same shape. One wrong number.": creating answers the
    // same in both modes, and the two retrievals have the same status, the
    // same fields in the same order and the same types. One value differs.
    assert_eq!(healthy_create, regressed_create);
    assert_eq!(healthy_retrieve.0, regressed_retrieve.0);
    assert_eq!(healthy_retrieve.0, "HTTP/1.1 200 OK");
    let fields = |body: &str| -> Vec<(String, &'static str, String)> {
        let inner = body.trim_start_matches('{').trim_end_matches('}');
        let value: Value = serde_json::from_str(body).expect("JSON");
        inner
            .split(',')
            .map(|field| {
                let (name, written) = field.split_once(':').expect("a field");
                let name = name.trim_matches('"').to_owned();
                let kind = match &value[&name] {
                    Value::Number(_) => "number",
                    Value::String(_) => "string",
                    other => panic!("a field of the kind {other:?}"),
                };
                (name, kind, written.to_owned())
            })
            .collect()
    };
    let (healthy, regressed) = (fields(&healthy_retrieve.1), fields(&regressed_retrieve.1));
    assert_eq!(healthy.len(), regressed.len());
    let mut differing = Vec::new();
    for (was, is) in healthy.iter().zip(&regressed) {
        assert_eq!((&was.0, was.1), (&is.0, is.1), "same field, same type");
        if was.2 != is.2 {
            differing.push((was.0.as_str(), was.2.as_str(), is.2.as_str()));
        }
    }
    assert_eq!(differing, [("amount_minor", "1000", "1001")]);
    // Those two numbers are the ones that roll on the page.
    let amounts: Vec<String> = with_class(&elements, "amount")
        .into_iter()
        .map(|(_, element)| flat(&element.text))
        .collect();
    assert_eq!(amounts, ["1000", "1001"]);

    // The terminal: what the page prints is what `briven` prints against
    // each mode, but for the measured time, and the exit code is the one the
    // page names.
    for (at, run) in with_class(&elements, "run") {
        let (mode, code) = match run.attribute("data-state") {
            Some("healthy") => (Mode::Healthy, 0),
            Some("regressed") => (Mode::Regression, 1),
            other => panic!("a run for {other:?}"),
        };
        let (exit, printed) = Fixture::start(mode).run();
        assert_eq!(exit, Some(code));
        assert_eq!(
            text_in(&elements, at, "exit-code"),
            format!("exit code {code}")
        );
        let output = elements
            .iter()
            .enumerate()
            .find(|(index, element)| {
                element.name == "pre"
                    && inside(&elements, *index, |parent| std::ptr::eq(parent, run))
            })
            .expect("a run has its output")
            .1;
        let shown: Vec<String> = output.text.lines().map(timeless).collect();
        let printed: Vec<String> = printed.lines().map(timeless).collect();
        assert_eq!(shown, printed, "the output for {mode:?}");
    }

    // The scene behind the demo is told which side the switch is on, and
    // nothing else: the event carries no text of the page.
    let home = script("home.js");
    let scene = script("scene.js");
    assert!(home.contains("new CustomEvent('briven:mode'"));
    assert!(scene.contains("addEventListener('briven:mode'"));

    // Once the stage is seen, the command is typed and the answers follow
    // by themselves, in a wide window as in a narrow one: where the stage is
    // pinned the scroll moves the story on, and it does not hold the cards
    // and the terminal empty until the visitor has scrolled far enough.
    assert!(
        home.contains("send();\n        print(false);\n        gsap.delayedCall(0.8, respond);")
    );
    assert_eq!(
        home.matches("PINNED").count(),
        2,
        "its definition and the pin"
    );
    assert_eq!(home.matches("respond(false);").count(), 2);
}

/// The rows of a pack README's table of what breaks which contract: the
/// fault mode of the mock, the contract it fails, and what goes wrong, with
/// the README's code marks taken out.
fn faults(pack: &str) -> Vec<(String, String, String)> {
    let prefix = pack.split('-').next().expect("a name");
    text(&format!("contracts/{pack}/README.md"))
        .lines()
        .filter(|line| line.starts_with(&format!("| `{prefix}-")))
        .map(|line| {
            let cells: Vec<String> = line
                .trim_matches('|')
                .split(" | ")
                .map(|cell| cell.trim().replace('`', ""))
                .collect();
            assert_eq!(cells.len(), 3, "{line}");
            (cells[0].clone(), cells[1].clone(), cells[2].clone())
        })
        .collect()
}

/// The rows of a pack README's table of contracts: the file, and how many
/// requests a run of it sends.
fn requests(pack: &str) -> BTreeMap<String, String> {
    text(&format!("contracts/{pack}/README.md"))
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
            let file = cells
                .first()?
                .strip_prefix('`')?
                .strip_suffix(".contract.json`")?;
            (cells.len() == 3).then(|| (format!("{file}.contract.json"), cells[1].to_owned()))
        })
        .collect()
}

#[test]
fn every_number_on_the_pages_is_one_the_repository_has() {
    let readme = text("README.md");
    let stats = |file: &str| -> Vec<(String, String)> {
        let elements = elements(file);
        with_class(&elements, "stat")
            .into_iter()
            .map(|(at, _)| {
                (
                    text_in(&elements, at, "stat-value"),
                    text_in(&elements, at, "stat-text"),
                )
            })
            .collect()
    };
    let pairs = |stats: &[(String, String)]| -> Vec<(String, String)> { stats.to_vec() };
    let expect = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        rows.iter()
            .map(|(value, said)| ((*value).to_owned(), (*said).to_owned()))
            .collect()
    };

    // "Status": what is in the repository, counted from its files.
    let stripe = contracts(&root().join("contracts/stripe-test"));
    let github = contracts(&root().join("contracts/github-api"));
    let examples = contracts(&root().join("examples"));
    assert_eq!((examples.len(), stripe.len(), github.len()), (2, 4, 4));
    assert_eq!(
        contracts(&root().join("contracts")).len(),
        stripe.len() + github.len()
    );
    let packs = fs::read_dir(root().join("contracts"))
        .expect("the packs")
        .filter(|entry| entry.as_ref().expect("entry").path().is_dir())
        .count();
    let formats = readme
        .lines()
        .filter(|line| line.starts_with("## Contract format v"))
        .count();
    let (stripe_faults, github_faults) = (faults("stripe-test"), faults("github-api"));
    let mock = text("crates/mock-api/src/lib.rs");
    for (pack, rows) in [
        ("stripe-test", &stripe_faults),
        ("github-api", &github_faults),
    ] {
        let files = contracts(&root().join("contracts").join(pack));
        for (mode, contract, _) in rows {
            // The mock has the mode, and the contract it fails is the pack's.
            assert!(
                mock.contains(&format!("\"{mode}\" => ")),
                "the mock has {mode}"
            );
            assert!(
                files.contains(&format!("{contract}.contract.json")),
                "{mode}: {contract}"
            );
        }
    }
    let codes = (0..10)
        .filter(|code| {
            readme
                .lines()
                .any(|line| line.starts_with(&format!("| {code} | ")))
        })
        .count();
    assert_eq!((formats, packs, codes), (2, 2, 4));
    assert_eq!(
        pairs(&stats("status/index.html")),
        expect(&[
            (&formats.to_string(), "contract formats, v1 and v2"),
            (
                &(stripe.len() + github.len()).to_string(),
                "contracts in two packs"
            ),
            (
                &(stripe_faults.len() + github_faults.len()).to_string(),
                "fault modes in the packs' mocks, each caught by one contract"
            ),
            (&codes.to_string(), "exit codes, each with one meaning"),
        ])
    );

    // "Security": the limits of a run against a real API, as the README
    // gives them. The port is a name, not an amount, so it does not count up.
    assert!(readme.contains(
        "- 5 seconds per request, 30 seconds per run, at most 50 requests per run, \
         at least 250 ms between requests, and 256 KiB per response."
    ));
    assert!(readme.contains(
        "- HTTPS on port 443 to that one host, with certificate verification always on."
    ));
    // A number and its unit are two words, as the README writes them, so
    // that they are also two words when read aloud or copied.
    assert_eq!(
        pairs(&stats("security/index.html")),
        expect(&[
            ("5 s", "at most, for one request"),
            ("30 s", "at most, for one run"),
            ("50", "requests at most, in one run"),
            ("250 ms", "at least, between two requests"),
            ("256 KiB", "at most, for one response"),
            ("443", "the only port: HTTPS to the one host"),
        ])
    );
    for page in &PAGES {
        let fixed: Vec<String> = elements(page.file)
            .iter()
            .filter(|element| element.attributes.contains_key("data-fixed"))
            .map(|element| flat(&element.text))
            .collect();
        let expected: &[&str] = if page.file == "security/index.html" {
            &["443"]
        } else {
            &[]
        };
        assert_eq!(fixed, expected, "{}", page.file);
        // No other page has figures of this kind.
        let has = !stats(page.file).is_empty();
        let may = matches!(page.file, "security/index.html" | "status/index.html");
        assert_eq!(has, may, "{}", page.file);
    }

    // "How it works": the exit codes are the rows of the README's table,
    // and a wrong answer and a failed connection have different ones. Only
    // the first two have a color: green for passed, red for regressed.
    let how = elements("how-it-works/index.html");
    let cards: Vec<(String, String, bool, bool)> = with_class(&how, "exit-card")
        .into_iter()
        .map(|(at, card)| {
            let name = how
                .iter()
                .enumerate()
                .find(|(inner, element)| {
                    element.name == "h3"
                        && inside(&how, *inner, |parent| std::ptr::eq(parent, card))
                })
                .expect("a card has a heading")
                .1;
            (
                text_in(&how, at, "exit-num"),
                flat(&name.text),
                card.has_class("is-ok"),
                card.has_class("is-bad"),
            )
        })
        .collect();
    let expected = [
        ("0", "Passed", true, false),
        ("1", "Assertion failure", false, true),
        ("2", "Invalid or refused", false, false),
        ("3", "Execution error", false, false),
    ];
    assert_eq!(cards.len(), codes);
    for (card, wanted) in cards.iter().zip(expected) {
        assert_eq!((card.0.as_str(), card.1.as_str(), card.2, card.3), wanted);
    }
    let row = |code: &str| -> &str {
        let found = readme
            .lines()
            .find(|line| line.starts_with(&format!("| {code} | ")));
        found.unwrap_or_else(|| panic!("the README has a row for exit code {code}"))
    };
    assert!(row("0").contains("passed run"));
    assert_eq!(row("1"), "| 1 | Assertion failure |");
    assert!(row("2").contains("invalid") && row("2").contains("refused"));
    assert!(row("3").starts_with("| 3 | Execution error"));
    assert!(readme.contains("| `run: execution_error (connection failed)`, exit 3 |"));
    assert!(visible("how-it-works/index.html")
        .contains("A wrong answer and a failed connection never share a code"));

    // "Contracts": how many requests each contract sends, and what each
    // fault mode of the mock breaks, are the packs' own tables.
    let shown = elements("contracts/index.html");
    let mut counts = requests("stripe-test");
    counts.extend(requests("github-api"));
    assert_eq!(counts.len(), stripe.len() + github.len());
    for (at, _) in with_class(&shown, "pack-card") {
        let file = text_in(&shown, at, "pack-file");
        let tag = text_in(&shown, at, "card-tag");
        let count = &counts[&file];
        assert_eq!(tag.to_lowercase(), format!("{count} requests"), "{file}");
    }
    let listed: Vec<(String, String, String)> = with_class(&shown, "fault")
        .into_iter()
        .map(|(at, fault)| {
            let hit = text_in(&shown, at, "fault-hit");
            let hit = hit.strip_prefix("Fails ").expect("which contract fails");
            let mode = text_in(&shown, at, "fault-mode");
            // What is left of the item's text is what goes wrong.
            let said = flat(&fault.text);
            let said = said
                .strip_prefix(mode.as_str())
                .expect("the mode comes first");
            let said = said
                .strip_suffix(&format!("Fails {hit}"))
                .expect("the contract comes last");
            (mode, hit.to_owned(), said.trim().to_owned())
        })
        .collect();
    let mut expected = stripe_faults;
    expected.extend(github_faults);
    assert_eq!(listed, expected);
}

/// A line of output without the measured time, which differs from run to
/// run.
fn timeless(line: &str) -> String {
    match line.split_once(" in ") {
        Some((before, time)) if time.ends_with(" ms") => format!("{before} in N ms"),
        _ => line.to_owned(),
    }
}

/// A folder of one test under Cargo's temporary directory, made empty. It is
/// removed again when the test has passed.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let name = format!("briven-site-{label}-{}", std::process::id());
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a folder for the test");
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

/// The exit codes as a page gives them for looking up: the code, its name,
/// whether it has the color of passed or of regressed, what it means, and
/// what a CI job does with it.
fn exit_reference(page: &str) -> Vec<(String, String, bool, bool, String, String)> {
    let elements = elements(page);
    with_class(&elements, "exit-card")
        .into_iter()
        .map(|(at, card)| {
            let name = elements
                .iter()
                .enumerate()
                .find(|(inner, element)| {
                    element.name == "h3"
                        && inside(&elements, *inner, |parent| std::ptr::eq(parent, card))
                })
                .expect("a card has a heading")
                .1;
            let advice = text_in(&elements, at, "exit-ci");
            let label = text_in(&elements, at, "exit-ci-label");
            assert_eq!(label, "In CI", "{page}");
            let advice = advice.strip_prefix("In CI").expect("the label comes first");
            (
                text_in(&elements, at, "exit-num"),
                flat(&name.text),
                card.has_class("is-ok"),
                card.has_class("is-bad"),
                text_in(&elements, at, "card-text"),
                advice.trim().to_owned(),
            )
        })
        .collect()
}

#[test]
fn what_a_visitor_copies_and_looks_up_is_what_briven_does() {
    let readme = text("README.md");
    let comparison = text("docs/differentiation.md");

    // The first screen of the home page gets a developer to a first run:
    // the commands that install Briven, for each kind of system, which are
    // the first four lines of the README's quickstart; a way on to the
    // quickstart and to the source; and one line that says what Briven is.
    let home = elements(HOME);
    let hero = home
        .iter()
        .position(|element| element.name == "section" && element.has_class("hero"))
        .expect("the home page has a first screen");
    let in_hero = |at: usize| inside(&home, at, |parent| std::ptr::eq(parent, &home[hero]));
    let blocks: Vec<String> = home
        .iter()
        .enumerate()
        .filter(|(at, element)| element.name == "pre" && in_hero(*at))
        .map(|(_, element)| element.text.clone())
        .collect();
    let clone = "git clone https://github.com/brivenhq/briven.git briven\ncd briven\n";
    assert_eq!(
        blocks,
        [
            format!(
                "{clone}rustup toolchain install 1.100.1-x86_64-pc-windows-gnu --profile minimal \
                 --component rustfmt,clippy\ncargo install --locked --path crates/cli"
            ),
            format!(
                "{clone}rustup toolchain install 1.100.1 --profile minimal --component \
                 rustfmt,clippy\ncargo +1.100.1 install --locked --path crates/cli"
            ),
        ]
    );
    for block in &blocks {
        assert!(
            readme.contains(&format!("\n{block}\n")),
            "the README has, line after line:\n{block}"
        );
    }
    let said = visible(HOME);
    assert!(said.contains(
        "Needs Git and rustup, and on Windows the GNU binutils. No prebuilt binary exists yet, so \
         this builds Briven from source."
    ));
    assert!(readme.contains("Prerequisites: Git, [rustup](https://rustup.rs/)"));
    assert!(readme.contains("and on Windows the GNU binutils described in"));
    let ways: Vec<(String, &str, bool)> = home
        .iter()
        .enumerate()
        .filter(|(at, element)| {
            element.name == "a"
                && in_hero(*at)
                && inside(&home, *at, |parent| parent.has_class("actions"))
        })
        .map(|(_, link)| {
            (
                flat(&link.text),
                link.attributes["href"].as_str(),
                link.has_class("primary"),
            )
        })
        .collect();
    assert_eq!(
        ways,
        [
            ("Get started".to_owned(), "/quickstart/", true),
            ("View on GitHub".to_owned(), REPOSITORY, false),
        ]
    );
    let facts: Vec<String> = home
        .iter()
        .enumerate()
        .filter(|(at, element)| {
            element.name == "li"
                && in_hero(*at)
                && inside(&home, *at, |p| p.has_class("hero-facts"))
        })
        .map(|(_, fact)| flat(&fact.text))
        .collect();
    assert_eq!(
        facts,
        [
            "Open source",
            "Rust CLI",
            "Runs locally",
            "MIT OR Apache-2.0"
        ]
    );
    assert!(text("crates/cli/Cargo.toml").contains("\nlicense = \"MIT OR Apache-2.0\"\n"));
    for license in ["LICENSE-MIT", "LICENSE-APACHE"] {
        assert!(root().join(license).is_file(), "{license}");
    }

    // When to use it: four situations, each with a way on to the page that
    // says more, and one line on when Briven is not the tool, which is the
    // comparison document's own conclusion.
    let uses = with_class(&home, "use");
    assert_eq!(uses.len(), 4, "four situations");
    for (at, situation) in &uses {
        let links = home.iter().enumerate().filter(|(inner, element)| {
            element.name == "a" && inside(&home, *inner, |parent| std::ptr::eq(parent, *situation))
        });
        assert_eq!(links.count(), 1, "a situation leads on");
        assert!(inside(&home, *at, |parent| parent.attribute("id") == Some("uses")));
    }
    assert!(said.contains(
        "Briven is not a monitor. A CI job runs when your repository changes, not when the API \
         does. It also generates no inputs and validates no schema."
    ));
    assert!(comparison.contains(
        "A CI job runs when the repository changes, not when the API does, so it is not \
         monitoring either."
    ));
    assert!(comparison.contains("Briven does no input generation and no schema validation."));

    // The answers to the questions say what the repository's documents say.
    // On the other tools, the comparison is quoted for what it concedes;
    // Pact is not in it, and the page says so.
    for (on_the_page, document, in_the_document) in [
        (
            "a Newman collection can check everything the Stripe pack checks, and Hurl can \
             check all of it but the pagination case.",
            &comparison,
            "Everything the Stripe pack checks, a Newman collection can check, and Hurl can \
             check all but the pagination case",
        ),
        (
            "A key that is marked as live, such as one that starts with sk_live_, is refused \
             before any request.",
            &readme,
            "A key that is recognizably live is refused before any request",
        ),
        (
            "For api.stripe.com the key must start with sk_test_ or rk_test_.",
            &readme,
            "For `api.stripe.com` the key must start with `sk_test_` or `rk_test_`.",
        ),
        (
            "GitHub's API has no test mode, so the GitHub pack needs a real token.",
            &readme,
            "**GitHub's API has no test mode.** A real run uses a real token",
        ),
        (
            "Briven is a command-line program that runs on your machine, and no hosted \
             service exists.",
            &comparison,
            "Today: a command you run yourself. No scheduling, no alerting, no hosting.",
        ),
        (
            "GET and POST only, one host and one key per contract, at most 10 steps and 50 \
             requests.",
            &readme,
            "GET and POST only, so a contract cannot delete what it creates; bearer tokens \
             only; one host and one secret per contract",
        ),
        (
            "The GitHub pack has never been run against GitHub.",
            &readme,
            "The GitHub REST API pack has never been run against GitHub",
        ),
        (
            "That action was tested outside GitHub. It has not run on a GitHub runner yet.",
            &comparison,
            "it was tested outside GitHub and has not run there.",
        ),
        (
            "Briven is open source under the MIT license or the Apache License 2.0, at your \
             option. There is nothing to buy and no account to create.",
            &readme,
            "Briven is licensed under either of\n\n- Apache License, Version 2.0 \
             ([LICENSE-APACHE](LICENSE-APACHE))\n- MIT license ([LICENSE-MIT](LICENSE-MIT))\n\nat \
             your option.",
        ),
        (
            "No. Briven is a 0.1 developer preview with no published release, and installing \
             it needs a clone of the repository.",
            &text("SECURITY.md"),
            "Briven is a 0.1 developer preview with no published releases.",
        ),
    ] {
        assert!(
            said.contains(on_the_page),
            "the home page says: {on_the_page}"
        );
        assert!(
            document.contains(in_the_document),
            "a document of the repository says: {in_the_document}"
        );
    }
    assert!(said.contains("Pact was not part of the repository's comparison."));
    assert!(
        !comparison.contains("Pact"),
        "the comparison does not cover Pact"
    );
    assert!(readme.contains("at most 50 requests per run") && readme.contains("`steps` (1 to 10)"));
    assert!(root().join("action/action.yml").is_file());

    // The exit codes, to look up: the same reference on the two pages that
    // a developer has open while trying Briven. The names are the README's;
    // only the first two have a color; and only a pass lets a CI job go on.
    let reference = exit_reference("how-it-works/index.html");
    assert_eq!(
        reference,
        exit_reference("quickstart/index.html"),
        "the two pages give the same reference"
    );
    let row = |code: &str| -> &str {
        let found = readme
            .lines()
            .find(|line| line.starts_with(&format!("| {code} | ")));
        found.unwrap_or_else(|| panic!("the README has a row for exit code {code}"))
    };
    let expected = [
        (
            "0",
            "Passed",
            true,
            false,
            "Every step passed. Also: help, version, a valid contract and a history report.",
            "Help, version, valid contract, passed run or history report",
        ),
        (
            "1",
            "Assertion failure",
            false,
            true,
            "The API answered, and an answer was not what the contract says.",
            "Assertion failure",
        ),
        (
            "2",
            "Invalid or refused",
            false,
            false,
            "Wrong usage, an invalid or unreadable contract, or a host, variable or credential \
             that was refused. Nothing was sent.",
            "a refused host, variable or credential",
        ),
        (
            "3",
            "Execution error",
            false,
            false,
            "The run could not be completed, for example because the connection failed or a \
             time limit passed. Also: a passed run whose result could not be saved.",
            "a passed run whose result could not be saved",
        ),
    ];
    assert_eq!(reference.len(), expected.len());
    for (card, (code, name, ok, bad, meaning, in_the_readme)) in reference.iter().zip(expected) {
        assert_eq!(
            (
                card.0.as_str(),
                card.1.as_str(),
                card.2,
                card.3,
                card.4.as_str()
            ),
            (code, name, ok, bad, meaning)
        );
        assert!(
            row(code).contains(in_the_readme),
            "the README's row for {code}"
        );
        let advice = card.5.as_str();
        if code == "0" {
            assert_eq!(advice, "The job goes on. Nothing to do.");
        } else {
            assert!(
                advice.starts_with("Fail the job"),
                "exit {code} in CI: {advice}"
            );
        }
    }
    // A code other than 1 is never read as a regression, and the documents
    // say why: a wrong answer wins over a time limit, and what was refused
    // was refused before any request.
    assert!(reference[3]
        .5
        .contains("do not read it as a regression: no answer was found wrong"));
    assert!(text("docs/result-format.md")
        .contains("An assertion failure always wins over the time limits."));
    assert!(readme.contains("the run ends with exit 2 and a fixed reason, before any request"));

    // The contracts page. Every contract of the two packs has a card with a
    // button that copies the contract and a link to its file on GitHub. The
    // button copies the block that holds that file whole: the test of
    // commands and output holds each such block to its file.
    let shown = elements("contracts/index.html");
    let mut carded = BTreeSet::new();
    for (at, _) in with_class(&shown, "pack-card") {
        let name = text_in(&shown, at, "pack-file");
        let pack = ["stripe-test", "github-api"]
            .into_iter()
            .find(|pack| root().join("contracts").join(pack).join(&name).is_file())
            .unwrap_or_else(|| panic!("{name} is in no pack"));
        let path = format!("contracts/{pack}/{name}");
        let within =
            |inner: usize| inside(&shown, inner, |parent| std::ptr::eq(parent, &shown[at]));
        let buttons: Vec<&Element> = with_class(&shown, "copy")
            .into_iter()
            .filter(|(inner, _)| within(*inner))
            .map(|(_, button)| button)
            .collect();
        assert_eq!(buttons.len(), 1, "{name}: one button copies it");
        assert_eq!(
            buttons[0].attribute("aria-label"),
            Some(format!("Copy JSON of {name}").as_str())
        );
        let from = buttons[0]
            .attribute("data-from")
            .expect("which block it copies");
        let code = shown
            .iter()
            .position(|element| element.attribute("id") == Some(from))
            .unwrap_or_else(|| panic!("{name}: no block #{from}"));
        let block = &shown[shown[code].parent.expect("a block")];
        assert_eq!(block.attribute("data-file"), Some(path.as_str()), "{name}");
        assert_eq!(
            shown[code].text,
            text(&path).trim_end(),
            "{name}: the whole file"
        );
        let links: Vec<&Element> = shown
            .iter()
            .enumerate()
            .filter(|(inner, element)| element.name == "a" && within(*inner))
            .map(|(_, link)| link)
            .collect();
        assert_eq!(links.len(), 1, "{name}: one link");
        assert_eq!(
            links[0].attribute("href"),
            Some(format!("{REPOSITORY}/blob/main/{path}").as_str())
        );
        assert_eq!(links[0].label(), format!("View on GitHub: {name}"));
        assert_eq!(flat(&links[0].text), "View on GitHub");
        carded.insert(path);
    }
    assert_eq!(carded.len(), 8, "a card for each contract of the two packs");

    // "Write your own": the one contract on the site that is in no file,
    // with the two commands that try it. The page is held to the real
    // binary: the contract is valid, the commands print what the page shows
    // under them, and the run passes against the mock of the quickstart.
    let mut written: BTreeMap<&str, String> = BTreeMap::new();
    for page in &PAGES {
        for element in elements(page.file) {
            if let Some(what) = element.attribute("data-written") {
                assert_eq!(page.file, "contracts/index.html", "written for the page");
                assert_eq!(element.name, "pre", "{what}");
                let what = ["contract", "validate", "validated", "run", "ran"]
                    .into_iter()
                    .find(|known| *known == what)
                    .unwrap_or_else(|| panic!("a block written as `{what}`"));
                let twice = written.insert(what, element.text.clone());
                assert!(twice.is_none(), "two blocks are `{what}`");
            }
        }
    }
    assert_eq!(
        written.len(),
        5,
        "the contract, two commands and their output"
    );
    let contract: Value = serde_json::from_str(&written["contract"]).expect("JSON");
    assert_eq!(contract["version"], 1);
    assert_eq!(contract["target"], "local-demo");
    assert_eq!(contract["steps"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        written["contract"].lines().count(),
        16,
        "the lines the notes name"
    );
    let folder = Scratch::new("written");
    let file = "my-first.contract.json";
    fs::write(folder.0.join(file), format!("{}\n", written["contract"])).expect("the file");
    let briven = |arguments: &[&str]| -> (Option<i32>, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_briven"))
            .current_dir(&folder.0)
            .args(arguments)
            .output()
            .expect("briven runs");
        assert!(output.stderr.is_empty(), "briven wrote to stderr");
        (
            output.status.code(),
            String::from_utf8(output.stdout).expect("text"),
        )
    };
    // The window with the contract has the name that the commands use.
    let named = shown.iter().enumerate().any(|(at, title)| {
        title.has_class("window-title")
            && flat(&title.text) == file
            && shown.iter().enumerate().any(|(inner, block)| {
                block.attribute("data-written") == Some("contract")
                    && block.parent == title.parent.and_then(|bar| shown[bar].parent)
                    && inner > at
            })
    });
    assert!(
        named,
        "the window with the written contract is named {file}"
    );
    assert_eq!(written["validate"], format!("briven validate {file}"));
    let (code, printed) = briven(&["validate", file]);
    assert_eq!(code, Some(0), "the written contract is valid");
    assert_eq!(printed, format!("{}\n", written["validated"]));
    assert_eq!(
        written["validated"],
        format!(
            "valid: contract `{}` with 1 step(s)",
            contract["id"].as_str().expect("an id")
        )
    );
    // The page runs it against the mock of the quickstart, which listens on
    // the port a `local-demo` contract goes to. This mock listens on a port
    // of its own, so the test has to name it.
    assert_eq!(written["run"], format!("briven run {file}"));
    let mock = Fixture::start(Mode::Healthy);
    let origin = format!("http://{}", mock.addr);
    let (code, printed) = briven(&["run", file, "--base-url", &origin]);
    assert_eq!(code, Some(0), "the written contract passes");
    let printed: Vec<String> = printed.lines().map(timeless).collect();
    let on_the_page: Vec<String> = written["ran"].lines().map(timeless).collect();
    assert_eq!(on_the_page, printed);
    assert_eq!(printed, ["create: passed", "run: passed in N ms"]);
    assert!(readme.contains("briven-mock --mode healthy --port 8089"));
    // What the notes beside it say about the format is the README's.
    let notes = visible("contracts/index.html");
    for (on_the_page, in_the_readme) in [
        ("A contract has 1 to 10 steps.", "`steps` (1 to 10)"),
        ("A step has 1 to 20 assertions.", "`assertions` (1 to 20)"),
        (
            "a field the format does not know makes the contract invalid.",
            "Unknown fields are rejected at every level.",
        ),
    ] {
        assert!(
            notes.contains(on_the_page),
            "the contracts page says: {on_the_page}"
        );
        assert!(
            readme.contains(in_the_readme),
            "the README says: {in_the_readme}"
        );
    }

    // Troubleshooting, in the quickstart: every message it quotes is one
    // the README quotes, with the exit code the README gives it, and a row
    // without a message is a row of the README's own table.
    let quick = elements("quickstart/index.html");
    let fixes = with_class(&quick, "fix");
    assert_eq!(fixes.len(), 9, "the rows of the troubleshooting list");
    for (at, fix) in fixes {
        let within = |inner: usize| inside(&quick, inner, |parent| std::ptr::eq(parent, fix));
        let terms: Vec<(usize, &Element)> = quick
            .iter()
            .enumerate()
            .filter(|(inner, element)| element.name == "dt" && within(*inner))
            .collect();
        let answers = quick
            .iter()
            .enumerate()
            .filter(|(inner, element)| element.name == "dd" && within(*inner));
        assert_eq!(
            (terms.len(), answers.count()),
            (1, 1),
            "what is seen, and what to do"
        );
        let (term_at, term) = terms[0];
        let when = text_in(&quick, at, "fix-when");
        // When it happens comes first, as a word of its own: a space
        // stands between it and what is seen.
        let seen = flat(&term.text);
        let seen = seen
            .strip_prefix(when.as_str())
            .and_then(|rest| rest.strip_prefix(' '))
            .expect("when it happens comes first, then a space");
        let messages: Vec<&Element> = quick
            .iter()
            .enumerate()
            .filter(|(inner, element)| {
                element.name == "code"
                    && inside(&quick, *inner, |parent| {
                        std::ptr::eq(parent, &quick[term_at])
                    })
            })
            .map(|(_, message)| message)
            .collect();
        match messages.as_slice() {
            [] => assert!(
                readme.contains(&format!("| {seen} |")),
                "the README has a row for: {seen}"
            ),
            [message] => {
                let quoted = format!("`{}`", message.text);
                assert!(readme.contains(&quoted), "the README quotes {quoted}");
                if let Some((_, code)) = seen.split_once(", exit ") {
                    assert!(
                        readme.contains(&format!("{quoted}, exit {code} |")),
                        "the README gives {quoted} the exit code {code}"
                    );
                }
            }
            more => panic!("a row with {} messages", more.len()),
        }
    }
    assert_eq!(timeless("run: passed in 3 ms"), "run: passed in N ms");
    assert_eq!(timeless("create: passed"), "create: passed");
}

#[test]
fn the_statements_that_go_out_of_date_are_listed_and_are_on_the_pages() {
    let readme = text("site/README.md");
    let listed: Vec<&str> = readme
        .lines()
        .filter_map(|line| line.strip_prefix("> "))
        .collect();
    assert!(
        listed.len() >= 22,
        "site/README.md lists {} statements",
        listed.len()
    );
    let pages: Vec<String> = PAGES.iter().map(|page| visible(page.file)).collect();
    for statement in &listed {
        assert!(
            pages.iter().any(|page| page.contains(statement)),
            "on no page: {statement}"
        );
    }
    // The ones that a careless edit would most easily drop from the list:
    // that nothing is released, that the GitHub pack has never met GitHub,
    // and on which systems the steps were verified. And the ones that the
    // first screen and the questions say to a visitor who reads nothing
    // else: that the install builds from source, that there is no service
    // behind it, and how much of the remote path has been used.
    for needed in [
        "Briven is a 0.1 developer preview with no published release.",
        "they have never been run against GitHub.",
        "The Linux steps are covered only by a CI job that has not run yet, and macOS has not been verified.",
        "No prebuilt binary exists yet, so this builds Briven from source.",
        "Briven is a 0.1 developer preview with no published release, and installing it needs a clone of the repository.",
        "The remote path has one reported run behind it.",
        "The Stripe pack has one reported run behind it. The GitHub pack has never been run against GitHub.",
        "It has not run on a GitHub runner yet.",
        "no hosted service exists.",
        "Briven is not a monitor.",
    ] {
        assert!(
            listed.iter().any(|statement| statement.contains(needed)),
            "site/README.md lists: {needed}"
        );
    }
    // A date on a page is a date of something that happened: the one day of
    // the founder's run and of the verification, and the times in the
    // README's sample report.
    for (page, said) in PAGES.iter().zip(&pages) {
        for (at, _) in said.match_indices("2026-") {
            let date = &said[at..at + 10];
            assert_eq!(date, "2026-12-18", "{}: the date {date}", page.file);
        }
        for year in ["2025", "2027", "2028"] {
            assert!(!said.contains(year), "{}: the year {year}", page.file);
        }
    }
}

#[test]
fn the_files_of_other_projects_are_the_bytes_their_authors_published() {
    // The measure itself, against values that FIPS 180-4's examples give.
    assert_eq!(
        sha256(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    for (folder, kind) in [("vendor", ".js"), ("fonts", ".woff2")] {
        let rows = pinned(&format!("site/{folder}/README.md"));
        let listed: BTreeSet<String> = rows
            .iter()
            .map(|(name, _, _)| format!("{folder}/{name}"))
            .collect();
        let present: BTreeSet<String> = FILES
            .iter()
            .filter(|name| name.starts_with(folder) && name.ends_with(kind))
            .map(|name| (*name).to_owned())
            .collect();
        assert_eq!(listed, present, "site/{folder}/README.md lists its files");
        for (name, size, hash) in rows {
            let file = bytes(&format!("site/{folder}/{name}"));
            assert_eq!(file.len(), size, "{name}: bytes");
            assert_eq!(sha256(&file), hash, "{name}: SHA-256");
        }
    }
    // Git checks these files out as they are, also where it would otherwise
    // rewrite line ends.
    let attributes = text(".gitattributes");
    for rule in ["site/vendor/*.js -text", "site/fonts/*.woff2 binary"] {
        assert!(
            attributes.lines().any(|line| line == rule),
            ".gitattributes has `{rule}`"
        );
    }

    // Each file says what it is, and its license is next to it.
    let head = |name: &str| -> String {
        let file = text(&format!("site/vendor/{name}"));
        file.chars().take(400).collect()
    };
    for (name, title) in [
        ("gsap.min.js", "GSAP 3.15.1"),
        ("ScrollTrigger.min.js", "ScrollTrigger 3.15.1"),
    ] {
        assert!(head(name).contains(title), "{name} is {title}");
        assert!(head(name).contains("https://gsap.com/standard-license"));
    }
    assert!(head("lenis.min.js").contains("`1.3.32`"));
    let gsap = text("site/vendor/LICENSE-gsap.txt");
    assert!(gsap.contains("Standard \"No Charge\" GSAP License"));
    assert!(gsap.contains("Source: https://gsap.com/standard-license"));
    assert!(gsap.contains("This is not an open source license."));
    assert!(text("site/vendor/LICENSE-lenis.txt").contains("MIT License"));
    for name in ["OFL-Geist.txt", "OFL-JetBrainsMono.txt"] {
        let license = text(&format!("site/fonts/{name}"));
        assert!(
            license.contains("SIL OPEN FONT LICENSE Version 1.1"),
            "{name}"
        );
        // A subset keeps the family's name only where no name is reserved.
        assert!(!license.contains("with Reserved Font Name"), "{name}");
    }
    // The repository's own license statement does not claim them.
    let readme = text("README.md");
    for said in [
        "site/vendor/README.md",
        "site/fonts/README.md",
        "not an open source license",
    ] {
        assert!(
            readme.contains(said),
            "the README's license section: {said}"
        );
    }
    // The three libraries are the only code on the site that its authors
    // did not write: the scene is drawn with WebGL by a script of the
    // site's own, without a library.
    let vendored: Vec<&&str> = FILES
        .iter()
        .filter(|name| name.starts_with("vendor/") && name.ends_with(".js"))
        .collect();
    assert_eq!(vendored.len(), 3);
    let scripts: Vec<&&str> = FILES.iter().filter(|name| name.ends_with(".js")).collect();
    assert_eq!(scripts.len(), vendored.len() + OWN_SCRIPTS.len());
    assert!(text("site/vendor/README.md").contains("No 3D library"));

    // The stylesheet names the two families of the two files and no web font
    // besides; the other faces are fonts of the visitor's system, resized.
    let css = stylesheet();
    let faces: Vec<&str> = css
        .split("@font-face {")
        .skip(1)
        .map(|part| part.split_once('}').expect("a face is closed").0)
        .collect();
    let web: Vec<&&str> = faces.iter().filter(|face| face.contains("url(")).collect();
    assert_eq!(web.len(), 2);
    assert!(web[0].contains("font-family: \"Geist\";"));
    assert!(web[1].contains("font-family: \"JetBrains Mono\";"));
    for face in &faces {
        assert!(face.contains("url(") != face.contains("local("), "{face}");
        if face.contains("url(") {
            assert!(face.contains("font-display: swap;"), "text shows at once");
        }
    }

    // Every character on the pages, and every character the stylesheet
    // writes, is one that both font files hold. Another one would be drawn
    // in a fallback font.
    let held = |c: char| {
        let code = u32::from(c);
        c == '\n'
            || IN_THE_FONTS
                .iter()
                .any(|(first, last)| (*first..=*last).contains(&code))
    };
    for page in &PAGES {
        for element in elements(page.file) {
            if matches!(element.name.as_str(), "body" | "title") {
                let missing: BTreeSet<char> = element.text.chars().filter(|c| !held(*c)).collect();
                assert!(
                    missing.is_empty(),
                    "{}: not in the fonts: {missing:?}",
                    page.file
                );
            }
            // Text that a page hands to the stylesheet to write.
            for key in ["data-n", "aria-label", "content"] {
                let written = element.attribute(key).unwrap_or("");
                assert!(
                    written.chars().all(held),
                    "{}: {key}=\"{written}\"",
                    page.file
                );
            }
        }
    }
    for part in css.split("content: \"").skip(1) {
        let written = part.split_once('"').expect("a string is closed").0;
        assert!(
            written.chars().all(held),
            "the stylesheet writes {written:?}"
        );
    }
    let fonts = text("site/fonts/README.md");
    for (first, last) in IN_THE_FONTS {
        assert!(fonts.contains(&format!("U+{first:04X}")), "U+{first:04X}");
        assert!(fonts.contains(&format!("U+{last:04X}")), "U+{last:04X}");
    }
    assert!(held('A') && held('\u{2713}') && !held('\u{e9}') && !held('\u{1f600}'));
}
