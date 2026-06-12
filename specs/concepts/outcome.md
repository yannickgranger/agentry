# Outcome

The bounded context that owns *the orchestrator's persisted conclusion about
a brief*. A `Verdict` here is the final record the daemon writes to
`agentry:verdicts` after the team finishes — it is what external systems
(dashboards, webhooks, chain triggers) observe. Distinct from
`agent_contract::EventVerdict`, which is the agent's self-report, and
from `lessons::Lesson`, which folds patterns across N briefs (a
Verdict is one brief's terminal record, a Lesson is the cross-brief
pattern extracted from many such records).

## VerdictKind

The closed set of possible team outcomes: shipped, failed, escalated,
permit-violation, budget-exceeded, aborted, rejected, rework-needed. The
dashboard and the chain-trigger logic switch on this kind; external
consumers treat it as the brief's published result.

The verdict *kind* is a role-level primitive: every role emits one
verdict. The daemon composes per-role verdicts into a team-level
outcome; a team of three roles where the middle role emits
`ReworkNeeded` and the coder then emits `Shipped` on rework still
resolves the team as `Shipped` from the outside view.

## Verdict

The full verdict record: brief id, kind, timestamp, trace stream reference,
optional human-readable reason. Written to `agentry:verdicts` as an XADD
entry and to the dashboard's SSE feed.

The daemon maintains a `Delivery` projection at `agentry:delivery:<brief_id>` (Redis hash) plus an append-only attempts list at `agentry:delivery:<brief_id>:attempts`, derived from trace events. Hash carries pr_number, pr_url, branch, head_sha, ci_state, merged. Attempts list captures ci_poll, merge_attempt, and rework entries. Untyped Redis access; no pub types.

**Conformist callers via `TraceWriter` (RFC v4 step 5).** The spawner,
daemon, and lifecycle driver are conformist callers of `delivery::record`
via the `brief_state_stream.md ## TraceWriter` port — the trace-and-delivery
compound side-effect lives behind one writer call so a caller cannot
drift to writing the trace without the delivery projection. The fusion
is structural (single trait method) rather than prose-enforced. The
delivery projection itself remains best-effort (a transient delivery
failure does not crash a brief in flight) while the trace XADD remains
load-bearing (failure short-circuits via `?`).

## OutcomeProcessing

The three-way control-flow discriminant inside `handle_brief`'s outer
loop — the result of one batch of role outcomes after classification.
`Classified` carries the partitioned `shipped_in_batch` / `reworks` /
`failures` vecs the rework-dispatch and terminal-state phases consume.
`F6YieldedToFsmAdvance` and `F6CaptainRejected` are the two terminals
of the F6 (`cause:self_review_disagreed`) escalation arm — the outer
loop either `continue 'outer` (yielded) or `return Ok(VerdictKind::Failed)`
(captain-rejected).

Distinct from `Verdict` (the brief's terminal persisted record written
to `agentry:verdicts`) and from `VerdictKind` (the closed set of
possible terminal kinds). `OutcomeProcessing` is an in-flight
daemon-side control-flow type — it lives only inside one iteration of
`handle_brief`'s outer loop, never persisted.

Implemented by `outcome_processing::OutcomeProcessing` (pub enum) and
constructed by `outcome_processing::process_outcomes` (pub(crate) async fn).

## ReworkRoute

The cause-routed classification of a single `ReworkNeeded` role verdict
inside `process_outcomes` — a `ReworkNeeded` is not one thing. The
ci-watcher emits it for a code-red CI result (a genuine, budget-consuming
coder rework: `Rework`), for a poll window exhausted with CI still
pending or its status endpoint unreachable (`Stay` — the role is
respawned by the next iteration's ready-set to keep watching, per the
`ci_runner_pending` / `ci_runner_unreachable` causes), and for an
infrastructure-classified failure (`InfraFail` — never a budget-consuming
rework per `brief_retry_budget.md INV-InfraBlockerNoBump`; surfaced as a
terminal failure carrying the faithful cause). Two causes route
`InfraFail`: `infra_ci` (infrastructure-classified CI red from the
ci-watcher) and `infra_acceptance` (acceptance command exited non-zero but
the reviewer-mechanical runner could not identify an actionable failure
marker — not a code problem the coder can address, per
`review.md INV-review-mechanical-blocker-actionable`).

