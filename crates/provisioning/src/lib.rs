//! The provisioning engine — reconcile phases + the `ProvisionCheck` verify
//! battery for the Provisioning bounded context.
//!
//! This crate sits above `provisioning-model` (the declarative desired-state
//! leaf) and below the daemon: the arrow points up only (daemon → provisioning),
//! never the reverse — enforced by the provisioning dependency-direction fence
//! in `scripts/arch-check.sh`. See `specs/concepts/provisioning.md` and
//! `docs/rfc/RFC-provisioning-bounded-context.md` §3.
//!
//! This slice lands the verify-result vocabulary; the `Provisioner` reconcile
//! port and the running checks follow in a later slice.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use provisioning_model::{
    ContainerProbe, Digest, ImageManifest, ImageRef, MeiliManifest, NetworkSpec, RedisInstance,
    RedisPolicy,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod r1;
pub use r1::run_r1;
mod r2;
pub use r2::run_r2;
mod r3;
pub use r3::{run_r3, run_r3_distinct};
mod n1;
pub use n1::run_n1;
mod m1;
pub use m1::run_m1;
mod u1;
pub use u1::run_u1;
mod i1;
pub use i1::run_i1;
mod i2;
pub use i2::run_i2;
mod d1;
pub use d1::{run_d1_lock, run_d1_marker};
mod w1;
pub use w1::run_w1;
mod w2;
pub use w2::run_w2;
mod w3;
pub use w3::run_w3;
mod bake;
pub use bake::commit_digests;
mod secrets;
pub use secrets::{RedactedPassword, SecretError, SecretSource};
mod render;
pub use render::render;

/// The outcome of a single provisioning check — and, in aggregate, of a whole
/// verify run. A rich enum, never a `bool` (dialect): `Pass` is a clean
/// success; `Fail` carries what was `expected` against what was `actual`;
/// `Degraded` carries the `reason` a check could not run cleanly yet did not
/// hard-fail (e.g. a redis `NOAUTH`).
///
/// Named `CheckOutcome` to avoid the taken `ProbeOutcome`
/// (`intake_validation.md`). See `specs/concepts/provisioning.md ## CheckOutcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum CheckOutcome {
    /// The check passed cleanly.
    Pass,
    /// The check failed: `expected` is the wanted state, `actual` the observed.
    Fail {
        /// The state the check wanted.
        expected: String,
        /// The state the check observed.
        actual: String,
    },
    /// The check could not run cleanly but did not hard-fail; `reason` explains
    /// the degradation (e.g. a redis `NOAUTH`).
    Degraded {
        /// Why the check is degraded.
        reason: String,
    },
}

/// What a redis round-trip (SET / GET / DEL of a sentinel key) observed against
/// one instance — the R1 check's observation. Kept distinct from the verdict:
/// [`classify`](RedisProbeResult::classify) maps it to a [`CheckOutcome`], which
/// keeps R1's rule a pure function, testable without a redis.
///
/// For a `requires_auth` instance R1 is **authenticated** (RFC §6.1): the runner
/// builds the connection URL the same way the daemon's connect-side does, so a
/// rejected secret (`WRONGPASS`) surfaces as [`AuthRejected`](RedisProbeResult::AuthRejected)
/// — a create/connect divergence caught at verify, distinct from a `NOAUTH` the
/// probe simply could not satisfy ([`AuthRequired`](RedisProbeResult::AuthRequired)).
/// See `specs/concepts/provisioning.md ## RedisProbeResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RedisProbeResult {
    /// The SET / GET / DEL cycle completed and the value matched.
    RoundTripped,
    /// The server demanded auth the probe could not satisfy (`NOAUTH`) — no secret
    /// was supplied, or the instance unexpectedly requires auth.
    AuthRequired,
    /// The probe authenticated with the resolved secret and redis **rejected** it
    /// (`WRONGPASS`) — the create-side password and the verify-resolved password
    /// diverge. `detail` carries the server's cause (never the secret).
    AuthRejected {
        /// What went wrong (the server's auth-rejection message).
        detail: String,
    },
    /// The round-trip could not complete — connect refused, timeout, or a value
    /// mismatch; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl RedisProbeResult {
    /// Map the observation to R1's check verdict: `RoundTripped` → `Pass`,
    /// `AuthRequired` → `Degraded` (per R1's `NOAUTH → Degraded`), `AuthRejected` →
    /// `Fail` naming create/connect password divergence as the candidate cause, and
    /// `Unreachable` → `Fail` carrying the cause.
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::RoundTripped => CheckOutcome::Pass,
            Self::AuthRequired => CheckOutcome::Degraded {
                reason: "redis requires auth (NOAUTH)".to_string(),
            },
            Self::AuthRejected { detail } => CheckOutcome::Fail {
                expected: "redis authenticates with the resolved secret and round-trips"
                    .to_string(),
                actual: format!(
                    "redis rejected the resolved secret ({detail}); candidate cause: \
                     create/connect password divergence — the password `up` created the \
                     instance with differs from the one verify resolved"
                ),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "redis SET/GET/DEL round-trips".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// One check's result in the verify battery: its `id` (the check label, e.g.
/// `R1`) and its `outcome`. A pure value object of the provisioning engine.
///
/// The `id` is a `String` label today; a typed `CheckId` catalog replaces it
/// when the runner lands with the checks. See
/// `specs/concepts/provisioning.md ## ProvisionCheck`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProvisionCheck {
    /// The check label, e.g. `R1`.
    pub id: String,
    /// What the check found.
    pub outcome: CheckOutcome,
}

/// The aggregate result of a verify run: the `checks` that ran. The whole-run
/// decision is *derived* from the checks via [`ProvisionVerdict::outcome`],
/// never stored, so it can never drift from the checks it summarises.
///
/// The aggregate reuses [`CheckOutcome`] rather than a separate `Verdict` type:
/// `Verdict` is owned by `outcome.md ## Verdict` (the brief terminal verdict,
/// `orchestrator-types`), so a second one would be a homonym split-brain. See
/// `specs/concepts/provisioning.md ## ProvisionVerdict`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProvisionVerdict {
    /// Every check that ran in this verify pass.
    pub checks: Vec<ProvisionCheck>,
}

