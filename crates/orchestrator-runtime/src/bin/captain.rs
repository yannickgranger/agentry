//! captain — captain-side authoring CLI.
//!
//! `captain new-brief` emits a typed Brief JSON template to stdout, with
//! `kind` + `contract` placed at the correct top-level fields. Authoring a
//! brief from this template (instead of from memory) prevents the silent
//! "field nested under payload" failure mode and the stale-binary "field
//! dropped on re-serialize" failure mode: the template is produced by a
//! binary that imports `orchestrator_types::Brief` and round-trips through
//! serde_json, so the field names and locations always match the schema the
//! daemon parses.

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use orchestrator_infra::lesson_store_redis::RedisLessonStore;
use orchestrator_infra::Config;
use orchestrator_runtime::captain_ground::{
    render_grounding_with_prior_lessons, CfdbItem, SpecMatch,
};
use orchestrator_runtime::cli_decide;
use orchestrator_runtime::daemon::default_work_root;
use orchestrator_runtime::intake_validation::resolve_commit_sha;
use orchestrator_runtime::materialization::{materialize, MaterializeOutcome};
use orchestrator_runtime::topology_resolution::{resolve_dispatch_topology, ResolvedTopology};
use orchestrator_types::{
    now, Assertion, AssertionAnchor, AssertionId, Brief, BriefId, Budget, BudgetSize,
    BuildProvenance, CommitSha, Contract, EscalationMode, PendingRedeploy, PendingTopologyApply,
    ProjectSlug, RedeployTarget, TaskShape, VersionedRef,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Parser, Debug)]
