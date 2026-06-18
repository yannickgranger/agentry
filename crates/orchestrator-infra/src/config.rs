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
use orchestrator_types::SubstrateClass;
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
    pub mission: MissionConfig,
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
    #[serde(default)]
    pub meili: MeiliConfig,
    /// The workload backend this daemon dispatches onto — DECLARED desired
    /// state, never code-defaulted to a runtime. `None` until config declares
    /// it; `orchestratord::build_executor` selects the executor from this value
    /// and fails loudly when it is absent (no hardcoded podman default). Today
    /// only `podman` is wired; a future Nomad / k3s / … backend is a new match
    /// arm fed by this declared value behind the `Executor` port, not a
    /// code-structure change.
    #[serde(default)]
    pub substrate_class: Option<SubstrateClass>,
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

fn default_mission_routine_cron() -> String {
    "0 6 * * *".into()
}

/// Daemon-side configuration for the `CaptainTick` scheduler — the WAKE leg
/// of the mission loop. Sibling of `DreamingConfig` on `Config`; NOT a field
/// on it: forward operational dispatch must not ride the offline/retrospective
/// dreaming context (`specs/concepts/mission.md #### The loop`, WAKE).
///
/// Disabled by default — activation is an explicit operator act.
/// The daemon schedules and seeds; it never holds mission state: engagements
/// are scheduling data only.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissionConfig {
    /// Whether the CaptainTick scheduler is active. Default `false`.
    #[serde(default)]
    pub enabled: bool,
    /// Cron expression controlling when the scheduler fires.
    /// Default `"0 6 * * *"` (daily at 06:00 UTC).
    #[serde(default = "default_mission_routine_cron")]
    pub routine_cron: String,
    /// Declared (captain_instance, target_repo) pairs the scheduler ticks.
    /// One `Trigger::CaptainTick` envelope per engagement per cron occurrence.
    #[serde(default)]
    pub engagements: Vec<MissionEngagement>,
}

impl Default for MissionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            routine_cron: default_mission_routine_cron(),
            engagements: Vec::new(),
        }
    }
}

/// One declared `(captain_instance, target_repo)` pair the scheduler ticks.
/// Each cron occurrence emits one `Trigger::CaptainTick` envelope per
/// engagement, carrying both fields — the contract the
/// `meta_captain_dispatcher` CaptainTick arm consumes.
///
/// Public so peer tests can construct fixture engagements.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissionEngagement {
    /// Logical captain instance identifier (e.g. `"captain-agentry"`).
    pub captain_instance: String,
    /// Target repository slug (e.g. `"yg/agentry"`).
    pub target_repo: String,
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

fn default_meili_url() -> String {
    "http://127.0.0.1:7700".into()
}

/// Meilisearch connection config for the memory substrate
/// (`captain memory init` and future full-text-search operations).
/// Loaded via `AGENTRY_MEILI__URL` env or the `[meili]` TOML section.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeiliConfig {
    /// Meilisearch base URL. Default: `http://127.0.0.1:7700`.
    #[serde(default = "default_meili_url")]
    pub url: String,
}

impl Default for MeiliConfig {
    fn default() -> Self {
        Self {
            url: default_meili_url(),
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
            mission: MissionConfig::default(),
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
            meili: MeiliConfig::default(),
            // No code default: the substrate backend is DECLARED in config, not
            // assumed. `build_executor` fails loudly when this is `None`.
            substrate_class: None,
        }
    }
}

impl Config {
    /// Load config: defaults → disk-fallback (`~/.config/agentry/redis.password`)
    /// → TOML (`~/.config/agentry/agentry.toml`) → `AGENTRY_`-prefixed env.
    ///
    /// After extract, `AGENTRY_REDIS__URL` and `AGENTRY_SIGNING__KEY_PATH`
    /// are synced back to the process env so spawned subprocesses
    /// (`orchestrator submit`) and runner containers (via `spawner.rs`'s
    /// `role.passthru_env` loop) inherit the resolved values.
    ///
    /// Missing disk files are NOT fatal: `redis.password` absence is silent
    /// (env/TOML may supply the URL; otherwise the password-less default
    /// `redis://127.0.0.1:6380` is returned and the real failure surfaces
    /// at Redis connection time with an actionable error). `signing.key`
    /// absence emits a stderr advisory because many captain subcommands
    /// (`new-spec`, `ground`, `freshness`) don't need signing — only
    /// `dispatch` does, and that path returns the real signing error.
    pub fn load() -> Result<Self> {
        let home = std::env::var("HOME").unwrap_or_default();
        let cfg_dir = PathBuf::from(&home).join(".config").join("agentry");
        let toml_path = cfg_dir.join("agentry.toml");
        let pw_path = cfg_dir.join("redis.password");

        // Disk fallback for the redis password: if AGENTRY_REDIS__URL is
        // unset, derive it from the canonical operator-install path
        // before figment runs. `url::Url::set_password` percent-encodes
        // the password so reserved characters (`@`, `:`, `/`, `?`, `#`)
        // are URL-safe. Missing file = silent (TOML may still provide).
        if std::env::var("AGENTRY_REDIS__URL").is_err() {
            if let Ok(raw) = std::fs::read_to_string(&pw_path) {
                // Disk-password fallback is best-effort: silently skip if the
                // URL parse fails rather than panicking — the real failure
                // surfaces at Redis connection time with an actionable error.
                if let Ok(mut u) = url::Url::parse("redis://127.0.0.1:6380") {
                    if u.set_password(Some(raw.trim())).is_ok() {
                        std::env::set_var("AGENTRY_REDIS__URL", u.as_str());
                    }
                }
            }
        }

        let mut fig = Figment::from(Serialized::defaults(Config::default()));
        if toml_path.exists() {
            fig = fig.merge(Toml::file(&toml_path));
        }
        fig = fig.merge(Env::prefixed("AGENTRY_").split("__"));
        let cfg: Config = fig
            .extract()
            .map_err(|e| Error::Config(format!("figment extract: {e}")))?;

        // Sync cfg back to env for subprocess inheritance:
        //   - `orchestrator submit` spawned by `captain dispatch` calls
        //     `Config::load` itself but the env overlay also wins, so an
        //     explicit set_var here makes the inheritance contract
        //     visible from the parent process.
        //   - `spawner.rs::spawn_for_brief` iterates `role.passthru_env`
        //     and reads each var via `std::env::var`; AGENTRY_REDIS__URL
        //     must be present in orchestratord's env for runner
        //     containers to receive a connected redis.
        std::env::set_var("AGENTRY_REDIS__URL", &cfg.redis.url);
        std::env::set_var(
            "AGENTRY_SIGNING__KEY_PATH",
            cfg.signing.key_path.as_os_str(),
        );

        // Operator-ergonomics advisory: signing.key absence is non-fatal
        // because many subcommands don't sign. The real failure (if any)
        // surfaces at signing time with a precise error.
        if !cfg.signing.key_path.exists() {
            eprintln!(
                "// config: signing key not found at {} (create with `orchestrator key-gen`)",
                cfg.signing.key_path.display()
            );
        }

        Ok(cfg)
    }
}
