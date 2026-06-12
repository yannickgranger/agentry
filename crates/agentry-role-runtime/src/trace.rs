//! Trace-event emission to the brief's Redis trace stream.
//!
//! Cluster D from `.audits/agentry-role-runtime/03-rfc.md § D1`. Owns:
//! - Typed event constructors: `emit_event`, `emit_finding`, `emit_message`,
//!   `emit_tool_refused`, `emit_done`.
//! - `DoneGuard`: drop-time emit-once safety wrapper that synthesises a
//!   `done failed` event on unexpected exits (panics, `?`-bubbled errors).
//! - Mechanical-finding helpers: `mech_finding`, `mech_finding_warn`.
//! - RaQuery-status events: `ra_query_present`, `ra_query_skipped_event`.
//! - Exit-code to `EventVerdict` mapping: `verdict_for_exit_code`.
//! - Orphan-pub finding emitter: `orphan_pub_finding`.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use chrono::Utc;
use serde_json::{json, Value};

use orchestrator_types::{DoneReason, EventVerdict, FindingOrigin, ReviewFinding, Severity};

/// Set by `emit_done`. Read by `DoneGuard::drop`. Static so it works across
/// any task structure inside the role binary.
static DONE_EMITTED: AtomicBool = AtomicBool::new(false);

/// Incremented at each `emit_tool_refused` call; read once by `emit_done`
/// and embedded as `refusal_count` on the terminal event so the spawner can
/// surface the per-run total on the team-level `Verdict`.
static REFUSAL_COUNT: AtomicU32 = AtomicU32::new(0);

/// Emit one freeform event with a typed payload.
pub fn emit_event(payload: Value) {
    emit_line(json!({
        "at": Utc::now().to_rfc3339(),
        "type": "event",
        "payload": payload,
    }));
}

/// Emit one finding wrapped in the standard event envelope.
pub fn emit_finding(finding: &ReviewFinding) {
    let body = serde_json::to_value(finding).unwrap_or(Value::Null);
    emit_line(json!({
        "at": Utc::now().to_rfc3339(),
        "type": "finding",
        "finding": body,
    }));
}

/// Emit one message routed to a downstream role.
pub fn emit_message(to: &str, payload: Value) {
    emit_line(json!({
        "at": Utc::now().to_rfc3339(),
        "type": "message",
        "to": to,
        "payload": payload,
    }));
}

/// Emit one `tool_refused` event — top-level `type:"tool_refused"` so the
/// line round-trips into [`orchestrator_types::EventKind::ToolRefused`]
/// (NOT the freeform `EventKind::Event`). Mirrors `emit_finding` /
/// `emit_message` in calling [`emit_line`] directly rather than wrapping
/// the variant in an `event` envelope.
pub fn emit_tool_refused(tool: &str, command: Option<&str>) {
    REFUSAL_COUNT.fetch_add(1, Ordering::SeqCst);
    emit_line(json!({
        "at": Utc::now().to_rfc3339(),
        "type": "tool_refused",
        "tool": tool,
        "command": command,
    }));
}

/// Emit a non-terminal `infra_blocker` trace line — an agent's structured
/// signal that it hit a real infrastructure blocker. Surfaced to the dashboard
/// on the brief trace stream. Wire-matches `EventKind::InfraBlocker`.
pub fn emit_infra_blocker(detail: &str) {
    emit_line(json!({
        "at": Utc::now().to_rfc3339(),
        "type": "infra_blocker",
        "detail": detail,
    }));
}

/// Emit the terminal `done` event with verdict and optional structured reason.
/// Sets the static flag so a `DoneGuard` drop becomes a no-op.
pub fn emit_done(verdict: EventVerdict, reason: Option<DoneReason>) {
    DONE_EMITTED.store(true, Ordering::SeqCst);
    let refusal_count = REFUSAL_COUNT.load(Ordering::SeqCst);
    let mut obj = json!({
        "at": Utc::now().to_rfc3339(),
        "type": "done",
        "verdict": verdict_to_str(verdict),
        "refusal_count": refusal_count,
    });
    if let Some(r) = reason {
        if let Ok(v) = serde_json::to_value(&r) {
            obj["reason"] = v;
        }
    }
    emit_line(obj);
}

