//! captain freshness — probe file:line refs cited in a forge issue body
//! against `target_repo@base_branch` to catch drift between issue filing
//! and brief authoring (file split / renamed / moved, line ranges shifted).
//!
//! v1 scope: parse `crates?/<path>.<ext>[:N]` refs out of the issue body,
//! GET the contents endpoint for each, and classify as `OK`, `MISSING`
//! (404), or `LINE_OUT_OF_RANGE { actual_lines }`. Adjacent surface: parse_pub_name_refs at line 191 and classify_pub_name_against_row at line 255 land the pub-name verification path; N-consumer counting remains the remaining gap.
//!
//! The `parse_file_refs` helper is factored out so unit tests can drive
//! the regex directly without spinning up a network mock.

use crate::materialization::snapshot_root;
use anyhow::{anyhow, Context, Result};
use base64::Engine;
use orchestrator_types::{AssertionId, Brief, CommitSha, TargetRepo};
use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::OnceLock;
use tracing;

/// Running counters across both probe loops. Aggregated once at the end
/// of `run_freshness` for the summary line and the exit-code decision.
#[derive(Default)]
struct Counters {
    ok: usize,
    missing: usize,
    oor: usize,
    renamed: usize,
}

/// Shared file-ref pattern: matches `crates/...path.ext` with optional `:N`
/// line suffix. Used by both `parse_file_refs` and the backward-search
/// step inside `parse_pub_name_refs`. The original two call sites had
/// nearly-identical patterns (only the `(?m)` flag differed, and since
/// there are no `^`/`$` anchors that flag was a no-op).
fn file_ref_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(crates?/[A-Za-z0-9_./-]+\.(?:rs|toml|md|sh|json|yml|yaml))(?::(\d+))?\b")
            .map_err(|e| tracing::error!(error = %e, "captain_freshness file-ref regex compile failed; no refs will be matched"))
            .ok()
    })
    .as_ref()
}

fn backtick_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"`([^`]+)`")
            .map_err(|e| tracing::error!(error = %e, "captain_freshness backtick regex compile failed; no pub-name refs will be matched"))
            .ok()
    })
    .as_ref()
}

fn ident_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:[A-Z][A-Za-z0-9]+|[a-z_][a-z0-9_]*)$")
            .map_err(|e| tracing::error!(error = %e, "captain_freshness ident regex compile failed; no pub-name refs will be matched"))
            .ok()
    })
    .as_ref()
}

/// Classification of a single file:line ref against the target repo.
///
/// Variant names mirror the operator-facing stdout column values
/// (`OK` / `MISSING` / `LINE_OUT_OF_RANGE`). `pub` because integration
/// tests under `tests/` need to construct/match it — `pub(crate)` would
/// not be visible across the crate boundary, and inline `#[cfg(test)]`
/// modules in `src/` are banned by `arch-ban-inline-cfg-test-in-src.cypher`.
#[derive(Debug, PartialEq)]
pub enum RefStatus {
    Ok,
    Missing,
    OutOfRange {
        actual_lines: u64,
    },
    Renamed {
        name: String,
        expected_file: String,
        actual_file: String,
    },
}

/// One row from a cfdb `query` invocation: the qname-plus-file projection
/// the pub-name probe consumes. `pub` so unit tests can construct fixtures
/// without going through the cfdb subprocess.
#[derive(Debug, PartialEq)]
pub struct CfdbRow {
    pub qname: String,
    pub file: String,
}

/// English words that look like CamelCase / snake_case identifiers but are
/// just prose markers — skip them in [`parse_pub_name_refs`] so they don't
/// pollute the probe set.
const EN_ALLOWLIST: &[&str] = &["TODO", "FIXME", "NOTE", "OK", "MISSING"];

/// Pure line-count comparison: classify already-fetched content against
/// an optional expected line number.
///
/// Returns `OutOfRange { actual_lines }` when `expected_line` is `Some(n)`
/// and `n` exceeds the newline-delimited line count of `content`;
/// otherwise `Ok`. `pub` so unit tests can exercise the comparison
/// without HTTP mocking (see [[classify_ref]] for the HTTP-fronted wrapper).
pub fn classify_against_content(content: &str, expected_line: Option<u64>) -> RefStatus {
    let line_count = content.lines().count() as u64;
    match expected_line {
        Some(n) if n > line_count => RefStatus::OutOfRange {
            actual_lines: line_count,
        },
        _ => RefStatus::Ok,
    }
}

/// Probe a single file ref against the forge contents endpoint and
/// classify the result.
///
/// Returns `Ok(RefStatus::Missing)` on HTTP 404, propagates `Err` on any
/// other non-2xx, otherwise base64-decodes the response and delegates
/// the line-count comparison to [`classify_against_content`]. `pub` so
/// integration tests can drive it directly (the inline-`cfg(test)` ban
/// rules out the alternative).
pub fn classify_ref(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    base_branch: &str,
    path: &str,
    expected_line: Option<u64>,
) -> Result<RefStatus> {
    let contents_url = format!(
        "https://{forge_host}/api/v1/repos/{target_repo}/contents/{path}?ref={base_branch}"
    );
    let resp = client
        .get(&contents_url)
        .header("Authorization", format!("token {token}"))
        .send()
        .with_context(|| format!("GET {contents_url}"))?;
    let status = resp.status();
    if status.as_u16() == 404 {
        return Ok(RefStatus::Missing);
    }
    if !status.is_success() {
        let detail = resp.text().unwrap_or_default();
        return Err(anyhow!(
            "gitea contents fetch failed for {path}: {status} — {detail}"
        ));
    }
    let body_json: serde_json::Value = resp
        .json()
        .with_context(|| format!("parse contents JSON for {path}"))?;
    let encoded = body_json
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded_bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .with_context(|| format!("decode base64 content for {path}"))?;
    let content = String::from_utf8_lossy(&decoded_bytes);
    Ok(classify_against_content(&content, expected_line))
}

