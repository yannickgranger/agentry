//! Mission FRAME step — Contract authoring for the mission-advance brief.
//! Per `specs/concepts/mission.md #### The loop` (FRAME node) and
//! `specs/concepts/brief_contract.md ## AssertionAnchor`.
//!
//! ## Design
//!
//! FRAME spawns a Captain Claude session that receives the chosen objective
//! context and authors the mission-advance brief's Contract. The session
//! outputs its Contract as JSON between `<contract>` and `</contract>` tags.
//!
//! The DISPATCH step assembles the brief and submits it via
//! `redis_io::submit_brief`. The orchestration of FRAME + DISPATCH lives in
//! the binary (`mission_wake_runner.rs`); this module exports the pure building
//! blocks so the peer `tests/` crate can verify each step in isolation.
//!
//! Per INV-mission-contract: a wake that cannot produce a non-empty anchored
//! Contract records a loop no-op and must never dispatch.
//!
//! Per INV-mission-provenance: the mission-advance brief MUST carry the
//! selected objective's `issue_number` in its payload as the provenance join
//! key. This is the fact the `arch-check.sh` INV-mission-provenance fence
//! verifies (grep for `"issue_number"` in this file).
//!
//! ## Environment
//!
//! - `CLAUDE_P_TIMEOUT` — wall-clock timeout for the FRAME Claude session
//!   (default: 3600 s).
//! - `AGENTRY_TRANSCRIPTS_DIR` — directory for Claude session transcript files
//!   (default: `/transcripts`). Environment-derived so the runner works in
//!   both the standalone host CLI context and the containerized
//!   captain-mission topology context.

