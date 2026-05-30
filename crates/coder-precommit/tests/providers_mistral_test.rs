use coder_precommit::providers::mistral::{resolve_model, resolve_url, DEFAULT_MISTRAL_MODEL};

/// Resolver returns the compile-time default when env is unset.
#[test]
fn resolve_model_returns_default_when_env_unset() {
    assert_eq!(resolve_model(None), DEFAULT_MISTRAL_MODEL);
    assert_eq!(DEFAULT_MISTRAL_MODEL, "mistral-small-2506");
}

/// Resolver returns the env value verbatim when set — the operator
/// override path (`MISTRAL_MODEL` passthru'd from the daemon).
#[test]
fn resolve_model_returns_env_value_when_set() {
    assert_eq!(
        resolve_model(Some("mistral-large-2507".into())),
        "mistral-large-2507"
    );
    assert_eq!(
        resolve_model(Some("any-future-model".into())),
        "any-future-model"
    );
}

/// URL resolver returns the value when set — the operator override path
/// (`MISTRAL_API_URL` passthru'd from the daemon/justfile into the container).
#[test]
fn resolve_url_returns_value_when_set() {
    let url = resolve_url(Some("https://api.mistral.ai/v1/chat/completions".into()))
        .expect("should resolve when set");
    assert_eq!(url, "https://api.mistral.ai/v1/chat/completions");
}

/// URL resolver returns an error when unset — enforces that no fallback
/// URL literal lives in production code; the justfile provides the default.
#[test]
fn resolve_url_errors_when_unset() {
    let result = resolve_url(None);
    assert!(
        result.is_err(),
        "expected Err when MISTRAL_API_URL is unset"
    );
    let msg = result
        .expect_err("resolve should error when env var absent")
        .to_string();
    assert!(
        msg.contains("MISTRAL_API_URL"),
        "error message should name the missing env var, got: {msg}"
    );
}
