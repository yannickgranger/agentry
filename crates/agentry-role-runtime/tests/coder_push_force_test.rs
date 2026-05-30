//! Regression fence on the shared brief-branch push argv.
//!
//! Both the v1+ ship handoff (`git_diff::commit_and_push_v1`, #1392) and the
//! disagreement-park push (`git_diff::push_disagreement_branch`, #1365 S4)
//! route through `push_brief_auto_branch`, which publishes the current commit
//! to the brief-owned branch via a `HEAD:auto/<brief_id>` refspec with
//! `--force-with-lease` (#1356/#1357 — a rework re-attempt is a
//! non-fast-forward sibling) + `http.sslVerify=false` (#1344 — agency.lab's
//! self-signed cert). This pins the argv shape the helper produces; the
//! end-to-end push target landing on origin is exercised against local bare
//! origins in `git_remote_bus_test` (ship path) and `coder_disagreement_commit_test`
//! (disagreement path).

use agentry_role_runtime::pr_rebaser::push_force_with_lease_args;

/// Production (`push_brief_auto_branch`) pushes HEAD to the remote auto branch,
/// so the refspec it hands `push_force_with_lease_args` is `HEAD:auto/<brief_id>`
/// — NOT a bare `auto/<brief_id>` (which would require a local branch of that
/// name the coder is not checked out onto).
#[test]
fn brief_branch_push_force_with_leases_the_head_refspec() {
    let argv = push_force_with_lease_args("HEAD:auto/brf_test");
    assert!(
        argv.iter().any(|s| s == "--force-with-lease"),
        "ship/disagreement push must force-with-lease: {argv:?}"
    );
    assert!(
        argv.iter().any(|s| s == "HEAD:auto/brf_test"),
        "must push HEAD to the brief-owned auto/<brief_id> branch: {argv:?}"
    );
}

/// The same shared push must disable sslVerify for the self-signed forge cert
/// (#1344) — not a plain `push --set-upstream origin HEAD`.
#[test]
fn brief_branch_push_disables_sslverify() {
    let argv = push_force_with_lease_args("HEAD:auto/brf_dis_test");
    assert!(
        argv.iter().any(|s| s == "http.sslVerify=false"),
        "brief-branch push must disable sslVerify for the self-signed forge cert: {argv:?}"
    );
    assert!(
        argv.iter().any(|s| s == "HEAD:auto/brf_dis_test"),
        "must push HEAD to the brief-owned auto/<brief_id> branch: {argv:?}"
    );
}
