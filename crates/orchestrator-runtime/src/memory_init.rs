//! Memory substrate initialization for Meilisearch-backed lessons / intents.
//!
//! Implements the per-target_repo Meilisearch index bring-up driven by
//! `captain memory init` (#919 M1). Creates both `intents-<slug>` and
//! `lessons-<slug>` indexes (Meilisearch index UIDs only allow alphanumerics,
//! hyphens, and underscores — the colon-style `intents:<slug>` in earlier
//! drafts was rejected by the server). See specs/concepts/lessons.md ##
//! LessonStore::Meilisearch for the two-index schema and the slug convention.

use meilisearch_sdk::errors::ErrorCode;

/// Meilisearch-backed LessonStore marker. Unit struct anchoring the
/// spec H2 — full LessonStore impl is the M3-M5 read/query work.
pub struct MeilisearchLessonStore;

/// Initialize the two-index-per-target_repo Meilisearch schema for the
/// given target_repo. Creates intents-<slug> and lessons-<slug> indexes with
/// the schemas defined in specs/concepts/lessons.md ### MeilisearchLessonStore.
/// Idempotent: re-running for the same slug is a no-op.
pub async fn init_meilisearch_indexes(
    client: &meilisearch_sdk::client::Client,
    target_repo: &str,
) -> anyhow::Result<()> {
    let slug = target_repo.replace('/', "-");
    let index_name_intents = format!("intents-{}", slug);
    let index_name_lessons = format!("lessons-{}", slug);

    let indices = [
        (
            index_name_intents.as_str(),
            "brief_id",
            &["pr_title", "pr_body", "verb_summary", "lesson_ids"] as &[_],
            &[
                "topology",
                "outcome",
                "rework_count",
                "finding_categories",
                "topic_tags",
            ] as &[_],
            &["submitted_at", "wall_seconds"] as &[_],
        ),
        (
            index_name_lessons.as_str(),
            "lesson_id",
            &["title", "body", "context"] as &[_],
            &["topic_tags", "severity", "category"] as &[_],
            &["created_at", "recurrence_count"] as &[_],
        ),
    ];

    for (name, primary_key, searchable, filterable, sortable) in indices {
        create_index_idempotent(client, name, primary_key).await?;
        let index = client.index(name);
        await_attribute_set(
            client,
            name,
            "searchable",
            index.set_searchable_attributes(searchable.iter().copied()),
        )
        .await?;
        await_attribute_set(
            client,
            name,
            "filterable",
            index.set_filterable_attributes(filterable.iter().copied()),
        )
        .await?;
        await_attribute_set(
            client,
            name,
            "sortable",
            index.set_sortable_attributes(sortable.iter().copied()),
        )
        .await?;
    }

    Ok(())
}

/// `create_index` with `IndexAlreadyExists` swallowed for idempotency.
/// First-run callers create the index; subsequent invocations for the
/// same slug observe the existing index without error.
async fn create_index_idempotent(
    client: &meilisearch_sdk::client::Client,
    name: &str,
    primary_key: &str,
) -> anyhow::Result<()> {
    let task_info = client.create_index(name, Some(primary_key)).await?;
    let task = task_info.wait_for_completion(client, None, None).await?;
    if task.is_failure() {
        let error = task.unwrap_failure();
        if error.error_code != ErrorCode::IndexAlreadyExists {
            anyhow::bail!("create_index {} failed: {}", name, error);
        }
    }
    Ok(())
}

/// Await the completion of an attribute-setter task (searchable /
/// filterable / sortable) and bail with `<setter> on <index> failed`
/// if Meilisearch reports a failure. Extracted from
/// `init_meilisearch_indexes` so the per-attribute-kind pattern
/// (set → wait → check) appears once at the call boundary instead
/// of three times nested inside the per-index loop per #1035.
async fn await_attribute_set(
    client: &meilisearch_sdk::client::Client,
    name: &str,
    setter: &str,
    task_info: impl std::future::Future<
        Output = Result<meilisearch_sdk::task_info::TaskInfo, meilisearch_sdk::errors::Error>,
    >,
) -> anyhow::Result<()> {
    let task = task_info
        .await?
        .wait_for_completion(client, None, None)
        .await?;
    if task.is_failure() {
        anyhow::bail!(
            "set_{}_attributes on {} failed: {}",
            setter,
            name,
            task.unwrap_failure()
        );
    }
    Ok(())
}
