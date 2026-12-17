//! End-to-end tests for `plumb-api validate` against the built binary.
//!
//! Fixtures are local and fake. Validation performs no requests; these tests
//! use no network. They create temp files only with exclusive creation, so an
//! existing file is never overwritten, and they remove only files they created.
//!
//! Network and device path tests point only at the local example file, never
//! at a named host, so even a broken guard could not reach the network.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_plumb-api");
const LIMIT: usize = 64 * 1024;
const HEADER: &str = "error: contract is invalid\n";
const UNREADABLE: &str = "error: the contract file could not be read; nothing was validated\n";
const USAGE: &str =
    "error: `validate` expects exactly one contract file path; see `plumb-api --help`\n";
const SYNTAX: &str = "input is not well-formed UTF-8 JSON";
const TOO_LARGE: &str = "  - contract: contract exceeds the 65536-byte limit\n";
const VALID_EXAMPLE: &str = "valid: contract `invoice-roundtrip` with 2 step(s)\n";
const TEMP_PREFIX: &str = "plumb-api-cli-it-";
const MAX_TEMP_ATTEMPTS: u32 = 100;

const INVALID_LINES: [&str; 9] = [
    "  - field /target: target must be `local-demo`",
    "  - field /steps/1/id: step id repeats an earlier step id",
    "  - field /steps/0/method: method must be GET or POST",
    "  - field /steps/0/path: path must be at most 1024 bytes, start with `/` and use only ASCII letters, digits, `-._~` and `/`, without empty interior or dot segments",
    "  - field /steps/0/assertions/0/expected: expected status must be an integer from 100 to 599",
    "  - field /steps/1/assertions/0/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes",
    "  - field /steps/1/assertions/0/from/pointer: JSON pointer must follow RFC 6901 and be at most 1024 bytes",
    "  - field /steps/1/assertions/0/from/step: capture must refer to an earlier step",
    "  - field /steps/2/assertions/0/from: field is not allowed for this operator",
];

/// Creates `path` only if it does not exist yet; never replaces a file.
/// If writing fails, removes only the file this call created.
fn create_exclusive(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes);
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

/// A temp file created by this test; only that file is removed on drop.
struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn new(label: &str, bytes: &[u8]) -> Self {
        let pid = std::process::id();
        for attempt in 0..MAX_TEMP_ATTEMPTS {
            let name = format!("{TEMP_PREFIX}{label}-{pid}-{attempt}.json");
            let path = std::env::temp_dir().join(name);
            match create_exclusive(&path, bytes) {
                Ok(()) => return Self { path },
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => panic!("temp file could not be created: {error}"),
            }
        }
        panic!("no unused temp file name was found");
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn examples_dir() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.join("..").join("..").join("examples")
}

fn example_path() -> PathBuf {
    examples_dir().join("invoice.contract.json")
}

fn invalid_path() -> PathBuf {
    examples_dir().join("fixtures").join("invalid.json")
}

/// The example's absolute path as plain text, without a verbatim prefix.
#[cfg(any(windows, unix))]
fn absolute_example() -> String {
    let canonical = fs::canonicalize(example_path()).expect("example path resolves");
    let text = canonical.to_str().expect("example path is Unicode");
    let plain = text.strip_prefix(r"\\?\").unwrap_or(text);
    plain.to_owned()
}

/// `prefix`, one code unit or byte that is not valid Unicode, then `suffix`.
#[cfg(windows)]
fn with_invalid_unicode(prefix: &str, suffix: &str) -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    let mut wide: Vec<u16> = prefix.encode_utf16().collect();
    wide.push(0xD800);
    wide.extend(suffix.encode_utf16());
    std::ffi::OsString::from_wide(&wide)
}

/// `prefix`, one code unit or byte that is not valid Unicode, then `suffix`.
#[cfg(unix)]
fn with_invalid_unicode(prefix: &str, suffix: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = prefix.as_bytes().to_vec();
    bytes.push(0xff);
    bytes.extend_from_slice(suffix.as_bytes());
    std::ffi::OsString::from_vec(bytes)
}

