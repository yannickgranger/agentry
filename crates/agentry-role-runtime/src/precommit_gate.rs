//! Pre-commit callers gate (Phase 2.3 of #87).
//!
//! Rejects newly-introduced `pub` items that have zero in-repo callers (orphan
//! API surface) unless they are listed in `docs/public_api_allowlist.toml`.
//! Pure-function helpers live here so the runner can compose the gate against
//! `ra-query` without leaking I/O concerns into the predicate, and so the
//! parser, allowlist loader, and decision shape are all unit-testable without
//! a `ra-query` binary or a real workspace.
//!
//! Cluster E (self-review classification — `UnappliedVerb`, `SelfReviewResult`,
//! `SelfReviewClassification`, and associated helpers) is co-located here
//! alongside the existing fence-emission code per RFC D1 cluster E.

use serde_json::Value;

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

use crate::bundle::{string_array_field, PriorFinding};
use crate::parse_util::{slice_json_object, strip_fences};

// ---------- fence policy types (cluster F, folded in S1a.7b.1) ----------

/// Map a textual severity (`"blocker"`/`"warn"`/...) to [`Severity`].
/// Unknown strings (and `None`) default to `Severity::Warn` to match the
/// daemon-side fallback behaviour.
pub fn parse_severity(opt: Option<&str>) -> Severity {
    match opt.unwrap_or("warn") {
        "blocker" => Severity::Blocker,
        _ => Severity::Warn,
    }
}

/// Fence variant — each maps to one ra-query subcommand call and one
/// rule string in the emitted `FindingOrigin::Mechanical { rule }`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceKind {
    /// `ra-query clones`, `clones_in_loop` field > threshold
    ClonesInLoop,
    /// `ra-query clones`, `clone_calls - arc_rc` outside loop > threshold
    CloneProd,
    /// `ra-query complexity`, per-function cognitive complexity > threshold
    Complexity,
    /// `ra-query unwraps`, severity at threshold or above
    Unwraps,
    /// `ra-query callers <file:line:col>` — zero callers on a new pub item
    CallersZero,
}

/// Severity ladder for `ra-query unwraps` output.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnwrapSeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// Threshold comparison shape. Three forms cover all current fences.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Threshold {
    /// Numeric count > N (clones / complexity)
    GreaterThan(u32),
    /// Severity at or above N (unwraps)
    SeverityAtLeast(UnwrapSeverity),
    /// Numeric count == N (callers zero check)
    EqualTo(u32),
}

/// The fence policy table. Adding a sixth fence is one row addition.
pub const FENCE_MATRIX: &[(FenceKind, Threshold, Severity)] = &[
    // Metric fences (clones / complexity / unwraps) run on whole CHANGED
    // FILES, not new lines only. Without a diff-scope filter they flag
    // pre-existing code in any file the brief touches — guaranteed to
    // block briefs that edit functions inside files with legacy debt
    // (e.g. handle() with 29 prod clones, projector_task with complexity
    // 39). Demoted to Warn until the fence learns scope-by-diff
    // (separate brief / cfdb-rule). The LLM reviewer's design-feedback
    // path still surfaces real defects in new code with proper scope.
    (
        FenceKind::ClonesInLoop,
        Threshold::GreaterThan(0),
        Severity::Warn,
    ),
    (
        FenceKind::CloneProd,
        Threshold::GreaterThan(0),
        Severity::Warn,
    ),
    (
        FenceKind::Complexity,
        Threshold::GreaterThan(15),
        Severity::Warn,
    ),
    (
        FenceKind::Unwraps,
        Threshold::SeverityAtLeast(UnwrapSeverity::High),
        Severity::Warn,
    ),
    // CallersZero stays Blocker — it's a new-pub-with-zero-callers
    // split-brain signal, NOT a metric on pre-existing code. Only
    // fires when ra-query's worktree pre-pass succeeded (already
    // demoted to Warn-on-ROFS earlier in this file).
    (
        FenceKind::CallersZero,
        Threshold::EqualTo(0),
        Severity::Blocker,
    ),
];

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

/// Public-API allowlist parsed from `docs/public_api_allowlist.toml`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PublicApiAllowlist {
    pub names: Vec<String>,
}

