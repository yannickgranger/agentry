//! `RedactedPassword`: the hand-written `Debug` redacts the secret, and `expose`
//! returns the underlying token. See specs/concepts/provisioning.md ## RedactedPassword.

use provisioning::RedactedPassword;

#[test]
fn debug_redacts_the_secret() {
    let pw = RedactedPassword::new("hunter2-super-secret".to_string());
    let rendered = format!("{pw:?}");
    assert!(
        !rendered.contains("hunter2"),
        "Debug leaked the secret: {rendered}"
    );
    assert_eq!(rendered, "RedactedPassword(***)");
}

#[test]
fn expose_returns_the_token() {
    let pw = RedactedPassword::new("the-token".to_string());
    assert_eq!(pw.expose(), "the-token");
}
