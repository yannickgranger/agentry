# RFC: orchestrator-runtime crate topology — tiering the leaf

**Status: DRAFT — pre-council.** Authored 2026-06-11 from a three-leg
discovery (code map, backlog archaeology, git archaeology) of the
2026-06 technical-debt audit's cluster 1 ("orchestrator-runtime is a
god-crate"). This draft frames the decision space for a council; nothing
here is ratified. Settled questions from prior RFCs stay settled.

**Lineage.**

- `RFC-orchestrator-runtime-cleavage.md` (ratified 2026-05-24) — fixed
  the bounded-context misalignment INSIDE the crate (BriefSequencer,
  DispatchOnLanding, BriefExecutionDriver, TraceWriter/TraceReader,
  DolEmitPort/DolRecordPort). Its non-goals list "crate splits"
  verbatim: the single-crate `orchestrator-runtime` stayed intact by
  design. This RFC is the deferred follow-on.
- `RFC-daemon-marker-promotion.md` (ratified 2026-05-26) — drained
  `daemon.rs` to a ~109-LOC facade. Module-level homes now exist for
  every bounded context this RFC would move.
- **#1032 (closed 2026-05-25, "no-extraction-warranted")** — the
  captain-CLI crate extraction was measured and rejected. §2 engages
  that decision directly; this RFC does not relitigate what #1032
  settled, it argues from dimensions #1032 explicitly did not measure.
- `RFC-spec-concept-extraction.md` — the mandatory Spec PR → Code PR →
  Fence PR triplet methodology and anti-dead-artifact discipline that
  any landing sequence here inherits.

## §1 Problem — three distinct costs conflated under "god-crate"

`orchestrator-runtime` today (develop, 2026-06-11): **25.9k LOC, 58 src
files, 50 pub modules, 30 direct dependencies, 4 binaries, 145 test
files — one compilation unit.** The 2026-06 audit names it the
workspace's top debt cluster. The pain decomposes into three costs that
must be priced separately, because they have different fixes:

**P-1 — Change-reason coupling (CCP violation at crate granularity).**
The crate carries at least ten independently-evolving concerns: brief
sequencing, per-brief FSM driving, container spawning/executor, lifecycle
+ reaper redis adapters, intake validation + anchors, captain authoring
CLI, ops CLI, dreaming/schedulers, registry seeding, SQLite
observability, workspace + permits, memory substrate. Git archaeology
confirms the pressure is real and asymmetric: **54% of the last month's
runtime commits are `bin/captain.rs`** (audit-queue, captain-tick,
direct-bless, decide-banner), while spawner/lifecycle changed for
unrelated daemon reasons. Every one of those changes versions, compiles,
and ships the other nine concerns.

