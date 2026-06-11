//! Asserts the `unwrap_or_else(|poison| poison.into_inner())` recovery
//! pattern on the `State` SQLite connection mutex: a prior panic that
//! poisons the lock must NOT cascade into a panic on subsequent calls to
//! `upsert_agent`, `update_last_event_at`, `mark_terminated`,
//! `add_cohort_label`, or `query` — each is on the hot path of the
//! daemon projector and cli_agents surfaces.
//!
//! Mirrors `workspace_bare_clone_poison.rs` in shape. The test reaches
//! the private `Arc<Mutex<Connection>>` via `State::__conn_for_test`
//! (see `state.rs`); inline `#[cfg(test)] mod tests` in src/ is banned
//! by `arch-ban-inline-cfg-test-in-src`.

use chrono::Utc;
use orchestrator_runtime::state::{open_or_init, AgentRow};
use std::panic;
use std::thread;
use tempfile::tempdir;

fn sample_row(id: &str) -> AgentRow {
    AgentRow {
        agent_id: id.into(),
        brief_id: "brf_poison_test".into(),
        role_name: "coder".into(),
        project: None,
        started_at: Utc::now(),
        last_event_at: Utc::now(),
        status: "running".into(),
        verdict: None,
        exit_code: None,
        cohort_labels: vec![],
    }
}

#[tokio::test]
async fn state_mutex_recovers_from_poison() {
    let dir = tempdir().expect("tmp dir");
    let path = dir.path().join("state_poison.db");
    let s = open_or_init(&path).expect("open");

    // Insert a row first so subsequent operations are meaningful.
    s.upsert_agent(&sample_row("agt_pre_poison"))
        .await
        .expect("pre-poison upsert");

    // Poison the mutex from a separate thread that panics while holding the lock.
    let conn_arc = s.__conn_for_test();
    let handle = thread::spawn(move || {
        let _ = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            let _g = conn_arc.lock().expect("acquire state conn for poisoning");
            panic!("intentional panic to poison the state mutex");
        }));
    });
    handle.join().expect("poison thread joinable");

    assert!(
        s.__conn_for_test().is_poisoned(),
        "state mutex should be poisoned after the panicking thread joined"
    );

    // Every public method should now succeed — not panic — on a poisoned mutex.
    s.upsert_agent(&sample_row("agt_post_poison"))
        .await
        .expect("upsert_agent recovers from poison");

    s.update_last_event_at("agt_post_poison", Utc::now())
        .await
        .expect("update_last_event_at recovers from poison");

    s.add_cohort_label("agt_post_poison", "fleet:self-host")
        .await
        .expect("add_cohort_label recovers from poison");

    s.mark_terminated("agt_post_poison", "shipped", Some(0))
        .await
        .expect("mark_terminated recovers from poison");

    let rows = s
        .query("SELECT agent_id FROM agents WHERE agent_id = 'agt_post_poison'")
        .await
        .expect("query recovers from poison");
    assert_eq!(rows.len(), 1, "post-poison row must be readable");
}
