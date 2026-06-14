//! AC-verifier binary (OpenAI-compatible provider). Reads
//! `{acceptance_criteria, diff, verb_body}` JSON on stdin, calls into
//! `ac_verifier::run` with `OpenAiCompatProvider`, and emits a single JSON
//! outcome line on stdout. The role's bash script wraps this invocation in
//! `timeout $CLAUDE_P_TIMEOUT` and parses the outcome line.
//!
//! Configured from three env vars injected via `passthru_env` in the role
//! JSON: `CHEAP_MODEL_URL` (endpoint), `CHEAP_MODEL_API_KEY` (bearer key),
//! `CHEAP_MODEL` (model id). Vendor identity (xAI Grok, Mistral, or any
//! future OpenAI-compatible model) is deployment config, not code.

use std::io::{self, Read};

use coder_precommit::ac_verifier::{self, Input, Outcome};
use coder_precommit::providers::OpenAiCompatProvider;

fn main() {
    let mut buf = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut buf) {
        eprintln!("ac-verifier-openai-compat: failed to read stdin: {e}");
        std::process::exit(1);
    }
    let input: Input = match serde_json::from_str(&buf) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("ac-verifier-openai-compat: malformed stdin JSON: {e}");
            std::process::exit(1);
        }
    };
    let provider = match OpenAiCompatProvider::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ac-verifier-openai-compat: {e}");
            std::process::exit(1);
        }
    };
    eprintln!(
        "ac-verifier-openai-compat: resolved model = \"{}\" url = \"{}\"",
        provider.model, provider.api_url,
    );
    let outcome = ac_verifier::run(input, &provider);
    match outcome {
        Outcome::Shipped => {
            println!("{}", serde_json::json!({"outcome": "shipped"}));
        }
        Outcome::Rework { findings } => {
            let findings_json: Vec<serde_json::Value> = findings
                .iter()
                .map(|f| {
                    serde_json::json!({
                        "severity": f.severity,
                        "category": f.category,
                        "message": f.message,
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::json!({"outcome": "rework", "findings": findings_json})
            );
        }
    }
}
