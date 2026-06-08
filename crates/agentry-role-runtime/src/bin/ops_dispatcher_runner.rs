//! ops-dispatcher-runner — claims the single-session autoloader lock on
//! FleetIdle (#692 Slice A).
//!
//! Reads `idle_seconds_observed` from the brief payload, re-checks fleet
//! idle state (idle gate), and attempts
//! `SET agentry:autoloader:in_flight NX EX <ttl>`. Exits Shipped on any
//! clean no-op outcome (in-flight brief observed, concurrent session holds
//! lock) as well as on a successful claim. Backlog selection and dispatch
//! are Slice B (#948).
//!
//! Environment variables:
//! - `AGENTRY_REDIS__URL` — Redis URL (passed via `passthru_env` in the
//!   role seed). Required; `Config::load` fails fast when absent.

use agentry_role_runtime::bundle::read_bundle_value;
use agentry_role_runtime::ops_dispatcher::{
    check_any_in_flight, try_claim_autoloader_lock, AUTOLOADER_LOCK_KEY,
};
use agentry_role_runtime::trace::{emit_done, emit_event, DoneGuard};
use orchestrator_infra::{redis_io, Config};
use orchestrator_types::EventVerdict;
use serde_json::json;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    let idle_seconds_observed: u64 = bundle
        .pointer("/brief/payload/idle_seconds_observed")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let cfg = match Config::load() {
        Ok(c) => c,
        Err(err) => {
            emit_event(json!({
                "error": "Config::load failed",
                "detail": err.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let mut conn = match redis_io::connect(&cfg.redis).await {
        Ok(c) => c,
        Err(err) => {
            emit_event(json!({
                "error": "redis_io::connect failed",
                "detail": err.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    // Idle gate: re-verify no in-flight brief transitioned to Walking since
    // the FleetIdle trigger was emitted. In-flight operational work takes
    // priority over a proactive backlog drain.
    match check_any_in_flight(&mut conn).await {
        Ok(true) => {
            emit_event(json!({
                "msg": "ops_dispatcher: in-flight brief observed; yielding to operational work",
                "idle_seconds_observed": idle_seconds_observed,
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
        Ok(false) => {}
        Err(err) => {
            emit_event(json!({
                "error": "ops_dispatcher: idle gate check failed",
                "detail": err,
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    }

    // SETNX lock: claim the single-session autoloader lock.
    match try_claim_autoloader_lock(&mut conn, idle_seconds_observed).await {
        Ok(true) => {
            let ttl_secs = (idle_seconds_observed.saturating_mul(2)).max(120);
            emit_event(json!({
                "msg": "ops_dispatcher: autoloader lock claimed",
                "key": AUTOLOADER_LOCK_KEY,
                "ttl_secs": ttl_secs,
                "idle_seconds_observed": idle_seconds_observed,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Ok(false) => {
            emit_event(json!({
                "msg": "ops_dispatcher: concurrent session holds lock; exiting without dispatch",
                "key": AUTOLOADER_LOCK_KEY,
                "idle_seconds_observed": idle_seconds_observed,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(err) => {
            emit_event(json!({
                "error": "ops_dispatcher: lock claim failed",
                "detail": err,
            }));
            emit_done(EventVerdict::Failed, None);
        }
    }
}