#[command(name = "captain", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Emit a typed Brief JSON template to stdout.
    NewBrief {
        /// Task shape (kebab-case wire form, e.g. `trivial-doc`, `bug-fix`).
        #[arg(long)]
        kind: String,
        /// Forge shorthand for the target repo, e.g. `yg/agentry`.
        #[arg(long)]
        target_repo: String,
        /// Topology reference, formatted `name:version` (e.g.
        /// `agentry-bugfix-v0:1`). Optional: when omitted, the brief inherits
        /// `--project`'s `default_topology` resolved to its highest registered
        /// version (Phase 3 — "WIRE default_topology"). Exactly one of
        /// `--topology` or a `--project` with a registered default is required.
        #[arg(long)]
        topology: Option<String>,
        /// Project slug this brief belongs to. Recorded on the brief (activating
        /// the per-project intake permit and topology-apply hold) and used to
        /// resolve `default_topology` when `--topology` is omitted.
        #[arg(long)]
        project: Option<String>,
        /// PR title used in the emitted payload.
        #[arg(long)]
        pr_title: String,
        /// Issue title used in the emitted payload.
        #[arg(long)]
        issue_title: String,
        /// Emit a Contract with three Behavior anchors instead of the default
        /// single Cfdb-TODO anchor. Greenfield projects with no existing
        /// qname surface get a discoverable, doctrine-aligned default.
        #[arg(long, default_value_t = false)]
        bootstrap: bool,
        /// Optional brief id. Defaults to `BriefId::fresh()`.
        #[arg(long)]
        id: Option<String>,
        /// Optional issue body. Default: a one-line placeholder.
        #[arg(long)]
        issue_body: Option<String>,
        /// Optional PR body. Default: a one-line placeholder.
        #[arg(long)]
        pr_body: Option<String>,
        /// Acceptance command. Required when --target-repo is not yg/agentry;
        /// the agentry self-host default is only applied when --target-repo
        /// points at agentry's own repo.
        #[arg(long)]
        acceptance: Option<String>,
        /// Optional base branch. Default: `develop`.
        #[arg(long)]
        base_branch: Option<String>,
        /// Optional submitter id. Default: `captain-cli`.
        #[arg(long)]
        submitted_by: Option<String>,
    },
    /// Emit a grounding sheet for a directive by combining cfdb and specs.
    Ground {
        /// Target repo workspace root. Mutually exclusive with
        /// `--target-repo`; exactly one must be set.
        #[arg(
            long,
            conflicts_with = "target_repo",
            required_unless_present = "target_repo"
        )]
        workspace: Option<PathBuf>,
        /// Forge shorthand (e.g. `yg/glean`) for a remote target repo.
        /// Captain resolves the branch tip to a commit SHA and populates the
        /// unified SHA-keyed `materialize()` cache (one `(slug, commit_sha)`
        /// identity shared with the daemon's intake materializer).
        /// Mutually exclusive with `--workspace`.
        #[arg(
            long,
            conflicts_with = "workspace",
            required_unless_present = "workspace"
        )]
        target_repo: Option<String>,
        /// Branch name or commit sha for `--target-repo`. Defaults to
        /// `develop` when `--target-repo` is set; ignored otherwise.
        #[arg(long)]
        rev: Option<String>,
        /// Free-form directive describing the intended brief.
        #[arg(long)]
        directive: String,
        /// openCypher regex applied to cfdb item names.
        #[arg(long)]
        name_pattern: String,
        /// Optional comma-separated cfdb item kinds (passed through to cfdb).
        #[arg(long)]
        kinds: Option<String>,
        /// Optional specs directory; defaults to `<workspace>/specs/concepts`
        /// in `--workspace` mode, and is skipped in `--target-repo` mode
        /// unless explicitly provided.
        #[arg(long)]
        specs_dir: Option<PathBuf>,
        /// Optional pre-extracted cfdb db dir. When omitted, captain runs
        /// `cfdb extract` into a tempdir (or per-`(target_repo, rev)` cache
        /// in `--target-repo` mode). When given, captain assumes the
        /// keyspace name is `ground` inside that db directory.
        #[arg(long)]
        keyspace_db: Option<PathBuf>,
    },
    /// Validate a brief file against the Brief schema and shell out to
    /// `orchestrator submit`. The dispatch summary is emitted on stderr to
    /// keep stdout clean for downstream pipe consumers.
    ///
    /// Required configuration is resolved by `Config::load` (defaults →
    /// disk fallback at `~/.config/agentry/redis.password` → TOML at
    /// `~/.config/agentry/agentry.toml` → `AGENTRY_`-prefixed env). The
    /// `orchestrator` binary is found via `$PATH` and falls back to
    /// `/var/mnt/workspaces/agentry/target/release/orchestrator`.
    Dispatch {
        /// Path to the brief JSON file to validate and dispatch.
        brief_file: PathBuf,
        /// T-shirt wall-clock preset shorthand (`S`, `M`, or `L`). Sets
        /// `budget.size` on the parsed brief when the brief file omits it.
        /// A flag value that conflicts with a `budget.size` already in the
        /// file is an error. Intake resolves the preset to `max_wall_seconds`;
        /// the CLI only forwards, never resolves. See briefing.md ## BudgetSize.
        #[arg(long)]
        size: Option<String>,
        /// Validate only — do not invoke `orchestrator submit`.
        #[arg(long)]
        dry_run: bool,
    },
    /// Emit a graph-specs-compliant `specs/concepts/<concept>.md` skeleton
    /// to stdout, with a stderr REMINDER about graph-specs equivalence.
    NewSpec {
        /// CamelCase concept name (e.g. `ScanReport`). Must match a Rust
        /// type, function, or trait of the same name in `target_repo`.
        #[arg(long)]
        concept: String,
        /// Forge shorthand for the target repo, e.g. `yg/glean`.
        #[arg(long)]
        target_repo: String,
    },
    /// Probe file:line refs cited in a forge issue body against
    /// target_repo@base_branch. Reports each ref as OK / MISSING /
    /// LINE_OUT_OF_RANGE. Exit 0 when all OK; exit 1 when any non-OK.
    Freshness {
        /// Forge shorthand for the target repo whose develop branch to probe, e.g. `yg/agentry`.
        #[arg(long)]
        target_repo: String,
        /// Issue number on the forge.
        #[arg(long)]
        issue: u64,
        /// Branch to probe against. Defaults to `develop`.
        #[arg(long)]
        base_branch: Option<String>,
        /// Forge host. Defaults to `cfg.forge.default_host` (set via `AGENTRY_FORGE__DEFAULT_HOST` env or `agentry.toml [forge] default_host`). See `forge_host_from_cfg()`.
        #[arg(long)]
        forge_host: Option<String>,
    },
    /// Rebuild release binaries listed by a brief's `redeploy_required`.
    Redeploy {
        /// Comma-separated list of targets to rebuild. Accepted values:
        /// `daemon`, `orchestrator-cli`, `captain-cli`, `role-runner` (matching
        /// `orchestrator_types::brief::RedeployTarget`), and `runners`
        /// (build + install ALL role-runner binaries into ~/.local/bin and
        /// verify their SHAs). Use `all` to rebuild every target including
        /// runners.
        #[arg(long, default_value = "all")]
        target: String,
        /// Skip the actual cargo build; just print what would be run.
        /// Useful for dry-run inspection in CI logs and demos.
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Resolve a brief parked in `AwaitingCaptainDecision` (coder flagged a
    /// deliberate disagreement via `BriefEvent::CoderDisagreed`).
    Decide {
        #[command(subcommand)]
        action: DecideAction,
    },
    /// Initialize and manage the Meilisearch memory substrate.
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    /// Compose the drift-audit trigger signals and print a prioritized list of
    /// bounded contexts that should enter the audit-pass queue. Never dispatches:
    /// the captain reads the list and dispatches audit-pass briefs manually.
    AuditQueue {
        /// Include a named context unconditionally (on-demand signal). May be
        /// repeated to name multiple contexts.
        #[arg(long, action = clap::ArgAction::Append)]
        context: Vec<String>,
        /// Path to the docs/audit ledger directory. Defaults to `docs/audit`
        /// relative to the current working directory. Parameterized so tests
        /// can point at a fixture directory.
        #[arg(long)]
        audit_dir: Option<PathBuf>,
    },
    /// Mint or clear the fleet-level pending-redeploy marker in state redis.
    /// The captain REQUESTS; the daemon schedules (slice b). See
    /// `briefing.md ## PendingRedeploy`.
    PendingRedeploy {
        #[command(subcommand)]
        action: PendingRedeployAction,
    },
    /// Raise or release a per-project topology-apply quiescence hold in state
    /// redis. `request` parks the project's intake so the Captain can apply a
    /// new topology against a quiescent project; `release` clears the hold and
    /// drains the parked briefs back into intake. See
    /// `orchestration.md ## PendingTopologyApply`.
    Quiesce {
        #[command(subcommand)]
        action: QuiesceAction,
    },
}

#[derive(Subcommand, Debug)]
enum DecideAction {
    /// Accept a parked disagreement — the brief proceeds through the post-coder phase chain.
    Accept {
        /// Brief id whose AwaitingCaptainDecision state to clear.
        brief_id: String,
    },
    /// Reject a parked disagreement — TERMINAL: the brief transitions to Failed{CaptainRejectedDisagreement}, converged work is orphaned.
    Reject {
        /// Brief id whose AwaitingCaptainDecision state to clear.
        brief_id: String,
        /// Captain's prose explanation of the rejection (audit trail).
        #[arg(long)]
        reason: String,
    },
    /// Rework a parked disagreement — re-run the coder with corrective directives
    /// instead of accepting (ship) or rejecting (fail). The brief lives on.
    Rework {
        /// Brief id whose AwaitingCaptainDecision state to clear.
        brief_id: String,
        /// Captain's corrective guidance for the coder's re-run (folded into the
        /// coder's rework banner, audit trail).
        #[arg(long)]
        directive: String,
    },
    /// List all briefs currently parked in AwaitingCaptainDecision state.
    List,
}

/// Discriminated union for `captain memory` subcommands. Extending the
/// memory CLI adds a variant here; it never adds to Cmd directly.
#[derive(Subcommand, Debug)]
pub enum MemoryAction {
    /// Initialize Meilisearch indexes for a target repository.
    Init {
        /// Forge shorthand for the target repo, e.g. `yg/agentry`.
        #[arg(long)]
        target_repo: String,
        /// Meilisearch base URL. Defaults to AGENTRY_MEILI__URL env
        /// or `http://127.0.0.1:7700`.
        #[arg(long)]
        meili_url: Option<String>,
    },
    /// Full-text search against the intents and lessons indexes for a target repository.
    Query {
        /// Forge shorthand for the target repo, e.g. `yg/agentry`.
        #[arg(long)]
        target_repo: String,
        /// The search payload string.
        #[arg(long)]
        intent: String,
        /// Meilisearch base URL. Defaults to AGENTRY_MEILI__URL env
        /// or `http://127.0.0.1:7700`.
        #[arg(long)]
        meili_url: Option<String>,
        /// Maximum number of intent hits to return (default 10).
        #[arg(long)]
        limit_intents: Option<u32>,
        /// Maximum number of lesson hits to return (default 10).
        #[arg(long)]
        limit_lessons: Option<u32>,
    },
}

/// Discriminated union for `captain pending-redeploy` subcommands.
#[derive(Subcommand, Debug)]
enum PendingRedeployAction {
    /// Record a pending-redeploy marker in state redis. Overwrites any
    /// existing marker (last-writer-wins at the captain-operator level).
    Request {
        /// Requesting session identifier (opaque; mirrors Brief.submitted_by).
        #[arg(long)]
        session: String,
        /// The merged base SHA the redeploy must build from.
        #[arg(long)]
        sha: String,
        /// Comma-separated redeploy targets. Accepted values: `daemon`,
        /// `orchestrator-cli`, `captain-cli`. Defaults to all three.
        #[arg(long, default_value = "daemon,orchestrator-cli,captain-cli")]
        targets: String,
    },
    /// Clear the pending-redeploy marker from state redis. Idempotent when
    /// no marker is present.
    Cancel,
}

/// Discriminated union for `captain quiesce` subcommands.
#[derive(Subcommand, Debug)]
enum QuiesceAction {
    /// Raise a per-project topology-apply hold: record a `PendingTopologyApply`
    /// marker so the sequencer parks this project's intake. Overwrites any
    /// existing marker for the project (last-writer-wins at the operator level).
    Request {
        /// Project slug whose intake to hold.
        #[arg(long)]
        project: String,
        /// Requesting session identifier (opaque; mirrors Brief.submitted_by).
        #[arg(long)]
        session: String,
    },
    /// Release a per-project topology-apply hold: clear the marker, then drain
    /// the project's parked briefs back into intake (FIFO). Idempotent when no
    /// hold or parked briefs are present.
    Release {
        /// Project slug whose hold to release.
        #[arg(long)]
        project: String,
    },
}

fn parse_kind(s: &str) -> Result<TaskShape> {
    serde_json::from_value::<TaskShape>(Value::String(s.to_string()))
        .with_context(|| format!("unknown --kind value: {s}"))
}

/// Parse a `--size` flag value (`S`, `M`, or `L`) into a [`BudgetSize`].
fn parse_budget_size(s: &str) -> Result<BudgetSize> {
    serde_json::from_value::<BudgetSize>(Value::String(s.to_string()))
        .with_context(|| format!("unknown --size value: {s:?} (accepted: S, M, L)"))
}

/// Apply the optional `--size` overlay to a brief. Sets `brief.budget.size`
/// when the brief file omits it; errors when the flag conflicts with a
/// `budget.size` or `budget.max_wall_seconds` already in the file.
///
/// Returns `true` when the brief was modified (caller must submit via a
/// temp file so the modified form reaches the daemon); `false` when no-op.
fn apply_size_overlay(brief: &mut Brief, size: Option<BudgetSize>) -> Result<bool> {
    let Some(s) = size else {
        return Ok(false);
    };
    if brief.budget.max_wall_seconds.is_some() {
        return Err(anyhow!(
            "--size {:?} conflicts with budget.max_wall_seconds already in the brief file — remove one",
            s,
        ));
    }
    match brief.budget.size {
        Some(existing) if existing != s => Err(anyhow!(
            "--size {:?} conflicts with budget.size {:?} already in the brief file — remove one",
            s,
            existing,
        )),
        Some(_) => {
            // Same value — idempotent, no modification needed.
            Ok(false)
        }
        None => {
            brief.budget.size = Some(s);
            Ok(true)
        }
    }
}

fn parse_topology(s: &str) -> Result<VersionedRef> {
    let (name, version) = s
        .rsplit_once(':')
        .ok_or_else(|| anyhow!("--topology must be of the form name:version (got `{s}`)"))?;
    if name.is_empty() {
        return Err(anyhow!("--topology name component is empty in `{s}`"));
    }
    let version: u32 = version
        .parse()
        .with_context(|| format!("--topology version must be a u32 (got `{version}`)"))?;
    Ok(VersionedRef::new(name, version))
}

const DEFAULT_PLACEHOLDER_BODY: &str =
    "TODO: replace with verb-structured CREATE / UPDATE / REPLACE / DELETE / MOVE lines.";
const DEFAULT_ACCEPTANCE: &str =
    "cargo run -p quality-fast --bin quality-mech --release --quiet && bash scripts/arch-check.sh";
const DEFAULT_BASE_BRANCH: &str = "develop";
const AGENTRY_SELF_HOST_TARGET_REPO: &str = "yg/agentry";
const DEFAULT_SUBMITTED_BY: &str = "captain-cli";
const TODO_QNAME: &str = "TODO::replace_with_real_qname";

struct NewBriefArgs {
    kind: String,
    target_repo: String,
    topology: Option<String>,
    project: Option<String>,
    pr_title: String,
    issue_title: String,
    bootstrap: bool,
    id: Option<String>,
    issue_body: Option<String>,
    pr_body: Option<String>,
    acceptance: Option<String>,
    base_branch: Option<String>,
    submitted_by: Option<String>,
}

fn stub_contract(brief_id: &BriefId) -> Contract {
    Contract {
        brief_id: brief_id.clone(),
        assertions: vec![Assertion {
            id: AssertionId("A1".into()),
            prose: "TODO: fill in assertion prose; the anchor below points at a TODO marker that you MUST replace with a real cfdb qname or spec section before dispatching.".into(),
            anchor: AssertionAnchor::Cfdb {
                qname: TODO_QNAME.into(),
            },
        }],
        precursor_artifacts: Vec::new(),
    }
}

fn bootstrap_contract(brief_id: &BriefId) -> Contract {
    Contract {
        brief_id: brief_id.clone(),
        assertions: vec![
            Assertion {
                id: AssertionId("A1".into()),
                prose: "TODO: replace with the test that this brief makes pass.".into(),
                anchor: AssertionAnchor::Behavior {
                    behavior: "TODO: prose describing the behavior a test must exercise, e.g. 'a unit test asserts <fn> returns <X> for <input>'. The behavior-anchor-verifier judges the diff for this behavior — do NOT name a test path or fn.".into(),
                },
            },
            Assertion {
                id: AssertionId("A2".into()),
                prose: "TODO: replace with the user-facing output invariant this brief delivers.".into(),
                anchor: AssertionAnchor::Behavior {
                    behavior: "TODO: prose describing the user-facing behavior a test must cover, e.g. 'a test asserts the command output contains <substring>'.".into(),
                },
            },
            Assertion {
                id: AssertionId("A3".into()),
                prose: "TODO: replace with the structural invariant this brief preserves.".into(),
                anchor: AssertionAnchor::Behavior {
                    behavior: "TODO: prose describing the structural invariant a test must guard, e.g. 'a test asserts no destructive filesystem op in the handler path'.".into(),
                },
            },
        ],
        precursor_artifacts: Vec::new(),
    }
}

fn build_brief(args: NewBriefArgs, topology: VersionedRef) -> Result<Brief> {
    let kind = parse_kind(&args.kind)?;
    let id = args.id.map_or_else(BriefId::fresh, BriefId);

    if args.target_repo != AGENTRY_SELF_HOST_TARGET_REPO && args.acceptance.is_none() {
        let tr = &args.target_repo;
        return Err(anyhow!(
            "--acceptance is required when target_repo ({tr}) is not {AGENTRY_SELF_HOST_TARGET_REPO}. The default acceptance command `{DEFAULT_ACCEPTANCE}` references agentry-specific binaries (quality-fast, scripts/arch-check.sh) that do not exist in other target repos. Either pass --acceptance with a command appropriate for the target, or dispatch through a topology whose role defaults already encode the target-specific acceptance."
        ));
    }

    let payload = json!({
        "issue_number": Value::Null,
        "issue_title": args.issue_title,
        "issue_body": args.issue_body.unwrap_or_else(|| DEFAULT_PLACEHOLDER_BODY.to_string()),
        "acceptance": args.acceptance.unwrap_or_else(|| DEFAULT_ACCEPTANCE.to_string()),
        "target_repo": args.target_repo,
        "base_branch": args.base_branch.unwrap_or_else(|| DEFAULT_BASE_BRANCH.to_string()),
        "pr_title": args.pr_title,
        "pr_body": args.pr_body.unwrap_or_else(|| DEFAULT_PLACEHOLDER_BODY.to_string()),
    });

    let contract = if kind.requires_contract() {
        Some(if args.bootstrap {
            bootstrap_contract(&id)
        } else {
            stub_contract(&id)
        })
    } else {
        None
    };

    Ok(Brief {
        id,
        project: args.project,
        topology,
        payload,
        kind: Some(kind),
        contract,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: vec![],
        submitted_by: args
            .submitted_by
            .unwrap_or_else(|| DEFAULT_SUBMITTED_BY.to_string()),
        submitted_at: now(),
    })
}

#[derive(Debug, Deserialize)]
struct CfdbListResponse {
    rows: Vec<CfdbItem>,
}

const DEFAULT_TARGET_REV: &str = "develop";

fn forge_host_from_cfg(cfg: &Config) -> Result<String> {
    cfg.forge.default_host.clone().ok_or_else(|| anyhow::anyhow!("forge.default_host unset — captain CLI requires the forge host via cfg.forge.default_host (AGENTRY_FORGE__DEFAULT_HOST env, agentry.toml [forge] default_host, or the per-command --forge-host flag)"))
}

/// A no-op [`orchestrator_types::LessonStore`] holding no lessons. `captain
/// ground` renders through this when the redis-backed store cannot be resolved
/// or reached, so grounding still emits an (empty) `## Prior lessons` section
/// instead of hard-failing on an unreachable lessons store.
struct EmptyLessonStore;

#[async_trait::async_trait]
impl orchestrator_types::LessonStore for EmptyLessonStore {
    async fn persist(
        &mut self,
        _lesson: &orchestrator_types::Lesson,
    ) -> std::result::Result<(), String> {
        Ok(())
    }

    async fn relevant_for(
        &self,
        _payload: &str,
    ) -> std::result::Result<Vec<orchestrator_types::Lesson>, String> {
        Ok(Vec::new())
    }
}

/// Resolve a redis-backed `RedisLessonStore` for the captain ground read
/// using [`orchestrator_infra::redis_io::connect`]. Returns `None`
/// (logging a warn) when redis cannot be resolved or reached, so `captain
/// ground` degrades to an empty `## Prior lessons` section rather than
/// hard-failing the command on an unreachable lessons store.
async fn resolve_lesson_store(cfg: &Config) -> Option<RedisLessonStore> {
    match orchestrator_infra::redis_io::connect(&cfg.redis).await {
        Ok(conn) => Some(RedisLessonStore::new(conn)),
        Err(e) => {
            tracing::warn!(error = %e, "captain ground: redis connect failed; rendering without prior lessons");
            None
        }
    }
}

/// Format a `Command` exit status's code into a stringified form used by the
/// cfdb subprocess error helpers below (matches the prior inline pattern).
fn format_exit_code(status: &std::process::ExitStatus) -> String {
    status
        .code()
        .map_or_else(|| "?".to_string(), |c| c.to_string())
}

/// Run `cfdb extract` against `ws` into a fresh tempdir. The caller must hold
/// onto the returned `TempDir` until cfdb has been queried — dropping it
/// removes the on-disk db.
fn run_cfdb_extract_to_tempdir(ws: &Path) -> Result<tempfile::TempDir> {
    let tmp = tempfile::TempDir::new().context("failed to allocate tempdir for cfdb extract")?;
    let tmp_str = tmp.path().display().to_string();
    let workspace_str = ws.display().to_string();
    let extract_out = Command::new("cfdb")
        .args([
            "extract",
            "--workspace",
            &workspace_str,
            "--db",
            &tmp_str,
            "--keyspace",
            "ground",
        ])
        .output()
        .context("failed to spawn cfdb extract")?;
    if !extract_out.status.success() {
        let code = format_exit_code(&extract_out.status);
        let stderr = String::from_utf8_lossy(&extract_out.stderr);
        return Err(anyhow!("cfdb extract failed (status {code}): {stderr}"));
    }
    Ok(tmp)
}

/// Resolve the `(db_path, keyspace)` pair when grounding from a local
/// workspace. The optional `tempdir_guard` is populated with the cfdb extract
/// tempdir when one is created; callers hold this until after `cfdb
/// list-items-matching` to keep the db alive.
fn resolve_db_from_workspace(
    ws: &Path,
    keyspace_db: Option<PathBuf>,
    tempdir_guard: &mut Option<tempfile::TempDir>,
) -> Result<(PathBuf, String)> {
    if let Some(p) = keyspace_db {
        return Ok((p, "ground".to_string()));
    }
    let tmp = run_cfdb_extract_to_tempdir(ws)?;
    let path = tmp.path().to_path_buf();
    *tempdir_guard = Some(tmp);
    Ok((path, "ground".to_string()))
}

/// Resolve the `(db_path, keyspace)` pair when grounding from a remote
/// target repo: pin the commit SHA, run / hit the cache via `materialize()`,
/// and use the materialized cfdb dir + slug as the keyspace.
fn resolve_db_from_target_repo(
    cfg: &Config,
    repo: &str,
    rev: Option<String>,
    keyspace_db: Option<PathBuf>,
) -> Result<(PathBuf, String)> {
    if let Some(p) = keyspace_db {
        return Ok((p, "ground".to_string()));
    }
    let rev_value = rev.unwrap_or_else(|| DEFAULT_TARGET_REV.to_string());
    let forge_host = forge_host_from_cfg(cfg)?;
    let clone_url = format!("https://{forge_host}/{repo}.git");
    let commit_sha: CommitSha = resolve_commit_sha(&clone_url, &rev_value)
        .map_err(|e| anyhow!("resolve_commit_sha for {repo}@{rev_value}: {e}"))?;
    let work_root = default_work_root(cfg);
    let cache_root = cfg.materialization.resolve_cache_root(&work_root);
    let materialization = match materialize(repo, &rev_value, &clone_url, &commit_sha, &cache_root)
    {
        MaterializeOutcome::Cached { materialization } => {
            eprintln!(
                "// captain ground: cache hit at {} (skipping cfdb extract)",
                materialization.root.display()
            );
            materialization
        }
        MaterializeOutcome::Materialized {
            materialization, ..
        } => materialization,
        MaterializeOutcome::Failed { reason } => {
            return Err(anyhow!("materialize failed for {repo}: {reason}"));
        }
    };
    let slug = materialization.slug.clone();
    Ok((materialization.root.join("cfdb"), slug))
}

/// Invoke `cfdb list-items-matching --db <db> --keyspace <ks> --name-pattern
/// <pat> [--kinds <k>]` and parse the JSON response into the typed row vec.
fn run_cfdb_list_items(
    db_path: &Path,
    keyspace: String,
    name_pattern: String,
    kinds: Option<String>,
) -> Result<Vec<CfdbItem>> {
    let db_str = db_path.display().to_string();
    let mut list_args: Vec<String> = vec![
        "list-items-matching".to_string(),
        "--db".to_string(),
        db_str,
        "--keyspace".to_string(),
        keyspace,
        "--name-pattern".to_string(),
        name_pattern,
    ];
    if let Some(k) = kinds {
        list_args.push("--kinds".to_string());
        list_args.push(k);
    }
    let list_out = Command::new("cfdb")
        .args(&list_args)
        .output()
        .context("failed to spawn cfdb list-items-matching")?;
    if !list_out.status.success() {
        let code = format_exit_code(&list_out.status);
        let stderr = String::from_utf8_lossy(&list_out.stderr);
        return Err(anyhow!(
            "cfdb list-items-matching failed (status {code}): {stderr}"
        ));
    }
    let parsed: CfdbListResponse = serde_json::from_slice(&list_out.stdout)
        .context("failed to parse cfdb list-items-matching output as JSON")?;
    Ok(parsed.rows)
}

/// Resolve candidate cfdb qnames for the grounding sheet: run `cfdb extract`
/// (workspace tempdir) or call `materialize()` (remote target repo), then
/// `cfdb list-items-matching`, and parse the rows. Returns `Err` on any cfdb
/// subprocess or JSON-parse failure; `cmd_ground` degrades that to an empty
/// cfdb section so the spec sections and prior-lessons read still render —
/// mirroring how prior lessons degrade through `EmptyLessonStore`.
fn resolve_cfdb_candidate_items(
    cfg: &Config,
    workspace: Option<&PathBuf>,
    target_repo: Option<String>,
    rev: Option<String>,
    name_pattern: String,
    kinds: Option<String>,
    keyspace_db: Option<PathBuf>,
) -> Result<Vec<CfdbItem>> {
    let mut tempdir_guard: Option<tempfile::TempDir> = None;
    let (db_path, keyspace): (PathBuf, String) = match (workspace, target_repo.as_deref()) {
        (Some(ws), None) => resolve_db_from_workspace(ws, keyspace_db, &mut tempdir_guard)?,
        (None, Some(repo)) => resolve_db_from_target_repo(cfg, repo, rev, keyspace_db)?,
        _ => {
            return Err(anyhow!(
                "captain ground: exactly one of --workspace or --target-repo must be set"
            ));
        }
    };

    let rows = run_cfdb_list_items(&db_path, keyspace, name_pattern, kinds)?;
    drop(tempdir_guard);
    Ok(rows)
}

/// Run `resolve_cfdb_candidate_items` and degrade subprocess / parse failures
/// into an empty row vec with a warn on stderr — `cmd_ground` always renders a
/// sheet, even when cfdb is missing or broken.
fn fetch_cfdb_items_or_warn(
    cfg: &Config,
    workspace: Option<&PathBuf>,
    target_repo: Option<String>,
    rev: Option<String>,
    name_pattern: String,
    kinds: Option<String>,
    keyspace_db: Option<PathBuf>,
) -> Vec<CfdbItem> {
    match resolve_cfdb_candidate_items(
        cfg,
        workspace,
        target_repo,
        rev,
        name_pattern,
        kinds,
        keyspace_db,
    ) {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!(
                "// WARN: cfdb candidate resolution failed; rendering grounding sheet without cfdb qnames: {e:#}"
            );
            Vec::new()
        }
    }
}

