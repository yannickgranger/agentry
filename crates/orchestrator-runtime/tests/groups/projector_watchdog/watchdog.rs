//! Public-surface tests for the watchdog.
//!
//! `watchdog.rs`'s prior inline tests exercised private helpers
//! (`build_user_prompt`, `parse_judgment`, `is_status_event_body`,
//! `update_stuck_count`, `distinct_payload_count`) directly. The migration
//! recipe forbids promoting their visibility, so those tests are dropped —
//! the watchdog's stuck-detection and Grok-call behaviour is exercised
//! end-to-end by the daemon integration suite.
//!
//! What survives here are the construction-and-selector tests that only
//! touch the public `Watchdog::new_default` constructor and the public
//! `state::open_or_init` / `State::query` surface used by the daemon at
//! runtime to drive the watchdog tick.

use orchestrator_infra::config::WatchdogConfig;
use orchestrator_observe::state;
use orchestrator_runtime::watchdog::{
    kill_container_argv, kill_stderr_is_already_gone, poll_loop_verdict, project_event_to_signal,
    trailing_refusal_tool, watchdog_stuck_count_after_update, Watchdog, WatchdogAgentState,
};
use serde_json::Value as JsonValue;
use std::collections::HashMap;

#[test]
fn watchdog_default_distinct_payload_threshold_is_two() {
    let w = Watchdog::new_default(&WatchdogConfig::default(), "k".into());
    assert_eq!(w.distinct_payload_threshold, 2);
}

#[test]
fn watchdog_default_threshold_is_three() {
    let w = Watchdog::new_default(&WatchdogConfig::default(), "k".into());
    assert_eq!(w.stuck_threshold, 3);
}

#[test]
fn watchdog_default_has_one_selector_named_all_running() {
    let w = Watchdog::new_default(&WatchdogConfig::default(), "test-key".into());
    assert_eq!(w.selectors.len(), 1);
    assert_eq!(w.selectors[0].name, "all_running");
    assert!(w.selectors[0].sql.to_lowercase().contains("select"));
    assert!(w.selectors[0].sql.to_lowercase().contains("from agents"));
}

#[test]
fn watchdog_agent_state_roundtrip() {
    let original = WatchdogAgentState {
        last_event_id: "1779186430000-3".into(),
        summary: "Agent is editing watchdog.rs, has touched 3 helpers, no compile yet.".into(),
        first_seen_at: "2026-05-19T10:23:00+00:00".into(),
    };
    let encoded = serde_json::to_string(&original).expect("encode");
    let decoded: WatchdogAgentState = serde_json::from_str(&encoded).expect("decode");
    assert_eq!(decoded.last_event_id, original.last_event_id);
    assert_eq!(decoded.summary, original.summary);
    assert_eq!(decoded.first_seen_at, original.first_seen_at);
    // Field names are stable for the public Redis-key contract:
    // `agentry:watchdog:agent:<agent_id>` value MUST decode across daemon
    // versions, so the on-the-wire field names matter.
    let v: JsonValue = serde_json::from_str(&encoded).expect("json");
    assert!(v.get("last_event_id").is_some());
    assert!(v.get("summary").is_some());
    assert!(v.get("first_seen_at").is_some());
}

// ---- Event-to-signal projection ----
//
// The watchdog ships ~90% structural noise to Grok (SDK envelope:
// tool_use_id, session_id, uuid, parent_tool_use_id, timestamps; full
// file-content snapshots in tool args). `project_event_to_signal`
// projects each raw event into a single short signal line for the
// prompt, dropping the envelope while preserving the actionable signal.

/// Real shape from agentry: trace events from a coder Claude session
/// wrap the Claude-Code-SDK output verbatim in `payload.claude_raw` as a
/// stringified inner JSON. This is the dominant event kind by token
/// volume and the one the projector primarily compresses.
fn wrap_claude_raw(inner_json: &str) -> String {
    let outer = serde_json::json!({
        "type": "event",
        "payload": { "claude_raw": inner_json },
    });
    serde_json::to_string(&outer).expect("encode")
}

/// REAL shape verified against live `agentry:brief:*:trace` events:
/// `payload.claude` is an inline JSON OBJECT (not a stringified inner),
/// carrying the Claude-Code-SDK envelope directly. Both shapes are
/// supported by the projection so older synthetic / stringified events
/// and the current production inline events both project correctly.
fn wrap_claude_inline(inner: serde_json::Value) -> String {
    let outer = serde_json::json!({
        "type": "event",
        "payload": { "claude": inner },
    });
    serde_json::to_string(&outer).expect("encode")
}