impl ProvisionVerdict {
    /// Derive the whole-run outcome from the checks: any `Fail` → `Fail`, else
    /// any `Degraded` → `Degraded`, else `Pass`. The `Fail` / `Degraded`
    /// variants name the offending check ids. An empty battery is vacuously
    /// `Pass` (the runner guarantees the battery is non-empty).
    #[must_use]
    pub fn outcome(&self) -> CheckOutcome {
        derive_outcome(&self.checks)
    }
}

/// The per-`Batch`-unit verify result (RFC §7) — the aggregate of the W1–W3
/// checks the engine runs over one per-brief `Batch` unit before its primary
/// container starts, reusing [`ProvisionCheck`] / [`CheckOutcome`] for each
/// check. The whole-unit decision is *derived* from the checks via
/// [`WorkloadVerdict::outcome`], never stored, so it can never drift from the
/// checks it summarises.
///
/// **Distinct from [`ProvisionVerdict`]:** both are engine-produced and both
/// live in Provisioning, but `ProvisionVerdict` judges the standing `Service`
/// substrate at boot / redeploy, while `WorkloadVerdict` judges one per-brief
/// `Batch` unit before its primary container starts — a within-context
/// distinct-from, named so it is not filed as a homonym split-brain. A value
/// object of the provisioning engine. See
/// `specs/concepts/provisioning.md ## WorkloadVerdict`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkloadVerdict {
    /// Every W-check that ran over this `Batch` unit.
    pub checks: Vec<ProvisionCheck>,
}

impl WorkloadVerdict {
    /// Derive the whole-unit outcome from the W-checks, identically to
    /// [`ProvisionVerdict::outcome`]: any `Fail` → `Fail`, else any `Degraded`
    /// → `Degraded`, else `Pass`, the `Fail` / `Degraded` naming the offending
    /// check ids. An empty battery is vacuously `Pass`.
    #[must_use]
    pub fn outcome(&self) -> CheckOutcome {
        derive_outcome(&self.checks)
    }
}

/// Derive a verify run's whole-run outcome from its `checks`: any `Fail` →
/// `Fail` (naming the failed ids), else any `Degraded` → `Degraded` (naming the
/// degraded ids), else `Pass`. Shared by [`ProvisionVerdict::outcome`] (the
/// substrate battery) and [`WorkloadVerdict::outcome`] (the per-`Batch` pass),
/// so the two aggregates can never derive divergently. An empty battery is
/// vacuously `Pass`.
fn derive_outcome(checks: &[ProvisionCheck]) -> CheckOutcome {
    let failed = ids_where(checks, |o| matches!(o, CheckOutcome::Fail { .. }));
    if !failed.is_empty() {
        return CheckOutcome::Fail {
            expected: "all checks pass".to_string(),
            actual: format!("failed: {}", failed.join(", ")),
        };
    }
    let degraded = ids_where(checks, |o| matches!(o, CheckOutcome::Degraded { .. }));
    if !degraded.is_empty() {
        return CheckOutcome::Degraded {
            reason: format!("degraded: {}", degraded.join(", ")),
        };
    }
    CheckOutcome::Pass
}

/// Ids of the `checks` whose outcome matches `pred`, in declared order.
fn ids_where(checks: &[ProvisionCheck], pred: impl Fn(&CheckOutcome) -> bool) -> Vec<&str> {
    checks
        .iter()
        .filter(|c| pred(&c.outcome))
        .map(|c| c.id.as_str())
        .collect()
}

/// What probing a declared workspace volume's population observed — the W1
/// check's observation (RFC §7). `Populated` carries the git `sha` the volume's
/// `GitClone` source resolved to (the observed HEAD of the populated clone);
/// `Unpopulated` is a volume **declared** (a `GitClone`) but left **empty** —
/// the boot blocker the IaC RFC named, caught at the unit before the primary
/// container starts; `Unreadable` is a volume that could not be inspected,
/// carrying the cause.
///
/// Kept distinct from the verdict: [`evaluate`](VolumePopulationResult::evaluate)
/// compares the observed `sha` against the declared one, which keeps W1's rule a
/// pure function, testable without a filesystem. A `Batch` unit that declares no
/// workspace volume (a `VolumeSource::Empty` probe-only role) is **not** a W1
/// failure — that disambiguation is the W1 rule's, which runs no probe for a
/// unit with no volume to populate. See
/// `specs/concepts/provisioning.md ## VolumePopulationResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum VolumePopulationResult {
    /// The workspace volume is populated; `sha` is the observed git HEAD of the
    /// clone.
    Populated {
        /// The observed git HEAD of the populated clone.
        sha: String,
    },
    /// The volume is declared (a `GitClone`) but empty — the boot blocker.
    Unpopulated,
    /// The volume could not be inspected; `detail` carries the cause.
    Unreadable {
        /// What went wrong.
        detail: String,
    },
}

