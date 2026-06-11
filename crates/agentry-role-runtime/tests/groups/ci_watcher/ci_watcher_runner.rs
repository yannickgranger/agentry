//! Tests for the ci-watcher-runner pure helpers (EPIC #161 Wave 2). The
//! workspace's `arch-ban-inline-cfg-test-in-src.cypher` rule (PR #295)
//! forbids inline `#[cfg(test)] mod tests` blocks in `src/`, so this is
//! a separate test-crate file (mirrors `coder_helpers_test.rs`).

use agentry_role_runtime::ci_watcher_runner::{
    all_failing_contexts, build_rebaser_child_brief, classify_poll_exhaust, drive_poll_loop,
    find_shipper_message, first_failing_context, has_parent_brief, rand_jitter,
    resolve_host_workspace, run_merge_retry_loop, AttemptResult, MergeRetryOutcome,
    PollExhaustOutcome,
};
use serde_json::json;

#[test]
fn resolve_host_workspace_returns_injected_path() {
    let bundle = json!({
        "brief": {
            "payload": {
                "host_workspace": "/home/yg/.local/share/agentry/work/briefs/brf_x"
            }
        }
    });
    assert_eq!(
        resolve_host_workspace(&bundle),
        Ok("/home/yg/.local/share/agentry/work/briefs/brf_x".to_string()),
    );
}

#[test]
fn resolve_host_workspace_errs_when_absent() {
    let bundle = json!({"brief": {"payload": {}}});
    assert_eq!(
        resolve_host_workspace(&bundle),
        Err("host_workspace_missing_in_bundle".to_string()),
    );
}

#[test]
fn resolve_host_workspace_errs_on_empty_string() {
    let bundle = json!({"brief": {"payload": {"host_workspace": ""}}});
    assert_eq!(
        resolve_host_workspace(&bundle),
        Err("host_workspace_missing_in_bundle".to_string()),
    );
}

#[test]
fn find_shipper_message_returns_last_when_multiple() {
    let messages = [
        json!({"from": "coder-claude-agentry", "payload": {"x": 0}}),
        json!({"from": "shipper-agentry", "payload": {"pr_number": 1, "head_sha": "aaa"}}),
        json!({"from": "reviewer-claude-agentry", "payload": {"y": 0}}),
        json!({"from": "shipper-agentry", "payload": {"pr_number": 2, "head_sha": "bbb"}}),
    ];
    let last = find_shipper_message(&messages).expect("shipper message present");
    assert_eq!(last.pointer("/payload/pr_number"), Some(&json!(2)));
    assert_eq!(
        last.pointer("/payload/head_sha").and_then(|v| v.as_str()),
        Some("bbb"),
    );
}

#[test]
fn find_shipper_message_returns_none_when_absent() {
    let messages = [
        json!({"from": "coder-claude-agentry", "payload": {}}),
        json!({"from": "reviewer-claude-agentry", "payload": {}}),
    ];
    assert!(find_shipper_message(&messages).is_none());
}

#[test]
fn find_shipper_message_returns_none_on_empty() {
    let messages: Vec<serde_json::Value> = Vec::new();
    assert!(find_shipper_message(&messages).is_none());
}

#[test]
fn first_failing_context_returns_first_failure() {
    // Per-entry field is `status` — the real Gitea schema (verified 2026-06-11).
    let statuses = [
        json!({"status": "success", "context": "fmt"}),
        json!({"status": "failure", "context": "test-suite"}),
        json!({"status": "error", "context": "build"}),
    ];
    assert_eq!(
        first_failing_context(&statuses),
        Some("test-suite".to_string()),
    );
}

#[test]
fn first_failing_context_returns_first_error_when_no_failure() {
    let statuses = [
        json!({"status": "success", "context": "fmt"}),
        json!({"status": "error", "context": "build"}),
    ];
    assert_eq!(first_failing_context(&statuses), Some("build".to_string()));
}

#[test]
fn first_failing_context_returns_none_on_empty() {
    let statuses: Vec<serde_json::Value> = Vec::new();
    assert!(first_failing_context(&statuses).is_none());
}

#[test]
fn first_failing_context_returns_none_when_all_green() {
    let statuses = [
        json!({"status": "success", "context": "fmt"}),
        json!({"status": "success", "context": "build"}),
    ];
    assert!(first_failing_context(&statuses).is_none());
}

#[test]
fn first_failing_context_returns_none_when_context_missing() {
    let statuses = [json!({"status": "failure"})];
    assert!(first_failing_context(&statuses).is_none());
}

