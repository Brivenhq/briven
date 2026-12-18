//! `scripts/third-party-notices.sh`, which writes the notices file of a
//! release archive: every crate compiled into `briven` (with HTTPS support)
//! and `briven-mock` for one target, with its declared license and the
//! license files the crate ships.
//!
//! Most tests give the script a stand-in for `cargo` and a made-up registry
//! folder. That is how they show it a crate without a license file, a crate
//! whose sources are missing, and a license nobody has read. They use no
//! network and none of Cargo's own files.
//!
//! One test runs the script with the real `cargo`, for the crates of this
//! build. It is compiled only with the `https` feature: the script lists the
//! crates of an HTTPS build and reads their sources from Cargo's cache, and
//! those sources are there only after such a build. The release workflow
//! runs the tests with that feature on every platform before it packages
//! anything. That test contacts no host when the crates are cached, which
//! they are after the build that made it.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

const RULE: &str =
    "================================================================================";
const USAGE: &str = "usage: scripts/third-party-notices.sh <target-triple>\n";
/// A target name for the tests that never ask the real `cargo` about it.
const TARGET: &str = "x86_64-unknown-test-gnu";
/// What the script asks `cargo` for: the normal and build dependencies of
/// both binaries, with HTTPS support, for one target.
const ASKED: &str = "[tree][--locked][-p][briven][-p][briven-mock][--features][briven/https]\
                     [--target][x86_64-unknown-test-gnu][-e][normal,build][--prefix][none]\
                     [--no-dedupe][--format][{p}|{l}|{r}]\n";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The bash that runs the script. On Windows a plain `bash` on PATH can be
/// the WSL launcher, so Git's is looked up next to Git itself, as in
/// `tests/action.rs`. Set `BRIVEN_TEST_BASH` to use another bash.
fn bash() -> PathBuf {
    if let Some(path) = std::env::var_os("BRIVEN_TEST_BASH") {
        return PathBuf::from(path);
    }
    if !cfg!(windows) {
        // The full path, so that a test can give the script another PATH.
        let path = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&path)
            .map(|folder| folder.join("bash"))
            .find(|bash| bash.is_file());
        return found.unwrap_or_else(|| PathBuf::from("bash"));
    }
    let mut candidates = Vec::new();
    if let Ok(output) = Command::new("git").arg("--exec-path").output() {
        let exec_path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        candidates.extend(exec_path.ancestors().map(|dir| dir.join("bin/bash.exe")));
    }
    candidates.push(PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"));
    let found = candidates.into_iter().find(|path| path.is_file());
    found.expect(
        "Git's bash was not found. The notices script is tested with it on Windows: \
         install Git for Windows, or set BRIVEN_TEST_BASH to the path of a bash.exe",
    )
}

/// A stand-in for `cargo`: it records its arguments and prints the list the
/// test wrote, or fails when the test says so.
const FAKE_CARGO: &str = r#"#!/usr/bin/env bash
printf '[%s]' "$@" >>"$FAKE_CARGO_LOG"
printf '\n' >>"$FAKE_CARGO_LOG"
if [ -n "${FAKE_CARGO_EXIT:-}" ]; then
  echo "error: the stand-in for cargo was told to fail" >&2
  exit "$FAKE_CARGO_EXIT"
fi
cat "$FAKE_CARGO_TREE"
"#;

/// The files of one test: a made-up Cargo home and the stand-in for `cargo`,
/// in a folder of the test's own under Cargo's directory for test files.
/// Whatever an earlier run of the test left there is removed first.
struct Stand {
    folder: PathBuf,
}