/// Extract file/line refs cited in a forge issue body.
///
/// Returns each distinct `(path, Option<line>)` pair in source order, with
/// later duplicates dropped. The regex requires the `crates?/` prefix so
/// bare filenames like `README.md` are skipped. The optional `:N` line
/// number is captured when present; the line-only-form is preserved
/// distinct from the no-line form.
pub fn parse_file_refs(body: &str) -> Vec<(String, Option<u64>)> {
    let Some(re) = file_ref_regex() else {
        return Vec::new();
    };
    let mut seen: HashSet<(String, Option<u64>)> = HashSet::new();
    let mut refs: Vec<(String, Option<u64>)> = Vec::new();
    for caps in re.captures_iter(body) {
        let Some(path_match) = caps.get(1) else {
            continue;
        };
        let path = path_match.as_str().to_string();
        let line = caps.get(2).and_then(|m| m.as_str().parse::<u64>().ok());
        let key = (path.clone(), line);
        if seen.insert(key) {
            refs.push((path, line));
        }
    }
    refs
}

/// Compute the `(window_start, line_end)` byte range in `body` for the
/// contextual lookup window around a backtick-quoted name at byte offset
/// `name_start`. The window extends up to 4 lines back from the line
/// containing `name_start` and to the end of that same line.
fn context_window(body: &str, name_start: usize) -> (usize, usize) {
    let before = &body[..name_start];
    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut window_start = line_start;
    for _ in 0..4 {
        if window_start == 0 {
            break;
        }
        let prior = &body[..window_start - 1];
        window_start = prior.rfind('\n').map(|i| i + 1).unwrap_or(0);
    }
    let after = &body[name_start..];
    let line_end = name_start + after.find('\n').unwrap_or(after.len());
    (window_start, line_end)
}

/// Extract pub-name refs cited in a forge issue body.
///
/// Scans the body for backtick-quoted spans and matches an identifier when
/// the delimited content is either CamelCase (an uppercase letter followed
/// by one or more alphanumeric characters) or snake_case (a lowercase
/// letter or underscore followed by lowercase, digit, or underscore
/// characters). For each match, searches backward in the body within the
/// preceding five lines for the nearest file ref matching the
/// `parse_file_refs` regex; if found, pairs them — else pairs with `None`.
///
/// Identifiers whose name matches [`EN_ALLOWLIST`] case-insensitive are
/// skipped. The output is deduplicated by name, keeping the first
/// occurrence in source order.
pub fn parse_pub_name_refs(body: &str) -> Vec<(String, Option<String>)> {
    let (Some(backtick_re), Some(ident_re), Some(path_re)) =
        (backtick_regex(), ident_regex(), file_ref_regex())
    else {
        return Vec::new();
    };

    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<(String, Option<String>)> = Vec::new();

    for caps in backtick_re.captures_iter(body) {
        let Some(name_match) = caps.get(1) else {
            continue;
        };
        let name = name_match.as_str();
        if !ident_re.is_match(name) {
            continue;
        }
        if EN_ALLOWLIST
            .iter()
            .any(|allow| allow.eq_ignore_ascii_case(name))
        {
            continue;
        }
        if seen.contains(name) {
            continue;
        }

        let start = name_match.start();
        let (window_start, line_end) = context_window(body, start);
        let window = &body[window_start..line_end];
        let ident_in_window = start - window_start;
        let nearest_path = path_re
            .captures_iter(window)
            .filter_map(|c| c.get(1))
            .min_by_key(|m| {
                let mid = (m.start() + m.end()) / 2;
                mid.abs_diff(ident_in_window)
            })
            .map(|m| m.as_str().to_string());

        seen.insert(name.to_string());
        out.push((name.to_string(), nearest_path));
    }

    out
}

/// Pure verdict for a pub-name probe against an optional cfdb row.
///
/// `row = None` → `Missing` (cfdb has no qname ending in `::<name>`).
/// `row = Some(r)` with `expected_file = Some(p)` and `r.file != p` →
/// `Renamed { name, expected_file: p, actual_file: r.file }`.
/// Otherwise → `Ok`. Pure helper so unit tests can exercise the
/// classification without driving the cfdb subprocess.
pub fn classify_pub_name_against_row(
    name: &str,
    expected_file: Option<&str>,
    row: Option<&CfdbRow>,
) -> RefStatus {
    let Some(row) = row else {
        return RefStatus::Missing;
    };
    if let Some(p) = expected_file {
        if row.file != p {
            return RefStatus::Renamed {
                name: name.to_string(),
                expected_file: p.to_string(),
                actual_file: row.file.clone(),
            };
        }
    }
    RefStatus::Ok
}

