//! The landing page in `site/` is static files: two pages and one stylesheet.
//!
//! These tests hold the folder to what `site/README.md` says about it: the
//! pages load nothing but their own stylesheet, they are well formed and can
//! be used without sight or a mouse, their colors keep enough contrast, their
//! links lead somewhere, and what they say about Briven is what the
//! repository's own documents say. Nothing here starts a browser or opens a
//! connection, so how the pages look is not tested.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const PAGES: [&str; 2] = ["index.html", "404.html"];
const REPOSITORY: &str = "https://github.com/brivenhq/briven";
const POLICY: &str =
    "default-src 'none'; style-src 'self'; img-src data:; base-uri 'none'; form-action 'none'";

/// Every element a page may use. A script, an image, a frame or a form is not
/// among them, so adding one fails a test until this list says so.
const ELEMENTS: [&str; 28] = [
    "a",
    "body",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "head",
    "header",
    "html",
    "li",
    "link",
    "main",
    "meta",
    "nav",
    "p",
    "pre",
    "section",
    "span",
    "strong",
    "title",
    "ul",
];

/// Elements without content and without a closing tag.
const VOID: [&str; 2] = ["link", "meta"];

/// Elements that may stand inside a paragraph, a heading or a link.
const PHRASING: [&str; 4] = ["a", "code", "span", "strong"];

/// Every attribute a page may use. `style` and the `on...` handlers are not
/// among them.
const ATTRIBUTES: [&str; 13] = [
    "aria-label",
    "aria-labelledby",
    "charset",
    "class",
    "content",
    "href",
    "http-equiv",
    "id",
    "lang",
    "name",
    "property",
    "rel",
    "role",
];

/// Text colors and the background each of them is used on.
const TEXT_ON_BACKGROUND: [(&str, &str); 10] = [
    ("text", "bg"),
    ("text", "surface"),
    ("muted", "bg"),
    ("muted", "surface"),
    ("link", "bg"),
    ("link", "surface"),
    ("button-text", "button-bg"),
    ("code-text", "code-bg"),
    ("code-ok", "code-bg"),
    ("code-bad", "code-bg"),
];

/// WCAG 2 level AA for text of normal size.
const MIN_CONTRAST: f64 = 4.5;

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

fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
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
/// It reads only the HTML these pages are written in: a doctype, lowercase
/// names, double-quoted attribute values without `<` or `>`, four entities,
/// no comments. A page it cannot read fails the test instead of going
/// unchecked.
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
                let inline_only = stack.iter().any(|open| {
                    matches!(*open, "p" | "h1" | "h2" | "h3" | "a" | "dt" | "figcaption")
                });
                assert!(
                    !inline_only || PHRASING.contains(&name),
                    "{page}: <{name}> inside text content ({stack:?})"
                );
                assert!(
                    name != "a" || !stack.contains(&"a"),
                    "{page}: a link inside a link"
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
            }
        }
    }
    assert!(stack.is_empty(), "{page}: never closed: {stack:?}");
    pieces
}

/// Each element of a page with its attributes and the text inside it,
/// in document order.
fn elements(page: &str) -> Vec<(String, BTreeMap<String, String>, String)> {
    let pieces = pieces(page);
    let mut found = Vec::new();
    for (at, piece) in pieces.iter().enumerate() {
        let Piece::Open { name, attributes } = piece else {
            continue;
        };
        let mut inside = String::new();
        let mut depth = 1;
        for later in &pieces[at + 1..] {
            if VOID.contains(&name.as_str()) {
                break;
            }
            match later {
                Piece::Open { name, .. } if !VOID.contains(&name.as_str()) => depth += 1,
                Piece::Open { .. } => {}
                Piece::Close(_) => depth -= 1,
                Piece::Text(text) => inside.push_str(text),
            }
            if depth == 0 {
                break;
            }
        }
        found.push((name.clone(), attributes.clone(), inside));
    }
    found
}

/// Text with every run of white space as one space.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a reader of the page sees, as one line.
fn visible(page: &str) -> String {
    let body = elements(page)
        .into_iter()
        .find(|(name, _, _)| name == "body")
        .unwrap_or_else(|| panic!("{page}: has a body"));
    flat(&body.2)
}

fn stylesheet() -> String {
    let css = text("site/styles.css");
    let mut out = String::new();
    let mut rest = css.as_str();
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find("*/").expect("a comment is closed");
        rest = &rest[start + end + 2..];
    }
    out.push_str(rest);
    out
}