#[test]
fn project_tool_use_edit_carries_path_signal() {
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "toolu_01ABCDEFGHIJKLMNOPQR",
                "name": "Edit",
                "input": {
                    "file_path": "/workspace/crates/orchestrator-runtime/src/daemon.rs",
                    "old_string": "let mut conn = redis_io::connect(&cfg.redis).await?;\n// 10 lines of context\n// 10 lines of context",
                    "new_string": "let mut conn = redis_io::connect(&cfg.redis).await?;\n// new step here\n// 10 lines of context\n// 10 lines of context"
                }
            }]
        },
        "session_id": "70b90e3c-5606-4b07-a1eb-3230978e764c",
        "uuid": "6cab5062-1c04-460b-a85e-ac484cc9f6b2",
        "timestamp": "2026-05-19T11:33:38.636Z"
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.contains("Edit"),
        "signal should name the Edit tool: {signal:?}"
    );
    assert!(
        signal.contains("daemon.rs"),
        "signal should carry file path: {signal:?}"
    );
    assert!(
        !signal.contains("old_string"),
        "signal must NOT leak the old_string blob: {signal:?}"
    );
    assert!(
        !signal.contains("session_id"),
        "signal must NOT leak SDK metadata: {signal:?}"
    );
}

#[test]
fn project_tool_use_bash_carries_command_signal() {
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "toolu_01XXXXXXXXXXXXXXXX",
                "name": "Bash",
                "input": {
                    "command": "cargo test -p orchestrator-runtime --test watchdog_test",
                    "description": "Run watchdog tests"
                }
            }]
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.contains("Bash"),
        "signal should name the Bash tool: {signal:?}"
    );
    assert!(
        signal.contains("cargo test"),
        "signal should carry the command: {signal:?}"
    );
}

#[test]
fn project_tool_result_carries_short_summary() {
    let inner = serde_json::json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": "toolu_01VGMHMgc9t5pCa1PJ7Gjx6F",
                "content": "The file /workspace/crates/orchestrator-runtime/src/daemon.rs has been updated successfully. (file state is current in your context — no need to Read it back)"
            }]
        },
        "session_id": "70b90e3c-5606-4b07-a1eb-3230978e764c",
        "tool_use_result": {
            "filePath": "/workspace/crates/orchestrator-runtime/src/daemon.rs",
            "oldString": "huge blob 1",
            "newString": "huge blob 2"
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.contains("tool_result"),
        "signal should mark this as a tool_result: {signal:?}"
    );
    assert!(
        !signal.contains("huge blob"),
        "signal must NOT leak tool_use_result.{{oldString,newString}}: {signal:?}"
    );
    assert!(
        !signal.contains("70b90e3c"),
        "signal must NOT leak SDK session_id: {signal:?}"
    );
}

#[test]
fn project_assistant_text_carries_message_prefix() {
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "text",
                "text": "Reading the daemon source to find the right insertion point for the boot-time cache invalidation."
            }]
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.contains("Reading the daemon source"),
        "signal should carry the assistant text prefix: {signal:?}"
    );
}

#[test]
fn project_malformed_json_returns_truncated_fallback() {
    // Garbage input must NOT panic and must NOT silently drop the event.
    let raw = "this is not even close to JSON {{}}}]";
    let signal = project_event_to_signal(raw);
    assert!(
        !signal.is_empty(),
        "fallback must emit something: {signal:?}"
    );
    assert!(
        signal.len() <= 200,
        "fallback must respect length cap: {signal:?}"
    );
}

#[test]
fn project_output_is_single_line() {
    // Newlines in tool args / assistant text must NOT bleed into the prompt
    // line — one event = one prompt line is a load-bearing invariant of
    // `build_user_prompt`.
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "text",
                "text": "Line 1\nLine 2\nLine 3\r\nLine 4"
            }]
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        !signal.contains('\n'),
        "signal must not contain newline: {signal:?}"
    );
    assert!(
        !signal.contains('\r'),
        "signal must not contain CR: {signal:?}"
    );
}

