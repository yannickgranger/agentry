# Draft spec candidates — daemon.rs marker-struct promotion

**Status:** DRAFT — NOT ENFORCED by `graph-specs check`. Located under
`docs/spec-draft/` (outside `specs/concepts/`) intentionally. This file
exists as the *visible starting point* for council deliberation on the
successor to `RFC-orchestrator-runtime-cleavage.md`. The protocol is the
same one that ratified cleavage: discovery → temp specs → RFC draft →
council deliberation → adversarial dry-run sub-agents → ratify → cascade.

**Authored:** 2026-05-26 by Captain session.

**Companion:**
`docs/2026-05-26-daemon-marker-promotion-discovery.md`
— facts-only discovery this draft consumes.

**Verb hierarchy:** REUSE > EXTEND > MOVE > DELETE > CREATE
(`CLAUDE.md ## Spec-first discipline`). CREATE is the rarest decision.

## What this draft is

A list of candidate H2 changes — one per cluster that the discovery
surfaced inside `daemon.rs`. For each candidate, this draft names:

- The cfdb-extracted items at stake (file:line)
- A candidate destination module
- A candidate verdict: REUSE | EXTEND | MOVE | CREATE
- The "distinct from" boundary against existing H2s
- One or more open questions the council rules on

The draft does NOT decide. The RFC (next protocol step) folds the
council's verdicts into a single ratification document.

## Candidate 1 — `BriefSequencer` impl block + `brief_sequencer.rs`

**Existing H2:** `orchestration.md ## BriefSequencer` (cleavage v4 step 8,
ratified). Anchor: `daemon::BriefSequencer` marker (`daemon.rs:47`,
zero-method, `#[allow(dead_code)]`).

**Candidate verdict:** EXTEND `## BriefSequencer` prose + MOVE body
+ DELETE `#[allow(dead_code)]`.

**Items moving from `daemon.rs` to a new `brief_sequencer.rs`:**

| Line  | Item                                  |
|-------|---------------------------------------|
| 47    | `BriefSequencer` (struct, promoted from marker to real type) |
| 84    | `default_work_root_inner`             |
| 102   | `default_work_root`                   |
| 117   | `initial_intake_cursor`               |
| 147   | `DaemonAdapters` (struct)             |
| 171   | `DaemonContext` (struct)              |
| 211   | `boot`                                |
| 481   | `acquire_project_permit`              |
| 529   | `DispatchContext` (struct)            |
| 593   | `dispatch_brief`                      |
| 783   | `run` (the `BriefSequencer` body)     |
| 2912  | `mint_permit`                         |
| 2945  | `resolve_repo_for_brief`              |
| 2999  | `fetch_brief_profile`                 |
| 3083  | `forge_url`                           |

**Distinct from:**
- `intake_validation.md ## IntakePort` — `BriefSequencer` delegates to
  it via `validate_intake_full` (per `intake_validation.md ## ValidateIntakeFull`
  behavior anchor). `BriefSequencer` owns sequencing; intake_validation
  owns gate rules.
- `permits.md ## WorkPermit` / `## PermitScope` — `BriefSequencer`
  consumes the permits API via `acquire_project_permit` + `mint_permit`.
  Open question (council): do these two fns relocate to `permits.rs`
  alongside the noun-owners, or stay co-located with `BriefSequencer`
  as its permit-acquisition layer?
- `brief_workspace.md ## BriefWorkspace` — `BriefSequencer` calls
  `materialize_for_brief` (currently at `daemon.rs:379`). Open question
  (council): does `materialize_for_brief` move to `workspace.rs` under
  `brief_workspace.md`, or stay co-located with `BriefSequencer`?

**Open questions for council:**

1. Single new module `brief_sequencer.rs`, or split into
   `brief_sequencer.rs` + `daemon_boot.rs` + `repo_resolution.rs`?
   The line-locality clustering puts boot wiring (L84-L211) and
   repo/forge resolution (L2945-L3083) at opposite ends of the file
   even though both serve the sequencer. The cleavage RFC's
   `BriefSequencer` prose names exactly the helpers in the boot-and-
   dispatch path (`boot`, `initial_intake_cursor`,
   `acquire_project_permit`, `dispatch_brief`) — repo resolution is
   not named.
2. Does `DaemonContext` (the `pub(crate) conn: ConnectionManager` owner
   at L171/L174) retain its name or rename to `BriefSequencerContext`?
   `DaemonContext` is named in `orchestration.md ## DaemonAdapters`
   prose at L41.
