//! Brief-sequencer helpers relocated out of daemon.rs (RFC daemon-marker-promotion Step 7).

use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::Brief;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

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

/// Write `agentry:brief:<id>:body <json>` for the given brief.
///
/// The dashboard's `derive_active_briefs` scans `agentry:brief:*:state`
/// and MGETs the matching body keys (see
/// `crates/orchestrator-dashboard/src/routes/views.rs:40-74`), so its
/// render path depends on the body key being present.
/// `redis_io::submit_brief` writes it on the API path; this helper is
/// the daemon-side defensive backfill called from the stream-intake
/// loop so direct-XADD callers (operator tooling, captain scripts,
/// replay/recovery) don't leave the dashboard reading 'No briefs in
/// flight' while the daemon happily processes the brief.
///
/// Idempotent: SET overwrites whatever `submit_brief` wrote with the
/// identical body. The SET error is swallowed and logged at WARN —
/// the body key is render-side, not correctness-side, so a transient
/// Redis hiccup must not abort intake. A serialization failure does
/// propagate (it would indicate a Brief that can't round-trip JSON).
///
/// `pub` so the integration test in
/// `tests/daemon_intake_body_backfill.rs` can drive it directly with
/// a real Redis connection (matches the `compose_meta_verdict`
/// pattern in `tests/daemon_test.rs`).
pub async fn backfill_body_key(conn: &mut ConnectionManager, brief: &Brief) -> Result<()> {
    let body_json = serde_json::to_string(brief)?;
    let body_key = format!("agentry:brief:{}:body", brief.id.0);
    if let Err(e) = conn.set::<_, _, ()>(&body_key, &body_json).await {
        tracing::warn!(brief = %brief.id.0, error = %e, "failed to backfill body key");
    }
    Ok(())
}

/// Acquire a per-project concurrency permit for the given brief.
///
/// Derives the project slug (`brief.project` or `"_global"`), resolves
/// the project's `max_concurrent_briefs` cap via `fetch_project`
/// (falling back to `cfg.max_concurrent_briefs` on `NotFound` or any
/// other lookup error), gets-or-inserts the corresponding semaphore,
/// then awaits a permit. Returns `None` if the semaphore is closed so
/// the caller can `continue` past this brief; on `Some`, returns the
/// owned permit (moved into the spawned task to release on drop).
/// Also logs at INFO if the acquire took more than one second.
pub(crate) async fn acquire_project_permit(
    conn: &mut ConnectionManager,
    cfg: &orchestrator_infra::Config,
    brief: &Brief,
    project_semaphores: &mut HashMap<String, Arc<Semaphore>>,
) -> Option<OwnedSemaphorePermit> {
    let slug = brief.project.as_deref().unwrap_or("_global").to_string();
    let cap: u32 = if let Some(s) = brief.project.as_deref() {
        match redis_io::fetch_project(conn, s).await {
            Ok(p) => p.max_concurrent_briefs.unwrap_or(cfg.max_concurrent_briefs),
            Err(Error::NotFound { .. }) => cfg.max_concurrent_briefs,
            Err(e) => {
                tracing::warn!(brief = %brief.id, error = %e, "fetch_project failed; using global cap");
                cfg.max_concurrent_briefs
            }
        }
    } else {
        cfg.max_concurrent_briefs
    };
    let sem = Arc::clone(
        project_semaphores
            .entry(slug.clone())
            .or_insert_with(|| Arc::new(Semaphore::new(cap as usize))),
    );
    let started = std::time::Instant::now();
    let permit = match sem.acquire_owned().await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(brief = %brief.id, error = %e, "semaphore closed; skipping brief");
            return None;
        }
    };
    let waited = started.elapsed();
    if waited > std::time::Duration::from_secs(1) {
        tracing::info!(brief = %brief.id, project = %slug, cap = cap, waited_ms = waited.as_millis() as u64, "brief waited for project concurrency slot");
    }
    Some(permit)
}
