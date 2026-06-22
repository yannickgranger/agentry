//! The `SecretStore` port: object-safe (used as `&dyn SecretStore`), and a
//! consumer can match the `SecretResolveError` it reports.

use secret::{RedactedSecret, SecretResolveError, SecretStore};

/// A fake store that resolves successfully — proves the port is usable behind
/// `&dyn` and yields a redacted carrier.
struct OkStore;

impl SecretStore for OkStore {
    fn resolve(&self) -> Result<RedactedSecret, SecretResolveError> {
        Ok(RedactedSecret::new("tok".to_string()))
    }
}

/// A fake store that fails — proves a consumer can match the typed failure.
struct MissingStore {
    location: String,
}

impl SecretStore for MissingStore {
    fn resolve(&self) -> Result<RedactedSecret, SecretResolveError> {
        Err(SecretResolveError::NotFound {
            location: self.location.clone(),
        })
    }
}

#[test]
fn port_is_object_safe_and_resolves_behind_dyn() {
    let store: &dyn SecretStore = &OkStore;
    let resolved = store.resolve().expect("OkStore resolves");
    assert_eq!(resolved.expose(), "tok");
}

#[test]
fn consumer_can_match_the_typed_failure() {
    let store: &dyn SecretStore = &MissingStore {
        location: "redis/password".to_string(),
    };
    match store.resolve().expect_err("MissingStore fails") {
        SecretResolveError::NotFound { location } => {
            assert_eq!(location, "redis/password");
        }
        other => panic!("expected NotFound, got {other:?}"),
    }
}
