//! Smoke test for reviewer-claude-runner: bundle-parse-failure path (#1150f).
//! Verifies that when stdin carries no readable JSON the runner emits a
//! `done failed` verdict with `reason.cause == "bundle_parse_failed"`.

use std::process::{Command, Stdio};

use serde_json::Value;

#[test]
fn reviewer_claude_runner_emits_failed_on_bundle_parse_error() {
    let out = Command::new(env!("CARGO_BIN_EXE_reviewer-claude-runner"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .output()
        .expect("failed to spawn reviewer-claude-runner");

    assert!(
        out.status.success(),
        "reviewer-claude-runner exited with non-zero status: {:?}",
        out.status
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();

    let bundle_error_events: Vec<_> = lines
        .iter()
        .filter(|v| {
            v.get("type").and_then(|t| t.as_str()) == Some("event")
                && v.pointer("/payload/error")
                    .and_then(|e| e.as_str())
                    .map(|s| s.contains("failed to parse startup bundle"))
                    .unwrap_or(false)
        })
        .collect();
    assert!(
        !bundle_error_events.is_empty(),
        "expected at least one event line with payload.error containing \"failed to parse startup bundle\"; stdout:\n{stdout}"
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
        "done verdict must be \"failed\"; stdout:\n{stdout}"
    );
    assert_eq!(
        done_lines[0]
            .pointer("/reason/cause")
            .and_then(|v| v.as_str()),
        Some("bundle_parse_failed"),
        "done reason.cause must be \"bundle_parse_failed\"; stdout:\n{stdout}"
    );
}
