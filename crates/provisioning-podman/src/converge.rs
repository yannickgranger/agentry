//! The substrate-convergence composition — run every `Provisioner` reconcile
//! against a declared `SubstrateSpec` in dependency order (network → redis trio →
//! meili), the `provisioning up` side mirroring `run_battery`. The engine owns the
//! per-resource reconcile; this adapter composition wires the model-injected port
//! and labels each reconcile for the report. See
//! `specs/concepts/provisioning.md ## Provisioner`.

use provisioning::{ConvergeOutcome, Provisioner, RedactedPassword};
use provisioning_model::SubstrateSpec;

/// Reconcile the durable substrate toward `spec` via `provisioner`, in dependency
/// order — the network first (redis + meili attach to it), then the redis trio,
/// then meili — returning each reconcile labelled (`network`, `redis:{name}`,
/// `meili`) with its `ConvergeOutcome`, in run order. `password` is the resolved
/// redis auth secret (a [`RedactedPassword`] token, resolved at the composition
/// root via the `SecretSource` port — never a bare value), consumed only by an
/// instance whose policy requires it. The whole-run decision (exit code) is derived
/// by the caller from the outcomes. The image-class reconcile (RFC §6 step 6
/// "reconcile … digests") is a distinct lifecycle — the `Baker` port, not the
/// `Provisioner` — so it is composed alongside this call in the `up` command root
/// (`run_up`), not folded into this `Provisioner`-only substrate convergence.
pub async fn converge_substrate(
    provisioner: &dyn Provisioner,
    spec: &SubstrateSpec,
    password: Option<&RedactedPassword>,
) -> Vec<(String, ConvergeOutcome)> {
    let mut out = Vec::with_capacity(spec.redis.len() + 2);
    out.push((
        "network".to_string(),
        provisioner.ensure_network(&spec.network).await,
    ));
    for instance in &spec.redis {
        out.push((
            format!("redis:{}", instance.name),
            provisioner
                .ensure_redis(instance, &spec.redis_image, &spec.network.name, password)
                .await,
        ));
    }
    out.push((
        "meili".to_string(),
        provisioner
            .ensure_meili(&spec.meili, &spec.network.name)
            .await,
    ));
    out
}
