# RFC: orchestrator-runtime crate topology — tiering the leaf

**Status: v2 — COUNCIL-RATIFIED 2026-06-11** (5 lenses: ddd, clean-arch,
solid, rust-systems, pragmatist; unanimous after one rebuttal round).
v1 was the Captain's pre-council draft from the three-leg discovery
(code map, backlog archaeology, git archaeology) of the 2026-06
technical-debt audit's cluster 1. The contested-item ledger and its
resolutions are §6. Settled questions from prior RFCs stay settled.

**Lineage.**

- `RFC-orchestrator-runtime-cleavage.md` (ratified 2026-05-24) — fixed
  the bounded-context misalignment INSIDE the crate (BriefSequencer,
  DispatchOnLanding, BriefExecutionDriver, TraceWriter/TraceReader,
  DolEmitPort/DolRecordPort). Its non-goals list "crate splits"
  verbatim: the single-crate `orchestrator-runtime` stayed intact by
  design. This RFC is the deferred follow-on.
- `RFC-daemon-marker-promotion.md` (ratified 2026-05-26) — drained
  `daemon.rs` to a ~109-LOC facade. Module-level homes now exist for
  every bounded context this RFC moves.
- **#1032 (closed 2026-05-25, "no-extraction-warranted")** — the
  captain-CLI crate extraction was measured and rejected. §2 engages
  that decision directly; this RFC argues from dimensions #1032 did not
  measure, and Phase 2 arms #1032's own revisit trigger.
- `RFC-spec-concept-extraction.md` — the mandatory Spec PR → Code PR →
  Fence PR triplet methodology and anti-dead-artifact discipline that
  the landing sequence inherits.

## §1 Problem — three distinct costs conflated under "god-crate"

`orchestrator-runtime` today (develop, 2026-06-11): **25.9k LOC, 58 src
files, 50 pub modules, 30 direct dependencies, 4 binaries, 145 test
files — one compilation unit.** The pain decomposes into three costs
with different fixes:

**P-1 — Change-reason coupling (CCP violation at crate granularity).**
At least ten independently-evolving concerns version, compile, and ship
together. Git archaeology: **54% of the last month's runtime commits
are `bin/captain.rs`** (audit-queue, captain-tick, direct-bless,
decide-banner) while spawner/lifecycle changed for unrelated daemon
reasons. The captain tier's co-reuse is clean: the captain bin consumes
all of its candidate modules directly (CRP ≈ 100% — solid lens).

**P-2 — Fleet verifier scope: crate granularity IS test-scoping
granularity.** `quality-mech` (the per-brief mechanical verifier) scopes
compile + test to the closure of CHANGED CRATES; module boundaries are
invisible to it. With one mega-crate, a one-module brief compiles the
whole 25.9k-LOC crate, links 4 binaries, and runs 145 test files — per
attempt, per rework. Council quantification (rust-systems): the
cargo-attributable gain per daemon-tier brief from the split is roughly
**8–15s, not a factor of two** — tokio/serde dominate the workspace dep
graph regardless. Real across hundreds of briefs, but it must be
attributed before the heavier phases are committed (Phase 0).

