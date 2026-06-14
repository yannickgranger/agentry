use coder_precommit::providers::OpenAiCompatProvider;

/// Direct construction with explicit field values verifies the struct is
/// accessible with its documented public fields.
#[test]
fn provider_fields_are_public() {
    let p = OpenAiCompatProvider {
        model: "grok-4-fast".into(),
        api_url: "https://api.x.ai/v1/chat/completions".into(),
    };
    assert_eq!(p.model, "grok-4-fast");
    assert_eq!(p.api_url, "https://api.x.ai/v1/chat/completions");
}

/// from_env errors naming CHEAP_MODEL_URL when that var is absent.
/// Only exercised when neither CHEAP_MODEL_URL nor CHEAP_MODEL is in the
/// test process's env (CI containers do not inject them; local dev env with
/// api-keys.env sourced skips to the happy path — that path is covered by
/// the integration smoke tests on the real role).
#[test]
fn from_env_errors_naming_cheap_model_url_when_unset() {
    if std::env::var("CHEAP_MODEL_URL").is_ok() {
        return;
    }
    let err = OpenAiCompatProvider::from_env()
        .expect_err("from_env must fail when CHEAP_MODEL_URL is unset");
    assert!(
        err.to_string().contains("CHEAP_MODEL_URL"),
        "error must name CHEAP_MODEL_URL, got: {err}"
    );
}

/// from_env errors naming CHEAP_MODEL when URL is set but model is absent.
#[test]
fn from_env_errors_naming_cheap_model_when_model_unset() {
    if std::env::var("CHEAP_MODEL_URL").is_err() || std::env::var("CHEAP_MODEL").is_ok() {
        return;
    }
    let err = OpenAiCompatProvider::from_env()
        .expect_err("from_env must fail when CHEAP_MODEL is unset");
    assert!(
        err.to_string().contains("CHEAP_MODEL"),
        "error must name CHEAP_MODEL, got: {err}"
    );
}