#[test]
fn first_failing_context_accepts_legacy_state_field() {
    // Fallback: entries using `state` (not `status`) are still recognised.
    let statuses = [
        json!({"state": "success", "context": "fmt"}),
        json!({"state": "failure", "context": "legacy-check"}),
    ];
    assert_eq!(
        first_failing_context(&statuses),
        Some("legacy-check".to_string()),
    );
}

#[test]
fn all_failing_contexts_collects_failure_and_error_in_order() {
    // Per-entry field is `status` — the real Gitea schema (verified 2026-06-11).
    let statuses = [
        json!({"status": "success", "context": "fmt"}),
        json!({"status": "failure", "context": "Public API Freeze"}),
        json!({"status": "error", "context": "clippy"}),
    ];
    assert_eq!(
        all_failing_contexts(&statuses),
        vec!["Public API Freeze".to_string(), "clippy".to_string()],
    );
}

#[test]
fn all_failing_contexts_returns_empty_on_empty_input() {
    let statuses: Vec<serde_json::Value> = Vec::new();
    assert!(all_failing_contexts(&statuses).is_empty());
}

#[test]
fn all_failing_contexts_returns_empty_when_all_green() {
    let statuses = [
        json!({"status": "success", "context": "fmt"}),
        json!({"status": "success", "context": "build"}),
        json!({"status": "success", "context": "clippy"}),
    ];
    assert!(all_failing_contexts(&statuses).is_empty());
}

#[test]
fn rand_jitter_in_range_0_9() {
    for _ in 0..100 {
        let j = rand_jitter();
        assert!(j <= 9, "jitter {j} outside 0..=9");
    }
}

// ---------- merge-retry outcome tests ----------
//
// These exercise the pure decision shape `merge_with_retry` is built on:
// the binary maps `MergeRetryOutcome::ExhaustedTransient` to the
// chain-trigger path (Shipped verdict + pr_rebaser brief), and
// `NonTransientFail` to the Failed verdict — the asymmetry that keeps
// real merge errors loud while routing the dominant 405/409 race to
// pr-rebaser-agentry instead of leaving the workspace stranded.

#[test]
fn merge_retry_persistent_405_chain_triggers_rebaser() {
    let outcome = run_merge_retry_loop(
        3,
        |_attempt| AttemptResult::Ok("405".into(), "merge conflict".into()),
        |_, _, _| {},
    );
    match outcome {
        MergeRetryOutcome::ExhaustedTransient { code, detail } => {
            assert_eq!(code, "405");
            assert_eq!(detail, "merge conflict");
        }
        other => panic!("expected ExhaustedTransient on persistent 405, got {other:?}"),
    }
}

#[test]
fn merge_retry_persistent_409_chain_triggers_rebaser() {
    let outcome = run_merge_retry_loop(
        2,
        |_attempt| AttemptResult::Ok("409".into(), "develop advanced".into()),
        |_, _, _| {},
    );
    assert!(matches!(
        outcome,
        MergeRetryOutcome::ExhaustedTransient { .. }
    ));
}

#[test]
fn merge_retry_first_attempt_200_ships() {
    let outcome = run_merge_retry_loop(
        6,
        |_attempt| AttemptResult::Ok("200".into(), String::new()),
        |_, _, _| panic!("on_transient must not fire on a 200"),
    );
    assert_eq!(outcome, MergeRetryOutcome::Merged { attempt: 1 });
}

#[test]
fn merge_retry_204_ships() {
    let outcome = run_merge_retry_loop(
        6,
        |_attempt| AttemptResult::Ok("204".into(), String::new()),
        |_, _, _| {},
    );
    assert_eq!(outcome, MergeRetryOutcome::Merged { attempt: 1 });
}

#[test]
fn merge_retry_405_then_200_ships_with_correct_attempt() {
    let mut transient_calls = 0u32;
    let outcome = run_merge_retry_loop(
        4,
        |attempt| {
            if attempt < 3 {
                AttemptResult::Ok("405".into(), "race".into())
            } else {
                AttemptResult::Ok("200".into(), String::new())
            }
        },
        |_, _, _| transient_calls += 1,
    );
    assert_eq!(outcome, MergeRetryOutcome::Merged { attempt: 3 });
    assert_eq!(transient_calls, 2);
}

