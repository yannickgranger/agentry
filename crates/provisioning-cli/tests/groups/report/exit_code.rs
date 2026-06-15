//! `exit_code` / `render`: the standalone verify CLI's pure verdict→exit-code and
//! verdict→report mappings. RFC §6 step 7 is the contract under test — a `Fail`
//! aggregate aborts (non-zero), `Pass` / `Degraded` do not. No I/O, no infra. See
//! specs/concepts/provisioning.md ## ProvisionVerdict.

use provisioning::{CheckOutcome, ProvisionCheck, ProvisionVerdict};
use provisioning_cli::{exit_code, render};

fn check(id: &str, outcome: CheckOutcome) -> ProvisionCheck {
    ProvisionCheck {
        id: id.to_string(),
        outcome,
    }
}

#[test]
fn pass_aggregate_exits_zero() {
    let verdict = ProvisionVerdict {
        checks: vec![check("R1:test", CheckOutcome::Pass)],
    };
    assert_eq!(verdict.outcome(), CheckOutcome::Pass);
    assert_eq!(exit_code(&verdict), 0);
}

#[test]
fn degraded_aggregate_does_not_abort() {
    // The DNS-only sccache instance degrades host-side; that is a typed
    // graceful-degrade state, not a launch blocker (RFC §6 step 10).
    let verdict = ProvisionVerdict {
        checks: vec![
            check("R1:test", CheckOutcome::Pass),
            check(
                "R1:sccache",
                CheckOutcome::Degraded {
                    reason: "DNS-only (no host port)".to_string(),
                },
            ),
        ],
    };
    assert!(matches!(verdict.outcome(), CheckOutcome::Degraded { .. }));
    assert_eq!(exit_code(&verdict), 0);
}

#[test]
fn fail_aggregate_aborts_with_nonzero() {
    // RFC §6 step 7: a Fail is the hard gate — daemon launch ABORTS.
    let verdict = ProvisionVerdict {
        checks: vec![
            check("R1:state", CheckOutcome::Pass),
            check(
                "R2:test",
                CheckOutcome::Fail {
                    expected: "appendonly no".to_string(),
                    actual: "appendonly yes".to_string(),
                },
            ),
        ],
    };
    assert!(matches!(verdict.outcome(), CheckOutcome::Fail { .. }));
    assert_eq!(exit_code(&verdict), 1);
}

#[test]
fn render_lists_every_check_and_the_aggregate() {
    let verdict = ProvisionVerdict {
        checks: vec![
            check("R1:test", CheckOutcome::Pass),
            check(
                "M1",
                CheckOutcome::Fail {
                    expected: "meili /health available".to_string(),
                    actual: "503".to_string(),
                },
            ),
            check(
                "R1:sccache",
                CheckOutcome::Degraded {
                    reason: "DNS-only".to_string(),
                },
            ),
        ],
    };
    let out = render(&verdict);
    assert!(out.contains("R1:test"), "{out}");
    assert!(out.contains("PASS"), "{out}");
    assert!(out.contains("M1"), "{out}");
    assert!(out.contains("FAIL"), "{out}");
    assert!(out.contains("meili /health available"), "{out}");
    assert!(out.contains("R1:sccache"), "{out}");
    assert!(out.contains("DEGRADED"), "{out}");
    // The aggregate line is present and reflects the Fail (any Fail → Fail).
    assert!(out.contains("verdict: FAIL"), "{out}");
}
