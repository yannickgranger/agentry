//! Container env assembly for [`super::PodmanSpawner::run_agent`] — sccache,
//! dreaming-cluster, TLS-bypass, passthru, per-role redis endpoint override,
//! brief context env vars, and the recon-pass flag.
//!
//! The loopback URL rewriters (`rewrite_loopback_redis_url`,
//! `rewrite_loopback_meili_url`) stay at the spawner module root — their
//! qnames are pinned by `arch-ban-execution-tokens-outside-executor.cypher`.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use super::{rewrite_loopback_meili_url, rewrite_loopback_redis_url};
use orchestrator_types::{AgentRole, Brief};
use tokio::process::Command;

/// sccache wiring (#590): when `role.sccache`, route all Rust compilations
/// through the `agentry-sccache-redis` container addressed by name. The
/// `sccache` binary is auto-added to the install list (not the role's
/// responsibility).
pub(super) fn apply_sccache_env(cmd: &mut Command, role: &AgentRole) {
    if role.sccache {
        cmd.arg("--env").arg("RUSTC_WRAPPER=sccache");
        let endpoint = container_redis_endpoint();
        cmd.arg("--env")
            .arg(format!("SCCACHE_REDIS_ENDPOINT={endpoint}"));
        cmd.arg("--env").arg("SCCACHE_REDIS_KEY_PREFIX=agentry");
    }
}

/// Route `cfg.dreaming.cluster_window_seconds` to runner containers.
/// Always-inject: runners that don't read the env ignore it; the
/// post-mortem-clusterer-agentry runner reads it at its env boundary.
pub(super) fn apply_dreaming_env(cmd: &mut Command, default_cluster_window_seconds: u64) {
    cmd.arg("--env").arg(format!(
        "AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS={default_cluster_window_seconds}"
    ));
}

/// When the configured forge serves a self-signed TLS cert
/// (`forge_tls_insecure`, from `cfg.forge.tls_insecure`), inject
/// `GIT_SSL_NO_VERIFY=1` + `CARGO_NET_GIT_FETCH_WITH_CLI=true` so git/cargo
/// inside the container bypass cert verification — else fetching git deps fails.
/// The spawner is a script: it applies the resolved bool and knows NO forge
/// identity (the "which forge is self-signed" fact is owned by `ForgeConfig`,
/// not a hostname match here — #506/#588 leaked the forge name; this is the fix).
/// Caller MUST invoke before [`apply_passthrough_env`] so a role-declared
/// override of these vars can still win — load-bearing ordering, do not reorder.
pub(super) fn apply_tls_bypass_env(cmd: &mut Command, forge_tls_insecure: bool, role: &AgentRole) {
    let bypass = tls_bypass_env_args(forge_tls_insecure);
    if !bypass.is_empty() {
        tracing::info!(
            role = %role.name,
            "injected GIT_SSL_NO_VERIFY+CARGO_NET_GIT_FETCH_WITH_CLI (forge.tls_insecure)"
        );
        for kv in &bypass {
            cmd.arg("--env").arg(kv);
        }
    }
}