impl PublicApiAllowlist {
    pub fn contains(&self, fqn: &str) -> bool {
        self.names.iter().any(|n| n == fqn)
    }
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

/// True iff the item should fire a Blocker — zero callers AND not on the
/// allowlist.
pub fn is_orphan_pub_item(
    item: &NewPubItem,
    callers_count: usize,
    allowlist: &PublicApiAllowlist,
) -> bool {
    callers_count == 0 && !allowlist.contains(&item.fqn)
}

/// Compose the orphan-pub Blocker finding for one item.
pub fn orphan_pub_item_finding(item: &NewPubItem) -> ReviewFinding {
    ReviewFinding {
        file: Some(item.file.clone()),
        line: Some(item.line),
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: GATE_SOURCE.into(),
            rule: Some(GATE_CATEGORY.into()),
        },
        category: GATE_CATEGORY.into(),
        message: format!(
            "{} at {}:{} has zero callers and is not on the public-API allowlist; either add a caller, mark it pub(crate), or add to the allowlist",
            item.fqn, item.file, item.line,
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Pure decision over the gate inputs. The runner wires `ra_query_available`
/// from a presence probe and `resolver` from `ra-query callers <name>`; this
/// function returns the shape the runner pattern-matches on to decide whether
/// to continue, skip, or emit `done failed`.
pub fn decide_gate<F>(
    ra_query_available: bool,
    items: &[NewPubItem],
    allowlist: &PublicApiAllowlist,
    mut resolver: F,
) -> GateDecision
where
    F: FnMut(&str) -> Result<usize, String>,
{
    if !ra_query_available {
        return GateDecision::SkippedNoRaQuery;
    }
    let mut findings = Vec::new();
    for item in items {
        match resolver(&item.bare_name) {
            Ok(count) => {
                if is_orphan_pub_item(item, count, allowlist) {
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

/// Parse the allowlist TOML. The shape is restricted on purpose: a single
/// `[allowed]` table with a `names = ["a", "b", ...]` array of strings. Any
/// other shape is treated as malformed — the function returns an empty
/// allowlist plus a short reason string the caller can surface as a warning
/// event, so the gate degrades to "block all orphans" rather than silently
/// allowing them through.
pub fn parse_allowlist_toml(raw: &str) -> (PublicApiAllowlist, Option<String>) {
    let (names_block, saw_allowed_table) = scan_allowed_names_block(raw);
    if !saw_allowed_table {
        return (
            PublicApiAllowlist::default(),
            Some("missing [allowed] table".into()),
        );
    }
    if names_block.is_empty() {
        // The table exists but has no `names` key — treat as empty list, not
        // an error.
        return (PublicApiAllowlist::default(), None);
    }
    let inner = match slice_array_body(&names_block) {
        Ok(s) => s,
        Err(e) => return (PublicApiAllowlist::default(), Some(e)),
    };
    match parse_quoted_strings(inner) {
        Ok(names) => (PublicApiAllowlist { names }, None),
        Err(e) => (PublicApiAllowlist::default(), Some(e)),
    }
}

/// Scan the raw TOML text for the `[allowed]` table's `names = [...]` block.
/// Returns the accumulated `names` lines (joined with `\n`) and whether the
/// `[allowed]` table header was seen at all.
fn scan_allowed_names_block(raw: &str) -> (String, bool) {
    let mut in_allowed = false;
    let mut saw_allowed_table = false;
    let mut names_block = String::new();
    let mut accumulating = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if is_toml_noise(trimmed) {
            continue;
        }
        if let Some(table) = parse_table_header(trimmed) {
            in_allowed = table == "[allowed]";
            if in_allowed {
                saw_allowed_table = true;
            }
            accumulating = false;
            continue;
        }
        if in_allowed {
            accumulating = accumulate_names_line(line, trimmed, accumulating, &mut names_block);
        }
    }
    (names_block, saw_allowed_table)
}

/// True for blank lines and `#`-prefixed comments; the TOML walker
/// skips them without state change. Anchored on `trimmed.starts_with('#')`
/// (post-trim, so leading whitespace is ignored) — matches the
/// outer scanner's `let trimmed = line.trim();` convention.
fn is_toml_noise(trimmed: &str) -> bool {
    trimmed.starts_with('#') || trimmed.is_empty()
}

/// `Some("[name]")` when `trimmed` is a TOML table header anchored
/// at both `[` and `]`; `None` otherwise. Anchored on `starts_with('[')`
/// AND `ends_with(']')` (post-trim) so embedded `[` in array literals
/// (`names = ["foo", "bar"]`) is NOT mis-matched.
fn parse_table_header(trimmed: &str) -> Option<&str> {
    (trimmed.starts_with('[') && trimmed.ends_with(']')).then_some(trimmed)
}

/// Append `line` to `names_block` when the [allowed]-table scanner
/// is mid-`names = [ ... ]`. Returns the new `accumulating` flag —
/// becomes `true` on the line that opens the array, stays `true`
/// across continuation lines, becomes `false` on the line that
/// closes the array with `]` (post-trim). Anchored on
/// `trimmed.starts_with("names")` for the opening line and
/// `trimmed.ends_with(']')` for the closing line.
fn accumulate_names_line(
    line: &str,
    trimmed: &str,
    accumulating: bool,
    names_block: &mut String,
) -> bool {
    if !(accumulating || trimmed.starts_with("names")) {
        return accumulating;
    }
    names_block.push_str(line);
    names_block.push('\n');
    !trimmed.ends_with(']')
}

/// Slice the inside of `[ ... ]` from the accumulated names block. Returns a
/// short error reason on missing or out-of-order brackets.
fn slice_array_body(block: &str) -> Result<&str, String> {
    let start = block
        .find('[')
        .ok_or_else(|| "malformed names array: missing '['".to_string())?;
    let end = block
        .rfind(']')
        .ok_or_else(|| "malformed names array: missing ']'".to_string())?;
    if end <= start {
        return Err("malformed names array: ']' precedes '['".into());
    }
    Ok(&block[start + 1..end])
}

/// Pull every double-quoted string out of an array body, in order. Bare
/// (unquoted) tokens are ignored; an unterminated quote returns an error.
fn parse_quoted_strings(inner: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        let mut closed = false;
        for cc in chars.by_ref() {
            if cc == '"' {
                closed = true;
                break;
            }
            s.push(cc);
        }
        if !closed {
            return Err("malformed names array: unterminated string".into());
        }
        names.push(s);
    }
    Ok(names)
}

/// Parse a unified diff for newly-introduced `pub` items. Recognised forms:
/// `pub fn|struct|enum|trait|type|const|static|mod <name>` and
/// `pub use <path>[ as <name>]`. `pub(crate)` / `pub(super)` / `pub(in path)`
/// are intentionally skipped — not publicly-visible API surface.
pub fn parse_new_pub_items(diff: &str) -> Vec<NewPubItem> {
    let mut items = Vec::new();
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
            DiffLine::Deletion if in_hunk => {
                // deletion line — does not advance new-file line counter
            }
            DiffLine::Context if in_hunk => {
                new_line += 1;
            }
            // Pre-hunk noise (e.g. `diff --git`, `index ...`) — ignore.
            DiffLine::Body(_) | DiffLine::Deletion | DiffLine::Context => {}
        }
    }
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
    /// `-<body>` — removed line.
    Deletion,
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
    if raw.starts_with('-') {
        return DiffLine::Deletion;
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

/// Drop reviewer-emitted Blocker findings whose `message`, `requirements`,
/// AND `prohibitions` are ALL empty — the reviewer's prompt promises a
/// structured Blocker, an empty one is a parse failure, not a real defect
/// (#311). Returns the count of dropped findings so the caller can log
/// and decide whether the surviving verdict still has a real Blocker.
pub fn drop_empty_blocker_findings(findings: &mut Vec<ReviewFinding>) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        !matches!(f.severity, Severity::Blocker)
            || !f.message.is_empty()
            || !f.requirements.is_empty()
            || !f.prohibitions.is_empty()
    });
    before - findings.len()
}

/// Format pre-pass findings as a multi-line summary for the reviewer
/// prompt — one line per finding shaped `severity:category:file:line:message`.
/// Returns the literal string `(none)` for an empty slice so the prompt
/// section has a stable shape regardless of pre-pass outcome.
pub fn format_mechanical_findings_summary(findings: &[ReviewFinding]) -> String {
    if findings.is_empty() {
        return "(none)".into();
    }
    findings
        .iter()
        .map(|f| {
            let sev = match f.severity {
                Severity::Blocker => "blocker",
                Severity::Warn => "warn",
            };
            let line = f.line.map(|l| l.to_string()).unwrap_or_default();
            let file = f.file.as_deref().unwrap_or("");
            format!("{sev}:{}:{file}:{line}:{}", f.category, f.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One unapplied verb surfaced by self-review. `applied_form` and
/// `rationale` are optional (empty string ⇒ unset) so legacy coders that
/// emit only a string verb description still parse.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnappliedVerb {
    pub verb: String,
    #[serde(default)]
    pub applied_form: String,
    #[serde(default)]
    pub rationale: String,
}

impl UnappliedVerb {
    pub fn applied_form_or_dash(&self) -> &str {
        if self.applied_form.is_empty() {
            "—"
        } else {
            &self.applied_form
        }
    }
    pub fn rationale_or_dash(&self) -> &str {
        if self.rationale.is_empty() {
            "—"
        } else {
            &self.rationale
        }
    }
}

/// Parsed self-review JSON object (`{all_applied, unapplied}`).
#[derive(Debug, PartialEq, Eq)]
pub struct SelfReviewResult {
    pub all_applied: bool,
    pub unapplied: Vec<UnappliedVerb>,
}

/// Classification of the `unapplied` set surfaced when `all_applied=false`.
/// `Disagreement` when EVERY entry carries both `applied_form` AND `rationale`
/// non-empty — the coder is flagging deliberate divergence from the literal
/// verb wording, so the FSM should park the brief in `AwaitingCaptainDecision`
/// via `BriefEvent::CoderDisagreed`. `BareFailure` when at least one entry is
/// missing applied_form or rationale (current `self_review_unapplied` path —
/// findings + Failed verdict).
#[derive(Debug, PartialEq, Eq)]
pub enum SelfReviewClassification {
    Disagreement(Vec<orchestrator_types::lifecycle::DisagreementSummary>),
    BareFailure,
}

/// Pure classifier for the unapplied-verb set. Caller is responsible for the
/// associated I/O (emit_event / emit_done / emit_finding) so tests can pin
/// the decision without mocking the trace stream.
#[must_use]
pub fn classify_self_review_unapplied(unapplied: &[UnappliedVerb]) -> SelfReviewClassification {
    let all_have_disagreement_fields = unapplied
        .iter()
        .all(|v| !v.applied_form.is_empty() && !v.rationale.is_empty());
    if all_have_disagreement_fields && !unapplied.is_empty() {
        let disagreements = unapplied
            .iter()
            .map(|v| orchestrator_types::lifecycle::DisagreementSummary {
                verb: v.verb.clone(),
                applied_form: v.applied_form.clone(),
                rationale: v.rationale.clone(),
            })
            .collect();
        SelfReviewClassification::Disagreement(disagreements)
    } else {
        SelfReviewClassification::BareFailure
    }
}

/// Walk `team_context.messages[].payload.findings[]` and collect all
/// `severity == "blocker"` entries.
pub fn collect_blocker_findings(bundle: &Value) -> Vec<PriorFinding> {
    let messages = bundle
        .pointer("/team_context/messages")
        .and_then(Value::as_array);
    let Some(messages) = messages else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in messages {
        let findings = m.pointer("/payload/findings").and_then(Value::as_array);
        let Some(findings) = findings else { continue };
        for f in findings {
            if f.get("severity").and_then(Value::as_str) != Some("blocker") {
                continue;
            }
            out.push(PriorFinding {
                message: f
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                prohibitions: string_array_field(f, "prohibitions"),
                requirements: string_array_field(f, "requirements"),
            });
        }
    }
    out
}

/// Parse the self-review claude reply into a [`SelfReviewResult`]. Strips
/// optional code fences and slices between the first `{` and last `}`.
/// Returns `None` when the reply does not contain a parseable JSON object.
pub fn parse_self_review_object(raw: &str) -> Option<SelfReviewResult> {
    let cleaned = strip_fences(raw);
    let sliced = slice_json_object(&cleaned)?;
    let v: Value = serde_json::from_str(sliced).ok()?;
    if !v.is_object() {
        return None;
    }
    let all_applied = v
        .get("all_applied")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let unapplied = v
        .get("unapplied")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    // Object form (new): {verb, applied_form, rationale}
                    if let Some(obj) = x.as_object() {
                        let verb = obj.get("verb").and_then(Value::as_str)?.to_string();
                        let applied_form = obj
                            .get("applied_form")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let rationale = obj
                            .get("rationale")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        Some(UnappliedVerb {
                            verb,
                            applied_form,
                            rationale,
                        })
                    // String form (legacy): just the verb description
                    } else {
                        x.as_str().map(|s| UnappliedVerb {
                            verb: s.to_string(),
                            applied_form: String::new(),
                            rationale: String::new(),
                        })
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(SelfReviewResult {
        all_applied,
        unapplied,
    })
}
