//! The substrate verify battery — compose every check (R1 / R2 / R3 / N1 / M1 +
//! I1 / I2) against a declared `SubstrateSpec` into one [`ProvisionVerdict`]. The
//! engine owns the per-check rules and the `outcome()` aggregation; this adapter
//! composition wires the model-injected ports and derives the podman-host
//! endpoints. See `specs/concepts/provisioning.md ## ProvisionVerdict`.

use crate::image_probe::{run_i1_images, run_i2_images};
use crate::redis_trio::{run_n1_trio, run_r1_trio, run_r2_trio, run_r3_trio};
use provisioning::{
    run_m1, run_r3_distinct, ImageProbe, MeiliProbe, NetworkProbe, ProvisionVerdict,
    RedactedPassword, RedisProbe,
};
use provisioning_model::{MeiliManifest, SubstrateSpec};

/// Run the full verify battery against `spec`, via the model-injected
/// `redis` / `network` / `meili` / `image` probes, aggregating every check into
/// one `ProvisionVerdict`: R1 round-trip + R2 policy + R3 (pairwise-distinct +
/// cross-write isolation) across the redis trio, N1 inter-container DNS for each
/// redis container, M1 meili `/health`, I1 image-digest pinning, and I2 in-image
/// tool smoke-tests for each declared image-class (`spec.images`). The whole-run
/// decision is derived via [`ProvisionVerdict::outcome`].
///
/// U1 (runner-SHA staleness) is **not** part of the battery: its inputs (the
/// deployed runner glob + the deploy basis) are deploy-context, not the
/// `SubstrateSpec` this battery verifies — the standalone redeploy path composes
/// `run_u1_all` separately.
///
/// `password` is the resolved redis auth secret (a `RedactedPassword`, resolved at
/// the composition root via the `SecretSource` port); R1 uses it to authenticate
/// against `requires_auth` instances (RFC §6.1). R2 / R3 do not authenticate — they
/// `Degraded`-on-`NOAUTH` for an auth'd instance, unchanged.
pub async fn run_battery(
    spec: &SubstrateSpec,
    redis: &dyn RedisProbe,
    network: &dyn NetworkProbe,
    meili: &dyn MeiliProbe,
    image: &dyn ImageProbe,
    password: Option<&RedactedPassword>,
) -> ProvisionVerdict {
    let mut checks = Vec::new();
    checks.extend(run_r1_trio(redis, &spec.redis, password).await.checks);
    checks.extend(run_r2_trio(redis, &spec.redis).await.checks);
    checks.push(run_r3_distinct(&spec.redis));
    checks.extend(run_r3_trio(redis, &spec.redis).await.checks);
    checks.extend(
        run_n1_trio(network, &spec.network, &spec.redis)
            .await
            .checks,
    );
    checks.push(run_m1(meili, &meili_endpoint(&spec.meili)).await);
    checks.extend(run_i1_images(image, &spec.images).await.checks);
    checks.extend(run_i2_images(image, &spec.images).await.checks);
    ProvisionVerdict { checks }
}

/// The host-published meili endpoint, derived loopback-style like the redis
/// endpoints (the justfile binds meili to `127.0.0.1:{host_port}`).
fn meili_endpoint(meili: &MeiliManifest) -> String {
    format!("http://127.0.0.1:{}", meili.host_port)
}