use crate::planner::DEFAULT_CHILD_TOPOLOGY;
use orchestrator_types::{
    now, Assertion, AssertionAnchor, AssertionId, Brief, BriefId, Budget, Contract, EscalationMode,
    MissionIntent, OffensiveCandidate, TaskShape, VersionedRef,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Environment-derived transcript directory for FRAME sessions.
///
/// Defaults to `/transcripts` (the container-bind-mounted path) when not set.
/// Override via `AGENTRY_TRANSCRIPTS_DIR` for the standalone host CLI context
/// (e.g. in CI or local development where the container path is absent). This
/// indirection is the "environment-derived" guarantee the grounded facts
/// require so the runner works unchanged across both contexts.
pub fn frame_transcripts_dir() -> String {
    std::env::var("AGENTRY_TRANSCRIPTS_DIR").unwrap_or_else(|_| "/transcripts".into())
}

/// Build the FRAME prompt for the Captain Claude session.
///
/// The session receives the chosen objective's issue body, the SELECT
/// rationale, and the mission context. It is asked to author the
/// mission-advance brief's Contract as JSON between `<contract>` tags.
///
/// Pure — no I/O. Consumed by `run_frame_session` and the peer `tests/`
/// crate.
pub fn build_frame_prompt(
    intent: &MissionIntent,
    candidate: &OffensiveCandidate,
    select_rationale: &str,
    issue_body: &str,
) -> String {
    let target_repo = intent.target_repo.to_string();
    let issue_number = candidate.issue_ref;
    format!(
        "You are a Captain session in the agentry mission loop. \
Your task is to author a Contract for a mission-advance brief that will advance the following objective.\n\
\n\
## Mission Context\n\
\n\
Target repo: {target_repo}\n\
Selected objective issue: #{issue_number}\n\
SELECT rationale: {select_rationale}\n\
\n\
## Forge Issue Body\n\
\n\
{issue_body}\n\
\n\
## Your Task\n\
\n\
Author a Contract for the mission-advance brief. Each assertion declares what must \
be true after the brief lands, anchored to a verifiable form.\n\
\n\
Each assertion requires:\n\
- `id`: unique string (\"A1\", \"A2\", ...)\n\
- `prose`: clear description of what must be true after the brief lands\n\
- `anchor`: exactly one verifiable form:\n\
  - {{\"kind\": \"cfdb\", \"qname\": \"...\"}} — a Rust type or function qname in the \
cfdb keyspace (e.g. \"agentry_role_runtime::mission_frame_dispatch::compose_mission_advance_brief\"); \
use the full module path with crate name and `::` separators\n\
  - {{\"kind\": \"spec_concept\", \"path\": \"specs/concepts/...\", \"section\": \"## ...\"}} \
— a section in a spec file\n\
  - {{\"kind\": \"behavior\", \"behavior\": \"...\"}} — prose describing a behavior a test \
in the diff must exercise (no test path, no fn name — only the behavior)\n\
\n\
Rules:\n\
- Every assertion MUST have exactly one anchor\n\
- Anchors must be specific and non-vacuous\n\
- Minimum 2 assertions for a valid Contract\n\
- Mix anchor kinds: include at least one `behavior` anchor for AC verification\n\
- Anchor family by surface existence at base SHA: use `cfdb` or `spec_concept` \
anchors ONLY for surface (a qname, a spec file section) that already exists in \
the repo at the dispatch base SHA. Surface the brief itself CREATEs takes \
`behavior` anchors (or anchors on existing adjacent surface). Anchors resolve \
at the intake pre-mint gate against a base-SHA snapshot — a `cfdb` or \
`spec_concept` anchor naming to-be-created surface is rejected deterministically \
(AnchorUnresolved); because the mission brief ships before the child's intake \
verdict lands, every subsequent tick re-frames identically and the loop silently \
stalls on the objective.\n\
\n\
Output the Contract as JSON between <contract> and </contract> tags:\n\
\n\
<contract>\n\
{{\n\
  \"assertions\": [\n\
    {{\"id\": \"A1\", \"prose\": \"...\", \"anchor\": {{\"kind\": \"cfdb\", \"qname\": \"...\"}}}},\n\
    {{\"id\": \"A2\", \"prose\": \"...\", \"anchor\": {{\"kind\": \"behavior\", \"behavior\": \"...\"}}}}\n\
  ]\n\
}}\n\
</contract>\n\
\n\
After the JSON block, briefly explain your anchor choices in 1-2 sentences per assertion."
    )
}

/// Parse a Contract from the Claude session's text output.
///
/// Looks for JSON between `<contract>` and `</contract>` tags; falls back to
/// scanning for a JSON object containing `\"assertions\"`. Returns `None`
/// when no valid non-empty anchored Contract can be extracted.
///
/// Per INV-mission-contract: an empty assertions list is vacuous and returns
/// `None`. Every assertion must parse to a valid `AssertionAnchor` — any
/// malformed anchor causes that assertion to be skipped; if all assertions
/// are skipped the result is `None`.
///
/// Pure — no I/O. Consumed by the binary and the peer `tests/` crate.
pub fn parse_contract_from_text(text: &str, brief_id: &BriefId) -> Option<Contract> {
    let json_str = extract_contract_json(text)?;
    let parsed: serde_json::Value = serde_json::from_str(&json_str).ok()?;
    let assertions_raw = parsed.get("assertions")?.as_array()?;
    if assertions_raw.is_empty() {
        return None;
    }
    let mut assertions = Vec::new();
    for item in assertions_raw {
        let Some(id_str) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(prose) = item.get("prose").and_then(|v| v.as_str()) else {
            continue;
        };
        let anchor = item.get("anchor").and_then(parse_anchor);
        let Some(anchor) = anchor else { continue };
        assertions.push(Assertion {
            id: AssertionId(id_str.to_string()),
            prose: prose.to_string(),
            anchor,
        });
    }
    if assertions.is_empty() {
        return None;
    }
    Some(Contract {
        brief_id: brief_id.clone(),
        assertions,
        precursor_artifacts: vec![],
    })
}

/// Compose the mission-advance brief from the authored Contract.
///
/// The brief targets `agentry-self-host-v0` — the code topology the fleet
/// implements in — and stamps `issue_number` into the payload as the
/// provenance join key per INV-mission-provenance.
///
/// Pure — no I/O. Consumed by the binary and the peer `tests/` crate.
/// The arch-check.sh INV-mission-provenance fence greps this file for the
/// `"issue_number"` literal to confirm the join key is stamped here.
pub fn compose_mission_advance_brief(
    issue_number: u64,
    contract: Contract,
    intent: &MissionIntent,
) -> Brief {
    let target_repo = intent.target_repo.to_string();
    let acceptance_criteria: Vec<String> = contract
        .assertions
        .iter()
        .map(|a| a.prose.clone())
        .collect();
    Brief {
        id: contract.brief_id.clone(),
        project: None,
        topology: VersionedRef {
            name: DEFAULT_CHILD_TOPOLOGY.into(),
            version: 1,
        },
        payload: serde_json::json!({
            "issue_number": issue_number,
            "target_repo": target_repo,
            "mission_advance": true,
            "acceptance_criteria": acceptance_criteria,
        }),
        kind: Some(TaskShape::Feature),
        contract: Some(contract),
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "mission-wake-runner".into(),
        submitted_at: now(),
    }
}

/// RAII guard that removes a temporary prompt file on drop.
///
/// Ensures the prompt file written by `run_frame_session` is cleaned up on
/// all exit paths — normal return, early `?` return, or panic — preventing
/// per-session temp file leaks.
struct PromptFileGuard(String);

impl Drop for PromptFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Spawn a Captain Claude session for the FRAME step and return the
/// assistant's final text.
///
/// Writes the transcript to `{transcripts_dir}/{session_id}.frame.jsonl` for
/// post-hoc analysis. Unlike `claude::stream_claude`, this function does NOT
/// call `emit_event` — the wake runner emits a single JSON document to stdout
/// rather than the role-runner event wire format, so trace events must not
/// appear on stdout.
///
/// This function performs **blocking** subprocess I/O. Callers in an async
/// context MUST invoke it via `tokio::task::spawn_blocking` to avoid stalling
/// the async executor for the full session timeout. The temporary prompt file
/// is cleaned up on all exit paths (normal, error, and thread-abort) via
/// `PromptFileGuard`.
///
/// Per the grounded facts: the transcript directory is environment-derived
/// (`AGENTRY_TRANSCRIPTS_DIR`, default `/transcripts`) so the runner works in
/// both the standalone host CLI context and the containerized captain-mission
/// topology context without hardcoded paths.
///
/// `session_id` is used for transcript naming (typically the captain-mission
/// wake brief's ID from `MISSION_WAKE_BRIEF_ID`, or a fallback string).
pub fn run_frame_session(
    session_id: &str,
    prompt: &str,
    transcripts_dir: &str,
) -> Result<String, String> {
    let _ = std::fs::create_dir_all(transcripts_dir);
    let transcript_path = format!("{transcripts_dir}/{session_id}.frame.jsonl");

    let mut transcript = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&transcript_path)
        .map_err(|e| format!("open transcript {transcript_path}: {e}"))?;

    let timeout_secs = std::env::var("CLAUDE_P_TIMEOUT").unwrap_or_else(|_| "3600".into());

    let prompt_file = format!("/tmp/frame-prompt-{session_id}.txt");
    std::fs::write(&prompt_file, prompt)
        .map_err(|e| format!("write prompt file {prompt_file}: {e}"))?;
    // Guard deletes the temp file on every exit path including early `?` returns.
    let _prompt_guard = PromptFileGuard(prompt_file.clone());

    let prompt_handle = std::fs::File::open(&prompt_file)
        .map_err(|e| format!("open prompt file {prompt_file}: {e}"))?;

    let mut child = Command::new("timeout")
        .arg(&timeout_secs)
        .arg("claude")
        .arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .stdin(Stdio::from(prompt_handle))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("HOME", "/root")
        .spawn()
        .map_err(|e| format!("spawn claude: {e}"))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "no stdout on child".to_string())?;

    let stderr_handle = child.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    });

    let mut jsonl_buf = String::new();
    let reader = BufReader::new(stdout);
    for line_result in reader.lines() {
        let Ok(line) = line_result else { break };
        let _ = writeln!(transcript, "{line}");
        jsonl_buf.push_str(&line);
        jsonl_buf.push('\n');
    }
    let _ = transcript.flush();

    let status = child.wait().map_err(|e| format!("wait child: {e}"))?;
    let stderr_tail = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        return Err(format!(
            "claude exited {:?}: {}",
            status.code(),
            stderr_tail.trim()
        ));
    }

    let meta = std::fs::metadata(&transcript_path)
        .map_err(|e| format!("stat transcript {transcript_path}: {e}"))?;
    if meta.len() == 0 {
        return Err(format!("transcript empty: {transcript_path}"));
    }

    Ok(crate::claude::reconstruct_assistant_text_from_jsonl(
        &jsonl_buf,
    ))
}

