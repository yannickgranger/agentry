//! Peer test for `coder_blocking_fence_findings` — the coder pre-commit belt's
//! filter (belt-and-suspenders fence enforcement).
//!
//! Invariant: real ra-query fence blockers (clones/complexity/unwraps/
//! callers-zero) are returned so the coder fixes them in-session, while the
//! `ra_query_unavailable` substrate signal and `Warn` findings are excluded —
//! tool-absence degrades open coder-side; the reviewer (rust-equipped) is the
//! suspenders that enforces everything.

use agentry_role_runtime::precommit_gate::coder_blocking_fence_findings;
use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

fn mech(severity: Severity, rule: &str, message: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some(rule.into()),
        },
        category: "fence".into(),
        message: message.into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

#[test]
fn keeps_real_blockers_excludes_unavailable_and_warns() {
    let findings = vec![
        mech(Severity::Blocker, "clone_in_loop", "clone in loop"),
        mech(Severity::Blocker, "ra_query_unavailable", "ra-query down"),
        mech(Severity::Warn, "callers_fence_skipped", "skipped"),
    ];
    let got = coder_blocking_fence_findings(&findings);
    assert_eq!(got.len(), 1, "only the real clone-in-loop blocker survives");
    assert_eq!(got[0].message, "clone in loop");
}

#[test]
fn empty_when_only_unavailable() {
    let findings = vec![mech(Severity::Blocker, "ra_query_unavailable", "down")];
    assert!(
        coder_blocking_fence_findings(&findings).is_empty(),
        "ra_query_unavailable alone degrades open (no coder block)"
    );
}

#[test]
fn empty_for_no_findings() {
    assert!(coder_blocking_fence_findings(&[]).is_empty());
}
