//! Clustered test aggregator — `providers` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.
#[path = "groups/providers/providers_gemini.rs"]
mod providers_gemini;
#[path = "groups/providers/providers_grok.rs"]
mod providers_grok;
#[path = "groups/providers/providers_mistral.rs"]
mod providers_mistral;
#[path = "groups/providers/providers_mock.rs"]
mod providers_mock;
#[path = "groups/providers/providers_mod.rs"]
mod providers_mod;