// ---------------------------------------------------------------------------
// Qname grounding pass — INV-mission-qname-grounding
// ---------------------------------------------------------------------------

/// The rich outcome of grounding one `Cfdb` anchor qname against the
/// SHA-pinned cfdb snapshot during FRAME contract composition.
///
/// Per `specs/concepts/mission.md ## QnameGroundingOutcome` and
/// `INV-mission-qname-grounding`: three outcomes, one per rung of the
/// grounding ladder. Never a bare `bool` — the canonicalized qname and the
/// downgrade reason are what the mission trace event carries.
///
/// Distinct from `anchor_resolver::AnchorResolution` (intake-side, daemon-owned):
/// grounding is composer-side and corrective — runs pre-submit and rewrites the
/// contract so intake's exact-match resolver never fires on a guessable defect.
#[derive(Debug, PartialEq)]
pub enum QnameGroundingOutcome {
    /// qname resolved exactly in the snapshot — kept untouched.
    ExactMatch,
    /// qname resolved as a unique suffix — canonicalized to the full qname.
    UniqueSuffixMatch {
        original_qname: String,
        canonical_qname: String,
    },
    /// qname did not resolve or was ambiguous — assertion downgrades to Behavior.
    AmbiguousOrMissing {
        original_qname: String,
        reason: String,
    },
}

