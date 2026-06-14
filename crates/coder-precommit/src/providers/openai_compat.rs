//! OpenAI-compatible provider for ac-verifier. `OpenAiCompatProvider` is the
//! single cheap-model verifier: it reads `CHEAP_MODEL_URL` (endpoint, required),
//! `CHEAP_MODEL_API_KEY` (bearer key), and `CHEAP_MODEL` (model id, required;
//! no compiled-in vendor default) from the process env. Vendor identity (xAI
//! Grok, Mistral, or any future OpenAI-compatible model) is deployment
//! configuration injected via `passthru_env` in the role JSON — not code.
//!
//! The shared `openai_compat_chat` helper POSTs to any OpenAI-style
//! `/v1/chat/completions` endpoint. The API key is read from an env var named
//! by `api_key_env` and forwarded to the curl child via `Command::env` +
//! the `Authorization: Bearer` header on stdin, so the key never appears in
//! curl's argv.

use std::env;
use std::io::{self, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use super::AcVerifierProvider;

/// Single OpenAI-compatible cheap-model verifier provider.
///
/// Configured from the canonical cheap-model env contract:
/// - `CHEAP_MODEL_URL`: endpoint (required)
/// - `CHEAP_MODEL_API_KEY`: bearer key
/// - `CHEAP_MODEL`: model id (required; no compiled-in vendor default)
///
/// Vendor identity is deployment config — each `ac-verifier-*` role injects
/// its own values via `passthru_env`. Distinct from `GeminiProvider` and
/// `ClaudeProvider`, which speak non-OpenAI APIs.
#[derive(Debug)]
pub struct OpenAiCompatProvider {
    pub model: String,
    pub api_url: String,
}

impl OpenAiCompatProvider {
    /// Construct from env. Errors naming the missing var when `CHEAP_MODEL_URL`
    /// or `CHEAP_MODEL` is unset.
    pub fn from_env() -> io::Result<Self> {
        let api_url = env::var("CHEAP_MODEL_URL").map_err(|_| {
            io::Error::other(
                "CHEAP_MODEL_URL not set in environment — set it via passthru_env in the role JSON",
            )
        })?;
        let model = env::var("CHEAP_MODEL").map_err(|_| {
            io::Error::other(
                "CHEAP_MODEL not set in environment — set it via passthru_env in the role JSON",
            )
        })?;
        Ok(Self { api_url, model })
    }
}

impl AcVerifierProvider for OpenAiCompatProvider {
    fn verify(&self, system: &str, user: &str) -> io::Result<String> {
        openai_compat_chat(
            &self.api_url,
            "CHEAP_MODEL_API_KEY",
            &self.model,
            system,
            user,
        )
    }
}

fn openai_compat_chat(
    base_url: &str,
    api_key_env: &str,
    model: &str,
    system: &str,
    user: &str,
) -> io::Result<String> {
    let api_key = env::var(api_key_env)
        .map_err(|_| io::Error::other(format!("{api_key_env} not set in environment")))?;

    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "max_tokens": 4096,
    })
    .to_string();

    let mut child = Command::new("curl")
        .args([
            "-sS",
            "-f",
            "-X",
            "POST",
            base_url,
            "-H",
            "Content-Type: application/json",
            "-H",
            "@-",
            "-d",
            &body,
        ])
        .env(api_key_env, &api_key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        writeln!(stdin, "Authorization: Bearer {api_key}")?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr_string = String::from_utf8_lossy(&output.stderr).into_owned();
        return Err(io::Error::other(format!(
            "curl to {base_url} failed: {stderr_string}"
        )));
    }

    let resp: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| io::Error::other(format!("{base_url} response was not valid JSON: {e}")))?;

    let content = resp
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|s| s.as_str())
        .ok_or_else(|| {
            io::Error::other(format!(
                "{base_url} response missing .choices[0].message.content"
            ))
        })?;

    Ok(content.to_string())
}
