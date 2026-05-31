# 2026-05-23 Roadmap — the agentry way

> Captured 2026-05-23 after multi-agent backlog + doctrine + spec + competitive
> survey. Authored by the Captain session; ratified by the operator. Active
> priority — see `CLAUDE.md ## Active roadmap` for retirement criteria.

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

## What the 27/50 failure rate actually means

The dominant failure mode across recent dispatch is **single-shot coder
termination on first acceptance miss** combined with **Captain-authored verbs
invented out of thin air** (not spec-cited). The system is structurally
fragile in two places:

1. **Runner does not iterate.** Reviewer rework loop exists; coder rework
   loop on its own findings does not. (Fix in flight:
   `brf_work_coder_self_retry_bounded_loop_v2`, introducing
   `agent_contract.md ## CoderSelfRetry`.)
2. **Captain does not derive verbs from specs.** The discipline is in
   `CLAUDE.md ## Spec-first discipline` but routinely violated. Verbs that
   cite a spec section ship (PR #892); invented verbs fail (#888, #899).

Both are doctrine drift relative to the founding RFCs. The roadmap fixes
doctrine first.

## Six phases

The order is engineering-honest: each phase unblocks the next.

### P0 — Doctrine hardening (week 1, in progress)

**Goal:** the runner iterates; the Captain cites specs for every verb.

- **In flight:** `brf_work_coder_self_retry_bounded_loop_v2` — bounded
  in-runner self-retry on acceptance + self-review failure, anchored to a
  new `agent_contract.md ## CoderSelfRetry` H2 with `pub struct
  CoderSelfRetry` graph-specs anchor and `DEFAULT_MAX_ATTEMPTS = 2`.
- **New issue to file:** `feat(captain-doctrine): spec-cited verb rule,
  binding`. Codify what failed three times today: every verb in
  `issue_body` cites the spec section that mandates it; invented verbs are
  refused. Edit `agentry/CLAUDE.md ## Brief discipline`.

No new EPICs. This is hygiene.

### P1 — Foundation (Tier 1, 2-4 weeks)

**Goal:** the three structural unblock points that all downstream work
routes through.

- **#722 / #723 EPIC: Executor port** — `#724 → #725 → {#726, #727 → #740}
  → #728`. Retires the hardcoded execution path. Without this, multi-host
  backend (#728 Nomad + Tailscale) and per-target-repo variability (#189)
  stay blocked.
- **#474 + memory-architecture cluster: memory substrate, re-architected.**
  Per-target-repo lessons in Meilisearch (#474, M1–M5 mostly shipped). The
  2026-05-28 architecture doc (`docs/2026-05-28-memory-architecture.md`,
  PR #1339) corrects the substrate's design by **authority** (source-of-truth
  × visibility), not temperature: adds the **methodology library** (#1335 —
  the apex layer #474's fact-shaped schema lacks) and **derivation roles**
  (#1337 — re-derive intent/history/concept on demand, replacing the **#611
  archivist** whose stored-session-digest design is L5-danger per the cut).
  Maturation (method→skill graduation #1336, N5 tier re-spec #1338) defers to
  the next roadmap's N5. Engineering-honest precondition for Captain promotion
  (#475 / #476).
- **#897 RFC + #899 + #901: Drift-audit foundation** — `cargo clippy
  -D dead_code` + `cargo machete` + `arch-dead-*.cypher` loop stanza +
  `INV-<context>-<anchor>` pattern. The mechanism every per-context
  audit-pass (#902-#909) depends on.
- **Daemon body relocation (RFC-daemon-marker-promotion, ratified
  2026-05-26).** Per `daemon.rs:29-46, 49-62` marker doc-comments, the
  cleavage-anchored body relocation is the next step after
  RFC-orchestrator-runtime-cleavage (landed). RFC:
  `docs/rfc/RFC-daemon-marker-promotion.md`. Relocates body-bearing
  fns out of `daemon.rs` into owning modules (`brief_sequencer.rs`,
  `brief_execution_driver.rs`, `outcome_processing.rs`,
  `rework_dispatch.rs`, `chain_trigger.rs`, `precondition.rs`,
  `materialization.rs`, `repo_resolution.rs`); markers move with
  their owning modules; `daemon.rs` collapses to a thin facade.
  **Marker-struct promotion to body-bearing types is DEFERRED** to
  a future RFC per dry-run finding — constructor-injection design
  exceeds body-relocation scope. **Reduces blast radius of P2
  dispatch changes by giving dispatch concerns a defined home
  other than `daemon.rs`.** 14-PR landing sequence (10 Steps with
  Step 6 sub-split 6a/6b-1/6b-2/6b-3/6c).

**Strategic gap to file as new EPIC:** `feat(ra-query): integration EPIC`.
META #52 calls ra-query "priority #1, the next external project test of
agentry," but no issue tracks it. agentry's whole pre-commit story
(orphan-pub gate, dead-pub-check, future godfn detector) consumes
ra-query. Without an explicit EPIC, the dependency is invisible.

### P2 — Captain promotion (Tier 2A, 3-6 weeks)

**Goal:** the human Claude session leaves the dispatch loop. Captain
becomes a role.

Sequence (engineering-honest):

- **#474 (P1)** → **#475 in-agentry composer role** — Captain runs as a
  role inside `agentry-self-host-v0`, not as a session. Reads forge
  issues, runs spec-first discovery, authors verbs, dispatches sub-briefs.
- **#611 Officer roster v0 — archivist first** — long-term memory officer;
  specialises the Captain on context retention.
- **#612 Commandant promotion** — persistent Captain + stdin-daemon +
  must-decide-human taxonomy. Replaces session-Claude as composer for
  sustained operation.
- **#692 ops-dispatcher dreaming crew member** — auto-authors briefs from
  triggers. Closes the loop where the Captain does not dispatch; the
  *fleet* dispatches.

**New issue:** `spec(captain): MustDecideHuman taxonomy concept`. #612
references the taxonomy but no slice owns it. Without the spec, the
implementation will scatter.

### P3 — Self-improvement loop (Tier 2B, 4-8 weeks)

**Goal:** the fleet generates its own work from observed drift. This is
the differentiator no peer has.

- **MetaCaptain dispatcher + Trigger taxonomy** (parent EPIC chain
  #598 / #603 / #604).
- **Dreaming crew members**: #606 cfdb-sweeper, #607 graph-specs-checker,
  #608 split-brain-hunter, #609 clean-arch-auditor, #610 gate.violation,
  #698 crystallizing-drift-hunter, #702 reproducer-judge-claude. Each is a
  small role that watches one drift class and emits Lessons.
- **Spec maturation:** `dreaming.md` currently has 3 H2s (`Trigger`,
  `MetaCaptain`, `DiagnosticCrew`) for the entire self-improvement loop.
  The DDD survey identifies this as the *largest doctrine-clarity gap in
  the corpus*. Add H2s for `DreamBrief`, `LessonCouncil`,
  `PostMortemPayload`, `CrewComposition` so the dream → lesson → rule
  loop is graph-specs-enforced.

**New issue:** `feat(observability): pending-lesson triage UI`. The
dreaming arc emits Provisional Lessons with no defined consumer beyond
the fence-proposer. Operator needs an inspection / promotion surface
(dashboard or `captain lessons` subcommand).

**New issue:** `feat(rules): lesson-to-rule promotion bridge`. Once
Lessons are usable, the cross-project bridge (`mcp__rules`) lets one
project's lessons fence another's. Not in backlog.

**Deferred — P3-adjacent, NOT in the P0-P4 drain scope.** The **Fleet
Intelligence Substrate** (`docs/roadmap/intelligence-substrate-design.md`
— DRAFT, 10-lens council 2026-05-30) is a deterministic cross-brief
*valuation layer*: it turns per-brief `BriefOutcome` records into ranked
priors ("smart feedback"), not fences. It EXTENDS `dreaming.md` /
`lessons.md` (#474, #698) rather than adding a cluster, and its own scope
gate parks it behind restoring fleet operational health (~10-40% → >70%
post-#1270). It does **not** gate this roadmap's retirement. Its scheduled
home is the next roadmap's B6/N2/N5/N6 spine — see
`docs/roadmap/next-self-extending-fleet.md ## Fleet Intelligence Substrate
(cross-cluster valuation spine)`.

### P4 — Spec-side maturation (Tier 2C, parallel to P3)

**Goal:** graph-specs covers what it currently cannot see.

- **#793 verb-coverage harvest EPIC** — drains the unfenced behavioral
  verbs across `daemon.rs` (2,643 LOC, 31 verbs, 0 pub-types — 100%
  invisible to today's noun-vaccine).
- **#901-#909 per-context audit-passes** — one PR per context,
  INV-anchored.
- **graph-specs `report --verb-coverage` subcommand** —
  `RFC-drift-audit-cadence §4.1` declares this PRECONDITION explicitly;
  deferred today. Without it, drift-audit's signal #1 (X-ray threshold)
  stays inert.
- **Resolve the three contested homonyms**: `validators::Finding`,
  `validators::Severity`, `coder_precommit::DoneGuard` — flagged for
  council escalation in `RFC-verb-coverage-harvest §7.1`; none resolved.
- **Split over-specified contexts**: `registry.md` (28 H2s, ≥3 distinct
  concerns) and `agent_contract.md` (24 H2s, payload-specific types).
  Decompose by bounded context.

### P5 — Productization parity (Tier 3, ongoing)

**Goal:** close the gap where Replit / Cursor / Workspace outpace us.

- **Observability / trace UI** — the current dashboard at `:7800` is
  functional but minimal. Replit ships LangSmith-grade trace inspection.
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

1. **`crates/orchestrator-runtime/src/daemon.rs`** (3,092 LOC at
   develop tip 60bc183; was 2,643 at roadmap authoring) — touched by
   C1, C2, C5, C6, C8. Strongest signal. **Status (2026-05-26):**
   `RFC-orchestrator-runtime-cleavage` ratified + all 9 steps landed
   (spec H2s + ports + adapter relocation + cfdb fences).
   `RFC-daemon-marker-promotion` ratified 2026-05-26; 14-PR cascade
   in flight (see P1 bullet). Post-cascade target: `daemon.rs` ≤300
   LOC thin facade.
2. **`crates/agentry-role-runtime/`** (10,476 LOC) — every cluster routes
   through this.
3. **MetaCaptain dispatcher + Trigger taxonomy** — C3 (crew), C4 (#612
   consumer), C5 (#698 consumer), C7 (gate.violation router).
4. **`specs/concepts/spawner.md` + `brief_workspace.md` +
   `agent_contract.md`** — spec-ownership collisions concentrated here.
5. **Captain authoring layer (session-Claude today)** — every route
   points at "replace the human-in-loop composer with a role."

## DNA score today

From the DDD spec survey:

| Strand | Score | Notes |
|---|---|---|
| cfdb | 9 / 10 | Structural spine of brief authoring, anchor validation, freshness. |
| dog-food | 7 / 10 | Self-host topology is the default in `BriefContext`, but no `SelfHostTopology` H2 yet exists. |
| graph-specs | 6 / 10 | CI gate is mandatory but mostly invisible in prose. Few specs cite it as load-bearing for their own correctness. |

Closing the dog-food and graph-specs gaps is implicit work across P3 + P4.

## Retirement criterion

P0-P4 fully drained. P5 (productization parity) is ongoing and does not
gate roadmap retirement. When the criterion is met, the operator
acknowledges by editing `CLAUDE.md ## Active roadmap` to point at the
next roadmap (or marking the section dormant).

## Sources

- Backlog clustering: forge `yg/agentry` open issues as of 2026-05-23.
- Doctrine: `CLAUDE.md`, `docs/captain-doctrine.md`,
  `docs/dogfood-protocol.md`, `docs/PROPOSAL.md`,
  `docs/rfc/{RFC-drift-audit-cadence, RFC-verb-coverage-harvest,
  RFC-runner-liveness-contract, RFC-orchestration-substrate,
  daemon-redis-connection-ownership}.md`.
- Spec inventory: 35 files under `specs/concepts/` + `specs/dialect.md`.
- Competitive scan: OpenHands, Devin 2.0, Cursor 2.0, Replit Agent 3/4,
  SWE-Agent, Aider, Codename Goose, Claude Agent SDK,
  Copilot Workspace, Ona.
