//! Mistral first-party provider for ac-verifier. Shells out via `curl` to POST
//! to the Mistral chat-completions endpoint via the shared
//! `openai_compat_chat` helper. The role's bash script wraps the binary call
//! in `timeout $CLAUDE_P_TIMEOUT`, so no timeout here.
//!
//! `MISTRAL_API_KEY` is read from our process env and passed to the curl child
//! via env + the `Authorization: Bearer` header on stdin, so the key never
//! appears in curl's argv.
//!
//! The endpoint URL is read from `MISTRAL_API_URL` at runtime. The dev default
//! (`https://api.mistral.ai/v1/chat/completions`) lives in the justfile as
//! `export MISTRAL_API_URL := env_var_or_default("MISTRAL_API_URL", "...")` so
//! the daemon's substrate provides it without hardcoding in production source.
//! `seed/roles/ac-verifier-mistral-agentry-v1.json` forwards `MISTRAL_API_URL`
//! via `passthru_env` so spawned containers inherit the resolved value.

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

/// Pure resolver for the Mistral API endpoint URL. Takes a maybe-env value
/// (typically `std::env::var("MISTRAL_API_URL").ok()` at runtime) and returns
/// the URL string to use, or an error if unset. Extracted as a pure fn so
/// unit tests don't have to mutate process env. No fallback URL literal
/// lives in this crate — the dev default belongs in the justfile.
pub fn resolve_url(maybe_env: Option<String>) -> io::Result<String> {
    maybe_env.ok_or_else(|| {
        io::Error::other(
            "MISTRAL_API_URL not set in environment — set it in justfile or substrate env",
        )
    })
}

pub struct MistralProvider {
    pub model: String,
    pub api_url: String,
}

impl MistralProvider {
    /// Construct from env. Returns an error when `MISTRAL_API_URL` is unset.
    /// The ac-verifier container always has the var injected by the spawner
    /// via `passthru_env`; local dev gets it from the justfile export.
    pub fn from_env() -> io::Result<Self> {
        Ok(Self {
            model: resolve_model(std::env::var("MISTRAL_MODEL").ok()),
            api_url: resolve_url(std::env::var("MISTRAL_API_URL").ok())?,
        })
    }
}

impl AcVerifierProvider for MistralProvider {
    fn verify(&self, system: &str, user: &str) -> io::Result<String> {
        super::openai_compat::openai_compat_chat(
            &self.api_url,
            "MISTRAL_API_KEY",
            &self.model,
            system,
            user,
        )
    }
}
