//! Mistral first-party provider for ac-verifier. Shells out via `curl` to POST
//! to `https://api.mistral.ai/v1/chat/completions` via the shared
//! `openai_compat_chat` helper. The role's bash script wraps the binary call
//! in `timeout $CLAUDE_P_TIMEOUT`, so no timeout here.
//!
//! `MISTRAL_API_KEY` is read from our process env and passed to the curl child
//! via env + the `Authorization: Bearer` header on stdin, so the key never
//! appears in curl's argv.

use std::io;

use super::AcVerifierProvider;

/// Fallback model when `MISTRAL_MODEL` is unset in the runner's env.
/// Kept loud + explicit so a hardcode swap (next model preview) is a
/// one-line diff in source rather than a hidden constant. Operational
/// overrides go through the env: `passthru_env: ["MISTRAL_MODEL"]` in the
/// role JSON forwards the daemon-side `MISTRAL_MODEL` into the container at
/// spawn.
pub const DEFAULT_MISTRAL_MODEL: &str = "mistral-small-2506";

/// Pure resolver: take a maybe-env value (typically
/// `std::env::var("MISTRAL_MODEL").ok()` at runtime) and return the
/// model string to use. Extracted as a pure fn so unit tests don't
/// have to mutate process env.
#[must_use]
pub fn resolve_model(maybe_env: Option<String>) -> String {
    maybe_env.unwrap_or_else(|| DEFAULT_MISTRAL_MODEL.into())
}

pub struct MistralProvider {
    pub model: String,
}

impl Default for MistralProvider {
    fn default() -> Self {
        Self {
            model: resolve_model(std::env::var("MISTRAL_MODEL").ok()),
        }
    }
}

impl AcVerifierProvider for MistralProvider {
    fn verify(&self, system: &str, user: &str) -> io::Result<String> {
        super::openai_compat::openai_compat_chat(
            "https://api.mistral.ai/v1/chat/completions",
            "MISTRAL_API_KEY",
            &self.model,
            system,
            user,
        )
    }
}