/// Extract markdown headings from `body` whose text contains any of the
/// lower-cased directive tokens. Used by `scan_spec_file_for_matches` to walk
/// a single spec file.
fn extract_matching_headings(body: &str, directive_tokens: &[String]) -> Vec<String> {
    let mut matched: Vec<String> = Vec::new();
    for line in body.lines() {
        let trimmed = line.trim_start();
        let hash_count = trimmed.chars().take_while(|c| *c == '#').count();
        if hash_count == 0 {
            continue;
        }
        let after_hashes = &trimmed[hash_count..];
        if !after_hashes.starts_with(' ') {
            continue;
        }
        let heading = after_hashes[1..].trim_end().to_string();
        let lower = heading.to_lowercase();
        if directive_tokens.iter().any(|tok| lower.contains(tok)) {
            matched.push(heading);
        }
    }
    matched
}

/// Render a spec-file path for display in a `SpecMatch`: workspace-relative
/// when possible, absolute otherwise.
fn display_spec_path(path: &Path, workspace: Option<&PathBuf>) -> String {
    match workspace.and_then(|w| path.strip_prefix(w).ok()) {
        Some(rel) => rel.display().to_string(),
        None => path.display().to_string(),
    }
}

/// Scan one spec file: read its body and produce a `SpecMatch` when any
/// directive token matches a heading. Returns `Ok(None)` when no headings
/// match, so the caller can simply collect.
fn scan_spec_file_for_matches(
    path: &Path,
    directive_tokens: &[String],
    workspace: Option<&PathBuf>,
) -> Result<Option<SpecMatch>> {
    let body = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    let matched_headings = extract_matching_headings(&body, directive_tokens);
    if matched_headings.is_empty() {
        return Ok(None);
    }
    Ok(Some(SpecMatch {
        file: display_spec_path(path, workspace),
        headings: matched_headings,
    }))
}

