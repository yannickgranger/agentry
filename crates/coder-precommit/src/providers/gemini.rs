//! Gemini `generateContent` provider for ac-verifier. Shells out to `curl` and
//! POSTs to `https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent`.
//! The role's bash script wraps the binary call in `timeout $CLAUDE_P_TIMEOUT`,
//! so no timeout here. The `GEMINI_API_KEY` is passed to the curl child via env
//! (not as a literal argv entry from the Rust caller) so the key doesn't appear
//! in the parent process's command line.

use std::io;
use std::io::Write;
use std::process::{Command, Stdio};

use super::AcVerifierProvider;

/// Fallback model when `GEMINI_MODEL` is unset in the runner's env.
/// Kept loud + explicit so a hardcode swap (next model preview) is a
/// one-line diff in source rather than a hidden constant. Operational
/// overrides go through the env: `passthru_env: ["GEMINI_MODEL"]` in
/// `seed/roles/ac-verifier-gemini-agentry-v1.json` forwards the
/// daemon-side `GEMINI_MODEL` into the role-runner container at spawn.
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-2.5-flash-lite";

/// Pure resolver: take a maybe-env value (typically
/// `std::env::var("GEMINI_MODEL").ok()` at runtime) and return the
/// model string to use. Extracted as a pure fn so unit tests don't
/// have to mutate process env (the workspace forbids `unsafe_code`,
/// and `set_var`/`remove_var` became `unsafe` in recent rust
/// releases). The runtime call site in `Default::default` is the only
/// place that touches the actual env.
#[must_use]
pub fn resolve_model(maybe_env: Option<String>) -> String {
    maybe_env.unwrap_or_else(|| DEFAULT_GEMINI_MODEL.into())
}

pub struct GeminiProvider {
    pub model: String,
}

impl Default for GeminiProvider {
    /// Resolve the model from `GEMINI_MODEL` env at construction time;
    /// fall back to `DEFAULT_GEMINI_MODEL`. The provider is constructed
    /// once per ac-verifier invocation (`ac_verifier_gemini::main`), so
    /// per-call env reads are cheap and let an operator swap models
    /// without rebuilding the binary.
    fn default() -> Self {
        Self {
            model: resolve_model(std::env::var("GEMINI_MODEL").ok()),
        }
    }
}

impl AcVerifierProvider for GeminiProvider {
    fn verify(&self, system: &str, user: &str) -> io::Result<String> {
        let api_key = std::env::var("GEMINI_API_KEY")
            .map_err(|_| io::Error::other("GEMINI_API_KEY not set"))?;
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            self.model
        );
        let body = serde_json::json!({
            "system_instruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": [{"text": user}]}],
            "generationConfig": {
                "temperature": 1.0,
                "responseMimeType": "application/json",
            }
        })
        .to_string();
        // Shell out via bash so the `x-goog-api-key` header expands from
        // GEMINI_API_KEY in the curl child's environment — the key is set
        // only via Command::env, never as a Rust-level argv entry.
        let script = "exec curl -sS -X POST \
            -H \"x-goog-api-key: ${GEMINI_API_KEY}\" \
            -H 'Content-Type: application/json' \
            --data-binary @- \
            \"$1\"";
        let mut child = Command::new("bash")
            .args(["-c", script, "bash", &url])
            .env("GEMINI_API_KEY", &api_key)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("failed to open curl stdin"))?
            .write_all(body.as_bytes())?;
        let output = child.wait_with_output()?;
        if !output.status.success() {
            let stderr_string = String::from_utf8_lossy(&output.stderr).into_owned();
            return Err(io::Error::other(format!("curl failed: {stderr_string}")));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let v: serde_json::Value = serde_json::from_str(&stdout)
            .map_err(|e| io::Error::other(format!("gemini response not JSON: {e}")))?;
        let text = v
            .get("candidates")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.get(0))
            .and_then(|p| p.get("text"))
            .and_then(|t| t.as_str())
            .ok_or_else(|| {
                io::Error::other(format!(
                    "gemini response missing .candidates[0].content.parts[0].text: {stdout}"
                ))
            })?;
        Ok(text.to_string())
    }
}
