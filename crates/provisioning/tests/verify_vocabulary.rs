//! Clustered test aggregator — `verify_vocabulary` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/verify_vocabulary/check_outcome.rs"]
mod check_outcome;
#[path = "groups/verify_vocabulary/cross_write_result.rs"]
mod cross_write_result;
#[path = "groups/verify_vocabulary/dns_resolution.rs"]
mod dns_resolution;
#[path = "groups/verify_vocabulary/image_digest_result.rs"]
mod image_digest_result;
#[path = "groups/verify_vocabulary/lock_probe_result.rs"]
mod lock_probe_result;
#[path = "groups/verify_vocabulary/marker_probe_result.rs"]
mod marker_probe_result;
#[path = "groups/verify_vocabulary/meili_health.rs"]
mod meili_health;
#[path = "groups/verify_vocabulary/provision_check.rs"]
mod provision_check;
#[path = "groups/verify_vocabulary/provision_verdict.rs"]
mod provision_verdict;
#[path = "groups/verify_vocabulary/readiness_result.rs"]
mod readiness_result;
#[path = "groups/verify_vocabulary/redis_config_result.rs"]
mod redis_config_result;
#[path = "groups/verify_vocabulary/redis_probe_result.rs"]
mod redis_probe_result;
#[path = "groups/verify_vocabulary/run_d1_lock.rs"]
mod run_d1_lock;
#[path = "groups/verify_vocabulary/run_d1_marker.rs"]
mod run_d1_marker;
#[path = "groups/verify_vocabulary/run_i1.rs"]
mod run_i1;
#[path = "groups/verify_vocabulary/run_i2.rs"]
mod run_i2;
#[path = "groups/verify_vocabulary/run_m1.rs"]
mod run_m1;
#[path = "groups/verify_vocabulary/run_n1.rs"]
mod run_n1;
#[path = "groups/verify_vocabulary/run_r1.rs"]
mod run_r1;
#[path = "groups/verify_vocabulary/run_r2.rs"]
mod run_r2;
#[path = "groups/verify_vocabulary/run_r3.rs"]
mod run_r3;
#[path = "groups/verify_vocabulary/run_r3_distinct.rs"]
mod run_r3_distinct;
#[path = "groups/verify_vocabulary/run_u1.rs"]
mod run_u1;
#[path = "groups/verify_vocabulary/run_w1.rs"]
mod run_w1;
#[path = "groups/verify_vocabulary/run_w2.rs"]
mod run_w2;
#[path = "groups/verify_vocabulary/run_w3.rs"]
mod run_w3;
#[path = "groups/verify_vocabulary/runner_provenance_result.rs"]
mod runner_provenance_result;
#[path = "groups/verify_vocabulary/tool_smoke_result.rs"]
mod tool_smoke_result;
#[path = "groups/verify_vocabulary/volume_population_result.rs"]
mod volume_population_result;
#[path = "groups/verify_vocabulary/workload_verdict.rs"]
mod workload_verdict;
