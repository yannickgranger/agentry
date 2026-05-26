//! Smoke test for intent-indexer-runner: verifies that the runner emits a
//! `done failed` verdict when Meilisearch is unavailable (AGENTRY_MEILI__URL
//! unset). Part of #1150.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn intent_indexer_runner_emits_failed_when_meili_unavailable() {
    let bundle =
        r#"{"brief":{"payload":{"source_brief_id":"brf_test_smoke","target_repo":"yg/agentry"}}}"#;

    let mut child = Command::new(env!("CARGO_BIN_EXE_intent-indexer-runner"))
        .env_remove("AGENTRY_MEILI__URL")
        .env_remove("AGENTRY_MEILI__API_KEY")
        .env_remove("AGENTRY_MEILI__MASTER_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn intent-indexer-runner");

    child
        .stdin
        .take()
        .expect("stdin handle")
        .write_all(bundle.as_bytes())
        .expect("write bundle to stdin");

    let output = child
        .wait_with_output()
        .expect("wait for intent-indexer-runner");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<serde_json::Value> = stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).expect("stdout line is valid JSON"))
        .collect();

    let error_events: Vec<_> = lines
        .iter()
        .filter(|v| {
            v.get("type").and_then(|t| t.as_str()) == Some("event")
                && v.pointer("/payload/error").is_some()
        })
        .collect();
    assert!(
        !error_events.is_empty(),
        "expected at least one event line with an error field; stdout:\n{stdout}"
    );

    let done_lines: Vec<_> = lines
        .iter()
        .filter(|v| v.get("type").and_then(|t| t.as_str()) == Some("done"))
        .collect();
    assert_eq!(
        done_lines.len(),
        1,
        "expected exactly one done line; stdout:\n{stdout}"
    );
    assert_eq!(
        done_lines[0].get("verdict").and_then(|v| v.as_str()),
        Some("failed"),
        "done line verdict must be 'failed'; stdout:\n{stdout}"
    );
}
