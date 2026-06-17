//! Map a `provisioning up` run to the CLI's two outputs: a human-readable
//! per-reconcile report and a process exit code. Both are pure functions over the
//! labelled `ConvergeOutcome`s `converge_substrate` returns, kept out of `main` so
//! they are unit-testable without a process or real podman.

use provisioning::ConvergeOutcome;

/// The exit code for an up run: any `Failed` reconcile is the hard gate (a resource
/// did not converge), so it maps to a non-zero code (`1`); an all-converged run —
/// every resource `Created` or `AlreadyConverged` — maps to `0`.
#[must_use]
pub fn converge_exit_code(reconciles: &[(String, ConvergeOutcome)]) -> u8 {
    u8::from(
        reconciles
            .iter()
            .any(|(_, outcome)| matches!(outcome, ConvergeOutcome::Failed { .. })),
    )
}

/// Render an up run as a human-readable report: one line per reconcile (its label
/// and outcome, in run order), then a summary count.
#[must_use]
pub fn render_converge(reconciles: &[(String, ConvergeOutcome)]) -> String {
    let mut out = String::new();
    let mut created = 0;
    let mut converged = 0;
    let mut failed = 0;
    for (label, outcome) in reconciles {
        out.push_str(&format!("{label:<28} {}\n", render_outcome(outcome)));
        match outcome {
            ConvergeOutcome::Created => created += 1,
            ConvergeOutcome::AlreadyConverged => converged += 1,
            ConvergeOutcome::Failed { .. } => failed += 1,
        }
    }
    out.push_str(&format!(
        "\nup: {created} created, {converged} already converged, {failed} failed\n"
    ));
    out
}

/// One reconcile outcome as a single report-line fragment.
fn render_outcome(outcome: &ConvergeOutcome) -> String {
    match outcome {
        ConvergeOutcome::Created => "CREATED".to_string(),
        ConvergeOutcome::AlreadyConverged => "ALREADY CONVERGED".to_string(),
        ConvergeOutcome::Failed { detail } => format!("FAILED ({detail})"),
    }
}