impl Stand {
    fn new(label: &str) -> Self {
        let name = format!("briven-notices-{label}");
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("bin")).expect("the test's folder");
        std::fs::create_dir_all(folder.join("home/registry/src")).expect("the made-up registry");
        let cargo = folder.join("bin/cargo");
        std::fs::write(&cargo, FAKE_CARGO).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&cargo, mode).unwrap();
        }
        Self { folder }
    }

    /// Writes one file of a crate's sources into the made-up registry.
    /// `krate` is the folder Cargo would unpack it into: `name-version`.
    fn file(&self, index: &str, krate: &str, name: &str, text: &str) {
        let registry = self.folder.join("home/registry/src");
        let path = registry.join(index).join(krate).join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// An empty folder in a crate's sources.
    fn folder(&self, index: &str, krate: &str, name: &str) {
        let registry = self.folder.join("home/registry/src");
        std::fs::create_dir_all(registry.join(index).join(krate).join(name)).unwrap();
    }

    fn command(&self, target: &str, tree: &str) -> Command {
        std::fs::write(self.folder.join("tree.txt"), tree).unwrap();
        let _ = std::fs::remove_file(self.folder.join("cargo.log"));
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut folders = vec![self.folder.join("bin")];
        folders.extend(std::env::split_paths(&path));
        let mut command = Command::new(bash());
        command
            .arg(root().join("scripts/third-party-notices.sh"))
            .arg(target)
            .env("PATH", std::env::join_paths(folders).expect("a PATH"))
            .env("CARGO_HOME", self.folder.join("home"))
            .env("FAKE_CARGO_TREE", self.folder.join("tree.txt"))
            .env("FAKE_CARGO_LOG", self.folder.join("cargo.log"))
            .env_remove("FAKE_CARGO_EXIT")
            .current_dir(&self.folder);
        command
    }

    /// Runs the script for [`TARGET`], with `tree` as what `cargo tree`
    /// prints.
    fn notices(&self, tree: &str) -> Output {
        self.command(TARGET, tree).output().expect("bash starts")
    }

    /// What the stand-in for `cargo` was started with, one line per start.
    fn asked(&self) -> String {
        std::fs::read_to_string(self.folder.join("cargo.log")).unwrap_or_default()
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The text before the first entry.
fn heading(target: &str, crates: usize) -> String {
    format!(
        "Third-party notices for the Briven binaries (briven and briven-mock), target {target}\n\
         \n\
         The binaries in this archive contain code from the {crates} Rust crates listed\n\
         below, or were built with them. Each entry gives the crate's name and version,\n\
         the license it declares, where its source is published, and the license files\n\
         the crate itself ships, unchanged.\n\
         \n\
         Briven itself is licensed under MIT OR Apache-2.0; see LICENSE-MIT and\n\
         LICENSE-APACHE in this archive. The Rust standard library, which every binary\n\
         contains, is licensed under MIT OR Apache-2.0 by the Rust project and its\n\
         contributors (https://www.rust-lang.org/policies/licenses).\n"
    )
}

/// One entry: the crate, its declared license, where its source is, and its
/// license files as (path inside the crate, text).
fn entry(title: &str, license: &str, source: Option<&str>, files: &[(&str, &str)]) -> String {
    let mut text = format!("\n{RULE}\n{title}\nDeclared license: {license}\n");
    if let Some(source) = source {
        text.push_str(&format!("Source: {source}\n"));
    }
    for (path, content) in files {
        text.push_str(&format!("\n--- {path} ---\n\n{content}\n"));
    }
    text
}

/// The script's refusal: every crate it could not give a notice for.
fn incomplete(problems: &[&str]) -> String {
    let mut text = format!("error: third-party notices are incomplete for {TARGET}:\n");
    for problem in problems {
        text.push_str(&format!("  {problem}\n"));
    }
    text
}

#[test]
fn each_crate_is_listed_once_with_the_license_files_it_ships() {
    let stand = Stand::new("listed");
    // Two registries, as Cargo keeps one folder per index.
    let files = [
        (
            "index-a",
            "alpha-1.2.3",
            "LICENSE-MIT",
            "MIT text of alpha\n",
        ),
        (
            "index-a",
            "alpha-1.2.3",
            "LICENSE-APACHE",
            "Apache text of alpha\n",
        ),
        ("index-a", "alpha-1.2.3", "README.md", "not a license\n"),
        ("index-a", "alpha-1.2.3", "src/lib.rs", "// code\n"),
        // Names in other letter cases.
        (
            "index-a",
            "beta-macros-0.4.0",
            "license.md",
            "license of beta\n",
        ),
        ("index-a", "beta-macros-0.4.0", "Notice", "notice of beta\n"),
        ("index-a", "beta-macros-0.4.0", "Cargo.toml", "[package]\n"),
        // A folder of license files, and CRLF line endings.
        (
            "index-b",
            "gamma-2.0.0",
            "COPYING",
            "copying of gamma\r\nsecond line\r\n",
        ),
        (
            "index-b",
            "gamma-2.0.0",
            "LICENSES/ISC.txt",
            "ISC text of gamma\n",
        ),
        (
            "index-b",
            "gamma-2.0.0",
            "LICENSES/NOTE",
            "a note in the folder\n",
        ),
        (
            "index-b",
            "gamma-2.0.0",
            "LICENSES/deeper/x.txt",
            "not taken\n",
        ),
        (
            "index-b",
            "gamma-2.0.0",
            "docs/LICENSE-other",
            "not taken\n",
        ),
        // A text without a line break at its end, and a folder named `license`.
        ("index-b", "delta-0.1.0", "Licence.txt", "licence of delta"),
        (
            "index-b",
            "delta-0.1.0",
            "UNLICENSE",
            "unlicense of delta\n",
        ),
        (
            "index-b",
            "delta-0.1.0",
            "license/extra.txt",
            "extra of delta\n",
        ),
        ("index-b", "delta-0.1.0", "patents", "patents of delta\n"),
    ];
    for (index, krate, name, text) in files {
        stand.file(index, krate, name, text);
    }

    // As `cargo tree --no-dedupe` prints it: in no useful order, a crate as
    // often as it is used, the crates of this workspace with their folders,
    // and CRLF line endings on Windows.
    let tree = "briven v0.1.0 (C:\\work\\briven\\crates\\cli)|MIT OR Apache-2.0|https://example.invalid/briven\r\n\
                briven-runner v0.1.0 (/work/briven/crates/runner)|MIT OR Apache-2.0|\n\
                briven-contract v0.1.0 (/work/briven/crates/contract)|MIT OR Apache-2.0|\n\
                gamma v2.0.0|ISC|https://example.invalid/gamma\n\
                alpha v1.2.3|MIT OR Apache-2.0|https://example.invalid/alpha\r\n\
                beta-macros v0.4.0 (proc-macro)|(MIT OR Apache-2.0) AND Unicode-3.0|\n\
                delta v0.1.0|Unlicense/MIT|https://example.invalid/delta\n\
                briven-mock v0.1.0 (/work/briven/crates/mock-api)|MIT OR Apache-2.0|\n\
                alpha v1.2.3|MIT OR Apache-2.0|https://example.invalid/alpha\n\
                \n";
    let output = stand.notices(tree);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");

    let mut expected = heading(TARGET, 4);
    expected.push_str(&entry(
        "alpha 1.2.3",
        "MIT OR Apache-2.0",
        Some("https://example.invalid/alpha"),
        &[
            ("LICENSE-APACHE", "Apache text of alpha"),
            ("LICENSE-MIT", "MIT text of alpha"),
        ],
    ));
    expected.push_str(&entry(
        "beta-macros 0.4.0",
        "(MIT OR Apache-2.0) AND Unicode-3.0",
        None,
        &[
            ("Notice", "notice of beta"),
            ("license.md", "license of beta"),
        ],
    ));
    expected.push_str(&entry(
        "delta 0.1.0",
        "Unlicense/MIT",
        Some("https://example.invalid/delta"),
        &[
            ("Licence.txt", "licence of delta"),
            ("UNLICENSE", "unlicense of delta"),
            ("license/extra.txt", "extra of delta"),
            ("patents", "patents of delta"),
        ],
    ));
    expected.push_str(&entry(
        "gamma 2.0.0",
        "ISC",
        Some("https://example.invalid/gamma"),
        &[
            ("COPYING", "copying of gamma\nsecond line"),
            ("LICENSES/ISC.txt", "ISC text of gamma"),
            ("LICENSES/NOTE", "a note in the folder"),
        ],
    ));
    expected.push('\n');
    assert_eq!(stdout(&output), expected);
    assert_eq!(stand.asked(), ASKED);
}

#[test]
fn a_crate_that_cannot_be_given_its_notice_stops_the_script() {
    let stand = Stand::new("refused");
    for krate in [
        "good-1.0.0",
        "odd-2.0.0",
        "nameless-1.0.0",
        "llvm-1.0.0",
        "choice-1.0.0",
        "lower-1.0.0",
        "star-1.0.0",
    ] {
        stand.file("index", krate, "LICENSE", "a license text\n");
    }
    // Files and folders that are not a license file.
    stand.file("index", "bare-1.0.0", "README.md", "no license here\n");
    stand.file("index", "bare-1.0.0", "src/license.rs", "// code\n");
    stand.file("index", "bare-1.0.0", "MY-LICENSE", "not a name it takes\n");
    stand.folder("index", "bare-1.0.0", "LICENSES");
    stand.file(
        "index",
        "bare-1.0.0",
        "LICENSE-FILES/MIT",
        "not a folder it takes\n",
    );
    stand.folder("index", "hollow-1.0.0", "LICENSE");

    let good = "good v1.0.0|MIT|https://example.invalid/good\n";
    let cases = [
        ("absent v9.9.9|MIT|\n", "absent 9.9.9: sources not found"),
        (
            "bare v1.0.0|MIT|\n",
            "bare 1.0.0: no license file in the crate",
        ),
        (
            "hollow v1.0.0|MIT|\n",
            "hollow 1.0.0: no license file in the crate",
        ),
        (
            "odd v2.0.0|GPL-3.0-only|\n",
            "odd 2.0.0: declares a license that is not in this script's list: GPL-3.0-only",
        ),
        (
            "nameless v1.0.0||https://example.invalid/nameless\n",
            "nameless 1.0.0: declares a license that is not in this script's list: none",
        ),
        (
            "llvm v1.0.0|Apache-2.0 WITH LLVM-exception|\n",
            "llvm 1.0.0: declares a license that is not in this script's list: \
             Apache-2.0 WITH LLVM-exception",
        ),
        // An identifier that is only an alternative counts too.
        (
            "choice v1.0.0|MIT OR LGPL-2.1-or-later|\n",
            "choice 1.0.0: declares a license that is not in this script's list: \
             MIT OR LGPL-2.1-or-later",
        ),
        (
            "lower v1.0.0|mit|\n",
            "lower 1.0.0: declares a license that is not in this script's list: mit",
        ),
        (
            "star v1.0.0|*|\n",
            "star 1.0.0: declares a license that is not in this script's list: *",
        ),
        (
            "star v1.0.0|()|\n",
            "star 1.0.0: declares a license that is not in this script's list: ()",
        ),
    ];
    for (line, problem) in cases {
        // Alone, and next to a crate that is in order: no notices either way.
        for tree in [line.to_owned(), format!("{good}{line}")] {
            let output = stand.notices(&tree);
            assert_eq!(output.status.code(), Some(1), "{line}");
            assert_eq!(stdout(&output), "", "{line}");
            assert_eq!(stderr(&output), incomplete(&[problem]), "{line}");
        }
    }

    // Every crate that is not in order is named, not only the first.
    let tree = format!("odd v2.0.0|GPL-3.0-only|\n{good}bare v1.0.0|MIT|\nabsent v9.9.9|MIT|\n");
    let output = stand.notices(&tree);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "");
    let problems = [
        "absent 9.9.9: sources not found",
        "bare 1.0.0: no license file in the crate",
        "odd 2.0.0: declares a license that is not in this script's list: GPL-3.0-only",
    ];
    assert_eq!(stderr(&output), incomplete(&problems));

    // The crate that is in order, alone: the script writes its notice.
    let output = stand.notices(good);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let mut expected = heading(TARGET, 1);
    expected.push_str(&entry(
        "good 1.0.0",
        "MIT",
        Some("https://example.invalid/good"),
        &[("LICENSE", "a license text")],
    ));
    expected.push('\n');
    assert_eq!(stdout(&output), expected);
}

#[test]
fn a_list_without_a_third_party_crate_is_an_error() {
    let stand = Stand::new("empty");
    let own = "briven v0.1.0 (/work/briven/crates/cli)|MIT OR Apache-2.0|\n\
               briven-mock v0.1.0 (/work/briven/crates/mock-api)|MIT OR Apache-2.0|\n";
    for tree in ["", "\n\n", own] {
        let output = stand.notices(tree);
        assert_eq!(output.status.code(), Some(1), "{tree:?}");
        assert_eq!(stdout(&output), "", "{tree:?}");
        let expected = format!("error: cargo tree listed no third-party crate for {TARGET}\n");
        assert_eq!(stderr(&output), expected, "{tree:?}");
    }

    // `cargo tree` fails: the script fails with it and writes no notices,
    // whatever `cargo` printed before it failed.
    stand.file("index", "good-1.0.0", "LICENSE", "a license text\n");
    let output = stand
        .command(TARGET, "good v1.0.0|MIT|\n")
        .env("FAKE_CARGO_EXIT", "101")
        .output()
        .expect("bash starts");
    assert_eq!(output.status.code(), Some(101));
    assert_eq!(stdout(&output), "");
    assert_eq!(stand.asked(), ASKED);
}

#[test]
fn the_script_takes_one_target_name_and_nothing_else() {
    let stand = Stand::new("usage");
    let mut targets = vec![
        "",
        "x86_64 pc",
        "$(touch made-by-target)",
        "`touch made-by-target`",
        "a;b",
        "../x",
        "x86_64.unknown",
        "caf\u{e9}",
        "--help",
        "-x86_64-unknown-linux-gnu",
    ];
    // Git's bash on Windows cuts an argument at a line break before the
    // script sees it, so these two can only be shown elsewhere.
    if cfg!(unix) {
        targets.extend(["x86_64-unknown-linux-gnu\n", "x86_64\nunknown"]);
    }
    for target in targets {
        let output = stand
            .command(target, "good v1.0.0|MIT|\n")
            .output()
            .expect("bash starts");
        assert_eq!(output.status.code(), Some(2), "{target:?}");
        assert_eq!(stdout(&output), "", "{target:?}");
        assert_eq!(stderr(&output), USAGE, "{target:?}");
        assert_eq!(stand.asked(), "", "cargo was started for {target:?}");
    }
    assert!(!root().join("made-by-target").exists());
    assert!(!stand.folder.join("made-by-target").exists());

    // No argument at all.
    let output = Command::new(bash())
        .arg(root().join("scripts/third-party-notices.sh"))
        .output()
        .expect("bash starts");
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), USAGE);
}

