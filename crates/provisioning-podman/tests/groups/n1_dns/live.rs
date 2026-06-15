//! N1 inter-container DNS against real podman (Gate-4 reality). Gated on
//! `#[ignore]` + env-injected config so the workspace-wide `cargo test` compiles
//! it but never runs it without a live podman network. The network, the target
//! container name, and the probe image are all env-injected — never hardcoded.
//!
//! Run with:
//! `AGENTRY_TEST_NETWORK=agentry-net AGENTRY_TEST_DNS_TARGET=agentry-test-redis \
//!   AGENTRY_TEST_PROBE_IMAGE=docker.io/library/redis:7-alpine \
//!   cargo test -p provisioning-podman --test n1_dns -- --ignored`

use provisioning::{run_n1, CheckOutcome, DnsResolution, NetworkProbe};
use provisioning_podman::PodmanNetworkProbe;

struct Config {
    network: String,
    target: String,
    image: String,
}

fn config() -> Option<Config> {
    Some(Config {
        network: std::env::var("AGENTRY_TEST_NETWORK").ok()?,
        target: std::env::var("AGENTRY_TEST_DNS_TARGET").ok()?,
        image: std::env::var("AGENTRY_TEST_PROBE_IMAGE").ok()?,
    })
}

/// Gate-4 reality: a real `podman run --network … getent hosts` resolves a live
/// container name (→ `Resolved` → N1 `Pass`); a missing network is `NetworkMissing`
/// and a bogus name on the real network is `Unresolved` (both → N1 `Fail`).
#[tokio::test]
#[ignore = "requires live podman network (AGENTRY_TEST_NETWORK / _DNS_TARGET / _PROBE_IMAGE)"]
async fn resolves_real_target_and_fails_missing_network_and_name() {
    let Some(cfg) = config() else { return };
    let probe = PodmanNetworkProbe::new(cfg.image.as_str());

    // The real target resolves on the real network.
    let resolved = probe.resolve(&cfg.network, &cfg.target).await;
    assert!(
        matches!(resolved, DnsResolution::Resolved { .. }),
        "expected Resolved, got {resolved:?}"
    );
    let pass = run_n1(&probe, &cfg.network, &cfg.target).await;
    assert_eq!(pass.id, "N1");
    assert_eq!(pass.outcome, CheckOutcome::Pass);

    // A missing network → NetworkMissing (no container is spawned).
    let missing = probe.resolve("agentry-no-such-net-xyz", &cfg.target).await;
    assert!(
        matches!(missing, DnsResolution::NetworkMissing { .. }),
        "expected NetworkMissing, got {missing:?}"
    );

    // A bogus name on the real network → Unresolved → N1 Fail.
    let unresolved = probe.resolve(&cfg.network, "no-such-container-xyz").await;
    assert!(
        matches!(unresolved, DnsResolution::Unresolved { .. }),
        "expected Unresolved, got {unresolved:?}"
    );
    let fail = run_n1(&probe, &cfg.network, "no-such-container-xyz").await;
    assert_eq!(fail.id, "N1");
    assert!(matches!(fail.outcome, CheckOutcome::Fail { .. }));
}
