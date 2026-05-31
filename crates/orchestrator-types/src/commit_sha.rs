//! Resolved-commit-identity value object.
//!
//! [`CommitSha`] is the materialization cache key (see
//! `specs/concepts/repo_materialization.md`, operational invariant
//! *"Cache identity is the resolved 40-character commit SHA, never a branch
//! name"*). It is the durable type fence for audit F1: a `CommitSha` only
//! constructs from a validated 40-character lowercase-hex string, so assigning
//! a branch name like `develop` to it fails at compile time rather than
//! freezing the cache at first-populate. Construction is monopolistic via
//! [`CommitSha::from_str`]; the inner string is private, so there is no public
//! tuple constructor.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// Exact byte length of a full git commit SHA-1 hash in hex form.
const SHA_LEN: usize = 40;

/// The resolved-commit-identity value object — see
/// `specs/concepts/repo_materialization.md`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CommitSha(String);

impl CommitSha {
    /// The inner 40-character lowercase-hex commit SHA.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Typed parse error for [`CommitSha::from_str`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitShaParseError {
    /// Input was not exactly 40 bytes long; carries the actual length.
    WrongLength { actual: usize },
    /// A byte was not a lowercase ASCII hex digit (`0`-`9`, `a`-`f`); carries
    /// the zero-based position and the offending character.
    NonLowercaseHexByte { position: usize, byte: char },
}

impl fmt::Display for CommitShaParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongLength { actual } => write!(
                f,
                "commit_sha must be exactly {SHA_LEN} characters, got {actual}"
            ),
            Self::NonLowercaseHexByte { position, byte } => write!(
                f,
                "commit_sha byte at position {position} ({byte:?}) is not a lowercase hex digit (0-9, a-f)"
            ),
        }
    }
}

impl std::error::Error for CommitShaParseError {}

impl FromStr for CommitSha {
    type Err = CommitShaParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != SHA_LEN {
            return Err(CommitShaParseError::WrongLength { actual: s.len() });
        }
        for (position, byte) in s.bytes().enumerate() {
            let is_lowercase_hex = byte.is_ascii_digit() || matches!(byte, b'a'..=b'f');
            if !is_lowercase_hex {
                return Err(CommitShaParseError::NonLowercaseHexByte {
                    position,
                    byte: byte as char,
                });
            }
        }
        Ok(Self(s.to_string()))
    }
}

impl fmt::Display for CommitSha {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for CommitSha {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for CommitSha {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = <String as Deserialize>::deserialize(deserializer)?;
        CommitSha::from_str(&s).map_err(de::Error::custom)
    }
}