#[test]
fn project_output_bounded_by_max_chars() {
    // A pathologically long assistant message must be truncated to the
    // signal-line budget; otherwise a single event can dominate the
    // per-tick prompt and re-introduce the noise problem at per-event
    // level.
    let long_text: String = "x".repeat(5000);
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{ "type": "text", "text": long_text }]
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let signal = project_event_to_signal(&raw);
    // `chars().count()` not `len()` — accommodates the trailing ellipsis,
    // which is a multibyte char.
    assert!(
        signal.chars().count() <= 220,
        "signal length cap respected (got {} chars): {signal:?}",
        signal.chars().count()
    );
}

#[test]
fn project_inline_claude_object_tool_use_extracts_signal() {
    // Real shape from agentry: `payload.claude` is an inline object, not
    // a stringified inner. Regression test for the bug caught by the
    // live-redis integration test where my synthetic-only fixture missed
    // the dominant production shape and projection fell through to the
    // generic truncate-the-raw-JSON fallback (16× compression dominated
    // by truncation instead of proper signal extraction).
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "tool_use",
                "id": "toolu_01CNWWhzPiY4dmm6d6dZfzkP",
                "name": "Bash",
                "input": {
                    "command": "ls /workspace",
                    "description": "List workspace contents"
                }
            }]
        }
    });
    let raw = wrap_claude_inline(inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.contains("Bash") && signal.contains("ls /workspace"),
        "inline-claude tool_use must extract to [tool=Bash cmd=...]: {signal:?}"
    );
    assert!(
        !signal.contains("toolu_01CNWWh"),
        "inline-claude tool_use must NOT leak the toolu id: {signal:?}"
    );
}

#[test]
fn project_inline_claude_object_thinking_block_extracts_marker() {
    // Extended-thinking blocks carry an opaque signature + reasoning
    // text. The watchdog only needs to KNOW the agent thought (marker)
    // — the signature blob is structural noise. Caught by the live test
    // showing the truncated raw thinking block consumed 200 chars
    // without delivering signal.
    let inner = serde_json::json!({
        "type": "assistant",
        "message": {
            "role": "assistant",
            "content": [{
                "type": "thinking",
                "thinking": "I need to read daemon.rs around line 240 to find the right insertion point for the boot-time invalidation step.",
                "signature": "EogCClkIDRgCKkAzCt4vO/cnQ9su5qkTMqabTqm/8fxGpllOryTOQ8rTVDP2ZTWI39BXaQzzAElC/DHJmBYJiBLhwGTpqbjFQLylMg9jbGF1ZGUtb3B1cy00LTc4ABIMUazmrkrv4ua1WuxN"
            }]
        }
    });
    let raw = wrap_claude_inline(inner);
    let signal = project_event_to_signal(&raw);
    assert!(
        signal.starts_with("[thinking]"),
        "thinking block must project to a [thinking] marker: {signal:?}"
    );
    assert!(
        !signal.contains("EogCClkIDRgCKk"),
        "thinking block must NOT leak the signature blob: {signal:?}"
    );
}

#[test]
fn project_compresses_typical_event_payload() {
    // Headline test: the whole point of the projection is to drop ~90%
    // of structural noise. A representative Edit-tool envelope is ~2KB+
    // raw; the signal line must be <300 chars (≈10× compression at the
    // floor, typically much more).
    let inner = serde_json::json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": [{
                "tool_use_id": "toolu_01VGMHMgc9t5pCa1PJ7Gjx6F",
                "type": "tool_result",
                "content": "The file /workspace/crates/orchestrator-runtime/src/daemon.rs has been updated successfully."
            }]
        },
        "parent_tool_use_id": null,
        "session_id": "70b90e3c-5606-4b07-a1eb-3230978e764c",
        "uuid": "6cab5062-1c04-460b-a85e-ac484cc9f6b2",
        "timestamp": "2026-05-19T11:33:38.636Z",
        "tool_use_result": {
            "filePath": "/workspace/crates/orchestrator-runtime/src/daemon.rs",
            "oldString": "x".repeat(800),
            "newString": "y".repeat(900)
        }
    })
    .to_string();
    let raw = wrap_claude_raw(&inner);
    let raw_len = raw.chars().count();
    let signal = project_event_to_signal(&raw);
    let signal_len = signal.chars().count();
    assert!(
        raw_len > 1500,
        "fixture should be representative of real raw payload (got {raw_len} chars)"
    );
    assert!(
        signal_len < 300,
        "signal should compress the raw envelope to <300 chars (got {signal_len}): {signal:?}"
    );
    // And the compression ratio is what funds the cost reduction:
    let ratio = raw_len / signal_len.max(1);
    assert!(
        ratio >= 5,
        "compression ratio should be >= 5x (got {ratio}× from {raw_len} → {signal_len})"
    );
}

