//! The substrate verify battery — compose every Phase-1 check (R1 / R2 / R3 / N1
//! / M1) against a declared `SubstrateSpec` into one [`ProvisionVerdict`]. The
//! engine owns the per-check rules and the `outcome()` aggregation; this adapter
//! composition wires the model-injected ports and derives the podman-host
//! endpoints. See `specs/concepts/provisioning.md ## ProvisionVerdict`.

use crate::redis_trio::{run_n1_trio, run_r1_trio, run_r2_trio, run_r3_trio};
use provisioning::{
    run_m1, run_r3_distinct, MeiliProbe, NetworkProbe, ProvisionVerdict, RedisProbe,
};
use provisioning_model::{MeiliManifest, SubstrateSpec};

/// Run the full Phase-1 verify battery against `spec`, via the model-injected
/// `redis` / `network` / `meili` probes, aggregating every check into one
/// `ProvisionVerdict`: R1 round-trip + R2 policy + R3 (pairwise-distinct +
/// cross-write isolation) across the redis trio, N1 inter-container DNS for each
/// redis container, and M1 meili `/health`. The whole-run decision is derived via
/// [`ProvisionVerdict::outcome`].
pub async fn run_battery(
    spec: &SubstrateSpec,
    redis: &dyn RedisProbe,
    network: &dyn NetworkProbe,
    meili: &dyn MeiliProbe,
) -> ProvisionVerdict {
    let mut checks = Vec::new();
    checks.extend(run_r1_trio(redis, &spec.redis).await.checks);
    checks.extend(run_r2_trio(redis, &spec.redis).await.checks);
    checks.push(run_r3_distinct(&spec.redis));
    checks.extend(run_r3_trio(redis, &spec.redis).await.checks);
    checks.extend(
        run_n1_trio(network, &spec.network, &spec.redis)
            .await
            .checks,
    );
    checks.push(run_m1(meili, &meili_endpoint(&spec.meili)).await);
    ProvisionVerdict { checks }
}

/// The host-published meili endpoint, derived loopback-style like the redis
/// endpoints (the justfile binds meili to `127.0.0.1:{host_port}`).
fn meili_endpoint(meili: &MeiliManifest) -> String {
    format!("http://127.0.0.1:{}", meili.host_port)
}
