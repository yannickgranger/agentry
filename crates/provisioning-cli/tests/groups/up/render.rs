//! `render_converge` / `converge_exit_code`: the `provisioning up` CLI's pure
//! report-rendering and exit-code mapping. No I/O, no podman — any `Failed`
//! reconcile is the hard gate (non-zero), an all-converged run is `0`. See
//! specs/concepts/provisioning.md ## Provisioner.

use provisioning::ConvergeOutcome;
use provisioning_cli::{converge_exit_code, render_converge};

fn reconciles() -> Vec<(String, ConvergeOutcome)> {
    vec![
        ("network".to_string(), ConvergeOutcome::Created),
        (
            "redis:agentry-dev-redis".to_string(),
            ConvergeOutcome::AlreadyConverged,
        ),
        (
            "meili".to_string(),
            ConvergeOutcome::Failed {
                detail: "podman run failed".to_string(),
            },
        ),
    ]
}

#[test]
fn render_lists_each_reconcile_with_its_outcome_and_a_summary() {
    let report = render_converge(&reconciles());
    assert!(report.contains("network"), "{report}");
    assert!(report.contains("CREATED"), "{report}");
    assert!(report.contains("redis:agentry-dev-redis"), "{report}");
    assert!(report.contains("ALREADY CONVERGED"), "{report}");
    assert!(report.contains("meili"), "{report}");
    assert!(report.contains("FAILED (podman run failed)"), "{report}");
    assert!(
        report.contains("1 created, 1 already converged, 1 failed"),
        "{report}"
    );
}

#[test]
fn exit_code_is_nonzero_iff_any_reconcile_failed() {
    assert_eq!(converge_exit_code(&reconciles()), 1);
    assert_eq!(
        converge_exit_code(&[
            ("network".to_string(), ConvergeOutcome::Created),
            ("meili".to_string(), ConvergeOutcome::AlreadyConverged),
        ]),
        0
    );
    assert_eq!(converge_exit_code(&[]), 0);
}