#[tokio::test]
async fn selector_sql_runs_against_state_and_returns_running_only() {
    use chrono::Utc;
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("state.db");
    let s = state::open_or_init(&path).expect("open");
    let now = Utc::now();
    let mk = |id: &str, status: &str| state::AgentRow {
        agent_id: id.into(),
        brief_id: "brf_x".into(),
        role_name: "coder".into(),
        project: None,
        started_at: now,
        last_event_at: now,
        status: status.into(),
        verdict: None,
        exit_code: None,
        cohort_labels: vec![],
    };
    s.upsert_agent(&mk("agt_running", "running"))
        .await
        .expect("a");
    s.upsert_agent(&mk("agt_done", "terminated"))
        .await
        .expect("b");
    let w = Watchdog::new_default(&WatchdogConfig::default(), "test".into());
    let rows = s.query(&w.selectors[0].sql).await.expect("query");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["agent_id"], JsonValue::from("agt_running"));
}

// --- #1424: watchdog force-kill argv + already-gone stderr classification ---
//
// Regression for `podman kill --ignore` (`--ignore` is a stop/rm flag, not a
// kill flag). The broken argv made every force-kill exit 125 `unknown flag`
// and reap nothing. These lock the constructed argv and the best-effort
// "already-exited" tolerance without spawning podman.

#[test]
fn kill_argv_has_no_ignore_flag() {
    // AC #3: the constructed `podman` argv for the kill path must be valid —
    // `podman kill <name>`, never `podman kill --ignore <name>`.
    let argv = kill_container_argv("agentry-agt_abc123");
    assert_eq!(
        argv,
        vec!["kill".to_string(), "agentry-agt_abc123".to_string()]
    );
    assert!(
        !argv.iter().any(|a| a == "--ignore"),
        "podman kill does not accept --ignore (#1424): {argv:?}"
    );
}

#[test]
fn kill_argv_targets_exactly_the_named_container() {
    // The kill is scoped to one container by name — no wildcard / --all leak.
    let argv = kill_container_argv("agentry-agt_xyz");
    assert_eq!(argv.len(), 2);
    assert_eq!(argv[0], "kill");
    assert_eq!(argv[1], "agentry-agt_xyz");
}

#[test]
fn kill_stderr_already_gone_tolerates_missing_container() {
    // AC #2: an already-exited / never-existed container is tolerated. These
    // are the literal podman 5.x messages (captured against podman 5.8.2).
    assert!(kill_stderr_is_already_gone(
        "Error: no container with name or ID \"agentry-agt_x\" found: no such container"
    ));
    assert!(kill_stderr_is_already_gone(
        "Error: can only kill running containers. d3f9 is in state created: container state improper"
    ));
    assert!(kill_stderr_is_already_gone(
        "Error: container agentry-agt_x is not running"
    ));
}

#[test]
fn kill_stderr_already_gone_rejects_real_errors() {
    // A genuine failure must NOT be swallowed as "already gone" — it warns.
    // The old `--ignore` flag error is the canonical example of a real error
    // the classifier must surface, not tolerate.
    assert!(!kill_stderr_is_already_gone(
        "Error: unknown flag: --ignore"
    ));
    assert!(!kill_stderr_is_already_gone(
        "Cannot connect to Podman socket: connection refused"
    ));
    assert!(!kill_stderr_is_already_gone(""));
}

// ---- Refusal-aware silence (defect #1761) ----
//
// Regression for the B3b2 v2 18-minute zombie: after a 06:13:22Z
// tool_refused the watchdog emitted ok:true, stuck:false nine consecutive
// times because the silent path (no new events since last cursor) skipped
// the LLM check unconditionally. The fix: when the last substantive event
// AT the cursor is a tool_refused, the silent path must judge stuck
// immediately (no LLM call) and increment the consecutive-stuck counter.
//
// These tests pin both halves of the fix:
//   half-1: tool_refused at cursor → stuck detection fires
//   half-2: ordinary silence (no trailing refusal) → healthy skip unchanged

