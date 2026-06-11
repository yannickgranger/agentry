//! Regression tests for [`orchestrator_runtime::daemon::format_failure_detail`]
//! (issues #1176, #1189 — daemon-side surfacing of runner-emitted
//! `cause:<slug>` strings into the operator-visible terminal `:state`
//! `team_failure_detail` field).
//!
//! Pure-function tests; no Redis, no fixtures. Locked here so the
//! wire-form failure-detail string the operator sees on the brief's
//! terminal state is stable — any change to the format silently breaks
//! log-grep, dashboards, and any downstream classifier that pattern-
//! matches on the historical `<role> verdict=Failed` shape.

use orchestrator_runtime::brief_execution_driver::format_failure_detail;
use orchestrator_types::role::RoleName;
use orchestrator_types::RoleRef;

fn role(name: &str) -> RoleRef {
    RoleRef {
        name: RoleName(name.to_string()),
        version: 1,
    }
}

#[test]
fn format_failure_detail_with_cause_reason_appends_reason() {
    // The runner emits `DoneReason { cause: "git_push_failed", ... }`;
    // spawner::compute_verdict prefixes onto Verdict.reason as
    // `cause:git_push_failed`. The formatter must surface that slug
    // alongside the role name so the operator's `:state` view carries
    // the diagnostic without needing to grep the trace stream.
    let detail = format_failure_detail(&role("pr-rebaser-agentry"), Some("cause:git_push_failed"));
    assert_eq!(
        detail,
        "pr-rebaser-agentry verdict=Failed reason=cause:git_push_failed"
    );
}

#[test]
fn format_failure_detail_with_no_reason_keeps_historical_shape() {
    // Legacy runners and substrate-level failures (no DoneReason set)
    // produce verdict.reason = None. The formatter must fall back to
    // the historical bare `<role> verdict=Failed` shape so existing
    // log-grep / pattern-matching callers stay unbroken.
    let detail = format_failure_detail(&role("reviewer-claude-agentry"), None);
    assert_eq!(detail, "reviewer-claude-agentry verdict=Failed");
}

#[test]
fn format_failure_detail_with_empty_reason_falls_back_to_historical_shape() {
    // An empty-string reason carries no diagnostic — treat as if
    // verdict.reason were None rather than emitting the misleading
    // `... reason=` trailing the role name.
    let detail = format_failure_detail(&role("ci-watcher-agentry"), Some(""));
    assert_eq!(detail, "ci-watcher-agentry verdict=Failed");
}

#[test]
fn format_failure_detail_does_not_strip_cause_prefix() {
    // The `cause:` prefix on the reason is spawner-applied (see
    // `spawner::compute_verdict` line 1232). Surfacing it verbatim
    // lets operators distinguish "runner emitted DoneReason.cause" (has
    // `cause:` prefix) from "daemon synthesised a reason"
    // (e.g. wall-clock timeout: `"wall-clock budget exceeded"`).
    let detail = format_failure_detail(
        &role("coder-claude-agentry"),
        Some("cause:self_review_disagreed"),
    );
    assert!(
        detail.contains("cause:self_review_disagreed"),
        "formatter must surface the `cause:` prefix verbatim; got: {detail}"
    );
}

#[test]
fn format_failure_detail_surfaces_non_cause_reasons() {
    // Some daemon-synthesised reasons (timeout, permit violation) don't
    // carry a `cause:` prefix — they're free-text. No-done-event reasons
    // now use `cause:no_done_event <prose>` (INV-JudgeNoDoneEventRespawnOnce).
    // The formatter must surface all of them; the diagnostic value is
    // identical to the operator.
    let detail = format_failure_detail(
        &role("ac-verifier-grok-agentry"),
        Some("wall-clock budget exceeded"),
    );
    assert_eq!(
        detail,
        "ac-verifier-grok-agentry verdict=Failed reason=wall-clock budget exceeded"
    );
}
