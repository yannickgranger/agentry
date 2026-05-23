//! Typed configuration via figment.
//!
//! Load order (later wins):
//! 1. Code defaults (`Config::default()`).
//! 2. `~/.config/agentry/agentry.toml` (optional, 0600 recommended).
//! 3. Env vars prefixed `AGENTRY_`, nested by `__`
//!    (e.g. `AGENTRY_REDIS__URL`, `AGENTRY_DASHBOARD__PORT`,
//!    `AGENTRY_SIGNING__KEY_PATH`).
//!
//! **NOT managed here:** per-role LLM API keys (`XAI_API_KEY`, `GEMINI_API_KEY`).
//! Those are per-role `passthru_env` — the central config has no business
//! knowing about them.

use crate::{Error, Result};
use figment::providers::{Env, Format, Serialized, Toml};
use figment::Figment;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn default_max_concurrent_briefs() -> u32 {
    4
}

fn default_redis_connection_timeout_ms() -> u64 {
    5_000
}

fn default_redis_response_timeout_ms() -> u64 {
    10_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub redis: RedisConfig,
    pub dashboard: DashboardConfig,
    pub signing: SigningConfig,
    #[serde(default)]
    pub webhook: WebhookConfig,
    #[serde(default)]
    pub forge: ForgeConfig,
    #[serde(default)]
    pub sccache: SccacheConfig,
    #[serde(default)]
    pub materialization: MaterializationConfig,
    #[serde(default)]
    pub dreaming: DreamingConfig,
    #[serde(default)]
    pub watchdog: WatchdogConfig,
    #[serde(default)]
    pub seed: SeedConfig,
    #[serde(default)]
    pub state: StateConfig,
    #[serde(default)]
    pub workspace: WorkspaceConfig,
    #[serde(default = "default_max_concurrent_briefs")]
    pub max_concurrent_briefs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedisConfig {
    /// Full Redis URL (may embed password).
    pub url: String,
    /// TCP connect-phase timeout. Default 5s — `redis-rs`'s built-in 1s
    /// default is too aggressive for production. Mirrors the canonical
    /// timeout vocabulary from `qbot-core/crates/adapters/redis/src/connection.rs`.
    #[serde(default = "default_redis_connection_timeout_ms")]
    pub connection_timeout_ms: u64,
    /// Per-operation response timeout. Default 10s. `redis-rs`'s 500ms
    /// default causes silent `Ok(None)` returns from blocking XREADs
    /// (root cause of #580: brief orphaning when the projector's
    /// `XREAD BLOCK 0` was cut short by the default response budget).
    #[serde(default = "default_redis_response_timeout_ms")]
    pub response_timeout_ms: u64,
}

impl RedisConfig {
    /// Construct a `RedisConfig` from a URL using the canonical default
    /// timeouts. Convenience for test code and ad-hoc callers — production
    /// loads the full struct via figment.
    #[must_use]
    pub fn for_url(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            connection_timeout_ms: default_redis_connection_timeout_ms(),
            response_timeout_ms: default_redis_response_timeout_ms(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardConfig {
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SigningConfig {
    /// Path to the ed25519 signing key (hex-encoded 32 bytes).
    pub key_path: PathBuf,
}

/// Dashboard webhook trigger config. If `secret` is `None`, `POST /submit`
/// returns 401 — webhook submission is disabled.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebhookConfig {
    /// Shared secret required in the `X-Agentry-Token` header.
    #[serde(default)]
    pub secret: Option<String>,
}

/// Forge defaults applied when a brief's payload does not override them.
/// `default_host` is the `host:port` (no scheme) used to construct the
/// token-bearing clone URL. Unset means every brief must carry its own
/// `forge_host` in the payload.
///
/// `allowed_owners` lists bare forge owner names (e.g. `"yg"`); seed.rs
/// expands each to a `forge:write:<owner>/*` permit on roles that push
/// branches or open PRs. Empty list rejects all writes — required for
/// brief dispatch on the agentry-self-host topology.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ForgeConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_host: Option<String>,
    #[serde(default)]
    pub allowed_owners: Vec<String>,
    /// Disable TLS certificate validation on the forge HTTP client. Defaults
    /// to false (production-safe). Set true only for lab-internal forges with
    /// self-signed certs; mirrors the substrate's existing `curl -k` pattern
    /// used by shipper-agentry / ci-watcher-agentry.
    #[serde(default)]
    pub tls_insecure: bool,
}

/// The config-driven root under which per-`target_repo` materialization
/// (the cfdb keyspace + the specs view) is cached, keyed by `(slug,
/// commit_sha)` underneath. `None` falls back to a path relative to the
/// work root.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MaterializationConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_root: Option<PathBuf>,
}

impl MaterializationConfig {
    /// Resolve the cache root: `cache_root` when set, otherwise `work_root`
    /// joined with the `materialization` segment.
    #[must_use]
    pub fn resolve_cache_root(&self, work_root: &Path) -> PathBuf {
        match &self.cache_root {
            Some(root) => root.clone(),
            None => work_root.join("materialization"),
        }
    }
}

/// Shared sccache backend used by roles that compile Rust. Since issue #590
/// sccache reuses the agentry redis via `host.containers.internal`; no
/// explicit endpoint config is needed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SccacheConfig {}

fn default_dreaming_routine_cron() -> String {
    "0 2 * * *".into()
}

fn default_dreaming_idle_seconds() -> u64 {
    600
}

fn default_dreaming_cluster_window_seconds() -> u64 {
    604_800
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DreamingConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_dreaming_routine_cron")]
    pub routine_cron: String,
    #[serde(default = "default_dreaming_idle_seconds")]
    pub idle_seconds: u64,
    #[serde(default = "default_dreaming_cluster_window_seconds")]
    pub cluster_window_seconds: u64,
}

impl Default for DreamingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            routine_cron: "0 2 * * *".into(),
            idle_seconds: 600,
            cluster_window_seconds: 604_800,
        }
    }
}

