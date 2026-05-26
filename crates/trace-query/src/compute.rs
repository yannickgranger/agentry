//! Pure metric-compute helpers. Reused by `aggregate`'s reduction pass
//! over a brief's trace events. No I/O, no Redis.

use serde_json::Value;

/// True iff the event is a Bash tool_call whose `command` arg invokes
/// the rust toolchain in a way that triggers a compile cycle (check,
/// build, test, clippy).
pub fn is_compile_cycle(event: &Value) -> bool {
    if event.get("type").and_then(|v| v.as_str()) != Some("tool_call") {
        return false;
    }
    let call = event.get("call");
    let tool = call.and_then(|c| c.get("tool")).and_then(|v| v.as_str());
    if tool != Some("Bash") {
        return false;
    }
    let cmd = call
        .and_then(|c| c.get("args"))
        .and_then(|a| a.get("command"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    cmd.contains("cargo check")
        || cmd.contains("cargo build")
        || cmd.contains("cargo test")
        || cmd.contains("cargo clippy")
}

/// Tool name from a tool_call event (e.g. "Bash", "Read"); `None`
/// for non-tool_call events.
pub fn tool_name(event: &Value) -> Option<&str> {
    if event.get("type").and_then(|v| v.as_str()) != Some("tool_call") {
        return None;
    }
    event
        .get("call")
        .and_then(|c| c.get("tool"))
        .and_then(|v| v.as_str())
}

/// True iff the event is a tool_refused event (or carries an
/// explicit `payload.refused` flag from older roles).
pub fn is_refusal(event: &Value) -> bool {
    if event.get("type").and_then(|v| v.as_str()) == Some("tool_refused") {
        return true;
    }
    event
        .get("payload")
        .and_then(|p| p.get("refused"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Count compile-cycle events in a slice of trace events.
pub fn count_compile_cycles(events: &[Value]) -> u32 {
    u32::try_from(events.iter().filter(|e| is_compile_cycle(e)).count()).unwrap_or(u32::MAX)
}

/// Count Read tool calls that occurred before the first
/// Edit/Write/NotebookEdit call.
pub fn count_reads_before_first_edit(events: &[Value]) -> u32 {
    let mut reads: u32 = 0;
    for event in events {
        match tool_name(event) {
            Some("Edit" | "Write" | "NotebookEdit") => return reads,
            Some("Read") => reads = reads.saturating_add(1),
            _ => {}
        }
    }
    reads
}

/// Count tool_refused events.
pub fn count_refusals(events: &[Value]) -> u32 {
    u32::try_from(events.iter().filter(|e| is_refusal(e)).count()).unwrap_or(u32::MAX)
}