3. Does `mint_permit` (L2912) move with `BriefSequencer`, or move to
   `permits.rs` since the noun-owner spec is `permits.md`?

## Candidate 2 — `BriefExecutionDriver` impl block + `brief_execution_driver.rs`

**Existing H2:** `orchestration.md ## BriefExecutionDriver` (cleavage v4
step 8, ratified). Anchor: `daemon::BriefExecutionDriver` marker
(`daemon.rs:63`, zero-method, `#[allow(dead_code)]`).

**Candidate verdict:** EXTEND `## BriefExecutionDriver` prose + MOVE body
+ DELETE `#[allow(dead_code)]`.

**Items moving from `daemon.rs` to a new `brief_execution_driver.rs`:**

| Line  | Item                                  |
|-------|---------------------------------------|
| 63    | `BriefExecutionDriver` (struct, promoted from marker to real type) |
| 915   | `RoleRun` (struct)                    |
| 982   | `group_messages_by_role`              |
| 1038  | `overrides_from_messages`             |
| 1121  | `read_walking_view`                   |
| 1176  | `compute_ready`                       |
| 1544  | `prepare_runs`                        |
| 1632  | `fan_out_runs`                        |
| 1679  | `format_failure_detail`               |
| 2071  | `BriefSetup` (struct)                 |
| 2087  | `setup_brief`                         |
| 2159  | `handle_brief` (the `BriefExecutionDriver` body) |

**Distinct from:**
- `brief_lifecycle.md` — owns the FSM concepts (`BriefState`,
  `RunData`, `BriefEvent`, `Walking.evidence`); `BriefExecutionDriver`
  reads from the FSM via `read_walking_view` but does not own the FSM
  state machine.
- `brief_state_stream.md ## TraceReader` — `BriefExecutionDriver`
  consumes via inline `RedisTraceReader` construction (current state,
  per cleavage RFC step 6 decision: inline construction, not
  signature threading).
- `outcome.md ## Verdict` / `## VerdictKind` — `BriefExecutionDriver`
  returns `Result<VerdictKind>`; `outcome.md` owns the type.

**Open questions for council:**

1. Does `setup_brief` (L2087, returns `BriefSetup` consumed exactly
   once at L2174 inside `handle_brief`) become a method on
   `BriefExecutionDriver`, or remain a free fn?
2. The `_verifying_key: &VerifyingKey` parameter at `handle_brief:2168`
   carries a doc-comment (L2165-2167) declaring it dead: *"The Executor
   adapter owns the verifying key now (constructed in `run`);
   handle_brief no longer threads it into the dispatch ctx. Kept in the
   signature so callers (and the test) are unchanged across this slice."*
   Open question: does the marker-promotion slice also remove this
   parameter, or is that a separate clean-up?

## Candidate 3 — `precondition.rs` or fold into `BriefExecutionDriver`

**Existing H2:** None directly; the precondition cluster has no spec
H2 today.

**Candidate verdict (OPTION A):** CREATE new `precondition.md` with
H2 `## PreconditionGate`.
**Candidate verdict (OPTION B):** EXTEND `intake_validation.md`
with new H2 `## PreconditionGate` (precondition is an intake-adjacent
gate that fires per-role rather than per-brief).
**Candidate verdict (OPTION C):** EXTEND `## BriefExecutionDriver` to
absorb precondition as a sub-section; no new H2.

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 1197  | `PRECONDITION_POLICY_AGENT_ID`                | const  |
| 1203  | `PRECONDITION_UNSATISFIED_CAUSE`              | const  |
| 1219  | `partition_by_precondition`                   | fn     |
| 1277  | `PreconditionSkip`                            | struct |
| 1299  | `precondition_runnable`                       | fn     |
| 1334  | `synthesize_precondition_skip`                | fn     |
| 1380  | `build_precondition_skip_finding`             | fn     |

**Distinct from:**
- `intake_validation.md ## IntakePort` — intake gates fire ONCE at
  brief acceptance time; the precondition gate fires per-role
  per-iteration inside the execution driver loop. The mechanism is
  distinct (single brief-scoped check vs ready-set partition).
- `briefing.md ## Bundle` / `## Payload` — preconditions consume the
  `payload` `Bundle`; they do not own its structure.

**Open questions for council:**

