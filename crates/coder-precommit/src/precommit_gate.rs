//! Callers-gate band — `NewPubItem`, `GateDecision`, `decide_gate`, and the
//! unified-diff parser. Canonical home per
//! `specs/concepts/precommit_callers_gate.md ## NewPubItem`.

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

/// Source / tool string embedded in every blocker finding emitted by the gate.
pub const GATE_SOURCE: &str = "pre_commit_callers_gate";

/// Category string the gate uses on its blocker findings — matches the brief's
/// finding contract exactly.
pub const GATE_CATEGORY: &str = "orphan_pub_item";

/// One newly-introduced pub item discovered by parsing a unified diff.
///
/// `bare_name` is what gets passed to `ra-query callers <name>` (matching the
/// existing `dead-pub-check` binary). `fqn` is the workspace-stable identifier
/// matched against the allowlist — `<crate_name>::<bare_name>` for files under
/// `crates/<dir>/...`, falling back to the bare name otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPubItem {
    pub kind: String,
    pub bare_name: String,
    pub fqn: String,
    pub file: String,
    pub line: u32,
}

/// Outcome of evaluating the gate against a set of new pub items.
#[derive(Debug)]
pub enum GateDecision {
    /// `ra-query` is unavailable; the gate is opt-in via the binary's presence.
    SkippedNoRaQuery,
    /// A `ra-query callers` invocation failed mid-flight; degrade open.
    SkippedResolverFailed(String),
    /// No blockers fired.
    Clean,
    /// One or more orphan pubs detected — these are emitted as Blocker findings
    /// and the runner emits `done failed` with `pre_commit_callers_gate_failed`.
    BlockersFired(Vec<ReviewFinding>),
}

/// True iff the item should fire a Blocker — zero in-repo callers. There is no
/// allowlist: a new caller-less `pub` is always an orphan.
pub fn is_orphan_pub_item(callers_count: usize) -> bool {
    callers_count == 0
}

