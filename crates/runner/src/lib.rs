//! Workflow runner for Invariant.
//!
//! M0 foundation only: this crate names the commands the runner will provide and
//! reports them as unfinished. There is no transport, no file reading and no
//! network access. Contract validation arrives in M1 and execution in M2.

use std::fmt;

use invariant_contract::format_label;

/// Version of this runner crate.
pub const RUNNER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Commands the runner is planned to support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Validate a contract file (planned for M1).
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

    /// The roadmap milestone planned to implement this command.
    pub fn planned_milestone(self) -> &'static str {
        match self {
            Self::Validate => "M1",
            Self::Run => "M2",
        }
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
        let effect = match self.command {
            Command::Validate => "no contract was read",
            Command::Run => "no contract was read and no requests were made",
        };
        let name = self.command.name();
        let milestone = self.command.planned_milestone();
        let status = format!("`{name}` is not implemented yet (planned for {milestone})");
        write!(f, "{status}; {effect}")
    }
}

impl std::error::Error for Unfinished {}

/// Reports that `command` is unfinished. In M0 every command is unfinished;
/// nothing is read, executed or sent.
pub fn unfinished(command: Command) -> Unfinished {
    Unfinished { command }
}

/// Describes this runner and the contract format it targets.
pub fn describe() -> String {
    let format = format_label();
    format!("invariant-runner {RUNNER_VERSION}, {format}")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn validate_is_reported_unfinished() {
        let error = unfinished(Command::Validate);
        let expected = "`validate` is not implemented yet (planned for M1); no contract was read";
        assert_eq!(error.command(), Command::Validate);
        assert_eq!(error.to_string(), expected);
    }

    #[test]
    fn run_is_reported_unfinished_without_requests() {
        let message = unfinished(Command::Run).to_string();
        let prefix = "`run` is not implemented yet (planned for M2)";
        assert!(message.starts_with(prefix));
        assert!(message.ends_with("no requests were made"));
    }

    #[test]
    fn unfinished_is_a_std_error() {
        let error: Box<dyn std::error::Error> = Box::new(unfinished(Command::Run));
        assert!(error.to_string().contains("not implemented"));
    }

    #[test]
    fn describe_uses_runner_version_and_contract_format() {
        let expected = "invariant-runner 0.1.0, contract format v1";
        assert_eq!(RUNNER_VERSION, "0.1.0");
        assert_eq!(describe(), expected);
        assert!(describe().ends_with(&format_label()));
    }
}
