//! The trace-stream write-side port and its error surface.
//!
//! Relocated to the shared kernel from `orchestrator-runtime` so the
//! future provisioning engine can hold a `Box<dyn TraceWriter>` without
//! depending on the runtime crate (RFC §11 P2). The trait and its impls
//! are otherwise unchanged — `RedisTraceWriter` (the production adapter)
//! still lives in `orchestrator-runtime`.
//!
//! Spec: `specs/concepts/brief_state_stream.md ## TraceWriter` and
//! `## EventSourceError`.

use crate::{BriefId, Event};
use async_trait::async_trait;
use thiserror::Error;

/// Errors surfaced by [`EventSource`](crate) implementations and the
/// [`TraceWriter`] port. Production adapters can hit [`Self::Backend`] on
/// connection or read failures, and [`Self::Parse`] when a trace stream
/// entry does not deserialise into an [`Event`] or carries the unexpected
/// field shape.
#[derive(Debug, Error)]
pub enum EventSourceError {
    #[error("backend error: {detail}")]
    Backend { detail: String },
    #[error("trace event parse failed: {detail}")]
    Parse { detail: String },
}

/// The write-side port for a brief's trace stream
/// (`agentry:brief:{id}:trace`). Every event the daemon, the spawner,
/// and the lifecycle driver write to a brief's trace flows through this
/// port — no caller invokes
/// `orchestrator_infra::redis_io::append_trace` directly anymore.
///
/// **Compound side-effect (load-bearing).** A call to `append` fires
/// TWO writes together: (1) the trace-stream XADD via `append_trace`,
/// and (2) the delivery-projection write via `delivery::record`.
/// The trace write is the *authoritative* event log and is load-bearing
/// for the FSM — its failure short-circuits via `?`. The delivery
/// write is a *projection* (it only mutates state for a handful of
/// payload shapes like "merged" / "PR opened" / "polling CI"; every
/// other event is a no-op) and is *best-effort*: its error is logged
/// and swallowed so a transient projection failure can never crash a
/// brief in flight. The two writes are intentionally fused at this
/// port so the spawner's existing trace-append callers cannot drift
/// to writing the trace without the delivery projection — the
/// invariant moves from prose to a structural single-call boundary.
///
/// Implementations are owned per call OR held by long-running consumers
/// via `#[derive(Clone)]` (Redis `ConnectionManager` is itself
/// `Clone`-multiplexed via `Arc`, so clone is cheap). The
/// `Arc<Mutex<TraceWriter>>` shape is **explicitly forbidden** —
/// brief-acceptance verifies zero such usage workspace-wide.
#[async_trait]
pub trait TraceWriter: Send + Sync {
    /// Fire the compound trace + delivery write. See trait-level
    /// doc-comment for the load-bearing-vs-best-effort split.
    ///
    /// # Errors
    ///
    /// Returns [`EventSourceError::Backend`] when the load-bearing
    /// trace XADD fails. The best-effort delivery projection error is
    /// swallowed inside the implementation and never reaches the
    /// caller.
    async fn append(
        &mut self,
        brief: &BriefId,
        agent_id: &str,
        event: &Event,
    ) -> Result<(), EventSourceError>;
}
