use coder_precommit::providers::gemini::{resolve_model, DEFAULT_GEMINI_MODEL};

/// Resolver returns the compile-time default when env is unset.
#[test]
fn resolve_model_returns_default_when_env_unset() {
    assert_eq!(resolve_model(None), DEFAULT_GEMINI_MODEL);
    assert_eq!(DEFAULT_GEMINI_MODEL, "gemini-2.5-flash-lite");
}

/// Resolver returns the env value verbatim when set — the operator
/// override path (`GEMINI_MODEL` passthru'd from the daemon).
#[test]
fn resolve_model_returns_env_value_when_set() {
    assert_eq!(
        resolve_model(Some("gemini-3-flash-preview".into())),
        "gemini-3-flash-preview"
    );
    assert_eq!(
        resolve_model(Some("any-future-model".into())),
        "any-future-model"
    );
}
