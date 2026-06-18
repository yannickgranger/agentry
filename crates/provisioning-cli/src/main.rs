//! `provisioning` — the standalone Provisioning CLI (RFC deliverable #2).
//!
//! `provisioning verify --spec <manifest>` loads a committed `SubstrateSpec`,
//! runs the verify battery against the real podman adapters, prints the verdict,
//! and exits on the aggregate (non-zero only on `Fail`, per RFC §6 step 7). With
//! no `--basis` it proves the substrate bootstraps and self-verifies in isolation
//! — no daemon, no briefs. With `--basis $HEAD` (the redeploy gate) it also runs
//! the deploy-context checks: pre-launch adds U1 (staged-runner SHA, over
//! `--runner-dir`) and the D1 single-daemon guard (over `--state-dir`);
//! `--post-boot` runs the D1 marker check (the running daemon's build-provenance
//! `.sha == basis`) instead.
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
use provisioning::{commit_digests, run_d1_marker, ProvisionVerdict, RedactedPassword};
use provisioning_cli::{
    bake_exit_code, converge_exit_code, exit_code, render, render_bake, render_converge,
    resolve_secret_source,
};
use provisioning_model::SubstrateSpec;
use provisioning_podman::{
    converge_substrate, marker_endpoint, run_bake_all, run_battery, run_prelaunch_checks,
    HostLockProbe, HostRunnerProbe, HttpMeiliProbe, PodmanBaker, PodmanImageProbe,
    PodmanNetworkProbe, PodmanProvisioner, RedisMarkerProbe, RedisRoundTripProbe,
};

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
    /// The deploy basis SHA (`$HEAD`). When given — the RFC §6 redeploy gate, vs the
    /// standalone bootstrap proof — verify also runs the deploy-context checks: U1
    /// (staged-runner SHA) and the D1 single-daemon guard. Pre-launch (default) then
    /// requires `--runner-dir` and `--state-dir`; `--post-boot` requires only this.
    #[arg(long)]
    basis: Option<String>,
    /// Run the post-boot gate (RFC §6 step 9, after the daemon is up): the D1 marker
    /// check — the running daemon's build-provenance marker `.sha == basis` — instead
    /// of the pre-launch battery + U1 + D1-lock. Requires `--basis`.
    #[arg(long)]
    post_boot: bool,
    /// Directory of the deployed `*-runner` binaries, for the U1 check (pre-launch,
    /// with `--basis`).
    #[arg(long)]
    runner_dir: Option<PathBuf>,
    /// The daemon state directory holding the instance lock, for the D1 pre-launch
    /// check (with `--basis`).
    #[arg(long)]
    state_dir: Option<PathBuf>,
    /// The redis auth secret backend. R1 authenticates against `requires_auth`
    /// instances with the resolved secret (RFC §6.1), so a create/connect password
    /// divergence is a verify-time `Fail`. Omitted when no declared instance
    /// requires auth (R1 then `Degraded`s on the instance's `NOAUTH`).
    #[command(flatten)]
    secret: SecretArgs,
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
    /// The redis auth secret backend, when a declared instance's policy requires
    /// auth. Omitted when no declared instance requires auth (such an instance then
    /// fails to converge on create).
    #[command(flatten)]
    secret: SecretArgs,
}

/// The apply-time redis-auth secret backend selection (RFC §6.1). The operator
/// picks exactly one backend, or none when no declared instance requires auth:
/// `--redis-password-file` (`FileSource`) XOR the three `--keepassxc-*` flags
/// (`KeepassxcSecretSource`). Provisioning neither reads the daemon's config file
/// nor any `AGENTRY_`-prefixed env itself — those belong to the canonical `Config`
/// loader it must neither depend on nor duplicate. Shared by `up` and `verify`.
#[derive(Args)]
struct SecretArgs {
    /// File holding the redis auth secret (`FileSource`); the operator supplies the
    /// path (e.g. `~/.config/agentry/redis.password`). Mutually exclusive with the
    /// `--keepassxc-*` flags.
    #[arg(long)]
    redis_password_file: Option<PathBuf>,
    /// keepassxc database (`KeepassxcSecretSource`), unlocked by the key-file alone.
    /// Requires `--keepassxc-key-file` and `--keepassxc-entry`.
    #[arg(long)]
    keepassxc_db: Option<PathBuf>,
    /// keepassxc key-file — the bare bearer credential that unlocks the database.
    #[arg(long)]
    keepassxc_key_file: Option<PathBuf>,
    /// keepassxc entry name whose `Password` attribute is the redis secret.
    #[arg(long)]
    keepassxc_entry: Option<String>,
}

