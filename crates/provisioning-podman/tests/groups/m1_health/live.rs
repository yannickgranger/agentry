//! M1 meili `/health` against real meili (Gate-4 reality). Gated on
//! `AGENTRY_TEST_MEILI_URL` (env-injected, never hardcoded) + `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a live meili.
//!
//! Run with:
//! `AGENTRY_TEST_MEILI_URL=http://127.0.0.1:7700 \
//!   cargo test -p provisioning-podman --test m1_health -- --ignored`

use provisioning::{run_m1, CheckOutcome, MeiliHealth, MeiliProbe};
use provisioning_podman::HttpMeiliProbe;

fn meili_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_MEILI_URL").ok()
}

/// The happy path against the live meili: `GET /health` reports availability
/// (`Available`), and `run_m1` reports a passing `M1` check.
#[tokio::test]
#[ignore = "requires live Meilisearch (AGENTRY_TEST_MEILI_URL)"]
async fn reports_available_against_live_meili() {
    let Some(url) = meili_url() else { return };
    let probe = HttpMeiliProbe;

    let observed = probe.health(&url).await;
    assert_eq!(
        observed,
        MeiliHealth::Available,
        "expected Available from live meili /health"
    );

    let check = run_m1(&probe, &url).await;
    assert_eq!(check.id, "M1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}