/// Walk `specs_dir` (sorted, *.md only) and produce a `SpecMatch` for every
/// file whose headings match any directive token. Missing dir / `None` dir
/// degrade with a warn, mirroring the cfdb fetch's degradation pattern.
fn collect_spec_matches(
    specs_dir: Option<PathBuf>,
    workspace: Option<&PathBuf>,
    directive: &str,
) -> Result<Vec<SpecMatch>> {
    let dir = match specs_dir {
        Some(d) if d.is_dir() => d,
        Some(d) => {
            eprintln!("// WARN: specs dir not found at {}", d.display());
            return Ok(Vec::new());
        }
        None => return Ok(Vec::new()),
    };
    let directive_tokens: Vec<String> = directive
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let entries = std::fs::read_dir(&dir)
        .with_context(|| format!("failed to read specs dir {}", dir.display()))?;
    let mut paths: Vec<PathBuf> = entries
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("md"))
        .collect();
    paths.sort();
    let mut spec_matches: Vec<SpecMatch> = Vec::new();
    for path in paths {
        if let Some(m) = scan_spec_file_for_matches(&path, &directive_tokens, workspace)? {
            spec_matches.push(m);
        }
    }
    Ok(spec_matches)
}

/// Render the grounding sheet through the redis-backed lesson store when one
/// resolves, otherwise through `EmptyLessonStore` so the `## Prior lessons`
/// section still renders (empty) instead of hard-failing.
async fn render_sheet_with_lessons(
    cfg: &Config,
    directive: &str,
    items: &[CfdbItem],
    spec_matches: &[SpecMatch],
) -> String {
    match resolve_lesson_store(cfg).await {
        Some(store) => {
            render_grounding_with_prior_lessons(directive, items, spec_matches, &store).await
        }
        None => {
            render_grounding_with_prior_lessons(directive, items, spec_matches, &EmptyLessonStore)
                .await
        }
    }
}

struct GroundArgs {
    workspace: Option<PathBuf>,
    target_repo: Option<String>,
    rev: Option<String>,
    directive: String,
    name_pattern: String,
    kinds: Option<String>,
    specs_dir: Option<PathBuf>,
    keyspace_db: Option<PathBuf>,
}

async fn cmd_ground(cfg: &Config, args: GroundArgs) -> Result<()> {
    let GroundArgs {
        workspace,
        target_repo,
        rev,
        directive,
        name_pattern,
        kinds,
        specs_dir,
        keyspace_db,
    } = args;

    let items = fetch_cfdb_items_or_warn(
        cfg,
        workspace.as_ref(),
        target_repo,
        rev,
        name_pattern,
        kinds,
        keyspace_db,
    );

    let resolved_specs_dir =
        specs_dir.or_else(|| workspace.as_ref().map(|w| w.join("specs/concepts")));
    let spec_matches = collect_spec_matches(resolved_specs_dir, workspace.as_ref(), &directive)?;

    let sheet = render_sheet_with_lessons(cfg, &directive, &items, &spec_matches).await;
    println!("{sheet}");
    if items.is_empty() && spec_matches.is_empty() {
        eprintln!(
            "// WARN: no cfdb matches and no spec matches; consider broadening --name-pattern or --directive"
        );
    }
    Ok(())
}

// Returns the exit code captain dispatch should terminate with. The actual
// `std::process::exit` call happens in `main` to satisfy the
// arch-ban-process-exit-outside-bin rule (only the bin entry point's `main`
// may terminate the process; library/non-main code propagates via Result).
fn cmd_dispatch(
    cfg: &Config,
    brief_file: PathBuf,
    dry_run: bool,
    size: Option<BudgetSize>,
) -> Result<i32> {
    let mut brief = load_brief(&brief_file)?;

    // Apply --size overlay: sets budget.size when the file omits it.
    // `size_applied` drives the temp-file submission path below.
    let size_applied = apply_size_overlay(&mut brief, size)?;

    if let Some(code) = check_brief_surface(&brief) {
        return Ok(code);
    }

    // Pre-flight (issues #1188 + #1192). Two structured probes against
    // Redis — topology registered AND every role's precondition
    // satisfied by `brief.payload`. Either failure surfaces a
    // diagnostic stderr line and a non-zero exit before submit.
    if let Some(code) = run_dispatch_preflight(cfg, &brief)? {
        return Ok(code);
    }

    // Verb-freshness probe (issue #1256/#1389). Reject the dispatch when any
    // verb in `payload.issue_body` references state already realised at
    // `target_repo@base_branch` HEAD — re-dispatching such a brief would
    // surface as empty-diff / UnappliedVerb blockers at run-time.
    if let Some(code) = run_verb_freshness_gate(cfg, &brief)? {
        return Ok(code);
    }

    // Contract-anchor resolution gate (issue #1966). Resolve every
    // spec_concept assertion anchor before submit to spare the author a
    // submit→materialize→reject round-trip on a deterministic heading miss.
    // Fail CLOSED for spec_concept, fail OPEN for cfdb.
    if let Some(code) = run_contract_anchor_gate(&brief)? {
        return Ok(code);
    }

    if dry_run {
        return Ok(0);
    }

    do_submit(&brief, &brief_file, size_applied)
}