/// Probe a single pub-name against a pre-populated cfdb cache.
///
/// Shells out to `cfdb query` with a Cypher pattern that matches Items
/// whose `qname` ends with `::<name>` (regex anchored at end-of-qname
/// after a `::` separator). Parses stdout JSON; if `rows` is empty
/// delegates to [`classify_pub_name_against_row`] with `None`, else
/// takes the first row's `qname`/`file` strings, builds a [`CfdbRow`],
/// and delegates.
pub fn probe_pub_name(
    name: &str,
    expected_file: Option<&str>,
    cfdb_db: &std::path::Path,
    keyspace: &str,
) -> Result<RefStatus> {
    let cfdb_db_str = cfdb_db.to_string_lossy().to_string();
    let mut cypher = String::from(r#"MATCH (i:Item) WHERE i.qname =~ ".*"#);
    cypher.push_str("::");
    cypher.push_str(name);
    cypher.push_str(r#"$" RETURN i.qname, i.file LIMIT 1"#);

    let output = std::process::Command::new("cfdb")
        .args([
            "query",
            "--db",
            &cfdb_db_str,
            "--keyspace",
            keyspace,
            &cypher,
        ])
        .output()
        .with_context(|| format!("invoke cfdb query for pub-name `{name}`"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        return Err(anyhow!("cfdb query failed for pub-name `{name}`: {stderr}"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .with_context(|| format!("parse cfdb query stdout JSON for pub-name `{name}`"))?;
    let rows = parsed.get("rows").and_then(|v| v.as_array());
    let row = rows.and_then(|r| r.first()).and_then(|first| {
        let qname = first.get("qname").and_then(|v| v.as_str())?;
        let file = first.get("file").and_then(|v| v.as_str())?;
        Some(CfdbRow {
            qname: qname.to_string(),
            file: file.to_string(),
        })
    });
    Ok(classify_pub_name_against_row(
        name,
        expected_file,
        row.as_ref(),
    ))
}

/// Build the blocking reqwest client used for every forge call from
/// `run_freshness`. Centralised so the timeout + invalid-certs policy
/// is set once.
fn build_forge_client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .context("build blocking reqwest client")
}

/// Fetch the issue body string from the forge. Returns `Err` on transport
/// failure, non-2xx status, or JSON parse failure; returns an empty string
/// when the issue exists but has no body.
fn fetch_issue_body(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    issue: u64,
) -> Result<String> {
    let issue_url = format!("https://{forge_host}/api/v1/repos/{target_repo}/issues/{issue}");
    let resp = client
        .get(&issue_url)
        .header("Authorization", format!("token {token}"))
        .send()
        .with_context(|| format!("GET {issue_url}"))?;
    let status = resp.status();
    if !status.is_success() {
        let detail = resp.text().unwrap_or_default();
        return Err(anyhow!("gitea issue fetch failed: {status} — {detail}"));
    }
    let json: serde_json::Value = resp.json().context("parse issue JSON")?;
    Ok(json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string())
}

/// Fetch the tip commit SHA for `base_branch` from the forge. Returns
/// `None` on any failure (transport, non-2xx, JSON parse, missing field)
/// after printing a `(pub-name probe skipped: ...)` line to stderr — the
/// freshness run treats every pub-name skip as soft.
fn fetch_branch_sha(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    base_branch: &str,
) -> Option<String> {
    let branch_url =
        format!("https://{forge_host}/api/v1/repos/{target_repo}/branches/{base_branch}");
    let resp = match client
        .get(&branch_url)
        .header("Authorization", format!("token {token}"))
        .send()
    {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!(target_repo = %target_repo, branch = %base_branch, error = %err, "pub-name probe skipped: branch-SHA GET failed");
            return None;
        }
    };
    let status = resp.status();
    if !status.is_success() {
        tracing::warn!(target_repo = %target_repo, branch = %base_branch, status = %status, "pub-name probe skipped: branch-SHA GET returned non-success");
        return None;
    }
    let json: serde_json::Value = match resp.json() {
        Ok(j) => j,
        Err(err) => {
            tracing::warn!(target_repo = %target_repo, branch = %base_branch, error = %err, "pub-name probe skipped: branch-SHA JSON parse failed");
            return None;
        }
    };
    match json
        .get("commit")
        .and_then(|c| c.get("id"))
        .and_then(|v| v.as_str())
    {
        Some(sha) => Some(sha.to_string()),
        None => {
            tracing::warn!(target_repo = %target_repo, branch = %base_branch, "pub-name probe skipped: branch tip SHA missing from forge response");
            None
        }
    }
}

/// Resolve the cached cfdb directory for `(slug, rev)` if it exists.
/// Returns `None` (with a stderr skip note) when the SHA is malformed or
/// the cache has not been populated yet.
fn resolve_cfdb_dir(
    rev: &str,
    cache_root: &Path,
    slug: &str,
    target_repo: &str,
) -> Option<PathBuf> {
    let commit_sha = match CommitSha::from_str(rev) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(target_repo = %target_repo, rev = %rev, error = %e, "pub-name probe skipped: commit SHA parse failed");
            return None;
        }
    };
    let root = snapshot_root(cache_root, slug, &commit_sha);
    let cfdb_json = root.join("cfdb").join(format!("{slug}.json"));
    if !cfdb_json.is_file() {
        tracing::warn!(target_repo = %target_repo, path = %cfdb_json.display(), "pub-name probe skipped: cfdb cache absent — run captain ground --target-repo to populate");
        return None;
    }
    Some(root.join("cfdb"))
}

/// Probe every parsed file:line ref and print one stdout row per ref.
/// Increments `counters` in place; the caller aggregates with the
/// pub-name pass for the summary line.
fn probe_file_refs(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    base_branch: &str,
    refs: &[(String, Option<u64>)],
    counters: &mut Counters,
) -> Result<()> {
    for (path, line) in refs {
        let display = match line {
            Some(n) => format!("{path}:{n}"),
            None => path.clone(),
        };
        match classify_ref(
            client,
            token,
            forge_host,
            target_repo,
            base_branch,
            path,
            *line,
        )? {
            RefStatus::Ok => {
                counters.ok += 1;
                println!("{display}\tOK\t");
            }
            RefStatus::Missing => {
                counters.missing += 1;
                println!("{display}\tMISSING\t{path}");
            }
            RefStatus::OutOfRange { actual_lines } => {
                counters.oor += 1;
                println!("{display}\tLINE_OUT_OF_RANGE\tactual {actual_lines} lines");
            }
            RefStatus::Renamed { .. } => unreachable!(
                "file:line probe must not produce Renamed; it is a pub-name probe verdict"
            ),
        }
    }
    Ok(())
}

/// Probe every parsed pub-name ref against the cached cfdb directory and
/// print one stdout row per ref. Increments `counters` in place.
fn probe_pub_name_refs(
    body: &str,
    cfdb_dir: &Path,
    slug: &str,
    counters: &mut Counters,
) -> Result<()> {
    for (name, expected_file) in parse_pub_name_refs(body) {
        match probe_pub_name(&name, expected_file.as_deref(), cfdb_dir, slug)? {
            RefStatus::Ok => {
                counters.ok += 1;
                println!("{name}\tOK\t");
            }
            RefStatus::Missing => {
                counters.missing += 1;
                println!("{name}\tMISSING\t");
            }
            RefStatus::Renamed {
                expected_file,
                actual_file,
                ..
            } => {
                counters.renamed += 1;
                println!("{name}\tRENAMED\texpected {expected_file}, actual {actual_file}");
            }
            RefStatus::OutOfRange { .. } => unreachable!(
                "pub-name probe must not produce OutOfRange; it is a file:line probe verdict"
            ),
        }
    }
    Ok(())
}

/// Run the pub-name probe phase of [`run_freshness`]: resolve the cached cfdb
/// directory for `rev` and probe every pub-name ref in `body`. Returns
/// `Ok(())` immediately (soft-skip) when the cfdb directory is unavailable —
/// the freshness gate is advisory / fail-open on missing prerequisites.
fn run_pub_name_probe(
    rev: &str,
    target_repo: &str,
    body: &str,
    cache_root: &Path,
    slug: &str,
    counters: &mut Counters,
) -> Result<()> {
    let Some(cfdb_dir) = resolve_cfdb_dir(rev, cache_root, slug, target_repo) else {
        return Ok(());
    };
    probe_pub_name_refs(body, &cfdb_dir, slug, counters)
}

/// Run the freshness probe end-to-end: fetch the issue body, parse refs,
/// probe each against `target_repo@base_branch` via the forge contents
/// endpoint, print a table to stdout, print a summary to stderr, and
/// return exit code 0 (all clean) or 1 (any MISSING / LINE_OUT_OF_RANGE).
pub fn run_freshness(
    target_repo: &str,
    issue: u64,
    base_branch: &str,
    forge_host: &str,
    cache_root: &Path,
) -> Result<i32> {
    let token = std::env::var("GITEA_TOKEN")
        .context("GITEA_TOKEN env var required for forge issue fetch")?;
    let client = build_forge_client()?;

    let body = fetch_issue_body(&client, &token, forge_host, target_repo, issue)?;

    let mut refs = parse_file_refs(&body);
    refs.sort();

    let mut counters = Counters::default();
    probe_file_refs(
        &client,
        &token,
        forge_host,
        target_repo,
        base_branch,
        &refs,
        &mut counters,
    )?;

    let slug = TargetRepo::from_str(target_repo)
        .map_err(|e| anyhow!("invalid target_repo {target_repo:?}: {e}"))?
        .slug();

    if let Some(rev) = fetch_branch_sha(&client, &token, forge_host, target_repo, base_branch) {
        run_pub_name_probe(&rev, target_repo, &body, cache_root, &slug, &mut counters)?;
    }

    let Counters {
        ok,
        missing,
        oor,
        renamed,
    } = counters;
    let total = ok + missing + oor + renamed;
    tracing::info!(target_repo = %target_repo, total = total, ok = ok, missing = missing, oor = oor, renamed = renamed, "freshness probe complete");

    if missing == 0 && oor == 0 && renamed == 0 {
        Ok(0)
    } else {
        Ok(1)
    }
}

// =============================================================================
// Verb-freshness probe (issue #1256) — dispatch-time staleness gate.
// =============================================================================

/// Verb kind parsed from a brief `issue_body` line. See `captain_freshness.md
/// ## VerbKind` for the operator-facing semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbKind {
    Create,
    Delete,
    Replace,
    Update,
    Move,
}

/// One structured verb parsed from an `issue_body` line. See
/// `captain_freshness.md ## Verb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verb {
    pub kind: VerbKind,
    pub path: String,
    pub line: Option<u64>,
    /// Populated only for `MOVE <src> -> <dst>` verbs.
    pub dst: Option<String>,
    pub description: String,
    /// The raw verb line as it appeared in `issue_body` (for diagnostics).
    pub raw: String,
}

