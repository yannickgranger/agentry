//! Clustered test aggregator — `precommit` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.
#[path = "groups/precommit/ac_verifier.rs"]
mod ac_verifier;
#[path = "groups/precommit/batch_callers_parse.rs"]
mod batch_callers_parse;
#[path = "groups/precommit/callers_gate.rs"]
mod callers_gate;
#[path = "groups/precommit/dead_pub_check_parser.rs"]
mod dead_pub_check_parser;
#[path = "groups/precommit/lib.rs"]
mod lib;
#[path = "groups/precommit/ship_e2e.rs"]
mod ship_e2e;
