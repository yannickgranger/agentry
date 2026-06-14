//! Clustered test aggregator — `misc` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/misc/build_provenance.rs"]
mod build_provenance;
#[path = "groups/misc/diff_poll.rs"]
mod diff_poll;
#[path = "groups/misc/formatter.rs"]
mod formatter;
#[path = "groups/misc/git_identity.rs"]
mod git_identity;
#[path = "groups/misc/git_remote_bus.rs"]
mod git_remote_bus;
#[path = "groups/misc/god_fn_rule.rs"]
mod god_fn_rule;
#[path = "groups/misc/infra_blocker_event.rs"]
mod infra_blocker_event;
#[path = "groups/misc/infra_blocker_signal.rs"]
mod infra_blocker_signal;
#[path = "groups/misc/lesson_council.rs"]
mod lesson_council;
#[path = "groups/misc/lib.rs"]
mod lib;
#[path = "groups/misc/permit_enforcement.rs"]
mod permit_enforcement;
#[path = "groups/misc/post_mortem_clusterer.rs"]
mod post_mortem_clusterer;
#[path = "groups/misc/provider.rs"]
mod provider;
#[path = "groups/misc/recon_verify.rs"]
mod recon_verify;
#[path = "groups/misc/recon_warmstart.rs"]
mod recon_warmstart;
