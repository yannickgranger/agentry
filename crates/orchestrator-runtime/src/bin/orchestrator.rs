//! orchestrator — the CLI.
//! `orchestrator submit <brief-file>` — submit a brief.
//! `orchestrator seed` — seed the registry (roles + teams).
//! `orchestrator verdicts` — list last N verdicts.
//! `orchestrator abort --all` — abort all running briefs.
//! `orchestrator inflight` — report in-flight briefs (redeploy preflight).

use clap::{Parser, Subcommand};
use execution_podman::LocalPodmanExecutor;
use orchestrator_infra::{redis_io, Config, Error, Result};
use orchestrator_observe::state;
use orchestrator_runtime::executor::Executor;
use orchestrator_runtime::lifecycle_redis::RedisTraceWriter;
use orchestrator_runtime::{
    cli_abort, cli_agents, cli_roles, cli_teams, permit, reaper_ports, reaper_redis,
    redeploy_preflight, seed, submit_shape_check,
};
use orchestrator_types::{Brief, RunSignal, SubstrateClass};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(name = "orchestrator", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Submit a brief (JSON file) to `agentry:briefs`.
    Submit {
        /// Path to a JSON Brief file.
        file: PathBuf,
    },
    /// Seed the registry with the default roles and team topologies.
    Seed,
    /// List the last N verdicts.
    Verdicts {
        #[arg(short, long, default_value_t = 10)]
        count: usize,
    },
    /// Report in-flight briefs — non-terminal `:state` records, plus fresh
    /// `:body`-without-`:state` intakes still being projected. Prints one
    /// JSON line per in-flight brief and exits 3 when any are found, 0 when
    /// the fleet is quiescent. The `just redeploy` preflight gate (#1517):
    /// `dev-down` hard-kills the daemon + agent containers, orphaning any
    /// brief still in flight.
    Inflight,
    /// Abort briefs. Either `--all` (kills all agentry-labelled containers,
    /// M0 behavior preserved for compat) or `<brief_id>` (surgical: pushes
    /// AbortRequested event for the named brief, FSM transitions to Failed
    /// via universal handler).
    Abort {
        #[arg(long)]
        all: bool,
        /// Brief id to abort surgically. Mutually useful with `--all`: when
        /// `--all` is set the positional is ignored.
        brief_id: Option<String>,
        /// Preserve the brief's workspace dir on disk for forensics.
        #[arg(long, default_value_t = false)]
        keep_workspace: bool,
        /// Preserve the brief's trace stream and state_log for replay/debug.
        #[arg(long, default_value_t = false)]
        keep_trace: bool,
    },
    /// Generate an ed25519 signing key for permits (M3).
    KeyGen {
        /// Overwrite if the key already exists.
        #[arg(long)]
        force: bool,
    },
    /// Inspect the running fleet (NDJSON output).
    Agents {
        #[command(subcommand)]
        sub: AgentsCmd,
    },
    /// Inspect the role catalog (engine-seeded; no register subcommand).
    Role {
        #[command(subcommand)]
        sub: RoleCmd,
    },
    /// Inspect or mutate the team-topology catalog.
    Team {
        #[command(subcommand)]
        sub: TeamCmd,
    },
}

#[derive(Subcommand, Debug)]
enum RoleCmd {
    /// List every registered `(name, version)` pair.
    List,
    /// Print one role as pretty JSON.
    Show { name: String, version: u32 },
    /// Validate a role JSON file (parse-only; does NOT contact Redis).
    Validate { file: PathBuf },
    /// Print the JSON schema of `AgentRole` (offline; no Redis).
    Schema,
}

#[derive(Subcommand, Debug)]
enum TeamCmd {
    /// List every registered `(name, version)` pair.
    List,
    /// Print one team topology as pretty JSON.
    Show { name: String, version: u32 },
    /// Validate + atomically register a `TeamTopology` JSON file.
    Register { file: PathBuf },
    /// Validate a `TeamTopology` JSON file without persisting.
    Validate { file: PathBuf },
    /// Print the JSON schema of `TeamTopology` (offline; no Redis).
    Schema,
}

