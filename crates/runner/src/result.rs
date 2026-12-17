//! The evidence schema has no fields for raw HTTP data or assertion values.
use serde::Serialize;
use sha2::{Digest, Sha256};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    AssertionFailed,
    Invalid,
    ExecutionError,
    Skipped,
}

impl Status {
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Passed => 0,
            Self::AssertionFailed => 1,
            Self::Invalid => 2,
            Self::ExecutionError | Self::Skipped => 3,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::AssertionFailed => "assertion_failed",
            Self::Invalid => "invalid",
            Self::ExecutionError => "execution_error",
            Self::Skipped => "skipped",
        }
    }
}

/// Why a run rejected its input before making any request.
///
/// Each category has a fixed reason and hint. Neither echoes the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// The contract file could not be opened or read, or its path names a
    /// network, device or verbatim location.
    Unreadable,
    /// The bytes are oversized or are not a valid v1 contract.
    Contract,
    /// `--base-url` is not a literal loopback origin.
    Origin,
}

impl Rejection {
    const ALL: [Self; 3] = [Self::Unreadable, Self::Contract, Self::Origin];

    /// The fixed `reason` recorded in the result.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "contract file unreadable",
            Self::Contract => "invalid contract",
            Self::Origin => "forbidden origin",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Unreadable => "check that the contract path names a readable local file",
            Self::Contract => "run `plumb-api validate <file>` to list the issues",
            Self::Origin => {
                "--base-url accepts only http://127.0.0.1:<port> or http://[::1]:<port>"
            }
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub operator: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
    pub outcome: &'static str,
    pub reason: Option<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct StepResult {
    pub id: String,
    pub status: Status,
    pub duration_ms: u128,
    pub assertions: Vec<Check>,
    pub reason: Option<&'static str>,
}

impl StepResult {
    pub(crate) fn skipped(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            status: Status::Skipped,
            duration_ms: 0,
            assertions: vec![],
            reason: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: u8,
    pub run_id: String,
    pub contract_id: Option<String>,
    pub contract_sha256: Option<String>,
    pub started_at: String,
    pub runner_version: &'static str,
    pub environment: &'static str,
    pub duration_ms: u128,
    pub status: Status,
    pub reason: Option<&'static str>,
    pub steps: Vec<StepResult>,
}

impl Report {
    /// Preserve the evidence contract even when the CLI cannot start its runtime.
    pub fn runtime_unavailable() -> Self {
        Self {
            status: Status::ExecutionError,
            reason: Some("runtime unavailable"),
            ..Self::invalid(None, Rejection::Contract)
        }
    }

    pub(crate) fn invalid(input: Option<&[u8]>, rejection: Rejection) -> Self {
        Self {
            schema_version: 1,
            run_id: Uuid::new_v4().to_string(),
            started_at: OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .expect("system time in RFC 3339 range"),
            contract_id: None,
            contract_sha256: input.map(|bytes| {
                use std::fmt::Write;
                let mut hex = String::with_capacity(64);
                for byte in Sha256::digest(bytes) {
                    write!(hex, "{byte:02x}").expect("writing to String");
                }
                hex
            }),
            runner_version: crate::RUNNER_VERSION,
            environment: "local-demo",
            duration_ms: 0,
            status: Status::Invalid,
            reason: Some(rejection.reason()),
            steps: vec![],
        }
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for step in &self.steps {
            writeln!(f, "{}: {}", step.id, step.status.label())?;
            for check in &step.assertions {
                if let Some(reason) = check.reason {
                    write!(f, "  {}", check.operator)?;
                    if let Some(pointer) = &check.pointer {
                        write!(f, " {pointer:?}")?;
                    }
                    writeln!(f, ": {reason}")?;
                }
            }
        }
        write!(f, "run: {}", self.status.label())?;
        if let Some(reason) = self.reason {
            write!(f, " ({reason})")?;
        }
        writeln!(f, " in {} ms", self.duration_ms)?;
        if self.status == Status::Invalid {
            let rejection = Rejection::ALL
                .into_iter()
                .find(|r| self.reason == Some(r.reason()));
            if let Some(rejection) = rejection {
                writeln!(f, "  hint: {}", rejection.hint())?;
            }
        }
        Ok(())
    }
}