#[test]
fn merge_retry_non_transient_500_emits_failed() {
    let outcome = run_merge_retry_loop(
        6,
        |_attempt| AttemptResult::Ok("500".into(), "internal server error".into()),
        |_, _, _| panic!("on_transient must not fire on a non-transient code"),
    );
    match outcome {
        MergeRetryOutcome::NonTransientFail {
            code,
            detail,
            attempt,
        } => {
            assert_eq!(code, "500");
            assert_eq!(detail, "internal server error");
            assert_eq!(attempt, 1);
        }
        other => panic!("expected NonTransientFail on 500, got {other:?}"),
    }
}

#[test]
fn merge_retry_persistent_spawn_error_chain_triggers() {
    let outcome = run_merge_retry_loop(
        2,
        |_attempt| AttemptResult::Err("curl: connection refused".into()),
        |_, _, _| {},
    );
    match outcome {
        MergeRetryOutcome::ExhaustedTransient { code, detail } => {
            assert_eq!(code, "(spawn-error)");
            assert_eq!(detail, "curl: connection refused");
        }
        other => panic!("expected ExhaustedTransient on persistent spawn error, got {other:?}"),
    }
}

// ---------- rebaser child brief shape tests (#1799) ----------
//
// Regression pin: the synthesized child brief must carry NO `budget` /
// `max_wall_seconds` field so the daemon applies DEFAULT_WALL_CLOCK_SECONDS
// (2400). Hardcoding 600 s killed two converging rebaser children
// (brf_rebaser_brf_work_1820_fail_segment_capture_v1_pr1832 and
// brf_rebaser brf_work_1786_complexity_w2_r7_v1).

#[test]
fn rebaser_child_brief_carries_no_budget_field() {
    let brief = build_rebaser_child_brief(
        "brf_work_1799",
        1832,
        "auto/brf_work_1799_v1",
        "develop",
        "yg/agentry",
        "forge.example.com",
        "2026-06-11T12:00:00Z",
    );
    assert!(
        brief.get("budget").is_none(),
        "synthesized rebaser child brief must not carry a 'budget' field; \
         daemon DEFAULT_WALL_CLOCK_SECONDS (2400) applies when absent"
    );
}

#[test]
fn rebaser_child_brief_id_encodes_parent_and_pr() {
    let brief = build_rebaser_child_brief(
        "brf_work_1799",
        1832,
        "auto/brf_work_1799_v1",
        "develop",
        "yg/agentry",
        "forge.example.com",
        "2026-06-11T12:00:00Z",
    );
    assert_eq!(
        brief.pointer("/id").and_then(|v| v.as_str()),
        Some("brf_rebaser_brf_work_1799_pr1832"),
    );
}

// ---------- find_shipper_message rebaser-handoff tests (#1799 R3) ----------
//
// After R3 the rebaser emits the SAME handoff payload shape as the shipper;
// find_shipper_message must locate it via the same lookup so the downstream
// ci-watcher in the rebaser topology needs no new code paths.

#[test]
fn find_shipper_message_accepts_pr_rebaser_agentry_message() {
    let messages = [
        json!({"from": "coder-claude-agentry", "payload": {"x": 0}}),
        json!({"from": "pr-rebaser-agentry", "payload": {
            "pr_number": 99,
            "pr_url": "https://agency.lab:3000/yg/agentry/pulls/99",
            "head_sha": "cafe1234"
        }}),
    ];
    let msg = find_shipper_message(&messages).expect("rebaser handoff message must be found");
    assert_eq!(msg.pointer("/payload/pr_number"), Some(&json!(99)));
    assert_eq!(
        msg.pointer("/payload/head_sha").and_then(|v| v.as_str()),
        Some("cafe1234"),
    );
}

#[test]
fn find_shipper_message_prefers_last_when_shipper_and_rebaser_both_present() {
    // rfind semantics: the LAST matching message wins. In practice a rebaser
    // topology only has a rebaser message, but if both appear the later one
    // (rebaser, which ran after the shipper) should win.
    let messages = [
        json!({"from": "shipper-agentry", "payload": {"pr_number": 1, "head_sha": "aaa"}}),
        json!({"from": "pr-rebaser-agentry", "payload": {"pr_number": 2, "head_sha": "bbb"}}),
    ];
    let msg = find_shipper_message(&messages).expect("message present");
    assert_eq!(
        msg.pointer("/payload/pr_number"),
        Some(&json!(2)),
        "last matching message (rebaser) must win"
    );
}

// ---------- has_parent_brief / single-shot bound tests (#1799 R3) ----------
//
// The single-shot discriminator is the brief's parent_brief field. A watcher
// running inside a rebaser topology sees parent_brief set in its bundle and
// must NOT chain-trigger a second rebaser (agent_contract.md ## RebaseOutcome).

