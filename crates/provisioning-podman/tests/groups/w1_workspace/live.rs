//! W1 workspace-population via `HostWorkspaceProbe` against a real git workspace
//! (Gate-4 reality). Gated on `#[ignore]` + env-injected config so the
//! workspace-wide `cargo test` compiles it but never runs it without a real
//! workspace. The workspace path, the expected sha, and the empty-dir path are all
//! env-injected — never hardcoded.
//!
//! Run with (Pass):
//! `AGENTRY_TEST_WORKSPACE=$PWD \
//!   AGENTRY_TEST_WORKSPACE_SHA=$(git -C $PWD rev-parse HEAD) \
//!   cargo test -p provisioning-podman --test w1_workspace -- --ignored`
//! and (Fail) additionally `AGENTRY_TEST_EMPTY_DIR=$(mktemp -d)`.

use provisioning::{run_w1, CheckOutcome};
use provisioning_podman::HostWorkspaceProbe;

#[tokio::test]
#[ignore = "requires a real git workspace; run with --ignored + AGENTRY_TEST_WORKSPACE[_SHA]"]
async fn populated_workspace_yields_w1_pass() {
    let (Ok(workspace), Ok(sha)) = (
        std::env::var("AGENTRY_TEST_WORKSPACE"),
        std::env::var("AGENTRY_TEST_WORKSPACE_SHA"),
    ) else {
        eprintln!("skipping: AGENTRY_TEST_WORKSPACE[_SHA] not set");
        return;
    };
    let check = run_w1(&HostWorkspaceProbe, &workspace, &sha).await;
    assert_eq!(check.id, "W1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
#[ignore = "requires an empty dir; run with --ignored + AGENTRY_TEST_EMPTY_DIR"]
async fn empty_dir_yields_w1_fail_the_boot_blocker() {
    let Ok(dir) = std::env::var("AGENTRY_TEST_EMPTY_DIR") else {
        eprintln!("skipping: AGENTRY_TEST_EMPTY_DIR not set");
        return;
    };
    // An empty / non-git dir is the boot blocker (Unpopulated -> Fail), regardless
    // of the declared sha.
    let check = run_w1(&HostWorkspaceProbe, &dir, "any-declared-sha").await;
    assert_eq!(check.id, "W1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
