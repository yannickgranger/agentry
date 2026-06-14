//! Public-surface tests migrated from `src/bin/ac_verifier_runner.rs`'s
//! prior inline `#[cfg(test)] mod tests` block. The `Provider` enum +
//! `parse` + `binary_name` were promoted from bin-internal to `pub` items
//! on `agentry_role_runtime` so this file can drive them as a downstream
//! crate user would. See brief X.7b.

use agentry_role_runtime::claude::Provider;

#[test]
fn provider_parse_known_values() {
    assert_eq!(Provider::parse("claude"), Some(Provider::Claude));
    assert_eq!(Provider::parse("gemini"), Some(Provider::Gemini));
    assert_eq!(
        Provider::parse("openai-compat"),
        Some(Provider::OpenAiCompat)
    );
}

#[test]
fn provider_parse_unknown_returns_none() {
    assert_eq!(Provider::parse("openai"), None);
    assert_eq!(Provider::parse("grok"), None);
    assert_eq!(Provider::parse("mistral"), None);
    assert_eq!(Provider::parse(""), None);
}

#[test]
fn provider_binary_name_matches_bind_mount_target() {
    assert_eq!(Provider::Claude.binary_name(), "ac-verifier");
    assert_eq!(Provider::Gemini.binary_name(), "ac-verifier-gemini");
    assert_eq!(
        Provider::OpenAiCompat.binary_name(),
        "ac-verifier-openai-compat"
    );
}
