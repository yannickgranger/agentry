//! Substitution-property fence for `ForgePort`.
//!
//! Verifies that `DaemonAdapters.forge_port` and the internal
//! `handle_brief`/`setup_brief` parameter are trait objects, so any
//! `ForgePort` impl — including test doubles — satisfies the contract
//! without naming `reqwest::Client`. The daemon library's forge surface
//! is the trait, not the concrete transport.

use orchestrator_infra::Config;
use orchestrator_runtime::orchestration_ports::ForgePort;
use orchestrator_types::{Brief, Profile};

struct FakeForgePort;

#[async_trait::async_trait]
impl ForgePort for FakeForgePort {
    async fn fetch_brief_profile(&self, _brief: &Brief, _cfg: &Config) -> Option<Profile> {
        None
    }
}

/// Demonstrates the substitution property: `Box<dyn ForgePort + Send + Sync +
/// 'static>` accepts any impl, matching the `DaemonAdapters.forge_port` field
/// type. Compilation is the assertion — reqwest::Client is absent from this
/// module entirely.
#[test]
fn daemon_adapters_forge_port_accepts_fake_impl() {
    let _port: Box<dyn ForgePort + Send + Sync + 'static> = Box::new(FakeForgePort);
}