/// Diagnostic carrier for one pre-applied verb. See `captain_freshness.md
/// ## StaleVerb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleVerb {
    pub raw: String,
    pub reason: String,
}

/// Forge probe result for one verb's target file. See `captain_freshness.md
/// ## VerbFileState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerbFileState {
    Present(String),
    Absent,
}

/// Line-by-line verb parser. Recognises the five verb tokens at line start
/// (bare, or after a `### <n>. ` numbered-heading prefix consistent with
/// `precommit_gate::body_has_verb_syntax`). Lines that do not match are
/// skipped silently — the parser is shape-focused, not a syntax validator.
pub fn parse_verbs(body: &str) -> Vec<Verb> {
    let mut out = Vec::new();
    for raw_line in body.lines() {
        let line = strip_numbered_heading(raw_line);
        let Some((kind, rest)) = match_verb_token(line) else {
            continue;
        };
        let Some(parsed) = parse_verb_remainder(kind, rest, raw_line) else {
            continue;
        };
        out.push(parsed);
    }
    out
}

fn strip_numbered_heading(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("### ") else {
        return line;
    };
    let mut digit_count = 0usize;
    for c in rest.chars() {
        if c.is_ascii_digit() {
            digit_count += 1;
        } else {
            break;
        }
    }
    if digit_count == 0 {
        return line;
    }
    let after_digits = &rest[digit_count..];
    if let Some(after_dot_space) = after_digits.strip_prefix(". ") {
        after_dot_space
    } else {
        line
    }
}