/// Ground all `Cfdb` anchor qnames in `contract` against a cfdb snapshot of
/// `workspace_root`, BEFORE submit per `INV-mission-qname-grounding`.
///
/// Each `Cfdb` qname is resolved using the three-rung ladder:
/// - Exact match → kept untouched.
/// - Unique suffix match → canonicalized to the full qname; intake's exact-match
///   resolver then passes without change.
/// - Unresolvable or ambiguous → assertion anchor downgraded to `Behavior`
///   (behavior text = assertion prose), matching the
///   `INV-mission-anchor-surface-existence` downgrade family.
///
/// If the cfdb snapshot cannot be extracted (binary absent, workspace
/// unreadable), all `Cfdb` assertions are downgraded conservatively — the
/// contract is never returned with unverified `Cfdb` anchors.
///
/// Returns the grounded contract and a per-`Cfdb`-assertion event log for the
/// mission trace (VERB 3: grounding history visible from the trace stream).
pub fn ground_cfdb_qnames(
    contract: Contract,
    workspace_root: &Path,
) -> (Contract, Vec<(AssertionId, QnameGroundingOutcome)>) {
    let Contract {
        brief_id,
        assertions,
        precursor_artifacts,
    } = contract;

    let all_qnames = extract_and_load_qnames(workspace_root);

    let mut grounded_assertions = Vec::with_capacity(assertions.len());
    let mut events: Vec<(AssertionId, QnameGroundingOutcome)> = Vec::new();

    for assertion in assertions {
        if let AssertionAnchor::Cfdb {
            qname: ref qname_str,
        } = assertion.anchor
        {
            // Clone the qname to release the borrow on `assertion` before moving it.
            let owned_qname = qname_str.clone();
            let outcome = ground_qname_against_snapshot(&owned_qname, &all_qnames);
            let grounded = apply_grounding_outcome(assertion, &outcome);
            events.push((grounded.id.clone(), outcome));
            grounded_assertions.push(grounded);
        } else {
            grounded_assertions.push(assertion);
        }
    }

    (
        Contract {
            brief_id,
            assertions: grounded_assertions,
            precursor_artifacts,
        },
        events,
    )
}