#[derive(Subcommand, Debug)]
enum AgentsCmd {
    /// List agents (default: status='running').
    List {
        #[arg(long)]
        all: bool,
    },
    /// Run a read-only SELECT against the agent index.
    Query { sql: String },
    /// Show recent trace events for an agent.
    Trace {
        agent_id: String,
        #[arg(long, default_value_t = 50)]
        last: usize,
    },
    /// Show recent Status verdicts for an agent.
    RecentStatus {
        agent_id: String,
        #[arg(long, default_value_t = 10)]
        count: usize,
    },
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "orchestrator_runtime=info,warn".into()),
        )
        .init();

    let code = match run().await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    };
    std::process::exit(code);
}

/// Parse CLI + config, dispatch to the matching subcommand helper.
/// Each helper returns the process exit code to use (0 = success).
async fn run() -> Result<i32> {
    let cli = Cli::parse();
    let cfg = Config::load()?;
    match cli.cmd {
        Cmd::Submit { file } => cmd_submit(&cfg, file).await,
        Cmd::Seed => cmd_seed(&cfg).await,
        Cmd::Verdicts { count } => cmd_verdicts(&cfg, count).await,
        Cmd::Inflight => cmd_inflight(&cfg).await,
        Cmd::KeyGen { force } => cmd_keygen(&cfg, force),
        Cmd::Abort {
            all,
            brief_id,
            keep_workspace,
            keep_trace,
        } => cmd_abort(&cfg, all, brief_id, keep_workspace, keep_trace).await,
        Cmd::Agents { sub } => cmd_agents(&cfg, sub).await,
        Cmd::Role { sub } => cmd_role(&cfg, sub).await,
        Cmd::Team { sub } => cmd_team(&cfg, sub).await,
    }
}

/// Submit a brief JSON file to `agentry:briefs`.
async fn cmd_submit(cfg: &Config, file: PathBuf) -> Result<i32> {
    let text = tokio::fs::read_to_string(&file).await?;
    let brief: Brief = serde_json::from_str(&text)?;
    if let Err(e) = submit_shape_check::check_brief(&brief) {
        eprintln!("{}", e.message());
        return Ok(2);
    }
    let mut conn = redis_io::connect(&cfg.redis).await?;
    let id = redis_io::submit_brief(&mut conn, &brief).await?;
    println!(
        "{{\"submitted\":true,\"brief_id\":\"{}\",\"stream_id\":\"{}\"}}",
        brief.id, id
    );
    Ok(0)
}

/// Seed the role + team registries.
async fn cmd_seed(cfg: &Config) -> Result<i32> {
    seed::seed_m0(cfg).await?;
    println!("{{\"seeded\":true}}");
    Ok(0)
}

/// Print the last `count` verdicts as NDJSON.
async fn cmd_verdicts(cfg: &Config, count: usize) -> Result<i32> {
    let mut conn = redis_io::connect(&cfg.redis).await?;
    let rev =
        redis_io::xrevrange_count(&mut conn, redis_io::STREAM_VERDICTS, "+", "-", count).await?;
    for entry in rev.iter().rev() {
        if let Some(body) = verdict_body(&entry.fields) {
            println!("{}", body);
        }
    }
    Ok(0)
}

/// Decode the `verdict` field of a stream entry to a UTF-8 string.
fn verdict_body(fields: &std::collections::HashMap<String, redis::Value>) -> Option<String> {
    fields.get("verdict").and_then(|v| match v {
        redis::Value::BulkString(b) => std::str::from_utf8(b).ok().map(String::from),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    })
}

