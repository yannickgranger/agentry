//! Dream listener — consumes terminal Failed verdicts and dispatches
//! a meta-captain brief into `agentry-self-dream-v0`. v0 SCAFFOLD:
//! the loop body is a TODO; only the signature + bootstrap-friendly
//! Ok(()) return ship in this brief. The XREAD + filter + dispatch
//! logic lands in 599c-listener-fill.

use crate::Result;
use ed25519_dalek::SigningKey;
use redis::aio::ConnectionManager;

/// Subscribe to `agentry:verdicts`, filter for `VerdictKind::Failed`,
/// and dispatch a meta-captain brief into the `agentry-self-dream-v0`
/// topology. v0 is a no-op scaffold returning Ok(()) immediately —
/// the real impl lands in a follow-up brief.
pub async fn run_dream_listener(_conn: ConnectionManager, _signing_key: SigningKey) -> Result<()> {
    tracing::info!("dream_listener: scaffold (no-op v0; real impl lands in 599c-listener-fill)");
    Ok(())
}
