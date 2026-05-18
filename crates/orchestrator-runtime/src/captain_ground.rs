//! captain ground — render a grounding sheet from cfdb items + spec matches.
//!
//! The `## Suggested AssertionAnchor seeds` section is built by constructing
//! real `orchestrator_types::contract::AssertionAnchor` values and serializing
//! them via `serde_json`. This is the structural fence that prevents the
//! captain CLI from emitting a hand-authored wire shape that diverges from
//! the type definition: a rename of the `AssertionAnchor` variants in
//! `orchestrator-types` produces a compile error here, not silent drift.
//!
//! `MarkdownLessonsIndex` is the on-disk `LessonsIndex` adapter used by
//! the captain to surface prior lessons in the grounding sheet. Each file
//! in the `root` directory is a single lesson with YAML frontmatter
//! delimited by `---` lines describing the [`Lesson`] fields, optionally
//! followed by body prose included in the substring scan. `relevant_for`
//! is a substring scan: tokens are whitespace-split, lowercased, and
//! kept only if longer than 3 chars; a lesson matches when any kept
//! token appears as a substring in the lowercased `summary`, any
//! `evidence` `BriefId`, `proposed_fence`, or the body text. Results
//! sort by `discovered_at` descending.

use orchestrator_types::contract::AssertionAnchor;
use orchestrator_types::{BriefId, Lesson, LessonId, LessonStatus, LessonsIndex};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// `LessonsIndex` over a directory of `*.md` lesson files. See module
/// docs for the file format.
pub struct MarkdownLessonsIndex {
    root: PathBuf,
}

impl MarkdownLessonsIndex {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl LessonsIndex for MarkdownLessonsIndex {
    fn relevant_for(&self, payload: &str) -> Vec<Lesson> {
        let tokens = lessons_tokenize(payload);
        if tokens.is_empty() {
            return Vec::new();
        }

        let entries = match std::fs::read_dir(&self.root) {
            Ok(e) => e,
            Err(_) => return Vec::new(),
        };

        let mut matches: Vec<Lesson> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let content = match std::fs::read_to_string(&path) {
                Ok(c) => c,
                Err(err) => {
                    tracing::warn!(file = %path.display(), error = %err, "skipping unreadable lesson markdown");
                    continue;
                }
            };
            let Some((lesson, body)) = parse_lesson_file(&content) else {
                tracing::warn!(file = %path.display(), "skipping unparseable lesson markdown");
                continue;
            };

            if lesson_matches(&lesson, body, &tokens) {
                matches.push(lesson);
            }
        }

        matches.sort_by(|a, b| b.discovered_at.cmp(&a.discovered_at));
        matches
    }
}

fn lessons_tokenize(payload: &str) -> Vec<String> {
    payload
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| t.chars().count() > 3)
        .filter(|t| !t.chars().all(|c| c.is_ascii_punctuation()))
        .collect()
}

fn parse_lesson_file(content: &str) -> Option<(Lesson, &str)> {
    let rest = content
        .strip_prefix("---\n")
        .or_else(|| content.strip_prefix("---\r\n"))?;
    let (frontmatter, body) = split_at_closing_delim(rest)?;
    let lesson: Lesson = serde_yaml::from_str(frontmatter).ok()?;
    Some((lesson, body))
}

fn split_at_closing_delim(rest: &str) -> Option<(&str, &str)> {
    let mut cursor = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed == "---" {
            let frontmatter = &rest[..cursor];
            let body = &rest[cursor + line.len()..];
            return Some((frontmatter, body));
        }
        cursor += line.len();
    }
    None
}

fn lesson_matches(lesson: &Lesson, body: &str, tokens: &[String]) -> bool {
    let summary = lesson.summary.to_lowercase();
    let body_l = body.to_lowercase();
    let fence = lesson.proposed_fence.as_deref().map(str::to_lowercase);
    let evidence: Vec<String> = lesson.evidence.iter().map(|b| b.0.to_lowercase()).collect();

    tokens.iter().any(|tok| {
        summary.contains(tok)
            || body_l.contains(tok)
            || fence.as_deref().is_some_and(|s| s.contains(tok))
            || evidence.iter().any(|e| e.contains(tok))
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct CfdbItem {
    pub qname: String,
    pub kind: String,
    pub file: String,
    pub line: u32,
    pub bounded_context: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SpecMatch {
    pub file: String,
    pub headings: Vec<String>,
}

pub fn render_grounding_sheet(directive: &str, items: &[CfdbItem], specs: &[SpecMatch]) -> String {
    let mut out = String::new();
    out.push_str("# Grounding sheet\n\n");
    out.push_str(&format!("Directive: {directive}\n\n"));

    out.push_str("## Candidate cfdb qnames\n\n");
    if items.is_empty() {
        out.push_str("(none)\n\n");
    } else {
        for item in items {
            let ctx = item
                .bounded_context
                .clone()
                .unwrap_or_else(|| "none".to_string());
            out.push_str(&format!(
                "- `{}` — {} at {}:{} (context: {})\n",
                item.qname, item.kind, item.file, item.line, ctx
            ));
        }
        out.push('\n');
    }

    out.push_str("## Candidate spec sections\n\n");
    if specs.is_empty() {
        out.push_str("(none)\n\n");
    } else {
        for spec in specs {
            out.push_str(&format!("- {}: {}\n", spec.file, spec.headings.join(";")));
        }
        out.push('\n');
    }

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
                path: PathBuf::from(spec.file.clone()),
                section: first.clone(),
            });
        }
    }
    let json = serde_json::to_string_pretty(&seeds).unwrap_or_else(|_| "[]".to_string());
    out.push_str("```json\n");
    out.push_str(&json);
    out.push('\n');
    out.push_str("```\n");

    out
}

/// Rendered-display projection of a [`Lesson`] used by the captain ground
/// renderer. Distinct from `Lesson` (the storage record in
/// `orchestrator_types::lessons`) — behavioural pivots (algorithm, ordering,
/// filter) live in `MarkdownLessonsIndex`, not here. See
/// `specs/concepts/captain_ground.md ## PriorLessonsRow`.
#[derive(Debug, Clone)]
pub struct PriorLessonsRow {
    pub id: LessonId,
    pub status: LessonStatus,
    pub summary: String,
    pub evidence: Vec<BriefId>,
}

impl PriorLessonsRow {
    /// Build a row from a `Lesson` returned by `LessonsIndex::relevant_for`.
    /// No filtering, re-ranking, or truncation: pass-through projection so
    /// the captain ground path consults exactly one `LessonsIndex` impl.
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
/// `workspace` is the resolved workspace root: lessons are read from
/// `<workspace>/lessons/` via [`MarkdownLessonsIndex`]. The directive is the
/// payload passed to `LessonsIndex::relevant_for`. The heading is always
/// present — when no lessons match (or the directory is missing) the
/// italic "no prior lessons" line renders below it.
pub fn render_grounding_with_prior_lessons(
    directive: &str,
    items: &[CfdbItem],
    specs: &[SpecMatch],
    workspace: &Path,
) -> String {
    let mut sheet = render_grounding_sheet(directive, items, specs);
    let index = MarkdownLessonsIndex::new(workspace.join("lessons"));
    let lessons = index.relevant_for(directive);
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