fn default_watchdog_tick_seconds() -> u64 {
    60
}

fn default_watchdog_judge_api_url() -> String {
    "https://api.mistral.ai/v1/chat/completions".into()
}

fn default_watchdog_judge_model() -> String {
    "mistral-small-2506".into()
}

fn default_watchdog_stuck_threshold() -> u32 {
    3
}

fn default_watchdog_distinct_payload_threshold() -> usize {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchdogConfig {
    #[serde(default = "default_watchdog_tick_seconds")]
    pub tick_seconds: u64,
    #[serde(default = "default_watchdog_judge_api_url")]
    pub judge_api_url: String,
    #[serde(default = "default_watchdog_judge_model")]
    pub judge_model: String,
    #[serde(default = "default_watchdog_stuck_threshold")]
    pub stuck_threshold: u32,
    #[serde(default = "default_watchdog_distinct_payload_threshold")]
    pub distinct_payload_threshold: usize,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            tick_seconds: 60,
            judge_api_url: "https://api.mistral.ai/v1/chat/completions".into(),
            judge_model: "mistral-small-2506".into(),
            stuck_threshold: 3,
            distinct_payload_threshold: 2,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeedConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roles_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topologies_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packs_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateConfig {
    pub path: PathBuf,
}

impl Default for StateConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::from("/tmp/agentry-state.db"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    pub work_root: PathBuf,
    pub workspace_root: PathBuf,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            work_root: PathBuf::from("/tmp/agentry-work"),
            workspace_root: PathBuf::from("/tmp/agentry-workspace"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        Self {
            redis: RedisConfig {
                // Default targets the LOCAL podman dev Redis on 6380.
                // NEVER hard-code a prod Redis here.
                url: "redis://127.0.0.1:6380".into(),
                connection_timeout_ms: default_redis_connection_timeout_ms(),
                response_timeout_ms: default_redis_response_timeout_ms(),
            },
            dashboard: DashboardConfig { port: 7800 },
            signing: SigningConfig {
                key_path: PathBuf::from(format!("{home}/.config/agentry/signing.key")),
            },
            webhook: WebhookConfig::default(),
            forge: ForgeConfig::default(),
            sccache: SccacheConfig::default(),
            materialization: MaterializationConfig::default(),
            dreaming: DreamingConfig::default(),
            watchdog: WatchdogConfig::default(),
            seed: SeedConfig::default(),
            state: StateConfig {
                path: PathBuf::from(format!("{home}/.config/agentry/state.db")),
            },
            workspace: WorkspaceConfig {
                work_root: PathBuf::from(format!("{home}/.local/share/agentry/work")),
                workspace_root: PathBuf::from(format!("{home}/.local/share/agentry/work")),
            },
            max_concurrent_briefs: 4,
        }
    }
}

impl Config {
    /// Load config: defaults → `~/.config/agentry/agentry.toml` → env overlay.
    pub fn load() -> Result<Self> {
        let home = std::env::var("HOME").unwrap_or_default();
        let toml_path = PathBuf::from(format!("{home}/.config/agentry/agentry.toml"));

        let mut fig = Figment::from(Serialized::defaults(Config::default()));
        if toml_path.exists() {
            fig = fig.merge(Toml::file(&toml_path));
        }
        fig = fig.merge(Env::prefixed("AGENTRY_").split("__"));

        fig.extract()
            .map_err(|e| Error::Config(format!("figment extract: {e}")))
    }
}