fn plumb_api<S: AsRef<OsStr>>(args: &[S]) -> Output {
    let output = Command::new(BIN).args(args).output();
    output.expect("the plumb-api binary starts")
}

fn validate(path: &Path) -> Output {
    plumb_api(&[OsStr::new("validate"), path.as_os_str()])
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

#[track_caller]
fn assert_invalid(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = stderr(output);
    assert!(text.starts_with(HEADER), "unexpected stderr: {text}");
    text
}

/// The plain local path must validate, proving later rejections come from
/// the prefix guard rather than from a missing or invalid file.
#[cfg(any(windows, unix))]
#[track_caller]
fn assert_plain_path_is_valid(local: &str) {
    let output = validate(Path::new(local));
    assert_eq!(
        output.status.code(),
        Some(0),
        "control path did not validate"
    );
    assert_eq!(stdout(&output), VALID_EXAMPLE);
    assert!(output.stderr.is_empty());
}

#[cfg(any(windows, unix))]
#[track_caller]
fn assert_rejected_as_unreadable(raw: &str) {
    let output = validate(Path::new(raw));
    assert_eq!(output.status.code(), Some(2), "not rejected: {raw}");
    assert!(output.stdout.is_empty(), "stdout not empty for: {raw}");
    assert_eq!(stderr(&output), UNREADABLE, "wrong stderr for: {raw}");
}

#[test]
fn temp_files_never_replace_existing_files() {
    let name = format!("{TEMP_PREFIX}foreign-{}-0.json", std::process::id());
    let foreign = std::env::temp_dir().join(name);
    create_exclusive(&foreign, b"foreign").expect("foreign file is created");
    let mine = TempFile::new("foreign", b"mine");
    assert_ne!(mine.path, foreign);
    let error = create_exclusive(&foreign, b"overwrite").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    drop(mine);
    let survived = fs::read(&foreign);
    let _ = fs::remove_file(&foreign);
    assert_eq!(survived.expect("foreign file survives"), b"foreign");
}

#[test]
fn valid_example_exits_0_with_summary_on_stdout() {
    let output = validate(&example_path());
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), VALID_EXAMPLE);
    assert!(output.stderr.is_empty());
}

#[test]
fn validation_does_not_modify_the_contract_file() {
    let original = fs::read(example_path()).expect("example is readable");
    let copy = TempFile::new("unchanged", &original);
    let output = validate(&copy.path);
    assert_eq!(output.status.code(), Some(0));
    let after = fs::read(&copy.path).expect("copy is readable");
    assert_eq!(after, original);
    let example_after = fs::read(example_path()).expect("example is readable");
    assert_eq!(example_after, original);
}

#[test]
fn invalid_fixture_exits_2_with_sanitized_issue_list() {
    let output = validate(&invalid_path());
    let text = assert_invalid(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "error: contract is invalid");
    assert_eq!(&lines[1..], INVALID_LINES);
    assert!(!text.to_lowercase().contains("canary"));
    assert!(!text.contains("ghost"));
    assert!(!text.contains("PUT"));
    assert!(!text.contains("700"));
    assert!(!text.contains("invalid.json"));
}

#[test]
fn invalid_output_is_deterministic() {
    let first = validate(&invalid_path());
    let second = validate(&invalid_path());
    assert_eq!(first.status.code(), second.status.code());
    assert_eq!(first.stdout, second.stdout);
    assert_eq!(first.stderr, second.stderr);
}

#[test]
fn too_many_issues_are_truncated() {
    let assertion = r#"{"op": "status_is", "expected": 700}"#;
    let assertions = [assertion; 20].join(", ");
    let steps: Vec<String> = (0..10)
        .map(|i| {
            format!(
                r#"{{"id": "s{i}", "method": "GET", "path": "/x", "assertions": [{assertions}]}}"#
            )
        })
        .collect();
    let text = format!(
        r#"{{"version": 1, "id": "many", "target": "local-demo", "steps": [{}]}}"#,
        steps.join(", ")
    );
    let file = TempFile::new("truncated", text.as_bytes());
    let stderr = assert_invalid(&validate(&file.path));
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1 + 32 + 1);
    let issue_lines = lines.iter().filter(|l| l.starts_with("  - field ")).count();
    assert_eq!(issue_lines, 32);
    assert_eq!(lines[33], "  - further issues were omitted");
}

