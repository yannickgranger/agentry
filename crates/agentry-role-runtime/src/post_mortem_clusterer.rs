//! Real clustering for the post-mortem-clusterer-runner binary (#600).
//!
//! Reads recent Failed verdicts from `agentry:verdicts`, fetches each brief's
//! typed `BriefStateRecord.state.reason` from `agentry:brief:<id>:state`, and
//! clusters by `Reason` discriminant kind within a rolling time window. Emits
//! one [`Lesson`] per trigger:
//!
//! * `>= CLUSTER_THRESHOLD` briefs sharing the trigger's discriminant →
//!   `LessonKind::RepeatedFailure` with every matched brief id in `evidence`.
//! * Below threshold → still a `LessonKind::RepeatedFailure` Lesson with the
//!   single trigger brief id as `evidence`, summary marked `isolated` so the
//!   dreaming-loop invariant "every brief.failed → at least one Lesson" holds.
//!
//! Lives in the lib crate so the peer test at
//! `crates/agentry-role-runtime/tests/post_mortem_clusterer_test.rs` can reach
//! it without touching the `src/bin/` file (the
//! `arch-ban-inline-cfg-test-in-src` rule forbids inline `#[cfg(test)]`
//! modules under `src/`).

use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use redis::aio::ConnectionManager;
use redis::AsyncCommands;

use orchestrator_types::lessons::{Lesson, LessonId, LessonKind};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId, LessonStatus, Verdict, VerdictKind};

/// Default rolling window for clustering (seconds). Env-overridable via
/// `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS`. Per `specs/concepts/dreaming.md`.
const DEFAULT_WINDOW_SECONDS: u64 = 7 * 24 * 3600;
const CLUSTER_THRESHOLD: usize = 3;
const MAX_VERDICTS_TO_SCAN: usize = 200;
const SUMMARY_MAX_LEN: usize = 120;

/// Generate a `lsn_<8 hex>` id from the current time.
fn fresh_lesson_id() -> LessonId {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    nanos.hash(&mut hasher);
    let h = hasher.finish();
    LessonId(format!("lsn_{:08x}", (h & 0xFFFF_FFFF) as u32))
}

/// Serialize a [`Lesson`] as YAML frontmatter — three dashes, body, three
/// dashes. Format must match what `MarkdownLessonsIndex` consumes.
fn render_lesson_markdown(lesson: &Lesson) -> String {
    let kind_str = match lesson.kind {
        LessonKind::RepeatedFailure => "repeated_failure",
        LessonKind::DoctrineGap => "doctrine_gap",
        LessonKind::FenceGap => "fence_gap",
        LessonKind::SplitBrain => "split_brain",
        LessonKind::DriftFromSpec => "drift_from_spec",
        LessonKind::BoyScoutDebt => "boy_scout_debt",
    };
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("id: {}\n", lesson.id.0));
    out.push_str(&format!("kind: {kind_str}\n"));
    out.push_str(&format!("summary: {}\n", yaml_quote(&lesson.summary)));
    match &lesson.status {
        LessonStatus::Provisional => out.push_str("status: provisional\n"),
        LessonStatus::Accepted => out.push_str("status: accepted\n"),
        LessonStatus::Rejected { rationale } => {
            out.push_str("status:\n");
            out.push_str("  rejected:\n");
            out.push_str(&format!("    rationale: {}\n", yaml_quote(rationale)));
        }
    }
    out.push_str("evidence:\n");
    for ev in &lesson.evidence {
        out.push_str(&format!("  - {}\n", ev.0));
    }
    out.push_str(&format!(
        "discovered_at: {}\n",
        lesson.discovered_at.to_rfc3339()
    ));
    if let Some(fence) = &lesson.proposed_fence {
        out.push_str(&format!("proposed_fence: {}\n", yaml_quote(fence)));
    }
    if let Some(sup) = &lesson.superseded_by {
        out.push_str(&format!("superseded_by: {}\n", sup.0));
    }
    out.push_str("---\n");
    out
}

