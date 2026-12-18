//! The one secret a run may hold: the bearer token named by a contract's `auth`.
//!
//! The value is read from the environment only after the contract, the
//! destination and the transport have been accepted. It is then checked and
//! wrapped in [`Secret`], which has no `Display`, no `Serialize` and a `Debug`
//! that prints a fixed placeholder. The only way to read it is
//! [`Secret::expose`], which a transport calls to build the `Authorization`
//! header. Results, validation issues and error messages are fixed strings and
//! have no field that could hold it.
//!
//! The value stays in this process's memory, including its environment block,
//! for the whole run. Protecting process memory is out of scope.

use std::ffi::OsString;
use std::fmt;

use briven_contract::v2::Auth;

use crate::result::Rejection;

/// Longest accepted secret in bytes.
pub const MAX_SECRET_BYTES: usize = 512;

/// Parts of a credential, split at `_`, `-` and `.`, that mark it as live.
const LIVE_PARTS: &[&str] = &["live", "prod", "production"];

/// Hosts whose test-mode credentials have a known shape. A contract that
/// declares one of them only ever sends a credential of that shape, and a
/// credential of that shape is only ever sent by such a contract.
const TEST_KEY_PREFIXES: &[(&str, &[&str])] = &[("api.stripe.com", &["sk_test_", "rk_test_"])];

/// A credential value. It cannot be printed, formatted or serialized.
pub struct Secret(String);

