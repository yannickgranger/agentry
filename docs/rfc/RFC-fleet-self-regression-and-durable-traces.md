# RFC: Fleet self-regression — fencing the fleet, not just its output

- **Status:** **DRAFT — draft-hardened by a 4-lens architects pre-council
  (2026-06-20): RATIFY-WITH-AMENDMENTS, no BLOCK; `graph-specs` = 0 violations
  at HEAD.** This was **NOT** the formal roadmap-exit architects council (that
  one is gated on P0-P4 drain; we are mid-IaC, P1) — it is a draft-hardening
  pre-council, the role `RFC-fleet-profiler-blackfire-style §3` /
  `RFC-topology-reconciler §9` hardening passes play. The RFC **stays DRAFT**;
  the amendments are folded below and the verdict + contested-item ledger is
  **§10**. It remains one of the Tier-1 SPECS `next-self-extending-fleet.md`'s
  activation gate (step 3) names — the trace-foundation contract its B5/B6
  bridges depend on — and graduates to that Tier-1 set only at the formal
  council. Grounded against develop HEAD `4a820978` (authoring) → `b890581e`
  (hardening).
- **Date:** 2026-06-20
- **Author:** Captain (Claude).
- **Decision driver:** operator — *"make a RFC after a better discovery …
  remember we are doing IaC and reconciler now before fleet can work …
  determine where and when your draft RFC should be in roadmap."* Source: a
  production-AI conference REX (Databricks, "5 pillars to take AI to
  production": evaluation, observability/tracing, data foundation,
  orchestration, governance + a production-incident playbook).
- **Anti-split-brain headline:** this RFC is **REUSE + EXTEND end to end**. It
  introduces **no new bounded context** and **no new top-level `pub` type of
  its own**. Every borrow attaches to an existing owner
  (`brief_state_stream.md`, `dreaming.md`, `RFC-fleet-profiler-blackfire-style`,
  the valuation seam) and an existing next-roadmap bridge (B5/B6/B8/N2/N5). Its
  one original contribution is a **sequencing claim** (§5): the trace-durability
  precondition must ride with IaC re-activation, or the recovering fleet deletes
  the evidence the program needs.

---

## §1 — The REX, and the thesis

A production-AI REX argues that a system is not production-ready until five
pillars hold: **evaluation** (numeric success + a *living* golden dataset that
grows as failures are caught and re-added as regression cases), **observability**
(trace every decision durably), **data foundation** (tracking/tracing data is a
first-class, schema'd, queryable asset), **orchestration** (multi-agent patterns
+ fault tolerance), and **governance** (audit trails, PII, prompt- and
model-change management). It adds a **production-incident playbook**:
detect → diagnose → contain → fix → **grow** (lock the fixed case as a permanent
regression fixture).

**agentry already enforces these principles — for the code the fleet
*produces*.** graph-specs equivalence, cfdb fences, and the binding rule *"every
tech-debt fix adds a code-level fence against re-introduction"*
(`feedback_no_tech_debt_for_speed`) are the REX's GROW step applied to code
*structure*. What agentry does **not** do is apply them to the **fleet itself** —
to the *behavior* of its own coder/recon/reviewer agents, and to the
model/prompt changes that drive them.

> **Thesis: agentry fences its output; it does not fence the producer.** That
> asymmetry is exactly where the 2026-05-27 spawner collapse slipped through —
> the fleet's success rate fell 73% → 10–40% and was *"caught by hand, for
> exactly this reason"* (`docs/.../brief-loop-seam-audit.md`). No fence existed
> for the fleet's own operational regression because the fleet's behavioral
> evidence is **deleted at terminal** (§3). Closing that is this RFC.

The roadmap already feels this in one place: P5 #2046 admits the *"delegate
cheap work to cheap models"* pillar is *"asserted, not measured"*
(`current-the-agentry-way.md`). That is the evaluation pillar showing through.

---

## §2 — Spec-first discovery (REUSE / EXTEND / CREATE)

