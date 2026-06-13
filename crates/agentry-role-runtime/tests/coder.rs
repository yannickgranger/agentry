//! Clustered test aggregator — `coder` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/coder/coder_callers_gate_staged_diff.rs"]
mod coder_callers_gate_staged_diff;
#[path = "groups/coder/coder_capability_surface.rs"]
mod coder_capability_surface;
#[path = "groups/coder/coder_disagreement_commit.rs"]
mod coder_disagreement_commit;
#[path = "groups/coder/coder_disagreement_lane.rs"]
mod coder_disagreement_lane;
#[path = "groups/coder/coder_fence_findings.rs"]
mod coder_fence_findings;
#[path = "groups/coder/coder_helpers.rs"]
mod coder_helpers;
#[path = "groups/coder/coder_noop_rework.rs"]
mod coder_noop_rework;
#[path = "groups/coder/coder_push_force.rs"]
mod coder_push_force;
#[path = "groups/coder/coder_rework_conflict.rs"]
mod coder_rework_conflict;
#[path = "groups/coder/coder_rework_recon.rs"]
mod coder_rework_recon;
#[path = "groups/coder/coder_self_retry.rs"]
mod coder_self_retry;
#[path = "groups/coder/coder_self_review.rs"]
mod coder_self_review;
#[path = "groups/coder/coder_self_review_staged_diff.rs"]
mod coder_self_review_staged_diff;
