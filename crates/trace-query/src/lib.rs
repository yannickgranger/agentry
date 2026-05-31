//! Concrete trace-metric producer.
//!
//! Reads three existing data sources for a brief and folds them into a
//! single `TraceMetric` value:
//!   * `agentry:brief:{brief_id}:trace` — Redis stream of agent events.
//!   * `/transcripts/{brief_id}.jsonl`  — claude transcript on disk.
//!   * `agentry:audit:tool-calls:{brief_id}` — tool-call audit log.
//!
//! v1 is best-effort: if a source is unreachable, the corresponding
//! fields are emitted as zero rather than failing the whole aggregate.

use serde::{Deserialize, Serialize};

pub mod aggregate;
pub mod compute;

pub use aggregate::aggregate;

/// One brief's worth of folded trace evidence. Field set is fixed by
/// `specs/concepts/trace_metric.md#TraceMetric`; do not extend without a
/// corresponding spec change.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct TraceMetric {
    #[serde(default)]
    pub brief_id: String,
    #[serde(default)]
    pub compile_cycles: u32,
    #[serde(default)]
    pub reads_before_first_edit: u32,
    #[serde(default)]
    pub refusal_count: u32,
    #[serde(default)]
    pub wall_seconds: u64,
    #[serde(default)]
    pub lines_changed: u32,
    #[serde(default)]
    pub verb_citation_density: f32,
}