1. Three options listed above (CREATE precondition.md / EXTEND
   intake_validation.md / EXTEND BriefExecutionDriver). The CREATE
   option carries the highest spec-doctrine cost. EXTEND
   intake_validation.md may blur its bounded context (intake gates
   are brief-scoped; precondition is role-scoped). EXTEND
   BriefExecutionDriver buries a doctrine-relevant gate inside the
   execution H2.
2. The `PreconditionSkip` struct (L1277) is consumed only by
   `synthesize_precondition_skip` and `build_precondition_skip_finding`.
   Does it remain `pub` for testing, or narrow to `pub(crate)`?

## Candidate 4 — `fsm_settled.rs` or fold into `BriefExecutionDriver`

**Existing H2:** None. The cleavage RFC's `## BriefExecutionDriver`
prose at `orchestration.md:117-122` cites `handle_brief`'s "compute_ready,
prepare_runs, fan_out_runs, process_outcomes, dispatch_reworks,
await_fsm_settled" coverage — but the H2 anchor is the marker, not the
fn list.

**Candidate verdict (OPTION A):** EXTEND `## BriefExecutionDriver` to
absorb `fsm_settled` as a sub-section.
**Candidate verdict (OPTION B):** CREATE `## FsmSettledBarrier` H2 in
`brief_state_stream.md` since the wait observes FSM evidence which
`brief_state_stream` owns.
**Candidate verdict (OPTION C):** EXTEND `brief_lifecycle.md ## BriefState`
prose to name the settled-barrier as a derived predicate on
`Walking.evidence`.

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 1416  | `AWAIT_FSM_SETTLED_POLL_INTERVAL`             | const  |
| 1417  | `AWAIT_FSM_SETTLED_BUDGET_TICKS`              | const  |
| 1440  | `await_fsm_settled`                           | fn     |
| 1505  | `fsm_settled`                                 | fn     |

**Distinct from:**
- `brief_lifecycle.md ## BriefState` — owns the FSM state machine;
  `fsm_settled` is a predicate over the state, not a state transition.
- `brief_state_stream.md ## EventSource` — owns the event reading
  port; `await_fsm_settled` polls but does not stream.

**Open questions for council:**

