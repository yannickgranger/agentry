//! agentry orchestrator runtime.
//!
//! The daemon reads briefs from Redis, spawns ephemeral containers per the
//! team's roles, routes messages between them per the team's graph, and
//! records verdicts. The orchestrator does not know what the roles *mean*;
//! it only runs the graph.

#![forbid(unsafe_code)]

pub mod anchor_resolver;
pub mod auth_probe;
pub mod brief_execution_driver;
pub mod brief_sequencer;
pub mod captain_freshness;
pub mod captain_ground;
pub mod captain_new_spec;
pub mod captain_tick_scheduler;
pub mod chain_trigger;
pub mod cli_abort;
pub mod cli_agents;
pub mod cli_audit_queue;
pub mod cli_decide;
pub mod cli_roles;
pub mod cli_teams;
pub mod daemon;
pub mod daemon_resume;
pub mod delivery;
pub mod dispatch_latency;
pub mod dispatch_on_landing;
pub mod dispatch_preflight;
pub mod dream_listener;
pub mod executor;
pub mod fleet_idle_tracker;
pub mod fsm_merge_status;
pub mod instance_lock;
pub mod intake_validation;
pub mod lifecycle_driver;
pub mod lifecycle_ports;
pub mod lifecycle_redis;
pub mod materialization;
pub mod memory_init;
pub mod memory_query;
pub mod meta_captain_dispatcher;
pub mod orchestration_ports;
pub mod outcome_processing;
pub mod permit;
pub mod precondition;
pub mod projector;
pub mod reaper_ports;
pub mod reaper_redis;
pub mod redeploy_preflight;
pub mod repo_resolution;
pub mod rework_dispatch;
pub mod role_dir_loader;
pub mod routine_tick_scheduler;
pub mod seed;
pub mod spawner;
pub mod state;
pub mod submit_shape_check;
pub mod team_validator;
pub mod watchdog;
pub mod workspace;
