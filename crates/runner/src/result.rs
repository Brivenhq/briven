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
    /// The bytes are oversized or are not a valid v1 or v2 contract.
    Contract,
    /// `--base-url` is not a literal loopback origin.
    Origin,
    /// An `--allow-host` value is not a plain lowercase DNS name.
    AllowHost,
    /// The contract targets a remote host that no `--allow-host` confirmed,
    /// and no `--base-url` pointed the run at a loopback mock.
    HostNotConfirmed,
    /// `--allow-host` was given, but the contract's target is `local-demo`.
    HostNotDeclared,
    /// `--base-url` and `--allow-host` were given together.
    Destination,
    /// The contract sends a secret to a loopback origin, and no `--base-url`
    /// named that origin.
    OriginNotConfirmed,
    /// The transport cannot make verified HTTPS requests.
    RemoteUnavailable,
    /// An `--allow-env` value is not an environment variable name.
    AllowEnv,
    /// The contract's `auth` names an environment variable that no
    /// `--allow-env` confirmed.
    SecretNotConfirmed,
    /// The environment variable named by `auth` is unset or empty.
    SecretMissing,
    /// The credential is not 1 to 512 visible ASCII characters.
    SecretUnusable,
    /// The credential is marked as a live or production credential.
    LiveCredential,
    /// The contract's host has a known test-key shape and the credential does
    /// not have it.
    NotTestCredential,
    /// The credential has the test-key shape of a host other than the one the
    /// contract declares.
    CredentialHostMismatch,
}

impl Rejection {
    /// Every rejection, for looking a hint up by its reason.
    pub const ALL: [Self; 16] = [
        Self::Unreadable,
        Self::Contract,
        Self::Origin,
        Self::AllowHost,
        Self::HostNotConfirmed,
        Self::HostNotDeclared,
        Self::Destination,
        Self::OriginNotConfirmed,
        Self::RemoteUnavailable,
        Self::AllowEnv,
        Self::SecretNotConfirmed,
        Self::SecretMissing,
        Self::SecretUnusable,
        Self::LiveCredential,
        Self::NotTestCredential,
        Self::CredentialHostMismatch,
    ];

    /// The fixed `reason` recorded in the result.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "contract file unreadable",
            Self::Contract => "invalid contract",
            Self::Origin => "forbidden origin",
            Self::AllowHost => "invalid allowed host",
            Self::HostNotConfirmed => "remote host not confirmed",
            Self::HostNotDeclared => "contract declares no remote host",
            Self::Destination => "conflicting destination options",
            Self::OriginNotConfirmed => "loopback origin not confirmed",
            Self::RemoteUnavailable => "remote transport unavailable",
            Self::AllowEnv => "invalid allowed environment variable",
            Self::SecretNotConfirmed => "secret environment variable not confirmed",
            Self::SecretMissing => "secret environment variable not set",
            Self::SecretUnusable => "secret value unusable",
            Self::LiveCredential => "live credential refused",
            Self::NotTestCredential => "credential is not a test-mode key for this host",
            Self::CredentialHostMismatch => "credential is a test-mode key for another host",
        }
    }

    /// The fixed hint printed under an invalid run in text output.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Unreadable => "check that the contract path names a readable local file",
            Self::Contract => "run `briven validate <file>` to list the issues",
            Self::Origin => {
                "--base-url accepts only http://127.0.0.1:<port> or http://[::1]:<port>"
            }
            Self::AllowHost => {
                "--allow-host takes a lowercase DNS name such as api.example.com, with no \
                 scheme, port or path"
            }
            Self::HostNotConfirmed => {
                "the contract targets a remote host; pass --allow-host with the host listed \
                 in its allow_hosts, or --base-url with a loopback origin to use a local mock"
            }
            Self::HostNotDeclared => {
                "--allow-host applies only to a contract whose target is `remote`"
            }
            Self::Destination => {
                "pass --allow-host to reach the remote host or --base-url to use a local \
                 mock, not both"
            }
            Self::OriginNotConfirmed => {
                "the contract sends a bearer token; pass --base-url with the loopback origin \
                 that should receive it"
            }
            Self::RemoteUnavailable => {
                "this build cannot make HTTPS requests; rebuild with `--features https`, or \
                 pass --base-url with a loopback origin to use a local mock"
            }
            Self::AllowEnv => {
                "--allow-env takes an environment variable name: an uppercase letter, then \
                 up to 63 uppercase letters, digits or underscores"
            }
            Self::SecretNotConfirmed => {
                "the contract reads a bearer token from an environment variable; \
                 `briven validate <file>` shows its name, and --allow-env <NAME> confirms it"
            }
            Self::SecretMissing => {
                "set the environment variable named by auth.token.env in the contract"
            }
            Self::SecretUnusable => {
                "the credential must be 1 to 512 visible ASCII characters with no spaces"
            }
            Self::LiveCredential => {
                "the credential is marked live or production; Briven sends test-mode \
                 credentials only, such as a Stripe key that starts with sk_test_"
            }
            Self::NotTestCredential => {
                "a contract for api.stripe.com needs a Stripe test-mode secret key, which \
                 starts with sk_test_ or rk_test_"
            }
            Self::CredentialHostMismatch => {
                "a key that starts with sk_test_ or rk_test_ is sent only by a contract whose \
                 allow_hosts names api.stripe.com"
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
    /// Responses a paginated step received. Absent for every other step, so
    /// results of v1 contracts are unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
    pub assertions: Vec<Check>,
    pub reason: Option<&'static str>,
}

impl StepResult {
    pub(crate) fn skipped(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            status: Status::Skipped,
            duration_ms: 0,
            pages: None,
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
    /// `local-demo` for a loopback run, `remote` for a run against `host`.
    pub environment: &'static str,
    /// The confirmed remote host. Absent for loopback runs, so results of v1
    /// contracts are unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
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
            host: None,
            duration_ms: 0,
            status: Status::Invalid,
            reason: Some(rejection.reason()),
            steps: vec![],
        }
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(host) = &self.host {
            writeln!(f, "remote host: {host}")?;
        }
        for step in &self.steps {
            write!(f, "{}: {}", step.id, step.status.label())?;
            match step.pages {
                Some(1) => writeln!(f, " (1 page)")?,
                Some(pages) => writeln!(f, " ({pages} pages)")?,
                None => writeln!(f)?,
            }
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