impl SecretArgs {
    /// Resolve the configured secret through the `SecretSource` port, or `None` when
    /// no backend is configured. A backend-selection conflict (both backends, or a
    /// partial keepassxc trio) or a resolution failure (missing / mode looser than
    /// 0600 / empty / backend error) is an `Err`.
    fn resolve(&self) -> Result<Option<RedactedPassword>, Box<dyn std::error::Error>> {
        let source = resolve_secret_source(
            self.redis_password_file.as_deref(),
            self.keepassxc_db.as_deref(),
            self.keepassxc_key_file.as_deref(),
            self.keepassxc_entry.as_deref(),
        )?;
        Ok(match source {
            Some(s) => Some(s.resolve()?),
            None => None,
        })
    }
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
    let password = args.secret.resolve()?;

    let verdict = if args.post_boot {
        run_postboot_verify(&spec, password.as_ref(), args.basis.as_deref()).await?
    } else {
        run_prelaunch_verify(&spec, args, password.as_ref()).await?
    };
    print!("{}", render(&verdict));
    Ok(exit_code(&verdict))
}

/// The pre-launch verify (RFC §6 step 7): the substrate battery, plus — when a
/// `--basis` is given — the deploy-context checks U1 (over `--runner-dir`) and the
/// D1 instance-lock guard (over `--state-dir`). With no `--basis` this is the
/// standalone bootstrap proof (battery only). A `--basis` without the two dirs is
/// an `Err` — the deploy-context checks cannot run.
async fn run_prelaunch_verify(
    spec: &SubstrateSpec,
    args: &VerifyArgs,
    password: Option<&RedactedPassword>,
) -> Result<ProvisionVerdict, Box<dyn std::error::Error>> {
    let network = PodmanNetworkProbe::new(&args.probe_image);
    let mut verdict = run_battery(
        spec,
        &RedisRoundTripProbe,
        &network,
        &HttpMeiliProbe,
        &PodmanImageProbe,
        password,
    )
    .await;
    if let Some(basis) = args.basis.as_deref() {
        let runner_dir = args
            .runner_dir
            .as_deref()
            .ok_or("--runner-dir is required with --basis (U1 runner-SHA check)")?;
        let state_dir = args
            .state_dir
            .as_deref()
            .ok_or("--state-dir is required with --basis (D1 instance-lock check)")?;
        let runner_dir = runner_dir.to_string_lossy();
        let state_dir = state_dir.to_string_lossy();
        let deploy = run_prelaunch_checks(
            &HostRunnerProbe,
            &HostLockProbe,
            basis,
            &runner_dir,
            &state_dir,
        )
        .await;
        verdict.checks.extend(deploy.checks);
    }
    Ok(verdict)
}

/// The post-boot verify (RFC §6 step 9, after the daemon is up): the D1 marker
/// check — the running daemon's build-provenance marker `.sha == basis`, read from
/// the state redis (the auth-aware endpoint built like R1's). Requires `--basis`;
/// a spec with no host-published `State` instance is an `Err`.
async fn run_postboot_verify(
    spec: &SubstrateSpec,
    password: Option<&RedactedPassword>,
    basis: Option<&str>,
) -> Result<ProvisionVerdict, Box<dyn std::error::Error>> {
    let basis = basis.ok_or("--basis is required with --post-boot (D1 marker check)")?;
    let endpoint = marker_endpoint(spec, password)
        .ok_or("no host-published state redis instance in the spec (D1 marker check)")?;
    let check = run_d1_marker(&RedisMarkerProbe, &endpoint, basis).await;
    Ok(ProvisionVerdict {
        checks: vec![check],
    })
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
/// then reconcile the declared image-classes (RFC §6 step 6 "reconcile … digests"):
/// each `spec.images` class is baked from its declaration via the `PodmanBaker`
/// (the `Baker` port — a distinct lifecycle from the durable substrate, so composed
/// here rather than folded into `converge_substrate`). The git manifest carries
/// digest-absent recipes (the bake builds each image by its `produces` name from the
/// in-image `cargo install --git` recipe, the build-secret read from the `GITEA_TOKEN`
/// env), so a clean machine realises the images from the declaration with no
/// host-clone and no committed-digest churn; verify's I2 smoke-fence proves the built
/// image. The exit code is non-zero if either the substrate converge or any class
/// bake failed. A manifest that cannot be read / parsed, or a secret that cannot be
/// resolved (missing, mode looser than 0600, empty), is an `Err` (the caller maps it
/// to exit `2` — nothing was converged). With no password file, an instance whose
/// policy requires auth fails to converge on create (an already-present instance
/// still restarts), which the report surfaces.
async fn run_up(args: &UpArgs) -> Result<u8, Box<dyn std::error::Error>> {
    let raw = std::fs::read_to_string(&args.spec)?;
    let spec: SubstrateSpec = serde_json::from_str(&raw)?;

    let password = args.secret.resolve()?;
    let reconciles = converge_substrate(&PodmanProvisioner, &spec, password.as_ref()).await;
    print!("{}", render_converge(&reconciles));

    let bake_outcomes = run_bake_all(&PodmanBaker, &spec.images).await;
    print!("{}", render_bake(&spec.images, &bake_outcomes));

    Ok(converge_exit_code(&reconciles).max(bake_exit_code(&bake_outcomes)))
}