1. The audit named the polling loop as the H6 / F6 park-and-poll
   anti-pattern (`loop { sleep(2s) }` ties up a tokio task for the
   brief's wall-clock lifetime). The cleavage RFC did not address
   this. Does the marker-promotion successor RFC scope a port to
   replace it (e.g. event-driven settled signal via `EventSource`),
   or does it move the body as-is and file a follow-up?
2. `AWAIT_FSM_SETTLED_POLL_INTERVAL` (L1416) and
   `AWAIT_FSM_SETTLED_BUDGET_TICKS` (L1417) are tuning constants. Do
   they move with the body, or relocate to a config surface?

## Candidate 5 — `outcome_processing.rs` or extend `outcome.md`

**Existing H2:** `outcome.md ## Verdict` + `## VerdictKind` — owns the
verdict NOUNS only. The PROCESSING verbs have no spec H2.

**Candidate verdict (OPTION A):** EXTEND `outcome.md` with new H2s
`## OutcomeProcessing` (covers `process_outcomes` + enum) and
`## ReworkOutcome` (covers `dispatch_reworks` + enum).
**Candidate verdict (OPTION B):** EXTEND `brief_retry_budget.md` with
`## ReworkOutcome` (rework is a retry-budget concept) and keep
`OutcomeProcessing` under `outcome.md`.
**Candidate verdict (OPTION C):** EXTEND `## BriefExecutionDriver` to
absorb both; no new H2s.

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 1679  | `format_failure_detail`                       | fn     |
| 1703  | `OutcomeProcessing`                           | enum   |
| 1750  | `process_outcomes`                            | fn     |
| 1900  | `ReworkOutcome`                               | enum   |
| 1947  | `dispatch_reworks`                            | fn     |
| 2899  | `resolve_rework_target`                       | fn     |

**Distinct from:**
- `outcome.md ## Verdict` — owns the verdict value. `OutcomeProcessing`
  decides what to DO with verdicts (continue, ship, rework, fail).
- `brief_retry_budget.md ## RetryBudget` — owns the rework count
  policy. `ReworkOutcome` decides the action; `RetryBudget` decides
  whether the action is permitted.

**Open questions for council:**

1. The three options listed above. OPTION A is closest to the
   "verbs co-locate with nouns" pattern. OPTION B splits across two
   specs along the verdict/retry boundary. OPTION C buries both H2s
   inside `## BriefExecutionDriver`.
2. `format_failure_detail` (L1679) is a presentation helper consumed
   by `process_outcomes`. Does it move with the cluster, or relocate
   to a presentation module?

## Candidate 6 — `team_terminal.rs` or stay co-located with `BriefExecutionDriver`

**Existing H2:** None. `outcome.md ## Verdict` covers the verdict
write surface; the team-terminal compose path has no spec H2.

**Candidate verdict (OPTION A):** EXTEND `## BriefExecutionDriver` to
absorb the team-terminal writes as a sub-section.
**Candidate verdict (OPTION B):** CREATE `## TeamTerminal` H2 in
`brief_lifecycle.md` (the team-terminal write is a brief-lifecycle
terminal event).

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 2564  | `write_team_terminal_state`                   | fn     |
| 2592  | `finalize_shipped_team`                       | fn     |
| 2698  | `backfill_body_key`                           | fn     |

**Distinct from:**
- `orchestration.md ## DispatchOnLanding` — fires per brief terminal.
  The team-terminal cluster fires per TEAM terminal (composed across
  N briefs). Distinct event boundary.
- `lifecycle_driver` (module, owns `## TraceWriter` callers via
  `## EventSource`-shaped writes) — the cleavage RFC v4 step 8 named
  a future consolidated `lifecycle_driver::close_team_brief` helper
  but did not land it (per the RFC `## handle_brief` MIXED offender
  map, L494-503). Open question: is that helper part of this
  successor's scope, or a separate slice?

**Open questions for council:**

1. The cleavage RFC anticipated `close_team_brief` (L494-503) as a
   helper inside `lifecycle_driver.rs` collapsing the `:state` write
   + verdict emission under the existing SETNX guard. Is this slice
   the right scope for that consolidation?
2. `backfill_body_key` (L2698) is a one-shot mutation called from
   the intake-validation path on Accept return. Open question: does
   it relocate to `intake_validation.rs` alongside `emit_brief_rejected`
   / `emit_intake_reject`, or stay with the terminal cluster?

## Candidate 7 — intake reject emission relocation

**Existing H2:** `intake_validation.md ## ValidateIntakeFull`
(behavior-anchored). The reject-emission fns currently live in
daemon.rs but the cleavage RFC v4 step 8 MIXED offender map
(L440-450) named them as part of the intake-validation context.

**Candidate verdict:** MOVE `emit_brief_rejected` + `emit_intake_reject`
to `intake_validation.rs` (no H2 change; the existing behavior anchor
covers them).

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 2712  | `emit_brief_rejected`                         | fn     |
| 2742  | `emit_intake_reject`                          | fn     |

**Distinct from:**
- `outcome.md ## Verdict` — these emit reject verdicts but the
  emission MECHANISM is intake-bound (Redis XADD with reject-specific
  fields), not the general verdict emission DOL handles.

**Open questions for council:**

1. The cleavage RFC v4 step 8 (commit `febc742`) relocated the
   post-Accept anchor validation block from `daemon::run` to
   `intake_validation::validate_intake_full`. Did that commit ALSO
   move these two fns, or are they residual? `git log -p` on
   `febc742` resolves this.

## Candidate 8 — chain-trigger relocation

**Existing H2:** `orchestration.md ## IntentIndexerChainTrigger` +
`## ChainTriggerEmission` (cleavage v4, ratified). Anchors cite
emission at `dispatch_brief` per `orchestration.md:378`.

**Candidate verdict:** EXTEND `## ChainTriggerEmission` prose +
MOVE the in-daemon chain-trigger family to a new
`chain_trigger.rs` module under the existing H2.

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 2808  | `collect_chain_paths`                         | fn     |
| 2825  | `next_brief_paths`                            | fn     |
| 2847  | `load_next_brief`                             | fn     |
| 2865  | `inbound_satisfied`                           | fn     |
| 2875  | `downstream_subdag`                           | fn     |

**Distinct from:**
- `briefing.md ## Bundle` — owns the `next_brief_refs` field; the
  chain trigger READS it via `collect_chain_paths` but does not own it.
- `dispatch_on_landing.rs` — the cleavage extraction; cleavage v4
  did not move the chain-trigger family. The naming overlap (both
  fire at terminal-time) is intentional but the responsibilities
  are split: DOL composes meta-verdicts; chain trigger dispatches
  next-briefs.

**Open questions for council:**

1. Is `chain_trigger.rs` a separate new module, or does this fold
   into `dispatch_on_landing.rs` alongside the DOL composition?
   Both fire at terminal time but are conceptually distinct
   (composition vs dispatch).
2. The five fns above (L2808-L2875) and `resolve_rework_target`
   (L2899) all do DAG navigation over `TeamTopology`. Open question:
   do they cluster with chain-trigger (which dispatches next-briefs)
   or with the rework cluster (which dispatches reworks)?

## Candidate 9 — repo/forge resolution

**Existing H2:** None. `target_repo.md` exists (9.3K) and owns
`TargetRepo` but does not cite the resolution verbs.

**Candidate verdict (OPTION A):** EXTEND `target_repo.md` to absorb
the resolution verbs.
**Candidate verdict (OPTION B):** CREATE `repo_resolution.md`.
**Candidate verdict (OPTION C):** Stay co-located with `BriefSequencer`
(repo resolution is brief-intake-time work).

**Items at stake:**

| Line  | Item                                          | Kind   |
|-------|-----------------------------------------------|--------|
| 917   | `forge_url` (file-private)                    | fn     |
| 2945  | `resolve_repo_for_brief`                      | fn     |
| 2999  | `fetch_brief_profile`                         | fn     |
| 3083  | `forge_url` (the L917 site, re-counted via cfdb) | fn   |

**Distinct from:**
- `target_repo.md ## TargetRepo` — owns the type. Resolution is a
  process; the type is its output.
- `profile.md ## Profile` — owns the profile type that
  `fetch_brief_profile` returns.

**Open questions for council:**

1. The three options listed above. OPTION C is the simplest
   (resolution stays where it's called from). OPTION A folds verbs
   into an existing noun-spec. OPTION B is the highest doctrine cost.

## Candidate 10 — `DaemonAdapters` and `DaemonContext` rename / disposition

**Existing H2:** `orchestration.md ## DaemonAdapters` (cleavage v4,
ratified). Anchors `daemon::DaemonAdapters` (`daemon.rs:147`).

`DaemonContext` (`daemon.rs:171`) has no spec H2.

**Candidate verdict:** UNCHANGED on `DaemonAdapters` (the name is the
spec H2 — renaming would invalidate the anchor). Open question on
`DaemonContext`.

**Open questions for council:**

1. `DaemonContext` is `pub(crate)` with one field
   (`conn: ConnectionManager`). If the daemon-as-module is dissolved
   into `brief_sequencer.rs` + `brief_execution_driver.rs`, does
   `DaemonContext` stay as the shared connection holder, get renamed
   to `BriefSequencerContext`, or disappear (the field moves to
   `BriefSequencer` directly)?
2. `DispatchContext` (`daemon.rs:529`) carries two connections:
   `conn` + `conn_for_verdict_emit` (cleavage CP-8 ratified the
   second connection's existence for the DOL emit path). Open
   question: does `DispatchContext` move with `dispatch_brief` to
   `brief_sequencer.rs`, or stay in a shared place?

## What this draft is NOT

- It is not the RFC. The RFC (next step) folds council verdicts on
  the open questions above into a ratified spec change + landing
  sequence.
- It is not enforced. `graph-specs check` does not scan
  `docs/spec-draft/`. The H2 candidates above are inputs to the
  council, not doctrine.
- It does not propose CREATE without exhausting REUSE/EXTEND. For
  every candidate above, REUSE/EXTEND options precede CREATE
  options. The council rules on which option each cluster takes.

## Pointer to the discovery doc

Every fact (file:line, fn name, struct name, const name, comment
quotation, RFC line citation) in this draft traces back to
`docs/2026-05-26-daemon-marker-promotion-discovery.md`. The
discovery doc is the source of truth for facts; this draft adds
the candidate-verdict layer.

## Anti-dead-artifact alignment

The cleavage RFC's 9 anti-dead-artifact invariants (RFC L60-113)
apply identically to the marker-promotion successor. Every MOVE in
the candidates above is bound by:

1. No stub fn aliases left in daemon.rs
2. No orphan spec H2s after the move (every H2's anchor qname
   resolves at the cited path)
3. No orphan `pub use` re-exports
4. Every new pub item has a same-PR caller
5. Every new H2 has a same-PR anchor
6. Every CREATE verb cites a spec section
7. Every removed concept removed everywhere (doc-comments, // TODOs,
   tests, prose)
8. No alive-but-deferred cfdb violators in touched files
9. Deferred items track to filed issues, not "follow-up RFCs"