/// Submit a (possibly size-overlaid) brief through the orchestrator.
///
/// When `size_applied` is true the brief is serialised to a temp file so the
/// daemon sees the overlaid `budget.size` in the payload. The temp file is
/// deleted automatically when it drops at end of scope.
fn do_submit(brief: &Brief, original_file: &Path, size_applied: bool) -> Result<i32> {
    if !size_applied {
        return submit_via_orchestrator(original_file);
    }
    use std::io::Write as _;
    let mut tmp =
        tempfile::NamedTempFile::new().context("failed to create temp file for --size overlay")?;
    let json = serde_json::to_string_pretty(brief).context("failed to serialize brief")?;
    tmp.write_all(json.as_bytes())
        .context("failed to write brief to temp file")?;
    submit_via_orchestrator(tmp.path())
}

fn load_brief(brief_file: &Path) -> Result<Brief> {
    let raw = std::fs::read_to_string(brief_file)
        .with_context(|| format!("failed to read brief file {}", brief_file.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse {} as Brief", brief_file.display()))
}

/// Validate the brief's dispatch surface and announce it on stderr.
/// Returns `Some(exit_code)` when dispatch must refuse; `None` to proceed.
fn check_brief_surface(brief: &Brief) -> Option<i32> {
    let brief_id = &brief.id.0;
    let kind = brief.kind;
    let contract_present = brief.contract.is_some();
    let assertion_count = brief
        .contract
        .as_ref()
        .map(|c| c.assertions.len())
        .unwrap_or(0);
    let Some(target_repo) = brief.target_repo() else {
        eprintln!(
            "dispatch: REFUSING — payload.target_repo is missing or unparseable. Daemon would reject this brief at intake (IntakeError::MissingTargetRepo). Re-author from `captain new-brief --target-repo <forge:owner/repo>` or set payload.target_repo manually."
        );
        return Some(1);
    };
    let topology_name = &brief.topology.name;
    let topology_version = brief.topology.version;

    eprintln!(
        "// dispatch: validated {brief_id} kind={kind:?} contract_present={contract_present} assertions={assertion_count} target_repo={target_repo} topology={topology_name}:{topology_version}"
    );

    if kind.map(TaskShape::requires_contract).unwrap_or(false) && !contract_present {
        eprintln!(
            "// WARN: kind {kind:?} requires contract per TaskShape::requires_contract — daemon B3 observer will log a warning at intake"
        );
    }
    None
}

/// Submit the brief file through the `orchestrator` binary — PATH first,
/// canonical local build as the fallback. Returns the child's exit code.
fn submit_via_orchestrator(brief_file: &Path) -> Result<i32> {
    let brief_file_str = brief_file.display().to_string();
    let canonical_orchestrator = "/var/mnt/workspaces/agentry/target/release/orchestrator";
    let spawn = |bin: &str| -> std::io::Result<std::process::ExitStatus> {
        Command::new(bin)
            .args(["submit", &brief_file_str])
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
    };
    let status = match spawn("orchestrator") {
        Ok(s) => {
            eprintln!("// dispatch: spawned `orchestrator` from PATH");
            s
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            eprintln!(
                "// dispatch: `orchestrator` not on PATH; falling back to canonical local build at {canonical_orchestrator}"
            );
            spawn(canonical_orchestrator).with_context(|| {
                format!(
                    "failed to spawn `orchestrator`; the orchestrator binary must be on PATH (canonical local build path: {canonical_orchestrator})"
                )
            })?
        }
        Err(e) => {
            return Err(anyhow::Error::from(e).context(format!(
                "failed to spawn `orchestrator`; the orchestrator binary must be on PATH (canonical local build path: {canonical_orchestrator})"
            )));
        }
    };
    Ok(status.code().unwrap_or(1))
}

/// Run dispatch-side preflight (issues #1188 + #1192). Returns:
/// - `Ok(None)` when both probes pass OR are inconclusive (Redis
///   unreachable / non-NotFound error) — caller proceeds and lets
///   `orchestrator submit` surface any Redis failure.
/// - `Ok(Some(1))` when either probe surfaces a structured failure
///   (missing topology OR unsatisfied role precondition) — caller exits
///   with 1 after the diagnostic stderr is printed.
///
/// Probes in order:
/// 1. **Topology registry** (#1188) — `agentry:team:<name>:v<version>`
///    must exist; otherwise daemon's `fetch_team` would silently drop
///    the brief without a `state_log` entry.
/// 2. **Role preconditions** (#1192) — every team role's optional
///    `RolePrecondition` must be satisfied by `brief.payload`;
///    otherwise daemon's `partition_by_precondition` would route the
///    role into the `skipped` set and synthesise `RoleDone(Shipped)`,
///    flagging the brief as shipped even though the operator forgot
///    a mandatory field.
fn run_dispatch_preflight(cfg: &Config, brief: &Brief) -> Result<Option<i32>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for dispatch preflight")?;
    runtime.block_on(async move {
        let mut conn = match orchestrator_infra::redis_io::connect(&cfg.redis).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "// dispatch: WARN — could not reach Redis for preflight ({e}); proceeding without preflight"
                );
                return Ok::<Option<i32>, anyhow::Error>(None);
            }
        };
        if let Some(code) = run_topology_probe(&mut conn, &brief.topology).await {
            return Ok(Some(code));
        }
        run_precondition_probe(&mut conn, brief).await
    })
}

/// Verb-freshness gate (issue #1256/#1389). Parses brief `payload.issue_body`
/// for verb-line syntax and rejects the dispatch when any verb references
/// state already realised at `target_repo@base_branch` HEAD. Fail-open on
/// missing prerequisites (no `GITEA_TOKEN`, no `forge.default_host`,
/// free-form issue body) and on forge transport errors — the gate must not
/// turn a transient config gap or a forge 5xx into a dispatch outage.
/// Returns `Ok(Some(1))` to reject, `Ok(None)` to proceed.
fn run_verb_freshness_gate(cfg: &Config, brief: &Brief) -> Result<Option<i32>> {
    use orchestrator_runtime::captain_freshness::{
        detect_stale_verbs_for_dispatch, VerbFreshnessOutcome,
    };

    let issue_body = match brief.payload.get("issue_body").and_then(|v| v.as_str()) {
        Some(b) if !b.is_empty() => b,
        _ => {
            eprintln!("// dispatch: verb-freshness skipped — payload.issue_body missing or empty");
            return Ok(None);
        }
    };
    let base_branch = brief
        .payload
        .get("base_branch")
        .and_then(|v| v.as_str())
        .unwrap_or("develop");
    let Some(target_repo) = brief.target_repo() else {
        // target_repo absence is already caught upstream in cmd_dispatch.
        return Ok(None);
    };
    let forge_host = match cfg.forge.default_host.clone() {
        Some(h) => h,
        None => {
            eprintln!(
                "// dispatch: verb-freshness skipped — forge.default_host unset (set AGENTRY_FORGE__DEFAULT_HOST or [forge] default_host)"
            );
            return Ok(None);
        }
    };

    let target_repo_path = format!("{}/{}", target_repo.owner(), target_repo.repo());
    let outcome =
        detect_stale_verbs_for_dispatch(issue_body, &target_repo_path, base_branch, &forge_host)?;

    match outcome {
        VerbFreshnessOutcome::Skipped(reason) => {
            eprintln!("// dispatch: verb-freshness skipped — {reason}");
            Ok(None)
        }
        VerbFreshnessOutcome::Probed(stale) if stale.is_empty() => {
            eprintln!("// dispatch: verb-freshness OK — no pre-applied verbs");
            Ok(None)
        }
        VerbFreshnessOutcome::Probed(stale) => {
            eprintln!(
                "dispatch: REFUSING — verb-freshness probe found {n} pre-applied verb(s) at {target_repo}@{base_branch}. The brief is stale: re-author with these verbs removed, or wait for the intervening change to be reverted before dispatching.",
                n = stale.len(),
            );
            for s in &stale {
                eprintln!(
                    "  stale_verb: {raw}\n              reason: {reason}",
                    raw = s.raw,
                    reason = s.reason
                );
            }
            Ok(Some(1))
        }
    }
}

