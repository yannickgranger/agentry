//! Clustered test aggregator — `misc_domain` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/misc_domain/agent_exit_attribution.rs"]
mod agent_exit_attribution;

#[path = "groups/misc_domain/anchor_resolver.rs"]
mod anchor_resolver;

#[path = "groups/misc_domain/auth_probe.rs"]
mod auth_probe;

#[path = "groups/misc_domain/autonomous_resolver.rs"]
mod autonomous_resolver;

#[path = "groups/misc_domain/cleanup_brief_deletes_trace_and_body.rs"]
mod cleanup_brief_deletes_trace_and_body;

#[path = "groups/misc_domain/coder_death_retry.rs"]
mod coder_death_retry;

#[path = "groups/misc_domain/coder_claude_agentry_pack_resolve.rs"]
mod coder_claude_agentry_pack_resolve;

#[path = "groups/misc_domain/coder_no_cargo_settings.rs"]
mod coder_no_cargo_settings;

#[path = "groups/misc_domain/config.rs"]
mod config;

#[path = "groups/misc_domain/default_work_root.rs"]
mod default_work_root;

#[path = "groups/misc_domain/dol_membership.rs"]
mod dol_membership;

#[path = "groups/misc_domain/dream_listener_storm_guard.rs"]
mod dream_listener_storm_guard;

#[path = "groups/misc_domain/dream_listener.rs"]
mod dream_listener;

#[path = "groups/misc_domain/dream_listener_emit_outcome.rs"]
mod dream_listener_emit_outcome;

#[path = "groups/misc_domain/forge_port_substitution.rs"]
mod forge_port_substitution;

#[path = "groups/misc_domain/failure_motive_durability.rs"]
mod failure_motive_durability;

#[path = "groups/misc_domain/format_failure_detail.rs"]
mod format_failure_detail;

#[path = "groups/misc_domain/intent_indexer_trigger.rs"]
mod intent_indexer_trigger;

#[path = "groups/misc_domain/judge_no_done_event_respawn.rs"]
mod judge_no_done_event_respawn;

#[path = "groups/misc_domain/lifecycle.rs"]
mod lifecycle;

#[path = "groups/misc_domain/materialization_root_unify.rs"]
mod materialization_root_unify;

#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[path = "groups/misc_domain/materialization.rs"]
mod materialization;

#[path = "groups/misc_domain/outcome_seam_observability.rs"]
mod outcome_seam_observability;

#[path = "groups/misc_domain/profile_fetch.rs"]
mod profile_fetch;

#[path = "groups/misc_domain/profile_role_augmentation.rs"]
mod profile_role_augmentation;

#[path = "groups/misc_domain/resolve_commit_sha.rs"]
mod resolve_commit_sha;

#[path = "groups/misc_domain/rework_nil_motive.rs"]
mod rework_nil_motive;

#[path = "groups/misc_domain/routine_tick_scheduler.rs"]
mod routine_tick_scheduler;

#[path = "groups/misc_domain/reviewer_mechanical_redis_fence.rs"]
mod reviewer_mechanical_redis_fence;

#[path = "groups/misc_domain/sccache_permit_fence.rs"]
mod sccache_permit_fence;

#[path = "groups/misc_domain/spawner_detach_teardown.rs"]
mod spawner_detach_teardown;

#[path = "groups/misc_domain/spawner_mcp_config.rs"]
mod spawner_mcp_config;

#[path = "groups/misc_domain/terminal_failed_verdict_parity.rs"]
mod terminal_failed_verdict_parity;

#[path = "groups/misc_domain/translator_findings_attach.rs"]
mod translator_findings_attach;

#[path = "groups/misc_domain/translator_pr_tracking.rs"]
mod translator_pr_tracking;

#[path = "groups/misc_domain/translator_verifier_roledone.rs"]
mod translator_verifier_roledone;

#[path = "groups/misc_domain/trigger_serialization_retire.rs"]
mod trigger_serialization_retire;
