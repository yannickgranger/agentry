//! Daemon facade: composition root and re-export seam.
//!
//! After the #1395 decomposition, daemon.rs is a thin facade. It defines
//! `DaemonAdapters` (the adapter bundle the binary hands to `run`) and
//! re-exports `run` (from `brief_sequencer.rs`) and `handle_brief` (from
//! `brief_execution_driver.rs`). The `BriefSequencer` and
//! `BriefExecutionDriver` spec-anchor markers live with their loop bodies in
//! `brief_sequencer.rs` and `brief_execution_driver.rs` respectively.

use crate::{orchestration_ports::ForgePort, reaper_ports};
use orchestrator_types::Executor;

// RFC v4 step 7: `compose_meta_verdict` moved to
// `crate::dispatch_on_landing`. Re-exported here for
// `tests/daemon_test.rs` which references the legacy path.
pub use crate::brief_sequencer::run;
pub use crate::brief_sequencer::{
    backfill_body_key, default_work_root, default_work_root_inner, initial_intake_cursor,
};
pub use crate::dispatch_on_landing::compose_meta_verdict;

use ed25519_dalek::SigningKey;
use std::sync::Arc;

/// Bundle of long-lived handles constructed once at daemon startup by
/// [`boot`] and consumed by [`run`].
///
/// Crate-private so the daemon boot surface stays unexported while
/// in-crate tests can still construct the context for the future
/// per-phase helpers carved out of `run` (#968).
/// The bundle of pre-constructed infra adapters the composition root
/// (`bin/orchestratord.rs`) hands to `daemon::run`. Introduced in RFC v4
/// step 3 (orchestrator-runtime cleavage) so the daemon library never
/// constructs concrete adapters and never loads keys from the filesystem
/// — both responsibilities live at the composition root.
///
/// The executor is `Arc<dyn Executor>` because it fans out per-brief
/// (each `DispatchContext` holds an `Arc::clone()` of the long-lived
/// executor). The reaper inventory + sink are `Box<dyn ...>` because
/// each is moved exactly once into the `tokio::spawn(reaper_ports::run)`
/// closure at boot — they have no fan-out site. The signing / verifying
/// keys are `Arc` because they fan out to per-brief permits and the
/// executor.
///
/// Trait-objects (not concrete types) per RFC v4 step 3 §Generic-
/// ification: the cleavage's load-bearing win is "the daemon library
/// is testable with fake adapters". Concrete-type fields would force
/// production wiring at test time; trait-object fields let
/// `tests/daemon_test.rs` (and future doubles) substitute their own
/// impls.
pub struct DaemonAdapters {
    /// Ed25519 signer used to mint per-brief work permits.
    pub signing_key: Arc<SigningKey>,
    /// `Executor` port adapter, constructed once and reused for every
    /// brief. `Arc` so per-brief dispatch contexts hold a refcount-bump
    /// clone instead of a deep copy. `dyn Executor + Send + Sync +
    /// 'static` so test doubles can substitute their own impls without
    /// touching the production wiring.
    pub executor: Arc<dyn Executor + Send + Sync + 'static>,
    /// Reaper inventory adapter (scans non-terminal `:state` records).
    /// `Box<dyn>` because moved once into the reaper task closure.
    pub reaper_inventory: Box<dyn reaper_ports::BriefInventory + Send + Sync + 'static>,
    /// Reaper sink adapter (writes the BudgetExhausted event + kills
    /// the orphan container). `Box<dyn>` because moved once into the
    /// reaper task closure.
    pub reaper_sink: Box<dyn reaper_ports::ReaperSink + Send + Sync + 'static>,
    /// Forge read-port adapter. Constructed once at boot by the composition
    /// root and injected here so the daemon library never names a concrete
    /// HTTP transport. `Box<dyn>` because moved exactly once into
    /// [`crate::brief_sequencer::boot`] at startup — mirrors the reaper
    /// ports pattern. The composition root (`bin/orchestratord.rs`) wraps
    /// a `reqwest::Client`-backed impl; tests substitute a fake.
    pub forge_port: Box<dyn ForgePort + Send + Sync + 'static>,
    /// Quiescence-scan inventory adapter used by the pending-redeploy
    /// admission hold (`brief_sequencer::poll_redeploy_hold`) to determine
    /// whether the fleet has drained before emitting the notify.
    /// `Box<dyn>` because moved once into `DaemonContext`; the composition
    /// root (`bin/orchestratord.rs`) wires a `RedisInventory` backed by its
    /// own dedicated connection so the lib never constructs concrete adapters.
    pub quiescence_inventory: Box<dyn reaper_ports::BriefInventory + Send + Sync + 'static>,
}

// RFC v4 step 6: `messages_by_role_from_trace` moved to
// `lifecycle_driver::messages_by_role_from_trace` and routed through
// the `TraceReader` port. Callers in this file construct a
// `RedisTraceReader` inline at each site. The original v4 draft
// proposed threading `&mut impl TraceReader` through `handle_brief`'s
// body as a future follow-up; the post-review pass (P8a, council 4-0)
// resolved that proposal in the opposite direction by deleting the
// dead `_reader` parameter — per-call inline construction is the
// final shape, CP-8-compliant (Arc-multiplexed `ConnectionManager`).

pub use crate::brief_execution_driver::handle_brief;

// ---------------------------------------------------------------------------
// Daemon-Orchestrated Lifecycle (DOL) — see closes #50.
//
// Three Redis keys per meta-brief:
// * `agentry:brief:<meta_id>:children_pending`  (set of child brief ids)
// * `agentry:brief:<meta_id>:children_verdicts` (list of JSON Verdicts)
// * `agentry:brief:<meta_id>:verifier_pending`  (single brief id, optional)
// * `agentry:brief:<meta_id>:verifier_verdict`  (single JSON Verdict, optional)
//
// `submit_brief` registers parent_brief children in the pending set BEFORE the
// XADD so a child can never reach terminal verdict ahead of its registration.
// `dol_on_brief_terminal` runs after `handle_brief` returns and:
// * if the brief has `payload.verifies_brief_id` → it IS a verifier; record
//   its verdict against the meta-brief and call `compose_meta_verdict`;
// * else if it has `parent_brief = meta_id` → record its verdict in the meta's
//   children_verdicts list, decrement pending; if pending hit 0, call
//   `on_all_children_resolved`.
// `on_all_children_resolved` synthesizes a verifier brief if the meta-brief
// declared `success_criteria`, otherwise composes immediately.
// `compose_meta_verdict` reads the accumulated state, picks a final
// kind+reason via the pure `compose_verdict_parts`, emits one Verdict for the
// meta-brief on `agentry:verdicts`, and deletes the four helper keys.
// ---------------------------------------------------------------------------
