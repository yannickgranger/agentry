//! Shared OpenAI-compatible chat helper used by providers that POST to an
//! OpenAI-style `/v1/chat/completions` endpoint (currently Grok and Mistral).
//! The API key is read from an env var named by `api_key_env` and forwarded to
//! the curl child via `Command::env` + the `Authorization: Bearer` header on
//! stdin (`-H @-`), so the key never appears in curl's argv.

use std::env;
use std::io::{self, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

pub(super) fn openai_compat_chat(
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
