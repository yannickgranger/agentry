//! Bundle cluster — parsing of the AgentStartup brief bundle.
//!
//! Every role-runner receives a JSON object on stdin at startup (the
//! "startup bundle"). This module owns:
//!
//! - Raw stdin read and top-level deserialization ([`read_bundle`],
//!   [`read_bundle_value`])
//! - Pointer-style field access helpers ([`pointer_str`], [`pointer_str_or`])
//! - Per-section parsers: [`parse_allowed_tools`], [`parse_work_permit`],
//!   [`parse_success_criteria`], [`parse_verifies_brief_id`],
//!   [`split_criterion`]
//! - Utility helper: [`string_array_field`]
//! - Parsed-context type [`BriefContext`] and its builder [`parse_brief_context`]
//! - Prior-iteration finding type [`PriorFinding`]
//!
//! Cite: `.audits/agentry-role-runtime/03-rfc.md ## D1 cluster B`

use std::io::{self, Read};
use std::path::Path;

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Read the startup JSON bundle from stdin and deserialize into `T`.
pub fn read_bundle<T: DeserializeOwned>() -> anyhow::Result<T> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| anyhow::anyhow!("read stdin: {e}"))?;
    serde_json::from_str(&buf).map_err(|e| anyhow::anyhow!("parse bundle: {e}"))
}

/// Read the startup JSON bundle from stdin as an opaque [`serde_json::Value`].
///
/// Use this when the binary doesn't have a strict typed shape for the bundle
/// — e.g. opaque `brief.payload` access via JSON pointer paths. Prefer
/// [`read_bundle`] when a typed deserialization is possible.
pub fn read_bundle_value() -> anyhow::Result<Value> {
    read_bundle::<Value>()
}

/// Read `v.pointer(ptr).as_str()` or `""` when missing/non-string.
pub fn pointer_str<'a>(v: &'a Value, ptr: &str) -> &'a str {
    v.pointer(ptr).and_then(Value::as_str).unwrap_or("")
}

/// Like [`pointer_str`] but returns `default` when the field is missing or empty.
pub fn pointer_str_or(v: &Value, ptr: &str, default: &str) -> String {
    let s = pointer_str(v, ptr);
    if s.is_empty() {
        default.to_string()
    } else {
        s.to_string()
    }
}

