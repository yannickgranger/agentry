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
//! exits non-zero if any class failed to bake (RFC §5). See
//! `docs/rfc/RFC-provisioning-bounded-context.md` §5 / §6 / §9.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use provisioning::commit_digests;
use provisioning_cli::{bake_exit_code, exit_code, render, render_bake};
use provisioning_model::SubstrateSpec;
use provisioning_podman::{
    run_bake_all, run_battery, HttpMeiliProbe, PodmanBaker, PodmanImageProbe, PodmanNetworkProbe,
    RedisRoundTripProbe,
};

/// The standalone Provisioning CLI: verify or bake the declared substrate, no daemon.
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
}

#[derive(Args)]
struct BakeArgs {
    /// Path to the committed `SubstrateSpec` manifest (JSON). Minted digests are
    /// committed back into this file in place.
    #[arg(long)]
    spec: PathBuf,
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

    let verdict = run_battery(&spec, &redis, &network, &meili, &image).await;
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
