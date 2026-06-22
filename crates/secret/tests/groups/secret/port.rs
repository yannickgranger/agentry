//! The `SecretSource` port: object-safe (used as `&dyn SecretSource`), and a
//! consumer can match the `SecretError` it reports.

use secret::{RedactedPassword, SecretError, SecretSource};

/// A fake source that resolves successfully — proves the port is usable behind
/// `&dyn` and yields a redacted carrier.
struct OkSource;

impl SecretSource for OkSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        Ok(RedactedPassword::new("tok".to_string()))
    }
}

/// A fake source that fails — proves a consumer can match the typed failure.
struct MissingSource {
    location: String,
}

impl SecretSource for MissingSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        Err(SecretError::NotFound {
            location: self.location.clone(),
        })
    }
}

#[test]
fn port_is_object_safe_and_resolves_behind_dyn() {
    let source: &dyn SecretSource = &OkSource;
    let resolved = source.resolve().expect("OkSource resolves");
    assert_eq!(resolved.expose(), "tok");
}

#[test]
fn consumer_can_match_the_typed_failure() {
    let source: &dyn SecretSource = &MissingSource {
        location: "redis/password".to_string(),
    };
    match source.resolve().expect_err("MissingSource fails") {
        SecretError::NotFound { location } => {
            assert_eq!(location, "redis/password");
        }
        other => panic!("expected NotFound, got {other:?}"),
    }
}