/// Drop-guard: synthesises `done failed` if no terminal event was emitted by
/// the time the role binary unwinds. Closes the silent-exit failure class
/// that the bash EXIT-trap from PR #166 was trying to catch.
///
/// Construct one at the top of `main`. On normal exit, `emit_done` flips the
/// flag and `drop` no-ops. On panic / unwound `?` / abrupt return, the flag
/// stays unset and `drop` emits a `done failed` carrying
/// `reason: { cause: "unexpected_exit", exit_code: None }`.
///
/// `exit_code` is `None` here because Rust's drop runs before the kernel
/// returns the process status, so the eventual exit code isn't yet
/// observable. Roles that do know their failure code at the call site can
/// invoke `emit_done(EventVerdict::Failed, Some(DoneReason { ... }))`
/// explicitly before letting the guard drop — the explicit emit wins.
pub struct DoneGuard;

impl DoneGuard {
    pub fn new() -> Self {
        Self
    }
}

impl Default for DoneGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DoneGuard {
    fn drop(&mut self) {
        if !DONE_EMITTED.load(Ordering::SeqCst) {
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "unexpected_exit".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
        }
    }
}

// ---------- internal ----------

fn emit_line(value: Value) {
    let line = serde_json::to_string(&value).unwrap_or_default();
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    let _ = writeln!(handle, "{line}");
    let _ = handle.flush();
}

fn verdict_to_str(v: EventVerdict) -> &'static str {
    // Mirror the existing snake_case wire format from EventVerdict's
    // serde derive. Keeping this as a small const map (rather than going
    // through `serde_json::to_string` and stripping quotes) keeps the hot
    // path allocation-free.
    match v {
        EventVerdict::Shipped => "shipped",
        EventVerdict::Failed => "failed",
        EventVerdict::Escalated => "escalated",
        EventVerdict::ReworkNeeded => "rework_needed",
        EventVerdict::Rejected => "rejected",
    }
}

/// Build a mechanical-origin Blocker [`ReviewFinding`].
///
/// Promoted from `coder_claude_runner.rs` — the only binary with this
/// helper today, so the lib signature mirrors that one verbatim:
/// `(tool, category, message)` → Blocker mechanical finding with `rule`
/// unset.
pub fn mech_finding(tool: &str, category: &str, message: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: tool.into(),
            rule: None,
        },
        category: category.into(),
        message: message.into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// True iff `ra-query --version` succeeds. Used to gate the reviewer's
/// pre-pass when operators haven't run `just ra-query-binary`.
///
/// Delegates to `ra_query::RaQueryClient::is_available()`.
pub fn ra_query_present() -> bool {
    coder_precommit::ra_query::RaQueryClient::is_available()
}

/// Build a Warn-severity mechanical-origin [`ReviewFinding`] (mirrors
/// [`mech_finding`] but at Warn severity). Used by the coder's
/// dead-pub-check phase to surface JSONL findings without blocking.
pub fn mech_finding_warn(tool: &str, category: &str, message: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: tool.into(),
            rule: None,
        },
        category: category.into(),
        message: message.into(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Map the criterion's exit code to a verdict: `0` ships, anything else
/// fails. Mirrors the bash `if bash -c "$criterion"; then ... else ...`
/// branching.
pub fn verdict_for_exit_code(code: i32) -> EventVerdict {
    if code == 0 {
        EventVerdict::Shipped
    } else {
        EventVerdict::Failed
    }
}

/// Build a single Warn finding for an orphan pub item (the
/// `ra_query_callers_pubsurface_stage` output unit). `file:line:fqn` is
/// the canonical message format shared with the unwraps stage.
pub fn orphan_pub_finding(file: &str, line: u32, fqn: &str, kind: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: Some(line),
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: super::RA_QUERY_TOOL.into(),
            rule: Some(super::ORPHAN_PUB_CATEGORY.into()),
        },
        category: super::ORPHAN_PUB_CATEGORY.into(),
        message: format!("{file}:{line}:{fqn} (new pub {kind} with zero callers)"),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Build the `*_skipped` event payload that both ra-query stages emit
/// when they short-circuit (missing binary, git failure, parse error).
/// Stage label is verbatim in `msg` so dashboards can filter on it.
pub fn ra_query_skipped_event(stage: &str, reason: &str) -> Value {
    json!({
        "msg": format!("ra-query {stage} skipped"),
        "reason": reason,
    })
}