/// The target this test run was built for, as the compiler names it.
#[cfg(feature = "https")]
fn host() -> String {
    let output = Command::new("rustc")
        .arg("-vV")
        .output()
        .expect("rustc starts");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let host = text.lines().find_map(|line| line.strip_prefix("host: "));
    host.expect("rustc names its host").trim().to_owned()
}

#[cfg(feature = "https")]
#[test]
fn the_notices_of_this_build_list_every_crate_with_its_license_files() {
    let host = host();
    let output = Command::new(bash())
        .arg(root().join("scripts/third-party-notices.sh"))
        .arg(&host)
        .current_dir(std::env::temp_dir())
        .output()
        .expect("bash starts");
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    assert!(!text.contains('\r'), "the file has LF line endings");
    let lines: Vec<&str> = text.lines().collect();

    // An entry starts with a rule, the crate's name and version, and the
    // license it declares. A license text may hold such a rule of its own,
    // so the line after the name decides.
    let starts: Vec<usize> = (0..lines.len().saturating_sub(2))
        .filter(|&at| lines[at] == RULE && lines[at + 2].starts_with("Declared license: "))
        .collect();
    assert!(
        text.starts_with(&heading(&host, starts.len())),
        "the heading counts {} entries",
        starts.len()
    );
    // 114 on Windows when this was written. Far fewer would mean that a part
    // of the dependency graph is missing.
    assert!(starts.len() >= 90, "{} entries", starts.len());

    let mut titles = Vec::new();
    let mut names = Vec::new();
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(lines.len());
        let title = lines[start + 1];
        let (name, version) = title.split_once(' ').expect("a name and a version");
        assert!(
            version.starts_with(|first: char| first.is_ascii_digit()) && !version.contains(' '),
            "{title}"
        );
        let license = lines[start + 2].strip_prefix("Declared license: ");
        assert!(
            license.is_some_and(|license| !license.is_empty()),
            "{title}"
        );
        // At least one license file of the crate, named and not empty.
        let files: Vec<usize> = (start + 3..end)
            .filter(|&at| lines[at].starts_with("--- ") && lines[at].ends_with(" ---"))
            .collect();
        assert!(!files.is_empty(), "{title} has no license file");
        let first = files[0];
        assert!(
            lines[first + 1..end]
                .iter()
                .any(|line| !line.trim().is_empty()),
            "{title}: the license file is empty"
        );
        titles.push(title);
        names.push(name);
    }
    // Each crate once.
    let mut sorted = titles.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), titles.len(), "a crate is listed twice");
    // The crates of this workspace are not third-party.
    for own in ["briven", "briven-contract", "briven-runner", "briven-mock"] {
        assert!(!names.contains(&own), "{own} is listed");
    }
    // What makes this the list of an HTTPS build with the mock.
    for expected in [
        "rustls",
        "aws-lc-sys",
        "reqwest",
        "tokio",
        "axum",
        "serde_json",
    ] {
        assert!(names.contains(&expected), "{expected} is missing");
    }
}
