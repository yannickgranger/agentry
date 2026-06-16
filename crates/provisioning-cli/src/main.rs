//! `provisioning` — the standalone Provisioning verify CLI (RFC deliverable #2).
//!
//! `provisioning verify --spec <manifest>` loads a committed `SubstrateSpec`,
//! runs the Phase-1 verify battery against the real podman adapters, prints the
//! verdict, and exits on the aggregate (non-zero only on `Fail`, per RFC §6 step
//! 7). It proves the substrate bootstraps and self-verifies in isolation — no
//! daemon, no briefs. See `docs/rfc/RFC-provisioning-bounded-context.md` §6 / §9.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use provisioning_cli::{exit_code, render};
use provisioning_model::SubstrateSpec;
use provisioning_podman::{
    run_battery, HttpMeiliProbe, PodmanImageProbe, PodmanNetworkProbe, RedisRoundTripProbe,
};

/// The standalone Provisioning CLI: verify the declared substrate, no daemon.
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
