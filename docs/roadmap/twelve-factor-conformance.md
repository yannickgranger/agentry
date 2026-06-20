# 12-Factor Agents — conformance lens for agentry

> **Companion design doc, authored 2026-06-20 by the Captain session.** Not a
> roadmap phase and not bound to the active dispatch pointer. A cross-cutting
> lens that scores agentry against humanlayer's *12-factor-agents*
> (<https://github.com/humanlayer/12-factor-agents>), routes each gap to an
> existing roadmap item, and surfaces two **additive candidate slices** the
> in-flight RFC set does not yet cover. Each candidate owes a full spec-first
> pass (`CLAUDE.md ## Spec-first discipline`) at pickup — this doc proposes
> directions, it does not ratify design.

## Why this doc

The 12-factor model is the de-facto checklist for "production-grade agent."
Reading it against agentry is useful for one reason: agentry is the **inverse
shape** of what the factors assume, so the lens splits the field cleanly into
*where agentry already exceeds the canonical advice* (and should say so as
positioning) and *where the factors bite* (a single state axis plus two surface
gaps). It is not a compliance exercise — agentry keeps its doctrine layer, which
the 12 factors lack entirely (see ## agentry extends 12-factor).

## The meta-finding — fleet-with-doctrine vs single-agent

The 12 factors assume **one agent embedded in a deterministic system**. agentry
is the opposite: a *fleet of role-typed agents wrapped in a doctrine layer*
(graph-specs equivalence + cfdb fences + the brief idiom). So the factors apply
**per role**, and the architecture-shaped factors (own-your-control-flow,
small-focused-agents, structured-outputs) are ones agentry already treats as
core identity. The factors that bite are the ones about **durable state**,
**human-contact as a first-class event**, and **external I/O surface** — exactly
where a single-agent author would also struggle, and exactly where agentry is
mid-build.

Notably, agentry's own in-flight `RFC-fleet-self-regression-and-durable-traces`
was drafted off a "5 pillars to production" REX (evaluation, observability, data
foundation, orchestration, governance) that overlaps factors 5 / 9 / 12
one-to-one. The 12-factor lens is **independent confirmation** that that RFC is
the keystone, not a parallel discovery.

## Scorecard (against *future* agentry = develop + finalized RFCs + roadmaps)

| # | Factor | Standing | Where it lives / what is missing |
|---|---|---|---|
| 1 | NL → tool calls | **Exceeds** | The brief verb idiom (`CREATE/DELETE/REPLACE … per <spec>`) is a *typed* NL→intent grammar, stronger than free-form. |
| 2 | Own your prompts | **Exceeds** | `build_coder_prompt` / `build_recon_prompt`, `reviewer_fence.md`, seed role prompts — owned, versioned. |
| 3 | Own your context window | **Meets, investing** | Recon boot + cfdb / ra-query / grounded-fact premises; semantic recall (#2048) is the future curation layer. |
| 4 | Tools are structured outputs | **Exceeds** | The "rich enum over `bool`" doctrine *is* this factor at its limit. |
| 5 | Unify execution & business state | **Gap → I1** | State scattered: redis `:state` (durable) + trace stream (**trimmed at terminal**) + daemon log (rotates). The failure-ledger / RCA discipline is a workaround for non-unified state. |
| 6 | Launch / pause / resume API | **Partial → I3** | Pause points exist (`AwaitingCaptainDecision`, `PendingTopologyApply` / `PendingRedeploy`) but there is no clean external API until the gateway (#476). |
| 7 | Contact humans with tool calls | **Gap → I2** | `must_decide_human.md` defines the *kinds*; escalation is still a live-session presentation, not a typed durable outbound event. |
| 8 | Own your control flow | **Exceeds** | The daemon-as-deterministic-control-plane (brief FSM, role pipeline, interrupt points) is the textbook of this factor. |
| 9 | Compact errors into context | **Meets in-loop / gap cross-loop → I1** | `CoderSelfRetry` + structured Blockers feed back in-loop; cross-brief compaction depends on durable traces. |
| 10 | Small, focused agents | **Exceeds** | Role-typed fleet (coder / recon / reviewer-mech / reviewer-claude / ac-verifier); "brief too big → split" is this factor at brief scope. |
| 11 | Trigger from anywhere | **Partial → I3** | Internal triggers (`routine.tick`, `fleet.idle`, `gate.violation`) are rich; the external surface (Slack / PR-webhook / chat) is thin vs peers. |
| 12 | Stateless reducer | **Gap → I1 + I4** | Daemon holds in-memory `DaemonContext`; trace trim breaks replay; no failover-by-replay. |
| 13 | Pre-fetch context (bonus) | **Meets, investing** | Recon pre-fetch + grounded premises + future semantic recall. |

## Confirmed priorities — the lens validates these in-flight items

These already have an RFC or roadmap home. The lens does not add scope; it
re-weights them and sharpens their framing.

### I1 — Durable, reducible brief state (factors 5, 9, 12). The keystone.

**Owner:** `RFC-fleet-self-regression-and-durable-traces` (DRAFT,
draft-hardened RATIFY-WITH-AMENDMENTS), extending `brief_state_stream.md
## Retention bounds`; roadmap home N5 / B5 / B6 in `next-self-extending-fleet.md`.

**The gap.** The full event trace is `DEL`'d at terminal
(`lifecycle_driver.rs:864`); only a downsampled `:motive` survives, leaving 43%
of ledger failures unattributable (2026-06-12). Factors 5 / 9 / 12 collapse onto
one fix: make the brief a **durable event log that reduces to state**, never
trimmed, so post-mortem (RC-B), self-regression (P3), and resume (factor 6) sit
on one substrate instead of the harvest-before-rotation race.

**Ideas the lens adds, beyond the RFC's retention framing:**

- **Reducer-shaped storage.** Treat `agentry:brief:<id>:events` as the
  append-only source of truth and `:state` as a *materialized projection* —
  `state = reduce(events)`, reconstructible at any time. This is the same move
  factor 12 names and it makes I4 (below) fall out for free: the daemon becomes
  the reducer, the trace becomes the log.
- **`captain brief replay <id>` as a first-class verb.** Re-derive state /
  verdict from the event log. One mechanism then powers RC-B diagnosis, B5
  brief-replay, and the RFC's model-regression eval (replay the corpus against a
  new provider tier) — instead of three bespoke readers of three decaying
  sources.
- **Compaction *is* the retention policy (factor 9).** The RFC's *deterministic*
  downsample should be the retention floor: keep structural events, distil
  payloads. Error compaction stops being a separate post-mortem step and becomes
  how the log is stored.

**Sequencing.** The RFC's own §5 claim — trace durability must ride *with* IaC
re-activation or the recovering fleet deletes its own evidence — is correct and
the lens reinforces it. Keep this RFC as the named activation gate (step 3) of
`next-self-extending-fleet.md`; do not let it slip behind crew work.

### I3 — External trigger + pause/resume surface (factors 6, 11).

**Owner:** #476 gateway (inbound `(channel, user, message)` → typed `Intent`,
verdicts out) + #692 ops-dispatcher; roadmap P2 / P5.

**The reframe.** This is two factors, not productization polish. The gateway is
the *foundation* enabler for an externally-promptable Captain (factor 11), the
clean launch/pause/resume API (factor 6), and trigger-from-anywhere at once.

**Ideas:**

- **Channel adapters normalizing to one event vocabulary.** Slack, GitHub
  PR/issue webhook, CLI, and web each map to the same inbound `Intent` and
  outbound verdict — meet-users-where-they-are without a bespoke loop per
  channel.
- **Trigger breadth to match the field.** PR-opened, issue-labeled, CI-failed,
  and schedule each become a typed `Trigger` variant feeding the MetaCaptain
  dispatcher; #692 ops-dispatcher auto-authors the brief. Peers (Ona) already
  trigger from PR / webhook / schedule; agentry triggers internally but not yet
  from these.
- **Expose the three FSM verbs the brief already has.** `launch` (dispatch),
  `pause` (escalate / park), `resume` (operator decision) are the gateway's
  public API — the same three the brief FSM runs internally, lifted to the edge.

## Additive candidate slices — the lens surfaces these

Neither is covered by the finalized RFC set. Each is framed REUSE/EXTEND against
an existing owner (no new bounded context) and owes a full spec-first pass —
possibly a small council for I4 — before it becomes a slice.

### I2 — Model human-contact as a typed, durable, routable event (factor 7).

**Owner cited:** `must_decide_human.md` (EXTEND — adds the *delivery* axis, not a
second taxonomy). The split-brain test holds: `MustDecideHumanKind` owns *which
class*; this slice owns *how the escalation travels and resumes*.

**The gap.** `must_decide_human.md` already closes the taxonomy
(`IrreversibleSharedStateAction` / `CaptainGenuinelyStuck` /
`InstructionConflictsDoctrine`) and even names the operator decision-space per
kind. But escalation is still a **live Claude-session presentation** — ephemeral,
lost on restart. Factor 7 says: model contacting the human as a *tool call* —
a typed, durable, routable outbound event. When Captain becomes a role (#612
Commandant), this stops being optional: a paused escalation must survive a daemon
restart and resume deterministically.

**Proposed shape (prose; the type is the slice's to design):**

- An outbound **`Escalation`** event, symmetric to the gateway's inbound
  `Intent`. It carries the `MustDecideHumanKind`, the brief / context reference,
  and the FSM node to resume on answer. It is appended to the same durable log
  as I1 — escalation becomes evidence, not a transient prompt.
- **Typed responses per kind.** `must_decide_human.md` already enumerates the
  decision-space (confirm/abort; supply/redirect; retract/update/confirm). The
  `Escalation` event makes the *allowed operator responses a function of the
  kind* — `IrreversibleSharedStateAction → {Confirm, Abort}`. That is rich-enum
  over `bool` (factor 4) applied to human-contact, and it structurally rejects a
  malformed operator answer.

  ```text
  fleet/Captain ── Escalation{kind, ctx, resume_node} ──▶ gateway ──▶ operator channel
       ▲                                                                     │
       └────────── OperatorDecision{for_escalation, choice} ◀───────────────┘
                   (typed per kind; resumes the paused FSM node)
  ```

- **Routing through the gateway (#476).** The same surface that ingests `Intent`
  emits `Escalation` to the operator's channel and ingests the typed
  `OperatorDecision` back, resuming the parked brief / Captain. I2 and I3 share
  one event spine; building I3's gateway with I2's outbound leg in mind avoids a
  second retrofit.

**Why now.** It is a small spec slice and it is a *precondition* for #612
(Commandant-as-role), not a discovery to be made mid-#612. Doing it first means
the persistent Captain's escalations are durable from day one.

### I4 — Push the daemon toward a stateless reducer for multi-host failover (factor 12).

**Owner cited:** the orchestration / daemon-lifecycle context
(`orchestration.md`, `brief_state_stream.md`); forcing function is #728
(NomadExecutor + second host). EXTEND, no new context.

**The gap.** The daemon holds authoritative state in memory (`DaemonContext`).
On a single host that is invisible; the instant a second host or a failover
exists (#728), in-memory authority means a restart loses in-flight work and two
daemons cannot agree. Factor 12 names the fix: the daemon's brief processing
should be a **pure reduction over the redis event log** — `state = reduce(events)`
— so a restart or a peer reconstructs by replay.

**Ideas:**

- **Adopt "daemon = reduce(event log)" as an explicit design constraint on the
  #728 arc**, before the second host exists. Retrofitting statelessness after
  multi-host lands is the expensive order; the daemon decomposition
  (3,092 → 108-LOC facade) already did the structural precondition.
- **Compose with I1.** The durable event log I1 introduces *is* the thing the
  daemon reduces. One substrate serves durability (I1), human-contact (I2), and
  failover (I4). Build them as facets of one log, not three stores.
- **A restart contract test.** "Kill the daemon mid-brief, restart, the brief
  resumes from the log with zero lost work." The roadmap already wants a
  backend-identical sandbox contract test harness for #728 (P5); extend it with
  the daemon-restart case so failover regressions land loudly, not silently.

## agentry extends 12-factor — factors 14-16

The canonical 12 factors deliberately stop at "what doctrine? — your call"
(the roadmap says exactly this of the Claude Agent SDK). agentry's defensible
identity is the factors the list omits. Naming them turns this comparison from a
checklist into positioning, and gives the durable-traces RFC a doctrinal name:

- **Factor 14 — Enforce your contracts mechanically.** graph-specs equivalence
  over `specs/concepts/` at PR time; cfdb structural fences. Doctrine is not a
  README, it is a gate.
- **Factor 15 — Own your intent layer separately from your code layer.** The
  Captain / fleet split and the brief idiom: intent is authored, versioned, and
  spec-cited; code is reconciled against the tree by the fleet. The two meet only
  through the spec.
- **Factor 16 — Fence the producer, not just the output.** The thesis of
  `RFC-fleet-self-regression-and-durable-traces`: agentry fences the code it
  ships but not yet the *fleet behavior* that ships it. Durable traces + behavioral
  evals close that asymmetry. I1 is the first delivery of factor 16.

## How this folds into the roadmap

- **Active roadmap** (`current-the-agentry-way.md`) carries a one-line pointer to
  this lens under ## Position; the lens does **not** change phase accounting or
  dispatch priority.
- **I1** routes to `RFC-fleet-self-regression-and-durable-traces` (keep as the
  named N5 / B5 / B6 activation gate).
- **I3** routes to #476 / #692 (P2 / P5).
- **I2** and **I4** are the additive candidates; each owes spec-first (I2 EXTENDs
  `must_decide_human.md`; I4 EXTENDs the orchestration / daemon-lifecycle
  context) and a slice at pickup. I2 is a #612 precursor; I4 is a #728 design
  constraint.

## Sources

- humanlayer/12-factor-agents — README + factor pages 8, 10, 12, appendix 13
  (<https://github.com/humanlayer/12-factor-agents>), read 2026-06-20.
- agentry: `current-the-agentry-way.md`, `next-self-extending-fleet.md`,
  `RFC-fleet-self-regression-and-durable-traces.md`,
  `specs/concepts/must_decide_human.md`, `specs/concepts/brief_state_stream.md`.