/// Pure grounding logic for one qname against a pre-loaded snapshot.
///
/// Exposed so the peer `tests/` crate can verify each outcome variant without
/// a live cfdb subprocess. The full `ground_cfdb_qnames` function calls this
/// after extracting the cfdb snapshot into memory.
///
/// Suffix matching uses `ends_with("::<qname>")` — no regex, no anchors.
/// Coherent with the intake resolver path (exact-match equality): the
/// `UniqueSuffixMatch` outcome carries the canonical full qname that the
/// intake resolver will then pass on exact equality.
pub fn ground_qname_against_snapshot(qname: &str, all_qnames: &[String]) -> QnameGroundingOutcome {
    // Step 1: exact match — identical to the intake resolver path.
    if all_qnames.iter().any(|q| q == qname) {
        return QnameGroundingOutcome::ExactMatch;
    }

    // Step 2: unique suffix match — module-path-less qname resolves to one item.
    // No regex: plain ends_with check. The suffix form is always "::Name".
    let suffix = format!("::{qname}");
    let matches: Vec<&String> = all_qnames.iter().filter(|q| q.ends_with(&suffix)).collect();

    match matches.as_slice() {
        [] => QnameGroundingOutcome::AmbiguousOrMissing {
            original_qname: qname.to_string(),
            reason: format!("qname {qname:?} not found in cfdb snapshot"),
        },
        [canonical] => QnameGroundingOutcome::UniqueSuffixMatch {
            original_qname: qname.to_string(),
            canonical_qname: canonical.to_string(),
        },
        candidates => QnameGroundingOutcome::AmbiguousOrMissing {
            original_qname: qname.to_string(),
            reason: format!(
                "qname {qname:?} is ambiguous: {} suffix matches",
                candidates.len()
            ),
        },
    }
}

/// Apply a `QnameGroundingOutcome` to an `Assertion`, rewriting its anchor.
///
/// `ExactMatch` — anchor unchanged (cfdb qname kept).
/// `UniqueSuffixMatch` — cfdb anchor qname rewritten to the canonical full qname.
/// `AmbiguousOrMissing` — anchor downgraded to `Behavior` using the assertion's prose.
fn apply_grounding_outcome(assertion: Assertion, outcome: &QnameGroundingOutcome) -> Assertion {
    match outcome {
        QnameGroundingOutcome::ExactMatch => assertion,
        QnameGroundingOutcome::UniqueSuffixMatch {
            canonical_qname, ..
        } => Assertion {
            anchor: AssertionAnchor::Cfdb {
                qname: canonical_qname.clone(),
            },
            ..assertion
        },
        QnameGroundingOutcome::AmbiguousOrMissing { .. } => Assertion {
            anchor: AssertionAnchor::Behavior {
                behavior: assertion.prose.clone(),
            },
            ..assertion
        },
    }
}

/// Extract cfdb snapshot and load all qnames into memory.
///
/// Returns an empty `Vec` on any failure — callers treat empty as
/// "snapshot unavailable" and downgrade all `Cfdb` assertions.
fn extract_and_load_qnames(workspace_root: &Path) -> Vec<String> {
    let tmp = match extract_cfdb_snapshot(workspace_root) {
        Ok(t) => t,
        Err(_) => return vec![],
    };
    let qnames = load_all_qnames_from_snapshot(tmp.path());
    drop(tmp);
    qnames
}

/// Shell out to `cfdb extract` for `workspace_root` into a fresh tempdir.
/// The caller holds the returned `TempDir` until the snapshot is queried —
/// dropping it removes the on-disk db.
fn extract_cfdb_snapshot(workspace_root: &Path) -> Result<tempfile::TempDir, String> {
    let tmp =
        tempfile::TempDir::new().map_err(|e| format!("create temp dir for cfdb extract: {e}"))?;

    let out = Command::new("cfdb")
        .args([
            "extract",
            "--workspace",
            &workspace_root.display().to_string(),
            "--db",
            &tmp.path().display().to_string(),
            "--keyspace",
            "agentry",
        ])
        .output()
        .map_err(|e| format!("cfdb extract spawn: {e}"))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "cfdb extract failed (exit {:?}): {}",
            out.status.code(),
            stderr.trim()
        ));
    }
    Ok(tmp)
}

