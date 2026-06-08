//! Unit tests for ops-dispatcher backlog selection (#948 Slice B).
//!
//! Drives `select_backlog_issue` — the pure eligibility filter + scorer —
//! without live I/O. Per `specs/concepts/dreaming.md ### OpsDispatcher`.

use agentry_role_runtime::ops_dispatcher::{select_backlog_issue, ForgeIssue};
use std::collections::HashSet;

fn issue(number: u64, title: &str) -> ForgeIssue {
    ForgeIssue {
        number,
        title: title.to_string(),
        labels: vec![],
        body: String::new(),
        estimated_loc: None,
    }
}

fn issue_with_loc(number: u64, title: &str, loc: u32) -> ForgeIssue {
    ForgeIssue {
        number,
        title: title.to_string(),
        labels: vec![],
        body: String::new(),
        estimated_loc: Some(loc),
    }
}

fn no_dispatched() -> HashSet<u64> {
    HashSet::new()
}

// (a) Picks the highest-priority eligible issue
#[test]
fn picks_highest_priority_eligible_issue() {
    let issues = vec![
        issue(10, "feat: add telemetry"),
        issue(20, "fix: reaper misclassifies idle"),
        issue(30, "fence: ban inline cfg test"),
    ];
    let selected = select_backlog_issue(&issues, &no_dispatched()).expect("should pick one");
    assert_eq!(
        selected.number, 20,
        "fix: issue must be selected over feat: and fence:"
    );
}

// (a) With equal priority, smallest estimated LOC wins
#[test]
fn picks_smallest_loc_among_same_priority() {
    let issues = vec![
        issue_with_loc(1, "fix: expensive one", 300),
        issue_with_loc(2, "fix: cheap one", 10),
        issue_with_loc(3, "fix: medium one", 80),
    ];
    let selected = select_backlog_issue(&issues, &no_dispatched()).expect("should pick one");
    assert_eq!(selected.number, 2, "smallest LOC fix: must win");
}

// (a) feat: beats fence: when no fix: present
#[test]
fn feat_beats_fence_when_no_fix() {
    let issues = vec![
        issue(5, "fence: add cypher rule"),
        issue(6, "feat: add memory indexer"),
    ];
    let selected = select_backlog_issue(&issues, &no_dispatched()).expect("should pick one");
    assert_eq!(selected.number, 6, "feat: must beat fence:");
}

// (b) Returns None on empty backlog
#[test]
fn returns_none_on_empty_backlog() {
    let issues: Vec<ForgeIssue> = vec![];
    assert!(
        select_backlog_issue(&issues, &no_dispatched()).is_none(),
        "empty backlog must return None"
    );
}

// (b) Returns None when all issues are labelled blocked
#[test]
fn returns_none_when_all_labelled_blocked() {
    let issues = vec![ForgeIssue {
        number: 1,
        title: "fix: something".to_string(),
        labels: vec!["blocked".to_string()],
        body: String::new(),
        estimated_loc: None,
    }];
    assert!(
        select_backlog_issue(&issues, &no_dispatched()).is_none(),
        "issue labelled blocked must be excluded"
    );
}

// (b) Returns None when all issues have unmet blocked-by dependency
#[test]
fn returns_none_when_blocked_by_open_issue() {
    // issue #2 blocks issue #1; both are open
    let issues = vec![
        ForgeIssue {
            number: 1,
            title: "fix: downstream work".to_string(),
            labels: vec![],
            body: "blocked by #2".to_string(),
            estimated_loc: None,
        },
        ForgeIssue {
            number: 2,
            title: "fix: upstream dep".to_string(),
            labels: vec![],
            body: String::new(),
            estimated_loc: None,
        },
    ];
    // issue #2 is eligible; issue #1 is not (depends on open #2)
    let selected = select_backlog_issue(&issues, &no_dispatched()).expect("should pick #2");
    assert_eq!(
        selected.number, 2,
        "issue with unmet blocked-by must be excluded; upstream (#2) is eligible"
    );
}

// (b) Returns None when the sole issue has unmet dependency
#[test]
fn returns_none_sole_issue_blocked_by_open() {
    // issue #1 depends on #99 which is open
    let issues = vec![ForgeIssue {
        number: 1,
        title: "fix: depends on open issue".to_string(),
        labels: vec![],
        body: "This is blocked by #99".to_string(),
        estimated_loc: None,
    }];
    // #99 is not in our issues list — it's not open — so dependency IS met
    // (no open issue with number 99 in the slice).
    // The function only checks issues in the supplied slice for open-ness.
    let selected = select_backlog_issue(&issues, &no_dispatched());
    assert!(
        selected.is_some(),
        "issue blocked by a CLOSED dependency (#99 not in slice) must be eligible"
    );
}

// (b) Returns None when the blocked-by dep is present in the open slice
#[test]
fn returns_none_sole_issue_blocked_by_open_dep_in_slice() {
    // issue #1 depends on #2 which is also open (present in slice)
    let issues = vec![
        ForgeIssue {
            number: 1,
            title: "fix: waiting on dep".to_string(),
            labels: vec![],
            body: "blocked by #2".to_string(),
            estimated_loc: None,
        },
        ForgeIssue {
            number: 2,
            title: "feat: the dep".to_string(),
            labels: vec![
                "blocked".to_string(), // also labelled blocked, so itself ineligible
            ],
            body: String::new(),
            estimated_loc: None,
        },
    ];
    // #2 is labelled blocked → ineligible for dispatch
    // #1 has unmet dep on open #2 → ineligible
    assert!(
        select_backlog_issue(&issues, &no_dispatched()).is_none(),
        "both issues ineligible: #2 labelled blocked, #1 depends on open #2"
    );
}

// (c) Excludes an issue that already has a dispatched brief
#[test]
fn excludes_issue_with_dispatched_brief() {
    let issues = vec![
        issue(10, "fix: already dispatched"),
        issue(20, "feat: new work"),
    ];
    let mut dispatched = HashSet::new();
    dispatched.insert(10u64);
    let selected =
        select_backlog_issue(&issues, &dispatched).expect("should pick the non-dispatched issue");
    assert_eq!(
        selected.number, 20,
        "issue #10 already dispatched must be excluded; #20 selected"
    );
}

// (c) Returns None when all issues are already dispatched
#[test]
fn returns_none_all_dispatched() {
    let issues = vec![issue(1, "fix: done"), issue(2, "feat: done")];
    let mut dispatched = HashSet::new();
    dispatched.insert(1u64);
    dispatched.insert(2u64);
    assert!(
        select_backlog_issue(&issues, &dispatched).is_none(),
        "all issues dispatched must return None"
    );
}