`graph-specs check --specs specs/concepts/ --code .` → **0 violations** (spec ↔
code converged; spec-first precondition met; re-confirmed at HEAD by the
pre-council). Spec-grep + cfdb located an existing owner for every borrow. This
RFC **mints no new bounded context and authors no new top-level `pub` type of
its own**. The one caveat the pre-council sharpened: ③'s carrier type
(`BriefOutcome`) is a **B6 CREATE** classified as such by the valuation-seam
RFC's own §2 table (`RFC-captain-mission-and-valuation-seam.md:44`) — this RFC
does **not** author it (see §10/A1).

| # | Borrow (REX) | agentry today | Decision | Owning spec / bridge |
|---|---|---|---|---|
| ① | **Durable traces** (keystone) | Full event trace **DEL'd at terminal** (`lifecycle_driver.rs:864`, test `cleanup_brief_deletes_trace_and_body.rs`); only a downsampled `:motive` + state-log survive 30 days (`brief_state_stream.md` "Failure-motive durability", lines 259–296) — *43% of ledger failures unattributable, 2026-06-12*. | **EXTEND** `brief_state_stream.md ## Retention bounds`: *deterministic* downsample → retain (do not DEL); *cheap-model* distill as a derived recall artifact (§3). | Home: **N5 Archival** (structural trace; already lists *"full trace dumps"*, `next-self-extending-fleet.md:455`) + **N5 Recall** (distilled summary) + **B6** stream contract. |
| ② | **Living regression corpus + GROW** | Purely reactive: RCA (`docs/rca/`), `failure_ledger.py`, three-strikes. A fixed failure evaporates into prose; never locked as a runnable fixture. | **EXTEND** `dreaming.md ## DiagnosticCrew` (the `fence-proposer` already owns *failure → fence*) + **REUSE** **B5 brief-replay**. | Home: **N2** (doctrine-amendment loop) + **B5**. |
| ③ | **Behavioral evals on the fleet** | Only coarse metrics (`trace-query/src/compute.rs:55–77`: `compile_cycles`, `reads_before_first_edit`) + one static fence ("coders don't compile", `allowed_tools.md`). No detection of duplicate reads, retry-loop thrashing, wrong-tool, redundant work. | **EXTEND** `trace-query/compute` for *deterministic* axes (beside `compile_cycles`/`reads_before_first_edit`) — derived by parsing the nested `tool_use` blocks inside `Event{payload:{"claude":…}}` (the `claude_tool_uses` path), **never** the dead `EventKind::ToolCall` (#1977) — **+ EXTEND** `dreaming.md ## DiagnosticCrew` for *judged* axes (producer ≠ judge). Folds into `BriefOutcome.findings[]`, a **B6 CREATE** → **EXTEND-pending-B6**, not present REUSE. | Home: **B6** + **N5**. |
| ④ | **Model-change eval** | Provider identity is pure env injection (`registry.md:432–451`); `ac_verifier` **degrades-open** (provider error → `Outcome::Shipped`, `ac_verifier.md:54–72`). No eval gate on a tier swap — acute *now*, with grok credit winding down and gemini absorbing. | **EXTEND** **B5 brief-replay** (replay corpus against new tier) + **B7** spawner contract suite (a *model-regression variant*). | Home: **B5 / B7**. |
| — | **Audit trail** (governance) | Trace + `:audit` streams are per-brief and TTL-decayed; no signed, immutable compliance ledger. | **REUSE** **B8 amendment ledger** (signed, ordered, immutable, *written before dispatch-path application* — `next-self-extending-fleet.md:143–158`). No new work. | Home: **B8** (existing). |

**The split-brain test** (`CLAUDE.md ## Spec-first discipline`): each borrow has
exactly one owning context; this RFC delegates to them and adds no second
resolver. **The bounded-context test:** trace *retention* is owned by
`brief_state_stream.md` (the trace journal's durability outcome), **not** by
`provisioning.md` (which declares the redis *instance*, not its retention
policy) — confirmed against the IaC draft (§5). The recurring conflation
(`feedback_port_adapter_not_split_brain`) does not fire here: declaring the redis
workload (provisioning) and policing what its trace stream retains
(brief_state_stream) are different altitudes.

**Homonym callout (pre-council, A1):** ②'s **"regression corpus"** takes a
*Distinct-from* callout when it is specced — "corpus" is already load-bearing in
four senses (lessons / intents / past-brief / doctrine); the regression corpus is
a fifth and must declare its boundary against them.

---

## §3 — The keystone: trace durability (EXTEND `brief_state_stream.md`)

Everything downstream is blocked by one structural defect: **the fleet deletes
its own behavioral evidence at terminal.** Cleanup is **TTL-then-DEL**
(`lifecycle_driver.rs:848-849`): the trace stream is DEL'd once a 30-day TTL
lands on the sibling `:state` keys; only the deepest blocker survives as
`:motive`, best-effort, racing daemon-log rotation. The REX's sharpest line
lands verbatim: *a 3-hour coder with 150 redundant reads is indistinguishable
from one with 5 intentional reads — both ship, both pass the gate* — because the
reads are gone the instant the brief terminals.

This blocks **②** (you cannot replay what you deleted), **③** (the behavioral
axes are computed from the very events that are erased), **④** (no corpus to
re-run against a new model), and **#2046** (no per-brief token/behavior record to
attribute cost against). It is the keystone.

The port is **already in place**: the IaC migration relocated `TraceWriter` →
`orchestrator-types` (`crates/orchestrator-types/src/trace_writer.rs:55`; the
provisioning-draft P2 precursor, landed). So the keystone is **not** a port
change — it is a **retention-policy** change plus a write to a recall/archival
tier:

- **Flip the policy: downsample-in-place, let the existing 30-day TTL govern.**
  Replace the destructive trace cleanup with a **downsample-then-retain** step
  over `brief_state_stream.md ## Retention bounds` — keep the structurally-
  significant event skeleton (tool calls, edits, retries, refusals, verdicts),
  elide the bulk (next paragraph). No parallel retention path; the `:body` DEL
  stays; the same single-source-of-truth constant the spec already governs (no
  env var, no allowlist). **This policy flip is the small, Captain-direct,
  gate-additive half of the keystone — landable now.** The **deterministic-filter
  taxonomy** (exactly what to keep vs elide; §8 Q1a) is a **separable,
  non-trivial sub-design — NOT the small keystone** (pre-council A3): there is a
  lot to cut *and* the keep/drop design is genuinely hard.
- **Land it where N5 already plans it.** `next-self-extending-fleet.md:455`
  (N5 Archival tier) already names *"full trace dumps"* as cold-tier cargo. The
  durable trace store is **not** a new concept — it is that tier, fed.

**Two passes, not one — the cheap-model distill is a projection, never the gate
(operator refinement, 2026-06-20).** The instinct "don't store gigabytes of raw
trace" is right; the lever is two-staged, and only the second stage uses a model:

1. **Deterministic filter = the write-path retention gate (where the bytes
   are).** The pre-council pinned the volume precisely (A2/A3, code-verified):
   the coder runs `claude -p --output-format stream-json`, and `emit_claude_line`
   (`claude.rs:473-491`) mirrors **every** parsed line onto `:trace` inside the
   catch-all `Event` payload (the `claude`-mirror; only system-type CLI telemetry
   is suppressed). So the model's assistant text **and** `Read` `tool_result`
   file-bodies ride on the trace — verbatim, in the freeform payload blob, not a
   typed field. The typed skeleton (`ToolRefused`/`Finding`/`Status`/`Done`) is
   already compact; **the filter's job is collapsing those payload blobs** (the
   mirrored token-streams + echoed file-bodies), not stripping a file-body
   variant. For `Read` results, *committed* content can be elided to
   `(path, sha, range, hash)` against a durable git object; *uncommitted/scratch*
   reads must be **retained inline** — the coder worktree (`auto/<brief_id>`) is
   mutable, **not** SHA-pinned, and is torn down (`:814`) *before* trace cleanup
   (`:849`), so it cannot be the re-derivation source. The filter records which
   class each elision is. The ~95% reduction is **plausible but unmeasured** —
   §8 Q1a requires a one-time `XLEN`/`MEMORY USAGE` byte-profile sample before
   any ratio is locked. The result keeps the **entire behavioral skeleton**, is
   **replay-safe and falsifiable** (you can re-derive exactly what was kept), and
   puts **no model in the keep/drop decision**. This filtered trace lands in
   **N5 Archival (cold)** and is the ground truth B5 replay (②), behavioral evals
   (③), and model-change eval (④) consume.