/// The color variables of one `:root` block.
fn palette(block: &str) -> BTreeMap<String, [u8; 3]> {
    let mut colors = BTreeMap::new();
    for line in block.lines().map(str::trim) {
        let Some(declaration) = line.strip_prefix("--") else {
            continue;
        };
        let (name, value) = declaration.split_once(": ").expect("`--name: value;`");
        let hex = value
            .strip_prefix('#')
            .and_then(|value| value.strip_suffix(';'))
            .filter(|hex| hex.len() == 6)
            .unwrap_or_else(|| panic!("--{name} is not written as #rrggbb"));
        let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex digits");
        let repeated = colors.insert(name.to_owned(), [channel(0), channel(2), channel(4)]);
        assert!(repeated.is_none(), "--{name} is defined twice in one block");
    }
    colors
}

/// Relative luminance as WCAG 2 defines it.
fn luminance(color: [u8; 3]) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2])
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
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

#[test]
fn the_site_is_a_few_small_files_that_need_no_build() {
    let mut names: Vec<String> = fs::read_dir(root().join("site"))
        .expect("site/ exists")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .into_string()
                .expect("name")
        })
        .collect();
    names.sort();
    assert_eq!(names, ["404.html", "README.md", "index.html", "styles.css"]);

    let weight = text("site/index.html").len() + text("site/styles.css").len();
    assert!(
        weight <= 32 * 1024,
        "the page and its stylesheet are {weight} bytes"
    );
}

#[test]
fn a_page_loads_its_own_stylesheet_and_nothing_else() {
    for page in PAGES {
        let elements = elements(page);
        // `pieces` already refused every element and attribute that is not
        // on the lists above: no script, image, frame, form, inline style or
        // event handler can be on a page.
        let links: Vec<(&str, &str)> = elements
            .iter()
            .filter(|(name, _, _)| name == "link")
            .map(|(_, attributes, _)| (attributes["rel"].as_str(), attributes["href"].as_str()))
            .collect();
        let expected: &[(&str, &str)] = match page {
            "index.html" => &[
                ("canonical", "https://briven.dev/"),
                ("icon", "data:,"),
                ("stylesheet", "styles.css"),
            ],
            // A host can show this page for an address at any depth.
            _ => &[("icon", "data:,"), ("stylesheet", "/styles.css")],
        };
        assert_eq!(links, expected, "{page}");

        let policies: Vec<&str> = elements
            .iter()
            .filter(|(_, attributes, _)| attributes.contains_key("http-equiv"))
            .map(|(_, attributes, _)| attributes["content"].as_str())
            .collect();
        assert_eq!(policies, [POLICY], "{page}");

        for (name, attributes, _) in &elements {
            let Some(href) = attributes.get("href") else {
                continue;
            };
            let local = href.starts_with('#') || matches!(href.as_str(), "/" | "data:,");
            let sheet = name == "link" && href.ends_with("styles.css");
            assert!(
                local || sheet || href.starts_with("https://"),
                "{page}: href `{href}`"
            );
        }
    }

    let css = stylesheet();
    for loader in ["@import", "url(", "@font-face", "image-set(", "expression("] {
        assert!(!css.contains(loader), "the stylesheet has `{loader}`");
    }
}

