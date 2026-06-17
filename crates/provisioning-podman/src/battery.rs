//! The substrate verify battery — compose every check (R1 / R2 / R3 / N1 / M1 +
//! I1 / I2) against a declared `SubstrateSpec` into one [`ProvisionVerdict`]. The
//! engine owns the per-check rules and the `outcome()` aggregation; this adapter
//! composition wires the model-injected ports and derives the podman-host
//! endpoints. See `specs/concepts/provisioning.md ## ProvisionVerdict`.

use crate::image_probe::{run_i1_images, run_i2_images};
use crate::redis_trio::{run_n1_trio, run_r1_trio, run_r2_trio, run_r3_trio};
use crate::runner::run_u1_all;
use provisioning::{
    run_d1_lock, run_m1, run_r3_distinct, ImageProbe, LockProbe, MeiliProbe, NetworkProbe,
    ProvisionVerdict, RedactedPassword, RedisProbe, RunnerProbe,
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

/// Compose the pre-launch deploy-context checks the RFC §6 step-7 gate adds
/// beyond the substrate `run_battery`: U1 (every staged `*-runner --version`
/// `.sha == basis` across the `runner_dir` glob, with the #713 empty-glob guard)
/// and the D1 pre-launch half (the instance lock acquirable under `state_dir`, the
/// #1866 double-daemon guard), into one `ProvisionVerdict`.
///
/// Deploy-context, not `SubstrateSpec`-context — its inputs are the deploy
/// `basis`, the deployed-runner dir, and the daemon state dir, not the declared
/// spec — so it is a sibling composition to `run_battery`, not part of it. The
/// redeploy path runs both at the pre-launch gate (battery for the substrate,
/// this for the staged binaries + the single-daemon guard) before launching the
/// daemon.
pub async fn run_prelaunch_checks(
    runner: &dyn RunnerProbe,
    lock: &dyn LockProbe,
    basis: &str,
    runner_dir: &str,
    state_dir: &str,
) -> ProvisionVerdict {
    let mut checks = run_u1_all(runner, runner_dir, basis).await.checks;
    checks.push(run_d1_lock(lock, state_dir).await);
    ProvisionVerdict { checks }
}

/// The host-published meili endpoint, derived loopback-style like the redis
/// endpoints (the justfile binds meili to `127.0.0.1:{host_port}`).
fn meili_endpoint(meili: &MeiliManifest) -> String {
    format!("http://127.0.0.1:{}", meili.host_port)
}
