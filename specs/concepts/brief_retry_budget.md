# Brief retry budget

> Status: **ratified**. Code landing PR: L.1 (EPIC #246). The
> `RetryBudget` type and the `DEFAULT_ATTEMPT_CAP` /
> `MAXIMUM_ATTEMPT_CAP` constants live in
> `crates/orchestrator-types/src/lifecycle.rs`. The L.1 FSM is the
> first consumer; future topologies validate `max_retries` against the
> hard ceiling at register time.

The bounded context that owns *how many times a brief may bounce
between rework and the upstream worker before the orchestrator gives
up*. Every non-terminal `BriefState` variant carries a `RetryBudget`;
each rework-loop transition increments `attempt`; when the next value
would breach `max`, the FSM short-circuits to
`BriefState::Failed { reason: Reason::RetryExhausted }` instead of
emitting the proposed next state.

The retry budget is *separate from* the wall-clock and token budgets
on `Brief.budget` (see `specs/concepts/briefing.md`). Token / wall
budgets are external observations the daemon raises as
`BriefEvent::BudgetExhausted`; the retry budget is internal to the FSM
and consumed by the rework-loop transitions. **The two limiters
terminate with DISTINCT reasons**: retry exhaustion is
`Failed { RetryExhausted }`, wall-clock / token exhaustion is
`Failed { BudgetExhausted }`. They were previously collapsed into one
reason on the assumption that operators could read which limiter fired
off the event log — falsified in practice: the trace stream trims on
terminal (`XLEN → 1`) and the daemon log rotates, so the terminal
reason is frequently the ONLY surviving signal. A collapsed reason
mis-classifies retry deaths as wall-clock deaths in the failure ledger
and steers root-cause analysis at the wrong mechanism (#1857 — the
brf_work_1787c incident was misdiagnosed as a wall-budget death for
exactly this reason). The `BriefEvent::BudgetExhausted` event name is
unchanged — it remains the reaper's external signal; only the
FSM-internal retry terminal gets its own reason word.

`max` is seeded from the `TeamTopology.max_retries` setting on the
Submitted → Walking entry transitions, threaded through
`WalkConfig.max_attempts` (`build_walk_config` maps it as
`max_retries.max(1)` — `max_retries: 0` means "no retry", i.e. exactly
one attempt, since `attempt` is 1-based). Topologies declaring a value
above `MAXIMUM_ATTEMPT_CAP` are rejected at dispatch time as an
acceptance failure (no team should be able to spin forever even if it
asked to).

**The FSM is the single budget authority.** The daemon's rework
dispatch gate checks only the absolute `MAXIMUM_ATTEMPT_CAP` backstop
before emitting the findings Message; whether a given round consumes
the topology `max` (non-converging) or only the backstop (converging,
INV-ConvergingRoundNoBump below) is decided exclusively by the FSM's
rewind transition, and exhaustion terminates the brief
`Failed { RetryExhausted }` from there. A second, loop-side
enforcement of `max_retries` (the pre-fix state) is a split brain: the
loop gate is convergence-blind, always bound first, and failed
converging briefs the FSM would have allowed.

## RetryBudget

The counter itself: a `{attempt: u32, max: u32}` pair. `attempt` is
1-based — the first authoring run is `attempt=1`. The `handle`
transition function never decreases `attempt`; transitions that do
not represent a fresh rework attempt (e.g. `Walking + CoderStarted`,
the rework re-spawn at the entry node; `Walking + CaptainRework`, a
deliberate operator decision) preserve the existing budget unchanged.
Transitions that DO represent a fresh rework attempt
(`Walking + RoleDone(ReworkNeeded/Failed)` and
`Walking + CiResult(Failed)`) bump `attempt` by one — and short-
circuit to `Failed { RetryExhausted }` when the bumped value would
breach `max`: the budget fails when `attempt + 1 > max`. The type is
`Copy` so the FSM can move the budget around match arms without
explicit clones.

**INV-CaptainRework:** A `Walking + CaptainRework` transition MUST NOT
increment the retry budget. A captain decide-rework is a deliberate
operator decision, not an auto-rework attempt; it rewinds and re-runs
the coder sub-dag with the budget unchanged, and MUST NOT instant-fail
a brief parked at `attempt == max` (#1578). The auto-rework bump
transitions (`RoleDone(ReworkNeeded/Failed)`, `CiResult(Failed)`) are
the only callers of `increment_or_fail`; `CaptainRework` calls
`rewind_to_entry_keep_budget` instead.

**INV-ReworkHardCap:** The auto-rework `max` is a HARD constant of 3,
defined as a `const` in daemon source — never a per-brief, per-topology,
or per-role parameter, never raisable by any budget field or override
(the same zero-tolerance family as every metric gate: raising it means a
reviewed PR arguing the new constant against the whole fleet's behavior).
Three rounds is the convergence window; a blocker that survives three
coder attempts is a structural problem the loop cannot fix — more rounds
buy grind, not convergence. The short-circuit mandated by `## RetryBudget`
above MUST hold on every rework-bump path and is pinned by regression
(proof of the gap: brf_raquery_48_http_reload_v1 reached `attempt: 8` over
`max: 2`, still walking, 7 identical-class compile blockers — #1954).
**The active round and the cap are COMMUNICATED to the coder:** every
rework prompt carries the current round and the hard cap (`round N of 3`)
so the bound is visible and ungameable — a coder that cannot converge
inside the window escalates (an `infra_blocker` when the impediment is
environmental, a disagreement-park when the brief is misframed); it never
spends a round on another guess.

**INV-InfraBlockerNoBump:** A CI failure the ci-watcher classifies as
*infrastructure* — the runner ran out of disk, went offline, or otherwise
failed for reasons unrelated to the code under review — MUST be surfaced as
an advisory `infra_blocker` (`agent_contract.md ## EventKind`), NOT as a
budget-consuming rework, and MUST NOT increment the retry budget. The rework
budget bounds *code* rework; spending it on infrastructure flake orphans a
brief whose code is fine — the coder has no actionable change, so the rewind
is wasted and the brief terminates `Failed{RetryExhausted}` on a healthy
diff. Only a *code* CI failure (test / clippy / build) is a budget-consuming
`CiResult(Failed)` rework; an infra-classified failure escalates per
`must_decide_human.md` rather than looping back to the coder. (Realized by
#1656; the `infra_blocker` producer landed in #1601.)

**INV-ConvergingRoundNoBump (#1762):** A rework round is *converging* when
none of its Blocker findings repeats a finding from the immediately-prior
round of the same brief (same file + same rule / normalized message — the
identity the rework papertrail (#1737) carries on the wire). A converging
round MUST NOT consume the topology retry budget (`max`); it counts only
against the absolute `MAXIMUM_ATTEMPT_CAP` backstop, which no transition
may exceed. A round that repeats ANY prior Blocker is *non-converging* and
bumps `attempt` exactly as today — repeated findings are the budget's real
target (the nil-rework family, #1739/#1751). WHY: a fresh-surface model
review can always surface one more finding after a genuine fix pass, so a
fixed 2-round cap conflates a strictly-converging loop (distinct findings
each round, real fixes between rounds) with a stuck one, and kills the
former one round before done — proof:
`docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md` (round-1 blockers
all cleared; round 2 surfaced one NEW blocker on fresh surface;
`max_retries=2` exhausted while strictly converging). The first authoring
attempt and every non-converging round consume `max` unchanged;
convergence never extends the wall-clock or token budgets.

A Blocker finding SHOULD carry its `file`: the convergence identity for a
file-less Blocker degenerates to raw-message equality, so two framings of
the SAME underlying defect (a deterministic fence key one round, a
file-less model prose finding the next) read as disjoint and the loop is
mis-classified converging — extending a stuck brief to the
`MAXIMUM_ATTEMPT_CAP` backstop instead of stopping at `max` (observed in
the #1857 forensics).

**INV-CompileOracleTerminal (#1957):** A rework round whose Blocker
findings carry a rustc COMPILE FAILURE (could-not-compile class — not a
fmt diff, not a lint on compiling code) is a *compile-failure round*, and
compile-failure rounds are NEVER converging regardless of finding
identity: the coder is toolchain-free by design (allowed_tools.md) and
holds the full read/query surface (ra-query hover / pub_surface / callers,
cfdb) to resolve any API without guessing, so code that does not compile
is code the coder never verified — shipping it is an oracle query against
the verifier tier, not progress. The FIRST compile-failure round consumes
the topology `max` like any non-converging round. The SECOND CONSECUTIVE
compile-failure round is TERMINAL: the FSM short-circuits to
`Failed` with a structured, distinct compile-oracle reason (never folded
into `RetryExhausted` — the distinct-reason doctrine above), and the
terminal reap (INV-TerminalReap, #1898) kills the brief's live coder
container — the kill the coder prompt already declares for this pattern.
The consecutiveness threshold is a `const` in daemon source (zero-
tolerance doctrine: no ceiling file, no allowlist, no per-topology
override). Detection lives at the rework-dispatch seam, which already
holds the round's findings and the prior round's identity (the #1737
papertrail). WHY: oracle rounds manufacture fresh compile errors by
construction — the compiler's answer changes the code — so they defeat
both the repeat-finding identity (INV-ConvergingRoundNoBump) and the
`file: None` message-equality fallback; the class of the finding, not its
identity, is the only stable discriminator. Proof: the brf_raquery_48
loop (`docs/rca/brf_raquery_48_http_reload_v1.md`) — five consecutive
rustc-steered rounds, every one classified converging,
`effective_reworks_used=7` against `max_retries=2`, operator abort at
round 9.

**INV-DurableAccept (#1857):** A `CaptainAccepted` decision is durable
for the life of the brief. At the accept transition the FSM captures the
park-round Blocker identities (the `prior_round_findings` carried on the
parked `Walking` state, compared by the same identity
INV-ConvergingRoundNoBump uses) as the brief's **waived findings**,
threaded through every subsequent `Walking` state. On every later
`RoleDone(ReworkNeeded/Failed)`, findings matching a waived identity are
discarded BEFORE the rewind classification; when no Blocker findings
survive the filter, the verdict is treated as `Shipped` and the walker
advances — a reviewer re-flagging a captain-accepted finding is not a
rework. WHY: deterministic fences re-flag unchanged code by construction,
so without the waiver every fence-rooted accept is structurally doomed —
the re-flag repeats the park-round key, classifies non-converging, and
`increment_or_fail` instant-kills a brief whose attempt already sits at
or past `max` (the brf_work_1787c death: accept at 18:42, fence re-flag
→ `Failed{RetryExhausted}` at 18:49). That punishes exactly the
raise-don't-grind behaviour the disagreement-park exists to reward.
Accepted trade-off: the waiver is keyed on `(file, rule)` / normalized
message, so a LATER coder round could introduce a NEW defect under an
already-waived key and have it masked for this brief; the captain's
accept explicitly covers that surface for this brief, and the work
product is frozen on the accept → review path where the re-flag occurs.
Serialization is additive: legacy `Walking` records deserialize with an
empty waiver set.

**INV-JudgeNoDoneEventRespawnOnce (#1770):** A judge role (ac-verifier,
behavior-anchor-verifier, reviewer, formatter — any non-coder tier) that
terminates WITHOUT a terminal `done` event has delivered NO judgment: its
death (`AgentExitAttribution`, `spawner.rs`) is an event about the
infrastructure, never an acceptance outcome about the diff. Judges are
stateless and idempotent over the same work product, so the driver
respawns the dead node exactly ONCE per attempt — budget-neutral (no
`increment_or_fail` call, same construction as the sidecar infra-blocker
path), surfacing an advisory `infra_blocker` trace event carrying the
exit attribution. The respawn is classification-free by design: no exit-
code allowlist, no failure-signature keywords — a transient death heals
on the second run; a deterministic crash dies again and THAT second
no-done-event death of the same node in the same attempt is terminal
(`AcceptanceFailed`, detail carrying both attributions). Coder deaths
are explicitly out of scope — a coder dying mid-write leaves a dirty
workspace, and its recovery belongs to the recon/rework machinery, not
to a blind respawn. (Origin: 1761a v1, an ac-verifier-gemini self-exit
during a host network outage terminated the brief with no retry —
`docs/rca` trail in #1770.)

**INV-CoderDeathConsumesRetry (#1826):** A coder process death WITHOUT
a terminal `done` event — the half INV-JudgeNoDoneEventRespawnOnce
explicitly carves out — consumes ONE retry attempt and re-enters
through the normal rework path, never a blind respawn and never an
immediate terminal. The three candidate semantics, resolved:

- NOT budget-neutral like a judge: a judge is stateless and idempotent
  over the same work product; the coder mutates the workspace, so its
  death is a consumed authoring attempt, not pure infrastructure.
- NOT terminal on first death (the pre-#1826 behaviour): process-level
  deaths of the agent CLI are frequently transient (network, host
  load, session-window exhaustion), and a terminal on the first one
  wastes the whole brief while the FSM still advertises unspent
  retries — the `attempt=1 max=3` terminal that motivated this INV.
  Worse, that terminal misclassified the death as `AcceptanceFailed`,
  a verdict about the diff, not about a dead process.
- The respawned attempt re-enters on a workspace RESET to the last
  committed state — uncommitted residue from the dead session is
  discarded before the new attempt's recon boot, so the dirty-workspace
  hazard that forbids a blind respawn is structurally removed: the new
  recon reads a coherent tree. The death's exit attribution is the
  evidence carried into the respawned attempt's context.
- When the bumped attempt would breach `max`, the brief terminates
  `Failed { RetryExhausted }` exactly like any other exhausted rework
  chain — a death never invents a new terminal vocabulary.

## ReworkOutcome

The two-way control-flow result of `rework_dispatch::dispatch_reworks` —
the outer-loop disposition after one batch of rework requests is
processed.

`Dispatched { rewound_subdags }` is the happy case (including the
no-reworks case where the input batch is empty): the caller proceeds
with the failures-squash check, treating any failures inside a rewound
subdag as squashed (they will re-run after the FSM full-reset).
`BudgetExhaustedOrNoUpstream { detail }` collapses the two terminal
arms (retry-budget exhausted, or rework requested for a role with no
upstream) into one variant carrying the formatted detail string the
caller writes to `team_failure_detail`.

`RetryBudget` owns the *policy* — whether rework is permitted (the
counter + cap above). `ReworkOutcome` owns the *action* — what fires
when a rework is permitted. Distinct from `OutcomeProcessing`
(`outcome.md ## OutcomeProcessing`): `OutcomeProcessing` classifies
one batch of role outcomes into shipped / reworks / failures vecs;
`ReworkOutcome` is what `dispatch_reworks` then returns for the
rework subset of that batch.

Implemented by `rework_dispatch::ReworkOutcome` (pub enum) and
constructed by `rework_dispatch::dispatch_reworks` (pub(crate) async fn).
