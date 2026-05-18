//! post-mortem-clusterer-runner — diagnostic crew member that clusters
//! recent Failed verdicts by `Reason` discriminant inside a rolling
//! 7-day window and writes one `Lesson` markdown per trigger (#600).
//!
//! Reads the trigger brief id from the dream daemon's bundle, opens a
//! Redis connection via `orchestrator_infra::redis_io::connect`, then
//! delegates the clustering + Lesson write to the peer-tested
//! `cluster_and_write_lesson` helper in `agentry_role_runtime::
//! post_mortem_clusterer`.

use std::path::Path;

use agentry_role_runtime::post_mortem_clusterer::cluster_and_write_lesson;
use agentry_role_runtime::{emit_done, emit_event, pointer_str_or, read_bundle_value, DoneGuard};
use orchestrator_infra::{redis_io, Config};
use orchestrator_types::{BriefId, EventVerdict};
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    let failed_brief_id =
        pointer_str_or(&bundle, "/brief/payload/failed_brief_id", "brf_placeholder");

    let cfg = match Config::load() {
        Ok(c) => c,
        Err(err) => {
            emit_event(json!({
                "error": "Config::load failed",
                "detail": err.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let mut conn = match redis_io::connect(&cfg.redis).await {
        Ok(c) => c,
        Err(err) => {
            emit_event(json!({
                "error": "redis_io::connect failed",
                "detail": err.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let brief_id = BriefId(failed_brief_id.clone());
    match cluster_and_write_lesson(Path::new(WORKSPACE_DIR), &mut conn, &brief_id).await {
        Ok(path) => {
            emit_event(json!({
                "msg": "post_mortem_clusterer wrote Lesson",
                "path": path.display().to_string(),
                "lesson_id": path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                "failed_brief_id": failed_brief_id,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(err) => {
            emit_event(json!({
                "error": "cluster_and_write_lesson failed",
                "detail": err,
            }));
            emit_done(EventVerdict::Failed, None);
        }
    }
}