/// Pass through declared env vars from orchestratord's own env. Missing
/// vars are logged and skipped — role doesn't get what it wanted. The
/// `AGENTRY_REDIS__URL` var is rewritten via [`rewrite_loopback_redis_url`]
/// and `AGENTRY_MEILI__URL` via [`rewrite_loopback_meili_url`] so
/// `127.0.0.1`-style URLs become container-routable on `agentry-net`.
/// Caller MUST invoke AFTER [`apply_tls_bypass_env`] so role overrides win
/// (per #506 Option B).
///
/// Collision guard: when `role.container_redis_url` is set, the
/// `AGENTRY_REDIS__URL` passthru entry is silently skipped. The override
/// (injected by `apply_redis_endpoint_override`) is the sole source of
/// `AGENTRY_REDIS__URL` for that role so the container receives exactly one
/// value. Callers MUST invoke `apply_redis_endpoint_override` after this
/// function to complete the wiring.
pub(super) fn apply_passthrough_env(
    cmd: &mut Command,
    env: &[provisioning_model::workload::EnvEntry],
    role: &AgentRole,
) {
    for entry in env {
        // Only `From` references are host-inherited passthru bindings: `render`
        // emits each declared `passthru_env` name as `EnvValue::From(name)`, so
        // the declared `Workload` is the source of *which* vars pass through
        // (not `role.passthru_env` re-read here). A `Value` literal would be a
        // declared constant, not a host passthru, so it is left to the declared
        // core, not this inherit path.
        let provisioning_model::workload::EnvValue::From(var_name) = &entry.value else {
            continue;
        };
        // Collision guard: per-role redis endpoint override takes precedence
        // over the passthru rewrite path. Skip the passthru entry so the
        // container does not receive two conflicting AGENTRY_REDIS__URL values.
        if var_name == "AGENTRY_REDIS__URL" && role.container_redis_url.is_some() {
            tracing::debug!(
                role = %role.name,
                "passthru AGENTRY_REDIS__URL skipped: container_redis_url override active"
            );
            continue;
        }
        match std::env::var(var_name) {
            Ok(val) => {
                if var_name == "AGENTRY_REDIS__URL" {
                    match rewrite_loopback_redis_url(&val) {
                        Some(rewritten) => {
                            cmd.arg("--env").arg(format!("{var_name}={rewritten}"));
                        }
                        None => {
                            tracing::warn!(
                                role = %role.name,
                                env = %var_name,
                                "passthru AGENTRY_REDIS__URL parse failed; skipped"
                            );
                        }
                    }
                } else if var_name == "AGENTRY_MEILI__URL" {
                    match rewrite_loopback_meili_url(&val) {
                        Some(rewritten) => {
                            cmd.arg("--env").arg(format!("{var_name}={rewritten}"));
                        }
                        None => {
                            tracing::warn!(
                                role = %role.name,
                                env = %var_name,
                                "passthru AGENTRY_MEILI__URL parse failed; skipped"
                            );
                        }
                    }
                } else {
                    cmd.arg("--env").arg(format!("{var_name}={val}"));
                }
            }
            Err(_) => {
                tracing::warn!(
                    role = %role.name,
                    env = %var_name,
                    "passthru env not set in orchestratord; skipped"
                );
            }
        }
    }
}

/// Pure helper: produce the `AGENTRY_REDIS__URL=<url>` env string for
/// `role.container_redis_url` when set, or `None` when the role uses the
/// default passthru-rewrite path to the state redis.
///
/// The URL is injected verbatim — it MUST already be container-routable
/// (e.g. `redis://agentry-test-redis:6379` on `agentry-net`). No loopback
/// rewrite is applied; the field is for roles that target a distinct redis
/// instance (e.g. the isolated test redis for `reviewer-mechanical-agentry`).
///
/// `pub` so the peer test in `tests/spawner_test.rs` can drive it directly
/// — the arch ban on inline `#[cfg(test)]` items in `src/` forbids
/// embedding the test there. The call-site in `apply_redis_endpoint_override`
/// is a one-liner over this helper's return value (same recipe as
/// [`recon_pass_env_arg`]).
#[must_use]
pub fn role_redis_env_arg(role: &AgentRole) -> Option<String> {
    role.container_redis_url
        .as_ref()
        .map(|url| format!("AGENTRY_REDIS__URL={url}"))
}

/// Inject `AGENTRY_REDIS__URL=<url>` from `role.container_redis_url` when set,
/// bypassing the loopback-rewrite-to-state path used by `apply_passthrough_env`.
///
/// Callers MUST invoke AFTER [`apply_passthrough_env`] (whose collision guard
/// skips the `AGENTRY_REDIS__URL` passthru entry when this override is active)
/// so the container receives exactly one `AGENTRY_REDIS__URL` value.
pub fn apply_redis_endpoint_override(cmd: &mut Command, role: &AgentRole) {
    if let Some(kv) = role_redis_env_arg(role) {
        tracing::info!(
            role = %role.name,
            url = %role.container_redis_url.as_deref().unwrap_or(""),
            "injecting per-role redis endpoint override as AGENTRY_REDIS__URL"
        );
        cmd.arg("--env").arg(kv);
    }
}

/// Universal brief context: every role spawn carries the brief id, kind
/// (snake_case), and base branch on its env via [`brief_env_args`]. The
/// coder's `/usr/local/bin/ship` reads these to drive the validator pipeline;
/// other roles may consume them for diagnostics.
pub(super) fn apply_brief_env(cmd: &mut Command, brief: &Brief) {
    for kv in brief_env_args(brief) {
        cmd.arg("--env").arg(kv);
    }
}

