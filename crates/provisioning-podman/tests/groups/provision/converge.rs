//! `converge_substrate` composition: every `Provisioner` reconcile runs against a
//! declared `SubstrateSpec` in dependency order (network → redis trio → meili),
//! labelled for the report. Exercised with a fake `Provisioner` (NO podman) to
//! prove the order, the labels, and outcome propagation — the per-resource
//! reconciles are live-proven individually. See
//! specs/concepts/provisioning.md ## Provisioner.

use async_trait::async_trait;
use provisioning::{ConvergeOutcome, Provisioner, RedactedPassword};
use provisioning_model::{
    ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy, RedisRole, SccacheSpec,
    SidecarSpec, SubstrateSpec,
};
use provisioning_podman::converge_substrate;

/// A fake `Provisioner` reporting a fixed outcome for every reconcile.
struct FixedProvisioner(ConvergeOutcome);

#[async_trait]
impl Provisioner for FixedProvisioner {
    async fn ensure_network(&self, _network: &NetworkSpec) -> ConvergeOutcome {
        self.0.clone()
    }
    async fn ensure_meili(&self, _meili: &MeiliManifest, _network: &str) -> ConvergeOutcome {
        self.0.clone()
    }
    async fn ensure_redis(
        &self,
        _instance: &RedisInstance,
        _image: &ImageRef,
        _network: &str,
        _password: Option<&RedactedPassword>,
    ) -> ConvergeOutcome {
        self.0.clone()
    }
}

fn redis(role: RedisRole, name: &str) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port: None,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: false,
        },
    }
}

fn spec() -> SubstrateSpec {
    SubstrateSpec {
        network: NetworkSpec {
            name: "agentry-net".to_string(),
        },
        redis: vec![
            redis(RedisRole::State, "agentry-dev-redis"),
            redis(RedisRole::Sccache, "agentry-sccache-redis"),
            redis(RedisRole::Test, "agentry-test-redis"),
        ],
        redis_image: ImageRef::from("docker.io/library/redis:7-alpine"),
        meili: MeiliManifest {
            name: "agentry-meilisearch".to_string(),
            image: ImageRef::from("getmeili/meilisearch:v1.10"),
            host_port: 7700,
            container_port: 7700,
        },
        sidecar: SidecarSpec {
            image: ImageRef::from("docker.io/library/rust:1.96"),
            mcp_port: 9000,
            mcp_path: "/mcp".to_string(),
        },
        sccache: SccacheSpec {
            enabled: true,
            key_prefix: "agentry".to_string(),
            redis_instance: RedisRole::Sccache,
        },
        images: vec![],
    }
}

#[tokio::test]
async fn converges_network_then_redis_trio_then_meili_in_order() {
    let password = RedactedPassword::new("pw".to_string());
    let reconciles = converge_substrate(
        &FixedProvisioner(ConvergeOutcome::Created),
        &spec(),
        Some(&password),
    )
    .await;

    let labels: Vec<&str> = reconciles.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        labels,
        vec![
            "network",
            "redis:agentry-dev-redis",
            "redis:agentry-sccache-redis",
            "redis:agentry-test-redis",
            "meili",
        ]
    );
    assert!(
        reconciles
            .iter()
            .all(|(_, o)| matches!(o, ConvergeOutcome::Created)),
        "{reconciles:?}"
    );
}

#[tokio::test]
async fn a_failed_reconcile_is_propagated() {
    let reconciles = converge_substrate(
        &FixedProvisioner(ConvergeOutcome::Failed {
            detail: "boom".to_string(),
        }),
        &spec(),
        None,
    )
    .await;
    assert!(reconciles
        .iter()
        .all(|(_, o)| matches!(o, ConvergeOutcome::Failed { .. })));
}
