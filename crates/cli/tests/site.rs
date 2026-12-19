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
/// until this list says so.
const ELEMENTS: &[&str] = &[
    "a",
    "body",
    "button",
    "canvas",
    "circle",
    "code",
    "defs",
    "div",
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
    "svg",
    "text",
    "title",
    "ul",
];

/// Elements without content and without a closing tag.
const VOID: [&str; 2] = ["link", "meta"];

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
const PHRASING: [&str; 5] = ["a", "code", "span", "strong", "svg"];

/// Elements that hold text and phrasing elements only.
const TEXT_LEVEL: [&str; 12] = [
    "a",
    "button",
    "code",
    "figcaption",
    "h1",
    "h2",
    "h3",
    "h4",
    "p",
    "pre",
    "span",
    "strong",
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
    "data-file",
    "data-fixed",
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
const LOCAL_PROPERTIES: [(&str, &[&str]); 4] = [
    (
        "i",
        &[
            ".station",
            ".station:nth-child(2)",
            ".station:nth-child(3)",
            ".station:nth-child(4)",
        ],
    ),
    ("d", &["html.walk-on .station"]),
    ("e", &["html.walk-on .station"]),
    ("hang", &[".l", ".h2", ".h4", ".h6", ".h8", ".h9"]),
];

/// Custom properties that `main.js` sets on an element, and that the
/// stylesheet reads with a value to fall back on.
const SCRIPT_PROPERTIES: [&str; 8] = ["along", "gx", "gy", "lean", "p", "py", "rx", "ry"];

/// WCAG 2 level AA for text of normal size.
const MIN_CONTRAST: f64 = 4.5;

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
    "tl",
    "walk-on",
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
                assert!(
                    !control(name) || !stack.iter().any(|open| control(open)),
                    "{page}: a link or a button inside a link or a button"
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
    let size = |name: &str| text(&format!("site/{name}")).len();
    for page in &PAGES {
        let bytes = size(page.file);
        assert!(bytes <= 64 * 1024, "{} is {bytes} bytes", page.file);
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

        // The footer names every page, the home page too.
        let footers: Vec<usize> = elements
            .iter()
            .enumerate()
            .filter(|(_, element)| {
                element.name == "nav" && element.attribute("aria-label") == Some("Footer")
            })
            .map(|(at, _)| at)
            .collect();
        assert_eq!(footers.len(), 1, "{file}: one footer navigation");
        let mut all = vec![("Home", "/")];
        all.extend(NAVIGATION);
        assert_eq!(links_in(footers[0]), named(&all), "{file}");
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
    // stores, with two exceptions: the flag that says the intro has played,
    // and the scene's words with the worker that draws it, further down.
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
        "sessionStorage",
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
    let stored: Vec<&str> = own
        .match_indices("localStorage")
        .map(|(at, _)| {
            let rest = &own[at..];
            &rest[..rest.find(')').expect("a call") + 1]
        })
        .collect();
    assert_eq!(
        stored,
        [
            "localStorage.getItem('briven:intro')",
            "localStorage.setItem('briven:intro', '1')"
        ]
    );
    // Only the first script touches it, and every page tells its visitors
    // about that flag.
    assert!(script("boot.js").contains("localStorage"));
    for page in &PAGES {
        assert!(
            visible(page.file).contains(
                "This site sets no cookies, runs no analytics and loads nothing from other \
                 sites: its scripts and fonts are served from this site. It keeps one flag in \
                 your browser's local storage, so that the intro on the home page plays once."
            ),
            "{}",
            page.file
        );
    }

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
    // What the page sends is numbers and two flags; the first message adds
    // the canvas and what never changes. No text of the page is in it.
    assert!(scene.contains(
        "var said = { place: [along, left * left * (3 - 2 * left)], aim: [aimX, aimY], \
         mode: mode, run: inView && !document.hidden };"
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
        // The root says which page it is: its lead colors, and on the home
        // page that the first script may play the intro.
        assert_eq!(html[0].attribute("class"), Some(page.theme), "{file}");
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
        // The home page announces the switch, and the quickstart a copy; a
        // page without either announces nothing.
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
        let copies = with_class(&elements, "copy").len();
        assert_eq!(switches, usize::from(file == HOME), "{file}: the switch");
        assert_eq!(copies > 0, file == "quickstart/index.html", "{file}");
        assert_eq!(announced, switches + usize::from(copies > 0), "{file}");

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

    // The tabs of the quickstart: one list, one selected tab, and each tab
    // and its panel name each other.
    let elements = self::elements("quickstart/index.html");
    let tabs: Vec<_> = elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.attribute("role") == Some("tab"))
        .collect();
    assert_eq!(tabs.len(), 2);
    let selected: Vec<_> = tabs
        .iter()
        .filter(|(_, tab)| tab.attribute("aria-selected") == Some("true"))
        .collect();
    assert_eq!(selected.len(), 1, "one tab is selected");
    for (at, tab) in &tabs {
        let in_list = inside(&elements, *at, |parent| {
            parent.attribute("role") == Some("tablist")
                && parent.attributes.contains_key("aria-label")
        });
        assert!(in_list, "a tab stands in a named tab list");
        let chosen = tab.attribute("aria-selected") == Some("true");
        assert_eq!(tab.attribute("tabindex").is_none(), chosen, "one tab stop");
        let panel = elements
            .iter()
            .find(|element| element.attribute("id") == tab.attribute("aria-controls"))
            .expect("checked above");
        assert_eq!(panel.attribute("role"), Some("tabpanel"));
        assert_eq!(panel.attribute("aria-labelledby"), tab.attribute("id"));
        assert_eq!(panel.has_class("is-active"), chosen, "the shown panel");
        // Without scripts both panels are shown, each under a heading of
        // its own that names the system.
        let heading = elements.iter().enumerate().find(|(index, element)| {
            element.name == "h3" && inside(&elements, *index, |parent| std::ptr::eq(parent, panel))
        });
        let heading = heading.expect("a panel has a heading").1;
        assert!(flat(&heading.text).starts_with(&flat(&tab.text)));
    }
    // No other page has tabs.
    for page in &PAGES {
        let tabs = self::elements(page.file)
            .iter()
            .filter(|element| element.attribute("role") == Some("tab"))
            .count();
        assert_eq!(
            tabs > 0,
            page.file == "quickstart/index.html",
            "{}",
            page.file
        );
    }
}

#[test]
fn text_keeps_its_contrast_on_every_surface() {
    let css = stylesheet();
    let colors = palette(&css);
    let rules = rules(&css);
    let wash = |name: &str| format!("{name}-wash");
    let deep = |name: &str| format!("{name}-deep");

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
        let ratio = contrast(colors[text], colors[background]);
        assert!(
            ratio >= MIN_CONTRAST,
            "--{text} on --{background} is {ratio:.2}:1"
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
                let ratio = contrast_of(point, exact(colors[surface]));
                assert!(
                    ratio >= MIN_CONTRAST,
                    "{theme}: the gradient at {step}/10 on --{surface} is {ratio:.2}:1"
                );
            }
            let ratio = contrast_of(exact(colors["bg"]), point);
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
    let side = opacity(".aurora.side .glow") * strongest;
    assert!(
        side < low && low < hero && hero < 1.0,
        "{side} {low} {hero}"
    );
    let canvas = exact(colors["bg"]);
    let on_glow = |text: &str, accent: &str, strength: f64, under: Mixed| {
        let surface = mix(exact(colors[&deep(accent)]), strength, under);
        contrast_of(exact(colors[text]), surface)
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
        // Behind every other section they are weaker, so that the dimmest
        // text color keeps AA on them too.
        for (kind, strength) in [("low", low), ("side", side)] {
            let ratio = on_glow("text-3", accent, strength, canvas);
            assert!(
                ratio >= MIN_CONTRAST,
                "--text-3 on a {kind} --{accent}-deep glow is {ratio:.2}:1"
            );
        }
        small_text_fails_somewhere |= on_glow("text-3", accent, hero, canvas) < MIN_CONTRAST;
    }
    // Which is why site/DESIGN.md keeps the dimmest text color off the open
    // canvas of a first screen.
    assert!(small_text_fails_somewhere);

    // The same colors light a corner of a card and the sheet of the menu.
    // A light of at most 30% is weak enough for the dimmest text on the
    // card's surface. Only the sheet is lit more strongly, and not more
    // than a first screen; its text is checked below.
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
                    if strength > 0.3 {
                        assert_eq!(rule.selector, "html.js .nav-links", "a light of {strength}");
                        assert!(strength <= hero, "{}: a light of {strength}", rule.selector);
                        sheet = sheet.max(strength);
                        continue;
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
    assert!(sheet > 0.3, "the sheet of the menu is lit");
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
            let ratio = contrast_of(exact(colors[values[1]]), surface);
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
    for (kind, strength) in [("hero", hero), ("low", low), ("side", side)] {
        let row = format!("| {kind} | {strength:.3} |");
        assert!(design.contains(&row), "site/DESIGN.md has {row}");
    }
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
    assert_eq!(reduced.len(), 1, "one rule for reduced motion");
    assert_eq!(reduced[0].selector, "*, *::before, *::after");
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

    // Between two pages the browser itself makes the move: the stylesheet
    // asks for it, no script does, and only for a visitor who has not asked
    // for reduced motion. A browser that does not know the rule loads the
    // next page as it always did.
    let between: Vec<&Rule> = rules
        .iter()
        .filter(|rule| rule.selector == "@view-transition")
        .collect();
    assert_eq!(between.len(), 1);
    assert_eq!(
        between[0].within,
        ["@media (prefers-reduced-motion: no-preference)"]
    );
    assert_eq!(
        between[0].declarations,
        [("navigation".to_owned(), "auto".to_owned())]
    );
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
    // The bar keeps its place while the page under it changes: it and its
    // marker have names of their own, each on one element of a page.
    let kept: Vec<(&str, &str)> = rules
        .iter()
        .filter_map(|rule| Some((rule.selector.as_str(), rule.get("view-transition-name")?)))
        .collect();
    assert_eq!(
        kept,
        [
            (".nav::before", "nav-back"),
            (".nav-bar", "nav"),
            (".nav-links a[aria-current=\"page\"]::after", "nav-marker"),
        ]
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
        "root.classList.remove('js', 'motion', 'live', 'demo-on', 'intro-on', 'menu-open', 'walk-on');"
    ));
    assert!(main.contains("rescue();\n    throw error;"));
    assert!(home.contains("root.classList.remove('demo-on', 'staged');"));
    assert!(home.contains("rescue();\n    throw error;"));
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
fn the_pointer_is_the_systems_own() {
    let css = stylesheet();
    let rules = rules(&css);

    // The stylesheet names one pointer, the hand, on what can be pressed:
    // links, buttons and the two words beside the demo's switch. Everything
    // else has the pointer the visitor's system gives it.
    let pointers: Vec<(&str, &str)> = rules
        .iter()
        .filter_map(|rule| Some((rule.selector.as_str(), rule.get("cursor")?)))
        .collect();
    assert_eq!(
        pointers,
        [
            ("a", "pointer"),
            ("button", "pointer"),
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
    // text it writes before a line. Three are read by these tests alone:
    // they say which lines of which file a block of code shows, and which
    // step of the example contract a response card of the demo shows.
    for name in &data {
        let read = css.contains(&format!("[{name}"))
            || css.contains(&format!("attr({name})"))
            || has_word(&own, name)
            || (name == "data-lenis-prevent" && lenis.contains(name.as_str()))
            || matches!(name.as_str(), "data-file" | "data-lines" | "data-step");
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
    for page in &PAGES {
        let file = page.file;
        let elements = elements(file);
        for (at, element) in elements.iter().enumerate() {
            // The name on a window that shows a file is the file's.
            if element.has_class("window-title") {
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
                let indent = line.text.len() - line.text.trim_start().len();
                let hang: Vec<&str> = line
                    .attribute("class")
                    .unwrap_or("")
                    .split_whitespace()
                    .filter(|class| {
                        class.len() > 1
                            && class.starts_with('h')
                            && class[1..].bytes().all(|b| b.is_ascii_digit())
                    })
                    .collect();
                let expected_hang = if indent == 0 {
                    Vec::new()
                } else {
                    vec![format!("h{indent}")]
                };
                assert_eq!(
                    hang,
                    expected_hang,
                    "{file}: {source}, line {}",
                    first + offset
                );
            }
        }
    }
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
    let timeless = |line: &str| match line.split_once(" in ") {
        Some((before, time)) if time.ends_with(" ms") => format!("{before} in N ms"),
        _ => line.to_owned(),
    };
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
    assert_eq!(timeless("run: passed in 3 ms"), "run: passed in N ms");
    assert_eq!(timeless("create: passed"), "create: passed");

    // The scene behind the demo is told which side the switch is on, and
    // nothing else: the event carries no text of the page.
    let home = script("home.js");
    let scene = script("scene.js");
    assert!(home.contains("new CustomEvent('briven:mode'"));
    assert!(scene.contains("addEventListener('briven:mode'"));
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
    assert_eq!(
        pairs(&stats("security/index.html")),
        expect(&[
            ("5s", "at most, for one request"),
            ("30s", "at most, for one run"),
            ("50", "requests at most, in one run"),
            ("250ms", "at least, between two requests"),
            ("256KiB", "at most, for one response"),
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

#[test]
fn the_statements_that_go_out_of_date_are_listed_and_are_on_the_pages() {
    let readme = text("site/README.md");
    let listed: Vec<&str> = readme
        .lines()
        .filter_map(|line| line.strip_prefix("> "))
        .collect();
    assert!(
        listed.len() >= 7,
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
    // and on which systems the steps were verified.
    for needed in [
        "Briven is a 0.1 developer preview with no published release.",
        "they have never been run against GitHub.",
        "The Linux steps are covered only by a CI job that has not run yet, and macOS has not been verified.",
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
