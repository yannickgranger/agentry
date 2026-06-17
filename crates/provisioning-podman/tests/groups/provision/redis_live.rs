//! `PodmanProvisioner::ensure_redis` against real podman + the real redis image
//! (Gate-4 reality). `#[ignore]` + env-gated on `AGENTRY_TEST_REDIS_IMAGE`
//! (env-injected, never hardcoded). It chains the network + redis reconciles,
//! creating an auth'd, durable-shaped instance with real `redis-server` flags, then
//! re-runs idempotently and cleans up the throwaway network + container.
//!
//! Run with, e.g.:
//! `AGENTRY_TEST_REDIS_IMAGE=docker.io/library/redis:7-alpine \
//!   cargo test -p provisioning-podman --test provision -- --ignored`

use provisioning::{ConvergeOutcome, Provisioner, RedactedPassword};
use provisioning_model::{ImageRef, NetworkSpec, RedisInstance, RedisPolicy, RedisRole};
use provisioning_podman::PodmanProvisioner;
use tokio::process::Command;

#[tokio::test]
#[ignore = "requires podman + a real redis image (AGENTRY_TEST_REDIS_IMAGE)"]
async fn ensure_redis_creates_an_authed_instance_then_is_idempotent() {
    let Some(image) = std::env::var("AGENTRY_TEST_REDIS_IMAGE").ok() else {
        return;
    };
    let net = NetworkSpec {
        name: "agentry-provision-test-net".to_string(),
    };
    let instance = RedisInstance {
        role: RedisRole::State,
        name: "agentry-provision-test-redis".to_string(),
        host_port: Some(16399),
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: true,
            maxmemory: Some("64mb".to_string()),
            maxmemory_policy: Some("noeviction".to_string()),
            requires_auth: true,
        },
    };
    let image = ImageRef::from(image);
    let password = RedactedPassword::new("test-pw".to_string());

    // Pre-clean in case a prior aborted run left them behind.
    let _ = Command::new("podman")
        .args(["rm", "-f", &instance.name])
        .status()
        .await;
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;

    assert_eq!(
        PodmanProvisioner.ensure_network(&net).await,
        ConvergeOutcome::Created
    );

    // First converge: an auth'd redis is run from the real image with its
    // policy-derived `redis-server` flags → Created.
    assert_eq!(
        PodmanProvisioner
            .ensure_redis(&instance, &image, &net.name, Some(&password))
            .await,
        ConvergeOutcome::Created,
        "first ensure_redis should create the absent instance"
    );
    // Second converge: present → restarted, AlreadyConverged.
    assert_eq!(
        PodmanProvisioner
            .ensure_redis(&instance, &image, &net.name, Some(&password))
            .await,
        ConvergeOutcome::AlreadyConverged,
        "re-running ensure_redis on a present instance is idempotent"
    );

    // Cleanup.
    let _ = Command::new("podman")
        .args(["rm", "-f", &instance.name])
        .status()
        .await;
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;
}