fn match_verb_token(line: &str) -> Option<(VerbKind, &str)> {
    for (token, kind) in [
        ("CREATE ", VerbKind::Create),
        ("DELETE ", VerbKind::Delete),
        ("REPLACE ", VerbKind::Replace),
        ("UPDATE ", VerbKind::Update),
        ("MOVE ", VerbKind::Move),
    ] {
        if let Some(rest) = line.strip_prefix(token) {
            return Some((kind, rest));
        }
    }
    None
}

fn parse_verb_remainder(kind: VerbKind, rest: &str, raw_line: &str) -> Option<Verb> {
    let rest = rest.trim_start();
    // First whitespace-delimited token is the path[:line].
    let (path_token, tail) = match rest.find(char::is_whitespace) {
        Some(idx) => (&rest[..idx], rest[idx..].trim_start()),
        None => (rest, ""),
    };
    if path_token.is_empty() {
        return None;
    }
    let (path, line) = split_path_line(path_token);
    if !path.starts_with("crates/") && !path.starts_with("crate/") {
        // Bound the scanned surface to repo-local paths the same way
        // `parse_file_refs` does — the staleness gate runs against forge
        // contents-endpoint paths only.
        return None;
    }
    let (dst, description) = if matches!(kind, VerbKind::Move) {
        extract_move_dst(tail)
    } else {
        (None, tail.to_string())
    };
    Some(Verb {
        kind,
        path: path.to_string(),
        line,
        dst,
        description,
        raw: raw_line.to_string(),
    })
}

fn split_path_line(token: &str) -> (&str, Option<u64>) {
    let Some(colon_idx) = token.rfind(':') else {
        return (token, None);
    };
    let (head, tail) = token.split_at(colon_idx);
    let after_colon = &tail[1..];
    if !after_colon.is_empty() && after_colon.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = after_colon.parse::<u64>() {
            return (head, Some(n));
        }
    }
    (token, None)
}

fn extract_move_dst(tail: &str) -> (Option<String>, String) {
    let trimmed = tail.trim_start();
    let Some(after_arrow) = trimmed.strip_prefix("-> ") else {
        return (None, tail.to_string());
    };
    let after_arrow = after_arrow.trim_start();
    let (dst_token, rest) = match after_arrow.find(char::is_whitespace) {
        Some(idx) => (&after_arrow[..idx], after_arrow[idx..].trim_start()),
        None => (after_arrow, ""),
    };
    if dst_token.is_empty() {
        return (None, tail.to_string());
    }
    let (dst_path, _line) = split_path_line(dst_token);
    (Some(dst_path.to_string()), rest.to_string())
}

/// Collect all token runs from `s`. A token run is a maximal contiguous
/// span of [`is_token_char`] characters. Returns `(start, end)` byte
/// offsets into `s` for each run, in source order.
fn collect_token_runs(s: &str) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut in_run = false;
    let mut run_start = 0usize;
    for (i, c) in s.char_indices() {
        if is_token_char(c) {
            if !in_run {
                run_start = i;
                in_run = true;
            }
        } else if in_run {
            runs.push((run_start, i));
            in_run = false;
        }
    }
    if in_run {
        runs.push((run_start, s.len()));
    }
    runs
}

/// Extract the longest "salient" token from a verb description, where a
/// salient token is an alphanumeric / underscore / `::` run of length
/// ≥ 12 characters. Returns `None` when no such token exists — the
/// staleness gate treats short / generic descriptions as not-checkable,
/// keeping the heuristic conservative on false positives.
pub fn salient_token(description: &str) -> Option<String> {
    const MIN_LEN: usize = 12;
    let mut best: Option<(usize, usize)> = None;
    for (start, end) in collect_token_runs(description) {
        let is_longer = best.is_none_or(|(s, e)| end - start > e - s);
        if end - start >= MIN_LEN && is_longer {
            best = Some((start, end));
        }
    }
    best.map(|(s, e)| description[s..e].to_string())
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == ':'
}

