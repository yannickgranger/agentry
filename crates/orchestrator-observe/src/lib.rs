//! Agent-health observation bounded context: trace streams folded into the
//! SQLite agent shadow (`state` + `projector`), plus the dispatch-latency
//! observability surface (`dispatch_latency`).

#![forbid(unsafe_code)]

pub mod dispatch_latency;
pub mod projector;
pub mod state;
