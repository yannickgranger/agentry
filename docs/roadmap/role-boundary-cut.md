# 2026-06-07 Roadmap — the role-boundary cut

> Status: **DRAFT — pending operator ratification.** Authored by the Captain
> session 2026-06-07 from a sonar across `docs/`, `specs/`, the open backlog,
> and the RFC set. This draft does **not** flip the active-roadmap pointer —
> `CLAUDE.md ## Active roadmap` still binds dispatch priority to
> `current-the-agentry-way.md` until the operator edits it. See
> `## Relationship to the existing roadmap set` for how the two compose.
>
> Motivating directive (operator, 2026-06-07): make agents accountable;
> Captain focused on spec; Coder focused on recon + implementation; daemon
> reconciling. Engine isolation (`docs/rfc/RFC-engine-isolation-step-recipe-rule.md`,
> ratified 2026-06-07) is the structural enabler the daemon side rests on.

## §0 — The shift in one paragraph

agentry has four actors and the boundaries between them have blurred. The
**Captain** owns intent (spec / RFC / brief) but the brief idiom still leaks
toward code. The **Coder** owns implementation but is asked to scaffold before
it reads. The **Daemon** orchestrates but carries the fleet's domain vocabulary
baked into its innermost crates. And **every agent** can today exit, disagree,
or claim a fact without that exit / disagreement / claim being attributable or
re-runnable. This roadmap is a single program: **clean the four role
boundaries**, with one enabling pillar — the cfdb + graph-specs enforcement
layer — that makes each boundary a *fence*, not prose. None of this is new
design; it is the unnamed through-line of seven RFCs ratified or drafted
between 2026-05-20 and 2026-06-07. The work here is to **name it, sequence it
by dependency, and land it**, not to re-invent it.

## §1 — The four actors, the boundary, and the enabling pillar

| Actor | Owns | The cut |
|---|---|---|
| **Captain** | Intent — spec, RFC, brief (WHAT + WHY) | never code altitude; the brief points at a pre-existing spec |
| **Coder** | Implementation — reconcile intent vs the real tree, then build | reads first (`:ro`), reconciles, then writes; never compile-to-guess |
| **Daemon** | Reconciliation — desired vs actual brief / FSM / registry state | zero domain knowledge; generic step-chaining engine + a reconciler loop |
| **Every agent** | Its own accountability | exits are attributable; claims are re-runnable; the runner cannot vanish silently |

**Pillar 0 (enabling, continuous) — enforcement through equivalence.** cfdb
(`.cfdb/queries/*.cypher` structural fences) + graph-specs (`specs/concepts/`
⟷ pub-surface equivalence, contract in `specs/dialect.md`) are the mechanical
arm that holds the four boundaries. This is not a "move" — it is shipped infra
— but it is **incomplete**, and its maturation is in scope (see the cluster
below).

## §2 — Reshuffle, not new work

The active roadmap (`current-the-agentry-way.md`) was rebaselined 2026-05-31,
*before* the bulk of the role-boundary RFCs landed; its P2/P3/P4 are framed in
the older vocabulary. The `next-*` successor roadmaps (2026-05-24/25) predate
the entire direction and speak an inverted model (Admiral authors specs,
Captain executes — see `## Two tensions`). So the four moves already exist as
ratified design but have **no roadmap home**. This document is that home. It
reorders rather than replaces: where it subsumes a `current-*` item, that is
noted in the cluster; the residual P-tail of `current-*` stands until drained.

## §3 — The dependency spine

Ordered by dependency. Each cluster lists what already exists (so slices ground
on real specs, per the RFC → spec → code pipeline), the realizing issues, and
what is missing.

### Pillar 0 — cfdb + graph-specs maturation (continuous)

**Goal:** the enforcement layer can express every boundary below.

