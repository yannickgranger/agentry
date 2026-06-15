//! Map a `ProvisionVerdict` to the standalone verify CLI's two outputs: a
//! human-readable per-check report and a process exit code. Both are pure
//! functions over the engine's verdict types, kept out of `main` so they are
//! unit-testable without a process or real infrastructure.

use provisioning::{CheckOutcome, ProvisionVerdict};

/// The exit code for a verify run, per RFC §6 step 7: a `Fail` aggregate is the
/// hard gate that ABORTS the daemon launch, so it maps to a non-zero code (`1`);
/// `Pass` and `Degraded` do not block (the graceful-degrade path — `NOAUTH`, the
/// DNS-only sccache instance, a missing pass-file — is a typed state, not a
/// launch blocker), so both map to `0`.
#[must_use]
pub fn exit_code(verdict: &ProvisionVerdict) -> u8 {
    match verdict.outcome() {
        CheckOutcome::Fail { .. } => 1,
        CheckOutcome::Pass | CheckOutcome::Degraded { .. } => 0,
    }
}

/// Render a verify run as a human-readable report: one line per check (its id and
/// outcome), then the derived aggregate verdict. The aggregate is computed via
/// `ProvisionVerdict::outcome`, so it can never drift from the checks above it.
#[must_use]
pub fn render(verdict: &ProvisionVerdict) -> String {
    let mut out = String::new();
    for check in &verdict.checks {
        out.push_str(&format!(
            "{:<24} {}\n",
            check.id,
            render_outcome(&check.outcome)
        ));
    }
    out.push_str(&format!(
        "\nverdict: {}\n",
        render_outcome(&verdict.outcome())
    ));
    out
}

/// One outcome as a single report line fragment, naming the cause for the two
/// non-clean variants.
fn render_outcome(outcome: &CheckOutcome) -> String {
    match outcome {
        CheckOutcome::Pass => "PASS".to_string(),
        CheckOutcome::Fail { expected, actual } => {
            format!("FAIL (expected {expected}; got {actual})")
        }
        CheckOutcome::Degraded { reason } => format!("DEGRADED ({reason})"),
    }
}
