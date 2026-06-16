//! Map a bake run to the `provisioning bake` CLI's two outputs: a human-readable
//! per-image-class report and a process exit code. Both are pure functions over the
//! engine's `BakeOutcome` (paired with the declared `ImageManifest`s for their
//! produced names), kept out of `main` so they are unit-testable without a process
//! or real podman.

use provisioning::BakeOutcome;
use provisioning_model::ImageManifest;

/// The exit code for a bake run: any `Failed` bake is the hard gate (a class did not
/// build / smoke / mint), so it maps to a non-zero code (`1`); an all-`Baked` run —
/// or an empty image set, nothing to bake — maps to `0`.
#[must_use]
pub fn bake_exit_code(outcomes: &[BakeOutcome]) -> u8 {
    u8::from(
        outcomes
            .iter()
            .any(|o| matches!(o, BakeOutcome::Failed { .. })),
    )
}

/// Render a bake run as a human-readable report: one line per declared image-class
/// (its produced name and the bake outcome), then a summary count. `images` and
/// `outcomes` are index-aligned (the `run_bake_all` order).
#[must_use]
pub fn render_bake(images: &[ImageManifest], outcomes: &[BakeOutcome]) -> String {
    let mut out = String::new();
    let mut baked = 0;
    let mut failed = 0;
    for (image, outcome) in images.iter().zip(outcomes) {
        out.push_str(&format!(
            "{:<28} {}\n",
            image.produces.name(),
            render_outcome(outcome)
        ));
        match outcome {
            BakeOutcome::Baked { .. } => baked += 1,
            BakeOutcome::Failed { .. } => failed += 1,
        }
    }
    out.push_str(&format!("\nbake: {baked} baked, {failed} failed\n"));
    out
}

/// One bake outcome as a single report-line fragment, naming the located stage for
/// a failure.
fn render_outcome(outcome: &BakeOutcome) -> String {
    match outcome {
        BakeOutcome::Baked { digest } => format!("BAKED {digest}"),
        BakeOutcome::Failed { stage, detail } => format!("FAILED at {stage:?} ({detail})"),
    }
}
