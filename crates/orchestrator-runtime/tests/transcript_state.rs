//! Clustered test aggregator — `transcript_state` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/transcript_state/integration_role_loader_malformed.rs"]
mod integration_role_loader_malformed;

#[path = "groups/transcript_state/integration_transcript_capture.rs"]
mod integration_transcript_capture;

#[path = "groups/transcript_state/integration_workspace_lifecycle.rs"]
mod integration_workspace_lifecycle;

#[path = "groups/transcript_state/messages_by_role.rs"]
mod messages_by_role;

#[path = "groups/transcript_state/state.rs"]
mod state;

#[path = "groups/transcript_state/state_poison.rs"]
mod state_poison;

#[path = "groups/transcript_state/transcript_parsing.rs"]
mod transcript_parsing;

#[path = "groups/transcript_state/transcript.rs"]
mod transcript;