#[test]
fn size_limit_is_inclusive() {
    let mut bytes = fs::read(example_path()).expect("example is readable");
    assert!(bytes.len() < LIMIT);
    bytes.resize(LIMIT, b' ');
    let at_limit = TempFile::new("at-limit", &bytes);
    let output = validate(&at_limit.path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), VALID_EXAMPLE);
    bytes.push(b' ');
    let over = TempFile::new("over-limit", &bytes);
    let text = assert_invalid(&validate(&over.path));
    assert_eq!(text, format!("{HEADER}{TOO_LARGE}"));
}

#[test]
fn very_large_file_is_rejected_as_too_large() {
    let bytes = vec![b'x'; 1024 * 1024];
    let file = TempFile::new("huge", &bytes);
    let text = assert_invalid(&validate(&file.path));
    assert_eq!(text, format!("{HEADER}{TOO_LARGE}"));
}

#[test]
fn malformed_inputs_exit_2() {
    let mut bom = vec![0xef, 0xbb, 0xbf];
    bom.extend_from_slice(&fs::read(example_path()).expect("example is readable"));
    let cases: [(&str, Vec<u8>); 5] = [
        ("empty", Vec::new()),
        ("open-brace", b"{".to_vec()),
        ("trailing-comma", b"{\"version\": 1,}".to_vec()),
        ("not-utf8", vec![0xff, 0xfe, 0x00]),
        ("bom", bom),
    ];
    for (label, bytes) in cases {
        let file = TempFile::new(label, &bytes);
        let text = assert_invalid(&validate(&file.path));
        assert!(text.contains(SYNTAX), "{label}: {text}");
    }
    let array = TempFile::new("array", b"[]");
    let text = assert_invalid(&validate(&array.path));
    assert!(text.contains("value has the wrong type or shape"));
}

#[test]
fn unknown_field_is_reported_without_echoing_it() {
    let example = fs::read_to_string(example_path()).expect("example is readable");
    let text = example.replacen('{', "{\"canary_field_xyz\": \"canary-value\", ", 1);
    let file = TempFile::new("unknown-field", text.as_bytes());
    let stderr = assert_invalid(&validate(&file.path));
    assert!(stderr.contains("unknown field"));
    assert!(!stderr.contains("canary"));
}

#[test]
fn missing_file_is_unreadable_and_not_echoed() {
    let name = format!("{TEMP_PREFIX}missing-{}.json", std::process::id());
    let path = std::env::temp_dir().join(&name);
    assert!(!path.exists());
    let output = validate(&path);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let text = stderr(&output);
    assert_eq!(text, UNREADABLE);
    assert!(!text.contains(&name));
}

#[cfg(any(windows, unix))]
#[test]
fn non_unicode_path_is_not_replaced_by_a_lookalike_file() {
    let example = fs::read(example_path()).expect("example is readable");
    let lookalike = TempFile::new("lossy-\u{FFFD}", &example);
    let lookalike_name = lookalike.path.file_name().expect("temp file has a name");
    let lookalike_name = lookalike_name.to_str().expect("lookalike name is Unicode");
    let prefix = format!("{TEMP_PREFIX}lossy-\u{FFFD}");
    let suffix = lookalike_name.strip_prefix(prefix.as_str());
    let suffix = suffix.expect("temp name starts with the prefix");
    let raw_name = with_invalid_unicode(&format!("{TEMP_PREFIX}lossy-"), suffix);
    assert!(raw_name.to_str().is_none());
    assert_eq!(raw_name.to_string_lossy(), lookalike_name);
    let raw = std::env::temp_dir().join(&raw_name);
    assert!(!raw.exists());
    let output = validate(&lookalike.path);
    assert_eq!(output.status.code(), Some(0));
    let output = validate(&raw);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(stderr(&output), UNREADABLE);
}

