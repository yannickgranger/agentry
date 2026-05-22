//! Redis-backed [`LessonStore`] adapter.
//!
//! The durable storage variant of the lessons persistence port. Stores the
//! full typed [`Lesson`] as a serde_json string keyed
//! `agentry:lessons:<lesson_id>` and maintains a membership SET
//! `agentry:lessons:ids` so `relevant_for` can enumerate candidates without
//! a `SCAN`. `persist` upserts both idempotently (SET overwrites, SADD is a
//! no-op for an existing member), and `relevant_for` deserializes each
//! enumerated lesson and applies the SAME token-match predicate as
//! `MarkdownLessonsIndex` — both call the shared
//! [`orchestrator_types::lessons::lesson_matches`] /
//! [`orchestrator_types::lessons::lessons_tokenize`] so the markdown scan and
//! the redis scan never drift into two algorithms.
//!
//! See `specs/concepts/lessons.md ## LessonStore` and `### RedisLessonStore`.

use async_trait::async_trait;
use orchestrator_types::lessons::{lesson_matches, lessons_tokenize, Lesson, LessonStore};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Key prefix for the per-lesson record (`agentry:lessons:<lesson_id>`).
const LESSON_KEY_PREFIX: &str = "agentry:lessons:";

/// Membership index: a redis SET of every persisted lesson id.
const LESSON_IDS_KEY: &str = "agentry:lessons:ids";

/// [`LessonStore`] over a redis [`ConnectionManager`]. See module docs for
/// the schema.
pub struct RedisLessonStore {
    conn: ConnectionManager,
}

impl RedisLessonStore {
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }

    fn lesson_key(id: &str) -> String {
        format!("{LESSON_KEY_PREFIX}{id}")
    }
}

#[async_trait]
impl LessonStore for RedisLessonStore {
    async fn persist(&mut self, lesson: &Lesson) -> Result<(), String> {
        let key = Self::lesson_key(&lesson.id.0);
        let body = serde_json::to_string(lesson)
            .map_err(|e| format!("serialize lesson {}: {e}", lesson.id.0))?;
        // SET overwrites and SADD ignores an existing member, so persisting
        // the same id twice upserts the record without duplicating it.
        let _: () = self
            .conn
            .set(&key, body)
            .await
            .map_err(|e| format!("SET {key}: {e}"))?;
        let _: () = self
            .conn
            .sadd(LESSON_IDS_KEY, lesson.id.0.as_str())
            .await
            .map_err(|e| format!("SADD {LESSON_IDS_KEY} {}: {e}", lesson.id.0))?;
        Ok(())
    }

    async fn relevant_for(&self, payload: &str) -> Result<Vec<Lesson>, String> {
        let tokens = lessons_tokenize(payload);
        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        // ConnectionManager is cheaply cloneable (shares the underlying
        // multiplexed socket); clone it so the read path can issue commands
        // through the `&self` query contract.
        let mut conn = self.conn.clone();
        let ids: Vec<String> = conn
            .smembers(LESSON_IDS_KEY)
            .await
            .map_err(|e| format!("SMEMBERS {LESSON_IDS_KEY}: {e}"))?;

        let mut matches: Vec<Lesson> = Vec::new();
        for id in ids {
            let key = Self::lesson_key(&id);
            let raw: Option<String> = conn
                .get(&key)
                .await
                .map_err(|e| format!("GET {key}: {e}"))?;
            let Some(raw) = raw else {
                // Index entry without a backing record: skip rather than
                // fail the whole query.
                continue;
            };
            let lesson: Lesson = match serde_json::from_str(&raw) {
                Ok(l) => l,
                Err(err) => {
                    tracing::warn!(lesson_id = %id, error = %err, "skipping undeserializable lesson");
                    continue;
                }
            };
            if lesson_matches(&lesson, &tokens) {
                matches.push(lesson);
            }
        }

        matches.sort_by(|a, b| b.discovered_at.cmp(&a.discovered_at));
        Ok(matches)
    }
}