/// Whole-word positional / anchor markers. A token in a verb description at or
/// after one of these names an EXISTING anchor the verb references only to
/// position the change (e.g. "add `X` after the existing `Y`"); the anchor is
/// present at HEAD *by definition*, so it must NOT count toward staleness —
/// only the introduced symbol does (#1427). Matched case-insensitively as a
/// whole `is_token_char` run, so identifiers like `after_hook` or
/// `below_threshold` do not trip a marker.
const ANCHOR_MARKERS: &[&str] = &[
    "after",
    "before",
    "below",
    "above",
    "following",
    "preceding",
    "near",
    "beneath",
    "beside",
    "underneath",
    "existing",
    "between",
];

/// Content of the first backtick-delimited code span in `description`, e.g.
/// "add `pub mod brief_sequencer;` after ..." → "pub mod brief_sequencer;".
/// `None` when there is no `` `...` `` pair. By convention a verb names the
/// symbol it INTRODUCES in its first code span and any positional anchor in a
/// later one, so the first span isolates the introduced symbol (#1427).
fn first_backtick_span(description: &str) -> Option<&str> {
    let open = description.find('`')?;
    let rest = &description[open + 1..];
    let close = rest.find('`')?;
    Some(&rest[..close])
}

/// `description` truncated at the first whole-word positional anchor marker
/// (`ANCHOR_MARKERS`), so a mentioned anchor identifier is not mistaken for the
/// introduced symbol when the description carries no backtick span (#1427).
/// Returns the whole description when no marker is present — non-positional
/// UPDATE/REPLACE verbs keep their prior longest-salient-token behavior.
fn introduced_clause(description: &str) -> &str {
    for (start, end) in collect_token_runs(description) {
        let word = &description[start..end];
        if ANCHOR_MARKERS.iter().any(|m| word.eq_ignore_ascii_case(m)) {
            return &description[..start];
        }
    }
    description
}

/// The symbol a verb's freshness is checked against: the thing the verb
/// INTRODUCES, never a positional anchor it merely names (#1427). Prefers the
/// first backtick code span (the introduced symbol by convention); otherwise
/// the clause before the first anchor marker. `None` when neither yields a
/// salient token ≥ 12 chars — the gate stays conservative on un-checkable
/// descriptions, exactly as `salient_token` alone did.
fn freshness_probe_token(description: &str) -> Option<String> {
    if let Some(span) = first_backtick_span(description) {
        return salient_token(span);
    }
    salient_token(introduced_clause(description))
}

fn classify_create_verb(verb: &Verb, state: &VerbFileState) -> Option<StaleVerb> {
    match state {
        VerbFileState::Present(_) => Some(StaleVerb {
            raw: verb.raw.clone(),
            reason: format!("file already exists at HEAD: {}", verb.path),
        }),
        VerbFileState::Absent => None,
    }
}

fn classify_delete_verb(verb: &Verb, state: &VerbFileState) -> Option<StaleVerb> {
    match state {
        VerbFileState::Absent => Some(StaleVerb {
            raw: verb.raw.clone(),
            reason: format!("file absent at HEAD: {}", verb.path),
        }),
        VerbFileState::Present(_) => None,
    }
}

fn classify_update_replace_verb(verb: &Verb, state: &VerbFileState) -> Option<StaleVerb> {
    let VerbFileState::Present(content) = state else {
        return None;
    };
    let token = freshness_probe_token(&verb.description)?;
    if content.contains(&token) {
        Some(StaleVerb {
            raw: verb.raw.clone(),
            reason: format!(
                "description substring already present in file at HEAD: {token:?} in {}",
                verb.path
            ),
        })
    } else {
        None
    }
}

fn classify_move_verb(
    verb: &Verb,
    state: &VerbFileState,
    dst_state: Option<&VerbFileState>,
) -> Option<StaleVerb> {
    let src_absent = matches!(state, VerbFileState::Absent);
    let dst_present = matches!(dst_state, Some(VerbFileState::Present(_)));
    if src_absent && dst_present {
        let dst = verb.dst.as_deref().unwrap_or("<unknown>");
        Some(StaleVerb {
            raw: verb.raw.clone(),
            reason: format!(
                "move already applied: {} absent, {} present at HEAD",
                verb.path, dst
            ),
        })
    } else {
        None
    }
}

/// Pure per-verb classification against already-fetched file content.
///
/// `state` is the verb's primary target file's state at `target_repo@base_branch`.
/// `dst_state` is consulted only for `Move` verbs (the destination file's
/// state). Returns `Some(StaleVerb)` when the verb is pre-applied,
/// `None` when fresh.
#[must_use]
pub fn classify_verb_against_state(
    verb: &Verb,
    state: &VerbFileState,
    dst_state: Option<&VerbFileState>,
) -> Option<StaleVerb> {
    match verb.kind {
        VerbKind::Create => classify_create_verb(verb, state),
        VerbKind::Delete => classify_delete_verb(verb, state),
        VerbKind::Update | VerbKind::Replace => classify_update_replace_verb(verb, state),
        VerbKind::Move => classify_move_verb(verb, state, dst_state),
    }
}