/// Minimal YAML string quoting — wrap in double quotes and escape `\` and `"`.
fn yaml_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Read the last N entries from `agentry:verdicts` (XREVRANGE) and return
/// only `VerdictKind::Failed` brief ids whose `at` falls within
/// `window_seconds` of `now()`.
///
/// Graceful degradation: on Redis error returns `Vec::new()` and prints a
/// WARN line to stderr. Malformed entries are silently skipped.
pub(crate) async fn recent_failed_briefs(
    conn: &mut ConnectionManager,
    window_seconds: u64,
) -> Vec<BriefId> {
    let reply: redis::streams::StreamRangeReply = match conn
        .xrevrange_count("agentry:verdicts", "+", "-", MAX_VERDICTS_TO_SCAN)
        .await
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("WARN post_mortem_clusterer: XREVRANGE agentry:verdicts failed: {e}");
            return Vec::new();
        }
    };

    let cutoff =
        now() - chrono::Duration::seconds(i64::try_from(window_seconds).unwrap_or(i64::MAX));
    let mut out = Vec::new();
    for entry in reply.ids {
        let Some(value) = entry.map.get("verdict") else {
            continue;
        };
        let body = match value {
            redis::Value::BulkString(b) => match std::str::from_utf8(b) {
                Ok(s) => s.to_string(),
                Err(_) => continue,
            },
            redis::Value::SimpleString(s) => s.clone(),
            _ => continue,
        };
        let Ok(v) = serde_json::from_str::<Verdict>(&body) else {
            continue;
        };
        if !matches!(v.kind, VerdictKind::Failed) {
            continue;
        }
        if v.at < cutoff {
            continue;
        }
        out.push(v.brief);
    }
    out
}

/// Read `agentry:brief:<id>:state` and return the typed [`Reason`] when the
/// state is [`BriefState::Failed`].
///
/// Returns `None` on Redis error, missing key, parse error, or non-Failed
/// state. Redis errors emit a WARN line to stderr.
pub(crate) async fn read_failure_reason(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
) -> Option<Reason> {
    let key = format!("agentry:brief:{}:state", brief_id.0);
    let raw: Option<String> = match conn.get(&key).await {
        Ok(v) => v,
        Err(e) => {
            eprintln!("WARN post_mortem_clusterer: GET {key} failed: {e}");
            return None;
        }
    };
    let raw = raw?;
    let record: BriefStateRecord = serde_json::from_str(&raw).ok()?;
    match record.state {
        BriefState::Failed { reason } => Some(reason),
        _ => None,
    }
}

/// Stable string name of a [`Reason`] variant (discriminant key for
/// clustering). Match is exhaustive on purpose: when a new `Reason` variant
/// is added, this arm becomes a compile error so the gap is surfaced rather
/// than silently miss-clustered.
pub(crate) fn reason_discriminant(reason: &Reason) -> &'static str {
    match reason {
        Reason::BudgetExhausted => "budget_exhausted",
        Reason::AbortRequested { .. } => "abort_requested",
        Reason::AcceptanceFailed { .. } => "acceptance_failed",
        Reason::PreflightSmell => "preflight_smell",
        Reason::DaemonError { .. } => "daemon_error",
        Reason::IntakeRejected { .. } => "intake_rejected",
        Reason::DaemonRestartedDuringExecution => "daemon_restarted_during_execution",
        Reason::ContainerSHAStaleness { .. } => "container_sha_staleness",
        Reason::CaptainRejectedDisagreement { .. } => "captain_rejected_disagreement",
        Reason::TopologyInvalid { .. } => "topology_invalid",
    }
}

