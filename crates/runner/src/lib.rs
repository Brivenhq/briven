//! Workflow runner for Briven.
//!
//! Loading is bounded and offline. Execution uses an injectable transport
//! after the entire contract and its destination have been validated. The
//! destination is a literal loopback origin unless a format v2 contract
//! declares one remote host and the caller confirms it; see [`Options`].
//!
//! A contract's secret is a reference to an environment variable. It is read
//! last, checked, and handed only to the transport; see [`secret`].
//!
//! Before any file is opened, contract paths that name a Windows network,
//! device or verbatim location are rejected as unreadable. See
//! [`is_network_or_device_path`]. The check is lexical, so validation never
//! asks the operating system to contact a share or open a device by path.

mod execution;
pub mod remote;
pub mod request;
pub mod result;
pub mod secret;
pub mod transport;
pub use execution::{run, run_file, run_file_with, run_with, Options, REMOTE_REQUEST_INTERVAL};

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use briven_contract::{format_label, parse_versioned};

pub use briven_contract::v2::holds_key_marker;
pub use briven_contract::validation::{is_slug, MAX_ASSERTIONS, MAX_CONTRACT_BYTES, MAX_STEPS};
pub use briven_contract::{Contract, Issue, IssueKind, ValidationError};

/// Version of this runner crate.
pub const RUNNER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Commands the runner provides or plans to provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Validate a contract file (implemented in M1).
    Validate,
    /// Run a contract against the local demo target.
    Run,
}

impl Command {
    /// Parses an exact, case-sensitive command name.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "validate" => Some(Self::Validate),
            "run" => Some(Self::Run),
            _ => None,
        }
    }

    /// The command name as typed on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Self::Validate => "validate",
            Self::Run => "run",
        }
    }

    /// The roadmap milestone that implements this command.
    pub fn planned_milestone(self) -> &'static str {
        match self {
            Self::Validate => "M1",
            Self::Run => "M2",
        }
    }

    /// Whether this build implements the command.
    pub fn is_implemented(self) -> bool {
        matches!(self, Self::Validate | Self::Run)
    }
}

/// Error reporting that a command is not implemented in this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfinished {
    command: Command,
}

impl Unfinished {
    /// The command that was requested.
    pub fn command(&self) -> Command {
        self.command
    }
}

impl fmt::Display for Unfinished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let effect = "no contract was read and no requests were made";
        let name = self.command.name();
        let milestone = self.command.planned_milestone();
        let status = format!("`{name}` is not implemented yet (planned for {milestone})");
        write!(f, "{status}; {effect}")
    }
}

impl std::error::Error for Unfinished {}

/// Reports that `command` is unfinished, or `None` if this build implements it.
/// Nothing is read, executed or sent.
pub fn unfinished(command: Command) -> Option<Unfinished> {
    if command.is_implemented() {
        None
    } else {
        Some(Unfinished { command })
    }
}

/// Describes this runner and the contract format it targets.
pub fn describe() -> String {
    let format = format_label();
    format!("briven-runner {RUNNER_VERSION}, {format}")
}