/// Whether the recon-pass env flag (`AGENTRY_RECON_PASS=1`) is injected for a
/// spawn. `recon_pass == true` is the recon pass of the coder two-pass
/// recon lifecycle (set by `LocalPodmanExecutor::dispatch`'s `plan_passes` for
/// pass 1); the in-container coder runner branches into recon mode when it
/// observes the env var. `false` (the write pass and every non-recon role) ⇒
/// `None`, so no new env reaches the container and the spawn is byte-identical
/// to the pre-recon path.
///
/// RETURN TYPE: `Option<&'static str>` — the only outcomes are inject-this-one-
/// fixed-pair (`Some("AGENTRY_RECON_PASS=1")`) and inject-nothing (`None`); no
/// richer type is load-bearing. The decision path (`/recon/decision.json`) is a
/// fixed const in the runner (slice 1502/1503), so it is not injected here.
///
/// **pub** so the peer test in `tests/spawner_test.rs` can pin the inject-only-
/// on-the-suppressed-pass contract — `tokio::process::Command` exposes no
/// arg-introspection API, so the testable seam is this pure helper and the
/// `apply_entrypoint` call-site is a one-liner over its return value (same
/// recipe as [`tls_bypass_env_args`]).
#[must_use]
pub fn recon_pass_env_arg(recon_pass: bool) -> Option<&'static str> {
    if recon_pass {
        Some("AGENTRY_RECON_PASS=1")
    } else {
        None
    }
}

/// Build the `KEY=VALUE` strings injected as universal brief context env
/// vars on every role spawn. Kept as a free function so the kebab-case
/// kind serialization round-trip with `TaskShape`'s serde tag is unit-testable
/// without spawning podman.
///
/// Order: `AGENTRY_BRIEF_ID`, `AGENTRY_BRIEF_KIND`, `AGENTRY_BASE_BRANCH`.
/// `kind` falls back to `feature` (the safe default — `TaskShape::Feature`,
/// which maps to the fullest validator pipeline) when the brief omits it.
/// `base_branch` is read from the JSON payload (`brief.payload.base_branch`)
/// and falls back to `develop`.
fn brief_env_args(brief: &Brief) -> Vec<String> {
    let kind_str = brief
        .kind
        .as_ref()
        .and_then(|k| serde_json::to_value(k).ok())
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "feature".to_string());
    let base = brief
        .payload
        .get("base_branch")
        .and_then(|v| v.as_str())
        .unwrap_or("develop");
    vec![
        format!("AGENTRY_BRIEF_ID={}", brief.id.0),
        format!("AGENTRY_BRIEF_KIND={kind_str}"),
        format!("AGENTRY_BASE_BRANCH={base}"),
    ]
}

/// The redis endpoint sccache routes compile artifacts to from inside a
/// podman container on the `agentry-net` bridge (issue #590).
///
/// sccache ALWAYS uses the dedicated agentry-net sccache backend, addressed
/// by container name — `agentry-sccache-redis` (allkeys-lru, 2gb). This is
/// decoupled from the state redis (`agentry-dev-redis`, noeviction, 4gb) so
/// sccache blobs can never OOM the state store.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it
/// directly — the arch ban on inline `#[cfg(test)]` items in `src/`
/// forbids the embedded-tests alternative.
#[must_use]
pub fn container_redis_endpoint() -> String {
    "redis://agentry-sccache-redis:6379".to_string()
}

/// The `KEY=VALUE` env strings the spawner injects (ahead of
/// `role.passthru_env`) when the configured forge serves a self-signed TLS
/// cert. Driven purely by the resolved `forge_tls_insecure` bool
/// (`cfg.forge.tls_insecure`) — the spawner is a script and holds NO forge
/// identity; whether a forge is self-signed is owned by `ForgeConfig`.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn tls_bypass_env_args(forge_tls_insecure: bool) -> Vec<String> {
    if forge_tls_insecure {
        vec![
            "GIT_SSL_NO_VERIFY=1".into(),
            "CARGO_NET_GIT_FETCH_WITH_CLI=true".into(),
        ]
    } else {
        Vec::new()
    }
}
