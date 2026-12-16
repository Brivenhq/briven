//! Workflow runner for Invariant.
//!
//! M1: the runner exposes bounded contract loading and validation on top of
//! `invariant-contract`. Loading reads at most one byte more than the contract
//! size limit, validates the complete contract and never performs network
//! access. Workflow execution, transport and `run` are planned for M2 and
//! remain unfinished.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use invariant_contract::{format_label, parse_contract};

pub use invariant_contract::validation::MAX_CONTRACT_BYTES;
pub use invariant_contract::{Contract, Issue, IssueKind, ValidationError};

/// Version of this runner crate.
pub const RUNNER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Commands the runner provides or plans to provide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Validate a contract file (implemented in M1).
    Validate,
    /// Run a contract against the local demo target (planned for M2).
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
        matches!(self, Self::Validate)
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
    format!("invariant-runner {RUNNER_VERSION}, {format}")
}

/// Why a contract file could not be loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The file could not be opened or read. OS details are not exposed.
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

/// Reads at most `MAX_CONTRACT_BYTES + 1` bytes, so oversized input is
/// detected without reading it all.
pub fn read_bounded<R: Read>(reader: R) -> io::Result<Vec<u8>> {
    let limit = MAX_CONTRACT_BYTES as u64 + 1;
    let mut bytes = Vec::new();
    reader.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Validates contract bytes completely. Performs no I/O.
pub fn validate_bytes(bytes: &[u8]) -> Result<Contract, ValidationError> {
    parse_contract(bytes)
}

/// Reads a bounded contract file and validates it completely.
pub fn load_contract(path: &Path) -> Result<Contract, LoadError> {
    let file = File::open(path).map_err(|_| LoadError::Unreadable)?;
    let bytes = read_bounded(file).map_err(|_| LoadError::Unreadable)?;
    validate_bytes(&bytes).map_err(LoadError::Invalid)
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

    fn temp_path(label: &str) -> PathBuf {
        let name = format!("invariant-runner-{label}-{}.json", std::process::id());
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
    fn run_is_reported_unfinished_without_requests() {
        assert!(!Command::Run.is_implemented());
        let error = unfinished(Command::Run).expect("run is unfinished");
        assert_eq!(error.command(), Command::Run);
        let message = error.to_string();
        let prefix = "`run` is not implemented yet (planned for M2)";
        assert!(message.starts_with(prefix));
        assert!(message.ends_with("no requests were made"));
    }

    #[test]
    fn unfinished_is_a_std_error() {
        let error = unfinished(Command::Run).expect("run is unfinished");
        let error: Box<dyn std::error::Error> = Box::new(error);
        assert!(error.to_string().contains("not implemented"));
    }

    #[test]
    fn describe_uses_runner_version_and_contract_format() {
        let expected = "invariant-runner 0.1.0, contract format v1";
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
