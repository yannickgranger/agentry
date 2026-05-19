//! Live-redis verification of `project_event_to_signal` against REAL
//! trace events from a brief's `agentry:brief:<id>:trace` stream.
//!
//! Synthetic-fixture tests in `watchdog_test.rs` cover the shapes the
//! projection is designed to handle. This test pulls actual events from
//! a live brief's trace and asserts the invariants hold on every one,
//! plus measures the real compression ratio (the synthetic test asserts
//! ≥5× on a hand-authored fixture; this confirms the real-world ratio
//! is in the expected ballpark).
//!
//! Gated on `AGENTRY_TEST_REDIS_URL` like the rest of the crate's
//! redis-integration suite and `#[ignore]`d so the default `cargo test`
//! pass stays green without a Redis dependency. `AGENTRY_TEST_BRIEF_ID`
//! picks which brief's trace to sample; the test prints helpful
//! diagnostics on stderr (visible via `cargo test ... -- --ignored
//! --nocapture`).
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://default:$(cat
//! ~/.config/agentry/redis.password)@127.0.0.1:6380 \
//!  AGENTRY_TEST_BRIEF_ID=brf_work_620_cfdb_boot_invalidation_v2 \
//!  cargo test -p orchestrator-runtime --test watchdog_projection_live_test \
//!  -- --ignored --nocapture`

use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_runtime::watchdog::project_event_to_signal;
use redis::aio::ConnectionManager;

const DEFAULT_BRIEF_ID: &str = "brf_work_620_cfdb_boot_invalidation_v2";
const SAMPLE_COUNT: usize = 50;
const SIGNAL_LINE_MAX_CHARS: usize = 200;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn test_brief_id() -> String {
    std::env::var("AGENTRY_TEST_BRIEF_ID").unwrap_or_else(|_| DEFAULT_BRIEF_ID.into())
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("redis client");
    ConnectionManager::new(client).await.expect("redis conn")
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL) + a brief with trace events"]
async fn projection_invariants_hold_on_real_trace_events() {
    let Some(url) = test_redis_url() else {
        panic!("AGENTRY_TEST_REDIS_URL not set");
    };
    let brief_id = test_brief_id();
    let mut conn = open_conn(&url).await;

    let stream_key = format!("agentry:brief:{brief_id}:trace");
    let reply: redis::streams::StreamRangeReply = redis::cmd("XRANGE")
        .arg(&stream_key)
        .arg("-")
        .arg("+")
        .arg("COUNT")
        .arg(SAMPLE_COUNT)
        .query_async(&mut conn)
        .await
        .expect("XRANGE");

    assert!(
        !reply.ids.is_empty(),
        "no events at {stream_key} — set AGENTRY_TEST_BRIEF_ID to an active brief"
    );

    let mut total_raw = 0usize;
    let mut total_signal = 0usize;
    let mut sample_count = 0usize;
    let mut printed_samples = 0usize;

    eprintln!("\n=== Real-payload projection check ===");
    eprintln!("brief: {brief_id}");
    eprintln!("events sampled: {}\n", reply.ids.len());

    for entry in &reply.ids {
        let body = entry
            .map
            .get("event")
            .and_then(redis_value_as_str)
            .unwrap_or_default();
        if body.is_empty() {
            continue;
        }
        let raw_len = body.chars().count();
        let signal = project_event_to_signal(&body);
        let signal_len = signal.chars().count();

        // Invariants per spec.
        assert!(
            !signal.contains('\n'),
            "signal must not contain newline\nentry: {}\nsignal: {signal:?}",
            entry.id
        );
        assert!(
            !signal.contains('\r'),
            "signal must not contain CR\nentry: {}\nsignal: {signal:?}",
            entry.id
        );
        assert!(
            signal_len <= SIGNAL_LINE_MAX_CHARS + 1, // +1 for the ellipsis char
            "signal exceeds length cap ({signal_len} > {}): entry: {}\nsignal: {signal:?}",
            SIGNAL_LINE_MAX_CHARS,
            entry.id
        );
        assert!(
            !signal.is_empty(),
            "signal must never be empty\nentry: {}",
            entry.id
        );

        total_raw += raw_len;
        total_signal += signal_len;
        sample_count += 1;

        // Print first 8 + 2 largest-compression samples for human review.
        if printed_samples < 8 {
            eprintln!(
                "  [{} chars → {} chars, {}×] {}",
                raw_len,
                signal_len,
                raw_len / signal_len.max(1),
                signal
            );
            printed_samples += 1;
        }
    }

    assert!(sample_count > 0, "no projectable events found");

    let avg_raw = total_raw / sample_count;
    let avg_signal = total_signal / sample_count;
    let avg_ratio = avg_raw / avg_signal.max(1);

    eprintln!(
        "\n=== Aggregate over {sample_count} events ===\n  total raw    : {total_raw} chars\n  total signal : {total_signal} chars\n  avg raw      : {avg_raw} chars/event\n  avg signal   : {avg_signal} chars/event\n  avg ratio    : {avg_ratio}× compression\n"
    );

    // Headline assertion: real-world average compression on a coder
    // brief's trace should be at least 5×. If this drops below 5× on a
    // real payload, the synthetic fixture is misleading and the
    // projection misses a dominant shape — fail loud.
    assert!(
        avg_ratio >= 5,
        "real-payload compression ratio {avg_ratio}× is below the 5× floor — projection misses a dominant event shape"
    );
}
