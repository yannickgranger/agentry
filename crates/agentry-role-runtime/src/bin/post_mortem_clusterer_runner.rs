//! post-mortem-clusterer-runner — diagnostic crew member that clusters
//! recent Failed verdicts by `Reason` discriminant inside a rolling
//! 7-day window and persists one `Lesson` per trigger (#600).
//!
//! Reads the trigger brief id from the dream daemon's bundle, opens a
//! Redis connection via `orchestrator_infra::redis_io::connect`, then
//! delegates the clustering + durable Lesson persistence (via the
//! `LessonStore` port, backed by `RedisLessonStore`) to the peer-tested
//! `cluster_and_persist_lesson` helper in `agentry_role_runtime::
//! post_mortem_clusterer`.

use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::post_mortem_clusterer::cluster_and_persist_lesson;
use agentry_role_runtime::trace::{emit_done, emit_event, DoneGuard};
use orchestrator_infra::lesson_store_redis::RedisLessonStore;
use orchestrator_infra::{redis_io, Config};
use orchestrator_types::{BriefId, EventVerdict};
use serde_json::json;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    let failed_brief_id = pointer_str_or(
        &bundle,
        "/brief/payload/evidence/failed_brief_id",
        "brf_placeholder",
    );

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

    let mut store = RedisLessonStore::new(conn.clone());

    let brief_id = BriefId(failed_brief_id.clone());
    match cluster_and_persist_lesson(&mut conn, &mut store, &brief_id, None).await {
        Ok(lesson_id) => {
            emit_event(json!({
                "msg": "post_mortem_clusterer persisted Lesson",
                "lesson_id": lesson_id.0,
                "failed_brief_id": failed_brief_id,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(err) => {
            emit_event(json!({
                "error": "cluster_and_persist_lesson failed",
                "detail": err,
            }));
            emit_done(EventVerdict::Failed, None);
        }
    }
}
