//! Daemon: XREAD loop on `agentry:briefs`, per-brief orchestration.
//!
//! The outer loop reads briefs off Redis and dispatches each to its own
//! `tokio::spawn`d task so multiple briefs run concurrently. Within a brief,
//! `handle_brief` walks the team's `message_graph` as a DAG: roles whose
//! upstream(s) have all shipped fire concurrently via `join_all`. Rework
//! rewinds to the single upstream named by `team.incoming(role).first()`,
//! resetting that upstream and its downstream sub-DAG to pending so they
//! re-fire once the upstream re-ships.

use crate::{executor::Executor, reaper_ports};

// RFC v4 step 7: `compose_meta_verdict` moved to
// `crate::dispatch_on_landing`. Re-exported here for
// `tests/daemon_test.rs` which references the legacy path.
pub use crate::brief_sequencer::run;
pub use crate::brief_sequencer::{
    backfill_body_key, default_work_root, default_work_root_inner, initial_intake_cursor,
};
pub use crate::dispatch_on_landing::compose_meta_verdict;

/// Marker type that anchors the `orchestration.md ## BriefSequencer`
/// spec H2 against the daemon's brief-intake loop. The actual loop
/// body lives in [`run`] (this module); the marker exists so
/// graph-specs equivalence can resolve the H2 to a pub item. RFC v4
/// step 8 — the BriefSequencer concept describes the daemon's
/// single-ingress responsibility: own the read-cursor on
/// `agentry:briefs`, sequence intake-validation → permit acquisition
/// → `tokio::spawn`. A future PR may refactor [`run`]'s body into an
/// impl block on this type; today the type is the anchor.
///
/// `#[allow(dead_code)]` is the council-ratified post-review P5c
/// signal that this marker has no production caller by design:
/// the spec at `orchestration.md ## BriefSequencer` documents the
/// transitional anchor pattern, and RFC v4 §4 (anti-dead-artifact)
/// is locally relaxed here under that council ratification (2026-05-24
/// post-review pass, 2-2 split-resolved by Captain on §4-invariant
/// strength). The allow makes the local exception explicit.
#[allow(dead_code)]
pub struct BriefSequencer;

use ed25519_dalek::{SigningKey, VerifyingKey};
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
    /// Verifier handed to the executor for per-event verification.
    pub verifying_key: Arc<VerifyingKey>,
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
    /// Long-lived HTTP client for forge profile fetches. Constructed once at
    /// boot with the configured TLS settings; shared (cloned) across per-brief
    /// dispatch contexts so the connection pool is reused.
    pub forge_client: reqwest::Client,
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