/// Read the bundle's `/permit/allowed_tools` array as a `Vec<String>` of
/// `claude --allowedTools` patterns. Empty when missing, null, or not an
/// array. Non-string entries are silently dropped.
///
/// Single source of truth for both `coder_claude_runner` and
/// `reviewer_claude_runner` — keeps the field name + JSON-pointer path
/// from drifting per-binary.
pub fn parse_allowed_tools(bundle: &Value) -> Vec<String> {
    bundle
        .pointer("/permit/allowed_tools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Deserialize the bundle's `/permit` pointer into a `WorkPermit`.
/// Returns `None` when the pointer is absent or the value does not
/// deserialize into the permit shape. REUSES `WorkPermit`'s derived
/// `Deserialize` rather than re-describing the field set here.
pub fn parse_work_permit(bundle: &Value) -> Option<orchestrator_types::WorkPermit> {
    let permit = bundle.pointer("/permit")?;
    serde_json::from_value(permit.clone()).ok()
}

/// Read an array-of-strings field on `v`. Missing / non-array / non-string
/// entries are silently dropped.
pub fn string_array_field(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Prior-iteration blocker finding extracted from the bundle's
/// `team_context.messages[].payload.findings[]`. Carries just enough to
/// rebuild the rework banner and stamp self-review findings.
///
/// `ordinal` is the 0-based index of this finding in the collected set —
/// the stable correspondence key between a `PriorFinding` and its matching
/// [`orchestrator_types::ReworkEntry`] in the rework papertrail artifact.
/// R2's verifier-tier honesty check uses `finding_ordinal` on `ReworkEntry`
/// to match back here without a second typed parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorFinding {
    pub message: String,
    pub prohibitions: Vec<String>,
    pub requirements: Vec<String>,
    /// 0-based position in the collected blocker-findings list. Set by
    /// `collect_blocker_findings`; the `ReworkEntry` correspondence key.
    pub ordinal: usize,
}

/// Parsed brief-bundle context as consumed by the coder runner.
#[derive(Debug)]
pub struct BriefContext {
    pub brief_id: String,
    pub base_branch: String,
    pub issue_title: String,
    pub issue_body: String,
    pub acceptance: String,
    pub branch: String,
    pub topology_name: String,
    pub rework_banner: String,
    pub blocker_findings: Vec<PriorFinding>,
    pub allowed_tools: Vec<String>,
}

/// Build a [`BriefContext`] from a startup bundle JSON value.
pub fn parse_brief_context(bundle: &Value) -> BriefContext {
    let brief_id = pointer_str(bundle, "/brief/id").to_string();
    let base_branch = pointer_str_or(bundle, "/brief/payload/base_branch", "develop");
    let issue_title = pointer_str(bundle, "/brief/payload/issue_title").to_string();
    let issue_body = pointer_str(bundle, "/brief/payload/issue_body").to_string();
    let acceptance = pointer_str_or(bundle, "/brief/payload/acceptance", "true");
    let topology_name = pointer_str(bundle, "/brief/topology/name").to_string();
    let blocker_findings = crate::precommit_gate::collect_blocker_findings(bundle);
    let rework_round = bundle
        .pointer("/team_context/messages")
        .and_then(|v| v.as_array())
        .and_then(|msgs| {
            msgs.iter().rev().find_map(|m| {
                m.pointer("/payload/rework_round")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32)
            })
        });
    let rework_banner = if blocker_findings.is_empty() {
        String::new()
    } else {
        crate::prompt::build_rework_banner(&blocker_findings, rework_round)
    };
    let branch = orchestrator_types::brief::auto_branch(&brief_id);
    let allowed_tools = parse_allowed_tools(bundle);
    BriefContext {
        brief_id,
        base_branch,
        issue_title,
        issue_body,
        acceptance,
        branch,
        topology_name,
        rework_banner,
        blocker_findings,
        allowed_tools,
    }
}

/// Read the brief payload's `success_criteria` field. Returns `None`
/// when the field is missing, null, non-string, or the empty string —
/// matching the bash `jq -r '.brief.payload.success_criteria // ""'`
/// + `[ -z "$criterion" ]` check.
pub fn parse_success_criteria(bundle: &Value) -> Option<String> {
    let s = bundle
        .pointer("/brief/payload/success_criteria")
        .and_then(Value::as_str)?;
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// Read the brief payload's `verifies_brief_id` field as a plain string.
/// Returns the empty string when missing / null / non-string — matching
/// the bash `jq -r '.brief.payload.verifies_brief_id // ""'` fallback.
pub fn parse_verifies_brief_id(bundle: &Value) -> String {
    bundle
        .pointer("/brief/payload/verifies_brief_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Split a `success_criteria` string on the FIRST occurrence of `" : "`
/// (space-colon-space). Returns `(cmd, expected)` with the expected
/// portion trimmed. Returns `None` when the separator is absent.
///
/// Mirrors bash:
/// ```bash
/// case "$criterion" in
///     *' : '*) ;;
///     *) ... ;;
/// esac
/// cmd="${criterion%% : *}"
/// expected_raw="${criterion#* : }"
/// expected=$(printf '%s' "$expected_raw" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')
/// ```
pub fn split_criterion(criterion: &str) -> Option<(String, String)> {
    let sep = " : ";
    let idx = criterion.find(sep)?;
    let cmd = criterion[..idx].to_string();
    let expected_raw = &criterion[idx + sep.len()..];
    let expected = expected_raw
        .trim_matches(|c: char| c.is_ascii_whitespace())
        .to_string();
    Some((cmd, expected))
}

/// Read the prior round's `ReworkDecision` artifact from `scratch_dir`,
/// ARCHIVE it under [`orchestrator_types::REWORK_DECISION_PRIOR_FILENAME`],
/// and DELETE the original [`orchestrator_types::REWORK_DECISION_FILENAME`].
///
/// Returns `Ok(Some(content))` when the file existed, `Ok(None)` when absent
/// (first rework round), and `Err` if the file was read but could not be
/// archived or deleted.
///
/// The deletion of `REWORK_DECISION_FILENAME` is the **staleness mechanism**:
/// the write-pass gate reads only that path; if the recon LLM did not write a
/// fresh one this round, the gate blocks. Deletion failure MUST propagate — a
/// silent ignore would allow a stale artifact to unlock the gate.
///
/// The archive at `REWORK_DECISION_PRIOR_FILENAME` is the **divergence-identity
/// surface**: the write-pass (coder runner) compares the current round's
/// `ReworkDecision` against the prior's to detect an unchanged declared
/// approach. Because the gate reads only `REWORK_DECISION_FILENAME`, the
/// archive is invisible to the gate and cannot accidentally unlock it.
///
/// Called at the start of `run_recon_pass` only on rework attempts
/// (`blocker_findings` is non-empty). The returned content is passed into
/// `build_recon_prompt` so the LLM can diff the prior round's approach
/// in-context.
pub fn read_and_rotate_prior_rework_decision(
    scratch_dir: &Path,
) -> Result<Option<String>, std::io::Error> {
    let path = scratch_dir.join(orchestrator_types::REWORK_DECISION_FILENAME);
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Archive under a distinct identity before deletion so the divergence-identity
    // backstop in the write pass can compare rounds without touching the gate path.
    let archive = scratch_dir.join(orchestrator_types::REWORK_DECISION_PRIOR_FILENAME);
    std::fs::write(&archive, &content)?;
    std::fs::remove_file(&path)?;
    Ok(Some(content))
}
