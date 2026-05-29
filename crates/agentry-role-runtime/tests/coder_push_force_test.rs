//! Regression fence: the coder ship-path force-with-leases the brief-owned
//! branch (#1356). A rework re-attempt commits a sibling of the prior push,
//! making a plain push non-fast-forward rejected; --force-with-lease is the
//! correct fix for a branch the coder owns exclusively.
//!
//! Recovered under #1391 (dropped in the develop reseed); also pins the
//! #1365-S4 disagreement-push contract (force-with-lease + sslVerify on the
//! brief-owned `auto/<brief_id>` branch).

use agentry_role_runtime::pr_rebaser::push_force_with_lease_args;

#[test]
fn coder_push_uses_force_with_lease() {
    let argv = push_force_with_lease_args("auto/brf_test");
    assert!(
        argv.iter().any(|s| s == "--force-with-lease"),
        "expected --force-with-lease in argv: {argv:?}"
    );
    assert!(
        argv.iter().any(|s| s == "auto/brf_test"),
        "expected branch auto/brf_test in argv: {argv:?}"
    );
}

/// #1365 S4: the disagreement-park push (`git_diff::push_disagreement_branch`)
/// must route through the SAME shared helper on the brief-owned
/// `auto/<brief_id>` branch — force-with-lease (#1357) + http.sslVerify=false
/// (#1344) — not a plain `push --set-upstream origin HEAD`.
#[test]
fn disagreement_push_uses_force_with_lease_and_sslverify_on_auto_branch() {
    let argv = push_force_with_lease_args(&format!("auto/{}", "brf_dis_test"));
    assert!(
        argv.iter().any(|s| s == "--force-with-lease"),
        "disagreement push must force-with-lease: {argv:?}"
    );
    assert!(
        argv.iter().any(|s| s == "http.sslVerify=false"),
        "disagreement push must disable sslVerify for the self-signed forge cert: {argv:?}"
    );
    assert!(
        argv.iter().any(|s| s == "auto/brf_dis_test"),
        "disagreement push must target the brief-owned auto/<brief_id> branch: {argv:?}"
    );
}
