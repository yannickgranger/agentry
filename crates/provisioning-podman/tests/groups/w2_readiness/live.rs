//! W2 member-readiness via `MemberReadinessProbe` against a real HTTP endpoint
//! (Gate-4 reality). Gated on `#[ignore]` + env-injected config so the
//! workspace-wide `cargo test` compiles it but never runs it without a live
//! endpoint. The target `host:port` and the probe path are env-injected — never
//! hardcoded.
//!
//! Run with (e.g. against meili's health endpoint):
//! `AGENTRY_TEST_READY_TARGET=127.0.0.1:7700 AGENTRY_TEST_READY_PATH=/health \
//!   cargo test -p provisioning-podman --test w2_readiness -- --ignored`

use provisioning::{run_w2, CheckOutcome};
use provisioning_model::ContainerProbe;
use provisioning_podman::MemberReadinessProbe;

#[tokio::test]
#[ignore = "requires a live HTTP endpoint; run with --ignored + AGENTRY_TEST_READY_TARGET[_PATH]"]
async fn live_http_endpoint_yields_w2_pass() {
    let (Ok(target), Ok(path)) = (
        std::env::var("AGENTRY_TEST_READY_TARGET"),
        std::env::var("AGENTRY_TEST_READY_PATH"),
    ) else {
        eprintln!("skipping: AGENTRY_TEST_READY_TARGET[_PATH] not set");
        return;
    };
    let declared = ContainerProbe::Http {
        path,
        timeout_secs: 5,
        retries: 1,
    };
    let check = run_w2(&MemberReadinessProbe, &target, &declared).await;
    assert_eq!(check.id, "W2");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}
