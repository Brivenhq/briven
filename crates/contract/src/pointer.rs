//! RFC 6901 JSON Pointer parsing and resolution.
//!
//! Pointers are validated when a contract is parsed, so evaluation never sees a
//! malformed pointer. Resolution is pure and distinguishes a missing value
//! (`None`) from a present JSON `null` (`Some(&Value::Null)`).

use std::fmt;

use serde_json::Value;

/// Maximum accepted pointer length in bytes.
pub const MAX_POINTER_BYTES: usize = 1024;

/// A syntactically valid RFC 6901 JSON Pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonPointer {
    raw: String,
    parts: Vec<String>,
}

/// Why a pointer string was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerError {
    /// A nonempty pointer must start with `/`.
    MissingLeadingSlash,
    /// `~` must be followed by `0` or `1`.
    InvalidEscape,
    /// The pointer is longer than [`MAX_POINTER_BYTES`].
    TooLong,
}

impl fmt::Display for PointerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::MissingLeadingSlash => "a nonempty JSON pointer must start with `/`",
            Self::InvalidEscape => "`~` in a JSON pointer must be followed by `0` or `1`",
            Self::TooLong => "JSON pointer is longer than 1024 bytes",
        };
        f.write_str(message)
    }
}

impl std::error::Error for PointerError {}

impl JsonPointer {
    /// Parses a pointer. The empty string refers to the whole document.
    pub fn parse(raw: &str) -> Result<Self, PointerError> {
        if raw.len() > MAX_POINTER_BYTES {
            return Err(PointerError::TooLong);
        }
        if raw.is_empty() {
            return Ok(Self {
                raw: String::new(),
                parts: Vec::new(),
            });
        }
        let Some(rest) = raw.strip_prefix('/') else {
            return Err(PointerError::MissingLeadingSlash);
        };
        let mut parts = Vec::new();
        for part in rest.split('/') {
            parts.push(unescape(part)?);
        }
        Ok(Self {
            raw: raw.to_owned(),
            parts,
        })
    }

    /// The pointer exactly as written in the contract.
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// The unescaped reference segments, in order.
    pub fn parts(&self) -> &[String] {
        &self.parts
    }

    /// Resolves the pointer against `document`. `None` means the value is
    /// missing; a JSON `null` resolves to `Some(&Value::Null)`.
    pub fn resolve<'a>(&self, document: &'a Value) -> Option<&'a Value> {
        let mut current = document;
        for part in &self.parts {
            current = match current {
                Value::Object(map) => map.get(part.as_str())?,
                Value::Array(items) => items.get(array_index(part)?)?,
                _ => return None,
            };
        }
        Some(current)
    }

    /// Mutable form of [`JsonPointer::resolve`], with the same rules. Format
    /// v2 uses it to place a captured value into a JSON request body.
    pub fn resolve_mut<'a>(&self, document: &'a mut Value) -> Option<&'a mut Value> {
        let mut current = document;
        for part in &self.parts {
            current = match current {
                Value::Object(map) => map.get_mut(part.as_str())?,
                Value::Array(items) => items.get_mut(array_index(part)?)?,
                _ => return None,
            };
        }
        Some(current)
    }
}

fn unescape(part: &str) -> Result<String, PointerError> {
    let mut out = String::with_capacity(part.len());
    let mut chars = part.chars();
    while let Some(c) = chars.next() {
        if c == '~' {
            match chars.next() {
                Some('0') => out.push('~'),
                Some('1') => out.push('/'),
                _ => return Err(PointerError::InvalidEscape),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// Array indexes are ASCII digits without leading zeros; `-` and signs never
/// resolve.
fn array_index(part: &str) -> Option<usize> {
    let bytes = part.as_bytes();
    let digits = !bytes.is_empty() && bytes.iter().all(u8::is_ascii_digit);
    let canonical = digits && (bytes[0] != b'0' || bytes.len() == 1);
    if !canonical {
        return None;
    }
    part.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    fn pointer(raw: &str) -> JsonPointer {
        JsonPointer::parse(raw).expect("valid pointer")
    }

    #[test]
    fn empty_pointer_refers_to_whole_document() {
        let document = json!({"a": 1});
        let root = pointer("");
        assert!(root.parts().is_empty());
        assert_eq!(root.resolve(&document), Some(&document));
    }

    #[test]
    fn escapes_are_decoded() {
        assert_eq!(pointer("/a~1b").parts(), ["a/b"]);
        assert_eq!(pointer("/m~0n").parts(), ["m~n"]);
        assert_eq!(pointer("/~01").parts(), ["~1"]);
        assert_eq!(pointer("/~10").parts(), ["/0"]);
        assert_eq!(pointer("/").parts(), [""]);
        assert_eq!(pointer("/a~1b").as_str(), "/a~1b");
    }

    #[test]
    fn malformed_pointers_are_rejected() {
        let missing = PointerError::MissingLeadingSlash;
        assert_eq!(JsonPointer::parse("amount"), Err(missing));
        assert_eq!(JsonPointer::parse("#/a"), Err(missing));
        assert_eq!(JsonPointer::parse("/a~2"), Err(PointerError::InvalidEscape));
        assert_eq!(JsonPointer::parse("/a~"), Err(PointerError::InvalidEscape));
        assert_eq!(JsonPointer::parse("/~a"), Err(PointerError::InvalidEscape));
        let long = format!("/{}", "a".repeat(MAX_POINTER_BYTES));
        assert_eq!(JsonPointer::parse(&long), Err(PointerError::TooLong));
    }

    #[test]
    fn resolves_escaped_keys() {
        let document = json!({"a/b": {"m~n": 5}, "": 7});
        assert_eq!(pointer("/a~1b/m~0n").resolve(&document), Some(&json!(5)));
        assert_eq!(pointer("/").resolve(&document), Some(&json!(7)));
    }

    #[test]
    fn distinguishes_missing_from_null() {
        let document = json!({"present": null});
        assert_eq!(pointer("/present").resolve(&document), Some(&Value::Null));
        assert_eq!(pointer("/absent").resolve(&document), None);
        assert_eq!(pointer("/present/deeper").resolve(&document), None);
    }

    #[test]
    fn array_indexes_must_be_canonical() {
        let document = json!({"items": [10, 20]});
        assert_eq!(pointer("/items/0").resolve(&document), Some(&json!(10)));
        assert_eq!(pointer("/items/1").resolve(&document), Some(&json!(20)));
        assert_eq!(pointer("/items/2").resolve(&document), None);
        assert_eq!(pointer("/items/01").resolve(&document), None);
        assert_eq!(pointer("/items/-").resolve(&document), None);
        assert_eq!(pointer("/items/+1").resolve(&document), None);
        assert_eq!(pointer("/items/").resolve(&document), None);
    }

    #[test]
    fn scalars_have_no_children() {
        let document = json!({"n": 1});
        assert_eq!(pointer("/n/0").resolve(&document), None);
    }
}
