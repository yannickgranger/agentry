//! The Workload backend ports (RFC-declarative-workloads §5) — `WorkloadBackend`,
//! its run-to-completion sub-trait `BatchBackend`, and the `ReconcileOutcome` a
//! reconcile reports. They unify the standing `Provisioner` and the per-brief
//! `Executor` into one reconcile vocabulary, so the durable substrate and a
//! per-brief unit become the same kind of thing discriminated by a declared
//! `Workload`. The engine owns the port + outcome contract; the impl lives in
//! `provisioning-podman` (a later slice). See
//! `specs/concepts/provisioning.md ## WorkloadBackend / ## BatchBackend /
//! ## ReconcileOutcome`.

use async_trait::async_trait;
use orchestrator_types::{RunHandle, RunOutcome, RunSignal};
use provisioning_model::Workload;
use serde::{Deserialize, Serialize};

/// What one `reconcile` produced (RFC-declarative-workloads §5) — a rich enum,
/// never a `bool`: `Converged` carries the reattach `handle` for the now-running
/// workload; `AlreadyConverged` is the idempotent no-op (actual already matched
/// desired); `NotSupported` is a declared source the backend cannot realise (e.g.
/// a `HostBind` volume on a multi-host backend), carrying what; `Failed` carries
/// the cause. The `Workload`-era generalisation of [`ConvergeOutcome`](crate::ConvergeOutcome),
/// sitting beside it and spanning both the `Service` (ensure-up) and `Batch`
/// (dispatch) paths. A value object of the provisioning engine. It does NOT derive
/// `JsonSchema`: the `Converged` handle is an `orchestrator-types::RunHandle`,
/// which is deliberately schema-free (the Executor-port data surface), so this
/// matches that posture. See `specs/concepts/provisioning.md ## ReconcileOutcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconcileOutcome {
    /// The workload was converged toward desired and is running; `handle` is the
    /// reattach key for [`BatchBackend::await_outcome`] / [`BatchBackend::signal`].
    Converged {
        /// The reattach handle for the converged run.
        handle: RunHandle,
    },
    /// Actual already matched desired — no action taken (the idempotent case).
    AlreadyConverged,
    /// The backend cannot realise part of the declared workload (e.g. a `HostBind`
    /// volume on a multi-host backend); `detail` names what is unsupported.
    NotSupported {
        /// What the backend cannot realise.
        detail: String,
    },
    /// The reconcile did not complete; `detail` carries the cause.
    Failed {
        /// What went wrong.
        detail: String,
    },
}

/// The universal reconcile port (RFC-declarative-workloads §5) — converges actual
/// → desired for a declared [`Workload`], idempotently (for a `Service`, ensure it
/// stays up; for a `Batch`, dispatch it), reporting a [`ReconcileOutcome`]. The
/// single port both the substrate-convergence caller (the `Service` path) and the
/// per-brief caller (the `Batch` path) bind to — the unification of the split
/// `Provisioner` (standing) and `Executor` (per-brief), which were the same verb
/// at two lifecycles. Lives in the engine (port-in-engine, as `Provisioner` /
/// `Baker` / the `*Probe` traits do); the impl lives in `provisioning-podman`.
///
/// **Verify is deliberately NOT a method here** (the council's load-bearing
/// correction) — the engine keeps mutation (`Provisioner` mutates; this
/// reconciles) separate from observation (the `*Probe` traits + the verify pass).
/// Folding judgment into the mutating backend would break that separation; the
/// per-`Workload` verdict is produced by the engine's verify pass, not the backend.
///
/// Carries an explicit `Send + Sync` supertrait (matching `Executor: Send + Sync`)
/// so `Arc<dyn WorkloadBackend>` is constructible. A port of the provisioning
/// engine. See `specs/concepts/provisioning.md ## WorkloadBackend`.
#[async_trait]
pub trait WorkloadBackend: Send + Sync {
    /// Converge actual → desired for `workload`, idempotently, reporting the
    /// [`ReconcileOutcome`].
    async fn reconcile(&self, workload: &Workload) -> ReconcileOutcome;
}

/// The run-to-completion sub-trait (RFC-declarative-workloads §5) — extends
/// [`WorkloadBackend`] with the lifecycle a `Batch` needs and a `Service` does
/// not: awaiting the run's terminal outcome and delivering an out-of-band signal.
/// ISP honoured: a `Service`-only caller binds `WorkloadBackend` and never sees
/// these methods; the brief-execution path binds `BatchBackend`. Reuses
/// `orchestrator-types::{RunHandle, RunOutcome, RunSignal}` (no new handle type).
///
/// A fat-pointer `Arc<dyn BatchBackend>` is NOT auto-coercible to
/// `Arc<dyn WorkloadBackend>` (vtables are not covariant), so the composition root
/// holds the concrete adapter and coerces to each `dyn` type independently; the
/// single podman adapter implements both traits. A port of the provisioning
/// engine. See `specs/concepts/provisioning.md ## BatchBackend`.
#[async_trait]
pub trait BatchBackend: WorkloadBackend + Send + Sync {
    /// Await the `Batch` run's terminal [`RunOutcome`], identified by `handle`.
    async fn await_outcome(&self, handle: &RunHandle) -> RunOutcome;

    /// Deliver an out-of-band [`RunSignal`] (e.g. abort) to the run `handle`.
    async fn signal(&self, handle: &RunHandle, sig: RunSignal);
}
