//! Smoke test for the null-agent binary (#1150): verifies exit-code → verdict
//! translation by asserting the JSONL wire output contains at least one
//! `type:"event"` line and exactly one `type:"done"` line with
//! `verdict:"shipped"`.

use std::process::{Command, Stdio};

use serde_json::Value;

#[test]
fn null_agent_emits_shipped_done() {
    let out = Command::new(env!("CARGO_BIN_EXE_null-agent"))
        .stdin(Stdio::null())
        .output()
        .expect("failed to spawn null-agent");

    assert!(
        out.status.success(),
        "null-agent exited with non-zero status: {:?}",
        out.status
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut event_count = 0usize;
    let mut done_shipped_count = 0usize;

    for line in stdout.lines() {
        if line.is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        match v.get("type").and_then(Value::as_str) {
            Some("event") => event_count += 1,
            Some("done") => {
                if v.get("verdict").and_then(Value::as_str) == Some("shipped") {
                    done_shipped_count += 1;
                }
            }
            _ => {}
        }
    }

    assert!(
        event_count >= 1,
        "expected at least one type:\"event\" line, got {event_count}"
    );
    assert_eq!(
        done_shipped_count, 1,
        "expected exactly one type:\"done\" verdict:\"shipped\" line, got {done_shipped_count}"
    );
}