/// Probe a single file path at `target_repo@base_branch` via the forge
/// contents endpoint and return its [`VerbFileState`]. Returns
/// `Ok(VerbFileState::Absent)` on HTTP 404, propagates `Err` on any other
/// non-2xx.
pub fn probe_verb_file(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    base_branch: &str,
    path: &str,
) -> Result<VerbFileState> {
    let contents_url = format!(
        "https://{forge_host}/api/v1/repos/{target_repo}/contents/{path}?ref={base_branch}"
    );
    let resp = client
        .get(&contents_url)
        .header("Authorization", format!("token {token}"))
        .send()
        .with_context(|| format!("GET {contents_url}"))?;
    let status = resp.status();
    if status.as_u16() == 404 {
        return Ok(VerbFileState::Absent);
    }
    if !status.is_success() {
        let detail = resp.text().unwrap_or_default();
        return Err(anyhow!(
            "gitea contents fetch failed for {path}: {status} — {detail}"
        ));
    }
    let body_json: serde_json::Value = resp
        .json()
        .with_context(|| format!("parse contents JSON for {path}"))?;
    let encoded = body_json
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded_bytes = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .with_context(|| format!("decode base64 content for {path}"))?;
    Ok(VerbFileState::Present(
        String::from_utf8_lossy(&decoded_bytes).into_owned(),
    ))
}

/// Outcome of [`detect_stale_verbs_for_dispatch`]: either the probe ran
/// to completion and returned a (possibly empty) stale-verb set, OR it
/// was skipped because a prerequisite was absent (no `GITEA_TOKEN`, no
/// `forge.default_host`, etc.).
#[derive(Debug)]
pub enum VerbFreshnessOutcome {
    /// Probe ran. Empty `Vec` = every verb is fresh; non-empty = reject.
    Probed(Vec<StaleVerb>),
    /// Probe skipped (fail-open). Carries an operator-facing reason.
    Skipped(String),
}

/// Dispatch-time entry point: read the brief's `payload.issue_body` and
/// `payload.base_branch`, probe each verb against `target_repo@base_branch`
/// via the forge contents endpoint, and return either the stale-verb set
/// or a `Skipped` reason. Fail-open on missing prerequisites — the gate
/// adds a check, it must not turn a transient infra-config gap into a
/// dispatch outage.
pub fn detect_stale_verbs_for_dispatch(
    issue_body: &str,
    target_repo: &str,
    base_branch: &str,
    forge_host: &str,
) -> Result<VerbFreshnessOutcome> {
    if parse_verbs(issue_body).is_empty() {
        return Ok(VerbFreshnessOutcome::Skipped(
            "issue_body contains no verb lines".into(),
        ));
    }
    let token = match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => {
            return Ok(VerbFreshnessOutcome::Skipped(
                "GITEA_TOKEN not set in env (verb-freshness probe needs forge read access)".into(),
            ));
        }
    };
    let client = match build_forge_client() {
        Ok(c) => c,
        Err(e) => {
            return Ok(probe_result_to_outcome(Err(e)));
        }
    };
    let probe = detect_stale_verbs_via_forge(
        &client,
        &token,
        forge_host,
        target_repo,
        base_branch,
        issue_body,
    );
    Ok(probe_result_to_outcome(probe))
}

/// Map the result of [`detect_stale_verbs_via_forge`] (or any other
/// forge-fronted probe variant) into a [`VerbFreshnessOutcome`].
///
/// `Ok(stale)` → `Probed(stale)`; `Err(e)` → `Skipped` with a reason
/// string that flags the transport-error class so an operator reading
/// the dispatch stderr knows the gate was fail-open rather than passing.
/// Pure helper so the fail-open behaviour is unit-testable without
/// driving a forge mock — the spec invariant under
/// `captain_freshness.md #### VerbFreshness behavior` is that a
/// transient forge 5xx / network timeout / auth hiccup does NOT block
/// dispatch.
pub fn probe_result_to_outcome(probe: Result<Vec<StaleVerb>>) -> VerbFreshnessOutcome {
    match probe {
        Ok(stale) => VerbFreshnessOutcome::Probed(stale),
        Err(e) => VerbFreshnessOutcome::Skipped(format!(
            "verb-freshness probe transport error (fail-open; dispatch proceeds): {e:#}"
        )),
    }
}

/// Detect every pre-applied verb in a brief `issue_body` against
/// `target_repo@base_branch` HEAD. See `captain_freshness.md ##
/// VerbFreshness behavior` for the per-verb heuristic.
///
/// Returns an empty `Vec` when every parsed verb is fresh (or when the
/// body contains no verb lines — verbs absent ≠ stale). A non-empty
/// return means the dispatch should reject.
pub fn detect_stale_verbs_via_forge(
    client: &reqwest::blocking::Client,
    token: &str,
    forge_host: &str,
    target_repo: &str,
    base_branch: &str,
    issue_body: &str,
) -> Result<Vec<StaleVerb>> {
    let verbs = parse_verbs(issue_body);
    let mut stale = Vec::new();
    for verb in &verbs {
        let primary = probe_verb_file(
            client,
            token,
            forge_host,
            target_repo,
            base_branch,
            &verb.path,
        )?;
        let dst_state = if let (VerbKind::Move, Some(dst)) = (verb.kind, verb.dst.as_deref()) {
            Some(probe_verb_file(
                client,
                token,
                forge_host,
                target_repo,
                base_branch,
                dst,
            )?)
        } else {
            None
        };
        if let Some(s) = classify_verb_against_state(verb, &primary, dst_state.as_ref()) {
            stale.push(s);
        }
    }
    Ok(stale)
}

