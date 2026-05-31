//! Smoke test for ac-verifier-runner (#1150): verifies the no-acceptance_criteria
//! fast-path emits a skip event and a `done shipped` verdict without invoking
//! any provider binary.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

#[test]
fn ac_verifier_runner_elides_on_empty_acceptance_criteria() {
    let bundle = r#"{"brief":{"id":"brf_test_smoke","payload":{"acceptance_criteria":[]}},"permit":{"agent_id":"agt_test"}}"#;

    let mut child = Command::new(env!("CARGO_BIN_EXE_ac-verifier-runner"))
        .env("AGENTRY_AC_VERIFIER_PROVIDER", "claude")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn ac-verifier-runner");

    child
        .stdin
        .take()
        .expect("stdin handle")
        .write_all(bundle.as_bytes())
        .expect("write bundle to stdin");

    let output = child
        .wait_with_output()
        .expect("wait for ac-verifier-runner");

    let stdout = String::from_utf8_lossy(&output.stdout);

    let mut skip_event_found = false;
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
            Some("event") => {
                if let Some(msg) = v.pointer("/payload/msg").and_then(Value::as_str) {
                    if msg.contains("no acceptance_criteria in payload") {
                        skip_event_found = true;
                    }
                }
            }
            Some("done") => {
                if v.get("verdict").and_then(Value::as_str) == Some("shipped") {
                    done_shipped_count += 1;
                }
            }
            _ => {}
        }
    }

    assert!(
        skip_event_found,
        "expected an event line with payload.msg containing \"no acceptance_criteria in payload\"; stdout:\n{stdout}"
    );
    assert_eq!(
        done_shipped_count, 1,
        "expected exactly one type:\"done\" verdict:\"shipped\" line, got {done_shipped_count}; stdout:\n{stdout}"
    );
}