/// Half-1: a serialized `tool_refused` event body is detected by the
/// refusal-aware silent path. The returned tool name is used in the Status
/// reason string so operators can identify which tool caused the zombie.
#[test]
fn silent_path_trailing_tool_refused_detected_as_stuck() {
    // Wire format produced by emit_tool_refused() via EventKind serialization:
    // {"at":"…","type":"tool_refused","tool":"Bash","command":"git push …"}
    let body = serde_json::json!({
        "at": "2026-06-11T06:13:22Z",
        "type": "tool_refused",
        "tool": "Bash",
        "command": "git push origin auto/brf_work_1761_refusal_aware_silence_v1"
    })
    .to_string();

    let detected = trailing_refusal_tool(&body);
    assert!(
        detected.is_some(),
        "tool_refused body must be detected as a trailing refusal: {body:?}"
    );
    assert_eq!(
        detected.expect("is_some() was just asserted above"),
        "Bash",
        "detected tool name must match the event's tool field"
    );
}

/// tool_refused with only the tool name (no optional command field) is
/// still detected correctly. The `command` field is `skip_serializing_if =
/// "Option::is_none"` so it may be absent on the wire.
#[test]
fn silent_path_tool_refused_without_command_field_detected() {
    let body = serde_json::json!({
        "at": "2026-06-11T06:13:22Z",
        "type": "tool_refused",
        "tool": "Write"
    })
    .to_string();

    let detected = trailing_refusal_tool(&body);
    assert!(
        detected.is_some(),
        "tool_refused without command must still be detected: {body:?}"
    );
    assert_eq!(
        detected.expect("is_some() was just asserted above"),
        "Write"
    );
}

/// Half-2: an ordinary event body (heartbeat, tool_use, assistant text, …)
/// at the cursor must NOT trigger the refusal-aware stuck path. The healthy
/// silent skip (ok=true, stuck=false) must remain unchanged for these cases.
#[test]
fn silent_path_ordinary_event_is_not_detected_as_refusal() {
    // Daemon-side heartbeat event
    let heartbeat = serde_json::json!({
        "at": "2026-06-11T06:13:00Z",
        "type": "event",
        "payload": { "agent_event": "heartbeat" }
    })
    .to_string();
    assert!(
        trailing_refusal_tool(&heartbeat).is_none(),
        "heartbeat event must not be detected as a refusal: {heartbeat:?}"
    );

    // Claude-Code-SDK tool_use event (the agent is still working)
    let tool_use_body = serde_json::json!({
        "at": "2026-06-11T06:12:55Z",
        "type": "event",
        "payload": { "claude": {
            "type": "assistant",
            "message": {
                "role": "assistant",
                "content": [{ "type": "tool_use", "name": "Read", "id": "toolu_01X" }]
            }
        }}
    })
    .to_string();
    assert!(
        trailing_refusal_tool(&tool_use_body).is_none(),
        "tool_use event must not be detected as a refusal: {tool_use_body:?}"
    );
}

/// Prior watchdog Status events (ok=true, stuck=false) must NOT trigger the
/// refusal-aware path. scan_evidence already filters these out, but the
/// detection must also be safe against them.
#[test]
fn silent_path_status_event_is_not_detected_as_refusal() {
    let status_body = serde_json::json!({
        "at": "2026-06-11T06:15:00Z",
        "type": "status",
        "agent_id": "agt_test",
        "ok": true,
        "stuck": false,
        "reason": "no new trace events since last judgment",
        "selector_name": "all_running",
        "evidence_event_ids": []
    })
    .to_string();
    assert!(
        trailing_refusal_tool(&status_body).is_none(),
        "status event must not be detected as a refusal: {status_body:?}"
    );
}

// ---- Poll-loop liveness (#1898a) ----
//
// Regression for the false `stuck:true` verdict on a healthy ci-watcher
// (brf_work_1863_frame_anchor_existence_v1: "CI state remains pending for
// 24 iterations" while the watcher went on to merge at iteration 54).
//
// Two windows to pin:
//   advancing-poll → not stuck (poll-loop liveness is forward motion)
//   stalled-poll   → stuck    (genuine hang still escalates)
//
// Both are pinned against the pure `poll_loop_verdict` helper so there is
// no LLM dependency in the regression path.

fn make_ci_poll_event(iteration: u64, state: &str) -> String {
    serde_json::json!({
        "at": "2026-06-12T10:00:00Z",
        "type": "event",
        "payload": {
            "msg": "polling CI",
            "state": state,
            "iteration": iteration,
        }
    })
    .to_string()
}