2. **Cheap-model distill = a derived recall artifact (the operator's idea,
   correctly placed).** *After* the deterministic filter, a cheap model (the
   existing ac-verifier tier; the same pattern the live watchdog diagnostic LLM
   already runs, `monitoring.md`) distills the filtered trace into a compact,
   human-readable, Meilisearch-indexed **summary** that lands in **N5 Recall
   (warm)** *beside* — never instead of — the structural trace. This is the
   #2046 *"delegate cheap work to cheap models"* pillar in action, and it is the
   `captain ground` recall artifact ("what happened in this brief") for free.

**The boundary is load-bearing.** A model deciding what to *keep* would make
retention non-deterministic and non-falsifiable, break deterministic replay, and
— the REX's own example — a summary that says *"fetched account balance"* hides
the *3 duplicate calls* that ③ exists to catch. **Producer ≠ judge** (§6
faithfulness): a sibling cheap model's summary cannot be the ground truth a
behavioral eval grades the producer against. So the model distills *for recall*;
it never gates *retention*. To bound even the cheap-tier cost, the distill pass
can be gated to briefs worth indexing (failed, or novel per the substrate's
novelty axis) and always runs on the *already-filtered* (small) input, not the
raw stream.

The store shape is **not open-ended** (pre-council A2/A3): **bounded
redis-downsample** (`XADD MAXLEN` + the existing 30-day TTL) is the **default**,
gated on a one-time volume sample. A TTL'd + MAXLEN'd residual is bounded in
steady state — categorically unlike the unbounded sccache volume behind the
#1268/#1270 ENOSPC scars. The **external store** is a *forced fallback* only if
the measured equilibrium busts the state-redis AOF budget; then it is a
`provisioning` declared workload and Tier-A sequences **behind**
`RFC-declarative-workloads` (§5). That fallback is the program's only IaC
contact point.

