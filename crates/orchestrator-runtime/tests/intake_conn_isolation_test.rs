//! Fence — the daemon intake loop's blocking `read_next_brief` must run on a
//! DEDICATED `IntakeConn`, never the dispatch `conn` it clones into
//! `handle_brief`.
//!
//! A blocking `XREAD` occupies the single multiplexed client socket for its
//! whole block window, so every per-step dispatch read (`compute_ready`,
//! `partition_by_precondition`, `messages_by_role_from_trace`, `prepare_runs`)
//! sharing that socket is client-side-serialized behind it — the live
//! 2026-05-29 ~5s/step stall (block_ms = 5_000). monitoring.md's
//! connection-ownership invariant forbids this; this test is the
//! source-level regression guard (graph-specs + the `IntakeConn` newtype +
//! the cfdb/arch-check fence are the others).

use std::fs;
use std::path::PathBuf;

fn read(rel: &str) -> String {
    // CARGO_MANIFEST_DIR = <root>/crates/orchestrator-runtime
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn intake_loop_blocking_read_uses_dedicated_intake_conn() {
    let src = read("src/brief_sequencer.rs");
    assert!(
        src.contains("IntakeConn::connect"),
        "the intake loop must open a DEDICATED IntakeConn (mirrors the projector's \
         own redis_io::connect) for the blocking read"
    );
    assert!(
        src.contains("read_next_brief(&mut intake_conn"),
        "the blocking read_next_brief must run on the dedicated intake_conn"
    );
    assert!(
        !src.contains("read_next_brief(&mut conn"),
        "the blocking read_next_brief must NOT run on the shared dispatch `conn` — \
         that serializes every handle_brief read behind the 5s XREAD block"
    );
}

#[test]
fn read_next_brief_signature_requires_intake_conn() {
    let src = read("../orchestrator-infra/src/redis_io.rs");
    assert!(
        src.contains("conn: &mut IntakeConn"),
        "read_next_brief must take `&mut IntakeConn` so the shared dispatch \
         ConnectionManager cannot be passed to a blocking reader (compiler fence)"
    );
}