impl VolumePopulationResult {
    /// Map the observation to W1's verdict by comparing the observed `sha`
    /// against the declared `expected` sha: an equal `Populated` → `Pass`; a
    /// differing `Populated` → `Fail` naming declared-vs-observed (the workspace
    /// populated at the wrong revision); `Unpopulated` → `Fail` (the boot
    /// blocker — a declared clone left empty); `Unreadable` → `Fail`.
    #[must_use]
    pub fn evaluate(&self, expected: &str) -> CheckOutcome {
        match self {
            Self::Populated { sha } if sha == expected => CheckOutcome::Pass,
            Self::Populated { sha } => CheckOutcome::Fail {
                expected: format!("workspace populated at {expected}"),
                actual: format!("workspace populated at {sha}"),
            },
            Self::Unpopulated => CheckOutcome::Fail {
                expected: format!("workspace clone populated at {expected}"),
                actual: "declared GitClone volume is empty (the boot blocker)".to_string(),
            },
            Self::Unreadable { detail } => CheckOutcome::Fail {
                expected: "workspace volume inspectable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// What executing a member container's declared `ContainerProbe` observed — the
/// W2 check's observation (RFC §7). `Ready` is the member answering its
/// readiness probe (an HTTP `2xx` on the declared path, a TCP connect, or a
/// clean exec); `Unready` is the member reached but not ready (a non-success
/// status or an unexpected body — the #2004 case: a sidecar *up* but MCP-dead);
/// `Unreachable` is a member that could not be reached, carrying the cause.
///
/// Kept distinct from the verdict: [`classify`](ReadinessResult::classify) maps
/// it to a [`CheckOutcome`] — `Ready` → `Pass`, `Unready` → `Fail`,
/// `Unreachable` → `Fail` — which keeps W2's rule a pure function, testable
/// without a live container. **Distinct from the model's `ContainerProbe`** (the
/// *declared* readiness check — *what* to probe): this is the *observation* of
/// running one. See `specs/concepts/provisioning.md ## ReadinessResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ReadinessResult {
    /// The member answered its readiness probe cleanly.
    Ready,
    /// The member was reached but is not ready — a non-success status or an
    /// unexpected body (the #2004 case: up but MCP-dead); `detail` carries the
    /// cause.
    Unready {
        /// What was wrong.
        detail: String,
    },
    /// The member could not be reached; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl ReadinessResult {
    /// Map the observation to W2's verdict: `Ready` → `Pass`, `Unready` → `Fail`
    /// (reached but not ready — the #2004 MCP-dead case), `Unreachable` → `Fail`
    /// (the member could not be reached).
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Ready => CheckOutcome::Pass,
            Self::Unready { detail } => CheckOutcome::Fail {
                expected: "member answers its readiness probe".to_string(),
                actual: detail.clone(),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "member reachable for its readiness probe".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The W1 check's workspace-volume I/O boundary — the async port the W1 check
/// observes a declared workspace volume's population through. The engine owns the
/// rule ([`run_w1`]); the I/O is the adapter's (`provisioning-podman`).
///
/// `population(location)` inspects the realised workspace at the
/// composition-derived `location` and reports a [`VolumePopulationResult`] (the
/// observed git HEAD of the clone, or `Unpopulated` — the boot blocker); `run_w1`
/// then calls [`VolumePopulationResult::evaluate`] against the declared sha.
/// Distinct from the substrate probe ports (redis / network / meili / image /
/// runner): this observes a per-`Batch` workspace volume. The location is
/// composition-derived, never hardcoded. A port of the provisioning engine. See
/// `specs/concepts/provisioning.md ## VolumeProbe`.
#[async_trait]
pub trait VolumeProbe {
    /// Inspect the realised workspace volume at `location` and report whether it
    /// is populated (and at what git HEAD), unpopulated, or unreadable.
    async fn population(&self, location: &str) -> VolumePopulationResult;
}

/// The W2 check's member-readiness I/O boundary — the async port the W2 check
/// executes a member's declared [`ContainerProbe`] through. The engine owns the
/// rule ([`run_w2`]); the I/O is the adapter's (`provisioning-podman`).
///
/// `check(target, declared)` runs the `declared` readiness probe (an `Http { path }`
/// GET, a `Tcp` connect, or an `Exec`) against the member at `target` and reports a
/// [`ReadinessResult`]; `run_w2` then calls [`ReadinessResult::classify`]. The
/// `Http { path: /mcp }` form closes #2004. Distinct from the model's
/// `ContainerProbe` (the *declared* check — what to probe) and from the substrate
/// probe ports: this *executes* a declared member probe. The target is
/// composition-derived, never hardcoded. A port of the provisioning engine. See
/// `specs/concepts/provisioning.md ## ReadinessProbe`.
#[async_trait]
pub trait ReadinessProbe {
    /// Execute the `declared` readiness probe against the member at `target` and
    /// report whether it was ready, reached-but-unready, or unreachable.
    async fn check(&self, target: &str, declared: &ContainerProbe) -> ReadinessResult;
}

/// The verify battery's redis I/O boundary — the async port the redis checks
/// reach an instance through. The engine owns the rules ([`run_r1`], [`run_r2`],
/// [`run_r3`]);
/// the I/O is the adapter's (`provisioning-podman`'s `RedisRoundTripProbe`).
///
/// Distinct from the `Provisioner` port (which converges the substrate toward a
/// `SubstrateSpec`): this only *observes*. Endpoints are model-injected, never
/// hardcoded-localhost. See `specs/concepts/provisioning.md ## RedisProbe`.
#[async_trait]
pub trait RedisProbe {
    /// Perform a SET / GET / DEL of a sentinel key against `endpoint` and report
    /// what was observed (the R1 check's observation).
    async fn round_trip(&self, endpoint: &str) -> RedisProbeResult;

    /// Read the instance's runtime policy (`CONFIG GET appendonly / maxmemory /
    /// maxmemory-policy`) against `endpoint` and report what was observed (the R2
    /// check's observation).
    async fn read_policy(&self, endpoint: &str) -> RedisConfigResult;

    /// Write a unique sentinel to `writer_endpoint`, look for it at
    /// `reader_endpoint`, and report what was observed (the R3 cross-write
    /// isolation check's observation) — `Leaked` when the two endpoints share a
    /// store, `Isolated` when they do not.
    async fn cross_write(&self, writer_endpoint: &str, reader_endpoint: &str) -> CrossWriteResult;
}

/// What a `CONFIG GET` read of a redis instance's runtime policy observed — the
/// R2 check's observation. `Observed` carries the three policy keys read back
/// (the `appendonly` durability flag, the `maxmemory` byte ceiling, and the
/// `maxmemory_policy`); `AuthRequired` is a `NOAUTH` the probe could not satisfy;
/// `Unreachable` is a config that could not be read, carrying the cause.
///
/// Kept distinct from the verdict: [`evaluate`](RedisConfigResult::evaluate)
/// compares it against the declared [`RedisPolicy`] and yields a [`CheckOutcome`],
/// which keeps R2's rule a pure function, testable without a redis. This is the
/// #1268 / #1270 ENOSPC guard made executable — the check that catches a state
/// instance silently running `appendonly no`, or a cache instance without
/// `allkeys-lru`. See `specs/concepts/provisioning.md ## RedisConfigResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RedisConfigResult {
    /// The policy keys were read back from `CONFIG GET`.
    Observed {
        /// The runtime `appendonly` flag (`CONFIG GET appendonly`, `yes` → `true`).
        appendonly: bool,
        /// The runtime `maxmemory` ceiling, in bytes (`0` means unbounded).
        maxmemory: u64,
        /// The runtime `maxmemory-policy`, e.g. `noeviction` or `allkeys-lru`.
        maxmemory_policy: String,
    },
    /// The server demanded auth the probe could not satisfy (`NOAUTH`).
    AuthRequired,
    /// The runtime policy could not be read; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl RedisConfigResult {
    /// Compare the observed runtime policy against the `declared` model policy and
    /// map it to R2's verdict: every policy field matching → `Pass`; any field
    /// diverging → `Fail` naming the model-vs-runtime mismatch; `AuthRequired` →
    /// `Degraded`; `Unreachable` → `Fail` carrying the cause.
    ///
    /// The declared human `maxmemory` form (`4gb`) is normalized to bytes before
    /// comparison; an absent declared `maxmemory` / `maxmemory_policy` expects the
    /// redis defaults (`0` / `noeviction`). `requires_auth` is not compared here —
    /// auth liveness is R1's concern, and `CONFIG GET requirepass` would surface
    /// the secret.
    #[must_use]
    pub fn evaluate(&self, declared: &RedisPolicy) -> CheckOutcome {
        match self {
            Self::Observed {
                appendonly,
                maxmemory,
                maxmemory_policy,
            } => compare_observed(declared, *appendonly, *maxmemory, maxmemory_policy),
            Self::AuthRequired => CheckOutcome::Degraded {
                reason: "redis requires auth (NOAUTH) — policy not read".to_string(),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "CONFIG GET readable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// Compare an observed runtime policy against the declared model, collecting every
/// diverging field into a `Fail`. An unparseable declared `maxmemory` is
/// `Degraded` (a manifest error, not a runtime fault) rather than a false `Fail`.
fn compare_observed(
    declared: &RedisPolicy,
    appendonly: bool,
    maxmemory: u64,
    maxmemory_policy: &str,
) -> CheckOutcome {
    let want_bytes = match declared.maxmemory.as_deref() {
        None => 0,
        Some(human) => match normalize_maxmemory(human) {
            Some(bytes) => bytes,
            None => {
                return CheckOutcome::Degraded {
                    reason: format!("cannot normalize declared maxmemory {human:?}"),
                };
            }
        },
    };
    let want_policy = declared.maxmemory_policy.as_deref().unwrap_or("noeviction");

    let mut mismatches = Vec::new();
    if appendonly != declared.appendonly {
        mismatches.push(format!(
            "appendonly model={} runtime={appendonly}",
            declared.appendonly
        ));
    }
    if want_bytes != maxmemory {
        mismatches.push(format!(
            "maxmemory model={want_bytes}b runtime={maxmemory}b"
        ));
    }
    if want_policy != maxmemory_policy {
        mismatches.push(format!(
            "maxmemory-policy model={want_policy} runtime={maxmemory_policy}"
        ));
    }

    if mismatches.is_empty() {
        CheckOutcome::Pass
    } else {
        CheckOutcome::Fail {
            expected: policy_summary(declared),
            actual: mismatches.join("; "),
        }
    }
}

/// Normalize a redis human memory size (`4gb`, `512mb`, `0`) to a byte count,
/// matching redis's own `memtoll` suffixes: bare / `b` = 1, `k` = 1000,
/// `kb` = 1024, `m` = 1000², `mb` = 1024², `g` = 1000³, `gb` = 1024³
/// (case-insensitive). Returns `None` for an unparseable form.
fn normalize_maxmemory(human: &str) -> Option<u64> {
    let s = human.trim().to_ascii_lowercase();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (digits, suffix) = s.split_at(split);
    let value: u64 = digits.parse().ok()?;
    let multiplier: u64 = match suffix {
        "" | "b" => 1,
        "k" => 1_000,
        "kb" => 1_024,
        "m" => 1_000_000,
        "mb" => 1_024 * 1_024,
        "g" => 1_000_000_000,
        "gb" => 1_024 * 1_024 * 1_024,
        _ => return None,
    };
    value.checked_mul(multiplier)
}

/// A one-line summary of a declared policy, for the `Fail.expected` field.
fn policy_summary(declared: &RedisPolicy) -> String {
    format!(
        "appendonly={}, maxmemory={}, maxmemory-policy={}",
        declared.appendonly,
        declared.maxmemory.as_deref().unwrap_or("0"),
        declared.maxmemory_policy.as_deref().unwrap_or("noeviction"),
    )
}

/// What a cross-instance write probe observed — the R3 isolation check's
/// observation. A unique sentinel written to one instance is then looked for in a
/// second: `Isolated` (absent from the second — the two are separate stores),
/// `Leaked` (it appeared in the second — they share a store, exactly the
/// #1268 / #1270 sharing), `AuthRequired` (a `NOAUTH` the probe could not
/// satisfy), or `Unreachable` (the probe could not complete, carrying the cause).
///
/// Kept distinct from the verdict: [`classify`](CrossWriteResult::classify) maps
/// it to a [`CheckOutcome`], which keeps R3's behavioural rule a pure function,
/// testable without a redis. This is the executable form of the "three SEPARATE
/// instances" rule. See `specs/concepts/provisioning.md ## CrossWriteResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum CrossWriteResult {
    /// The sentinel written to one instance was absent from the second — the two
    /// are separate stores.
    Isolated,
    /// The sentinel appeared in the second instance — the two share a store.
    Leaked {
        /// Which instances leaked into each other.
        detail: String,
    },
    /// A server demanded auth the probe could not satisfy (`NOAUTH`).
    AuthRequired,
    /// The cross-write probe could not complete; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl CrossWriteResult {
    /// Map the observation to R3's verdict: `Isolated` → `Pass`, `Leaked` →
    /// `Fail` (the two instances share a store), `AuthRequired` → `Degraded`,
    /// `Unreachable` → `Fail` carrying the cause.
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Isolated => CheckOutcome::Pass,
            Self::Leaked { detail } => CheckOutcome::Fail {
                expected: "write isolated to one instance".to_string(),
                actual: detail.clone(),
            },
            Self::AuthRequired => CheckOutcome::Degraded {
                reason: "redis requires auth (NOAUTH)".to_string(),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "cross-write probe completes".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// What an inter-container DNS probe observed — the N1 check's observation.
/// `Resolved` carries the `address` a target container name resolved to;
/// `Unresolved` is a name that did not resolve (aardvark-dns down or the target
/// absent); `NetworkMissing` is the podman network itself being absent.
///
/// Kept distinct from the verdict: [`classify`](DnsResolution::classify) maps it
/// to a [`CheckOutcome`], which keeps N1's rule a pure function, testable without
/// podman. This is the executable form of "inter-container DNS works". See
/// `specs/concepts/provisioning.md ## DnsResolution`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum DnsResolution {
    /// The target container name resolved on the network, to `address`.
    Resolved {
        /// The address the name resolved to.
        address: String,
    },
    /// The name did not resolve — aardvark-dns down or the target absent.
    Unresolved {
        /// What went wrong.
        detail: String,
    },
    /// The podman network itself does not exist.
    NetworkMissing {
        /// What went wrong.
        detail: String,
    },
}

impl DnsResolution {
    /// Map the observation to N1's verdict: `Resolved` → `Pass`, `Unresolved` →
    /// `Fail` (the name did not resolve), `NetworkMissing` → `Fail` (the network
    /// is absent).
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Resolved { .. } => CheckOutcome::Pass,
            Self::Unresolved { detail } => CheckOutcome::Fail {
                expected: "container name resolves on the network".to_string(),
                actual: detail.clone(),
            },
            Self::NetworkMissing { detail } => CheckOutcome::Fail {
                expected: "the podman network exists".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's podman-network I/O boundary — the async port the N1 check
/// resolves a container name through. The engine owns the rule ([`run_n1`]); the
/// I/O is the adapter's (`provisioning-podman`'s `PodmanNetworkProbe`).
///
/// Distinct from the [`RedisProbe`] port (which observes a redis instance over
/// TCP): this observes name resolution on a podman network. Network and target are
/// model-injected, never hardcoded. See `specs/concepts/provisioning.md ## NetworkProbe`.
#[async_trait]
pub trait NetworkProbe {
    /// Attempt to resolve `target` (a container name) on `network` from an
    /// ephemeral container attached to it, and report what was observed.
    async fn resolve(&self, network: &str, target: &str) -> DnsResolution;
}

/// What a meili `/health` probe observed — the M1 check's observation.
/// `Available` is the search substrate reporting itself up; `Unavailable` is a
/// reached-but-unhealthy endpoint (a non-success status or unexpected body);
/// `Unreachable` is an endpoint that could not be reached.
///
/// Kept distinct from the verdict: [`classify`](MeiliHealth::classify) maps it to
/// a [`CheckOutcome`], which keeps M1's rule a pure function, testable without an
/// HTTP server. See `specs/concepts/provisioning.md ## MeiliHealth`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum MeiliHealth {
    /// The endpoint reported the search substrate is up.
    Available,
    /// Reached, but not healthy — a non-success status or an unexpected body.
    Unavailable {
        /// What was wrong.
        detail: String,
    },
    /// The endpoint could not be reached; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl MeiliHealth {
    /// Map the observation to M1's verdict: `Available` → `Pass`, `Unavailable` →
    /// `Fail` (reached but unhealthy), `Unreachable` → `Fail` (could not reach).
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Available => CheckOutcome::Pass,
            Self::Unavailable { detail } => CheckOutcome::Fail {
                expected: "meili reports the search substrate available".to_string(),
                actual: detail.clone(),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "meili /health reachable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's meili I/O boundary — the async port the M1 check reaches
/// meili through. The engine owns the rule ([`run_m1`]); the I/O is the adapter's
/// (`provisioning-podman`'s `HttpMeiliProbe`).
///
/// Distinct from the [`RedisProbe`] and [`NetworkProbe`] ports (redis TCP /
/// podman-network DNS): this observes an HTTP health endpoint. The `url` is
/// model-injected, never hardcoded. See `specs/concepts/provisioning.md ## MeiliProbe`.
#[async_trait]
pub trait MeiliProbe {
    /// Perform a `GET {url}/health` against the model-injected `url` and report
    /// what was observed.
    async fn health(&self, url: &str) -> MeiliHealth;
}

/// What a role-runner binary's `--version` read observed — the U1 check's
/// observation. `Observed` carries the runner's embedded git `sha` (parsed from
/// the single-line build-provenance JSON the runner prints on `--version`);
/// `Unreadable` is an exec that failed, returned empty / non-zero, or did not
/// parse.
///
/// Kept distinct from the verdict: [`evaluate`](RunnerProvenanceResult::evaluate)
/// compares it against the deploy `basis`, which keeps U1's rule a pure function,
/// testable without a runner binary. See
/// `specs/concepts/provisioning.md ## RunnerProvenanceResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RunnerProvenanceResult {
    /// The `--version` line parsed; `sha` is the runner's embedded git SHA.
    Observed {
        /// The runner's embedded build SHA.
        sha: String,
    },
    /// The `--version` could not be read — the exec failed, returned empty /
    /// non-zero, or did not parse as build provenance; `detail` carries the cause.
    Unreadable {
        /// What went wrong.
        detail: String,
    },
}

impl RunnerProvenanceResult {
    /// Map the observation to U1's verdict by comparing the observed SHA against
    /// the deploy `basis` (`$HEAD`): an equal SHA → `Pass`; a differing SHA →
    /// `Fail` naming basis-vs-runner (the container-SHA staleness caught at
    /// provision, before the daemon launches); `Unreadable` → `Fail`.
    #[must_use]
    pub fn evaluate(&self, basis: &str) -> CheckOutcome {
        match self {
            Self::Observed { sha } if sha == basis => CheckOutcome::Pass,
            Self::Observed { sha } => CheckOutcome::Fail {
                expected: format!("runner built at basis {basis}"),
                actual: format!("runner built at {sha}"),
            },
            Self::Unreadable { detail } => CheckOutcome::Fail {
                expected: "runner --version reports its build provenance".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's role-runner I/O boundary — the async port the U1 check
/// reads a runner binary's embedded build provenance through. The engine owns the
/// rule ([`run_u1`]); the I/O is the adapter's (`provisioning-podman`'s
/// `HostRunnerProbe`).
///
/// It reads the `{ sha, built_at, version }` contract a runner emits on
/// `--version` — `orchestrator-types`' `BuildProvenance`, already in the shared
/// kernel, so U1 needs no relocation precursor. Distinct from the other probe
/// ports (redis TCP / podman-network DNS / meili HTTP): this observes a host-side
/// runner binary's `--version`. The runner path and the basis are model-injected,
/// never hardcoded. See `specs/concepts/provisioning.md ## RunnerProbe`.
#[async_trait]
pub trait RunnerProbe {
    /// Execute `<runner> --version` and report the embedded build provenance the
    /// runner printed (or why it could not be read).
    async fn provenance(&self, runner: &str) -> RunnerProvenanceResult;
}

/// What probing the daemon's single-instance lock observed — the D1 check's
/// observation. `Free` means the exclusive lock was acquired (and released at
/// once), so no daemon holds it; `Held` means the lock was contended — a daemon
/// already holds it, carrying its PID when the lock file was readable;
/// `Unreadable` means the lock path could not be probed (an I/O error other than
/// an absent lock).
///
/// Kept distinct from the verdict: [`classify`](LockProbeResult::classify) maps
/// the observation to a `CheckOutcome`, which keeps D1's rule a pure function,
/// testable without a real flock. See
/// `specs/concepts/provisioning.md ## LockProbeResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum LockProbeResult {
    /// The exclusive lock was acquired and released — no daemon holds it.
    Free,
    /// The lock is held — a daemon is already running; `holder` is its PID when
    /// the lock file carried a readable one.
    Held {
        /// The holding process's PID, when the lock file was readable.
        holder: Option<u32>,
    },
    /// The lock path could not be probed — an I/O error other than an absent
    /// lock; `detail` carries the cause.
    Unreadable {
        /// What went wrong.
        detail: String,
    },
}

impl LockProbeResult {
    /// Map the observation to D1's verdict: `Free` → `Pass` (the pre-launch coast
    /// is clear); `Held` → `Fail` naming the holder (the #1866 double-daemon
    /// guard — a second daemon must not launch over a running one); `Unreadable`
    /// → `Fail` (the coast could not be confirmed clear).
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Free => CheckOutcome::Pass,
            Self::Held { holder } => CheckOutcome::Fail {
                expected: "instance lock free (no daemon running)".to_string(),
                actual: match holder {
                    Some(pid) => format!("instance lock held by PID {pid}"),
                    None => "instance lock held by an unidentified process".to_string(),
                },
            },
            Self::Unreadable { detail } => CheckOutcome::Fail {
                expected: "instance lock probeable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's instance-lock I/O boundary — the async port the D1 check
/// probes the daemon's single-instance lock through. The engine owns the rule
/// ([`run_d1_lock`]); the I/O is the adapter's (`provisioning-podman`'s
/// `HostLockProbe`).
///
/// `try_acquire(state_dir)` attempts the daemon's own exclusive lock in the
/// model-injected `state_dir`, releasing it immediately, and reports a
/// `LockProbeResult`. Distinct from `orchestration.md`'s `InstanceLock` — the
/// daemon's RAII guard that *holds* the lock for process lifetime: this is a
/// transient acquirability probe that conforms to the same lock-file convention
/// without holding it, and (the dependency-direction fence) cannot import the
/// daemon's guard. The `state_dir` is model-injected, never hardcoded. See
/// `specs/concepts/provisioning.md ## LockProbe`.
#[async_trait]
pub trait LockProbe {
    /// Try to acquire the daemon instance lock under `state_dir` (releasing it at
    /// once) and report whether it was free, held, or unprobeable.
    async fn try_acquire(&self, state_dir: &str) -> LockProbeResult;
}

/// What reading the running daemon's build-provenance marker observed — the D1
/// post-boot half's observation. `Observed` carries the daemon's embedded git
/// `sha` (parsed from the `BuildProvenance` record at the marker key); `Absent`
/// is no marker at all (the daemon never wrote one — it is not up, or not at this
/// basis); `Unreadable` is a read that failed or did not parse.
///
/// Kept distinct from the verdict: [`evaluate`](MarkerProbeResult::evaluate)
/// compares the observed `sha` against the deploy `basis`, which keeps D1's
/// post-boot rule a pure function, testable without a real marker. See
/// `specs/concepts/provisioning.md ## MarkerProbeResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum MarkerProbeResult {
    /// The marker parsed; `sha` is the running daemon's embedded git SHA.
    Observed {
        /// The daemon's embedded build SHA.
        sha: String,
    },
    /// No marker at the key — the daemon never wrote one (not up, or not at this
    /// basis).
    Absent,
    /// The marker could not be read — the read failed or did not parse as build
    /// provenance; `detail` carries the cause.
    Unreadable {
        /// What went wrong.
        detail: String,
    },
}

impl MarkerProbeResult {
    /// Map the observation to D1's post-boot verdict by comparing the observed SHA
    /// against the deploy `basis` (`$HEAD`): an equal SHA → `Pass`; a differing
    /// SHA → `Fail` naming basis-vs-daemon (the running daemon is not the build the
    /// redeploy staged); `Absent` → `Fail` (no daemon marker at this basis);
    /// `Unreadable` → `Fail`.
    #[must_use]
    pub fn evaluate(&self, basis: &str) -> CheckOutcome {
        match self {
            Self::Observed { sha } if sha == basis => CheckOutcome::Pass,
            Self::Observed { sha } => CheckOutcome::Fail {
                expected: format!("daemon marker at basis {basis}"),
                actual: format!("daemon marker at {sha}"),
            },
            Self::Absent => CheckOutcome::Fail {
                expected: format!("daemon build-provenance marker at basis {basis}"),
                actual: "no daemon marker (daemon not up at this basis?)".to_string(),
            },
            Self::Unreadable { detail } => CheckOutcome::Fail {
                expected: "daemon build-provenance marker readable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's daemon-marker I/O boundary — the async port the D1
/// post-boot half reads the running daemon's build-provenance marker through. The
/// engine owns the rule ([`run_d1_marker`]); the I/O is the adapter's
/// (`provisioning-podman`'s `RedisMarkerProbe`).
///
/// `marker(endpoint)` reads the daemon's marker from the model-injected redis
/// `endpoint` and reports a `MarkerProbeResult`. It reads the same
/// `{ sha, built_at, version }` `BuildProvenance` the daemon writes —
/// `orchestrator-types`' shared type at the shared `MARKER_KEY` — so D1 needs no
/// relocation precursor: the daemon's dispatch-time `check_container_sha_freshness`
/// and the engine's provision-time post-boot D1 consume the same shared marker.
/// Distinct from the `LockProbe` port (the D1 pre-launch half — a host flock) and
/// from `RunnerProbe` (U1 — a runner binary's `--version`): this reads a redis
/// key. The `endpoint` and the `basis` are model-injected, never hardcoded. A
/// port of the provisioning engine.
#[async_trait]
pub trait MarkerProbe {
    /// Read the daemon's build-provenance marker from `endpoint` and report the
    /// embedded SHA the daemon printed there (or why it could not be read).
    async fn marker(&self, endpoint: &str) -> MarkerProbeResult;
}

/// What an image-digest read observed — the I1 check's observation. `Present`
/// carries the local image's content digest (the `algorithm:hex` string an
/// `inspect` returns); `Absent` is no local image of that name; `Unreadable` is
/// an inspect that failed or returned no parseable digest.
///
/// Kept distinct from the verdict: [`evaluate`](ImageDigestResult::evaluate)
/// compares the observation against the manifest's pinned digest, which keeps
/// I1's rule a pure function, testable without podman. See
/// `specs/concepts/provisioning.md ## ImageDigestResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ImageDigestResult {
    /// The image is present locally with this content `digest`.
    Present {
        /// The observed content digest (`algorithm:hex`).
        digest: String,
    },
    /// No local image of that name.
    Absent,
    /// The digest could not be read — the inspect failed or returned no digest;
    /// `detail` carries the cause.
    Unreadable {
        /// What went wrong.
        detail: String,
    },
}

impl ImageDigestResult {
    /// Map the observation to I1's verdict by comparing against the `pinned`
    /// digest (the `algorithm:hex` string the manifest committed): a matching
    /// `Present` → `Pass`; a differing `Present` → `Fail` naming pinned-vs-actual
    /// (a rebuilt-not-committed image); `Absent` → `Fail`; `Unreadable` → `Fail`.
    #[must_use]
    pub fn evaluate(&self, pinned: &str) -> CheckOutcome {
        match self {
            Self::Present { digest } if digest == pinned => CheckOutcome::Pass,
            Self::Present { digest } => CheckOutcome::Fail {
                expected: format!("image digest {pinned}"),
                actual: format!("image digest {digest}"),
            },
            Self::Absent => CheckOutcome::Fail {
                expected: format!("image present with digest {pinned}"),
                actual: "no local image of that name".to_string(),
            },
            Self::Unreadable { detail } => CheckOutcome::Fail {
                expected: "image digest readable".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// What an in-image tool smoke-test observed — the I2 check's observation (the
/// glibc smoke-fence, RFC §5). `Linked` is the tool executing cleanly inside the
/// image (it links against the image's libc); `Failed` is a tool present but
/// unable to run (a broken / glibc-skewed build); `Unreachable` is the image
/// itself being unrunnable (absent, or the container could not start).
///
/// Kept distinct from the verdict: [`classify`](ToolSmokeResult::classify) maps it
/// to a [`CheckOutcome`], which keeps I2's rule a pure function, testable without
/// podman. This is the executable form of "a binary that cannot link there is
/// never installed" (RFC §5). See `specs/concepts/provisioning.md ## ToolSmokeResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ToolSmokeResult {
    /// The tool executed and returned cleanly inside the image.
    Linked,
    /// The tool was present but did not run — a broken / glibc-skewed build;
    /// `detail` carries the cause.
    Failed {
        /// What went wrong.
        detail: String,
    },
    /// The image could not be run at all (absent, or the container failed to
    /// start); `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl ToolSmokeResult {
    /// Map the observation to I2's verdict: `Linked` → `Pass`, `Failed` → `Fail`
    /// (the tool could not run in the image), `Unreachable` → `Fail` (the image
    /// could not be run).
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::Linked => CheckOutcome::Pass,
            Self::Failed { detail } => CheckOutcome::Fail {
                expected: "tool runs inside the image".to_string(),
                actual: detail.clone(),
            },
            Self::Unreachable { detail } => CheckOutcome::Fail {
                expected: "image runs".to_string(),
                actual: detail.clone(),
            },
        }
    }
}

/// The verify battery's built-image I/O boundary — the async port the image
/// checks read a built image through. The engine owns the rules
/// ([`run_i1`] / [`run_i2`]); the I/O is the adapter's (`provisioning-podman`'s
/// `PodmanImageProbe`).
///
/// `digest(image)` reads the local image's content digest and reports an
/// [`ImageDigestResult`]; `run_i1` then calls
/// [`ImageDigestResult::evaluate`](ImageDigestResult::evaluate) against the
/// manifest's pin. `smoke(image, tool)` executes `tool --version` *inside* the
/// image and reports a [`ToolSmokeResult`]; `run_i2` then calls
/// [`ToolSmokeResult::classify`](ToolSmokeResult::classify) — the glibc
/// smoke-fence (RFC §5). Distinct from the redis / network / meili / runner ports:
/// this observes a built container image. The image name and tool are
/// model-injected, never hardcoded. See `specs/concepts/provisioning.md ## ImageProbe`.
#[async_trait]
pub trait ImageProbe {
    /// Read the content digest of the local `image` (by name) and report what was
    /// observed.
    async fn digest(&self, image: &str) -> ImageDigestResult;

    /// Execute `tool --version` inside the `image` and report whether it linked
    /// and ran (the glibc smoke-fence).
    async fn smoke(&self, image: &str, tool: &str) -> ToolSmokeResult;
}

/// Where in a bake a failure occurred — the located phase a [`BakeOutcome::Failed`]
/// names. `Build` is the image build itself (the base pull, the package install via
/// the `PackageManager`, and the `bootstrap_commands`, run as one image build);
/// `Smoke` is the post-bake `--version` smoke-fence finding a tool that does not
/// link / run inside the produced image (the glibc trap — the I2 check reused at
/// bake time); `Mint` is the image building and smoking clean but its content
/// digest being unreadable or malformed. A closed enum, never a `String` (dialect)
/// — the typed stage is what makes a bake failure a *located* state. The in-image
/// binary-compile joins as a further stage when it lands. See
/// `specs/concepts/provisioning.md ## BakeStage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum BakeStage {
    /// The image build — base pull, package install, and bootstrap commands.
    Build,
    /// The post-bake `--version` smoke-fence (the glibc trap, = the I2 check).
    Smoke,
    /// Reading and minting the produced image's content digest.
    Mint,
}

/// What one bake produced — the rich result of converging a single `ImageManifest`
/// into a built, pinned image (RFC §5). `Baked` is the image built, smoke-passed,
/// and a content `Digest` minted (the value committed back to the manifest's
/// `produces`); `Failed` is the bake stopping at a named [`BakeStage`], carrying the
/// cause. A rich enum, never a `bool` (dialect): the `Failed` `stage` is what makes
/// a bake failure a typed, *located* state rather than an opaque non-zero exit. A
/// value object of the provisioning engine; the [`Baker`] port returns it. See
/// `specs/concepts/provisioning.md ## BakeOutcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum BakeOutcome {
    /// The image built, passed the smoke-fence, and its content `Digest` was minted.
    Baked {
        /// The minted content digest — the value committed back to the manifest.
        digest: Digest,
    },
    /// The bake stopped at `stage`; `detail` carries the cause.
    Failed {
        /// Where the bake stopped.
        stage: BakeStage,
        /// What went wrong.
        detail: String,
    },
}

/// The Image-layer bake mechanism — the async port that converges one declared
/// `ImageManifest` into a built, pinned image (RFC §5): it builds from the `base`,
/// installs `packages` via the `package_manager`, runs the `bootstrap_commands`,
/// runs the post-bake `--version` smoke-fence (the I2 check, reused at bake time to
/// refuse a bad build), and mints the produced content `Digest` — reporting a
/// [`BakeOutcome`].
///
/// Distinct from the (forthcoming) `Provisioner` reconcile port: `Provisioner`
/// converges the *durable substrate* (the redis trio, network, meili — the Provision
/// layer); `Baker` converges an *image-class* (the Image layer). Different lifecycle
/// layer and cadence (an image-version bump vs continuous plumbing convergence), so
/// a distinct port — not a `Provisioner` method. The bake I/O is the adapter's
/// (`provisioning-podman`'s `PodmanBaker`); the engine owns the `BakeOutcome` /
/// `BakeStage` contract. See `specs/concepts/provisioning.md ## Baker`.
#[async_trait]
pub trait Baker {
    /// Bake the image-class declared by `manifest` and report the [`BakeOutcome`].
    async fn bake(&self, manifest: &ImageManifest) -> BakeOutcome;
}

/// What one substrate-resource reconcile produced — the result of converging a
/// declared resource toward its desired state (the Provision layer, RFC §6 step 6).
/// `Created` is the resource being absent and now brought into existence;
/// `AlreadyConverged` is it already matching the declared state (no action needed —
/// the idempotent case); `Failed` is the converge not completing, carrying the
/// cause. A rich enum, never a `bool` (dialect): "did it converge" alone loses the
/// created-vs-already distinction an operator needs, and a failure is a located,
/// typed state rather than an opaque error. The mutating mirror of the verify
/// battery's `CheckOutcome` (which *observes*; this *converges*). A value object of
/// the provisioning engine. See `specs/concepts/provisioning.md ## ConvergeOutcome`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ConvergeOutcome {
    /// The resource was absent and has been created.
    Created,
    /// The resource already matched the declared desired state — no action taken.
    AlreadyConverged,
    /// The reconcile did not complete; `detail` carries the cause.
    Failed {
        /// What went wrong.
        detail: String,
    },
}

/// The substrate-convergence port — reconciles the durable substrate toward a
/// declared `SubstrateSpec` (RFC §3.7 / §6 step 6: the `provisioning up` side, the
/// mirror of the verify battery). It expresses *declare + reconcile-to-declared*,
/// not a hand-rolled control loop — continuous plumbing convergence is delegated to
/// the executor backend (RFC §3.4 three planes); this brings each declared resource
/// into existence at bootstrap / redeploy. Each method reconciles one resource and
/// reports a [`ConvergeOutcome`]; the convergence is idempotent (re-running a
/// converged resource yields `AlreadyConverged`). `ensure_network` brings the
/// declared podman network into existence. The reconcile I/O is the adapter's
/// (`provisioning-podman`'s `PodmanProvisioner`); the engine owns the
/// `ConvergeOutcome` contract. **Distinct from `Baker`** (which converges an
/// *image-class*, the Image layer) and from the verify ports (which *observe*, never
/// mutate). A port of the provisioning engine. See
/// `specs/concepts/provisioning.md ## Provisioner`.
#[async_trait]
pub trait Provisioner {
    /// Bring the declared podman `network` into existence, reporting whether it was
    /// created, already converged, or failed.
    async fn ensure_network(&self, network: &NetworkSpec) -> ConvergeOutcome;

    /// Bring the declared Meilisearch container into existence on `network`,
    /// reporting whether it was created, already converged (present — and restarted
    /// if stopped, the #1417 guard), or failed.
    async fn ensure_meili(&self, meili: &MeiliManifest, network: &str) -> ConvergeOutcome;

    /// Bring one declared redis `instance` (run from `image`) into existence on
    /// `network` with its `policy`'s durability / eviction flags — `password` is the
    /// resolved auth secret as a [`RedactedPassword`] token (never a bare value —
    /// RFC §6.1), required when the instance's policy demands auth (it is never
    /// carried in the model). Reports created / already-converged (present —
    /// restarted if stopped) / failed. Each of the three instances is reconciled
    /// separately, preserving their pairwise separation (#1268 / #1270).
    async fn ensure_redis(
        &self,
        instance: &RedisInstance,
        image: &ImageRef,
        network: &str,
        password: Option<&RedactedPassword>,
    ) -> ConvergeOutcome;
}