/// Report in-flight briefs for the `just redeploy` preflight (#1517).
///
/// Exit codes are the gate contract the recipe branches on:
/// `0` = fleet quiescent (safe to `dev-down`); `3` = at least one brief in
/// flight (recipe aborts unless `AGENTRY_REDEPLOY_FORCE=1`); a propagated
/// error exits `1` (scan failed — the recipe treats that as degraded and
/// skips the check, matching the historical pass-file-missing path). `3` is
/// distinct from `1` so the recipe never mistakes a real in-flight fleet for
/// a transient Redis hiccup. Each in-flight brief is printed as one JSON line
/// so the operator sees exactly what would be orphaned.
async fn cmd_inflight(cfg: &Config) -> Result<i32> {
    // Bound the connect (#1609): an unreachable state redis must fail fast into
    // the recipe's degraded-mode branch (exit 1), not hang on the unbounded
    // ConnectionManager retry loop. The in-flight check is best-effort safety,
    // so fail-open-on-unreachable is correct.
    let Some(conn) = redeploy_preflight::connect_or_degrade(
        redeploy_preflight::INFLIGHT_CONNECT_BOUND,
        redis_io::connect(&cfg.redis),
    )
    .await
    else {
        eprintln!(
            "inflight: state redis unreachable within {:?} — scan skipped (degraded), \
             redeploy proceeds (#1609)",
            redeploy_preflight::INFLIGHT_CONNECT_BOUND
        );
        return Ok(1);
    };
    let mut inventory = reaper_redis::RedisInventory::new(conn);
    let inflight = match redeploy_preflight::scan_inflight(
        &mut inventory,
        orchestrator_types::now(),
        reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    {
        Ok(inflight) => inflight,
        Err(e) => {
            eprintln!("inflight: scan failed: {e}");
            return Ok(1);
        }
    };
    for brief in &inflight {
        println!("{}", serde_json::to_string(brief)?);
    }
    if inflight.is_empty() {
        Ok(0)
    } else {
        eprintln!(
            "inflight: {} brief(s) in flight; dev-down would orphan them",
            inflight.len()
        );
        Ok(3)
    }
}

/// Generate (or refuse to overwrite) the permit signing key.
fn cmd_keygen(cfg: &Config, force: bool) -> Result<i32> {
    let path = permit::key_path_from(cfg);
    if path.exists() && !force {
        eprintln!(
            "refusing to overwrite existing key at {} (use --force)",
            path.display()
        );
        return Ok(2);
    }
    permit::generate_and_save(path)?;
    println!("{{\"generated\":true,\"path\":\"{}\"}}", path.display());
    Ok(0)
}

/// Abort: kill all agentry-labelled containers, or a single brief, per flags.
async fn cmd_abort(
    cfg: &Config,
    all: bool,
    brief_id: Option<String>,
    keep_workspace: bool,
    keep_trace: bool,
) -> Result<i32> {
    if all {
        abort_all_containers(cfg).await
    } else if let Some(brief_id) = brief_id {
        abort_one_brief(cfg, &brief_id, keep_workspace, keep_trace).await
    } else {
        eprintln!("abort requires either --all or <brief_id>");
        Ok(2)
    }
}

/// Stop every running brief container (operator `abort --all`) by reaching the
/// kill through the `Executor` port: enumerate the running set with
/// `list_runs(None)` and `signal(Abort)` each, instead of naming the podman
/// adapter's stop helper directly (`spawner.md ## Executor` — operational verbs
/// via the injected `Arc<dyn Executor>`). The `ps`/`kill` shape lives in the
/// adapter behind the port; this names the intent and reports. Best-effort: a
/// container that already exited is a no-op.
async fn abort_all_containers(cfg: &Config) -> Result<i32> {
    // Construct the `Executor` adapter here in the bin — the operator CLI is its
    // own composition root. Adapter construction (`LocalPodmanExecutor::new`) is
    // bin-only (`arch-ban-adapter-construction-in-lib`); the substrate is
    // SELECTED from the declared `substrate_class`, never defaulted (only
    // `podman` is wired today, the same arm the daemon's composition root takes).
    let Some(SubstrateClass::Podman) = cfg.substrate_class else {
        return Err(Error::Config(
            "abort --all needs a wired substrate_class — declare it in agentry.toml \
             (only `podman` is implemented today)"
                .into(),
        ));
    };
    let conn = redis_io::connect(&cfg.redis).await?;
    let verifying_key = permit::load_signing_key(&cfg.signing.key_path)?.verifying_key();
    // The kill never drives the trace path, but the adapter constructor injects
    // the factory uniformly so the executor depends only on the kernel
    // `TraceWriter` port (RFC-orchestration-substrate §10).
    let trace_writer_factory: execution_podman::spawner::TraceWriterFactory = Arc::new(|conn| {
        Box::new(RedisTraceWriter::new(conn)) as Box<dyn orchestrator_types::TraceWriter + Send>
    });
    let executor = LocalPodmanExecutor::new(
        conn,
        verifying_key,
        cfg.workspace.workspace_root.clone(),
        trace_writer_factory,
    );
    // Operator `abort --all` reaches the kill through the `Executor` port:
    // enumerate the running set and signal each to abort, instead of naming the
    // podman adapter's stop helper directly (`spawner.md ## Executor`). The
    // `ps`/`kill` shape lives in the adapter behind the port. Best-effort: a
    // container that already exited is a no-op.
    let handles = executor.list_runs(None).await;
    for handle in &handles {
        let _ = executor.signal(handle, RunSignal::Abort).await;
    }
    println!(
        "{{\"aborted\":true,\"mode\":\"all\",\"count\":{}}}",
        handles.len()
    );
    Ok(0)
}

/// Surgical abort: push AbortRequested for one brief, mapping NotFound to exit 1.
async fn abort_one_brief(
    cfg: &Config,
    brief_id: &str,
    keep_workspace: bool,
    keep_trace: bool,
) -> Result<i32> {
    match cli_abort::run_per_brief_abort(cfg, brief_id, keep_workspace, keep_trace).await {
        Ok(()) => Ok(0),
        Err(Error::NotFound { kind: "brief", key }) => {
            eprintln!("no such brief: {key}");
            Ok(1)
        }
        Err(e) => Err(e),
    }
}

/// Dispatch `agents` subcommands (list/query/trace/recent-status).
async fn cmd_agents(cfg: &Config, sub: AgentsCmd) -> Result<i32> {
    let state_path = cfg.state.path.clone();
    match sub {
        AgentsCmd::List { all } => {
            let state = state::open_or_init(&state_path)?;
            print_json_lines(cli_agents::list(&state, all).await?)
        }
        AgentsCmd::Query { sql } => {
            let state = state::open_or_init(&state_path)?;
            print_json_lines(cli_agents::query(&state, &sql).await?)
        }
        AgentsCmd::Trace { agent_id, last } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            print_json_lines(cli_agents::trace(&mut conn, &agent_id, last).await?)
        }
        AgentsCmd::RecentStatus { agent_id, count } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            print_json_lines(cli_agents::recent_status(&mut conn, &agent_id, count).await?)
        }
    }
}

