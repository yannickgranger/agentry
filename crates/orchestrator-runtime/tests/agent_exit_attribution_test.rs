//! Outcome-seam observability — the explicit failure-zone data point.
//!
//! `AgentExitAttribution` decodes a container that exited carrying no
//! terminal `done` event into a NAMED, operator-legible cause. This is the
//! RED→GREEN proof that the seam emits an explicit data point with a clear
//! message, replacing the opaque `agent exited without done event
//! (code=137)` that collapsed OOM / reaper-kill / dev-down sweep / manual
//! stop / genuine crash into one string and made the 2026-05-27..29
//! external-kill incidents read as "random instability".
//!
//! Peer test: `AgentExitAttribution` is `pub` in `spawner.rs` (the arch ban
//! on inline `#[cfg(test)]` in `src/` forces the classifier out to a pub
//! type; it carries the `spawner.md ## AgentExitAttribution` spec heading).

use orchestrator_runtime::spawner::AgentExitAttribution;

#[test]
fn sigkill_137_is_external_signalled_kill() {
    // 137 = 128 + 9 (SIGKILL): the OOM-killer / reaper / redeploy sweep code.
    assert_eq!(
        AgentExitAttribution::classify(Some(137)),
        AgentExitAttribution::Signalled { signal: 9 }
    );
}

#[test]
fn sigterm_143_is_signalled_15() {
    // 143 = 128 + 15 (SIGTERM): a graceful external stop.
    assert_eq!(
        AgentExitAttribution::classify(Some(143)),
        AgentExitAttribution::Signalled { signal: 15 }
    );
}

#[test]
fn self_exit_nonsignal_code_is_self_exit() {
    assert_eq!(
        AgentExitAttribution::classify(Some(1)),
        AgentExitAttribution::SelfExit { code: 1 }
    );
}

#[test]
fn boundary_128_is_self_exit_not_signal_zero() {
    // 128 is the lower *exclusive* bound — not a signalled death.
    assert_eq!(
        AgentExitAttribution::classify(Some(128)),
        AgentExitAttribution::SelfExit { code: 128 }
    );
}

#[test]
fn boundary_192_signalled_193_self_exit() {
    // Signal range is 1..=64 → exit 129..=192. 193 is past it.
    assert_eq!(
        AgentExitAttribution::classify(Some(192)),
        AgentExitAttribution::Signalled { signal: 64 }
    );
    assert_eq!(
        AgentExitAttribution::classify(Some(193)),
        AgentExitAttribution::SelfExit { code: 193 }
    );
}

#[test]
fn no_exit_code_is_unknown() {
    assert_eq!(
        AgentExitAttribution::classify(None),
        AgentExitAttribution::Unknown
    );
}

#[test]
fn signalled_reason_names_external_kill_zone_clearly() {
    let r = AgentExitAttribution::classify(Some(137)).reason();
    assert!(r.contains("signal 9"), "reason must name the signal: {r}");
    assert!(r.contains("137"), "reason must include the exit code: {r}");
    assert!(
        r.contains("not a spawner-initiated stop"),
        "reason must state this is NOT a spawner stop: {r}"
    );
    let lower = r.to_lowercase();
    assert!(
        lower.contains("reaper"),
        "reason must enumerate the reaper: {r}"
    );
    assert!(
        lower.contains("oom"),
        "reason must enumerate the OOM-killer: {r}"
    );
    assert!(
        !r.contains("code=Some") && !r.contains("code={"),
        "reason must NOT regress to the opaque `code=` string: {r}"
    );
}

#[test]
fn self_exit_reason_distinguishes_from_signalled() {
    let r = AgentExitAttribution::classify(Some(1)).reason();
    assert!(r.contains("self-exit"), "reason must say self-exit: {r}");
    assert!(
        r.contains("not signalled"),
        "reason must contrast with signalled: {r}"
    );
}

#[test]
fn unknown_reason_states_no_exit_code() {
    let r = AgentExitAttribution::Unknown.reason();
    assert!(
        r.to_lowercase().contains("no exit code"),
        "Unknown reason must state no exit code was captured: {r}"
    );
}
