//! Brief lifecycle FSM engine — the pure transition function (`handle`) and
//! gate fan-in decision (`decide`) over the lifecycle types owned by
//! `orchestrator_types::lifecycle`.
//!
//! Implements the FSM described in `specs/concepts/brief_lifecycle.md` and
//! the retry budget mechanics in `specs/concepts/brief_retry_budget.md`.
//! The data types (`BriefState`, `BriefEvent`, `WalkConfig`, `Decide`, …)
//! stay in the `orchestrator-types` shared kernel; this crate carries the
//! behavior only, so an engine change recompiles the daemon and nothing
//! else (audit cluster 2 — extracted from `orchestrator-types`).
//!
//! `handle` is a pure function of `(state, event)`. Wall-clock time and
//! brief-id wrapping are layered by the daemon caller (see L.2). No I/O,
//! no clock, no subprocess ever enters this crate.

mod gate;
mod rework;
mod transition;
mod walker;

pub use gate::decide;
pub use transition::handle;
