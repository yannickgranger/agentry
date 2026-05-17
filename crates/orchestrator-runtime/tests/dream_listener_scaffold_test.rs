//! Integration tests for the dream-listener scaffold.
//!
//! Live-Redis test: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Run with:
//! `cargo test --package orchestrator-runtime --test dream_listener_scaffold_test -- --ignored`.

use ed25519_dalek::SigningKey;
use orchestrator_runtime::dream_listener::run_dream_listener;
use orchestrator_runtime::redis_io::connect;
use orchestrator_runtime::RedisConfig;
use rand_core::OsRng;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn fresh_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn scaffold_returns_ok_immediately() {
    let Some(url) = test_redis_url() else { return };
    let conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        run_dream_listener(conn, fresh_signing_key()),
    )
    .await
    .expect("dream listener scaffold must return within 1s");
    assert!(
        result.is_ok(),
        "scaffold must return Ok(()), got {result:?}"
    );
}