/// Contract-anchor resolution gate (issue #1966).
///
/// Resolves every `spec_concept` assertion anchor in `brief.contract` against
/// the working-tree `specs/concepts/` directory found from the current working
/// directory. `cfdb` anchors are skipped (fail-open). `spec_concept` anchors
/// fail CLOSED — a heading mismatch is a deterministic author error, not a
/// transient. Returns `Ok(Some(1))` when any `spec_concept` anchor does not
/// resolve, `Ok(None)` to proceed (pass, skip, or no contract).
fn run_contract_anchor_gate(brief: &Brief) -> Result<Option<i32>> {
    use orchestrator_runtime::captain_freshness::check_dispatch_contract_anchors;

    let Some(contract) = brief.contract.as_ref() else {
        eprintln!("// dispatch: contract-anchor gate skipped — no contract");
        return Ok(None);
    };
    if contract.assertions.is_empty() {
        eprintln!("// dispatch: contract-anchor gate skipped — contract has no assertions");
        return Ok(None);
    }

    let Some(specs_dir) = find_specs_dir_for_dispatch()? else {
        eprintln!(
            "// dispatch: contract-anchor gate skipped — no specs/concepts directory found in \
             current working directory; run from the target-repo workspace root"
        );
        return Ok(None);
    };

    let (failures, cfdb_skipped) = check_dispatch_contract_anchors(brief, &specs_dir);

    if cfdb_skipped > 0 {
        eprintln!(
            "// dispatch: contract-anchor gate: {cfdb_skipped} cfdb anchor(s) skipped \
             (fail-open — captain has no SHA-pinned cfdb snapshot)"
        );
    }

    if failures.is_empty() {
        eprintln!("// dispatch: contract-anchor gate OK — all spec_concept anchors resolved");
        return Ok(None);
    }

    eprintln!(
        "dispatch: REFUSING — contract-anchor gate: {n} spec_concept anchor(s) did not resolve. \
         Re-author the brief with the corrected section headings before dispatching.",
        n = failures.len(),
    );
    for (id, reason, hint) in &failures {
        match hint {
            Some(nearest) => eprintln!(
                "  unresolved_anchor: {id}\n              reason: {reason}\n              \
                 nearest_heading: \"{nearest}\""
            ),
            None => eprintln!("  unresolved_anchor: {id}\n              reason: {reason}"),
        }
    }
    Ok(Some(1))
}

/// Locate `specs/concepts/` by probing the current working directory.
/// Returns `None` (fail-open) when the directory does not exist.
fn find_specs_dir_for_dispatch() -> Result<Option<PathBuf>> {
    let cwd = std::env::current_dir().context("failed to determine current working directory")?;
    let candidate = cwd.join("specs").join("concepts");
    if candidate.is_dir() {
        return Ok(Some(candidate));
    }
    Ok(None)
}

/// Topology-registry probe arm of [`run_dispatch_preflight`]. Returns
/// `Some(1)` on `MissingTopology`, `None` on Ok / Inconclusive.
async fn run_topology_probe(
    conn: &mut redis::aio::ConnectionManager,
    topology: &orchestrator_types::VersionedRef,
) -> Option<i32> {
    use orchestrator_runtime::dispatch_preflight::{verify_topology_registered, DispatchPreflight};
    match verify_topology_registered(conn, topology).await {
        DispatchPreflight::Ok => None,
        DispatchPreflight::MissingTopology {
            name,
            version,
            available,
        } => {
            let avail_display = if available.is_empty() {
                "(no versions registered)".to_string()
            } else {
                available.join(", ")
            };
            eprintln!(
                "dispatch: REFUSING — topology {name}:v{version} is not registered in Redis. \
                 Registered versions for {name}: {avail_display}. \
                 Daemon `fetch_team` would silently drop this brief (no state_log entry, no verdict). \
                 Re-author with `--topology {name}:<registered_version>` or seed the missing topology first."
            );
            Some(1)
        }
        DispatchPreflight::Inconclusive(detail) => {
            eprintln!(
                "// dispatch: WARN — topology preflight inconclusive ({detail}); proceeding without preflight"
            );
            None
        }
    }
}

/// Role-precondition probe arm of [`run_dispatch_preflight`] (#1192).
/// Loads the team a second time (already-validated by the topology
/// probe) so the role list is in hand for the precondition sweep; the
/// extra Redis hop is acceptable in the dispatch path (one-shot, not
/// a hot loop). Returns `Ok(Some(1))` on
/// `UnsatisfiedPreconditions` after the structured REFUSING stderr
/// is printed; `Ok(None)` on Ok / Inconclusive / team-fetch failure
/// (fail-open).
async fn run_precondition_probe(
    conn: &mut redis::aio::ConnectionManager,
    brief: &Brief,
) -> Result<Option<i32>> {
    use orchestrator_runtime::dispatch_preflight::{
        verify_brief_preconditions, PreconditionPreflight,
    };
    let team = match orchestrator_infra::redis_io::fetch_team(conn, &brief.topology).await {
        Ok(t) => t,
        Err(e) => {
            // Topology was Ok a moment ago; transient miss here is an
            // unlucky cluster hiccup, not a malformed brief. Log + proceed.
            eprintln!(
                "// dispatch: WARN — precondition preflight skipped (fetch_team after topology Ok failed: {e}); proceeding without precondition probe"
            );
            return Ok(None);
        }
    };
    match verify_brief_preconditions(conn, &team, brief).await {
        PreconditionPreflight::Ok => Ok(None),
        PreconditionPreflight::UnsatisfiedPreconditions(unsatisfied) => {
            let detail = unsatisfied
                .iter()
                .map(|u| format!("{} requires `{}`", u.role, u.pointer))
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!(
                "dispatch: REFUSING — brief.payload does not satisfy {n} role precondition(s): {detail}. \
                 Daemon `partition_by_precondition` would silently elide-ship each of these roles \
                 (synthetic `RoleDone(Shipped) — precondition_unsatisfied`). \
                 Populate the named payload field(s) or remove the role(s) from the topology.",
                n = unsatisfied.len(),
            );
            Ok(Some(1))
        }
        PreconditionPreflight::Inconclusive(detail) => {
            eprintln!(
                "// dispatch: WARN — precondition preflight inconclusive ({detail}); proceeding without precondition probe"
            );
            Ok(None)
        }
    }
}

fn target_build_command(target: &str) -> Result<(Vec<&'static str>, &'static str)> {
    match target {
        "daemon" => Ok((
            vec!["build", "--release", "-p", "orchestrator-runtime", "--bin", "orchestratord"],
            "target/release/orchestratord",
        )),
        "orchestrator-cli" => Ok((
            vec!["build", "--release", "-p", "orchestrator-runtime", "--bin", "orchestrator"],
            "target/release/orchestrator",
        )),
        "captain-cli" => Ok((
            vec!["build", "--release", "-p", "orchestrator-runtime", "--bin", "captain"],
            "target/release/captain",
        )),
        other => Err(anyhow!("unknown redeploy target: {other} (expected daemon, orchestrator-cli, captain-cli, or all)")),
    }
}

/// Build or install a single redeploy target. For `runners`, delegates to
/// [`install_runners`]; for named cargo targets, runs `cargo build --release`
/// and emits the build outcome.
///
/// `runners` is not a single `cargo build --bin`: it installs EVERY
/// role-runner binary the role containers bind-mount, then verifies
/// their embedded SHAs. Handled by [`install_runners`], not the
/// single-binary build path below.
fn deploy_single_target(t: &str, dry_run: bool) -> Result<()> {
    if t == "runners" {
        install_runners(dry_run)?;
        return Ok(());
    }
    let (args, bin_path) = target_build_command(t)?;
    eprintln!(
        "// captain redeploy: target={t} cmd=cargo {}",
        args.join(" ")
    );
    if dry_run {
        eprintln!("// captain redeploy: dry-run; skipping build");
        return Ok(());
    }
    let status = std::process::Command::new("cargo")
        .args(&args)
        .status()
        .with_context(|| format!("spawn cargo for target {t}"))?;
    if !status.success() {
        return Err(anyhow!(
            "cargo build failed for target {t} (exit {})",
            status.code().unwrap_or(-1)
        ));
    }
    eprintln!("// captain redeploy: built {t} at {bin_path}");
    Ok(())
}

fn cmd_redeploy(target: &str, dry_run: bool) -> Result<()> {
    let targets: Vec<&str> = if target == "all" {
        vec!["daemon", "orchestrator-cli", "captain-cli", "runners"]
    } else {
        target.split(',').map(str::trim).collect()
    };

    for t in &targets {
        deploy_single_target(t, dry_run)?;
    }

    if !dry_run {
        // Operator-facing next-step hints. Not executed automatically —
        // the captain doctrine keeps deploy as a deliberate human-mediated
        // step. F8c (future) may add atomic binary swap + daemon restart.
        eprintln!();
        eprintln!("// next steps (operator-mediated):");
        eprintln!("//   1. Verify the new binaries built into target/release/");
        eprintln!("//   2. For daemon redeploy: kill the running orchestratord pid,");
        eprintln!(
            "//      restart with the same AGENTRY_REDIS__URL / AGENTRY_SIGNING__KEY_PATH env."
        );
        eprintln!("//   3. For CLI redeploys (orchestrator, captain): the new binaries are");
        eprintln!("//      live the moment they finish building — no restart needed.");
    }

    Ok(())
}

/// Crate that owns every role-runner binary. `cargo install --bins` against it
/// installs all `[[bin]]` targets in one invocation, so cargo itself is the
/// single source of truth for the runner set — adding a runner is adding a
/// `[[bin]]`, picked up here automatically. This replaces the hand-maintained
/// per-runner install list that the now-removed `scripts/captain-redeploy.sh`
/// used to carry, which silently installed only 2 of 14 runners and left the
/// rest at a stale SHA (#713). The canonical caller is the `just redeploy`
/// recipe.
const RUNNER_CRATE_PATH: &str = "crates/agentry-role-runtime";

