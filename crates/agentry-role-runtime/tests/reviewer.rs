//! Clustered test aggregator — `reviewer` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/reviewer/claude.rs"]
mod claude;
#[path = "groups/reviewer/claude_transcript.rs"]
mod claude_transcript;
#[path = "groups/reviewer/fence_proposer.rs"]
mod fence_proposer;
#[path = "groups/reviewer/fence_threshold.rs"]
mod fence_threshold;
#[path = "groups/reviewer/fence_types.rs"]
mod fence_types;
#[path = "groups/reviewer/premature_abstraction_rework.rs"]
mod premature_abstraction_rework;
#[path = "groups/reviewer/reviewer_claude_runner_smoke.rs"]
mod reviewer_claude_runner_smoke;
#[path = "groups/reviewer/reviewer_mechanical_runner.rs"]
mod reviewer_mechanical_runner;
#[path = "groups/reviewer/reviewer_prompt.rs"]
mod reviewer_prompt;
#[path = "groups/reviewer/run_fence.rs"]
mod run_fence;
#[path = "groups/reviewer/specs_promotion_fence.rs"]
mod specs_promotion_fence;
