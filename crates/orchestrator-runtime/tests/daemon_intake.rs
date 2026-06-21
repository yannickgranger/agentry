//! Clustered test aggregator — `daemon_intake` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

// Shared `support`-cluster double (test_separation.md ### SharedTestDouble);
// `#[allow(dead_code)]` is OUTER here per ### TestInnerAttribute — `new()` is
// dead in this cluster but live in reaper, and dead_code is per-binary.
#[allow(dead_code)]
#[path = "groups/support/probe_executor.rs"]
mod probe_executor;

#[path = "groups/daemon_intake/brief_sequencer_reloc.rs"]
mod brief_sequencer_reloc;

#[path = "groups/daemon_intake/daemon_intake_body_backfill.rs"]
mod daemon_intake_body_backfill;

#[path = "groups/daemon_intake/daemon_resume.rs"]
mod daemon_resume;

#[path = "groups/daemon_intake/daemon_resume_mark_failed.rs"]
mod daemon_resume_mark_failed;

#[path = "groups/daemon_intake/daemon.rs"]
mod daemon;

#[path = "groups/daemon_intake/initial_intake_cursor.rs"]
mod initial_intake_cursor;

#[path = "groups/daemon_intake/intake_conn_isolation.rs"]
mod intake_conn_isolation;

#[path = "groups/daemon_intake/intake_reject_state.rs"]
mod intake_reject_state;

#[path = "groups/daemon_intake/mission_rejection_feedback.rs"]
mod mission_rejection_feedback;

#[path = "groups/daemon_intake/intake_validation.rs"]
mod intake_validation;

#[path = "groups/daemon_intake/intake_validate_accept_path.rs"]
mod intake_validate_accept_path;

#[path = "groups/daemon_intake/liveness_heartbeat.rs"]
mod liveness_heartbeat;

#[path = "groups/daemon_intake/sequencer_hold.rs"]
mod sequencer_hold;
#[path = "groups/daemon_intake/topology_drain.rs"]
mod topology_drain;
#[path = "groups/daemon_intake/topology_hold.rs"]
mod topology_hold;