#[test]
fn has_parent_brief_returns_true_when_field_is_set() {
    let bundle = json!({
        "brief": {
            "id": "brf_rebaser_brf_work_1799_pr99",
            "parent_brief": "brf_work_1799_v1",
        }
    });
    assert!(
        has_parent_brief(&bundle),
        "bundle with non-empty parent_brief must return true"
    );
}

#[test]
fn has_parent_brief_returns_false_when_field_is_absent() {
    let bundle = json!({"brief": {"id": "brf_work_1799_v1"}});
    assert!(
        !has_parent_brief(&bundle),
        "bundle without parent_brief must return false"
    );
}

#[test]
fn has_parent_brief_returns_false_when_field_is_empty_string() {
    let bundle = json!({"brief": {"id": "brf_work_1799_v1", "parent_brief": ""}});
    assert!(
        !has_parent_brief(&bundle),
        "empty parent_brief string must be treated as absent"
    );
}

#[test]
fn has_parent_brief_returns_false_on_empty_bundle() {
    let bundle = json!({});
    assert!(!has_parent_brief(&bundle));
}

// ---------- poll-exhaust classification tests (#1212) ----------

#[test]
fn classify_poll_exhaust_pending_state_returns_pending() {
    assert_eq!(
        classify_poll_exhaust(Some("pending")),
        PollExhaustOutcome::Pending
    );
}

#[test]
fn classify_poll_exhaust_unknown_state_returns_pending() {
    assert_eq!(
        classify_poll_exhaust(Some("unknown")),
        PollExhaustOutcome::Pending
    );
}

#[test]
fn classify_poll_exhaust_empty_state_returns_pending() {
    assert_eq!(classify_poll_exhaust(Some("")), PollExhaustOutcome::Pending);
}

#[test]
fn classify_poll_exhaust_none_returns_unreachable() {
    assert_eq!(classify_poll_exhaust(None), PollExhaustOutcome::Unreachable);
}

#[test]
fn classify_poll_exhaust_unexpected_state_returns_pending() {
    // Defensive default — dispatch_ci_state would have terminated on real
    // success/failure/error before the loop exhausted; any other value at
    // exhaust time is a transient classification.
    assert_eq!(
        classify_poll_exhaust(Some("something_else")),
        PollExhaustOutcome::Pending
    );
}

// ---------- poll-loop drive tests (#1212/#1349 — exercise the real run() loop logic) ----------

#[test]
fn drive_poll_loop_all_pending_exhausts_to_pending() {
    // Budget exhausted with every iteration observing "pending" → Pending.
    let r = drive_poll_loop(3, |_i| (false, Some("pending".to_string())));
    assert_eq!(r, Some(PollExhaustOutcome::Pending));
}

#[test]
fn drive_poll_loop_all_none_exhausts_to_unreachable() {
    // Budget exhausted with NO status GET ever succeeding (every iteration
    // returns None) → Unreachable.
    let r = drive_poll_loop(3, |_i| (false, None));
    assert_eq!(r, Some(PollExhaustOutcome::Unreachable));
}

#[test]
fn drive_poll_loop_preserves_last_state_through_transient_none() {
    // #1212 audit Bug B: a "pending" observation followed by a transient
    // HTTP-error iteration (None) must NOT downgrade to Unreachable — the
    // loop's `state.or(last_state)` accumulation preserves the prior pending.
    // Exercises the REAL production loop (not an inline Option::or).
    let mut calls = 0u32;
    let r = drive_poll_loop(2, |_i| {
        calls += 1;
        if calls == 1 {
            (false, Some("pending".to_string()))
        } else {
            (false, None)
        }
    });
    assert_eq!(
        r,
        Some(PollExhaustOutcome::Pending),
        "a transient None after a pending observation must stay Pending, not Unreachable"
    );
}

#[test]
fn drive_poll_loop_early_terminate_returns_none() {
    // A poll iteration that reports `terminated = true` (a real CI conclusion
    // already emitted its terminal `done`) stops the loop immediately — no
    // exhaustion classification, no second verdict.
    let mut calls = 0u32;
    let r = drive_poll_loop(10, |_i| {
        calls += 1;
        (true, Some("success".to_string()))
    });
    assert_eq!(r, None, "a terminated iteration stops the loop");
    assert_eq!(calls, 1, "loop must stop on the first terminated iteration");
}