impl Secret {
    /// The credential itself. Call this only to put it on the wire.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// A fixture credential for this crate's unit tests.
    #[cfg(test)]
    pub(crate) fn fixture(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Reads and checks the credential for `auth`.
///
/// `host` is the remote host the contract declares, if any. It selects the
/// test-key rules even when the run is pointed at a loopback mock, so a mock
/// run accepts exactly what a real run would.
///
/// Every failure is a fixed [`Rejection`]; none carries the value or the
/// variable's name.
pub(crate) fn resolve(
    auth: &Auth,
    host: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Secret, Rejection> {
    let value = env(auth.env()).filter(|value| !value.is_empty());
    let value = value.ok_or(Rejection::SecretMissing)?;
    let value = value.into_string().map_err(|_| Rejection::SecretUnusable)?;
    if value.len() > MAX_SECRET_BYTES || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Rejection::SecretUnusable);
    }
    if looks_live(&value) {
        return Err(Rejection::LiveCredential);
    }
    // The host whose test keys look like this value, and the shape the
    // declared host requires. Each side binds the other.
    let shaped_for = TEST_KEY_PREFIXES
        .iter()
        .find(|(_, prefixes)| prefixes.iter().any(|prefix| value.starts_with(prefix)))
        .map(|(owner, _)| *owner);
    let required = host.filter(|host| TEST_KEY_PREFIXES.iter().any(|(owner, _)| owner == host));
    match (required, shaped_for) {
        (Some(host), shaped_for) if shaped_for != Some(host) => Err(Rejection::NotTestCredential),
        (None, Some(_)) => Err(Rejection::CredentialHostMismatch),
        _ => Ok(Secret(value)),
    }
}

/// Whether a credential is marked as live or production: any of its parts,
/// split at `_`, `-` and `.`, is `live`, `prod` or `production` in any
/// letter case. `sk_live_...`, `rk_live_...`, `pk_live_...`, `rzp_live_...`,
/// `prod-...` and `acme_api_key_live_...` all match; `sk_test_...` does not.
///
/// A value that carries both a test and a live marker is refused: when in
/// doubt, nothing is sent.
///
/// This is a refusal of what can be recognized, not proof that a credential
/// is a test credential: a provider that does not mark live keys this way
/// cannot be detected.
pub fn looks_live(value: &str) -> bool {
    value.split(['_', '-', '.']).any(|part| {
        LIVE_PARTS
            .iter()
            .any(|live| part.eq_ignore_ascii_case(live))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use briven_contract::parse_versioned;

    const PLANTED: &str = concat!("sk_", "test_PLANTEDsecretVALUE0123456789");

    fn auth() -> Auth {
        let contract = br#"{"version": 2, "id": "c", "target": "local-demo",
            "auth": {"scheme": "bearer", "token": {"env": "BRIVEN_FIXTURE_KEY"}},
            "steps": [{"id": "s", "method": "GET", "path": "/",
                       "assertions": [{"op": "status_is", "expected": 200}]}]}"#;
        let contract = parse_versioned(contract).expect("fixture is valid");
        contract.auth().expect("fixture has auth").clone()
    }

    fn resolved(value: Option<&str>, host: Option<&str>) -> Result<Secret, Rejection> {
        let value = value.map(OsString::from);
        resolve(&auth(), host, &|name| {
            assert_eq!(
                name, "BRIVEN_FIXTURE_KEY",
                "only the named variable is read"
            );
            value.clone()
        })
    }

    #[test]
    fn a_test_key_resolves_and_never_formats_its_value() {
        let secret = resolved(Some(PLANTED), Some("api.stripe.com")).expect("test key");
        assert_eq!(secret.expose(), PLANTED);
        let debug = format!("{secret:?} {:#?}", Some(&secret));
        assert!(!debug.contains("PLANTED"), "{debug}");
        assert!(!debug.contains("sk_test"), "{debug}");
    }

    #[test]
    fn unset_and_empty_variables_are_missing() {
        assert_eq!(resolved(None, None).err(), Some(Rejection::SecretMissing));
        assert_eq!(
            resolved(Some(""), None).err(),
            Some(Rejection::SecretMissing)
        );
    }

    #[test]
    fn values_that_cannot_be_a_header_token_are_unusable() {
        let too_long = "t".repeat(MAX_SECRET_BYTES + 1);
        let unusable = [
            "has space",
            " leading",
            "trailing ",
            "line\nbreak",
            "carriage\rreturn",
            "tab\tbed",
            "nul\u{0}byte",
            "caf\u{e9}",
            too_long.as_str(),
        ];
        for value in unusable {
            let rejection = resolved(Some(value), None).err();
            assert_eq!(rejection, Some(Rejection::SecretUnusable), "{value:?}");
        }
        let longest = "t".repeat(MAX_SECRET_BYTES);
        assert!(resolved(Some(&longest), None).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_value_that_is_not_unicode_is_unusable() {
        use std::os::unix::ffi::OsStringExt;
        let value = OsString::from_vec(vec![b's', b'k', 0xff]);
        let rejection = resolve(&auth(), None, &|_| Some(value.clone())).err();
        assert_eq!(rejection, Some(Rejection::SecretUnusable));
    }

    #[cfg(windows)]
    #[test]
    fn a_value_that_is_not_unicode_is_unusable() {
        use std::os::windows::ffi::OsStringExt;
        let value = OsString::from_wide(&[0x0073, 0xd800]);
        let rejection = resolve(&auth(), None, &|_| Some(value.clone())).err();
        assert_eq!(rejection, Some(Rejection::SecretUnusable));
    }

    #[test]
    fn live_credentials_are_refused_for_every_destination() {
        let live = [
            "sk_live_51Habc",
            "SK_LIVE_51Habc",
            "rk_live_51Habc",
            "pk_live_51Habc",
            "rzp_live_abc",
            "pdl_live_apikey_abc",
            "live_abc",
            "prod-abc",
            "acme.production.abc",
            "key_prod_abc",
            // The marker counts wherever it stands, also after a test marker.
            "a_b_live_c",
            "a_b_c_live_d",
            "acme_api_key_live_abc",
            "my-company-api-production-abc",
            "stripe_secret_key_sk_live_abc",
            "sk_test_olive_live",
            "sk_test_x,sk_live_abc",
            "abc_LIVE",
        ];
        for value in live {
            assert!(looks_live(value), "{value}");
            for host in [None, Some("api.stripe.com"), Some("api.example.com")] {
                let rejection = resolved(Some(value), host).err();
                assert_eq!(rejection, Some(Rejection::LiveCredential), "{value}");
            }
        }
    }

    #[test]
    fn test_credentials_are_not_mistaken_for_live_ones() {
        let not_live = [
            PLANTED,
            "rk_test_abc",
            "sandbox_abc",
            "alive_abc",
            "sk_test_olive",
            "a_b_c_lives_d",
            "delivery-token",
            "product_key",
            "reproduction.key",
        ];
        for value in not_live {
            assert!(!looks_live(value), "{value}");
        }
    }

    #[test]
    fn a_stripe_contract_accepts_only_stripe_test_keys() {
        for value in [PLANTED, "rk_test_abc"] {
            assert!(
                resolved(Some(value), Some("api.stripe.com")).is_ok(),
                "{value}"
            );
        }
        // The prefix is a prefix: the same text further in does not count.
        let not_stripe = [
            "ghp_abcdefghijklmnop",
            "pk_test_abc",
            "sk_abc",
            "token",
            "xsk_test_abc",
            "key=sk_test_abc",
            "SK_TEST_abc",
        ];
        for value in not_stripe {
            let rejection = resolved(Some(value), Some("api.stripe.com")).err();
            assert_eq!(rejection, Some(Rejection::NotTestCredential), "{value}");
            assert!(
                resolved(Some(value), Some("api.example.com")).is_ok(),
                "{value}"
            );
            assert!(resolved(Some(value), None).is_ok(), "{value}");
        }
    }

    #[test]
    fn a_stripe_test_key_is_sent_only_by_a_stripe_contract() {
        let elsewhere = [
            None,
            Some("api.example.com"),
            Some("files.stripe.com"),
            Some("connect.stripe.com"),
            Some("api.stripe.com.evil.example"),
            Some("stripe.com"),
        ];
        for value in [PLANTED, "rk_test_abc", "sk_test_"] {
            for host in elsewhere {
                let rejection = resolved(Some(value), host).err();
                let expected = Some(Rejection::CredentialHostMismatch);
                assert_eq!(rejection, expected, "{value} for {host:?}");
            }
        }
        // A live marker is the first thing reported, for every host.
        let rejection = resolved(Some("sk_test_x_live"), Some("api.example.com")).err();
        assert_eq!(rejection, Some(Rejection::LiveCredential));
    }
}