#[test]
fn a_page_is_well_formed_and_usable_without_sight_or_a_mouse() {
    for page in PAGES {
        let elements = elements(page);
        let named =
            |wanted: &'static str| elements.iter().filter(move |(name, _, _)| name == wanted);

        let html: Vec<_> = named("html").collect();
        assert_eq!(html.len(), 1, "{page}");
        assert_eq!(html[0].1.get("lang").map(String::as_str), Some("en"));
        let titles: Vec<_> = named("title").collect();
        assert_eq!(titles.len(), 1, "{page}");
        assert!(titles[0].2.contains("Briven"), "{page}: the title");
        let viewport = named("meta").any(|(_, attributes, _)| {
            attributes.get("name").map(String::as_str) == Some("viewport")
                && attributes["content"] == "width=device-width, initial-scale=1"
        });
        assert!(viewport, "{page}: the page fits a small screen");

        // One main heading, and no level is skipped on the way down.
        let levels: Vec<u8> = elements
            .iter()
            .filter_map(|(name, _, _)| name.strip_prefix('h')?.parse().ok())
            .collect();
        assert_eq!(levels.iter().filter(|level| **level == 1).count(), 1);
        assert_eq!(levels[0], 1, "{page}: the first heading is the main one");
        for pair in levels.windows(2) {
            assert!(pair[1] <= pair[0] + 1, "{page}: heading levels {levels:?}");
        }

        // Ids are unique, and whatever refers to one finds it.
        let ids: Vec<&str> = elements
            .iter()
            .filter_map(|(_, attributes, _)| attributes.get("id").map(String::as_str))
            .collect();
        let distinct: BTreeSet<&str> = ids.iter().copied().collect();
        assert_eq!(ids.len(), distinct.len(), "{page}: an id is used twice");
        for (name, attributes, _) in &elements {
            if let Some(label) = attributes.get("aria-labelledby") {
                assert!(distinct.contains(label.as_str()), "{page}: {label}");
            }
            if let Some(fragment) = attributes.get("href").and_then(|h| h.strip_prefix('#')) {
                assert!(distinct.contains(fragment), "{page}: #{fragment}");
            }
            if name == "section" {
                let labelled = attributes.contains_key("aria-labelledby");
                assert!(labelled, "{page}: a section without a name");
            }
        }

        // One main region, and every link says where it goes.
        let mains: Vec<_> = named("main").collect();
        assert_eq!(mains.len(), 1, "{page}");
        assert_eq!(mains[0].1.get("id").map(String::as_str), Some("main"));
        for (_, attributes, inside) in named("a") {
            assert!(
                attributes.contains_key("href"),
                "{page}: a link without href"
            );
            assert!(!flat(inside).is_empty(), "{page}: a link without text");
        }
        // A list without bullets keeps its meaning for screen readers that
        // drop it together with the bullets.
        for (_, attributes, _) in named("ul") {
            let plain = attributes.get("class").map(String::as_str) == Some("checks");
            let role = attributes.get("role").map(String::as_str);
            assert!(plain || role == Some("list"), "{page}: a list without role");
        }
    }

    // The first link of the home page skips the navigation.
    let elements = elements("index.html");
    let first_link = elements
        .iter()
        .find(|(name, _, _)| name == "a")
        .expect("a link");
    assert_eq!(first_link.1["href"], "#main");
    assert_eq!(flat(&first_link.2), "Skip to content");
}

#[test]
fn text_keeps_its_contrast_in_the_light_and_the_dark_color_scheme() {
    let css = stylesheet();
    let (light, dark) = css
        .split_once("@media (prefers-color-scheme: dark)")
        .expect("the stylesheet has a dark color scheme");
    let (light, dark) = (palette(light), palette(dark));

    let names: BTreeSet<&str> = light.keys().map(String::as_str).collect();
    let dark_names: BTreeSet<&str> = dark.keys().map(String::as_str).collect();
    assert_eq!(names, dark_names, "both schemes define the same colors");
    // Every color is one that a pair below checks, or the decorative border.
    let mut checked: BTreeSet<&str> = TEXT_ON_BACKGROUND
        .iter()
        .flat_map(|(text, background)| [*text, *background])
        .collect();
    checked.insert("border");
    assert_eq!(names, checked);

    for (scheme, colors) in [("light", &light), ("dark", &dark)] {
        for (text, background) in TEXT_ON_BACKGROUND {
            let ratio = contrast(colors[text], colors[background]);
            assert!(
                ratio >= MIN_CONTRAST,
                "{scheme}: --{text} on --{background} is {ratio:.2}:1"
            );
        }
    }

    // The measure itself: black on white is 21:1, and a color has no
    // contrast with itself.
    assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-9);
    assert!((contrast([18, 52, 86], [18, 52, 86]) - 1.0).abs() < 1e-9);
    // A known failure: #777777 on white is below 4.5:1.
    assert!(contrast([0x77, 0x77, 0x77], [255, 255, 255]) < MIN_CONTRAST);

    // No color is written anywhere but in the two palettes.
    for line in css.lines().map(str::trim) {
        if line.starts_with("--") {
            continue;
        }
        for literal in ["#", "rgb(", "rgba(", "hsl(", "hsla("] {
            assert!(
                !line.contains(literal),
                "a color outside the palette: {line}"
            );
        }
    }
}

#[test]
fn the_pages_and_the_stylesheet_use_the_same_names() {
    let css = stylesheet();

    // Class names in selectors: what stands before a `{` and is not an at-rule.
    let mut styled = BTreeSet::new();
    let mut prelude = String::new();
    for c in css.chars() {
        match c {
            '{' => {
                if !prelude.trim_start().starts_with('@') {
                    for part in prelude.split('.').skip(1) {
                        let name: String = part
                            .chars()
                            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                            .collect();
                        styled.insert(name);
                    }
                }
                prelude.clear();
            }
            '}' | ';' => prelude.clear(),
            c => prelude.push(c),
        }
    }

    let mut used = BTreeSet::new();
    for page in PAGES {
        for (_, attributes, _) in elements(page) {
            let classes = attributes.get("class").map(String::as_str).unwrap_or("");
            used.extend(classes.split_whitespace().map(str::to_owned));
        }
    }
    assert_eq!(used, styled, "classes on the pages and in the stylesheet");

    // Every variable that is read is one that both palettes define.
    let defined: BTreeSet<&str> = css
        .lines()
        .filter_map(|line| line.trim().strip_prefix("--")?.split_once(':'))
        .map(|(name, _)| name)
        .collect();
    let mut read = BTreeSet::new();
    for part in css.split("var(--").skip(1) {
        read.insert(part.split_once(')').expect("var(...) is closed").0);
    }
    assert_eq!(
        read, defined,
        "colors that are read and colors that are defined"
    );
}