#[test]
fn directory_is_unreadable() {
    let output = validate(&examples_dir());
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(stderr(&output), UNREADABLE);
}

/// Verbatim, device and NT object prefixes that would otherwise reach the real
/// local example file are rejected before any open. No network host is named.
#[cfg(windows)]
#[test]
fn windows_verbatim_and_device_paths_to_a_local_file_are_rejected() {
    let local = absolute_example();
    let drive_letter = local.as_bytes().get(1) == Some(&b':');
    assert!(
        drive_letter,
        "the repository must be on a local drive letter"
    );
    assert_plain_path_is_valid(&local);
    let forward = local.replace('\\', "/");
    let variants = [
        format!(r"\\?\{local}"),
        format!(r"\\.\{local}"),
        format!("//?/{forward}"),
        format!("//./{forward}"),
        format!(r"\/?\{local}"),
        format!(r"/\.\{local}"),
        format!(r"\??\{local}"),
    ];
    for raw in &variants {
        assert_rejected_as_unreadable(raw);
    }
}

/// A double leading separator is rejected on every platform. On Unix,
/// `//<absolute>` would otherwise open the real local example file.
#[cfg(unix)]
#[test]
fn double_leading_separator_to_a_local_file_is_rejected() {
    let local = absolute_example();
    let rest = local
        .strip_prefix('/')
        .expect("absolute path starts with /");
    assert_plain_path_is_valid(&local);
    let variants = [
        format!("//{rest}"),
        format!("/\\{rest}"),
        format!("///{rest}"),
    ];
    for raw in &variants {
        assert_rejected_as_unreadable(raw);
    }
}

#[test]
fn overlong_path_and_pointer_report_byte_limits_without_echoing_input() {
    let long = format!("/{}", "a".repeat(1024));
    let text = format!(
        r#"{{"version":1,"id":"test","target":"local-demo","steps":[{{
            "id":"get","method":"GET","path":"{long}",
            "assertions":[{{"op":"json_exists","pointer":"{long}"}}]
        }}]}}"#
    );
    let file = TempFile::new("field-limits", text.as_bytes());
    let output = validate(&file.path);
    let report = assert_invalid(&output);
    for field in ["/steps/0/path", "/steps/0/assertions/0/pointer"] {
        assert!(report
            .lines()
            .any(|line| line.contains(field) && line.contains("1024 bytes")));
    }
    assert!(!report.contains(&long));
}

#[test]
fn validate_exits_3_when_the_result_pipe_is_closed() {
    for (input, valid) in [(example_path(), true), (invalid_path(), false)] {
        let (reader, writer) = io::pipe().expect("create output pipe");
        drop(reader);
        let mut command = Command::new(BIN);
        command.arg("validate").arg(input);
        if valid {
            command.stdout(writer);
        } else {
            command.stderr(writer);
        }
        let output = command.output().expect("run validate");
        assert_eq!(output.status.code(), Some(3));
        assert!(output.stdout.is_empty());
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn validate_requires_exactly_one_path() {
    let example = example_path();
    let none = plumb_api(&["validate"]);
    let two = plumb_api(&[
        OsStr::new("validate"),
        example.as_os_str(),
        example.as_os_str(),
    ]);
    for output in [none, two] {
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(stderr(&output), USAGE);
    }
}

#[test]
fn run_rejects_invalid_origin_even_for_a_valid_contract() {
    let example = example_path();
    let output = plumb_api(&[
        OsStr::new("run"),
        example.as_os_str(),
        OsStr::new("--base-url"),
        OsStr::new("http://example.invalid:80"),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    assert!(stdout(&output).contains("run: invalid"));
    assert!(!stdout(&output).contains("example.invalid"));
}

#[test]
fn help_documents_validate_and_exit_codes() {
    let output = plumb_api(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(text.contains("  plumb-api <command> [arguments]"));
    assert!(text.contains("validate <file>"));
    assert!(text.contains("65536 bytes"));
    assert!(text.contains("Exit codes:"));
    assert!(output.stderr.is_empty());
}
