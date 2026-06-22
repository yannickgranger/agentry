//! The `RedactedPassword` redaction invariant: the value is reachable only
//! through `expose`, and never leaks through `Debug`.

use secret::RedactedPassword;

#[test]
fn expose_returns_the_wrapped_token() {
    let s = RedactedPassword::new("hunter2".to_string());
    assert_eq!(s.expose(), "hunter2");
}

#[test]
fn debug_redacts_the_value() {
    let s = RedactedPassword::new("hunter2".to_string());
    let shown = format!("{s:?}");
    assert_eq!(shown, "RedactedPassword(***)");
    assert!(
        !shown.contains("hunter2"),
        "the secret leaked through Debug: {shown}",
    );
}
