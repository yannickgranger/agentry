//! Pure helpers for the post-mortem-clusterer-runner binary (#599b).
//!
//! The dummy diagnostic crew member: writes one hardcoded `Lesson` markdown
//! file under `<workspace>/lessons/` and exits. No daemon listener wiring
//! (that is #599c). Lives in the lib crate so the test crate at
//! `crates/agentry-role-runtime/tests/post_mortem_clusterer_test.rs` can
//! reach it without touching the `src/bin/` file (the
//! `arch-ban-inline-cfg-test-in-src` rule forbids inline `#[cfg(test)]`
//! modules under `src/`).

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use orchestrator_types::lessons::{Lesson, LessonId, LessonKind};
use orchestrator_types::{now, BriefId};

/// Generate a `lsn_<8 hex>` id from the current time. Stable-enough for a
/// dummy slice; the real clusterer will pick its own scheme.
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
/// dashes. Hand-rolled (no `serde_yaml` in the workspace) but small enough
/// that the shape is easy to audit. Format must match what 599a's
/// `MarkdownLessonsIndex` parser will consume.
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

/// Minimal YAML string quoting — wrap in double quotes and escape `\` and
/// `"`. Sufficient for the dummy clusterer's hardcoded summary; the real
/// crew will use a proper serializer.
fn yaml_quote(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// Write the dummy `Lesson` markdown into `<workspace>/lessons/`. Returns
/// the path written. Pure-ish (only filesystem I/O on `workspace`), so the
/// peer test can exercise it against a tempdir.
///
/// The lesson kind is `RepeatedFailure` and the evidence is the single
/// `failed_brief_id` the dream was triggered for.
pub fn write_dummy_lesson(workspace: &Path, failed_brief_id: &str) -> Result<PathBuf, String> {
    let lessons_dir = workspace.join("lessons");
    fs::create_dir_all(&lessons_dir).map_err(|e| format!("create lessons dir failed: {e}"))?;

    let id = fresh_lesson_id();
    let lesson = Lesson {
        id: id.clone(),
        kind: LessonKind::RepeatedFailure,
        summary: format!(
            "brief {failed_brief_id} failed; pattern not yet classified (dummy clusterer, 599b)"
        ),
        evidence: vec![BriefId(failed_brief_id.to_string())],
        proposed_fence: None,
        discovered_at: now(),
        superseded_by: None,
    };

    let body = render_lesson_markdown(&lesson);
    let path = lessons_dir.join(format!("{}.md", id.0));
    fs::write(&path, body).map_err(|e| format!("write lesson file failed: {e}"))?;
    Ok(path)
}
