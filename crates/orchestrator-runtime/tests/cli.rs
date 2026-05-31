//! Clustered test aggregator — `cli` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/cli/cli_abort.rs"]
mod cli_abort;

#[path = "groups/cli/cli_agents.rs"]
mod cli_agents;

#[path = "groups/cli/cli_decide.rs"]
mod cli_decide;

#[path = "groups/cli/cli_roles.rs"]
mod cli_roles;

#[path = "groups/cli/cli_teams.rs"]
mod cli_teams;
