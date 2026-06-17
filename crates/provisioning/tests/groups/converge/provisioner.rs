//! The `Provisioner` port contract: it is object-safe (used as `&dyn Provisioner`,
//! like the verify ports) and a consumer can match the `ConvergeOutcome` it reports.
//! Network converge has no pure rule to unit-test (it is all podman I/O — covered by
//! the live test); this guards the port + outcome surface in CI. See
//! specs/concepts/provisioning.md ## Provisioner.

use async_trait::async_trait;
use provisioning::{ConvergeOutcome, Provisioner, RedactedPassword};
use provisioning_model::{
    ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy, RedisRole,
};

/// A fake `Provisioner` that reports a fixed outcome — exercises the port through a
/// trait object without any I/O.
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

fn meili() -> MeiliManifest {
    MeiliManifest {
        name: "agentry-meilisearch".to_string(),
        image: ImageRef::from("getmeili/meilisearch:v1.10"),
        host_port: 7700,
        container_port: 7700,
    }
}

fn redis() -> RedisInstance {
    RedisInstance {
        role: RedisRole::Test,
        name: "agentry-test-redis".to_string(),
        host_port: Some(6381),
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: false,
        },
    }
}

#[tokio::test]
async fn provisioner_is_dyn_dispatchable_and_reports_its_outcome() {
    let net = NetworkSpec {
        name: "agentry-net".to_string(),
    };

    let created: &dyn Provisioner = &FixedProvisioner(ConvergeOutcome::Created);
    assert_eq!(created.ensure_network(&net).await, ConvergeOutcome::Created);
    // The trait carries every reconcile through one object — meili + redis too.
    assert_eq!(
        created.ensure_meili(&meili(), &net.name).await,
        ConvergeOutcome::Created
    );
    assert_eq!(
        created
            .ensure_redis(&redis(), &ImageRef::from("redis:7-alpine"), &net.name, None)
            .await,
        ConvergeOutcome::Created
    );

    let already: &dyn Provisioner = &FixedProvisioner(ConvergeOutcome::AlreadyConverged);
    assert_eq!(
        already.ensure_network(&net).await,
        ConvergeOutcome::AlreadyConverged
    );

    let failed: &dyn Provisioner = &FixedProvisioner(ConvergeOutcome::Failed {
        detail: "boom".to_string(),
    });
    assert!(matches!(
        failed.ensure_network(&net).await,
        ConvergeOutcome::Failed { .. }
    ));
}