The routing key is the `cause:<slug>` prefix the spawner propagates from
the runner's `DoneReason.cause` onto `Verdict.reason`
(`spawner::compute_verdict`). An absent or unrecognized cause routes
`Rework` — the conservative default that keeps reviewer reworks
consuming budget unchanged.

A third source routes `InfraFail` independent of the cause slug: a
**substrate-only** `ReworkNeeded` — every Blocker finding is a substrate
failure (`review.md ## ReviewFinding` #### Substrate blockers; `ra-query`
unavailable, the reviewer's own tooling broke, not the diff), computed by
`findings_are_substrate_only` (pub fn). A reviewer fence's fail-closed
substrate Blocker carries no `infra_*` cause, so without this it would
default to `Rework` and march a healthy diff toward `Failed{RetryExhausted}`
on a broken reviewer substrate (the #1985 scar:
brf_work_1917_composer_qname_grounding_v5). A round mixing a substrate
blocker with a genuine code Blocker is NOT substrate-only — the real
failure keeps its `Rework` route; substrate noise must not launder it.

Distinct from `OutcomeProcessing` (the batch-level three-way
control-flow result): `ReworkRoute` classifies one verdict within the
batch. Distinct from `brief_lifecycle.md`'s `CiState` (the FSM-side
projection of the same ci-watcher verdict): the two sides MUST agree —
a `Stay` route pairs with `CiState::Pending` (FSM no-op + respawn), a
`Rework` route pairs with `CiState::Failed` (FSM budget bump + rewind).
Disagreement between them stalls the `await_fsm_settled` barrier and
kills the brief as an opaque `fsm_settled barrier timeout`
(brf_work_1762_v4 RCA).

Implemented by `outcome_processing::ReworkRoute` (pub enum), computed by
`outcome_processing::rework_route` (pub fn).

#### Operational invariants

- INV-outcome-verdict-kind-closed-set: **`VerdictKind` is a closed set of terminal outcomes (shipped / failed / escalated / permit-violation / budget-exceeded / aborted / rejected / rework-needed).** ## VerdictKind establishes this. The dashboard and chain-trigger logic switch on this kind; external consumers treat it as the brief's published result. New variants require a coordinated change to (a) the enum, (b) the dashboard switch, (c) the chain-trigger predicate.
  [enforced-by: prose-only — `pub enum VerdictKind` in `crates/orchestrator-types/src/verdict.rs`; behavioural coverage in dashboard + chain-trigger tests that match on every variant; retire-when: tier0-exhaustive-match-via-non_exhaustive-removal — when external consumers cannot compile against a new variant without acknowledgement, the closed-set is structurally enforced]

- INV-outcome-verdict-per-brief-singularity: **Each brief gets exactly one terminal `Verdict` record.** Written to `agentry:verdicts` as an XADD entry and to the dashboard's SSE feed (## Verdict). A brief that has already been terminal-decided does not get a second verdict; replays/reattach observe the existing record rather than write a new one.
  [enforced-by: prose-only — the lifecycle FSM transitions to a terminal state exactly once; behavioural coverage in lifecycle reattach tests; retire-when: tier0-verdict-once-cell — when `BriefVerdict` is wrapped in a `OnceLock<Verdict>` write seam, singularity is structurally enforced]

- INV-outcome-role-verdict-composition: **The daemon composes per-role verdicts into a team-level outcome.** ## VerdictKind establishes the role-level primitive; a team of three roles where the middle role emits `ReworkNeeded` and the coder then emits `Shipped` on rework still resolves the team as `Shipped` from the outside view. The composition rule is part of the FSM, not the role.
  [enforced-by: prose-only — `compose_team_verdict` in lifecycle composition logic; behavioural coverage in lifecycle rework-then-ship tests; retire-when: tier0-composition-via-newtype]
