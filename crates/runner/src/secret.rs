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

use briven_contract::v2::{Auth, GITHUB_TOKEN_MIN_BODY};

use crate::result::Rejection;

/// Longest accepted secret in bytes.
pub const MAX_SECRET_BYTES: usize = 512;

/// Parts of a credential, split at `_`, `-` and `.`, that mark it as live.
const LIVE_PARTS: &[&str] = &["live", "prod", "production"];

/// A host whose credentials have a known shape.
struct KnownHost {
    host: &'static str,
    /// What a credential for this host starts with.
    prefixes: &'static [&'static str],
    /// Whether those credentials are test-mode keys. GitHub's API has no test
    /// mode: its tokens are bound to its host all the same, and the refusals
    /// are worded for a token and not for a test-mode key.
    test_mode: bool,
}

impl KnownHost {
    /// Whether `value` has the shape of this host's credentials: it starts
    /// with one of the prefixes.
    fn shapes(&self, value: &str) -> bool {
        self.prefixes.iter().any(|prefix| value.starts_with(prefix))
    }

    /// Whether `value` may be sent to this host only.
    ///
    /// That is a value in this host's shape. For a host whose credentials are
    /// not test-mode keys it is also a longer value that holds one, because
    /// such a credential gives real access wherever it arrives. A prefix
    /// inside the value counts in two cases. It follows a character other
    /// than a letter or a digit, as in
    /// `https://x-access-token:ghs_...@github.com/...`. Or at least
    /// [`GITHUB_TOKEN_MIN_BODY`] letters or digits follow it, wherever it
    /// stands: that is how the contract reader recognizes a token in contract
    /// text, and it finds one behind a percent-encoded mark such as `%3A`,
    /// which ends in a hexadecimal digit.
    ///
    /// A credential that is itself encoded is not recognized. Neither is a
    /// prefix that follows a letter or a digit and has fewer letters or
    /// digits behind it than that, which no token of GitHub's is known to
    /// have. GitHub is the only such host, hence the name of the number.
    fn claims(&self, value: &str) -> bool {
        let bytes = value.as_bytes();
        let holds = |prefix: &&str| {
            value.match_indices(*prefix).any(|(at, found)| {
                let before = at.checked_sub(1).and_then(|at| bytes.get(at));
                let after_mark = before.is_some_and(|byte| !byte.is_ascii_alphanumeric());
                let body = bytes.get(at + found.len()..).unwrap_or_default();
                let letters = body.iter().take_while(|byte| byte.is_ascii_alphanumeric());
                after_mark || letters.count() >= GITHUB_TOKEN_MIN_BODY
            })
        };
        self.shapes(value) || (!self.test_mode && self.prefixes.iter().any(holds))
    }
}

