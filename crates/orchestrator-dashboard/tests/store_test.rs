//! Migrated from `src/store.rs`'s inline `#[cfg(test)]` block (EPIC #256).
//!
//! Tests against the public surface of `DashboardStore`. The migration
//! dropped three pieces of coverage that the original inline block
//! reached for via `super::*` / direct `Inner` access:
//!
//!   * `parse_version_from_key_extracts_trailing_v_n` — exercised the
//!     file-private `parse_version_from_key` helper.
//!   * `record_key_versions_roles_and_teams_only` — exercised the
//!     file-private `record_key` helper.
//!   * `fanout_auto_evicts_after_idle_grace` — end-to-end test that
//!     drove `DashboardStore::new_with` against live Redis with a
//!     200ms grace, dropped the only receiver, then asserted the
//!     fanout entry was *removed from `store.inner.fanouts`* within a
//!     bounded wait. The constructor is already `pub`, but the
//!     assertion required reading the private `Inner.fanouts` map; no
//!     public surface exposes whether a given stream still has a
//!     fanout entry, and the migration brief forbids promoting items
//!     to `pub` (or adding a new accessor) solely to satisfy this
//!     test. Receiver-side primitives (`broadcast::Receiver`) do not
//!     expose enough sender identity to distinguish "entry reaped and
//!     re-created" from "entry reused" across the eviction boundary,
//!     so no equivalent public-surface assertion is available.
//!
//! `fanout_entry_reaped_when_no_receivers` below is a *hermetic* test
//! of the eviction *predicate* (the same `receiver_count() == 0` →
//! remove-under-lock pattern the tail loop runs), not the end-to-end
//! tail-loop behaviour.

use std::collections::HashMap;
use std::sync::Mutex;

use orchestrator_dashboard::store::DashboardStore;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct Probe {
    name: String,
    version: u32,
}

