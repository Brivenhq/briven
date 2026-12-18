//! Contract formats v1 and v2 for Briven.
//!
//! This crate implements the contract semantics from `docs/SPEC.md`:
//!
//! - [`validation`]: bounded, strict parsing of contract JSON into typed,
//!   validated [`Contract`] values with sanitized [`ValidationError`]s.
//!   [`parse_contract`] accepts format v1 only; [`parse_versioned`] accepts
//!   v1 and v2.
//! - [`v2`]: the format v2 grammar: headers, query parameters, form bodies,
//!   an environment-backed credential, captured values in requests, cursor
//!   pagination and the `remote` target.
//! - [`pointer`]: RFC 6901 JSON Pointer syntax and resolution.
//! - [`assertions`]: pure evaluation of the assertion operators.
//!
//! The crate performs no I/O, network access or code execution. Transport and
//! workflow execution belong to the `briven-runner` crate (implemented in M2).
//!
//! # JSON and numeric equality
//!
//! JSON values compare with `serde_json::Value` equality: structural and
//! type-sensitive, with no string/number coercion. Objects compare without
//! regard to key order; arrays compare element by element in order.
//!
//! Numbers keep the representation serde_json parses. A number written without
//! a fraction or exponent is an integer; any number with a fraction or exponent
//! is a 64-bit float. Integers equal only integers and floats equal only floats:
//! `1` does not equal `1.0`, `1.0` equals `1.00`, and `1e2` equals `100.0` but
//! not `100`. Integers outside the 64-bit range are parsed as floats and may
//! lose precision.
//!
//! One exception: serde_json parses `-0` (no fraction or exponent) as the float
//! negative zero, not as an integer. Floats compare by IEEE value, so `-0`
//! equals `0.0` and `-0.0`, but does not equal the integer `0`.
//!
//! Monetary values in v1 are integers in minor units; decimal rounding is not
//! part of v0.1.

pub mod assertions;
pub mod pointer;
pub mod v2;
pub mod validation;

pub use pointer::JsonPointer;
pub use validation::{
    parse_contract, parse_versioned, Contract, Issue, IssueKind, ValidationError,
};

/// The contract format version defined by SPEC v0.1, and the only one
/// [`parse_contract`] accepts.
pub const FORMAT_VERSION: u32 = 1;

/// Contract format v2, accepted by [`parse_versioned`].
pub const FORMAT_VERSION_2: u32 = 2;

/// The only target name accepted by v1 contracts: a loopback demo service.
pub const LOCAL_DEMO_TARGET: &str = "local-demo";

/// The v2 target name for one HTTPS host declared in `allow_hosts`.
pub const REMOTE_TARGET: &str = "remote";

/// Human-readable label for the supported contract format, e.g. `contract format v1`.
pub fn format_label() -> String {
    format!("contract format v{FORMAT_VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_version_matches_spec() {
        assert_eq!(FORMAT_VERSION, 1);
    }

    #[test]
    fn local_demo_target_is_exact_literal() {
        assert_eq!(LOCAL_DEMO_TARGET, "local-demo");
    }

    #[test]
    fn format_label_names_supported_version() {
        assert_eq!(format_label(), "contract format v1");
    }

    #[test]
    fn format_label_does_not_name_other_versions() {
        let label = format_label();
        assert!(!label.contains("v0"));
        assert!(!label.contains("v2"));
    }
}
