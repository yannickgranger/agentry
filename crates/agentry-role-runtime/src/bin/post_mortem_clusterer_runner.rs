//! post-mortem-clusterer-runner — dummy diagnostic crew member for the
//! self-improvement loop tracer (#599b). Writes one hardcoded `Lesson`
//! markdown into `<workspace>/lessons/` and exits `Shipped`.
//!
//! No daemon listener wiring, no captain ground extension — those land in
//! #599c. The role is invokable under the `agentry-self-dream-v0` topology
//! but is NOT auto-fired by any verdict subscription in this slice.
//!
//! Mirrors `null_agent.rs` for the minimal-runner shape (DoneGuard +
//! emit_event + emit_done) and delegates the lesson write to the
//! `post_mortem_clusterer::write_dummy_lesson` pure helper so the peer
//! integration test can exercise it against a tempdir.

use std::path::Path;

use agentry_role_runtime::post_mortem_clusterer::write_dummy_lesson;
use agentry_role_runtime::{emit_done, emit_event, pointer_str_or, read_bundle_value, DoneGuard};
use orchestrator_types::EventVerdict;
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    // The dream daemon (lands in #599c) will inject `failed_brief_id` on
    // the bundle's payload. Until then, default to a literal placeholder
    // so the runner is testable in isolation.
    let failed_brief_id =
        pointer_str_or(&bundle, "/brief/payload/failed_brief_id", "brf_placeholder");

    match write_dummy_lesson(Path::new(WORKSPACE_DIR), &failed_brief_id) {
        Ok(path) => {
            emit_event(json!({
                "msg": "dummy clusterer wrote Lesson",
                "path": path.display().to_string(),
                "lesson_id": path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                "evidence": [failed_brief_id],
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(err) => {
            emit_event(json!({
                "error": "write_dummy_lesson failed",
                "detail": err,
            }));
            emit_done(EventVerdict::Failed, None);
        }
    }
}
