//! Brief-sequencer helpers relocated out of daemon.rs (RFC daemon-marker-promotion Step 7).

/// Pure inner: resolve the daemon's work-root directory from explicit inputs.
///
/// Precedence: explicit env-var value, then `$HOME/.local/share/agentry/work`,
/// then `/tmp/agentry-work`. Pulled out as a pure function so integration tests can
/// exercise the precedence rules without mutating process env.
pub fn default_work_root_inner(
    env_var: Option<String>,
    home: Option<String>,
) -> std::path::PathBuf {
    if let Some(s) = env_var {
        if !s.is_empty() {
            return std::path::PathBuf::from(s);
        }
    }
    if let Some(h) = home {
        if !h.is_empty() {
            return std::path::PathBuf::from(h).join(".local/share/agentry/work");
        }
    }
    std::path::PathBuf::from("/tmp/agentry-work")
}

/// Public wrapper: return the work root from the typed [`Config`].
pub fn default_work_root(cfg: &orchestrator_infra::Config) -> std::path::PathBuf {
    cfg.workspace.work_root.clone()
}

/// Default rule for the daemon's intake cursor. A persisted cursor (`Some`)
/// resumes the intake loop after the last consumed brief, closing the
/// restart/boot-window gap (#712). An absent cursor (`None` — first-ever boot,
/// or a transient GET error the caller already mapped to `None`) falls back to
/// `"$"` (only-new). The fallback MUST be `"$"`, NEVER `"0-0"`: defaulting to
/// `"0-0"` would re-intake every historical brief on first boot and storm the
/// pipeline.
///
/// Pure (no I/O) so the default is unit-testable without a live Redis. `pub`
/// for the peer test; graph-specs gates only `pub struct/enum/trait/type`, so
/// a `pub fn` needs no spec entry (same rationale as [`default_work_root`]).
pub fn initial_intake_cursor(persisted: Option<String>) -> String {
    persisted.unwrap_or_else(|| "$".to_string())
}