---

## §4 — The borrow program (②③④, built on the keystone)

These are **Tier-B** — the next roadmap's existing bridges, named here with their
REX provenance so the architects council can ratify ordering. This RFC does
**not** authorize building them now (§6).

- **② Living regression corpus + GROW.** When a brief fails and is fixed, lock
  the case as a **replayable fixture** (B5 deterministic re-execution from trace
  + state log). The `fence-proposer` (`dreaming.md ## DiagnosticCrew`) already
  turns a recurring failure into a *code* fence; this extends it to turn a
  *behavioral* failure into a *replay* fixture, matured into doctrine through
  **N2**. This **is** agentry's *"fences mandatory"* doctrine, applied to fleet
  behavior. It is the next roadmap's headline demo (the "4-minute arc",
  `next-self-extending-fleet.md:588–600`).

- **③ Behavioral evals.** Compute pathology axes from the retained trace:
  *deterministic* ones (duplicate file reads, compile cycles, retry loops,
  redundant work) EXTEND the `RFC-fleet-profiler-blackfire-style` per-role span
  ledger; *judgment* ones (wrong-tool, thrashing) are a new **DiagnosticCrew**
  member — never the producer judging itself (self-cert rule). Both fold into
  `BriefOutcome.findings[]` (the valuation seam,
  `RFC-captain-mission-and-valuation-seam` / `intelligence-substrate-design`).
  This is the measurement #2046 needs to turn *"delegate cheap work to cheap
  models"* from assertion into number.

