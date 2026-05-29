//! Seam — ci-watcher red-CI finding message (observed failure 2026-05-29).
//!
//! When CI is red, the watcher emits a `rework_needed` finding. If the
//! commit-status API enumerated failing check contexts, the message must
//! name them. If it did NOT (empty list), the message must SAY SO — the CI
//! is red but no failing context was readable (the failing check reports via
//! the Actions checks API, or errored before attaching a context). The old
//! code pushed the opaque `(no context)`, which is exactly what the
//! 2026-05-29 canary surfaced: `CI red on failing checks: [(no context)]`
//! told the operator nothing. RED→GREEN proof the message now names the zone.
//!
//! Pure peer test of the lib helper (no HTTP, no Redis).

use agentry_role_runtime::ci_watcher_runner::ci_red_finding_message;

#[test]
fn names_failing_contexts_when_enumerable() {
    let msg = ci_red_finding_message(
        "failure",
        &["Arch / graph-specs".to_string(), "CI / test".to_string()],
    );
    assert!(
        msg.contains("Arch / graph-specs"),
        "must name the check: {msg}"
    );
    assert!(msg.contains("CI / test"), "must name the check: {msg}");
    assert!(
        !msg.to_lowercase().contains("no failing check context"),
        "the enumerable branch must not claim contexts were unreadable: {msg}"
    );
}

#[test]
fn explains_unenumerable_context_instead_of_opaque_marker() {
    let msg = ci_red_finding_message("failure", &[]);
    assert!(
        !msg.contains("(no context)"),
        "must NOT regress to the opaque `(no context)` marker: {msg}"
    );
    assert!(
        msg.to_lowercase().contains("no failing check context"),
        "must name the unenumerable-context failure zone: {msg}"
    );
    assert!(
        msg.contains("failure"),
        "must include the CI state for the operator: {msg}"
    );
    let lower = msg.to_lowercase();
    assert!(
        lower.contains("actions checks api") || lower.contains("checks tab"),
        "must point the operator at where to look (Actions checks API / PR checks tab): {msg}"
    );
}

#[test]
fn error_state_is_also_carried_in_the_unenumerable_message() {
    let msg = ci_red_finding_message("error", &[]);
    assert!(
        msg.contains("error"),
        "must carry the `error` state too: {msg}"
    );
}

#[test]
fn blank_only_contexts_are_treated_as_unenumerable() {
    // A `state=failure` status with `context=""` (or whitespace) must NOT
    // emit the near-opaque `CI red on failing checks: []` — blanks count as
    // unenumerable, same as an empty list.
    let msg = ci_red_finding_message("failure", &["".to_string(), "   ".to_string()]);
    assert!(
        msg.to_lowercase().contains("no failing check context"),
        "blank contexts must route to the unenumerable message: {msg}"
    );
    assert!(
        !msg.contains("[]"),
        "must not emit an empty bracketed check list: {msg}"
    );
}