/// Why a contract file could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The file could not be opened or read, or its path names a network,
    /// device or verbatim location. OS details are not exposed.
    Unreadable,
    /// The bytes were read but are not a valid contract.
    Invalid(ValidationError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable => f.write_str("the contract file could not be read"),
            Self::Invalid(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LoadError {}

fn is_separator(byte: u8) -> bool {
    byte == b'\\' || byte == b'/'
}

#[cfg(windows)]
fn is_dos_device(name: &std::ffi::OsStr) -> bool {
    // Check only the stem, even if the extension isn't valid Unicode.
    let bytes = name.as_encoded_bytes();
    let end = bytes
        .iter()
        .position(|b| matches!(b, b'.' | b':'))
        .unwrap_or(bytes.len());
    let Ok(stem) = std::str::from_utf8(&bytes[..end]) else {
        return false;
    };
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "CONIN$" | "CONOUT$" | "PRN" | "AUX" | "NUL" => true,
        other => other
            .strip_prefix("COM")
            .or_else(|| other.strip_prefix("LPT"))
            .is_some_and(|port| {
                matches!(port.as_bytes(), [b'1'..=b'9']) || matches!(port, "¹" | "²" | "³")
            }),
    }
}

/// Whether `path` names a Windows network, device or verbatim location.
///
/// The check is lexical on the path's raw OS bytes and never touches the
/// filesystem. It rejects:
///
/// - paths whose first two characters are both `\` or `/` in any combination,
///   which covers UNC shares (`\\server\share`), extended UNC (`\\?\UNC\`),
///   the device namespace (`\\.\`) and verbatim paths (`\\?\`), together
///   with their forward-slash and mixed-separator forms;
/// - NT object paths starting with `\??\` (or `/??/`).
///
/// Windows also rejects reserved DOS devices in ordinary path components.
/// This cannot detect mapped network drives, symbolic links or junctions that
/// redirect a local-looking path.
pub fn is_network_or_device_path(path: &Path) -> bool {
    #[cfg(windows)]
    if path.components().any(
        |component| matches!(component, std::path::Component::Normal(name) if is_dos_device(name)),
    ) {
        return true;
    }
    let bytes = path.as_os_str().as_encoded_bytes();
    matches!(bytes, [a, b, ..] if is_separator(*a) && is_separator(*b))
        || matches!(bytes, [a, b'?', b'?', d, ..] if is_separator(*a) && is_separator(*d))
}

/// Reads at most `MAX_CONTRACT_BYTES + 1` bytes, so oversized input is
/// detected without reading it all.
pub fn read_bounded<R: Read>(reader: R) -> io::Result<Vec<u8>> {
    let limit = MAX_CONTRACT_BYTES as u64 + 1;
    let mut bytes = Vec::new();
    reader.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Validates contract bytes completely, in format v1 or v2 as the contract's
/// `version` says. Performs no I/O and reads no environment variable.
pub fn validate_bytes(bytes: &[u8]) -> Result<Contract, ValidationError> {
    parse_versioned(bytes)
}

fn open_file(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn read_with<R, F>(path: &Path, open: F) -> Result<Vec<u8>, LoadError>
where
    R: Read,
    F: FnOnce(&Path) -> io::Result<R>,
{
    if is_network_or_device_path(path) {
        return Err(LoadError::Unreadable);
    }
    let reader = open(path).map_err(|_| LoadError::Unreadable)?;
    read_bounded(reader).map_err(|_| LoadError::Unreadable)
}

fn load_with<R: Read>(
    path: &Path,
    open: impl FnOnce(&Path) -> io::Result<R>,
) -> Result<Contract, LoadError> {
    let bytes = read_with(path, open)?;
    validate_bytes(&bytes).map_err(LoadError::Invalid)
}

/// Reads a bounded contract file and validates it completely.
///
/// Network, device and verbatim paths are rejected as
/// [`LoadError::Unreadable`] before the file is opened.
pub fn load_contract(path: &Path) -> Result<Contract, LoadError> {
    load_with(path, open_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs::{self, OpenOptions};
    use std::io::{self, Cursor, ErrorKind, Write};
    use std::path::{Path, PathBuf};

    const MINIMAL: &str = r#"{"version": 1, "id": "ping", "target": "local-demo", "steps": [
        {"id": "get", "method": "GET", "path": "/health",
         "assertions": [{"op": "status_is", "expected": 200}]}]}"#;
    const MAX_TEMP_ATTEMPTS: u32 = 100;

    const FORBIDDEN: [&str; 14] = [
        r"\\server\share\contract.json",
        "//server/share/contract.json",
        r"\/server\share\contract.json",
        r"/\server/share/contract.json",
        r"\\?\UNC\server\share\contract.json",
        "//?/UNC/server/share/contract.json",
        r"\\?\C:\contracts\contract.json",
        "//?/C:/contracts/contract.json",
        r"\\.\pipe\contract",
        "//./pipe/contract",
        r"\\.\C:\contracts\contract.json",
        r"\??\C:\contracts\contract.json",
        "/??/C:/contracts/contract.json",
        r"\\",
    ];

    const LOCAL: [&str; 10] = [
        "contract.json",
        r"contracts\contract.json",
        "./contract.json",
        r".\contract.json",
        "/tmp/contract.json",
        r"\contracts\contract.json",
        r"C:\contracts\contract.json",
        "C:/contracts/contract.json",
        "?/contract.json",
        "/a//b.json",
    ];

    fn temp_path(label: &str) -> PathBuf {
        let name = format!("briven-runner-{label}-{}.json", std::process::id());
        std::env::temp_dir().join(name)
    }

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
            for attempt in 0..MAX_TEMP_ATTEMPTS {
                let path = temp_path(&format!("{label}-{attempt}"));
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

    /// An opener that must never run; reaching it means the guard failed.
    fn must_not_open(_: &Path) -> io::Result<Cursor<Vec<u8>>> {
        panic!("a network or device path must be rejected before any open");
    }

    /// `prefix` followed by one code unit or byte that is not valid Unicode.
    #[cfg(windows)]
    fn non_unicode_after(prefix: &str) -> std::ffi::OsString {
        use std::os::windows::ffi::OsStringExt;
        let mut wide: Vec<u16> = prefix.encode_utf16().collect();
        wide.push(0xD800);
        std::ffi::OsString::from_wide(&wide)
    }

    /// `prefix` followed by one code unit or byte that is not valid Unicode.
    #[cfg(unix)]
    fn non_unicode_after(prefix: &str) -> std::ffi::OsString {
        use std::os::unix::ffi::OsStringExt;
        let mut bytes = prefix.as_bytes().to_vec();
        bytes.push(0xff);
        std::ffi::OsString::from_vec(bytes)
    }

    #[test]
    fn parses_known_commands() {
        assert_eq!(Command::parse("validate"), Some(Command::Validate));
        assert_eq!(Command::parse("run"), Some(Command::Run));
    }

    #[test]
    fn rejects_unknown_empty_and_miscased_commands() {
        assert_eq!(Command::parse(""), None);
        assert_eq!(Command::parse("deploy"), None);
        assert_eq!(Command::parse("Validate"), None);
        assert_eq!(Command::parse("RUN"), None);
        assert_eq!(Command::parse(" run"), None);
    }

    #[test]
    fn names_round_trip_through_parse() {
        for command in [Command::Validate, Command::Run] {
            assert_eq!(Command::parse(command.name()), Some(command));
        }
    }

    #[test]
    fn planned_milestones_follow_roadmap() {
        assert_eq!(Command::Validate.planned_milestone(), "M1");
        assert_eq!(Command::Run.planned_milestone(), "M2");
    }

    #[test]
    fn validate_is_implemented() {
        assert!(Command::Validate.is_implemented());
        assert_eq!(unfinished(Command::Validate), None);
    }

    #[test]
    fn run_is_implemented() {
        assert!(Command::Run.is_implemented());
        assert_eq!(unfinished(Command::Run), None);
    }

    #[test]
    fn unfinished_is_a_std_error() {
        let error = Unfinished {
            command: Command::Run,
        };
        assert_eq!(error.command(), Command::Run);
        assert!(error.to_string().ends_with("no requests were made"));
        let error: Box<dyn std::error::Error> = Box::new(error);
        assert!(error.to_string().contains("not implemented"));
    }

    #[test]
    fn describe_uses_runner_version_and_contract_format() {
        let expected = "briven-runner 0.1.0, contract format v1";
        assert_eq!(RUNNER_VERSION, "0.1.0");
        assert_eq!(describe(), expected);
        assert!(describe().ends_with(&format_label()));
    }

    #[test]
    fn read_bounded_stops_one_byte_past_the_limit() {
        let input = vec![b' '; MAX_CONTRACT_BYTES + 100];
        let bytes = read_bounded(Cursor::new(input)).expect("in-memory read");
        assert_eq!(bytes.len(), MAX_CONTRACT_BYTES + 1);
        assert!(validate_bytes(&bytes).unwrap_err().has(IssueKind::TooLarge));
    }

    #[test]
    fn read_bounded_keeps_small_input_intact() {
        let bytes = read_bounded(Cursor::new(MINIMAL.as_bytes())).expect("in-memory read");
        assert_eq!(bytes, MINIMAL.as_bytes());
    }

    #[test]
    fn validate_bytes_accepts_minimal_contract() {
        let contract = validate_bytes(MINIMAL.as_bytes()).expect("valid");
        assert_eq!(contract.id(), "ping");
        assert_eq!(contract.steps().len(), 1);
    }

    #[test]
    fn load_contract_reports_missing_file_as_unreadable() {
        let path = temp_path("missing-absent");
        assert!(!path.exists());
        assert_eq!(load_contract(&path), Err(LoadError::Unreadable));
        let message = LoadError::Unreadable.to_string();
        assert_eq!(message, "the contract file could not be read");
    }

    #[test]
    fn load_contract_reads_and_validates_a_file() {
        let file = TempFile::new("valid", MINIMAL.as_bytes());
        let loaded = load_contract(&file.path);
        assert_eq!(loaded.expect("valid contract").id(), "ping");
    }

    #[test]
    fn load_contract_reports_invalid_content() {
        let file = TempFile::new("invalid", b"{}");
        match load_contract(&file.path) {
            Err(LoadError::Invalid(error)) => assert!(error.has(IssueKind::MissingField)),
            other => panic!("expected invalid contract, got {other:?}"),
        }
    }

    #[test]
    fn network_and_device_paths_are_rejected_before_open() {
        for raw in FORBIDDEN {
            let path = Path::new(raw);
            assert!(is_network_or_device_path(path), "not rejected: {raw}");
            let loaded = load_with(path, must_not_open);
            assert_eq!(loaded, Err(LoadError::Unreadable), "wrong error: {raw}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn dos_devices_are_rejected_before_open_without_blocking_similar_files() {
        let device = non_unicode_after("NUL.");
        assert_eq!(
            load_with(Path::new(&device), must_not_open),
            Err(LoadError::Unreadable)
        );
        for raw in [
            "CON",
            "conin$",
            "CONOUT$",
            "nul.json",
            "prn ",
            "AUX:stream",
            r"C:\dir\Com1 .json",
            "C:lpt9",
            "./COM².txt",
            "dir/LPT³/file",
        ] {
            assert_eq!(
                load_with(Path::new(raw), must_not_open),
                Err(LoadError::Unreadable),
                "{raw}"
            );
        }
        for raw in [
            "console",
            "null.json",
            "com10",
            "lpt1a",
            "a.con",
            "auxiliary",
        ] {
            assert!(!is_network_or_device_path(Path::new(raw)), "{raw}");
        }
    }

    #[test]
    fn local_paths_are_opened_exactly_as_given() {
        for raw in LOCAL {
            let path = Path::new(raw);
            assert!(!is_network_or_device_path(path), "rejected: {raw}");
            let mut opened = None;
            let loaded = load_with(path, |seen| {
                opened = Some(seen.to_path_buf());
                Ok(Cursor::new(MINIMAL.as_bytes()))
            });
            assert_eq!(loaded.expect("valid contract").id(), "ping");
            assert_eq!(opened.as_deref(), Some(path));
        }
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn non_unicode_network_paths_are_rejected_before_open() {
        for prefix in [r"\\server\share\", "//server/share/", r"\\?\UNC\server\"] {
            let raw = non_unicode_after(prefix);
            assert!(raw.to_str().is_none());
            let path = Path::new(&raw);
            assert!(is_network_or_device_path(path));
            assert_eq!(load_with(path, must_not_open), Err(LoadError::Unreadable));
        }
    }

    #[test]
    fn temp_files_never_replace_existing_files() {
        let foreign = temp_path("foreign-0");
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
}