/// Hosts whose credentials have a known shape. A contract that declares one
/// of them only ever sends a credential of that shape, and a credential of
/// that shape is only ever sent by such a contract. No prefix of one host
/// starts with a prefix of another, so a value has at most one shape.
const KNOWN_HOSTS: &[KnownHost] = &[
    KnownHost {
        host: "api.stripe.com",
        prefixes: &["sk_test_", "rk_test_"],
        test_mode: true,
    },
    // Fine-grained and classic personal access tokens, OAuth and GitHub App
    // user tokens, installation tokens and refresh tokens.
    KnownHost {
        host: "api.github.com",
        prefixes: &["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        test_mode: false,
    },
];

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
/// rules for the credential's shape even when the run is pointed at a
/// loopback mock, so a mock run accepts exactly what a real run would.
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
    // The contract's host and a credential's host bind each other. First: a
    // contract for a host with a known shape sends only a value of that shape.
    let required = host.and_then(|host| KNOWN_HOSTS.iter().find(|known| known.host == host));
    if let Some(required) = required.filter(|required| !required.shapes(&value)) {
        return Err(if required.test_mode {
            Rejection::NotTestCredential
        } else {
            Rejection::NotHostToken
        });
    }
    // Second: a value that belongs to a known host is sent by no contract
    // but that host's.
    let contract_host = required.map(|required| required.host);
    let belongs_elsewhere = KNOWN_HOSTS
        .iter()
        .find(|known| Some(known.host) != contract_host && known.claims(&value));
    match belongs_elsewhere {
        Some(known) if known.test_mode => Err(Rejection::CredentialHostMismatch),
        Some(_) => Err(Rejection::TokenHostMismatch),
        None => Ok(Secret(value)),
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
            "glpat-abcdefghijklmnop",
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

    /// Made-up GitHub tokens, one of every recognized kind. They are built
    /// from pieces so that this file holds no text shaped like a real token.
    fn github_tokens() -> Vec<String> {
        let rest = "PLANTEDtokenVALUE0123456789abcdefghij";
        ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
            .iter()
            .map(|prefix| format!("{prefix}{rest}"))
            .collect()
    }

    #[test]
    fn a_github_contract_accepts_only_github_tokens() {
        for value in github_tokens() {
            let secret = resolved(Some(&value), Some("api.github.com")).expect("GitHub token");
            assert_eq!(secret.expose(), value);
            let debug = format!("{secret:?}");
            assert!(!debug.contains("PLANTED"), "{debug}");
        }
        // Only the prefix is checked, as for Stripe.
        assert!(resolved(Some("ghp_"), Some("api.github.com")).is_ok());
        // The prefix is a prefix, in this letter case, and of these kinds only.
        let not_github = [
            PLANTED,
            "rk_test_abc",
            "glpat-abcdefghijklmnop",
            "token",
            "gh_abc",
            "ghx_abc",
            "ghpabc",
            "GHP_abc",
            "Github_pat_abc",
            "github_abc",
            "pat_abc",
            "xghp_abc",
            "key=ghp_abc",
            "v1.0123456789abcdef",
        ];
        for value in not_github {
            let rejection = resolved(Some(value), Some("api.github.com")).err();
            assert_eq!(rejection, Some(Rejection::NotHostToken), "{value}");
        }
    }

    #[test]
    fn a_github_token_is_sent_only_by_a_github_contract() {
        let elsewhere = [
            None,
            Some("api.example.com"),
            Some("github.com"),
            Some("uploads.github.com"),
            Some("raw.githubusercontent.com"),
            Some("api.github.com.evil.example"),
            Some("xapi.github.com"),
        ];
        let mut tokens = github_tokens();
        tokens.push("ghp_".to_owned());
        for value in &tokens {
            for host in elsewhere {
                let rejection = resolved(Some(value), host).err();
                let expected = Some(Rejection::TokenHostMismatch);
                assert_eq!(rejection, expected, "{value} for {host:?}");
            }
            // A host with a shape of its own says that the value is not one
            // of its keys. Either way nothing is sent.
            let rejection = resolved(Some(value), Some("api.stripe.com")).err();
            assert_eq!(rejection, Some(Rejection::NotTestCredential), "{value}");
        }
        // A live marker is the first thing reported, for every host.
        for host in [None, Some("api.github.com"), Some("api.example.com")] {
            let rejection = resolved(Some("ghp_abc_live"), host).err();
            assert_eq!(rejection, Some(Rejection::LiveCredential), "{host:?}");
        }
    }

    #[test]
    fn a_github_token_inside_a_longer_value_is_not_sent_elsewhere_either() {
        // A GitHub token gives real access, so it is also recognized after a
        // character that is not a letter or a digit.
        let holding = [
            "https://x-access-token:ghs_abc@github.com/owner/repository.git",
            "https://ghp_abc@github.com/owner/repository",
            "{\"github-oauth\":{\"github.com\":\"gho_abc\"}}",
            "user:github_pat_abc",
            "key=ghp_abc",
            "token=ghu_abc&other=1",
            "a_ghr_b",
            "a-ghs_b",
            "a.ghp_b",
            "_ghp_",
            "first,ghp_abc",
            // One that follows a letter does not hide one that follows a mark.
            "xghp_abc:ghp_abc",
        ];
        for value in holding {
            for host in [None, Some("api.example.com"), Some("github.com")] {
                let rejection = resolved(Some(value), host).err();
                let expected = Some(Rejection::TokenHostMismatch);
                assert_eq!(rejection, expected, "{value} for {host:?}");
            }
            // GitHub's own contract takes a token, not a value that holds one.
            let rejection = resolved(Some(value), Some("api.github.com")).err();
            assert_eq!(rejection, Some(Rejection::NotHostToken), "{value}");
            let rejection = resolved(Some(value), Some("api.stripe.com")).err();
            assert_eq!(rejection, Some(Rejection::NotTestCredential), "{value}");
        }
        // Behind a Stripe test key it reaches Stripe's host no more than any other.
        for value in ["sk_test_abc:ghp_abc", "rk_test_abc_ghs_abc"] {
            let rejection = resolved(Some(value), Some("api.stripe.com")).err();
            assert_eq!(rejection, Some(Rejection::TokenHostMismatch), "{value}");
        }
        // After a letter or a digit, in another letter case, or without the
        // underscore, the same short text is not a token.
        let not_holding = [
            "xghp_abc",
            "0ghs_abc",
            "key=GHP_abc",
            "key=ghx_abc",
            "key=ghpabc",
            "mygithub_pat_abc",
            "a:github-pat-abc",
            "glpat-abcdefghijklmnop",
        ];
        for value in not_holding {
            for host in [None, Some("api.example.com")] {
                assert!(resolved(Some(value), host).is_ok(), "{value} for {host:?}");
            }
        }
    }

    #[test]
    fn a_github_token_is_recognized_after_every_mark_and_no_letter_or_digit() {
        let prefixes = ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
        let (mut marks, mut others) = (0, 0);
        for byte in 0x21_u8..=0x7e {
            for prefix in prefixes {
                // Three characters behind the prefix: far too few for the
                // rule about a token-sized body, so only the mark decides.
                let value = format!("x{}{prefix}abc", char::from(byte));
                for host in [None, Some("api.example.com")] {
                    let outcome = resolved(Some(&value), host);
                    if byte.is_ascii_alphanumeric() {
                        assert!(outcome.is_ok(), "{value} for {host:?}");
                    } else {
                        let expected = Some(Rejection::TokenHostMismatch);
                        assert_eq!(outcome.err(), expected, "{value} for {host:?}");
                    }
                }
            }
            if byte.is_ascii_alphanumeric() {
                others += 1;
            } else {
                marks += 1;
            }
        }
        assert_eq!((marks, others), (32, 62));
    }

    #[test]
    fn a_token_sized_github_token_is_recognized_wherever_it_stands() {
        let elsewhere = [None, Some("api.example.com"), Some("github.com")];
        // Each made-up token has 37 letters and digits behind its prefix.
        for token in github_tokens() {
            let holding = [
                format!("x{token}"),
                format!("0{token}"),
                format!("Z{token}"),
                // A percent-encoded mark ends in a hexadecimal digit.
                format!("https%3A%2F%2Fx-access-token%3A{token}%40github.com"),
                format!("access_token%3D{token}"),
                format!("first{token}second{token}"),
            ];
            for value in &holding {
                for host in elsewhere {
                    let rejection = resolved(Some(value), host).err();
                    let expected = Some(Rejection::TokenHostMismatch);
                    assert_eq!(rejection, expected, "{value} for {host:?}");
                }
                let rejection = resolved(Some(value), Some("api.github.com")).err();
                assert_eq!(rejection, Some(Rejection::NotHostToken), "{value}");
                let rejection = resolved(Some(value), Some("api.stripe.com")).err();
                assert_eq!(rejection, Some(Rejection::NotTestCredential), "{value}");
            }
        }
        // The number is the contract reader's: 20 letters or digits in a row
        // right behind the prefix, and not one fewer.
        assert_eq!(GITHUB_TOKEN_MIN_BODY, 20);
        let body = "0123456789abcdefghijABCDEFGHIJ";
        for prefix in ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
            let enough = format!("x{prefix}{}", &body[..20]);
            let more = format!("x{prefix}{body}");
            let then_a_mark = format!("x{prefix}{}-rest", &body[..20]);
            for value in [&enough, &more, &then_a_mark] {
                for host in elsewhere {
                    let rejection = resolved(Some(value), host).err();
                    let expected = Some(Rejection::TokenHostMismatch);
                    assert_eq!(rejection, expected, "{value} for {host:?}");
                }
            }
            let one_fewer = format!("x{prefix}{}", &body[..19]);
            // A mark ends the run: 19 and 19 are not 20.
            let broken = format!("x{prefix}{}-{}", &body[..19], &body[..19]);
            let underscore = format!("x{prefix}{}_{}", &body[..19], &body[..19]);
            // Another letter case of the prefix is not the prefix.
            let upper = format!("x{}{body}", prefix.to_ascii_uppercase());
            for value in [&one_fewer, &broken, &underscore, &upper] {
                for host in [None, Some("api.example.com")] {
                    assert!(resolved(Some(value), host).is_ok(), "{value} for {host:?}");
                }
            }
        }
        // A Stripe test key is still matched at its start only.
        let stripe_inside = format!("x{}{body}", concat!("sk_", "test_"));
        assert!(resolved(Some(&stripe_inside), Some("api.example.com")).is_ok());
    }

    #[test]
    fn a_stripe_key_is_still_matched_at_the_start_of_a_value_only() {
        // A Stripe test key is matched at the start only, as before: it is a
        // test-mode key.
        assert!(resolved(Some("key=sk_test_abc"), Some("api.example.com")).is_ok());
        let value = "ghp_abc:sk_test_abc";
        assert!(resolved(Some(value), Some("api.github.com")).is_ok());
    }

    #[test]
    fn every_known_host_has_prefixes_that_no_other_host_shares() {
        for (index, known) in KNOWN_HOSTS.iter().enumerate() {
            assert!(!known.prefixes.is_empty(), "{}", known.host);
            for prefix in known.prefixes {
                assert!(!prefix.is_empty() && !looks_live(prefix), "{prefix}");
                for other in &KNOWN_HOSTS[index + 1..] {
                    assert_ne!(other.host, known.host);
                    for theirs in other.prefixes {
                        let overlap = prefix.starts_with(theirs) || theirs.starts_with(prefix);
                        assert!(!overlap, "{prefix} and {theirs}");
                    }
                }
            }
        }
    }
}
