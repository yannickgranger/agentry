//! AC-verifier binary (Mistral variant). Reads `{acceptance_criteria, diff,
//! verb_body}` JSON on stdin, calls into `ac_verifier::run` with
//! `MistralProvider`, and emits a single JSON outcome line on stdout. The
//! role's bash script wraps this invocation in `timeout $CLAUDE_P_TIMEOUT` and
//! parses the outcome line.

use std::io::{self, Read};

use coder_precommit::ac_verifier::{self, Input, Outcome};
use coder_precommit::providers::MistralProvider;

fn main() {
    let mut buf = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut buf) {
        eprintln!("ac-verifier-mistral: failed to read stdin: {e}");
        std::process::exit(1);
    }
    let input: Input = match serde_json::from_str(&buf) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("ac-verifier-mistral: malformed stdin JSON: {e}");
            std::process::exit(1);
        }
    };
    let provider = match MistralProvider::from_env() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ac-verifier-mistral: {e}");
            std::process::exit(1);
        }
    };
    eprintln!(
        "ac-verifier-mistral: resolved model = \"{}\" (source: {})",
        provider.model,
        if std::env::var("MISTRAL_MODEL").is_ok() {
            "MISTRAL_MODEL env"
        } else {
            "compiled-in default"
        }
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