/// Compose the orphan-pub Blocker finding for one item.
pub fn orphan_pub_item_finding(item: &NewPubItem) -> ReviewFinding {
    let file = item.file.to_owned();
    let message = format!(
        "{} at {}:{} has zero in-repo callers; wire it into a call path or narrow it to pub(crate) — there is no allowlist",
        item.fqn, file, item.line,
    );
    ReviewFinding {
        file: Some(file),
        line: Some(item.line),
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: GATE_SOURCE.into(),
            rule: Some(GATE_CATEGORY.into()),
        },
        category: GATE_CATEGORY.into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Pure decision over the gate inputs. The runner wires `ra_query_available`
/// from a presence probe and `resolver` from `ra-query callers <file:line:col>`;
/// this function returns the shape the runner pattern-matches on to decide
/// whether to continue, skip, or emit `done failed`. The resolver receives the
/// full `NewPubItem` so it can derive the position-form location.
pub fn decide_gate<F>(
    ra_query_available: bool,
    items: &[NewPubItem],
    mut resolver: F,
) -> GateDecision
where
    F: FnMut(&NewPubItem) -> Result<usize, String>,
{
    if !ra_query_available {
        return GateDecision::SkippedNoRaQuery;
    }
    let mut findings = Vec::new();
    for item in items {
        match resolver(item) {
            Ok(count) => {
                if is_orphan_pub_item(count) {
                    findings.push(orphan_pub_item_finding(item));
                }
            }
            Err(e) => return GateDecision::SkippedResolverFailed(e),
        }
    }
    if findings.is_empty() {
        GateDecision::Clean
    } else {
        GateDecision::BlockersFired(findings)
    }
}

/// Parse a unified diff for newly-introduced `pub` items. Recognised forms:
/// `pub fn|struct|enum|trait|type|const|static|mod <name>` and
/// `pub use <path>[ as <name>]`. `pub(crate)` / `pub(super)` / `pub(in path)`
/// are intentionally skipped — not publicly-visible API surface.
pub fn parse_new_pub_items(diff: &str) -> Vec<NewPubItem> {
    let mut items = Vec::new();
    let mut removed: Vec<(String, String)> = Vec::new();
    let mut current_file: Option<String> = None;
    let mut new_line: u32 = 0;
    let mut in_hunk = false;
    for raw in diff.lines() {
        match classify_diff_line(raw) {
            DiffLine::FileHeader(file) => {
                current_file = Some(file);
                in_hunk = false;
            }
            DiffLine::OtherHeader => {
                in_hunk = false;
            }
            DiffLine::HunkStart(line) => {
                new_line = line;
                in_hunk = true;
            }
            DiffLine::HunkStartMalformed => {
                // Skip — leave hunk state untouched.
            }
            DiffLine::Body(body) if in_hunk => {
                if let Some(file) = current_file.as_ref() {
                    if let Some(item) = build_new_pub_item(file, new_line, body) {
                        items.push(item);
                    }
                }
                new_line += 1;
            }
            DiffLine::Deletion(body) if in_hunk => {
                // deletion line — does not advance new-file line counter.
                // A pub declaration on the deletion side marks a candidate
                // relocation source (see the retain below).
                if let Some(item) = build_new_pub_item("", 0, body) {
                    removed.push((item.kind, item.bare_name));
                }
            }
            DiffLine::Context if in_hunk => {
                new_line += 1;
            }
            // Pre-hunk noise (e.g. `diff --git`, `index ...`) — ignore.
            DiffLine::Body(_) | DiffLine::Deletion(_) | DiffLine::Context => {}
        }
    }
    // Relocation awareness: an added pub declaration whose (kind, name) also
    // appears on the diff's deletion side is a MOVE, not a new item — its
    // caller graph is pre-existing reality, not a dead-on-arrival signal.
    // Without this, a Portage brief (brief_classification.md ## TaskShape)
    // moving a spec-anchored zero-caller item structurally cannot pass the
    // gate (brf_work_1906_memory_crate_v1: MeilisearchLessonStore).
    items.retain(|i| {
        !removed
            .iter()
            .any(|(kind, name)| *kind == i.kind && *name == i.bare_name)
    });
    items
}

/// Classified shape of a single unified-diff line.
enum DiffLine<'a> {
    /// `+++ b/<file>` — switches `current_file`.
    FileHeader(String),
    /// `+++ ` (not `+++ b/`) or `--- ` — header, but not a file we track.
    OtherHeader,
    /// `@@ -x,y +N,m @@ ...` — hunk header with parsed new-file start line.
    HunkStart(u32),
    /// `@@ ...` that did not parse a `+N` — leave hunk state unchanged.
    HunkStartMalformed,
    /// `+<body>` — added content line.
    Body(&'a str),
    /// `-<body>` — removed line, carrying its content (relocation detection).
    Deletion(&'a str),
    /// Anything else inside a hunk — context.
    Context,
}

fn classify_diff_line(raw: &str) -> DiffLine<'_> {
    if let Some(rest) = raw.strip_prefix("+++ b/") {
        return DiffLine::FileHeader(rest.to_string());
    }
    if raw.starts_with("+++ ") || raw.starts_with("--- ") {
        return DiffLine::OtherHeader;
    }
    if let Some(rest) = raw.strip_prefix("@@") {
        return match parse_hunk_new_start(rest) {
            Some(line) => DiffLine::HunkStart(line),
            None => DiffLine::HunkStartMalformed,
        };
    }
    if let Some(body) = raw.strip_prefix('+') {
        return DiffLine::Body(body);
    }
    if let Some(body) = raw.strip_prefix('-') {
        return DiffLine::Deletion(body);
    }
    DiffLine::Context
}

/// If `body` is a recognisable `pub` item, package it into a `NewPubItem`
/// tagged with `file` + `line`.
fn build_new_pub_item(file: &str, line: u32, body: &str) -> Option<NewPubItem> {
    let (kind, name) = match_pub_item(body)?;
    Some(NewPubItem {
        kind: kind.to_string(),
        bare_name: name.to_string(),
        fqn: derive_fqn(file, name),
        file: file.to_string(),
        line,
    })
}

fn parse_hunk_new_start(rest: &str) -> Option<u32> {
    let plus_idx = rest.find('+')?;
    let after = &rest[plus_idx + 1..];
    let end = after.find([',', ' ']).unwrap_or(after.len());
    after[..end].parse::<u32>().ok()
}

fn match_pub_item(body: &str) -> Option<(&'static str, &str)> {
    let after_pub = body.trim_start().strip_prefix("pub ")?.trim_start();
    if let Some(hit) = match_pub_keyword_item(after_pub) {
        return Some(hit);
    }
    match_pub_use(after_pub)
}

/// Try to match `pub <kind> <name>` for one of the keyword item kinds.
fn match_pub_keyword_item(after_pub: &str) -> Option<(&'static str, &str)> {
    const KINDS: &[&str] = &[
        "fn", "struct", "enum", "trait", "type", "const", "static", "mod",
    ];
    for kind in KINDS {
        let Some(rest) = after_pub.strip_prefix(kind) else {
            continue;
        };
        if !rest.chars().next()?.is_whitespace() {
            continue;
        }
        let name = extract_leading_ident(rest.trim_start())?;
        // Borrow `kind` as `&'static str` via the slice.
        return Some((*kind, name));
    }
    None
}

/// Try to match `pub use <path>[ as <name>];`, returning the imported name.
fn match_pub_use(after_pub: &str) -> Option<(&'static str, &str)> {
    let rest = after_pub.strip_prefix("use ")?;
    let path = rest.trim_end_matches(';').trim();
    let name_source = if let Some(idx) = path.rfind(" as ") {
        path[idx + 4..].trim()
    } else {
        path.rsplit("::").next()?
    };
    let name = extract_leading_ident(name_source)?;
    Some(("use", name))
}

/// Extract the leading Rust identifier (`[A-Za-z_][A-Za-z0-9_]*`) from `s`,
/// or `None` if the first char is not a valid identifier start.
fn extract_leading_ident(s: &str) -> Option<&str> {
    let name_end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if name_end == 0 {
        return None;
    }
    let name = &s[..name_end];
    let first = name.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    Some(name)
}

/// Derive `<crate_name>::<bare_name>` from a workspace-relative file path
/// matching `crates/<dir>/...`. `<dir>` has hyphens converted to underscores
/// so the FQN matches Rust crate-identifier conventions. For paths that do
/// not match the pattern, return the bare name unchanged.
pub fn derive_fqn(file: &str, bare_name: &str) -> String {
    let parts: Vec<&str> = file.split('/').collect();
    if parts.len() >= 3 && parts[0] == "crates" {
        let crate_name = parts[1].replace('-', "_");
        return format!("{crate_name}::{bare_name}");
    }
    bare_name.to_string()
}
