//! Markdown-backed [`LessonsIndex`] — storage v1 per
//! `specs/concepts/lessons.md` ## LessonsIndex.
//!
//! Each file in the `root` directory is a single lesson with YAML frontmatter
//! delimited by `---` lines describing the [`Lesson`] fields, optionally
//! followed by body prose included in the substring scan:
//!
//! ```text
//! ---
//! id: lsn_xxx
//! kind: repeated_failure
//! summary: brief brf_xxx failed; pattern not yet classified
//! evidence:
//!   - brf_xxx
//! discovered_at: "2026-05-17T15:55:00Z"
//! ---
//!
//! (optional body prose; included in substring scan)
//! ```
//!
//! `relevant_for` is a substring scan: tokens are whitespace-split, lowercased,
//! and kept only if longer than 3 chars (drops `the`, `and`, `for`, etc.).
//! A lesson matches when any kept token appears as a substring in the
//! lowercased `summary`, any `evidence` `BriefId`, `proposed_fence`, or the
//! body text. Results are sorted by `discovered_at` descending.

use std::path::PathBuf;

use orchestrator_types::{Lesson, LessonsIndex};

/// `LessonsIndex` over a directory of `*.md` lesson files. See module docs for
/// the file format.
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
        let tokens = tokenize(payload);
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

fn tokenize(payload: &str) -> Vec<String> {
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