- **④ Model-change eval.** Before a model-tier swap is trusted, replay the corpus
  (②) against the new tier (B5) and compare outcomes — a **model-regression
  variant** of the B7 spawner contract suite. Acute *now*: the `ac_verifier`
  degrade-open contract (`ac_verifier.md:54–72`) means a subtly-broken cheap
  model **silently ships**. Whether the eval *gates* the swap or is *advisory*
  is an open question (§8 Q3) — it must respect HITL-minimization (§7).

---

## §5 — IaC entanglement and the sequencing verdict (the "when")

The operator's framing is binding: **IaC + the reconciler come first; the fleet
cannot work until they land** (`feedback_no_fleet_during_iac`). This program
**consumes** the IaC output; it must not compete with it. Discovery established
the exact entanglement:

- **The fleet is currently blocked on:** Provisioning **Phase 1** (the standalone
  `provisioning up` / `verify` spine + the ProvisionCheck battery,
  `provisioning.md:580–601`; not landed) and the **topology reconciler observe
  surface** (`ActualTopology` port + the `INV-provisioning-no-runtime-dep` fence
  extension to `orchestrator-infra`, `RFC-topology-reconciler §9`; not built).
  The Phase-0 precursors — including the `TraceWriter` port relocation — are
  **landed**.
- **The keystone's policy-flip half is orthogonal to the IaC lifecycle —
  conditionally.** The downsample-in-place policy flip is a cleanup change in
  `lifecycle_driver` + a recall-tier write; it touches neither the verify
  battery, the declarative-workloads model, nor the reconciler — **iff** the
  bounded-redis store holds. A **one-time volume sample** decides (pre-council
  A2/A3): (i) the bounded-30d equilibrium fits the state-redis AOF budget →
  redis-downsample, Tier-A lands now, IaC-clean (expected); (ii) it busts the
  AOF (#1268/#1270) → external store forced → Tier-A sequences **behind**
  declarative-workloads and orthogonality breaks. **Measure before landing** —
  the sample is a precondition of Tier-A, not a Tier-B deferral.
- **But it is time-coupled to fleet re-activation.** Every brief the recovering
  fleet runs will DEL its trace at terminal. The IaC-recovery period — new
  substrate, grok winddown, post-#1270 health climb (~10–40% → >70%) — is the
  **highest-signal window** for behavioral and model-tier pathologies, and it is
  exactly the window whose evidence is destroyed if retention isn't fixed first.

**Sequencing verdict (3 lines):**

1. **Tier-A — the keystone's policy-flip rides with IaC re-activation** (the
   deterministic-filter taxonomy is a separable sub-design, not part of the
   now-landable half). Small, Captain-direct-eligible, orthogonal **iff** the
   one-time volume sample passes (else external store → sequences behind
   declarative-workloads). **Strictly required** before any Tier-B
   corpus-building; **recommended** to land in the re-activation window so the
   recovery period's evidence is captured, not deleted.
