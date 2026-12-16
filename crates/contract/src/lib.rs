//! Contract data types for Invariant.
//!
//! M0 foundation only: this crate defines the identity of the contract format.
//! Strict JSON deserialization, validation, JSON pointers and assertions are
//! planned for M1 and are intentionally absent.

/// The only contract format version defined by SPEC v0.1.
pub const FORMAT_VERSION: u32 = 1;

/// The only target name accepted by v0.1 contracts.
pub const LOCAL_DEMO_TARGET: &str = "local-demo";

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