- **Exists:** 30+ fences already guard engine-isolation boundaries
  (`arch-ban-execution-tokens-outside-executor`, `-rundata-phase-names`,
  `-briefstate-variants`, `-role-merge-*`, `-phase-name-strings`,
  `-host-skill-name-literal`); the verb-coverage X-ray shipped
  (`RFC-verb-coverage-harvest`, EPIC #793 closed); the INV↔fence bijection
  meta-check exists (#1036/#1037/#1141); the audit cadence is implemented
  (`RFC-drift-audit-cadence`, #897/#899/#902–906).
- **Missing:** relationship-level equivalence is dormant — graph-specs parses
  `depends on:` / `implements:` edges but does **not** diff them
  (`specs/dialect.md`); this is the same edge-validation fork the accountability
  RFC needs (its B2). No per-repo doctrine-barrier fence (cross-repo spec
  citation is unfenced — the chinese-wall doctrine is narrative-only). No
  pre-merge spec↔fence bijection validator (a `## Heading` can land with no
  matching `.cypher` and no `prose-only:` rationale). INV↔fence meta-check not
  generalized across the 22 audited contexts (`docs/audit/*.toml`).
  `captain audit-queue` (#909) and `precommit_callers_gate` (#908) unbuilt.

### A — Observe-before-reconcile (accountability precondition)

**Goal:** every agent exit and terminal verdict is attributable; the daemon
can see what it must reconcile.

- **Exists:** the observability design is **council-ratified 2026-06-03**
  (`docs/forensics/observability-host-setup.md`) — Layer A1 (ftrace SIGKILL
  attributor, always-on, in-kernel sender attribution), Layer B1/B2 (reaper
  write-before-kill marker + typed `AgentExitAttribution`), Layer B3 (drop
  `--rm` on failed coders so cgroup / exit state survives). The problem trace
  is catalogued (`docs/forensics/orphan_pattern.md`). The runner cannot vanish
  silently — sealed `DoneToken` (`RFC-runner-liveness-contract`, ratified).
- **Realizing:** #1560 (EPIC, attribute coder-container deaths), #1563
  (preserve failed coders / drop `--rm`), #1564 (per-role memory ceiling +
  PSI sampler), #1566 (reaper write-before-kill marker + `AgentExitAttribution`).
- **Missing:** runner-liveness Tier-2 daemon-side backstop unbuilt; the 5 P0
  seams in `docs/brief-loop-seam-audit.md` (auth-probe routing, binary
  provisioning, allowed_tools fence, container-cp contract, secrets injection)
  need spec + integration tests — current fleet breakage lives here.
- **Why first:** the daemon cannot reconcile what it cannot observe; live
  orphans recur until exits are attributable.

### B — Role-classification inversion (engine-isolation's micro-instance)

**Goal:** drain the fleet's role vocabulary out of the core.

- **Exists:** `RFC-role-classification-inversion` (ratified 2026-06-06);
  `specs/drafts/anchor_kind.md` (`AnchorKind {Cfdb | SpecConcept | Behavior}`,
  promotes into `brief_contract.md`).
- **Realizing:** #1624 (S1 — `AnchorKind` + `AgentRole.verified_anchor_kinds`
  + generic coverage gate), #1625 (S2 — translator de-classification), #1626
  (S3 — profile packs as data), #1627 (S4 — delete `role_kind` + lock the
  no-role-literal fence).
- **Why here:** the engine-isolation RFC §1 names this as its micro-instance;
  S1 lands the `## AnchorKind` heading that is the hard blocker for cluster E.

### C — Engine isolation (the daemon's structural cut)

**Goal:** agentry becomes a generic step-chaining engine — `engine-core` with
zero domain deps, Step / Recipe / Rule contracts, the FSM routing only on a
generic `StepOutcome`.

- **Exists:** `RFC-engine-isolation-step-recipe-rule` (ratified 2026-06-07,
  PR #1645). The architectural pre-reqs are landed: daemon cleavage
  (`RFC-orchestrator-runtime-cleavage`, ratified — `daemon.rs` 3092 → 108 LOC,
  ports introduced) + marker promotion (`RFC-daemon-marker-promotion`,
  ratified). The cut is de-risked by the safe-splitting methodology
  (`docs/safe-splitting-methodology.md` + `-epic-daemon.md` — Regime A/B, cfdb
  envelope, behavioral pin). The data-side mechanism that keeps the daemon
  domain-free exists in doctrine (`docs/substrate-isolation-and-profile.md` —
  domain lives in `.agentry/profile.toml`, not the engine).
- **Realizing:** #1419 (safe-split S0 — envelope predicate + snapshot gate),
  #1420 (S2 — behavioral pin at `daemon::handle_brief`/`run`), #1395 / #1221 /
  #1217 (structural splits, marker→body-bearing promotion). Then the
  engine-isolation transcription + cut slices (new, per §9 of the RFC).
- **Precondition fix:** `docs/rfc/daemon-redis-connection-ownership.md` (reaper
  connection isolation) so the daemon reconciles its own state reliably.

### D — Daemon reconciling (land the Reconciler)

**Goal:** the daemon actively repairs desired-vs-actual divergence.

- **Exists:** `specs/drafts/reconciler.md` (pre-council'd) — the **Reconciler**,
  a poll loop that detects absence-of-expected-transition and repairs it.
  Types: `ReconcileAxis {WallClock | StaleTrace | NoState | FsmAdvancement}`,
  `ReconcileOutcome`, `SubstrateProbe`, `ReconcilerSink`, `StateVersionGuard`.
  It is the superset of today's reaper.
- **Realizing:** #748 / #1298 (the NoState / intake-stall it repairs), #969
  (terminal-monotonicity CAS guard), #1354 (multi-Captain node-class partition
  seam), plus data-protection registry reconcile (#1547 heal-missing team
  registry, #1548 `register_role_strict`).
- **Split (sequencing decision):** the three reaper-shaped axes (WallClock /
  StaleTrace / NoState) land **now** on the current FSM to stop live orphan
  breakage; the **`FsmAdvancement` axis lands after cluster C** on the generic
  engine, to avoid landing it twice.

### E — Accountable agents (re-runnable claims)

**Goal:** an agent's claim is falsifiable by re-execution, not trust.

- **Exists:** `RFC-positionless-briefs-and-relational-resolution` (council
  ratified 2026-06-06) — the daemon re-executes every `(claim, query,
  captured_result)` premise at intake and rejects on `FactAbsent`. Specced at
  `brief_contract.md #### Grounded-fact accountability` +
  `intake_validation.md #### Premise re-execution`.
- **Realizing:** the positionless agentry-self EXTEND items (`Assertion.scope`
  + `captured_result`, position-free `Rg` / `RaQuery` anchors, reshaped
  `Citation`, gate-6 `FactAbsent` / `ToolUnavailable`) — depends on B (the
  `AnchorKind` heading). Least-privilege credentials: data-protection L2
  (#1549 ACL split, #1550 fleet-credential through spawner). Truthful blocker
  signalement: #1601 (agents emit `InfraBlocker` signals).
- **Missing:** the signalement / `InfraBlocker` concept has no owning spec
  (fragmentary across `agent_contract.md ## EventKind`); see §4.

### F — The intent ↔ code seam (Captain → spec, Coder → recon)

**Goal:** the Captain frames intent and the Coder reconciles + implements, and
the seam between them is a contract.

- **Captain → spec.** `mission.md` (ratified, RFC #1523; `specs/drafts/mission.md`
  — `MissionState` re-derived not persisted, `MissionTier` valuation). The
  FrameReview confrontation (`RFC-frame-confrontation-and-coder-enrichment`,
  draft, 5/5 council) runs interactively today; its formal mission-loop node
  waits on P2 #475 (#1617). Captain-CLI extraction into a spec-only binary
  (today org-coupled to the runtime) is the move's purity item — deferred by
  the cleavage RFC, currently unowned.
- **Coder → recon + implementation.** `RFC-coder-recon-gate` (ratified
  2026-06-01) — recon is a structural `:ro`-workspace flip, reuse/extend the
  least-effort path, CREATE needs written justification. Owned by
  `recon_gate.md`. Quality gate: `specs/drafts/abstraction_review.md`
  (premature-abstraction reviewer rubric, council-ratified 2026-05-31).
- **Realizing:** #1606 (repo→inflight derived index, P2 S2a), #1597 (mission
  durable seed), #1617 (FrameReview), #1618 (coder recon-lens enrichment).
- **Precondition:** recon-gate is inert without the toolchain-free coder image
  (#1494) — the Coder reads, it does not compile.

### G — Provisioning (verify the assembled execution environment)

**Goal:** the agent's execution environment is authored as declared artifacts
AND verified whole at bootstrap / redeploy / spawn, before any brief work runs
— closing the operator-surface and whole-environment-check gaps the existing
assembly surface leaves to convention.

- **Exists:** `docs/substrate-isolation-and-profile.md` centralizes the
  isolation envelope across role JSON (image/mounts/permits/entrypoint), tool
  packs (binaries/allowed-tools/bootstrap), and the per-repo
  `.agentry/profile.toml` overlay; `just redeploy` SHA-fences the fleet
  binaries atomically before going live (`CLAUDE.md ## Redeploy after merge`);
  the `Executor` port + `LocalPodmanExecutor` + `RaQuerySidecarGuard`
  (`spawner.md`) are the run-dispatch surface this cluster folds; the
  three-redis separation lives as `CLAUDE.md` Terminal-rule prose (#1268/#1270).
- **Realizing:** `specs/concepts/provisioning.md` — the landed transcript
  (`## ProvisionCheck` / `## ProvisionVerdict` + the desired-state types; the
  originating RFC is obsolete, `RFC-declarative-workloads §8` the successor
  ledger) — then its phased slices:
  Phase 0 precursor inversions (P1 `provisioning-model` leaf; P2 / P-Executor
  port relocations to `orchestrator-types`; P3 `BriefWorkspace`), Phase 1 the
  standalone spine (`provisioning up` / `verify` + the deep behavioral
  battery), Phase 2 the spawner fold + redeploy rewrite, Phase 3 the
  per-project topology primitive.
- **Missing:** no `specs/concepts/` owner exists for environment assembly OR
  verification (the existing doc is a `docs/` narrative, not a graph-specs
  contract); the operator/host surface is centralized and verified nowhere;
  the verify battery (`ProvisionCheck` / `ProvisionVerdict`) is net-new; the
  cfdb `provisioning* ↛ orchestrator-runtime` dependency fence is unbuilt.
- **Why here:** depends on cluster C (the generic engine assembles
  environments without domain knowledge) and is the conformist neighbour of
  cluster D — `ProvisionCheck` (bootstrap-time, whole-environment verify) is
  explicitly DISTINCT from `reconciler.md ## SubstrateProbe` (mid-flight,
  single-container liveness); placing the two as sibling clusters makes that
  boundary a structural roadmap fact.

## §4 — Precursor specs to author (pipeline order)

Specs pre-exist their slices (`CLAUDE.md ## Captain role ### Specs PRE-EXIST`).
Three are missing or fragmentary and block their clusters:

1. **`specs/concepts/frame_review.md`** — referenced by CLAUDE.md and the
   frame-confrontation RFC, **absent from `specs/concepts/`**. Blocks cluster F
   (Captain → spec). The genuinely-missing spec.
2. **A signalement / `InfraBlocker` owning spec** — today fragmentary in
   `agent_contract.md`. Blocks #1601 in cluster E.
3. **Promote `specs/drafts/reconciler.md`** into its owning concept doc WITH
   the realizing type. Blocks cluster D.
4. **`specs/concepts/provisioning.md`** — the Provisioning context (`## Provisioning`
   H1 + `## ProvisionCheck` / `## ProvisionVerdict` + the desired-state types),
   transcribed from the now-obsolete provisioning RFC (successor ledger:
   `RFC-declarative-workloads §8`). Blocks cluster G. It
   **EXTENDS** `docs/substrate-isolation-and-profile.md` (the assembly surface)
   — adds the verification member + the operator-surface declaration; it does
   not replace it.

Plus the engine-isolation transcription (cluster C): Step / Recipe / Rule /
`StepResult` / `RuleCtx` into `specs/concepts/`, and the three `arch-ban-*`
fences named in RFC §9.8 (one per PR, zero existing violations).

## §5 — Relationship to the existing roadmap set

- **`current-the-agentry-way.md`** stays the active roadmap until the operator
  re-points `CLAUDE.md ## Active roadmap`. This cut **subsumes** parts of its
  P4 (the `agent_contract.md` / `registry.md` context splits are served by the
  engine-isolation cut, which re-homes specs across exactly those files) and
  gives P2 (Captain promotion) and P3 (crew) a cleaner substrate — both stop
  editing the engine to add a role once cluster C lands. Its residual P1 tail
  (multi-host #728/#740) and P3 crew remain independent.
- **`next-self-extending-fleet.md` / `next-next-admiral-captain-hierarchy.md`**
  predate this direction and need a vocabulary-reconciliation pass before they
  are picked up (see `## Two tensions`). This draft does **not** rewrite them.
- **`intelligence-substrate-design.md`** is orthogonal (a valuation layer) and
  unaffected — cluster G's `Provisioning` context carries a "Distinct from the
  intelligence substrate" callout so the shared word does not blur.
- **`docs/substrate-isolation-and-profile.md`** is the assembly surface cluster
  G **EXTENDS** (it adds the verification member + the operator-surface
  declaration); it is not replaced. Cluster G also reframes that doc's
  spawner-side run-dispatch as the `Provisioning` configure layer.

## §6 — Two tensions (surfaced, not resolved)

1. **"Captain → spec" conflicts with `next-next-admiral-captain-hierarchy.md`.**
   There the *Admiral* authors specs and the *Captain* is a daemon-hosted
   execution role — the inverse of this roadmap's move. Current CLAUDE.md
   doctrine ("the Captain owns the intent layer, the fleet owns the code layer,
   they meet only through the spec") agrees with *this* roadmap. The two cannot
   both be the destination; the successor roadmap needs rewriting against this
   cut, not merely reordering.
2. **Engine isolation has no home in any prior roadmap.** It is the structural
   spine of clusters C and D and lived only in RFC #1645 until this document.

## §7 — Exit condition

The cut is drained when: Pillar-0 maturation items are fenced or
`prose-only:`-justified; clusters A–F have their realizing issues closed or
explicitly de-scoped; and the three precursor specs are landed. On exit, the
operator re-points `CLAUDE.md ## Active roadmap` at the next roadmap or marks
this dormant. P5-style productization is out of scope here.

## Sources

- RFCs: `docs/rfc/RFC-engine-isolation-step-recipe-rule.md`,
  `RFC-positionless-briefs-and-relational-resolution.md`,
  `RFC-frame-confrontation-and-coder-enrichment.md`,
  `RFC-captain-mission-and-valuation-seam.md`,
  `RFC-role-classification-inversion.md`, `RFC-coder-recon-gate.md`,
  `RFC-orchestration-substrate.md`, `RFC-orchestrator-runtime-cleavage.md`,
  `RFC-daemon-marker-promotion.md`, `RFC-data-protection-layer.md`,
  `RFC-runner-liveness-contract.md`, `RFC-drift-audit-cadence.md`,
  `RFC-verb-coverage-harvest.md`, `daemon-redis-connection-ownership.md`.
- Drafts: `specs/drafts/{reconciler,anchor_kind,mission,abstraction_review}.md`.
- Doctrine / forensics: `docs/architectural-control-loop.md`,
  `docs/safe-splitting-methodology.md`, `docs/safe-splitting-epic-daemon.md`,
  `docs/substrate-isolation-and-profile.md`, `docs/brief-loop-seam-audit.md`,
  `docs/forensics/{orphan_pattern,observability-host-setup}.md`,
  `docs/coder-recon-gate.md`.
- Backlog: `yg/agentry` open issues as of 2026-06-07.
