//! Timestamp helpers for orchestrator-types.

/// Produce a fresh UTC timestamp.
#[must_use]
pub fn now() -> crate::Ts {
    chrono::Utc::now()
}