// --- Dispatch-time contract-anchor resolution gate ---
// Spec: captain_freshness.md #### Dispatch-time contract-anchor resolution

/// Find the heading in `body` with the most word overlap (case-insensitive)
/// with `wanted`. Returns `None` when `body` has no ATX headings with any
/// overlap. Used as a diagnostic hint only — the returned heading is never
/// fed back into the resolver as a second match predicate.
fn nearest_heading_in_body(body: &str, wanted: &str) -> Option<String> {
    let wanted_tokens: Vec<&str> = wanted
        .trim_start_matches('#')
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|t| !t.is_empty())
        .collect();

    let mut best: Option<(usize, String)> = None;
    for line in body.lines() {
        if !line.starts_with('#') {
            continue;
        }
        let after_hashes = line.trim_start_matches('#');
        if !after_hashes.starts_with(' ') {
            continue;
        }
        let heading_text = after_hashes.trim();
        let heading_tokens: Vec<&str> = heading_text
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|t| !t.is_empty())
            .collect();
        let overlap = wanted_tokens
            .iter()
            .filter(|w| heading_tokens.iter().any(|h| h.eq_ignore_ascii_case(w)))
            .count();
        if overlap > 0 {
            match &best {
                None => best = Some((overlap, heading_text.to_string())),
                Some((best_overlap, _)) if overlap > *best_overlap => {
                    best = Some((overlap, heading_text.to_string()));
                }
                _ => {}
            }
        }
    }
    best.map(|(_, h)| h)
}

/// Resolve the nearest-heading hint for one spec_concept anchor miss.
/// Applies the same path normalisation as `resolve_spec_concept_anchor` to
/// find the file, then delegates to [`nearest_heading_in_body`].
/// Returns `None` when the file cannot be read or contains no heading
/// with any word overlap with `section`.
fn find_nearest_heading_in_spec_file(specs_dir: &Path, path: &Path, section: &str) -> Option<String> {
    let rel = path.strip_prefix("specs/concepts").unwrap_or(path);
    let full_path = specs_dir.join(rel);
    let body = std::fs::read_to_string(&full_path).ok()?;
    nearest_heading_in_body(&body, section)
}

/// Check every `AssertionAnchor::SpecConcept` assertion in `brief.contract`
/// against `specs_dir` using the canonical resolver (`resolve_assertion`).
///
/// Resolution is asymmetric, matching the daemon's own policy:
/// - **`SpecConcept` anchors** → resolved via the canonical resolver. Any
///   `NotFound` is collected as a failure with a nearest-heading hint.
/// - **`Cfdb` anchors** → skipped (fail-open); the captain has no SHA-pinned
///   cfdb snapshot. The skip count is returned as the second tuple element.
/// - **`Behavior` anchors** → the canonical resolver trivially returns
///   `Resolved`; they are checked and always pass.
///
/// Returns `(failures, cfdb_skipped)` where `failures` holds
/// `(AssertionId, reason, nearest_heading_suggestion)` triples for every
/// `SpecConcept` anchor that did not resolve, and `cfdb_skipped` is the
/// count of `Cfdb`-variant anchors that were bypassed.
///
/// `pub fn` → no graph-specs entry; `pub` for peer-test visibility.
pub fn check_dispatch_contract_anchors(
    brief: &Brief,
    specs_dir: &Path,
) -> (Vec<(AssertionId, String, Option<String>)>, usize) {
    use crate::anchor_resolver::{resolve_assertion, AnchorResolution, ResolverContext};
    use orchestrator_types::AssertionAnchor;

    let Some(contract) = brief.contract.as_ref() else {
        return (Vec::new(), 0);
    };

    // Build a context pointing at the captain-side specs dir. The cfdb_db
    // sentinel is never consulted — Cfdb anchors are matched and skipped
    // before any resolver call.
    let ctx = ResolverContext {
        cfdb_db: PathBuf::from("/no-cfdb-captain-side"),
        cfdb_keyspace: String::new(),
        specs_dir: specs_dir.to_path_buf(),
    };

    let mut failures: Vec<(AssertionId, String, Option<String>)> = Vec::new();
    let mut cfdb_skipped = 0usize;

    for assertion in &contract.assertions {
        match &assertion.anchor {
            AssertionAnchor::Cfdb { .. } => {
                cfdb_skipped += 1;
            }
            spec_or_behavior_anchor => {
                match resolve_assertion(spec_or_behavior_anchor, &ctx) {
                    AnchorResolution::Resolved => {}
                    AnchorResolution::NotFound { reason } => {
                        let hint =
                            if let AssertionAnchor::SpecConcept { path, section } =
                                spec_or_behavior_anchor
                            {
                                find_nearest_heading_in_spec_file(specs_dir, path, section)
                            } else {
                                None
                            };
                        failures.push((assertion.id.clone(), reason, hint));
                    }
                }
            }
        }
    }

    (failures, cfdb_skipped)
}
