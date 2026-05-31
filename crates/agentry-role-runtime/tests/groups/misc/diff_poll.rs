//! Tests for `poll_diff_until_nonempty` — the reviewer-claude diff retry that
//! absorbs the #710 worktree-settling race (reviewer-claude reads the review
//! diff before the shared brief worktree's HEAD has settled onto the committed
//! branch, getting a transient empty diff and bailing in ~16s).

use std::cell::Cell;
use std::time::Duration;

use agentry_role_runtime::git_diff::{poll_diff_until_nonempty, DiffPollOutcome};

#[test]
fn first_attempt_nonempty_returns_found_on_attempt_1() {
    let (diff, outcome) =
        poll_diff_until_nonempty(|| Ok("+ change".to_string()), 7, Duration::from_millis(0))
            .expect("ok");
    assert_eq!(diff, "+ change");
    assert_eq!(
        outcome,
        DiffPollOutcome::Found {
            bytes: 8,
            attempts: 1
        }
    );
}

#[test]
fn empty_then_nonempty_returns_found_on_later_attempt() {
    // First two reads see the unsettled (empty) worktree; the third sees the
    // committed diff — the #710 race resolving.
    let calls = Cell::new(0u32);
    let (diff, outcome) = poll_diff_until_nonempty(
        || {
            let n = calls.get() + 1;
            calls.set(n);
            Ok(if n < 3 {
                String::new()
            } else {
                "+ settled".to_string()
            })
        },
        7,
        Duration::from_millis(0),
    )
    .expect("ok");
    assert_eq!(diff, "+ settled");
    assert_eq!(
        outcome,
        DiffPollOutcome::Found {
            bytes: 9,
            attempts: 3
        }
    );
}

#[test]
fn always_empty_returns_empty_after_retries_with_full_attempt_count() {
    let calls = Cell::new(0u32);
    let (diff, outcome) = poll_diff_until_nonempty(
        || {
            calls.set(calls.get() + 1);
            Ok(String::new())
        },
        4,
        Duration::from_millis(0),
    )
    .expect("ok");
    assert_eq!(diff, "");
    assert_eq!(outcome, DiffPollOutcome::EmptyAfterRetries { attempts: 4 });
    // Exactly max_attempts fetches — no extra read after the budget is spent.
    assert_eq!(calls.get(), 4);
}

#[test]
fn fetch_error_short_circuits_immediately() {
    let calls = Cell::new(0u32);
    let result = poll_diff_until_nonempty(
        || {
            calls.set(calls.get() + 1);
            Err("git diff exploded".to_string())
        },
        7,
        Duration::from_millis(0),
    );
    assert_eq!(result, Err("git diff exploded".to_string()));
    // A fetch error must NOT be retried — it is distinct from an empty diff.
    assert_eq!(calls.get(), 1);
}
