//! `provisioning` — the standalone Provisioning CLI (RFC deliverable #2).
//!
//! `provisioning verify --spec <manifest>` loads a committed `SubstrateSpec`,
//! runs the Phase-1 verify battery against the real podman adapters, prints the
//! verdict, and exits on the aggregate (non-zero only on `Fail`, per RFC §6 step
//! 7). It proves the substrate bootstraps and self-verifies in isolation — no
//! daemon, no briefs.
//!
//! `provisioning bake --spec <manifest>` bakes each declared image-class via the
//! `Baker` port, commits the minted content digests back into the manifest, and
//! exits non-zero if any class failed to bake (RFC §5).
//!
//! `provisioning up --spec <manifest>` converges the durable substrate toward the
//! declared spec (network → redis trio → meili) via the `Provisioner` port and
//! exits non-zero if any reconcile failed (RFC §6 step 6). See
//! `docs/rfc/RFC-provisioning-bounded-context.md` §5 / §6 / §9.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use provisioning::{commit_digests, SecretSource};
use provisioning_cli::{
    bake_exit_code, converge_exit_code, exit_code, render, render_bake, render_converge,
};
use provisioning_model::SubstrateSpec;
use provisioning_podman::{
    converge_substrate, run_bake_all, run_battery, HttpMeiliProbe, PodmanBaker, PodmanImageProbe,
    PodmanNetworkProbe, PodmanProvisioner, RedisRoundTripProbe,
};
use provisioning_secrets::FileSource;

/// The standalone Provisioning CLI: verify, bake, or bring up the declared
/// substrate, no daemon.
#[derive(Parser)]
#[command(name = "provisioning", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the Phase-1 verify battery against the declared substrate and exit on
    /// the aggregate (non-zero only on `Fail`, per RFC §6 step 7).
    Verify(VerifyArgs),
    /// Bake each declared image-class, commit the minted digests back into the
    /// manifest, and exit non-zero if any class failed (RFC §5).
    Bake(BakeArgs),
    /// Converge the durable substrate toward the declared spec (network → redis
    /// trio → meili) and exit non-zero if any reconcile failed (RFC §6 step 6).
    Up(UpArgs),
}

#[derive(Args)]
struct VerifyArgs {
    /// Path to the committed `SubstrateSpec` manifest (JSON).
    #[arg(long)]
    spec: PathBuf,
    /// Image for the ephemeral container the N1 DNS check spawns to resolve names
    /// on the network (the substrate's redis image serves `getent`).
    #[arg(long, default_value = "docker.io/library/redis:7-alpine")]
    probe_image: String,
    /// Path to the file holding the redis auth secret, when a declared instance's
    /// policy requires auth. R1 authenticates against such instances with the
    /// resolved secret (RFC §6.1), so a create/connect password divergence is a
    /// verify-time `Fail`. Resolved through the same `SecretSource` port as `up`;
    /// omitted when no declared instance requires auth (R1 then `Degraded`s on the
    /// instance's `NOAUTH`).
    #[arg(long)]
    redis_password_file: Option<PathBuf>,
}

#[derive(Args)]
struct BakeArgs {
    /// Path to the committed `SubstrateSpec` manifest (JSON). Minted digests are
    /// committed back into this file in place.
    #[arg(long)]
    spec: PathBuf,
}

#[derive(Args)]
struct UpArgs {
    /// Path to the committed `SubstrateSpec` manifest (JSON).
    #[arg(long)]
    spec: PathBuf,
    /// Path to the file holding the redis auth secret, when a declared instance's
    /// policy requires auth. The caller supplies the path (e.g. the operator's
    /// `~/.config/agentry/redis.password`); provisioning does not read the daemon's
    /// config file or `AGENTRY_`-prefixed env itself — those belong to the canonical
    /// `Config` loader it must neither depend on nor duplicate. Omitted when no
    /// declared instance requires auth.
    #[arg(long)]
    redis_password_file: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Verify(args) => match run_verify(&args).await {
            Ok(code) => ExitCode::from(code),
            Err(err) => {
                eprintln!("provisioning verify: {err}");
                ExitCode::from(2)
            }
        },
        Command::Bake(args) => match run_bake(&args).await {
            Ok(code) => ExitCode::from(code),
            Err(err) => {
                eprintln!("provisioning bake: {err}");
                ExitCode::from(2)
            }
        },
        Command::Up(args) => match run_up(&args).await {
            Ok(code) => ExitCode::from(code),
            Err(err) => {
                eprintln!("provisioning up: {err}");
                ExitCode::from(2)
            }
        },
    }
}

/// Load the manifest at `args.spec`, run the battery against the real podman
/// adapters, print the rendered verdict, and return its exit code. A manifest
/// that cannot be read or parsed is an `Err` (the caller maps it to exit `2` —
/// distinct from a clean run's `0` / `1`, since the battery never ran).
async fn run_verify(args: &VerifyArgs) -> Result<u8, Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(&args.spec)?;
    let spec: SubstrateSpec = serde_json::from_str(&raw)?;

    let redis = RedisRoundTripProbe;
    let network = PodmanNetworkProbe::new(&args.probe_image);
    let meili = HttpMeiliProbe;
    let image = PodmanImageProbe;

    let password = match &args.redis_password_file {
        Some(path) => Some(FileSource::new(path).resolve()?),
        None => None,
    };
    let verdict = run_battery(&spec, &redis, &network, &meili, &image, password.as_ref()).await;
    print!("{}", render(&verdict));
    Ok(exit_code(&verdict))
}

/// Load the manifest at `args.spec`, bake every declared image-class against real
/// podman, commit the minted digests back into the manifest in place (only when at
/// least one class baked, so an all-failed run leaves the file untouched), print the
/// rendered report, and return the bake exit code. A manifest that cannot be read or
/// parsed is an `Err` (the caller maps it to exit `2` — the bake never ran).
async fn run_bake(args: &BakeArgs) -> Result<u8, Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(&args.spec)?;
    let mut spec: SubstrateSpec = serde_json::from_str(&raw)?;

    let outcomes = run_bake_all(&PodmanBaker, &spec.images).await;
    if commit_digests(&mut spec.images, &outcomes) > 0 {
        let json = serde_json::to_string_pretty(&spec)?;
        std::fs::write(&args.spec, format!("{json}\n"))?;
    }
    print!("{}", render_bake(&spec.images, &outcomes));
    Ok(bake_exit_code(&outcomes))
}

/// Load the manifest at `args.spec`, resolve the redis auth secret through the
/// `SecretSource` port (the composition root picks the adapter — `FileSource` from
/// the caller-supplied `--redis-password-file` today), converge the substrate
/// against real podman via the `PodmanProvisioner` (network → redis trio → meili),
/// print the rendered report, and return its exit code. A manifest that cannot be
/// read / parsed, or a secret that cannot be resolved (missing, mode looser than
/// 0600, empty), is an `Err` (the caller maps it to exit `2` — nothing was
/// converged). With no password file, an instance whose policy requires auth fails
/// to converge on create (an already-present instance still restarts), which the
/// report surfaces.
async fn run_up(args: &UpArgs) -> Result<u8, Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(&args.spec)?;
    let spec: SubstrateSpec = serde_json::from_str(&raw)?;

    let password = match &args.redis_password_file {
        Some(path) => Some(FileSource::new(path).resolve()?),
        None => None,
    };
    let reconciles = converge_substrate(&PodmanProvisioner, &spec, password.as_ref()).await;
    print!("{}", render_converge(&reconciles));
    Ok(converge_exit_code(&reconciles))
}