/// Advancing poll-loop window (monotonic-poll-pending): ci_poll events with
/// an increasing iteration counter are liveness — pending external state IS the
/// duty cycle of a wait-on-external-state role, not a hang.
/// (monitoring.md ## Watchdog, poll-loop liveness paragraph)
#[test]
fn poll_loop_advancing_is_not_stuck() {
    let e22 = make_ci_poll_event(22, "pending");
    let e23 = make_ci_poll_event(23, "pending");
    let e24 = make_ci_poll_event(24, "pending");
    let raw = [e22.as_str(), e23.as_str(), e24.as_str()];

    let verdict = poll_loop_verdict(&raw)
        .expect("advancing poll window must produce a pre-computed verdict");
    assert!(
        !verdict.stuck,
        "advancing ci_poll window must NOT be judged stuck; reason: {}",
        verdict.reason
    );
    assert!(
        verdict.ok,
        "advancing ci_poll window must be judged ok; reason: {}",
        verdict.reason
    );
    assert!(
        verdict.reason.contains("22") && verdict.reason.contains("24"),
        "reason must cite the iteration range (22→24); got: {}",
        verdict.reason
    );
}

/// Stalled poll-loop window: ci_poll events present but iteration NOT
/// advancing — genuine hang, must still escalate through the normal kill path.
/// (monitoring.md ## Watchdog — distinct-payload kill gate stays as backstop)
#[test]
fn poll_loop_stalled_is_stuck() {
    // Same iteration repeated three times — ci_poll loop stuck at 24.
    let e1 = make_ci_poll_event(24, "pending");
    let e2 = make_ci_poll_event(24, "pending");
    let e3 = make_ci_poll_event(24, "pending");
    let raw = [e1.as_str(), e2.as_str(), e3.as_str()];

    let verdict = poll_loop_verdict(&raw)
        .expect("stalled poll window must produce a pre-computed verdict");
    assert!(
        verdict.stuck,
        "stalled ci_poll window must be judged stuck; reason: {}",
        verdict.reason
    );
    assert!(
        !verdict.ok,
        "stalled ci_poll window must NOT be judged ok; reason: {}",
        verdict.reason
    );
    assert!(
        verdict.reason.contains("24"),
        "reason must cite the stuck iteration; got: {}",
        verdict.reason
    );
}

/// A non-poll evidence window (no ci_poll events) returns None so the normal
/// LLM judgment path applies unchanged.
#[test]
fn non_poll_window_yields_none() {
    let bash_event = serde_json::json!({
        "at": "2026-06-12T10:00:00Z",
        "type": "event",
        "payload": { "claude": {
            "type": "assistant",
            "message": {
                "role": "assistant",
                "content": [{ "type": "tool_use", "name": "Bash", "id": "toolu_01X",
                    "input": { "command": "rg foo" } }]
            }
        }}
    })
    .to_string();
    let raw = [bash_event.as_str()];

    let result = poll_loop_verdict(&raw);
    assert!(
        result.is_none(),
        "non-poll window must return None (LLM judgment applies); got stuck={:?}",
        result.map(|j| j.stuck)
    );
}

/// The consecutive-stuck counter MUST increment on each refusal-silent tick
/// so the kill path escalates after stuck_threshold ticks (the whole point
/// of the fix — replaces the 18-minute wall-clock wait). Tests the
/// `update_stuck_count` wiring that judge_row calls in the refusal path.
#[test]
fn silent_path_refusal_stuck_counter_increments_each_tick() {
    let mut counts: HashMap<String, u32> = HashMap::new();
    let agent = "agt_zombie";

    // First refusal-silent tick: counter starts at 1.
    let c1 = watchdog_stuck_count_after_update(&mut counts, agent, true);
    assert_eq!(c1, 1, "first refusal-silent tick: counter must be 1");

    // Second tick: still refusal-silent, counter reaches 2.
    let c2 = watchdog_stuck_count_after_update(&mut counts, agent, true);
    assert_eq!(c2, 2, "second refusal-silent tick: counter must be 2");

    // Third tick: reaches stuck_threshold=3 (default), kill would fire.
    let c3 = watchdog_stuck_count_after_update(&mut counts, agent, true);
    assert_eq!(
        c3, 3,
        "third refusal-silent tick: counter must be 3 (default threshold)"
    );

    // An ok=true verdict (agent recovered) resets the counter to 0.
    let c_reset = watchdog_stuck_count_after_update(&mut counts, agent, false);
    assert_eq!(c_reset, 0, "ok verdict must reset counter to 0");
    assert!(
        !counts.contains_key(agent),
        "ok verdict must remove the counter entry from the map"
    );
}
