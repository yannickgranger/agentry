//! Memory substrate query path for Meilisearch-backed intents / lessons.
//!
//! Implements `captain memory query` (M5 of #474, #923). Performs two
//! sequential full-text searches — intents index first, lessons index second
//! — and returns a `QueryResults` struct serialised to JSON by the caller.
//! Short-circuits on the first failure because both index failures share the
//! same root cause (meili unreachable / auth wrong) and surfacing the second
//! error after the first is noise.

use anyhow::Context;
use serde::Serialize;

/// Per-hit result from the intents index, carrying the raw meili document
/// and its ranking score.
#[derive(Serialize)]
pub struct IntentHit {
    pub document: serde_json::Value,
    pub score: f64,
}

/// Per-hit result from the lessons index, carrying the raw meili document
/// and its ranking score.
#[derive(Serialize)]
pub struct LessonHit {
    pub document: serde_json::Value,
    pub score: f64,
}

/// Aggregated results from a single `captain memory query` call.
#[derive(Serialize)]
pub struct QueryResults {
    pub intents: Vec<IntentHit>,
    pub lessons: Vec<LessonHit>,
}

/// Search both the intents and lessons Meilisearch indexes for `intent`.
///
/// Index UIDs follow the hyphen convention established by #1075:
/// `intents-<slug>` and `lessons-<slug>` where slug is
/// `target_repo.replace('/', "-")`.
///
/// Short-circuit-on-first-failure: if the intents search fails the function
/// returns immediately without attempting the lessons search (intended
/// behavior — both failures share the same root cause).
pub async fn query_intents_and_lessons(
    client: &meilisearch_sdk::client::Client,
    target_repo: &str,
    intent: &str,
    limit_intents: u32,
    limit_lessons: u32,
) -> anyhow::Result<QueryResults> {
    let slug = target_repo.replace('/', "-");
    let intents_uid = format!("intents-{}", slug);
    let lessons_uid = format!("lessons-{}", slug);

    let intent_results = client
        .index(&intents_uid)
        .search()
        .with_query(intent)
        .with_limit(limit_intents as usize)
        .with_show_ranking_score(true)
        .execute::<serde_json::Value>()
        .await
        .with_context(|| format!("meilisearch search on index {} failed", intents_uid))?;

    let intents: Vec<IntentHit> = intent_results
        .hits
        .into_iter()
        .map(|hit| IntentHit {
            score: hit.ranking_score.unwrap_or(0.0),
            document: hit.result,
        })
        .collect();

    let lesson_results = client
        .index(&lessons_uid)
        .search()
        .with_query(intent)
        .with_limit(limit_lessons as usize)
        .with_show_ranking_score(true)
        .execute::<serde_json::Value>()
        .await
        .with_context(|| format!("meilisearch search on index {} failed", lessons_uid))?;

    let lessons: Vec<LessonHit> = lesson_results
        .hits
        .into_iter()
        .map(|hit| LessonHit {
            score: hit.ranking_score.unwrap_or(0.0),
            document: hit.result,
        })
        .collect();

    Ok(QueryResults { intents, lessons })
}
