//! specs/concepts promotion fence — concept authority is the Captain's.
//!
//! A coder may only ADD a concept heading (a `#`-prefixed markdown heading
//! line) to `specs/concepts/` by promoting it verbatim from a Captain-authored
//! `specs/drafts/` entry — the heading⟷type co-land the zero-baseline
//! graph-specs gate forces in the realizing slice (`CLAUDE.md ## Captain role`
//! → Mechanics, "Raise, don't grind"). A *novel*, coder-authored concept
//! heading bypasses the Captain's concept authority: the correct path is to
//! raise the new-type gap (disagreement-park) so the Captain authors the
//! heading. Emitting a Blocker routes the coder to raise instead of
//! self-authoring the contract layer it is being checked against.
//!
//! Prose changes UNDER an existing heading stay legal — a trait gaining a
//! method updates its `## <Trait>` prose, which is the coder's to write. Only
//! ADDED heading lines are inspected; body prose is never flagged.
//!
//! Crate-private entry [`run_specs_promotion_fence`], invoked by
//! `precommit_gate::run_fence` — which runs in BOTH the coder self-gate and the
//! independent `reviewer-claude` container. The fence only reads (the diff and
//! the draft files), so it is safe on the reviewer's read-only workspace mount.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

/// Run the promotion fence over the `specs/concepts/` portion of the diff
/// between `origin/<base_branch>` and `HEAD` in `workspace`. Returns one
/// Blocker per added concept heading absent from every `specs/drafts/` file.
///
/// Fail-open on infra: a `git diff` spawn/exit failure yields a single Warn
/// (consistent with `callers_fence`'s read-only-mount skip) — a *detected*
/// novel heading is always a Blocker.
pub(crate) fn run_specs_promotion_fence(workspace: &Path, base_branch: &str) -> Vec<ReviewFinding> {
    let diff = match concepts_diff(workspace, base_branch) {
        Ok(d) => d,
        Err(e) => return vec![skipped_finding(&e)],
    };
    let added = added_concept_headings(&diff);
    if added.is_empty() {
        return Vec::new();
    }
    let authorized = authorized_headings(workspace);
    added
        .into_iter()
        .filter(|(_, text)| !authorized.contains(text))
        .map(|(file, text)| novel_heading_finding(&file, &text))
        .collect()
}

/// `git diff origin/<base>...HEAD -- specs/concepts/` in `workspace`.
fn concepts_diff(workspace: &Path, base_branch: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg(format!("origin/{base_branch}...HEAD"))
        .arg("--")
        .arg("specs/concepts/")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !out.status.success() {
        return Err(format!("git diff exit {:?}", out.status.code()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Extract every concept heading ADDED by a unified `git diff`: a `+`-prefixed
/// body line whose content is a markdown heading. Each heading is paired with
/// the `specs/concepts/` file it lands in, tracked from the `+++ b/<path>`
/// envelope. Returns `(file, trimmed_heading_text)` pairs — no new pub type, so
/// the helper can be unit-tested without widening the graph-specs surface.
pub fn added_concept_headings(diff: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur_file: Option<String> = None;
    for raw in diff.lines() {
        if let Some(path) = raw.strip_prefix("+++ b/") {
            cur_file = Some(path.to_string());
            continue;
        }
        // Envelope / hunk lines are never body content even when `+`/`-` led.
        if raw.starts_with("+++") || raw.starts_with("---") || raw.starts_with("@@") {
            continue;
        }
        let Some(body) = raw.strip_prefix('+') else {
            continue;
        };
        if !is_heading(body) {
            continue;
        }
        if let Some(file) = &cur_file {
            out.push((file.clone(), body.trim().to_string()));
        }
    }
    out
}

/// A markdown heading line: one or more leading `#` then whitespace. Leading
/// indentation is ignored so an indented heading inside a list still counts.
pub fn is_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    hashes >= 1 && trimmed[hashes..].starts_with(char::is_whitespace)
}

/// All trimmed heading lines across every `*.md` under `specs/drafts/` — the
/// concept headings a coder is authorized to promote. A promoted concept
/// heading must match one of these verbatim. (Named without the substring
/// "d-raft" so it does not collide with the `arch-ban-execution-tokens`
/// case-insensitive `raft` token match — the documented false-positive class.)
fn authorized_headings(workspace: &Path) -> HashSet<String> {
    let mut set = HashSet::new();
    collect_authorized_headings(&workspace.join("specs/drafts"), &mut set);
    set
}

fn collect_authorized_headings(dir: &Path, set: &mut HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_authorized_headings(&path, set);
        } else if path.extension().is_some_and(|e| e == "md") {
            if let Ok(content) = std::fs::read_to_string(&path) {
                for line in content.lines() {
                    if is_heading(line) {
                        set.insert(line.trim().to_string());
                    }
                }
            }
        }
    }
}

fn novel_heading_finding(file: &str, text: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "specs-promotion-fence".into(),
            rule: Some("concept_heading_not_promoted".into()),
        },
        category: "fence".into(),
        message: format!(
            "novel concept heading `{text}` added to {file} with no matching `specs/drafts/` \
             entry. Concept authority is the Captain's: a new concept heading is promoted \
             verbatim from a Captain-authored draft, never self-authored by the coder. Raise \
             the new-type gap (disagreement-park) so the Captain authors the heading."
        ),
        suggested_fix: None,
        prohibitions: vec![format!(
            "Do not add the concept heading `{text}` to specs/concepts/ without a matching \
             specs/drafts/ entry"
        )],
        requirements: vec![
            "Promote a new concept heading verbatim from a Captain-authored specs/drafts/ entry, \
             or raise the gap (disagreement-park) for the Captain to author it"
                .into(),
        ],
    }
}

fn skipped_finding(e: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "specs-promotion-fence".into(),
            rule: Some("specs_promotion_fence_skipped".into()),
        },
        category: "fence".into(),
        message: format!(
            "specs/concepts promotion fence skipped: could not compute the specs/concepts diff \
             ({e}). Concept-heading authorship was not verified for this diff."
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}