/// Build + install EVERY runner binary into `~/.local/bin`, then verify every
/// installed runner carries the workspace HEAD's build SHA. A redeploy that
/// under-installs (or installs a stale binary) is caught here, at install
/// time, rather than later as a `ContainerSHAStaleness` spawn refusal mid-brief.
fn install_runners(dry_run: bool) -> Result<()> {
    let home = std::env::var("HOME").context("HOME not set; cannot locate ~/.local/bin")?;
    let root = format!("{home}/.local");
    let args = [
        "install",
        "--path",
        RUNNER_CRATE_PATH,
        "--bins",
        "--root",
        root.as_str(),
        "--locked",
    ];
    eprintln!("// captain redeploy: runners cmd=cargo {}", args.join(" "));
    if dry_run {
        eprintln!("// captain redeploy: dry-run; skipping runner install + freshness verify");
        return Ok(());
    }
    let status = Command::new("cargo")
        .args(args)
        .status()
        .context("spawn cargo install --bins for the runner crate")?;
    if !status.success() {
        return Err(anyhow!(
            "cargo install --bins failed (exit {})",
            status.code().unwrap_or(-1)
        ));
    }
    let bin_dir = Path::new(&root).join("bin");
    verify_runner_freshness(&bin_dir)
}

/// Exec `<path> --version`, parse the embedded [`BuildProvenance`], and assert
/// the SHA equals `expected`. Called per runner binary by
/// [`verify_runner_freshness`].
fn probe_runner_sha(path: &Path, name: &str, expected: &str) -> Result<()> {
    let out = Command::new(path)
        .arg("--version")
        .output()
        .with_context(|| format!("exec `{name} --version`"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "`{name} --version` exited {}",
            out.status.code().unwrap_or(-1)
        ));
    }
    let prov: BuildProvenance = serde_json::from_slice(&out.stdout)
        .with_context(|| format!("parse BuildProvenance from `{name} --version`"))?;
    if prov.sha != expected {
        return Err(anyhow!(
            "stale runner `{name}`: embedded SHA {} != workspace HEAD {expected}. \
             Partial install — rerun `captain redeploy --target runners`.",
            prov.sha
        ));
    }
    Ok(())
}

/// Fence against partial / stale runner installs (#713). Execs every
/// `<bin_dir>/*-runner --version` — which prints the binary's embedded
/// [`BuildProvenance`] as JSON — and asserts each SHA equals the workspace
/// HEAD. A mismatch is exactly the `ContainerSHAStaleness` the daemon's
/// spawner would refuse on; surfacing it here makes a partial redeploy a loud,
/// immediate failure instead of a silent fleet-wide stall.
fn verify_runner_freshness(bin_dir: &Path) -> Result<()> {
    let expected = workspace_head_sha()?;
    let mut checked = 0usize;
    for entry in std::fs::read_dir(bin_dir)
        .with_context(|| format!("read_dir {} after install", bin_dir.display()))?
    {
        let path = entry?.path();
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) if n.ends_with("-runner") => n.to_string(),
            _ => continue,
        };
        probe_runner_sha(&path, &name, &expected)?;
        checked += 1;
    }
    if checked == 0 {
        return Err(anyhow!(
            "no `*-runner` binaries found under {} — `cargo install --bins` produced none",
            bin_dir.display()
        ));
    }
    eprintln!("// captain redeploy: verified {checked} runner binaries at SHA {expected}");
    Ok(())
}

