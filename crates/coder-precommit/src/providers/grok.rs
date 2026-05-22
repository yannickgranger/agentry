//! Grok (xAI) provider for ac-verifier. Shells out via `curl` to POST to
//! `https://api.x.ai/v1/chat/completions`. The role's bash script wraps the
//! binary call in `timeout $CLAUDE_P_TIMEOUT`, so no timeout here.
//!
//! `XAI_API_KEY` is read from our process env and passed to the curl child
//! via env (`Command::env`); the JSON request body is piped to curl on stdin
//! (`-d @-`). Neither value appears in curl's argv, so the API key cannot
//! leak through `/proc/<pid>/cmdline` or `ps`.

use std::io;

use super::AcVerifierProvider;

pub struct GrokProvider {
    pub model: String,
}

impl Default for GrokProvider {
    fn default() -> Self {
        Self {
            model: "grok-4-fast".into(),
        }
    }
}

impl AcVerifierProvider for GrokProvider {
    fn verify(&self, system: &str, user: &str) -> io::Result<String> {
        super::openai_compat::openai_compat_chat(
            "https://api.x.ai/v1/chat/completions",
            "XAI_API_KEY",
            &self.model,
            system,
            user,
        )
    }
}