#[test]
fn every_link_leads_to_something_that_exists() {
    let readme = text("README.md");
    let mut outside = BTreeSet::new();
    for page in PAGES {
        for (name, attributes, _) in elements(page) {
            let address = match name.as_str() {
                "meta" if attributes.get("property").map(String::as_str) == Some("og:url") => {
                    attributes.get("content")
                }
                _ => attributes.get("href"),
            };
            if let Some(address) = address.filter(|address| address.starts_with("https://")) {
                outside.insert(address.clone());
            }
        }
    }
    for address in &outside {
        // The page sends a visitor nowhere that the README does not.
        let Some(file) = address.strip_prefix(&format!("{REPOSITORY}/blob/main/")) else {
            let known = readme.contains(address.trim_end_matches('/'));
            assert!(known, "{address} is not an address the README has");
            continue;
        };
        let (path, fragment) = file.split_once('#').unwrap_or((file, ""));
        assert!(root().join(path).is_file(), "{address}: no such file");
        if !fragment.is_empty() {
            let slugs = heading_slugs(&text(path));
            assert!(slugs.contains(fragment), "{address}: no such heading");
        }
    }

    // The slugs are GitHub's: these two are links the README itself uses.
    assert_eq!(slug("Prerequisites (Windows)"), "prerequisites-windows");
    assert!(readme.contains("(#quickstart-catch-the-1000-vs-1001-regression)"));
    assert_eq!(
        slug("Quickstart: catch the 1000 vs 1001 regression"),
        "quickstart-catch-the-1000-vs-1001-regression"
    );
}

#[test]
fn the_page_shows_the_demo_and_the_stripe_result_as_the_repository_has_them() {
    let elements = elements("index.html");
    let page = visible("index.html");

    // The result against Stripe's test mode, in the founder's words, as a
    // heading of its own, with who ran it and what it does not show.
    let headings: Vec<String> = elements
        .iter()
        .filter(|(name, _, _)| name == "h2")
        .map(|(_, _, inside)| flat(inside))
        .collect();
    let stripe = "4 contracts pass against Stripe test mode";
    assert!(
        headings.iter().any(|heading| heading == stripe),
        "{headings:?}"
    );
    for said in [
        "Reported by Briven's founder on 2026-12-18",
        "It is one run per contract, on one account.",
        "It says nothing about Stripe's production behavior.",
        "It is not evidence about any external provider.",
    ] {
        assert!(page.contains(said), "the page says: {said}");
    }
    // The README reports the same run.
    let readme = text("README.md");
    assert!(readme.contains("On 2026-12-18 the founder reported running the four contracts"));

    // Every line of every command and output on the page is a line of the
    // README, or part of the example contract: nothing is retyped from memory.
    let readme_lines: BTreeSet<&str> = readme.lines().map(str::trim_end).collect();
    let example = text("examples/invoice.contract.json");
    let mut shown = Vec::new();
    for (_, _, inside) in elements.iter().filter(|(name, _, _)| name == "pre") {
        for line in inside.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
            let known = readme_lines.contains(line) || example.contains(line);
            assert!(known, "not in the README or the example: {line}");
            shown.push(line.to_owned());
        }
    }
    for needed in [
        "git clone https://github.com/brivenhq/briven.git briven",
        "cargo install --locked --path crates/cli",
        "cargo install --locked --path crates/mock-api",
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
            "the page shows: {needed}"
        );
    }
    assert!(page.contains("1000") && page.contains("1001"));

    // The link to the source is on the page itself, not only on the 404 page.
    let to_repository = elements.iter().any(|(name, attributes, _)| {
        name == "a" && attributes.get("href").map(String::as_str) == Some(REPOSITORY)
    });
    assert!(to_repository, "the page links to the repository");
}

#[test]
fn the_statements_that_go_out_of_date_are_listed_and_are_on_the_page() {
    let page = visible("index.html");
    let readme = text("site/README.md");
    let listed: Vec<&str> = readme
        .lines()
        .filter_map(|line| line.strip_prefix("> "))
        .collect();
    assert!(
        listed.len() >= 5,
        "site/README.md lists {} statements",
        listed.len()
    );
    for statement in listed {
        assert!(page.contains(statement), "not on the page: {statement}");
    }
}
