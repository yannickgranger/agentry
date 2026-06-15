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
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod r1;
pub use r1::run_r1;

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
/// The `RedisProbe` port that yields this and the redis adapter that implements
/// it land with the running check. See
/// `specs/concepts/provisioning.md ## RedisProbeResult`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RedisProbeResult {
    /// The SET / GET / DEL cycle completed and the value matched.
    RoundTripped,
    /// The server demanded auth the probe could not satisfy (`NOAUTH`).
    AuthRequired,
    /// The round-trip could not complete — connect refused, timeout, or a value
    /// mismatch; `detail` carries the cause.
    Unreachable {
        /// What went wrong.
        detail: String,
    },
}

impl RedisProbeResult {
    /// Map the observation to R1's check verdict: `RoundTripped` → `Pass`,
    /// `AuthRequired` → `Degraded` (per R1's `NOAUTH → Degraded`),
    /// `Unreachable` → `Fail` carrying the cause.
    #[must_use]
    pub fn classify(&self) -> CheckOutcome {
        match self {
            Self::RoundTripped => CheckOutcome::Pass,
            Self::AuthRequired => CheckOutcome::Degraded {
                reason: "redis requires auth (NOAUTH)".to_string(),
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
        let failed = self.ids_where(|o| matches!(o, CheckOutcome::Fail { .. }));
        if !failed.is_empty() {
            return CheckOutcome::Fail {
                expected: "all checks pass".to_string(),
                actual: format!("failed: {}", failed.join(", ")),
            };
        }
        let degraded = self.ids_where(|o| matches!(o, CheckOutcome::Degraded { .. }));
        if !degraded.is_empty() {
            return CheckOutcome::Degraded {
                reason: format!("degraded: {}", degraded.join(", ")),
            };
        }
        CheckOutcome::Pass
    }

    /// Ids of the checks whose outcome matches `pred`, in declared order.
    fn ids_where(&self, pred: impl Fn(&CheckOutcome) -> bool) -> Vec<&str> {
        self.checks
            .iter()
            .filter(|c| pred(&c.outcome))
            .map(|c| c.id.as_str())
            .collect()
    }
}

/// The verify battery's redis I/O boundary — the async port the redis checks
/// reach an instance through. The engine owns the rule ([`run_r1`]); the I/O is
/// the adapter's (`provisioning-podman`'s `RedisRoundTripProbe`).
///
/// Distinct from the `Provisioner` port (which converges the substrate toward a
/// `SubstrateSpec`): this only *observes*. Endpoints are model-injected, never
/// hardcoded-localhost. See `specs/concepts/provisioning.md ## RedisProbe`.
#[async_trait]
pub trait RedisProbe {
    /// Perform a SET / GET / DEL of a sentinel key against `endpoint` and report
    /// what was observed.
    async fn round_trip(&self, endpoint: &str) -> RedisProbeResult;
}