/// Serialise each row to JSON and println.
fn print_json_lines(rows: Vec<serde_json::Value>) -> Result<i32> {
    for v in rows {
        println!("{}", serde_json::to_string(&v)?);
    }
    Ok(0)
}

/// Dispatch `role` subcommands (schema/list/show/validate).
async fn cmd_role(cfg: &Config, sub: RoleCmd) -> Result<i32> {
    match sub {
        RoleCmd::Schema => {
            cli_roles::schema()?;
            Ok(0)
        }
        RoleCmd::List => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            cli_roles::list(&mut conn).await?;
            Ok(0)
        }
        RoleCmd::Show { name, version } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            cli_roles::show(&mut conn, &name, version).await?;
            Ok(0)
        }
        RoleCmd::Validate { file } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            Ok(match cli_roles::validate(&mut conn, &file).await {
                Ok(()) => 0,
                Err(_) => 2,
            })
        }
    }
}

/// Dispatch `team` subcommands (schema/list/show/register/validate).
async fn cmd_team(cfg: &Config, sub: TeamCmd) -> Result<i32> {
    match sub {
        TeamCmd::Schema => {
            cli_teams::schema()?;
            Ok(0)
        }
        TeamCmd::List => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            cli_teams::list(&mut conn).await?;
            Ok(0)
        }
        TeamCmd::Show { name, version } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            cli_teams::show(&mut conn, &name, version).await?;
            Ok(0)
        }
        TeamCmd::Register { file } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            Ok(match cli_teams::register(&mut conn, &file).await {
                Ok(()) => 0,
                Err(_) => 2,
            })
        }
        TeamCmd::Validate { file } => {
            let mut conn = redis_io::connect(&cfg.redis).await?;
            cli_teams::validate(&mut conn, &file).await?;
            Ok(0)
        }
    }
}
