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

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