/// Query the extracted snapshot for ALL item qnames.
///
/// Uses `cfdb list-items-matching` with a catch-all name pattern so the row
/// format is the well-typed `{qname, kind, ...}` schema. Returns an empty
/// `Vec` on any subprocess or parse failure.
fn load_all_qnames_from_snapshot(db_path: &Path) -> Vec<String> {
    let out = Command::new("cfdb")
        .args([
            "list-items-matching",
            "--db",
            &db_path.display().to_string(),
            "--keyspace",
            "agentry",
            "--name-pattern",
            ".*",
        ])
        .output();

    let Ok(out) = out else {
        return vec![];
    };

    if out.stdout.is_empty() {
        return vec![];
    }

    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return vec![];
    };

    let Some(rows) = value.get("rows").and_then(|r| r.as_array()) else {
        return vec![];
    };

    rows.iter()
        .filter_map(|row| {
            row.get("qname")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Private parsing helpers
// ---------------------------------------------------------------------------

/// Extract the contract JSON block from Claude's output text.
///
/// Prefers the `<contract>...</contract>` delimiter; falls back to the first
/// JSON object whose string representation contains `"assertions"`.
///
/// Panic-safe under mismatched tag ordering: the closing tag is searched only
/// within text that follows the opening tag's end position, so a `</contract>`
/// that appears before `<contract>` returns `None` rather than producing a
/// slice panic.
fn extract_contract_json(text: &str) -> Option<String> {
    const OPEN_TAG: &str = "<contract>";
    const CLOSE_TAG: &str = "</contract>";
    if let Some(open_start) = text.find(OPEN_TAG) {
        let after_open = open_start + OPEN_TAG.len();
        // Search for the close tag only in the text AFTER the opening tag —
        // never in the text before it. This prevents a panic when a closing
        // tag appears before the opening tag (the slice `text[after_open..
        // close_pos]` would underflow without this guard).
        if let Some(close_rel) = text[after_open..].find(CLOSE_TAG) {
            let inner = &text[after_open..after_open + close_rel];
            return Some(inner.trim().to_string());
        }
    }
    find_json_object_containing(text, "\"assertions\"")
}

/// Walk `text` to find the first JSON object that contains `key` as a
/// substring, using `serde_json` for correct parsing. String literals are
/// handled honestly — a brace inside a quoted value does not corrupt the
/// scan. Returns the JSON object as a serialized string, or `None` if no
/// matching parseable object is found.
fn find_json_object_containing(text: &str, key: &str) -> Option<String> {
    let key_pos = text.find(key)?;
    let before = &text[..key_pos];
    let open_pos = before.rfind('{')?;
    let rest = &text[open_pos..];
    let unquoted_key = key.trim_matches('"');
    // Use serde_json's streaming deserializer: it handles string literals
    // correctly and parses exactly one JSON value from `rest`.
    let mut iter = serde_json::Deserializer::from_str(rest).into_iter::<serde_json::Value>();
    let val = iter.next()?.ok()?;
    if val.as_object()?.contains_key(unquoted_key) {
        serde_json::to_string(&val).ok()
    } else {
        None
    }
}

/// Parse one `AssertionAnchor` from a JSON value.
///
/// The anchor discriminator is the `kind` field. Unrecognised kinds or
/// missing required fields return `None`, causing the enclosing assertion to
/// be skipped by `parse_contract_from_text`.
fn parse_anchor(val: &serde_json::Value) -> Option<AssertionAnchor> {
    let kind = val.get("kind")?.as_str()?;
    match kind {
        "cfdb" => {
            let qname = val.get("qname")?.as_str()?.to_string();
            Some(AssertionAnchor::Cfdb { qname })
        }
        "spec_concept" => parse_spec_concept_anchor(val),
        "behavior" => {
            let behavior = val.get("behavior")?.as_str()?.to_string();
            Some(AssertionAnchor::Behavior { behavior })
        }
        _ => None,
    }
}

/// Parse the `spec_concept` variant: requires both `path` and `section`
/// fields. Returns `None` when either is absent.
fn parse_spec_concept_anchor(val: &serde_json::Value) -> Option<AssertionAnchor> {
    let path = val.get("path")?.as_str()?;
    let section = val.get("section")?.as_str()?.to_string();
    Some(AssertionAnchor::SpecConcept {
        path: PathBuf::from(path),
        section,
    })
}
