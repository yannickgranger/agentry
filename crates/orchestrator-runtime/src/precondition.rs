//! Precondition-policy cluster: evaluate role preconditions against the
//! brief payload and synthesise synthetic `RoleDone` events for skipped
//! roles (issue #1000, issue #1193).
//!
//! Moved from `daemon.rs` per RFC-daemon-marker-promotion ## Landing sequence
//! ### Step 1.5.

use orchestrator_infra::{redis_io, Result};
use orchestrator_types::lifecycle::BriefEvent;
use orchestrator_types::team::NodeId;
use orchestrator_types::{AgentRole, Brief, BriefId, EventVerdict, RoleRef};
use redis::aio::ConnectionManager;

/// Agent-id stamped onto synthetic `RoleDone(Shipped)` events the daemon
/// emits for roles skipped via `RolePrecondition` evaluation at ready-set
/// time (issue #1000). Distinct from `cli_decide::AUTONOMOUS_AGENT_ID` so
/// dashboards and audit can tell a captain-policy synthesis apart from a
/// precondition-policy synthesis.
pub const PRECONDITION_POLICY_AGENT_ID: &str = "precondition-policy";

/// The synthesised `cause` string carried on the `DoneReason` of every
/// precondition-skip `RoleDone` event. Downstream observability filters
/// on this verbatim; do NOT rename without coordinating a dashboard
/// migration.
pub const PRECONDITION_UNSATISFIED_CAUSE: &str = "precondition_unsatisfied";

/// Split a ready-set into `(runnable, precondition_skipped)` based on
/// each role's `precondition` field evaluated against `brief.payload`.
/// Fetches each role's `AgentRole` record from Redis to read its
/// declared precondition; on fetch failure the role goes into
/// `runnable` (fail-open — don't drop a role because we can't read its
/// optional precondition).
///
/// Returns two `Vec<RoleRef>` aligned by their position in `ready`:
/// `runnable` keeps the original DAG-induced ordering; `skipped` is
/// the complement.
///
/// `pub(crate)` so the peer test in
/// `crates/orchestrator-runtime/tests/precondition_partition_test.rs`
/// can pin the partition behaviour against synthetic role records.
pub(crate) async fn partition_by_precondition(
    conn: &mut ConnectionManager,
    brief: &Brief,
    ready: &[RoleRef],
) -> Result<(Vec<RoleRef>, Vec<PreconditionSkip>)> {
    let mut runnable = Vec::with_capacity(ready.len());
    let mut skipped: Vec<PreconditionSkip> = Vec::new();
    for role_ref in ready {
        let role = match redis_io::fetch_role(conn, &role_ref.name, role_ref.version).await {
            Ok(r) => r,
            Err(e) => {
                // Fail-open: a transient fetch failure on a role with an
                // optional precondition must not drop the role from
                // dispatch. The downstream `prepare_runs` will re-attempt
                // the same fetch and surface its own error if persistent.
                tracing::warn!(
                    brief = %brief.id,
                    role = %role_ref.name,
                    error = %e,
                    "partition_by_precondition: fetch_role failed; routing to runnable (fail-open)"
                );
                runnable.push(role_ref.clone());
                continue;
            }
        };
        if precondition_runnable(&role, brief) {
            runnable.push(role_ref.clone());
        } else {
            // role.precondition is `Some(...)` (the only way
            // precondition_runnable returns false). Extract the
            // unsatisfied pointer for the downstream Blocker finding
            // so the operator-visible diagnostic names the missing
            // payload path (issue #1193).
            let pointer = match role.precondition.as_ref() {
                Some(orchestrator_types::RolePrecondition::RequiresBundlePath { ptr }) => {
                    ptr.clone()
                }
                None => String::new(),
            };
            skipped.push(PreconditionSkip {
                role_ref: role_ref.clone(),
                pointer,
            });
        }
    }
    Ok((runnable, skipped))
}

/// One precondition-skipped role surfaced by [`partition_by_precondition`]
/// (issue #1193). Carries the unsatisfied pointer alongside the role so
/// the downstream `synthesize_precondition_skip` can attach a Blocker
/// finding naming the missing `brief.payload` path.
///
/// `pub` (not `pub(crate)`) so the peer test in
/// `tests/precondition_partition_test.rs` can pin the struct shape — the
/// captain-side preflight `## PreconditionPreflight` (issue #1192) lives
/// in a sibling module and the two surfaces stay in lockstep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreconditionSkip {
    pub role_ref: RoleRef,
    /// JSON pointer (e.g. `/acceptance_criteria`) that the role's
    /// `RolePrecondition::RequiresBundlePath` expected to resolve. Empty
    /// when the role somehow had `Some(precondition)` but a variant the
    /// extraction couldn't match — defensive fallback that should never
    /// trigger in practice while `RolePrecondition` has only the
    /// `RequiresBundlePath` variant.
    pub pointer: String,
}

