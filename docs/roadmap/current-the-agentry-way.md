# 2026-05-23 Roadmap — the agentry way

> Captured 2026-05-23 after multi-agent backlog + doctrine + spec + competitive
> survey. Authored by the Captain session; ratified by the operator.
> **Rebaselined 2026-05-31 against the v1.0.0 release** (`CHANGELOG.md`,
> develop tip `49ea06a`) — phase status below reflects what actually shipped,
> verified against develop code, not issue state. The phases, their order,
> and the retirement criterion are unchanged; only the done/remaining
> accounting moved. Active priority — see `CLAUDE.md ## Active roadmap`.

## Rebaseline summary (what v1.0.0 drained)

v1.0.0 shipped 2026-05-31. Against the original 2026-05-23 accounting:

- **P0 doctrine hardening — DRAINED.** Coder self-retry landed
  (`pub struct CoderSelfRetry` + `agent_contract.md ## CoderSelfRetry` +
  tests); the spec-cited verb rule is codified in
  `CLAUDE.md ## Brief discipline ### Spec-cited verbs` and captain-doctrine
  (#916/#918/#933/#938).
- **P1 foundation — mostly landed.** Executor-port foundation closed
  (#724/#725/#726/#727), memory substrate shipped (#790/#920/#945/#946/#1061),
  drift-audit fences shipped (#899/#1036/#1037/#1141 + INV-* anchors), daemon
  decomposed (`daemon.rs` 3,092 → **108** LOC facade; #968 + RFC-cleavage relocation briefs; #1395 "do-last" tracker still open),
  ra-query integrated (#925/#1104/#1105/#1241). Remaining: the multi-host
  backend (#728/#740, infra-gated), one memory slice (#922), per-context
  audit-passes (#908/#909), and the deferred marker-struct promotion
  (#1217/#1221).
- **P3 self-improvement — core landed, crew members pending.** The dreaming
  spine shipped (#599–#604, #631): lessons index, post-mortem clusterer,
  `LessonCouncil`, fence-proposer, `routine.tick`, `fleet.idle` + MetaCaptain
  dispatcher, `CrystallizingDrift`, the `agentry-self-dream-v0` topology. The
  individual diagnostic-crew *implementations* (#606–#610, #698, #702) have
  only their spec pre-council, not their runners.
- **The develop reseed is recovered.** EPIC #1396 closed (22 dropped fixes
  re-landed, e2e-validated #1403). Two residuals tracked separately: #1392
  (parked — git-remote-as-bus is the multi-host *to-be* path, not a live
  single-host defect) and #1395 (active certified-relocation cascade).

**Not yet drained:** P2 (Captain promotion) has not started; P3 crew members,
P4 spec maturation, and the P1 multi-host tail remain. The roadmap stays
active.

## Position

**agentry's defensible identity: the only autonomous coding system that
combines (a) PR-time mechanical doctrine enforcement (graph-specs equivalence
over `specs/concepts/`), (b) a queryable code-facts x-ray (cfdb) as the
secondary discovery channel, and (c) a brief-driven Captain+fleet that uses
its own pipeline to evolve that doctrine.**

No competitor combines those three:

- **OpenClaw / SWE-Agent / Codex CLI / Goose / Aider** — single-agent ReAct
  loops, NL contracts, no doctrine layer.
- **Ona** — fleet of *instances* (parallel sandboxed agents triggered by
  PR / webhook / schedule); role-typing inside the fleet is not exposed in
  public material; environment-as-contract (devcontainer + automations.yml)
  but no code-doctrine spec layer.
- **Replit Agent** — only public system with explicit role-typed fleet
  (manager / editor / verifier), but no spec equivalence layer; outpaces
  agentry on observability and product polish, not on doctrine.
- **Cursor 2.0** — *ensemble of 8 same-prompt clones* on isolated worktrees;
  pick best. Parallelism, not role-typing.
- **Devin 2.0** — interactive planner + persistent VM; strong self-PR rate
  (~1/3) but no doctrine layer.
- **Copilot Workspace** — per-task NL spec for human review; advisory, not
  PR-gate.
- **Claude Agent SDK** — ships the primitives (subagents, skills, hooks)
  leaving doctrine to the user. agentry is one possible answer to "what
  doctrine?"

The field is converging on parallelism (Cursor, Devin, Ona) and on
context-retrieval (Cody, Aider repo-map, Sweep PSI). It is **not** converging
on doctrine enforcement. That is agentry's lane — currently uncontested at
the level of mechanical PR-time equivalence.

Where competitors outpace agentry today: observability / trace UI,
IDE integration, reviewer ergonomics. These are productization gaps, not
architectural ones.

A cross-cutting conformance lens — `twelve-factor-conformance.md` — scores
agentry against humanlayer's *12-factor-agents*. Its finding reinforces the
position above: agentry already *exceeds* the architecture-shaped factors
(own-your-control-flow, small-focused-agents, structured-outputs) and the
real gaps cluster on one axis — durable, reducible state (factors 5/9/12,
owned by `RFC-fleet-self-regression-and-durable-traces`). It does not change
phase accounting or dispatch priority.

## What the original failure-rate diagnosis fixed

The 2026-05-23 survey identified the dominant failure mode as **single-shot
coder termination on first acceptance miss** combined with **Captain-authored
verbs invented out of thin air**. Both are now closed at the doctrine level:

1. **Runner now iterates.** `CoderSelfRetry` (bounded in-runner self-retry on
   acceptance + self-review failure, `DEFAULT_MAX_ATTEMPTS = 2`) shipped to
   develop with its `agent_contract.md ## CoderSelfRetry` anchor and tests.
2. **Captain derives verbs from specs.** The spec-cited verb rule is binding
   in `CLAUDE.md ## Brief discipline` (every `issue_body` verb cites the spec
   section that mandates it; invented verbs are refused), with the
   three-strike STOP and contract-anchor / quality-sensitive sub-rules.

These were the P0 deliverables. P0 is drained.

## Six phases

The order is engineering-honest: each phase unblocks the next.

### P0 — Doctrine hardening — **DONE**

**Goal (met):** the runner iterates; the Captain cites specs for every verb.

- ✅ `CoderSelfRetry` shipped (struct + `agent_contract.md ## CoderSelfRetry`
  H2 + tests on develop).
- ✅ Spec-cited verb rule binding in `CLAUDE.md` + captain-doctrine
  (#916/#918/#933/#938).

### P1 — Foundation (Tier 1) — **mostly landed**

**Goal:** the three structural unblock points that all downstream work
routes through.

- **#723 EPIC: Executor port (RFC #722) — foundation CLOSED.** #724
  (in-sandbox permit self-enforcement), #725 (Executor port +
  `LocalPodmanExecutor`), #726 (cfdb ban on execution tokens outside the
  executor), #727 (push disagreement-park to remote) all merged.
  **Remaining:** the multi-host backend — #728 (NomadExecutor + Tailscale
  mesh, two-host go/no-go gate) and #740 ((repo, sha)-node-agnostic
  materialization seam). Both are infra-gated and HITL-architectural, not
  lean autonomous briefs. This arc is what eventually un-parks #1392, and
  per-target-repo workflow variability (#189, deferred design question)
  stays blocked behind it.
- **#474 EPIC: memory substrate — SHIPPED bar one slice.** `LessonStore`
  port with Redis + Meilisearch adapters (contract-tested), `IntentIndexer`
  + `intent-indexer-runner` on `agentry-sleeptime-v0`, durable post-mortem /
  captain-ground reads, and a `captain memory` CLI (#790/#920/#945/#946/#1061).
  **Remaining:** #922 (M4 — `lessons-indexer-agentry` role: parse
  `.agentry/lessons.md` merges into `lessons:<slug>` Meilisearch on a
  webhook trigger; the role + runner do not exist on develop yet).
  The 2026-05-28 authority re-architecture (methodology library #1335,
  derivation roles #1337, method→skill graduation #1336) is **DRAFT**
  doctrine tracked under the doc-and-memory-doctrine thread — not part of
  the P0–P4 drain.
- **#897 RFC drift-audit foundation — SHIPPED.** `arch-check` cypher bans
  (#899: `arch-ban-raw-redis-cmd-outside-adapter`,
  `arch-ban-redis-streams-in-application`), `clippy::clone_on_ref_ptr` deny,
  the dead-detection scaffold, the bidirectional INV↔fence bijection
  meta-check (#1036/#1037/#1141), and INV-* operational-invariant anchors
  (#902–#906/#1140). **Remaining:** per-context audit-passes — #908
  (`precommit_callers_gate` pass + prime `docs/public_api_allowlist.toml`,
  still empty) and #909 (`captain audit-queue` subcommand, unstarted).
- **Daemon decomposition — LANDED.** RFC-orchestrator-runtime-cleavage +
  RFC-daemon-marker-promotion executed under the safe-splitting methodology;
  `daemon.rs` collapsed from 3,092 LOC to a **108-LOC facade**, with
  `boot`/`DaemonContext`, `dispatch_brief`, `fan_out_runs`, the
  `BriefSequencer` intake/projector loop relocated to `brief_sequencer.rs`,
  and `handle_brief`+`setup_brief` to `brief_execution_driver.rs`
  (#968 + RFC-cleavage relocation briefs; #1395 "do-last" tracker still
  open). **Remaining:** the certified-relocation cascade tail
  (safe-split #1419 open, #1420 open) and the **deferred** marker-struct →
  body-bearing-type promotion (#1217 spawner, #1221 brief-sequencer), which
  the RFC defers as constructor-injection design beyond relocation scope.
- **ra-query integration — SHIPPED** (closes the original "strategic gap to
  file" item). `RaQueryClient` helper + spec (#925), `quality-fast
  --ra-query-coverage` metric (#1104/#1105), and the ra-query MCP server in
  the coder tool pack (#1241). The remaining ra-query *consumers*
  (orphan-pub gate, dead-pub-check, god-fn detector #642) are tracked under
  their own issues.
- **Provisioning (infra-as-code) bounded context — foundation landed; RFC discharged
  (added by operator direction 2026-06-14).** The substrate contract — redis
  trio / `agentry-net` / images / spawn injection / the redeploy ceremony — is
  scattered across seed JSON, the justfile, and ~33 spawner string literals
  with no equivalence fence and no verification member (the #1268/#1270 ENOSPC
  and #2004 silent-degrade scars live here). `specs/concepts/provisioning.md` (+ the
  `provisioning*` crates) fold it into a 4-crate `provisioning` context (declarative `-model` leaf +
  reconcile engine + `-podman` adapter, infra/forge-agnostic by ports) with a
  deep behavioral verify battery as a hard gate, and a standalone substrate
  that bootstraps + self-verifies with no daemon and no briefs. Its structural
  home + phased slices are **cluster G** in `docs/roadmap/role-boundary-cut.md ## §3`
  (depends on that cut's cluster C engine-isolation; conformist neighbour of
  cluster D's Reconciler). The originating RFC is **obsolete** — discharged into
  `specs/concepts/provisioning.md` + the `provisioning*` crates; the successor design
  ledger is `RFC-declarative-workloads §8`.

### P2 — Captain promotion (Tier 2A) — **NOT STARTED (next frontier)**

**Goal:** the human Claude session leaves the dispatch loop. Captain
becomes a role. This is the next un-drained phase.

Sequence (engineering-honest):

- **#475 in-agentry composer role** — Captain runs as a role inside
  `agentry-self-host-v0`, not as a session. Groundwork exists (the
  `captain memory` CLI supplies compose-time intent/lesson retrieval), but
  the composer role-runner is not built.
- **#611 Officer roster v0 — archivist first** — long-term memory officer.
  Unstarted (no code on develop).
- **#612 Commandant promotion** — persistent Captain + stdin-daemon +
  must-decide-human taxonomy. Groundwork: coder-disagreement parking for
  operator decision (#1388, the autonomous self-review-disagreed policy)
  landed in the recovery.
- **#692 ops-dispatcher crew member** — auto-authors briefs from triggers,
  closing the loop where the *fleet* dispatches. ⚠️ **Slice A (the
  scaffold) was merged (#956) then DROPPED in the develop reseed** —
  `ops_dispatcher_runner.rs` is absent on develop and
  `meta_captain_dispatcher.rs` still routes `Trigger::FleetIdle` to the
  shared empty-crew arm. Needs rebuild (scaffold-then-fill: #948 is the
  fill). The spec exists — `dreaming.md ## DiagnosticCrew ### OpsDispatcher`.
- **#476 gateway: inbound chat surface** — a new `agentry-gateway` daemon
  translating `(channel, user, message)` → typed `Intent` events the
  in-agentry Captain consumes (and terminal verdicts back out). The inbound
  surface the composer (#475) reads from; precondition for an externally
  promptable Captain. Unstarted.
  - **Mid-flight disposition** (design note — borrowed from Hermes' gateway
    session-manager): a `(channel, user, message)` arriving while a brief is
    in-flight needs an explicit **interrupt / steer / queue** decision —
    preempt the running brief, thread the message in as steering, or queue it
    behind the current run — keyed off the message itself (an explicit
    `/interrupt` or `/steer`, else default-queue). The disposition lives in
    this daemon, between channel ingest and `Intent` emission; without it a
    concurrent message races the in-flight brief or is silently dropped.

**Open spec gap:** `spec(captain): MustDecideHuman taxonomy concept` — #612
references the taxonomy but no slice owns the spec yet.

### P3 — Self-improvement loop (Tier 2B) — **core landed, crew members pending**

**Goal:** the fleet generates its own work from observed drift. This is the
differentiator no peer has.

- **Dreaming spine — SHIPPED** (#599–#604, #631, #698 precursor):
  `MarkdownLessonsIndex`, a real post-mortem clusterer, `LessonCouncil`
  heuristic lenses with `LessonStatus`, an inline fence-proposer + anti-bias
  gate, the `routine.tick` cron emitter, the `fleet.idle` tracker +
  MetaCaptain dispatcher, and the `CrystallizingDrift` lesson kind — wired
  through `agentry-self-dream-v0`.
- **Diagnostic-crew members — NOT built (spec pre-council only).** #606
  cfdb-sweeper, #607 graph-specs-checker, #608 split-brain-hunter, #609
  clean-arch-auditor each have their `dreaming.md ## DiagnosticCrew` pass
  but no runner. #698 crystallizing-drift-hunter shipped only its precursor
  lesson-kind. #702 reproducer-judge-claude and #610 gate.violation (the
  `Trigger::GateViolation` variant exists but routes to the empty-crew arm)
  remain.
- **Spec maturation:** `LessonCouncil` is now a real H2; the DDD-flagged
  gaps — `DreamBrief`, `PostMortemPayload`, `CrewComposition` — are partial.
- **#927 pending-lesson triage UI** and **#928 lesson-to-rule promotion
  bridge** (`mcp__rules` cross-project layer) remain open.

**Deferred — P3-adjacent, NOT in the P0-P4 drain scope.** The **Fleet
Intelligence Substrate** (`docs/roadmap/intelligence-substrate-design.md`
— DRAFT, 10-lens council 2026-05-30) is a deterministic cross-brief
*valuation layer* (ranked priors, not fences). It EXTENDS `dreaming.md` /
`lessons.md` and parks behind restoring fleet operational health. Its
scheduled home is the next roadmap's B6/N2/N5/N6 spine — see
`docs/roadmap/next-self-extending-fleet.md`.

### P4 — Spec-side maturation (Tier 2C, parallel to P3) — **partial**

**Goal:** graph-specs covers what it currently cannot see.

- **#793 verb-coverage harvest EPIC — CLOSED.** The unfenced behavioral
  verbs in `daemon.rs` were harvested as part of the decomposition (the
  source `daemon.rs` is now a 108-LOC facade).
- **Per-context audit-passes** — #908 (`precommit_callers_gate`) and #909
  (`captain audit-queue`) remain (also tracked under P1 drift-audit).
- **graph-specs `report --verb-coverage` subcommand** — DELIVERED at the
  pinned graph-specs rev `f66ff89` (2026-05-31, #1379). It is a manual captain
  targeting tool, not CI-wired (`arch-check.sh` runs `check` only, per
  `RFC-drift-audit-cadence §8`); output is coarse pending per-context
  attribution. `RFC-drift-audit-cadence §4.1` Signal-1 precondition is now met.
- **Contested homonyms** — `validators::Finding`, `validators::Severity`,
  `coder_precommit::DoneGuard`. The doc-and-memory-doctrine thread filed
  two adjacent spec resolutions (#1478 `LessonStatus`↔`CouncilVerdict`,
  #1479 archivist) — that thread reached COUNCIL-COMPLETE
  (RFC-doc-and-memory-doctrine, 2026-05-31); its spec PR is gated on
  closing #1478 (B1) + #1479 (B2) before any dispatch.
- **Split over-specified contexts** — `registry.md` and `agent_contract.md`
  decomposition by bounded context. Not started.

### P5 — Productization parity (Tier 3, ongoing)

**Goal:** close the gap where Replit / Cursor / Workspace outpace us.

- **Observability / trace UI** — the current dashboard at `:7800` is
  functional but minimal. Replit ships LangSmith-grade trace inspection.
- **Cost & usage attribution (#2046)** — per-brief / per-model token +
  derived-USD accounting on the trace metric. agentry caps spend
  (`tokens/day` + `usd/day` standing-orders) and strategises the cheap
  verifier tier, but carries no attribution — the "delegate cheap work
  to cheap models" pillar is asserted, not measured. **Sequencing:
  #2046 unlocks the retrieval cluster.** The semantic-recall work
  (#2048 retrieval-layering; `next-next-admiral-captain-hierarchy.md`
  ranked-borrow #1/#3 embeddings) cannot be evaluated without per-brief
  token accounting to measure the retrieval lift (token efficiency +
  recall quality); cost attribution is the prerequisite, not parallel
  observability polish. The Meilisearch engine that will host the
  semantic layer is pinned at v1.10 (pre-GA vector store); the
  version-bump prerequisite — independent of this gate, and the one
  precursor-eligible piece — is captured in
  `docs/2026-06-14-meilisearch-engine-bump-precursor.md`.
- **Multi-language cfdb / graph-specs front** — META #52 declares PHP / TS
  as a parallel track. agentry's defensibility *requires* this:
  cfdb-Rust-only locks us out of the field.
- **IDE / CLI reach** — agentry is a daemon today. Captain CLI is solid
  but there is no editor-side experience. Not blocking; field-relevant.
- **Backend-identical sandbox contract test harness** — for #728 Nomad.
  Without it, LocalPodman / Nomad regressions land silently.

These are nice-to-haves until P0-P4 land. After P4, P5 becomes the
differentiator-amplifier.

## Hot spots — where the roadmap converges

Five files where 4+ EPICs converge — these need structural attention
regardless of phase order:

1. **`crates/orchestrator-runtime/src/daemon.rs`** — **RESOLVED.** Was
   3,092 LOC at roadmap authoring (the strongest convergence signal);
   RFC-orchestrator-runtime-cleavage + RFC-daemon-marker-promotion landed
   under the safe-splitting methodology and collapsed it to a **108-LOC
   facade**. Dispatch concerns now live in `brief_sequencer.rs`,
   `brief_execution_driver.rs`, and the owning modules. The deferred
   marker-struct → body-bearing promotion (#1217/#1221) is the only tail.
2. **`crates/agentry-role-runtime/`** (~10k LOC) — every cluster still
   routes through this; reviewer/ac-verifier runners are extracted, but
   the generic role-runner (#1092) and the reviewer-extraction (#1163)
   remain.
3. **MetaCaptain dispatcher + Trigger taxonomy** — the dispatcher shipped
   with empty-crew arms; C3 (crew #606–#610), C4 (#612), C5 (#698), C7
   (#610 gate.violation router) still fill those arms.
4. **`specs/concepts/spawner.md` + `brief_workspace.md` +
   `agent_contract.md`** — spec-ownership collisions concentrated here;
   `agent_contract.md` (24 H2s) still wants decomposition (P4).
5. **Captain authoring layer (session-Claude today)** — P2's whole point:
   replace the human-in-loop composer with a role. Unstarted.

## DNA score today

From the DDD spec survey, re-read post-v1.0.0:

| Strand | Score | Notes |
|---|---|---|
| cfdb | 9 / 10 | Structural spine of brief authoring, anchor validation, freshness. |
| dog-food | 8 / 10 | Self-host + self-dream + sleeptime topologies are live and default; the fleet now indexes its own lessons and runs a self-improvement loop. Still no `SelfHostTopology` H2. |
| graph-specs | 6 / 10 | CI gate is mandatory but mostly invisible in prose. Few specs cite it as load-bearing for their own correctness. |

Closing the dog-food and graph-specs gaps is implicit work across P3 + P4.

## Retirement criterion

P0-P4 fully drained. P5 (productization parity) is ongoing and does not
gate roadmap retirement.

**Standing as of 2026-05-31 (post-v1.0.0):**

| Phase | State |
|---|---|
| P0 doctrine | ✅ drained |
| P1 foundation | ◐ executor foundation + memory substrate + drift fences + daemon decomposition done; multi-host (#728/#740), #922, #908/#909, marker-promotion (#1217/#1221) remain |
| P2 Captain promotion | ☐ not started (next frontier; #692 Slice A needs rebuild post-reseed) |
| P3 self-improvement | ◐ spine done; crew members (#606–#610/#698/#702), triage UI (#927), rule bridge (#928) remain |
| P4 spec maturation | ◐ #793 done; #908/#909, verb-coverage subcommand, homonyms, context splits remain |

When the criterion is met, the operator acknowledges by editing
`CLAUDE.md ## Active roadmap` to point at the next roadmap
(`next-self-extending-fleet.md`) or marking the section dormant.

## Sources

- Backlog clustering: forge `yg/agentry` open issues as of 2026-05-23;
  rebaselined against open issues + `CHANGELOG.md` [1.0.0] on 2026-05-31.
- Doctrine: `CLAUDE.md`, `docs/captain-doctrine.md`,
  `docs/dogfood-protocol.md`, `docs/PROPOSAL.md`,
  `docs/rfc/{RFC-drift-audit-cadence, RFC-verb-coverage-harvest,
  RFC-runner-liveness-contract, RFC-orchestration-substrate,
  daemon-redis-connection-ownership}.md`.
- Spec inventory: 35 files under `specs/concepts/` + `specs/dialect.md`.
- Competitive scan: OpenHands, Devin 2.0, Cursor 2.0, Replit Agent 3/4,
  SWE-Agent, Aider, Codename Goose, Claude Agent SDK,
  Copilot Workspace, Ona.