**P-2 — Fleet verifier scope: crate granularity IS test-scoping
granularity.** `quality-mech` (the per-brief mechanical verifier) scopes
its compile + test to the closure of CHANGED CRATES. With one mega-crate,
that scoping buys nothing for the majority of fleet briefs: a one-module
brief (e.g. #1787b1, three files in reaper/resume/projector) compiles the
whole 25.9k-LOC crate, links all 4 binaries, and runs all 145 test files.
The ~800s verifier floor that every brief budget must absorb (see
`CLAUDE.md ### Per-brief budget evaluation`) is partly THIS. Crate
boundaries are the only lever `quality-mech` respects — module boundaries
are invisible to it. This dimension did not exist in #1032's frame
(measured before the fleet's per-brief verifier economics were
doctrine).

**P-3 — Dependency fan-out: 30 direct deps against the 20-dep wall.**
The only fan-out finding in the workspace (`workspace-map scan`,
advisory for agentry). Attribution shows the tail is single-cluster:
`meilisearch-sdk` (2 modules: memory_init/memory_query),
`croner` (4: the tick schedulers + idle tracker), `rusqlite`
(2: state/projector), `anyhow` (captain bin only), `reqwest`'s
**`blocking` feature** (captain_freshness only — a latent
async-deadlock hazard compiled into the daemon's crate; safe today only
because its caller is CLI-side), `tempfile`, `humantime`. Each is paid
by all 4 binaries.

**What this RFC is NOT claiming:** that developer iterative compile time
is the pain. #1032 measured that and it holds (§2).

## §2 What #1032 settled — and the dimensions it did not measure

#1032's closing analysis (2026-05-25) found: (a) `orchestrator-runtime`
is a workspace **leaf** — no sibling crate imports it, so extraction
removes no dep edges; (b) the captain build is **third-party-dominated**
(runtime's own compile ≈ 6s of 43s); (c) captain imports three
**shared-with-daemon** items (`daemon::default_work_root`,
`intake_validation::resolve_commit_sha`,
`materialization::{materialize, MaterializeOutcome}`), so extraction
forces either a shared crate (medium refactor) or a captain→runtime dep
(negates the savings). Decision: no extraction; revisit when a listed
trigger fires.

All three findings are still true and this RFC treats them as ground
truth. What #1032 did NOT measure:

1. **P-2 (verifier scope).** #1032 priced the human developer's
   iterative loop. The fleet's loop is different: every brief pays a
   full-crate compile + 145-test-file run inside
   `reviewer-mechanical-agentry`, per attempt, per rework. Crate
   partitioning is the only mechanism that shrinks it.
2. **P-1 (CCP).** #1032 priced build seconds, not blast radius of
   change-reasons. The 54%-captain commit concentration postdates it.
3. **P-3 (fan-out).** Not in #1032's frame at all.
4. **#1032's own revisit trigger** — "the shared module surface
   (`default_work_root` + `resolve_commit_sha` + `materialize`) is
   independently moved to a shared crate for unrelated reasons,
   eliminating path (a)'s setup cost." §4's Option B proposes exactly
   that move, motivated by P-1/P-2, which arms the trigger.

## §3 Goals and non-goals

**Goals.**

- Partition `orchestrator-runtime` into compile-bounded tiers aligned
  with the bounded contexts the cleavage RFC already established, such
  that: a captain-CLI brief verifies without compiling the daemon; a
  daemon brief verifies without compiling the captain CLI; single-tier
  deps (meilisearch, croner, rusqlite, blocking-reqwest, anyhow) leave
  the daemon's manifest.
- Keep behaviour byte-identical. Pure `MOVE` at code level; no logic
  edits ride along.
- Land under the spec-concept-extraction triplet (Spec PR → Code PR →
  Fence PR) with the cleavage's anti-dead-artifact invariants.

**Non-goals.**

- The FSM engine living in `orchestrator-types` (`lifecycle.rs::handle`,
  606 LOC — audit cluster 2). Different crate, different RFC.
- The `coder-precommit` → `agentry-role-runtime` thin dependency (audit
  cluster 4). Different seam, separate (smaller) decision.
- God-FILE splits inside modules (spawner.rs 2,572 LOC etc.) — module
  internal hygiene, briefable without an RFC.
- New ports/abstractions beyond what a crate move mechanically requires.
  The Executor port, lifecycle ports, and DOL ports are settled.
- Renaming bounded contexts or revising `specs/concepts/` ownership.
  Crate paths change; concept ownership does not.

## §4 Options

### Option A — leaf-cluster extractions only (no shared-substrate move)

Extract only clusters with zero shared-with-daemon imports:

- `orchestrator-observe` — projector.rs, state.rs, dispatch_latency.rs,
  cli_agents (consumer) — takes `rusqlite`.
  *(delivery.rs stays: written from the lifecycle hot path.)*
- `orchestrator-memory` — memory_init.rs, memory_query.rs — takes
  `meilisearch-sdk`.

Pros: no design tension, small PRs, sheds 2 heavy deps. Cons: does not
touch P-1's main axis (captain), barely moves P-2 (the daemon tier keeps
~22k LOC); fan-out drops ~3-4, still over the wall. **Insufficient
alone.**

### Option B — three-tier cut (recommended shape)

```
orchestrator-types          (unchanged — shared kernel)
orchestrator-infra          (unchanged — redis/config adapters)
orchestrator-shared   NEW   default_work_root, resolve_commit_sha,
                            materialization, anchor_resolver
                            (the captain∩daemon substrate; #1032 path-a)
orchestrator-runtime        daemon core: orchestratord bin + sequencer,
                            execution driver, lifecycle+reaper, spawner/
                            executor, intake, DOL, workspace, permits,
                            watchdog, dreaming/schedulers, seed/registry,
                            delivery, fsm_merge_status, daemon_resume
orchestrator-captain  NEW   captain bin + captain_freshness,
                            captain_ground, captain_new_spec, cli_decide,
                            cli_audit_queue, dispatch_preflight,
                            memory_init, memory_query
                            (takes meilisearch-sdk, anyhow,
                            blocking-reqwest with it)
orchestrator-ops-cli  NEW   orchestrator bin + agentry-workspace bin +
                            cli_abort, cli_roles, cli_teams,
                            submit_shape_check (+ cli_agents if Option A's
                            observe crate is not cut)
```

Dependency direction: `captain` and `ops-cli` depend on `types`,
`infra`, `shared` — **and on `runtime` ONLY if a named import survives
the shared-substrate move** (target: they do not). `runtime` depends on
`shared`. No crate depends on `captain`/`ops-cli` (they stay leaves).

Pros: resolves P-1 along its measured axis (captain velocity decouples
from daemon), P-2 (captain briefs verify against a ~4k-LOC tier; daemon
briefs stop compiling clap/meilisearch/captain tests), P-3 (runtime
sheds clap, meilisearch-sdk, anyhow, blocking-reqwest, rusqlite-if-A,
tempfile → under or near the wall). Arms and satisfies #1032's revisit
trigger rather than contradicting its data.
Cons: `orchestrator-shared` is a new always-compiled crate (+1 crate
edge, ~2s per #1032); `cli_abort` imports `daemon_resume`/`spawner`/
`workspace` (ops-cli → runtime edge is REAL today — see contested C-3);
graph-specs/cfdb qname prefixes change for every moved pub item, so each
Code PR carries its fence/spec-fence updates in the same PR.

### Option C — status quo + fences only

Reject: leaves P-1/P-2/P-3 untouched; the audit finding re-files itself
next quarter. Listed for completeness.

## §5 Recommendation

Option **B**, phased, with Option A's two leaf extractions folded into
Phase 1 (they are B-compatible and tension-free):

- **Phase 0 — measure (re-arm #1032's baseline).** `cargo build
  --workspace --timings` cold + warm; per-binary link times; current
  `quality-mech` wall-clock on a representative daemon-tier brief and a
  captain-tier brief (harvest from recent trace streams). Recorded in
  the EPIC. No code.
- **Phase 1 — leaf clusters.** `orchestrator-observe`,
  `orchestrator-memory` (Option A scope). Two briefs, no contested
  design.
- **Phase 2 — `orchestrator-shared`.** Move `materialization`,
  `anchor_resolver`, `resolve_commit_sha`, `default_work_root`. This is
  the #1032 path-(a) refactor, now motivated by P-1/P-2. Spec PR
  precedes (concept ownership does not move; prose cites new paths).
- **Phase 3 — `orchestrator-captain`.** The captain bin + captain-side
  modules. Gate: zero `orchestrator_runtime::` imports remain in the
  moved code (else the move is not ready — re-examine, do not add the
  dep edge).
- **Phase 4 — `orchestrator-ops-cli`.** Contested (C-3); council may
  drop Phase 4 entirely if the cli_abort coupling makes it net-negative.
- **Phase 5 — re-measure + fences.** Compare against Phase 0. Land the
  dependency-direction fences (cfdb/cargo-deny: no `captain` ←
  anything; no `runtime` → `captain`/`ops-cli`; fan-out re-scan).

Each phase: one or more fleet briefs per the triplet methodology;
budget-sized per `CLAUDE.md` (crate moves are large-read-surface
briefs); `redeploy_required` on every phase touching binaries.

## §6 Contested items for council

- **C-1 — Does P-2 (verifier scope) actually dominate?** The ~800s
  verifier floor includes container boot + review LLM time, not only
  cargo. Phase 0 must attribute it before Phase 2+ is justified. If
  cargo-in-verifier is <20% of the floor, Option A alone may be the
  right stop.
- **C-2 — `orchestrator-shared` contents.** `materialization` is
  consumed by intake (daemon) and captain; `anchor_resolver` by intake
  and `captain ground`. Moving intake-adjacent code into a shared crate
  must not drag `intake_validation` itself (it stays daemon-side;
  #1041's IntakePort is orthogonal and stays deferred).
- **C-3 — ops-cli tier viability.** `cli_abort` reaches
  `daemon_resume`, `spawner::container_name`, `workspace` — daemon
  internals. Either those surfaces gain a narrow shared seam (more
  design) or the `orchestrator` bin stays in the runtime crate (Phase 4
  dropped, clap stays in runtime's manifest).
- **C-4 — watchdog and dreaming placement.** Watchdog imports spawner +
  state; schedulers are daemon-spawned tasks. Default: all stay in
  runtime (this RFC does not extract them). Council may price an
  `orchestrator-dreaming` tier; croner alone does not justify it.
- **C-5 — naming.** `orchestrator-*` vs `agentry-*` prefix for the new
  crates (workspace has both conventions).
- **C-6 — graph-specs/cfdb mechanical load.** Every moved pub item
  changes qname prefix: cfdb fences and premise anchors citing
  `orchestrator_runtime::*` qnames must update in the same PR. Inventory
  required at Phase-brief framing time.

## §7 Deferred-issue reconciliation

| Issue | Relation |
|---|---|
| #1032 (closed, no-extraction) | Superseded only via its own revisit trigger; Phase 2 arms it. Phase 0 re-baselines its measurement. |
| #1033 (closed) | `captain_cli.md` landed — the captain tier has its bounded-context spec; precondition satisfied. |
| #1217 / #1221 (marker promotion) | Orthogonal; unaffected by crate moves; may land before or after. |
| #1036 / #1037 (redis-stream/raw-cmd fences) | Unaffected; violator lists keep their (new) qnames per C-6. |
| #1041 (IntakePort) | Stays deferred; C-2 explicitly keeps intake out of `orchestrator-shared`. |
| Audit clusters 2 & 4 | Out of scope here (§3); separate RFCs/briefs. |

## §8 Enforcement (lands with the final phase, per ban-rule discipline)

- Dependency-direction fence: `orchestrator-captain` and
  `orchestrator-ops-cli` are never depended upon; `orchestrator-runtime`
  never depends on them. (cargo-deny `bans` graph or cfdb rule —
  mechanism chosen at fence-PR time.)
- Fan-out: `orchestrator-runtime` manifest back under the 20-dep wall is
  the Phase-5 acceptance check, not a ratchet file.
- graph-specs `0 violations` at every phase boundary (two-way: headings
  follow their pub items to wherever the items live).