/// Pure predicate: `true` iff the role should be spawned. `false` iff
/// the role has a `Some(RolePrecondition)` field that is unsatisfied
/// against `brief.payload`. The `None` case (no declared precondition)
/// is trivially `true` — preserves pre-#1000 behaviour.
///
/// `pub` so the peer test in
/// `crates/orchestrator-runtime/tests/precondition_partition_test.rs`
/// can pin the truth table without constructing a Redis fixture —
/// mirrors the spawner-detach `should_detach_finalize` peer-test
/// promotion (issue #999, spawner.rs).
#[must_use]
pub fn precondition_runnable(role: &AgentRole, brief: &Brief) -> bool {
    match role.precondition.as_ref() {
        None => true,
        Some(p) => p.is_satisfied(&brief.payload),
    }
}

/// Synthesize a `BriefEvent::RoleDone` for each precondition-skipped
/// role and push it onto the brief's trace stream via
/// `cli_decide::push_decide_event`, attributing the agent to
/// `PRECONDITION_POLICY_AGENT_ID`. The lifecycle projector consumes
/// the payload's `kind` discriminator (see
/// `lifecycle_ports.rs:translate_event_payload`) and yields the
/// `RoleDone` straight to the FSM.
///
/// Verdict shape: `ReworkNeeded` with a single Blocker finding naming
/// the unsatisfied precondition pointer. Pre-issue-#1193 this was
/// `Shipped` with no findings, which silently bypassed the
/// adversarial-verification fan-out and let malformed briefs reach
/// `shipper-agentry` without any ac-verifier ever firing. The new
/// shape lets the FSM treat the elide as a real rework signal — the
/// brief retries up to topology `max_retries` and then terminates
/// `Failed` with the Blocker in the trace stream.
///
/// Issue #1000 (the original elision) remains the cost story (saves
/// the ~25 s per-container start), and the runtime degrade-to-shipped
/// path inside the role binary (e.g. `ac_verifier_runner.rs:91-104`)
/// remains as the architectural backstop. The verdict change here is
/// strictly about how the daemon surfaces the elide to the FSM and
/// the operator — not about whether the elide happens.
///
/// Errors on the first `push_decide_event` failure (short-circuit
/// semantics — a Redis failure here cannot be silently dropped or the
/// FSM will hang on a role that is neither dispatched nor declared
/// done).
pub(crate) async fn synthesize_precondition_skip(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    skipped: &[PreconditionSkip],
) -> Result<()> {
    for skip in skipped {
        let finding = build_precondition_skip_finding(&skip.role_ref.name.0, &skip.pointer);
        let event = BriefEvent::RoleDone {
            node_id: NodeId(skip.role_ref.name.0.clone()),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![finding],
            run_data: None,
        };
        crate::cli_decide::push_decide_event(
            conn,
            brief_id.0.as_str(),
            &event,
            PRECONDITION_POLICY_AGENT_ID,
        )
        .await?;
        tracing::info!(
            brief = %brief_id,
            role = %skip.role_ref.name,
            pointer = %skip.pointer,
            cause = PRECONDITION_UNSATISFIED_CAUSE,
            "synthesised RoleDone(ReworkNeeded) with Blocker — precondition unsatisfied, spawn elided"
        );
    }
    Ok(())
}

/// Build the Blocker `ReviewFinding` attached to a synthetic
/// precondition-skip `RoleDone` event (issue #1193). Carries the role
/// name + missing JSON pointer in `message`, locks the wire-form
/// `category = "precondition_unsatisfied"` so downstream observability
/// filters (dashboards, log-grep, classifiers) keep working verbatim
/// alongside the `tracing::info!` line, and emits a `requirements`
/// bullet naming the missing payload path so a rework-driven coder
/// (or operator re-dispatch) has a structured pointer to act on.
///
/// `pub` so the peer test in
/// `tests/precondition_partition_test.rs` can pin the wire-form fields
/// — `category`, `severity`, and the `requirements` bullet shape are
/// the operator-visible surface that issue #1193's acceptance criteria
/// reference.
#[must_use]
pub fn build_precondition_skip_finding(
    role_name: &str,
    pointer: &str,
) -> orchestrator_types::ReviewFinding {
    use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};
    let message = format!(
        "role '{role_name}' precondition unsatisfied: brief.payload is missing required path '{pointer}'. The daemon elided the spawn; the FSM treats this as ReworkNeeded so the brief does NOT silently ship through an empty verification fan-out (issue #1193)."
    );
    let requirement =
        format!("populate brief.payload{pointer} (non-null, non-empty) before re-dispatching");
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: PRECONDITION_POLICY_AGENT_ID.to_string(),
            rule: Some("requires_bundle_path".to_string()),
        },
        category: PRECONDITION_UNSATISFIED_CAUSE.to_string(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: vec![requirement],
    }
}