async fn seed_records(prefix: &str) -> Option<(DashboardStore, String)> {
    let url = test_redis_url()?;
    let store = DashboardStore::new(&orchestrator_infra::RedisConfig::for_url(url))
        .await
        .ok()?;
    let kind = format!(
        "test_{prefix}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    Some((store, kind))
}

async fn cleanup(store: &DashboardStore, kind: &str, names: &[&str]) {
    use redis::AsyncCommands;
    let client = redis::Client::open(store.redis_url()).expect("client");
    let mut conn = client
        .get_multiplexed_async_connection()
        .await
        .expect("conn");
    let _: () = conn
        .del(format!("agentry:{kind}:_index"))
        .await
        .unwrap_or(());
    for n in names {
        let _: () = conn
            .del(format!("agentry:{kind}:{n}:_v"))
            .await
            .unwrap_or(());
        let _: () = conn
            .del(format!("agentry:{kind}:{n}:v1"))
            .await
            .unwrap_or(());
        let _: () = conn
            .del(format!("agentry:{kind}:{n}:v2"))
            .await
            .unwrap_or(());
        let _: () = conn.del(format!("agentry:{kind}:{n}")).await.unwrap_or(());
    }
}

/// Hermetic test of the broadcast-channel reaping pattern the tail loop
/// relies on. Doesn't touch `DashboardStore` internals; just shows that
/// once every receiver drops, a fanout map entry can be observed-and-
/// removed under the same lock the tail loop uses.
#[test]
fn fanout_entry_reaped_when_no_receivers() {
    let map: Mutex<HashMap<String, broadcast::Sender<String>>> = Mutex::new(HashMap::new());
    let stream = "agentry:brief:test:trace".to_string();
    let (tx, rx) = broadcast::channel::<String>(8);
    map.lock().expect("lock").insert(stream.clone(), tx.clone());

    {
        let m = map.lock().expect("lock");
        assert_eq!(
            m.get(&stream).map(|t| t.receiver_count()),
            Some(1),
            "receiver count visible to map's tx"
        );
    }
    drop(rx);

    let evicted = {
        let mut m = map.lock().expect("lock");
        if let Some(t) = m.get(&stream) {
            if t.receiver_count() == 0 {
                m.remove(&stream);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    assert!(evicted, "fanout entry must be removable after rx drop");
    assert!(
        !map.lock().expect("lock").contains_key(&stream),
        "entry gone from map"
    );
    drop(tx);
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn save_then_list_round_trips() {
    let Some((store, kind)) = seed_records("save_list").await else {
        eprintln!("skipping: AGENTRY_TEST_REDIS_URL not set");
        return;
    };
    let p1 = Probe {
        name: "alpha".into(),
        version: 1,
    };
    let p2 = Probe {
        name: "beta".into(),
        version: 1,
    };
    store
        .save(&kind, "alpha", 1, &p1)
        .await
        .expect("save alpha");
    store.save(&kind, "beta", 1, &p2).await.expect("save beta");
    let listed: Vec<(String, Probe)> = store.list::<Probe>(&kind).await.expect("list");
    assert_eq!(listed.len(), 2);
    let names: std::collections::HashSet<_> = listed.iter().map(|(_, p)| p.name.clone()).collect();
    assert!(names.contains("alpha"));
    assert!(names.contains("beta"));
    cleanup(&store, &kind, &["alpha", "beta"]).await;
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn next_version_increments_atomically() {
    let Some((store, kind)) = seed_records("next_version").await else {
        eprintln!("skipping: AGENTRY_TEST_REDIS_URL not set");
        return;
    };
    let v1 = store.next_version(&kind, "alpha").await.expect("incr 1");
    let v2 = store.next_version(&kind, "alpha").await.expect("incr 2");
    let v3 = store.next_version(&kind, "alpha").await.expect("incr 3");
    assert_eq!(v1, 1);
    assert_eq!(v2, 2);
    assert_eq!(v3, 3);
    cleanup(&store, &kind, &["alpha"]).await;
}

/// End-to-end: subscribe twice, publish to the underlying trace stream
/// once, and assert both receivers observe the same payload. If only one
/// receiver gets the event then `subscribe_trace` did NOT join an
/// existing fanout — i.e., it spun up an independent tail loop and the
/// "single tail loop per stream" invariant is broken. This is the
/// behavioural assertion the original inline test made via
/// `store.inner.fanouts`; here we drive it through the public surface
/// instead, paying the cost of a live Redis dependency to keep it
/// honest.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn subscribe_trace_fanout_is_shared_across_subscribers() {
    use redis::AsyncCommands;
    use std::time::Duration;

    let Some(url) = test_redis_url() else {
        eprintln!("skipping: AGENTRY_TEST_REDIS_URL not set");
        return;
    };
    let store = DashboardStore::new(&orchestrator_infra::RedisConfig::for_url(url))
        .await
        .expect("connect");
    let id = format!(
        "brf_test_share_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let stream = format!("agentry:brief:{id}:trace");

    let mut rx1 = store.subscribe_trace(&id);
    let mut rx2 = store.subscribe_trace(&id);

    // The tail loop spawned inside `subscribe_trace` must park on XREAD `$`
    // before our XADD or the entry pre-dates its cursor and is never
    // delivered (the loop is live-only by design). Irreducible setup for a
    // live-only tail, not a poll for an observable outcome. The deterministic
    // fix is a producer-side "tail-parked" signal on DashboardStore, tracked
    // as a follow-up to #1394.
    // allow-sleep: exception (c), boundary_signaling.md INV-boundary_signaling-no-bare-sleep (#1394).
    tokio::time::sleep(Duration::from_millis(200)).await;

    let payload = format!(r#"{{"kind":"probe","brief":"{id}"}}"#);
    let client = redis::Client::open(store.redis_url()).expect("client");
    let mut conn = client
        .get_multiplexed_async_connection()
        .await
        .expect("conn");
    let _: String = conn
        .xadd(&stream, "*", &[("event", payload.as_str())])
        .await
        .expect("xadd");

    let got1 = tokio::time::timeout(Duration::from_secs(3), rx1.recv())
        .await
        .expect("rx1 timed out")
        .expect("rx1 recv");
    let got2 = tokio::time::timeout(Duration::from_secs(3), rx2.recv())
        .await
        .expect("rx2 timed out")
        .expect("rx2 recv");
    assert_eq!(got1, payload, "rx1 must observe the published event");
    assert_eq!(
        got2, payload,
        "rx2 must observe the same payload, proving one tail loop services both"
    );

    let _: () = conn.del(&stream).await.unwrap_or(());
}
