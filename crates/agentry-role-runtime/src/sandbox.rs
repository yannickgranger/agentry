//! Sandbox enforcement entry points — initializing the process-global
//! [`WorkPermit`](orchestrator_types::WorkPermit) from the bundle, reading it,
//! and asserting the runner's working directory matches the expected workspace
//! dir before any tool spawn.
//!
//! Cluster C of the `lib.rs` decomposition (per `.audits/agentry-role-runtime/03-rfc.md`
//! `## D1` module map row `src/sandbox.rs`).

use serde_json::Value;

use crate::bundle::parse_work_permit;

/// Process-global signed permit for the running role, set once by
/// [`init_permit`] from the startup bundle and read by the claude stream
/// loop ([`scope_violation`]) to enforce the `fs:write` scope inline.
/// `OnceLock` (not an `Atomic`) because the value is a struct; like
/// `DONE_EMITTED` / `REFUSAL_COUNT` it survives across the runner's task
/// structure.
static PERMIT: std::sync::OnceLock<orchestrator_types::WorkPermit> = std::sync::OnceLock::new();

/// Verify that `dir` is a reachable directory and set it as the process
/// current directory. Returns `Err` containing the OS error message when
/// `set_current_dir` fails (e.g., ENOENT after a host-side workspace cleanup
/// race). Called at coder startup so the runner aborts cleanly instead of
/// letting downstream spawned commands hit `sh: 0: getcwd() failed` (#958).
pub fn assert_workspace_cwd(dir: &str) -> Result<(), String> {
    std::env::set_current_dir(dir).map_err(|e| format!("{dir}: {e}"))
}

/// Store the bundle's permit into the process-global `PERMIT` cell so the
/// claude stream loop can enforce `fs:write` scope inline. A no-op when the
/// bundle carries no parseable permit, and a harmless no-op on a second
/// call (the `OnceLock::set` result is ignored).
pub fn init_permit(bundle: &Value) {
    if let Some(p) = parse_work_permit(bundle) {
        let _ = PERMIT.set(p);
    }
}

/// The process-global permit set by [`init_permit`], or `None` if unset.
pub fn permit() -> Option<&'static orchestrator_types::WorkPermit> {
    PERMIT.get()
}
