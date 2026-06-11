//! captain ground — render a grounding sheet from cfdb items + spec matches.
//!
//! The `## Suggested AssertionAnchor seeds` section is built by constructing
//! real `orchestrator_types::contract::AssertionAnchor` values and serializing
//! them via `serde_json`. This is the structural fence that prevents the
//! captain CLI from emitting a hand-authored wire shape that diverges from
//! the type definition: a rename of the `AssertionAnchor` variants in
//! `orchestrator-types` produces a compile error here, not silent drift.
//!
//! The captain surfaces prior lessons in the grounding sheet by reading
//! through the [`orchestrator_types::LessonStore`] port — the live path
//! passes the redis-backed `RedisLessonStore`, so the captain consults
//! exactly the corpus the dreaming post-mortem persists. See
//! `render_grounding_with_prior_lessons`.

/// Captain audit-pass cadence in months. Doctrine, not runtime tuning —
/// change requires PR per RFC-drift-audit-cadence §3 (contested point 4).
/// Captain ground surfaces this in every grounding-sheet to make the
/// cadence visible to operators reviewing brief scaffolds.
pub const AUDIT_STALENESS_MONTHS: u32 = 6;

use orchestrator_types::contract::AssertionAnchor;
use orchestrator_types::{BriefId, Lesson, LessonId, LessonStatus};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
pub struct CfdbItem {
    pub qname: String,
    pub kind: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub bounded_context: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SpecMatch {
    pub file: String,
    pub headings: Vec<String>,
}

/// Append the `## Candidate cfdb qnames` section to `out`.
fn render_cfdb_section(out: &mut String, items: &[CfdbItem]) {
    out.push_str("## Candidate cfdb qnames\n\n");
    if items.is_empty() {
        out.push_str("(none)\n\n");
        return;
    }
    for item in items {
        let ctx = item.bounded_context.as_deref().unwrap_or("none");
        let location: std::borrow::Cow<'_, str> = match (&item.file, item.line) {
            (Some(file), Some(line)) => std::borrow::Cow::Owned(format!("{file}:{line}")),
            (Some(file), None) => std::borrow::Cow::Borrowed(file.as_str()),
            (None, _) => std::borrow::Cow::Borrowed("<no source location>"),
        };
        out.push_str(&format!(
            "- `{}` — {} at {} (context: {})\n",
            item.qname, item.kind, location, ctx
        ));
    }
    out.push('\n');
}

/// Append the `## Candidate spec sections` section to `out`.
fn render_spec_section(out: &mut String, specs: &[SpecMatch]) {
    out.push_str("## Candidate spec sections\n\n");
    if specs.is_empty() {
        out.push_str("(none)\n\n");
        return;
    }
    for spec in specs {
        out.push_str(&format!("- {}: {}\n", spec.file, spec.headings.join(";")));
    }
    out.push('\n');
}

/// Append the `## Suggested AssertionAnchor seeds` section to `out`.
fn render_seeds_section(out: &mut String, items: &[CfdbItem], specs: &[SpecMatch]) {
    out.push_str("## Suggested AssertionAnchor seeds\n\n");
    let mut seeds: Vec<AssertionAnchor> = Vec::new();
    for item in items {
        seeds.push(AssertionAnchor::Cfdb {
            qname: item.qname.clone(),
        });
    }
    for spec in specs {
        if let Some(first) = spec.headings.first() {
            seeds.push(AssertionAnchor::SpecConcept {
                path: PathBuf::from(spec.file.as_str()),
                section: first.clone(),
            });
        }
    }
    let json = serde_json::to_string_pretty(&seeds).unwrap_or_else(|_| "[]".to_string());
    out.push_str("```json\n");
    out.push_str(&json);
    out.push('\n');
    out.push_str("```\n");
}

pub fn render_grounding_sheet(directive: &str, items: &[CfdbItem], specs: &[SpecMatch]) -> String {
    let mut out = String::new();
    out.push_str("# Grounding sheet\n\n");
    out.push_str(&format!("Directive: {directive}\n\n"));
    render_cfdb_section(&mut out, items);
    render_spec_section(&mut out, specs);
    render_seeds_section(&mut out, items, specs);
    out.push_str(&format!(
        "\n## Audit cadence\n\nEvery {} months per RFC-drift-audit-cadence §3.\n",
        AUDIT_STALENESS_MONTHS
    ));
    out
}

/// Rendered-display projection of a [`Lesson`] used by the captain ground
/// renderer. Distinct from `Lesson` (the storage record in
/// `orchestrator_types::lessons`) — behavioural pivots (algorithm, ordering,
/// filter) live in the `LessonStore` backend, not here. See
/// `specs/concepts/captain_ground.md ## PriorLessonsRow`.
#[derive(Debug, Clone)]
pub struct PriorLessonsRow {
    pub id: LessonId,
    pub status: LessonStatus,
    pub summary: String,
    pub evidence: Vec<BriefId>,
}

impl PriorLessonsRow {
    /// Build a row from a `Lesson` returned by `LessonStore::relevant_for`.
    /// No filtering, re-ranking, or truncation: pass-through projection so
    /// the captain ground path consults exactly one `LessonStore`.
    pub fn from_lesson(lesson: &Lesson) -> Self {
        Self {
            id: lesson.id.clone(),
            status: lesson.status.clone(),
            summary: lesson.summary.clone(),
            evidence: lesson.evidence.clone(),
        }
    }
}

/// Status tag prepended to each `## Prior lessons` row. Exhaustive match on
/// [`LessonStatus`] — a future variant becomes a compile error here.
fn status_tag(status: &LessonStatus) -> &'static str {
    match status {
        LessonStatus::Provisional => "[PROVISIONAL]",
        LessonStatus::Accepted => "[ACCEPTED]",
        LessonStatus::Rejected { .. } => "[REJECTED]",
    }
}

/// Render a grounding sheet with an appended `## Prior lessons` section.
///
/// Prior lessons are read through the supplied [`orchestrator_types::LessonStore`]
/// — the live `captain ground` path passes the redis-backed `RedisLessonStore`,
/// so the captain consults exactly the corpus the dreaming post-mortem persists.
/// The directive is the payload passed to `LessonStore::relevant_for`. The
/// heading is always present — when no lessons match, or the store errors (the
/// section degrades to empty rather than aborting grounding), the italic "no
/// prior lessons" line renders below it.
pub async fn render_grounding_with_prior_lessons(
    directive: &str,
    items: &[CfdbItem],
    specs: &[SpecMatch],
    store: &dyn orchestrator_types::LessonStore,
) -> String {
    let mut sheet = render_grounding_sheet(directive, items, specs);
    let lessons = match store.relevant_for(directive).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = %e, "LessonStore relevant_for failed; omitting prior lessons");
            Vec::new()
        }
    };
    let rows: Vec<PriorLessonsRow> = lessons.iter().map(PriorLessonsRow::from_lesson).collect();
    sheet.push_str("\n## Prior lessons\n\n");
    if rows.is_empty() {
        sheet.push_str("*No prior lessons matched this directive.*\n");
    } else {
        for row in &rows {
            let evidence_ids: Vec<String> = row.evidence.iter().map(|b| b.0.clone()).collect();
            sheet.push_str(&format!(
                "{} {} — `{}` (evidence: {})\n",
                status_tag(&row.status),
                row.summary,
                row.id.0,
                evidence_ids.join(", "),
            ));
        }
    }
    sheet
}