/// `git rev-parse HEAD` of the current workspace — the SHA `build.rs` embeds
/// into every binary it compiles. The daemon's runtime marker (the spawner's
/// freshness authority) is set from the daemon binary's own embedded SHA, built
/// from this same HEAD in the redeploy ceremony, so HEAD is the correct
/// install-time proxy for "what the marker will be".
fn workspace_head_sha() -> Result<String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .context("spawn git rev-parse HEAD")?;
    if !out.status.success() {
        return Err(anyhow!(
            "git rev-parse HEAD failed (exit {})",
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn cmd_freshness(
    cfg: &Config,
    target_repo: String,
    issue: u64,
    base_branch: String,
    forge_host: String,
) -> Result<i32> {
    let work_root = default_work_root(cfg);
    let cache_root = cfg.materialization.resolve_cache_root(&work_root);
    orchestrator_runtime::captain_freshness::run_freshness(
        &target_repo,
        issue,
        &base_branch,
        &forge_host,
        &cache_root,
    )
}

fn cmd_decide(cfg: &Config, action: DecideAction) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for captain decide")?;
    runtime.block_on(async move {
        match action {
            DecideAction::Accept { brief_id } => cli_decide::run_accept(cfg, &brief_id)
                .await
                .map_err(|e| anyhow!("captain decide accept failed: {e}")),
            DecideAction::Reject { brief_id, reason } => {
                cli_decide::run_reject(cfg, &brief_id, &reason)
                    .await
                    .map_err(|e| anyhow!("captain decide reject failed: {e}"))
            }
            DecideAction::Rework {
                brief_id,
                directive,
            } => cli_decide::run_rework(cfg, &brief_id, &directive)
                .await
                .map_err(|e| anyhow!("captain decide rework failed: {e}")),
            DecideAction::List => cli_decide::run_list(cfg)
                .await
                .map_err(|e| anyhow!("captain decide list failed: {e}")),
        }
    })
}

/// Resolve the brief's dispatch topology for `new-brief`: an explicit
/// `--topology name:version` is parsed and used directly (the pure, no-Redis
/// path); otherwise `--project`'s `default_topology` is resolved to its highest
/// registered version via Redis (`fetch_project` + `list_teams`), per Phase 3
/// "WIRE default_topology". The `ResolvedTopology` arms become operator-facing
/// errors; the choice itself is the pure `resolve_dispatch_topology`.
fn resolve_new_brief_topology(cfg: &Config, args: &NewBriefArgs) -> Result<VersionedRef> {
    if let Some(topology) = args.topology.as_deref() {
        return parse_topology(topology);
    }
    let Some(slug) = args.project.as_deref() else {
        return Err(anyhow!(
            "either --topology name:version or --project <slug> (whose default_topology is set) is required"
        ));
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for new-brief topology resolution")?;
    runtime.block_on(async move {
        let mut conn = orchestrator_infra::redis_io::connect(&cfg.redis)
            .await
            .context("new-brief: redis connect failed")?;
        let project = orchestrator_infra::redis_io::fetch_project(&mut conn, slug)
            .await
            .with_context(|| format!("new-brief: project `{slug}` not found"))?;
        let catalog = orchestrator_infra::redis_io::list_teams(&mut conn)
            .await
            .context("new-brief: list_teams failed")?;
        match resolve_dispatch_topology(None, project.default_topology.as_ref(), &catalog) {
            ResolvedTopology::Resolved(r) => Ok(r),
            ResolvedTopology::NoDefault => Err(anyhow!(
                "project `{slug}` declares no default_topology; pass --topology name:version"
            )),
            ResolvedTopology::DefaultUnregistered(name) => Err(anyhow!(
                "project `{slug}` default_topology `{}` is not a registered team; seed it or pass --topology name:version",
                name.0
            )),
        }
    })
}

/// Handler for `Cmd::NewBrief`. Builds the brief, prints it as JSON,
/// and emits the bootstrap or contract REMINDER on stderr.
fn cmd_new_brief(cfg: &Config, args: NewBriefArgs) -> Result<()> {
    let bootstrap = args.bootstrap;
    let topology = resolve_new_brief_topology(cfg, &args)?;
    let brief = build_brief(args, topology)?;
    println!("{}", serde_json::to_string_pretty(&brief)?);
    if bootstrap {
        emit_bootstrap_reminder();
    } else if brief.contract.is_some() {
        eprintln!(
            "// REMINDER: replace `{TODO_QNAME}` and the placeholder assertion prose with a real anchor before dispatching."
        );
    }
    Ok(())
}

/// Stderr REMINDER block printed after a bootstrap-mode NewBrief.
fn emit_bootstrap_reminder() {
    eprintln!();
    eprintln!("REMINDER: bootstrap mode emitted three Behavior anchors. Behavior anchors are pass-through");
    eprintln!("at intake — the daemon does not verify them. Use this for greenfield projects with no existing");
    eprintln!("qname surface. As the project grows and stable types/functions/specs exist, replace Behavior");
    eprintln!("anchors with Cfdb {{ qname: \"...\" }} or SpecConcept {{ path, section }} anchors so the daemon can");
    eprintln!("validate them at intake. See docs/captain-doctrine.md for guidance.");
}

/// Sync wrapper around the async `cmd_ground` for the captain CLI
/// dispatch table; builds the tokio runtime once and blocks on the
/// async core. The wrapper exists purely to keep `main` a pure
/// dispatch table (cognitive-complexity budget per issue #1034).
fn cmd_ground_outer(cfg: &Config, args: GroundArgs) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for captain ground")?;
    runtime.block_on(cmd_ground(cfg, args))
}

/// Handler for `Cmd::NewSpec`. Renders the spec skeleton and prints
/// the graph-specs convention REMINDER on stderr.
fn cmd_new_spec_outer(concept: &str, target_repo: &str) {
    let skeleton =
        orchestrator_runtime::captain_new_spec::render_spec_skeleton(concept, target_repo);
    print!("{skeleton}");
    emit_new_spec_reminder();
}

/// Stderr REMINDER block printed after a NewSpec skeleton emission.
fn emit_new_spec_reminder() {
    eprintln!();
    eprintln!(
        "REMINDER: graph-specs convention requires the level-2 heading (## <Concept>) to match"
    );
    eprintln!("a Rust type, function, or trait of the same name in the target_repo's source tree.");
    eprintln!(
        "Use CamelCase concept names. Level-4 (####) headings are local subsections and do not"
    );
    eprintln!("need to match code Items. The graph-specs check enforces this at PR time.");
}

/// Resolve `forge_host` (CLI flag falls back to `cfg.forge.default_host`),
/// resolve `base_branch` against the default, run `cmd_freshness`, and
/// return its exit code for `main` to pass to `std::process::exit`.
/// The exit itself stays in `main` per the
/// `arch-ban-process-exit-outside-bin` fence.
fn cmd_freshness_outer(
    cfg: &Config,
    target_repo: String,
    issue: u64,
    base_branch: Option<String>,
    forge_host: Option<String>,
) -> Result<i32> {
    let resolved_forge_host = match forge_host {
        Some(h) => h,
        None => forge_host_from_cfg(cfg)?,
    };
    let resolved_base_branch = base_branch.unwrap_or_else(|| DEFAULT_BASE_BRANCH.to_string());
    cmd_freshness(
        cfg,
        target_repo,
        issue,
        resolved_base_branch,
        resolved_forge_host,
    )
}

/// Handler for `Cmd::Memory`. Builds the tokio runtime, dispatches on
/// `MemoryAction`, and prints the per-action confirmation JSON.
fn cmd_memory(cfg: &Config, action: MemoryAction) -> Result<()> {
    let default_meili_url = cfg.meili.url.clone();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for captain memory")?;
    runtime.block_on(async move { run_memory_action(action, default_meili_url).await })
}

/// Async body of `cmd_memory`. Kept separate so `cmd_memory` is a
/// pure runtime + dispatch wrapper and this fn carries the per-variant
/// logic — the future `MemoryAction::Query` variant lands here.
async fn run_memory_action(action: MemoryAction, default_meili_url: String) -> Result<()> {
    match action {
        MemoryAction::Init {
            target_repo,
            meili_url,
        } => {
            let url = meili_url.unwrap_or(default_meili_url);
            let client = orchestrator_memory::Client::new(&url, None::<&str>)?;
            orchestrator_memory::memory_init::init_meilisearch_indexes(&client, &target_repo)
                .await?;
            println!(
                "{}",
                serde_json::json!({
                    "initialized": true,
                    "target_repo": target_repo,
                    "meili_url": url
                })
            );
            Ok(())
        }
        MemoryAction::Query {
            target_repo,
            intent,
            meili_url,
            limit_intents,
            limit_lessons,
        } => {
            let url = meili_url.unwrap_or(default_meili_url);
            let client = orchestrator_memory::Client::new(&url, None::<&str>)?;
            let results = orchestrator_memory::memory_query::query_intents_and_lessons(
                &client,
                &target_repo,
                &intent,
                limit_intents.unwrap_or(10),
                limit_lessons.unwrap_or(10),
            )
            .await?;
            println!("{}", serde_json::to_string(&results)?);
            Ok(())
        }
    }
}

fn cmd_audit_queue(audit_dir: &Path, on_demand_contexts: &[String]) -> Result<()> {
    let entries =
        orchestrator_runtime::cli_audit_queue::compose_audit_queue(audit_dir, on_demand_contexts);
    println!("{}", serde_json::to_string(&entries)?);
    Ok(())
}

/// Parse a comma-separated list of redeploy target names into
/// `Vec<RedeployTarget>`. Accepted forms: `daemon`, `orchestrator-cli`,
/// `captain-cli`, `role-runner` (dashes are normalized to underscores for serde).
fn parse_redeploy_targets(s: &str) -> Result<Vec<RedeployTarget>> {
    s.split(',')
        .map(|t| {
            let wire = t.trim().replace('-', "_");
            serde_json::from_value::<RedeployTarget>(serde_json::Value::String(wire))
                .with_context(|| {
                    format!(
                        "unknown redeploy target `{t}` (accepted: daemon, orchestrator-cli, captain-cli, role-runner)"
                    )
                })
        })
        .collect()
}

fn cmd_pending_redeploy(cfg: &Config, action: PendingRedeployAction) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for captain pending-redeploy")?;
    runtime.block_on(async move {
        let mut conn = orchestrator_infra::redis_io::connect(&cfg.redis)
            .await
            .context("captain pending-redeploy: redis connect failed")?;
        match action {
            PendingRedeployAction::Request {
                session,
                sha,
                targets,
            } => {
                let parsed_targets = parse_redeploy_targets(&targets)?;
                let marker = PendingRedeploy {
                    requesting_session: session,
                    merged_base_sha: sha,
                    targets: parsed_targets,
                    requested_at: now(),
                    quiesced_at: None,
                };
                orchestrator_infra::redis_io::write_pending_redeploy(&mut conn, &marker)
                    .await
                    .context("write_pending_redeploy failed")?;
                println!(
                    "{}",
                    serde_json::json!({
                        "pending_redeploy": "requested",
                        "requesting_session": marker.requesting_session,
                        "merged_base_sha": marker.merged_base_sha,
                        "targets": marker.targets,
                        "requested_at": marker.requested_at,
                    })
                );
                Ok(())
            }
            PendingRedeployAction::Cancel => {
                orchestrator_infra::redis_io::clear_pending_redeploy(&mut conn)
                    .await
                    .context("clear_pending_redeploy failed")?;
                println!("{}", serde_json::json!({ "pending_redeploy": "cancelled" }));
                Ok(())
            }
        }
    })
}

/// `captain quiesce`: raise or release a per-project topology-apply hold in
/// state redis (mirrors `cmd_pending_redeploy`). `release` clears the marker
/// **before** draining so the sequencer stops re-parking the project's briefs,
/// then re-admits the parked briefs via `drain_topology_parked`. See
/// `orchestration.md ## PendingTopologyApply` + `captain_cli.md`.
fn cmd_quiesce(cfg: &Config, action: QuiesceAction) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for captain quiesce")?;
    runtime.block_on(async move {
        let mut conn = orchestrator_infra::redis_io::connect(&cfg.redis)
            .await
            .context("captain quiesce: redis connect failed")?;
        match action {
            QuiesceAction::Request { project, session } => {
                let marker = PendingTopologyApply {
                    project: ProjectSlug(project.clone()),
                    requesting_session: session,
                    requested_at: now(),
                    quiesced_at: None,
                };
                orchestrator_infra::redis_io::write_pending_topology_apply(&mut conn, &marker)
                    .await
                    .context("write_pending_topology_apply failed")?;
                println!(
                    "{}",
                    serde_json::json!({
                        "quiesce": "requested",
                        "project": project,
                        "requesting_session": marker.requesting_session,
                        "requested_at": marker.requested_at,
                    })
                );
                Ok(())
            }
            QuiesceAction::Release { project } => {
                let slug = ProjectSlug(project.clone());
                // Clear the marker FIRST so the sequencer stops parking this
                // project's briefs before the drain re-admits the parked ones
                // (otherwise the re-admitted briefs would be parked again).
                orchestrator_infra::redis_io::clear_pending_topology_apply(&mut conn, &slug)
                    .await
                    .context("clear_pending_topology_apply failed")?;
                let drained =
                    orchestrator_runtime::brief_sequencer::drain_topology_parked(&mut conn, &slug)
                        .await
                        .context("drain_topology_parked failed")?;
                println!(
                    "{}",
                    serde_json::json!({
                        "quiesce": "released",
                        "project": project,
                        "drained": drained,
                    })
                );
                Ok(())
            }
        }
    })
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = Config::load().context("failed to load config")?;
    match cli.cmd {
        Cmd::NewBrief {
            kind,
            target_repo,
            topology,
            project,
            pr_title,
            issue_title,
            bootstrap,
            id,
            issue_body,
            pr_body,
            acceptance,
            base_branch,
            submitted_by,
        } => cmd_new_brief(
            &cfg,
            NewBriefArgs {
                kind,
                target_repo,
                topology,
                project,
                pr_title,
                issue_title,
                bootstrap,
                id,
                issue_body,
                pr_body,
                acceptance,
                base_branch,
                submitted_by,
            },
        )?,
        Cmd::Ground {
            workspace,
            target_repo,
            rev,
            directive,
            name_pattern,
            kinds,
            specs_dir,
            keyspace_db,
        } => cmd_ground_outer(
            &cfg,
            GroundArgs {
                workspace,
                target_repo,
                rev,
                directive,
                name_pattern,
                kinds,
                specs_dir,
                keyspace_db,
            },
        )?,
        Cmd::Dispatch {
            brief_file,
            size,
            dry_run,
        } => {
            let parsed_size = match size {
                Some(s) => Some(parse_budget_size(&s)?),
                None => None,
            };
            let code = cmd_dispatch(&cfg, brief_file, dry_run, parsed_size)?;
            std::process::exit(code);
        }
        Cmd::NewSpec {
            concept,
            target_repo,
        } => cmd_new_spec_outer(&concept, &target_repo),
        Cmd::Freshness {
            target_repo,
            issue,
            base_branch,
            forge_host,
        } => {
            let code = cmd_freshness_outer(&cfg, target_repo, issue, base_branch, forge_host)?;
            std::process::exit(code);
        }
        Cmd::Redeploy { target, dry_run } => cmd_redeploy(&target, dry_run)?,
        Cmd::Decide { action } => cmd_decide(&cfg, action)?,
        Cmd::Memory { action } => cmd_memory(&cfg, action)?,
        Cmd::AuditQueue { context, audit_dir } => {
            let dir = audit_dir.unwrap_or_else(|| PathBuf::from("docs/audit"));
            cmd_audit_queue(&dir, &context)?;
        }
        Cmd::PendingRedeploy { action } => cmd_pending_redeploy(&cfg, action)?,
        Cmd::Quiesce { action } => cmd_quiesce(&cfg, action)?,
    }
    Ok(())
}