2. **Tier-B — corpus / behavioral / model-eval — waits for the next roadmap.**
   Gated by its activation criterion (P0-P4 drain + architects council + Tier-1
   specs + #2046 cost attribution as the measurement prerequisite).
3. **The one IaC contact point** is *if* the council chooses an external trace
   store (§8 Q1): then it is a `provisioning` declared workload and sequences
   behind declarative-workloads. The redis-retention option avoids that edge
   entirely.

---

## §6 — Roadmap placement (the "where")

**Not the current roadmap's P0-P4 drain.** Injecting the body there would violate
*"Captain does NOT start new direction-setting work outside the roadmap"*
(`CLAUDE.md ## Active roadmap`). The current roadmap's only legitimate touchpoint
is **P5 #2046** (cost attribution), which it already names as the prerequisite
for the retrieval cluster — and which **③** supplies the behavioral half of.

**The body homes in `next-self-extending-fleet.md`**, which already contains
every borrow in different costume (verified, not invented):

| Borrow | Next-roadmap home (existing) |
|---|---|
| ① durable traces | **B6** metric stream ("instrument now; contract outlives refactors") + **N5** Archival ("full trace dumps") |
| ② corpus + GROW | **B5** brief-replay + **N2** doctrine-amendment loop |
| ③ behavioral evals | **B6** axes (via `BriefOutcome.findings[]`) + **N5**; the Fleet Intelligence Substrate spine (B6 → N2 → N5 → N6) |
| ④ model-change eval | **B5** + **B7** spawner contract suite |
| audit trail | **B8** amendment ledger |

That roadmap's own ground-truth note (`:686`) already records the gap this RFC
formalizes: *"trace per-brief but no cross-brief aggregation."*

**This RFC's standing:**

- It is **roadmap-additive, not a new direction** (the test
  `RFC-frame-confrontation` uses): the body contests no existing slice; it names
  the REX provenance of B5/B6/B8/N2/N5 and specs the trace-foundation
  precondition they share.
- It is **one of the Tier-1 SPECS** the next roadmap's activation criterion
  (step 3) requires, and it **seeds the architects council** (step 2) — exactly
  the role `RFC-fleet-profiler-blackfire-style` plays for its own contested §3.
- The **Tier-A precursor** (retention) is current-roadmap-adjacent foundation
  hygiene, justified as a precondition to safe fleet re-activation — not new
  direction.

---

## §7 — Deliberate non-borrows (so they are not mistaken for gaps)

- **HITL on a confidence/quality threshold — REJECTED.** The REX recommends
  soft-threshold escalation. agentry's HITL is *intentionally stricter*: hard
  rules only (`must_decide_human.md` three classes; three-strikes;
  disagreement-park). This is binding doctrine
  (`feedback_agentry_hitl_minimization`, `feedback_pings`), not a gap. ④'s gate
  (§8 Q3) must not smuggle a soft threshold in.
- **PII / data-protection layer — OUT.** Already scoped OUT in the next roadmap
  as post-PMF enterprise (`:215`, `:651`). `RFC-data-protection-layer` is about
  state-redis *credential* isolation, **not** PII — do not conflate. agentry
  processes source code on a single-operator substrate; PII obligations arrive
  only at multi-tenant productization.
- **ITSM / paging — OUT (now).** The operator is on-call. Post-PMF (N7-adjacent).
- **saga / compensation / circuit-breaker — already COVERED.** Three-strikes is
  the circuit breaker (`INV-ReworkHardCap`), rework-rewind is saga/compensation,
  disagreement-park is compensation, `INV-ConvergingRoundNoBump` is a refinement
  the REX lacks. The only nicety would be *naming* them in `orchestration.md`
  prose — not a borrow, not in scope.
- **Prompt-versioning as change management — already MOSTLY done.** `prompt.rs`
  changes are RCA-linked by commit (each names the failure + cites the INV
  fence) — better than the REX baseline. A `PROMPT_VERSION` tying prompt
  generations to corpus-regression results (②) is a light follow-on, not a
  keystone; defer to the council.

---

## §8 — Open questions for the architects council

1. **Trace-retention shape (two passes — §3).**
   (a) **Deterministic filter — re-ground, then ratify.** First take a one-time
   `XLEN`/`MEMORY USAGE` byte-profile of a real `:trace` to confirm the reduction
   ratio (the ~95% is plausible-but-unmeasured). Then ratify the taxonomy:
   collapse the `claude`-mirror payload blobs (token-streams + `tool_result`
   bodies) with the **committed → SHA-ref / uncommitted → retain-inline** split
   and a recorded elision-class per entry. Write-path gate: deterministic and
   falsifiable, no model in keep/drop.
   (b) **Structural-trace store — RESOLVED (A2/A3):** bounded redis-downsample
   (`XADD MAXLEN` + 30-day TTL) is the **default** pending (a); the **declared
   external store** is a *forced fallback* only if the measured equilibrium busts
   the state-redis AOF — then a `provisioning` declared workload (the one IaC
   contact point).
   (c) **Cheap-model distill:** confirm the distilled summary is a *derived,
   Recall-tier projection* only (never the evidence ③/④/B5 read), which model
   tier runs it, and the budget gate (all briefs vs failed/novel only; always on
   the filtered input). Owner: EXTEND `brief_state_stream.md ## Retention bounds`.
2. **Behavioral-axis taxonomy.** Which pathologies are *deterministic* (EXTEND
   the profiler span ledger) vs *LLM-judged* (a DiagnosticCrew member, producer
   ≠ judge)? Bound the set against the REX's "layer-3" list.
3. **Model-change eval — RESOLVED in shape (A4):** a **binary** gate (corpus
   parity) at the `just redeploy` SHA-fence — not a soft threshold, so HITL-clean
   (§7). The finer specifics (axis set, parity thresholds) are impl-detail left
   to the implementing slice — not ground in a draft-hardening pass.
4. **Does the audit-trail borrow add anything to B8, or is B8 sufficient?**
   (Provisionally sufficient; confirm no compliance obligation until post-PMF.)
5. **Tier-A timing.** Land retention now to capture the IaC-recovery window, or
   defer to next-roadmap activation? Operator/architects call; this RFC
   recommends *now* (irreversible evidence loss otherwise).

---

## §9 — Sources

- REX: production-AI conference talk (Databricks; 5 pillars + incident playbook),
  transcript in session 2026-06-20.
- Discovery (this RFC): `graph-specs check` = 0 violations; cfdb/rg spec-grep
  over `specs/concepts/` (31+ files), `specs/drafts/`, `docs/rfc/`,
  `docs/roadmap/`; read of `brief_state_stream.md`, `dreaming.md`, `lessons.md`,
  `provisioning.md` (concept + draft), `RFC-declarative-workloads`,
  `RFC-topology-reconciler`, `RFC-fleet-profiler-blackfire-style`,
  `RFC-captain-mission-and-valuation-seam`, `intelligence-substrate-design.md`,
  `next-self-extending-fleet.md`, `role-boundary-cut.md`.
- Keystone evidence: `crates/orchestrator-runtime/src/lifecycle_driver.rs:864`
  (`delete_trace_and_body`); `crates/orchestrator-types/src/trace_writer.rs:55`
  (relocated port); `specs/concepts/brief_state_stream.md:259–296`,
  `## Retention bounds`; `crates/trace-query/src/compute.rs:55–77`.
- Roadmap homes: `docs/roadmap/next-self-extending-fleet.md` B5 (`:185`), B6
  (`:188`), B8 (`:143–158`), N2 (`:380–405`), N5 (`:439–466`, esp. `:455`),
  Fleet Intelligence Substrate (`:289–348`), activation criterion (`:602–619`),
  ground-truth (`:686`).
- Doctrine: `CLAUDE.md` (Spec-first discipline; Active roadmap; HITL),
  `feedback_no_tech_debt_for_speed`, `feedback_no_fleet_during_iac`,
  `feedback_agentry_hitl_minimization`, `feedback_port_adapter_not_split_brain`.

---

## §10 — Council ledger (draft-hardening pre-council, 2026-06-20)

Convened on operator direction ("run council on that draft"). A **4-lens
agent-team architects pre-council** (shared task list A1–A5 + Mailbox
challenge, per `CLAUDE.md §2b`). It is **NOT** the formal roadmap-exit architects
council — `next-self-extending-fleet.md:602-619` gates that on P0-P4 drain and we
are mid-IaC (P1) — but a **draft-hardening pass**, the role
`RFC-fleet-profiler-blackfire-style §3` / `RFC-topology-reconciler §9` hardening
passes play. **Verdict: RATIFY-WITH-AMENDMENTS, no BLOCK anywhere.**
`graph-specs check` = 0 violations re-confirmed at HEAD.

**Lenses:** clean-arch (hexagonal / write-path purity / producer≠judge), ddd
(bounded-context / zero-CREATE / homonyms), substrate (Rust-systems / data
feasibility / §5 facts), roadmap (sequencing / additivity / timing).

**Per-agenda resolution:**

- **A1 (§2 EXTEND / zero-CREATE) — RATIFY w/ amendments.** ①②④ + audit clean; no
  new bounded context; this RFC authors no new top-level `pub` type of its own.
  ③ relabelled **REUSE → EXTEND-pending-B6** — its carrier `BriefOutcome` is a
  **B6 CREATE** per the valuation-seam RFC's own §2 table (`:44`), owner already
  assigned there (N5 / lessons tier); a "latent split-brain on the owner"
  sub-claim was raised and **retracted**. ③ deterministic-axis target corrected
  to **`trace-query/compute`** (not the profiler, which excludes agent time),
  parsed from `tool_use` blocks in the `Event` `claude`-payload, **never** the
  dead `EventKind::ToolCall` (#1977). ② "regression corpus" gets a Distinct-from
  callout (5th sense of "corpus").
- **A2 (§3 two-pass) — RATIFY boundary, amend mechanics.** Deterministic filter =
  write-path gate; cheap-model distill = read-side Recall projection;
  producer≠judge holds (mirrors the derived-projection pattern brief_state_stream
  already owns; N5-Recall REUSEs IntentIndexer/lessons without blurring
  cross-brief `Lesson`). Mechanism is **TTL-then-DEL** (`:848-849`) → EXTEND =
  downsample-in-place. The volume premise survived a full round-trip and is
  **DEFENSIBLE in mechanism** (`emit_claude_line` `claude.rs:473-491` mirrors the
  coder stream-json onto `:trace` in the `Event` catch-all, so token-streams +
  `Read` file-bodies are the dominant bytes) but the **~95% ratio is unmeasured**
  — Q1a gates on a live byte-profile. SHA-ref re-derivation is **committed-only**;
  uncommitted reads retained inline (worktree mutable, torn down `:814` before
  cleanup `:849`).
- **A3 (§5 sequencing) — RATIFY w/ scope correction.** Tier-A rides with IaC
  re-activation (irreversible evidence loss). The keystone **splits**:
  policy-flip = small / Captain-direct / land-now; filter-taxonomy = separable
  non-trivial sub-design. Orthogonality is **conditional** on the store branch —
  bounded-redis-default keeps it IaC-clean; a busted-AOF external store re-couples
  Tier-A behind declarative-workloads. Measure before landing.
- **A4 (§8 Q2/Q3) — RATIFY shape.** Behavioral axes: deterministic →
  `trace-query/compute`, judged → DiagnosticCrew. Model-change eval = **binary**
  gate at the redeploy SHA-fence (HITL-clean); specifics deferred to the slice.
- **A5 (§6/§7 roadmap-fit) — RATIFY.** Body homes in B5/B6/B8/N2/N5, contests no
  slice (roadmap-additive). Convening classified as draft-hardening pre-council
  (RFC stays DRAFT). All four non-borrows correctly OUT.

**Graduation conditions (before formal ratification):** (1) the §8 Q1a live
`:trace` byte-profile locks the store-shape branch; (2) the formal roadmap-exit
architects council ratifies §2/§5/§8 against the then-current substrate; (3) when
B6 authors `BriefOutcome`, its `## BriefOutcome` heading co-lands (doctrine:
top-level `pub` type ⟺ `##` heading, same PR) — that CREATE is B6's, not this
RFC's.

**Process note:** all four teammates self-terminated on convergence (wind-down
clean — `feedback_wind_down_council_on_convergence`); several shipped mid-stream
self-corrections (the volume-premise round-trip; the `EventKind::ToolCall` #1977
trap) that the Mailbox cross-challenge caught — the council mechanism working as
intended.

---

> **Next step:** the draft-hardening pre-council (§10) is done — RATIFY-with-
> amendments, no BLOCK. What remains before graduation: the **formal roadmap-exit
> architects council** (gated on P0-P4 drain) ratifies §2/§5/§8 against the
> substrate as it then stands, and the **one-time `:trace` byte-profile sample**
> (§8 Q1a) locks the store-shape branch. Until both, this stays DRAFT —
> direction-shaping input, not authority.