**P-3 — Dependency fan-out: 30 direct deps against the 20-dep wall**
(advisory, `workspace-map scan`; the workspace's only fan-out finding).
Verified single-cluster tails: `meilisearch-sdk` (2 modules), `croner`
(4), `rusqlite` (1 module: state.rs), `anyhow` (captain bin),
`reqwest`'s **`blocking` feature** (captain_freshness only). The
blocking-reqwest case is more than fan-out: a blocking HTTP client that
panics inside a tokio context is compiled into the daemon's crate, safe
today only because its sole caller is CLI-side. The captain move
structurally retires the hazard (clean-arch + rust-systems, confirmed
council-wide; it tipped the pragmatist's R1 concession).

**What this RFC is NOT claiming:** that developer iterative compile time
is the pain. #1032 measured that and it holds (§2).

## §2 What #1032 settled — and the dimensions it did not measure

#1032's closing analysis (2026-05-25) found: (a) `orchestrator-runtime`
is a workspace **leaf** — extraction removes no dep edges; (b) the
captain build is **third-party-dominated** (runtime's own compile ≈ 6s
of 43s); (c) captain imports three shared-with-daemon items
(`default_work_root`, `resolve_commit_sha`,
`materialization::{materialize, MaterializeOutcome}`), so extraction
forces either a shared crate or a captain→runtime dep. Decision: no
extraction; revisit triggers listed.

All three findings remain true and ratified ground truth. The
dimensions #1032 did not measure: P-2 (the fleet's verifier loop did
not exist as doctrine in #1032's frame), P-1's churn concentration
(postdates it), P-3 (out of frame). Phase 2 of this RFC performs
exactly the move #1032's own revisit trigger names ("the shared module
surface is independently moved to a shared crate for unrelated
reasons"), motivated by P-1/P-2.

## §3 Goals and non-goals

**Goals.**

- Partition `orchestrator-runtime` into compile-bounded tiers aligned
  with the bounded contexts the cleavage RFC established, such that: a
  captain-tier brief verifies without compiling the daemon; a daemon
  brief verifies without compiling the captain CLI; single-tier deps
  (meilisearch, rusqlite, blocking-reqwest, anyhow) leave the daemon's
  manifest.
- Behaviour byte-identical. Pure `MOVE` at code level (plus the one
  mandated severing refactor, §5 Phase 2a); no logic edits ride along.
- Land under the spec-concept-extraction triplet with the cleavage's
  anti-dead-artifact invariants.

**Non-goals** (council-confirmed):

- The FSM engine in `orchestrator-types` (audit cluster 2) — separate
  RFC.
- The `coder-precommit` → `agentry-role-runtime` thin dependency (audit
  cluster 4) — separate, smaller decision.
- God-FILE splits inside modules — briefable without an RFC.
- New ports/abstractions beyond what a crate move mechanically requires.
- **No `orchestrator-ops-cli` crate** (v1 Phase 4 — dropped 5/5, §6 C-3).
- **No `orchestrator-dreaming` and no `orchestrator-watchdog` crate**
  (§6 C-4/R3 — pragmatist's watchdog amendment retracted).
- Renaming bounded contexts or revising `specs/concepts/` ownership.
  Crate paths change; concept ownership does not.

## §4 Ratified target topology

```
orchestrator-types            (unchanged — shared kernel)
orchestrator-infra            (unchanged — redis/config adapters)

orchestrator-materialization  NEW  the repo_materialization bounded
                                   context as a crate: materialization.rs
                                   (post-severing), default_work_root
                                   (from brief_sequencer.rs:66; daemon.rs
                                   re-export retargets), resolve_commit_sha
                                   (from intake_validation.rs — already
                                   called BY materialization.rs:363).
                                   Deps: orchestrator-types + stdlib ONLY.

orchestrator-observe          NEW  projector.rs, state.rs,
                                   dispatch_latency.rs (+ cli_agents
                                   consumer surface). Takes rusqlite.
                                   delivery.rs STAYS in runtime (written
                                   from the lifecycle hot path).

orchestrator-memory           NEW  memory_init.rs, memory_query.rs.
                                   Takes meilisearch-sdk.

orchestrator-runtime               daemon core: orchestratord bin +
                                   orchestrator bin + agentry-workspace
                                   bin; sequencer, execution driver,
                                   lifecycle+reaper, spawner/executor,
                                   intake validation + anchor_resolver,
                                   DOL, workspace, permits, watchdog,
                                   dreaming/schedulers, seed/registry,
                                   delivery, fsm_merge_status,
                                   daemon_resume, cli_abort/roles/teams.

orchestrator-captain          NEW  captain bin + captain_freshness,
                                   captain_ground, captain_new_spec,
                                   cli_decide, cli_audit_queue,
                                   dispatch_preflight. Takes anyhow and
                                   reqwest's blocking feature with it.
```

Dependency direction: `captain` → {`materialization`, `memory`,
`types`, `infra`}; `runtime` → {`materialization`, `observe`, `types`,
`infra`}; `observe`/`memory`/`materialization` → {`types`(, `infra`
where unavoidable)} only. **No crate depends on `orchestrator-captain`.
`orchestrator-runtime` never depends on `captain`.** Phase 3 gate: zero
`orchestrator_runtime::` imports remain in moved captain code.

Why `orchestrator-materialization` and not "shared": the contents are
ONE bounded context — `repo_materialization.md`'s cache identity (the
snapshot cache root `default_work_root` defines, the ref-pinning
`resolve_commit_sha` performs at materialization.rs:363, the
content-addressed `materialize` itself). A "shared" crate screams
nothing (clean-arch C-5); this one screams its context. The
adjudicated facts that shaped it: `anchor_resolver` has NO captain
consumer (it stays daemon-side with intake); `default_work_root`
divergence between captain and daemon would split-brain the cache, so
it travels with the cache-identity owner; `resolve_commit_sha` is
materialization-internal, so duplicating it captain-side would create a
second resolver beside a canonical exported one (R2, 5/5 after
adjudication).

Zone-of-Pain note (solid, withdrawn objection): a concrete 2-dependent
crate is acceptable here because both dependents change for the same
reason the crate changes — CCP arguing FOR co-location; the
`orchestrator-types` pathology (broad dependents, disconnected change
reasons) does not transfer.

## §5 Ratified landing sequence

- **Phase 0 — measure (MANDATORY GATE).** Attribute the verifier floor:
  cargo-in-verifier share of wall-clock for a representative daemon-tier
  and captain-tier brief (harvest recent trace streams), plus
  `cargo build --workspace --timings` cold/warm baseline. **Gate: Phases
  2+3 dispatch only if cargo-in-verifier > 20% of the ~800s floor.**
  If under 20%: ship Phases 1 only, and Phases 2+3 unblock later only
  when BOTH (a) `RFC-captain-mission-and-valuation-seam` is ratified in
  develop AND (b) the in-agentry composer role (#475) has a concrete
  sequencing date in the active roadmap (pragmatist's encoded deferral
  trigger, accepted 5/5).
- **Phase 0b — cfdb/premise qname catalog (precursor, cheap).**
  Inventory `orchestrator_runtime::` qnames in `.cfdb/queries/*.cypher`
  and premise anchors. Council baseline (rust-systems): 4 fences, 9
  qname references, NONE touched by Phases 1–3.
- **Phase 1 — leaf clusters (UNCONDITIONAL).** `orchestrator-observe`,
  `orchestrator-memory`. Justified on fan-out + zero contested design;
  proceeds regardless of Phase 0 results.
- **Phase 2a — severing refactor (precursor inside runtime, no crate
  move).** `materialization.rs` drops its
  `intake_validation::{copy_dir_recursive, count_keyspace_items}`
  imports (those utilities relocate to a home importable by the future
  crate) and its `daemon::default_work_root` call is re-pointed at the
  function's own module. Behaviour-neutral.
- **Phase 2b — `orchestrator-materialization`.** The MOVE: materialization
  + default_work_root + resolve_commit_sha. Spec PR precedes (prose in
  `repo_materialization.md` cites new crate paths; ownership unchanged).
- **Phase 3 — `orchestrator-captain`.** Captain bin + the six
  captain-side modules. Gate: zero `orchestrator_runtime::` imports in
  moved code; gate: `blocking` feature absent from runtime's reqwest
  after the move (clean-arch).
- **Phase 5 — re-measure + fences.** Compare against Phase 0; land
  dependency-direction fences and confirm runtime's manifest fan-out
  trend (≈22 expected — under-wall is the trajectory check, not a
  ratchet).

(Phases 2+3 are one logical move split for PR size — they are
committed, or deferred, TOGETHER. v1's Phase 4 is deleted, not
deferred.)

Each phase: fleet briefs per the triplet methodology, budget-sized per
`CLAUDE.md`; `redeploy_required` on every phase touching binaries.

## §6 Contested-item ledger — resolutions (council record)

| Item | v1 question | Resolution (votes) |
|---|---|---|
| C-1 | Does verifier scope dominate? | Valid cohesion argument, NOT presumed dominant: quantified ~8–15s cargo/brief; Phase 0 attributes; 20%-of-floor threshold gates Phases 2+3 (5/5). |
| C-2 | `orchestrator-shared` contents | Crate re-founded as `orchestrator-materialization` = the repo_materialization context only (materialize + default_work_root + resolve_commit_sha). `anchor_resolver` stays daemon-side (no captain consumer — adjudicated). No junk-drawer "shared" crate (5/5). |
| C-3 | ops-cli tier viability | DROPPED. `cli_abort` imports daemon internals (daemon_resume, spawner::container_name, BriefWorkspace); the `orchestrator` bin imports 11 runtime modules. A genuine seam is new design, not a MOVE (5/5). |
| C-4 | watchdog / dreaming placement | Both stay in runtime. P3 crew consumes trace streams over redis (Published Language, dashboard precedent), not crate imports. Pragmatist's `orchestrator-watchdog` amendment retracted (5/5). |
| C-5 | naming | `orchestrator-materialization`, `orchestrator-observe`, `orchestrator-memory`, `orchestrator-captain` — each screams its context; "shared" rejected as screaming nothing (clean-arch, unopposed). |
| C-6 | cfdb qname blast radius | Real but contained: 4 fences / 9 qnames, none referencing modules moved by Phases 1–3. Phase 0b catalogs before any move (5/5). |
| R2 | resolve_commit_sha home | Joins `orchestrator-materialization`. Adjudicated by tree fact (materialization.rs:363 calls it); the probe-vs-gate homonym argument fell to that fact; one canonical resolver (5/5 after adjudication). |
| (P2 timing) | Does Captain-promotion (P2) dissolve the captain crate? | Strongest deferral argument on the table (pragmatist). Resolved: the blocking-reqwest structural hazard + Phase-0 gating outweigh timeline betting; the encoded deferral trigger in §5 Phase 0 covers the under-20% branch. |

## §7 Deferred-issue reconciliation

| Issue | Relation |
|---|---|
| #1032 (closed, no-extraction) | Superseded via its own revisit trigger; Phase 2 performs the trigger's named move. Phase 0 re-baselines its measurement. |
| #1033 (closed) | `captain_cli.md` landed — captain tier has its bounded-context spec. |
| #1217 / #1221 (marker promotion) | Orthogonal; may land before or after. |
| #1036 / #1037 (redis-stream/raw-cmd fences) | Unaffected; violator qnames re-cataloged in Phase 0b. |
| #1041 (IntakePort) | Stays deferred; intake (and anchor_resolver) stay daemon-side. |
| Audit clusters 2 & 4 | Out of scope (§3); separate RFCs/briefs. |

## §8 Enforcement (lands with the final phase, per ban-rule discipline)

- Dependency-direction fence: nothing depends on `orchestrator-captain`;
  `orchestrator-runtime` never depends on `captain`;
  `orchestrator-materialization` depends on `orchestrator-types` (+
  stdlib) only. Mechanism (cargo-deny bans graph vs cfdb rule) chosen at
  fence-PR time.
- Feature fence: `blocking` absent from `orchestrator-runtime`'s reqwest
  features post-Phase-3.
- graph-specs `0 violations` at every phase boundary (headings follow
  their pub items).
- No baseline file, no ratchet, no allowlist.

## §9 Amendment (2026-06-20) — `execution-podman`, a net-new Execution-adapter leaf

A four-lens field-council (`council/podman-audit/`, agent-team) found the per-brief Execution
podman adapter has **no crate identity** — it is forked across `provisioning-podman`
(`agent_lifecycle`/`workload`), `orchestrator-runtime/src/spawner/*` (the literal `podman` exec),
and `orchestrator-runtime/src/executor/localpodman.rs` (a *module*, not a crate). §1 P-2
(verifier-scope = crate-scope) is the load-bearing reason to extract it: an Execution-adapter-only
change today recompiles the daemon crate + its binaries + test files, because the adapter is not a
compile/change unit of its own.

**Amendment:** add **`execution-podman`** to §4 as a **net-new leaf** below `orchestrator-runtime`,
folding the `spawner/*` tree + `LocalPodmanExecutor` (out of `orchestrator-runtime`) +
`agent_lifecycle.rs` / `workload.rs` (out of `provisioning-podman`, which narrows to substrate-only).
Its §8 dependency-direction fence:

- `execution-podman → {orchestrator-types, provisioning, provisioning-model}` only.
- **Nothing depends on `execution-podman` except the daemon composition root** (`build_executor`
  constructs the `Arc<dyn Executor>`; every other consumer reaches the adapter through the injected
  `Executor` port, never the crate name).
- The back-dep fence extends verbatim: **`execution-podman ↛ orchestrator-runtime`** — clean by
  construction, because the daemon's needs (verifying key, workspace root, redis conn) are
  constructor parameters injected at the root, never imports.
- The `orchestrator-runtime → provisioning-podman` and `orchestrator-dashboard → provisioning-podman`
  edges are **removed** (the operational-lifecycle slice's free-fn coupling, replaced by the port).

Full design: `RFC-orchestration-substrate §10` + `council/podman-audit/phase2/target.md`. Mechanism
(cargo-deny graph ban vs cfdb rule) chosen at fence-PR time per §8; one rule per PR, zero existing
violations.
