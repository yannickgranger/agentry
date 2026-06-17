//! The `SecretSource` port: object-safe (used as `&dyn SecretSource`) and a
//! consumer can match the `SecretError` it reports. See
//! specs/concepts/provisioning.md ## SecretSource.

use provisioning::{RedactedPassword, SecretError, SecretSource};

/// A fake source that yields a fixed token — exercises the port through a trait
/// object without touching any backend.
struct FixedSource(&'static str);

impl SecretSource for FixedSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        Ok(RedactedPassword::new(self.0.to_string()))
    }
}

/// A fake source that always fails resolution.
struct FailingSource;

impl SecretSource for FailingSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        Err(SecretError::Empty)
    }
}

#[test]
fn resolves_through_a_trait_object() {
    let src: &dyn SecretSource = &FixedSource("apply-time-secret");
    let pw = src.resolve().expect("fixed source resolves");
    assert_eq!(pw.expose(), "apply-time-secret");
}

#[test]
fn surfaces_a_typed_failure() {
    let src: &dyn SecretSource = &FailingSource;
    assert!(matches!(src.resolve(), Err(SecretError::Empty)));
}