/// Build a [`Lesson`] for the given evidence cluster. When
/// `evidence.len() >= CLUSTER_THRESHOLD` the summary names the repeated
/// pattern; otherwise the summary marks the lesson `isolated`. Both branches
/// emit `LessonKind::RepeatedFailure` — the single-evidence isolated case
/// preserves the dreaming-loop invariant that every `brief.failed` trigger
/// produces at least one Lesson.
///
/// Panics in debug if `evidence` is empty (the `Lesson` invariant) — the
/// caller is responsible for always including the trigger brief id.
pub(crate) fn build_lesson(
    failed_brief_id: &BriefId,
    reason_kind: &'static str,
    evidence: Vec<BriefId>,
) -> Lesson {
    assert!(
        !evidence.is_empty(),
        "build_lesson: evidence must be non-empty"
    );
    let summary = if evidence.len() >= CLUSTER_THRESHOLD {
        format!(
            "repeated {reason_kind} across {} briefs (trigger {})",
            evidence.len(),
            failed_brief_id.0
        )
    } else {
        format!("isolated {reason_kind} on {}", failed_brief_id.0)
    };
    let summary = truncate_summary(summary);
    assert!(
        summary.len() <= SUMMARY_MAX_LEN,
        "Lesson.summary exceeds {SUMMARY_MAX_LEN} chars"
    );
    let mut lesson = Lesson {
        id: fresh_lesson_id(),
        kind: LessonKind::RepeatedFailure,
        summary,
        status: LessonStatus::Provisional,
        evidence,
        proposed_fence: None,
        discovered_at: now(),
        superseded_by: None,
    };
    lesson.status = crate::lesson_council::deliberate(&lesson);
    // Slice A of #602 — inline fence-proposer with anti-bias gate.
    // Drafts a candidate fence based on LessonKind, runs 3 anti-bias
    // pattern checks. Attaches Some(candidate) or leaves None if rejected.
    // Future: separate fence-proposer-agentry role-runner with claude-driven drafting.
    if matches!(
        lesson.status,
        orchestrator_types::lesson_status::LessonStatus::Accepted
    ) && lesson.proposed_fence.is_none()
    {
        lesson.proposed_fence = crate::fence_proposer::propose_fence(&lesson);
    }
    lesson
}

fn truncate_summary(mut s: String) -> String {
    while s.len() > SUMMARY_MAX_LEN {
        s.pop();
    }
    s
}

/// Read the cluster window seconds from
/// `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS` or fall back to
/// [`DEFAULT_WINDOW_SECONDS`].
fn window_seconds_from_env() -> u64 {
    std::env::var("AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(DEFAULT_WINDOW_SECONDS)
}

/// Top-level entrypoint. Reads the trigger brief's typed failure reason,
/// scans recent Failed verdicts within the rolling window, clusters by
/// reason discriminant, builds a [`Lesson`] (cluster or isolated), and
/// writes it to `<workspace>/lessons/<lesson_id>.md`.
///
/// Graceful degradation: any Redis or parse failure produces an isolated
/// Lesson with the trigger brief id as the sole evidence. The function
/// only returns `Err` for filesystem failures on the lessons-dir write
/// path — those are the operator's signal that the workspace is unusable.
pub async fn cluster_and_write_lesson(
    workspace: &Path,
    conn: &mut ConnectionManager,
    failed_brief_id: &BriefId,
) -> Result<PathBuf, String> {
    let window = window_seconds_from_env();

    let trigger_reason = read_failure_reason(conn, failed_brief_id).await;

    let lesson = match trigger_reason {
        Some(reason) => {
            let trigger_kind = reason_discriminant(&reason);
            let candidates = recent_failed_briefs(conn, window).await;

            let mut cluster: Vec<BriefId> = Vec::new();
            let mut seen: HashSet<BriefId> = HashSet::new();
            cluster.push(failed_brief_id.clone());
            seen.insert(failed_brief_id.clone());
            for candidate in candidates {
                if seen.contains(&candidate) {
                    continue;
                }
                if let Some(r) = read_failure_reason(conn, &candidate).await {
                    if reason_discriminant(&r) == trigger_kind {
                        seen.insert(candidate.clone());
                        cluster.push(candidate);
                    }
                }
            }
            build_lesson(failed_brief_id, trigger_kind, cluster)
        }
        None => build_lesson(failed_brief_id, "unknown", vec![failed_brief_id.clone()]),
    };

    let lessons_dir = workspace.join("lessons");
    fs::create_dir_all(&lessons_dir).map_err(|e| format!("create lessons dir failed: {e}"))?;
    let body = render_lesson_markdown(&lesson);
    let path = lessons_dir.join(format!("{}.md", lesson.id.0));
    fs::write(&path, body).map_err(|e| format!("write lesson file failed: {e}"))?;
    Ok(path)
}
