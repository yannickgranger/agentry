# RFC: Drift audit as a routine, not a rule-change event

Status: COUNCIL-REVIEWED (4-lens: ddd, clean-arch, solid, rust-systems, 2026-05-23; verdict 4×RATIFY-WITH-REVISIONS, §9) — **IMPLEMENTED on develop** under #897 / #899 / #902–#906 / #1036 / #1037 / #1140 / #1141. See `## 10 — Implementation status` for what landed, what diverged from the as-authored design, and the open steady-state items.
Author: captain (Claude), 2026-05-23.
Council record: `council/drift-audit-cadence/{ddd,clean-arch,solid,rust-systems}-r{1,2}.md` + `synthesis.md`.
Companion: extends `RFC-verb-coverage-harvest.md` (council-reviewed 2026-05-22)
from a one-shot EPIC into a sustained operational discipline. Reuses its
invariant contract (`INV-<context>-<anchor>` + `enforced-by:` + `retire-when:`)
without modification.

## 0. The finding — develop has drift, hidden by absent rules

`graph-specs check --specs specs/concepts/ --code crates/` reports
`0 violations` on develop tip. That is **a measurement of what the current
dialect can see**, not a clearance. Every rule the gate enforces today —
concept-equivalence, the Phase F `pub trait` signature fence (`dialect.md:19`,
landed 2026-05-23 commit `4dcab57`) — was authored **retroactively** over a
codebase that long predates it. Phase F's first fence-pass surfaced 9 latent
violations (missing `#[async_trait]`) on code that had been compiling clean for
months. Phase F did not introduce that drift; it **revealed** it.

By induction, the same is true of every future ratchet. The unfenced surface —
relationship bullets (`dialect.md:28-30` parsed-not-diffed), `pub struct` /
`pub enum` signatures, `pub fn`, prose invariants, items nested in `pub mod`
(dialect.md:49) — already carries drift that today's `graph-specs check` cannot
see. The verb-coverage-harvest RFC quantifies it for the verb axis (orchestratord
verb-coverage = `0 / 144`). The relationship-bullet axis is unmeasured but
non-zero (`15 depends on:` bullets across 35 specs, never diffed against cfdb
edges). Both are debts dated to the period before the rule existed.

**The control inversion this RFC reverses:** the prior cascade sketch fired on
*rule-change events*. That assumes the unfenced surface is benign until proven
otherwise. It is backwards. The unfenced surface **is** the drift; the fence is
the lens that makes it visible. Audit is the routine that points the lens.

## 1. Why "trigger on rule change" fails

Three failure modes, each demonstrated by current state:

1. **Couples drift discovery to captain volition.** A fence is added when
   someone notices a contract worth fencing. The drift it would have caught was
   discoverable years before. Phase F could have been authored at any point in
   the project's history; it landed yesterday. The latent drift it surfaced was
   not 1-day-old — it was project-lifetime-old.
2. **Treats the gate as definitional.** `0 violations` becomes architectural
   clearance, because no rule says otherwise. The verb-coverage-harvest RFC
   makes this concrete: orchestratord's `daemon.rs` is 2,643 LOC, 31 verbs,
   0 pub type — 100% invisible to the noun vaccine — and was a repeat-outage
   source (#574, #559, #495b, #748/#776) through periods of green builds.
3. **Provides no schedule for the next rule.** Each ratchet (relationship-level
   in dialect.md's near-future, struct/enum fences, prose invariants via the
   `enforced-by: prose-only` waiver) is a captain ad-hoc. Drift queue accumulates
   between ratchets.

## 2. Decision — audit-pass as routine captain dispatch

This RFC defines a **per-context audit-pass**: a captain-dispatched brief whose
sole purpose is to point the harvest methodology at one spec and the code it
owns, surface what the *current* dialect plus cfdb plus prose-re-read together
detect, and either fence it or document the gap via the existing
`enforced-by: prose-only:` waiver. The pass is the same shape regardless of
which rule class surfaces drift this time (concept, signature, relationship,
verb, prose-invariant). One mechanism, applied repeatedly, drains the latent
backlog and survives every future ratchet.

Audit-pass is **not** a new tool, new topology, new dialect rule, new trigger
daemon. It is a brief shape executed inside the topologies that already exist.

## 3. REUSE / EXTEND / CREATE ledger (council-ratified)

Council walked file:line and converged on this ledger (synthesis §2). The
spec-first CREATE bar applies; nothing here is unjustified surface.

- **REUSE — without modification:**
  - The invariant contract: `INV-<context>-<anchor>` + `enforced-by:` +
    `retire-when:` (RFC-verb-coverage-harvest §3).
  - The `## Operational invariants` spec H3 (worked instance: spawner.md).
  - `.cfdb/queries/*.cypher` as the zero-tolerance fence surface.
  - `scripts/arch-check.sh` + `.gitea/workflows/arch.yml` as the single
    composition root (`captain.rs:40-196` has zero trigger-composition logic;
    composition stays operator-mediated — `_evidence/clean-arch-captain-responsibilities.txt`).
  - `/pre-council` for ratifying proposed fences before they land — and for
    homonym escalation routed from the REMOVE guard (§5).
  - `doc-self-host-v0` (spec edits) / `agentry-self-host-v0` (cypher + Tier-0
    refactors + arch-check.sh edits) as the dispatch topologies.
  - `graph-specs report --verb-coverage` X-ray as the **primary staleness
    signal** (RFC-verb-coverage-harvest §4) — DELIVERED at pin `f66ff89`
    (2026-05-31, #1379); see §4.1 PRECONDITION for current operational state.
  - Captain CLI (`captain dispatch`) for steady-state audit-pass dispatch — no
    new orchestration unit. EXTEND with a thin `audit-queue` subcommand when
    Phase 2 triggers come online; no new crate, no Cargo.toml dep additions
    (toml already a workspace dep — `orchestrator-infra/Cargo.toml:22`).
- **EXTEND — additive:**
  - `docs/audit/<context>.toml` artifact (NEW dir, outside `specs/` to escape
    the CI gate per dialect.md). Schema: `last-audited`, `brief-id`,
    `findings-summary`. Written by the audit-pass brief at completion. Read by
    captain priority computation. **SDP-clean** (fleet → captain, never into
    doctrine). Three lines of code to parse with the existing `toml` dep.
  - `scripts/arch-check.sh` — Phase 1 dead-detection step (`cargo clippy
    -D dead_code` + `cargo machete`) and a dedicated loop for
    `arch-dead-*.cypher` rules. Both additions are inside the single
    composition root — no second root.
- **CREATE — exactly two, both council-justified:**
  - **`const AUDIT_STALENESS_MONTHS: u32 = 6`** in captain Rust source.
    Architectural doctrine, not runtime tuning — change requires PR (audit
    trail). Not env-var, not `AuditConfig`, not RFC prose. (SOLID r2
    self-correction concedes this.)
  - **`arch-ban-dangling-inv-anchor.cypher`** — bidirectional integrity meta-
    check, lands in the first audit-pass PR (single-canonical-form from first
    use; defers create an unprotected gap — clean-arch R3 r2 strengthened).
  - The audit-pass brief shape (§5) itself is a CREATE *of doctrine*, not of
    code. No new crate. No new spec.

## 4. Trigger model — three composable signals, captain composes

The audit-pass fires when **any** of these holds for a given context. Captain
composes; no daemon polls.

1. **Verb-coverage / fence-coverage threshold (state-based).** When
   `graph-specs report --verb-coverage` (RFC-verb-coverage-harvest §4) reports
   a context's `code_fns − cited_verbs` or `grep + prose` metric above the
   threshold, the context enters the audit queue.
2. **Staleness (time-based).** `last-audited` (read from
   `docs/audit/<context>.toml`) older than `AUDIT_STALENESS_MONTHS` (const, §3
   default = 6) puts the context in the queue. Catches contexts whose coverage
   metrics did not shift but whose prose drifted against code churn.
3. **On-demand (operator-driven).** Operator can name a context (e.g. after a
   user-reported behavioral surprise; after a P0 outage's root cause names a
   spec). Audit-pass fires immediately; no need to wait for a metric trip.

A dialect ratchet (e.g. relationship-level equivalence shipping in graph-specs)
is **not its own trigger** — it raises the X-ray's measurement of every context
at once, which causes the existing state-based trigger to fire on the contexts
that now exceed threshold. The ratchet is an input to the X-ray, not a
parallel control plane.

### 4.1 PRECONDITION — day-1 operational state

`graph-specs report --verb-coverage` was DEFERRED at authoring time — the
then-pinned rev (`ecaedb9`) exposed only `check` (empirically confirmed by
rust-systems r1/r2 and DDD r2, `_evidence/rust-systems-tooling-timing.txt`).
**As of 2026-05-31 the pin bumped to `f66ff89` (#1379), which ships
`report --verb-coverage` (`application/src/report.rs`).** Signal 1's
precondition is now met; the table below is updated. The trigger
model still degrades gracefully where a signal is not yet operational:

| Signal | Status | Operational when |
|---|---|---|
| 1 — X-ray threshold | **DELIVERED** (pin `f66ff89`, 2026-05-31) | Subcommand shipped (RFC-verb-coverage-harvest §4). It is a manual captain targeting tool, **not** CI-wired (`arch-check.sh` runs `check` only, per §8). Output is currently coarse — 611 `pub fn` uncited / 0 cited / all `orphaned`; per-context attribution is the next graph-specs increment before this is a precise trigger. |
| 2 — Staleness | **BOOTSTRAPS** | The first audit-pass writes the first `docs/audit/<context>.toml`. Until then, no `last-audited` exists to age. |
| 3 — On-demand | **OPERATIONAL day-1** | — |

For the burndown phase (§6), signal 3 alone is sufficient: the operator (or
captain) names contexts in the `RFC-verb-coverage-harvest §7` priority order
and dispatches passes serially. Signal 2 reaches operational coverage after
~all contexts have had at least one pass. Signal 1 is steady-state.

### 4.2 Additive-extension doctrine

Signal evaluation must be **additive**: adding a fourth signal (e.g.
"post-incident-context-name", "downstream-consumer-breakage") MUST NOT require
modifying the dispatch loop or any prior signal's plumbing. The captain's
signal-composition code is the extension point; its API must accept new signal
predicates without code edits to existing ones. (Predicate-list pattern over
`&[fn(...) -> bool]` is one valid implementation, not prescribed by this RFC —
SOLID r2 advisory.)

## 5. The audit-pass brief shape

One brief per context. Verbs verbatim (the dispatch JSON's `issue_body`):

```
REVIEW    specs/concepts/<X>.md ## Operational invariants     (prose claims)
QUERY     .cfdb/queries/* + cfdb extract on owning FILES of <X> (code shape)
QUERY     graph-specs report --verb-coverage --context <X>     (X-ray; delivered — §4.1)
RECONCILE <prose claim N> ↔ <code shape>                       (step 0, per §7.1)
REMOVE    <every dead code/concept/abstraction surfaced>       (step 0.5 — §5.5)
          GUARD: if the item is a confirmed cross-context homonym
                 (XC-class — `Finding`/`Severity`/`DoneGuard` and the like
                 enumerated in council/verb-coverage-harvest/spec-consistency-audit.md),
                 do NOT REMOVE — ESCALATE to /pre-council instead.
RE-EXTRACT cfdb extract after CREATE-only ANCHOR steps           (step 0.7 — sequencing)
ANCHOR    INV-<X>-<anchor-N> on each surviving invariant        (step 1)
FENCE     enforced-by: <cypher|type|prose-only> + retire-when   (step 2)
UPDATE    docs/audit/<X>.toml: last-audited, brief-id, summary  (telemetry)
```

**Owning files, not crates.** The context's owning files are listed in the
brief payload (single source of truth: the spec H1 prose names the files; the
brief mirrors them). cfdb queries scope via file-path regex
(`i.file =~ '.*<module>\.rs$'`) — precedent at
`.cfdb/queries/arch-ban-podman-outside-spawner.cypher:126-134`.
Required because crate-scoping fires across all 16 contexts when a multi-
context crate like `orchestrator-types` is touched (DDD r1 finding; rust-
systems r2 confirmed feasible).

**Vacuous individual verbs are acceptable.** When RECONCILE finds no actionable
drift, the REMOVE/ANCHOR/FENCE steps may legitimately produce nothing. The
brief writes them as `REMOVE: (none found)`, `ANCHOR: (no new invariants)`,
`FENCE: (no new enforcers)`. UPDATE always lands and is the proof-of-pass
artifact. Reviewer-claude MUST treat vacuous individual verbs as valid; a
fully vacuous brief is impossible because UPDATE is non-optional.

**First-PR conjoints (D9).** The first audit-pass slice (per §6, expected to
be `brief_lifecycle.md`) lands these alongside its own findings, in the same
PR — no deferral:
- `arch-ban-dangling-inv-anchor.cypher` (bidirectional INV-anchor meta-check)
- `arch-check.sh` Phase 1 dead-detection step (§5.5)
- the dedicated `arch-dead-*.cypher` loop in `arch-check.sh` (§5.5)

Acceptance for the dispatched brief:

```
bash scripts/arch-check.sh
&& cargo clippy --workspace --all-targets -- -D warnings -D dead_code
&& cargo machete
&& cargo test --workspace
```

The Phase 1 dead-detection (`-D dead_code` + `cargo machete`) lives inside
`scripts/arch-check.sh` as a dedicated step, not as a parallel script. Phase 2
adds `cfdb violations --rule .cfdb/queries/arch-dead-*` when cfdb gains a
reverse-edge or sub-query-negation capability (`retire-when:` predicate fires
at that capability's arrival — empirically blocked at cfdb 0.5.0 per
rust-systems r1 §1, DDD r2 §A,
`_evidence/ddd-cfdb-dead-rule-feasibility.txt`).

The brief is **EXTEND-only on the owning spec for fence/concept additions**;
CREATE is acceptable per §3 where mandatory. Parallelism rule: passes
parallelize when each adds a new globbed `arch-dead-<context>.cypher`; they
serialize only on `arch-check.sh` edits.

Council fan-out: a `/pre-council` step inside the brief, lens count derived
from the context's complexity, before any `enforced-by:` lands. Ratification
is captured under `council/audit-pass-<context>-<date>/` per the existing
pattern (`council/verb-coverage-harvest/` is the precedent; `council/drift-
audit-cadence/` is this RFC's own).

## 5.5 Zero-dead invariant — REMOVE is mandatory, no carry-over

**Binding rule:** after a per-context audit-pass merges, **zero dead code,
dead concepts, dead abstractions** remain within that context's surface.
Pre-existing dead surface is **removed in the same PR**, never filed as a
follow-up issue, never deferred to a future pass. The audit-pass is the
cleanup.

The three categories the pass must surface and remove:

| Category | Examples | Detection (today — Phase 1) | Detection (future — Phase 2) |
|---|---|---|---|
| **Dead code** | `pub fn` / `pub type` / `pub trait` / `pub enum` declared in the context's owning files with zero workspace callers and no entry in `docs/public_api_allowlist.toml`; `impl` blocks for removed traits; orphaned modules | `cargo clippy --workspace --all-targets -- -D dead_code` + `cargo machete` (catches dead dependencies; ~0.1s) | cfdb cypher rule `arch-dead-<context>.cypher` scoping by file-path regex (`i.file =~ '.*<module>\.rs$'`) |
| **Dead concept** | spec H2/H3 with no matching `pub` item; `INV-<X>-<anchor>` whose underlying invariant was removed; `## Operational invariants` bullets whose prose contradicts reconciled code; dead `enforced-by: prose-only:` waivers | graph-specs concept-equivalence + the RECONCILE step + `INV-*` id grep across `.cfdb/queries/arch-dead-*.cypher` + `arch-ban-dangling-inv-anchor.cypher` | (same — already structural today) |
| **Dead abstraction** | `pub trait` in `src/` with no `impl` in `src/` (port traits with test-only doubles are explicitly NOT dead — they remain alive); type created speculatively with no production caller; `.cfdb/queries/<rule>.cypher` whose `retire-when:` fired; Tier-0 newtype unused | Phase 1 clippy/machete + rust-systems lens manual review for trait-impl topology | Phase 2 cypher rule with negation when cfdb gains it |

### 5.5.1 Two-phase detection (D4, BLOCKING)

The cfdb dead-rule that originally appeared in this RFC's draft is **not
writable at cfdb 0.5.0**. Five query patterns were tested empirically by
council and all fail: `:INVOKES_AT` is caller→callsite only, no reverse edge;
sub-query negation parses as error; multi-step WITH anti-join parses as error
(rust-systems r1 §2, DDD r2 §A,
`_evidence/ddd-cfdb-dead-rule-feasibility.txt`). The RFC's acceptance command
adapts:

- **Phase 1 (TODAY).** `cargo clippy --workspace --all-targets -- -D dead_code`
  + `cargo machete` runs as a dedicated step inside `scripts/arch-check.sh`,
  alongside the existing `graph-specs check` and ban-rules loop. No new
  script, no new binary.
- **Phase 2 (FUTURE).** When cfdb gains a `:CALLED_BY` reverse edge OR
  sub-query negation, the per-context cypher rule `arch-dead-<context>.cypher`
  lands. Phase 2's enabling capability is tracked as a `retire-when:`
  predicate against Phase 1 — when the cfdb feature ships, Phase 1's clippy
  invocation MAY remain for belt-and-braces but the cypher rule is the
  canonical fence.

The OCP contract ("zero dead code/concepts/abstractions remain per-context
post-pass") is unchanged across phases — only the enforcement mechanism
changes.

### 5.5.2 Naming and loop discipline

Dead-detection cypher rules use the **`arch-dead-<context>.cypher`** prefix
(NOT `dead-*`). The `*.cypher` glob in `scripts/arch-check.sh:26` already
sweeps all cypher rules into the ban-rules loop; without a distinct prefix,
dead-rules would double-invoke (once in ban-rules, once in a §5 acceptance
sub-command) and produce semantically-confused failure messages. The
`arch-check.sh` edit lands two loops:

```bash
# ban-rules loop (existing)
for rule in .cfdb/queries/arch-ban-*.cypher; do ...; done

# dead-rules loop (new — Phase 2; inactive shell-only stanza today
# because no arch-dead-*.cypher exists at Phase 1)
for rule in .cfdb/queries/arch-dead-*.cypher; do ...; done
```

(clean-arch R2 r2 strengthened; rust-systems D r2 confirmed verbatim.)

### 5.5.3 Operational definition of "dead"

The workspace compiles and tests pass after removal. If
`cargo clippy --workspace --all-targets -- -D warnings -D dead_code` AND
`cargo test --workspace` AND `cargo machete` go green post-removal, the item
was dead by definition.

This is the false-positive safety net: a cfg-gated or downstream-consumed
item will fail one of these checks and the removal is reverted in that brief
iteration. Workspace currently has **zero feature flags** (rust-systems r1
§3) so `--all-targets` exercises the complete compilation surface.

### 5.5.4 Public API allowlist consultation

`docs/public_api_allowlist.toml` is currently empty (rust-systems r1 §5). The
audit-pass on the `precommit_callers_gate` context **primes** the allowlist;
later audit-passes consult it. If allowlisted, the item is alive by external-
contract claim — but the pass MUST validate that the allowlist entry still
names a real external consumer with file:line evidence in the entry's
rationale. Allowlist entries without current rationale are themselves dead
concepts (cross-context concern; routed to `precommit_callers_gate`'s
recurring passes, not every per-context pass — DDD r1 non-blocking).

### 5.5.5 CREATE conjoint with REMOVE

Every CREATE proposed by the pass (§3) must either consume previously-dead
surface (the CREATE replaces what is being removed) or accompany a REMOVE
that retires the now-obsolete predecessor. A CREATE that adds surface without
retiring the corresponding old surface manufactures dead code — forbidden.

For ANCHOR-only or FENCE-only steps that CREATE new items (e.g. a new
`INV-*` id, a new cypher rule), the **`cfdb extract` step MUST re-run after
those CREATEs and before** the dead-detection acceptance command. Otherwise
the dead-rule queries against a stale snapshot and may falsely flag the
just-created items as dead (SOLID r1 §2 sequencing gap).

## 6. Cadence — burn-down then steady-state

Two phases:

1. **Burn-down (overlaps with RFC-verb-coverage-harvest's EPIC).** The first
   audit-passes consume the verb-coverage-harvest §7 priority list verbatim:
   `brief_lifecycle.md`, then `outcome.md`/`dreaming.md`, then
   `watchdog.rs` / `seed.rs` contexts, then `agentry-role-runtime`. Audit-pass
   *is* the harvest brief at this phase — same work, same acceptance, just
   named such that it survives the EPIC's closure.
2. **Steady-state.** After the §7 contexts are claimed, the X-ray (when
   delivered — §4.1) and the `last-audited` staleness threshold (read from
   `docs/audit/<context>.toml`, compared against `AUDIT_STALENESS_MONTHS`)
   drive ongoing dispatch. Expected steady cadence: ~1-2 audit-passes per
   month at the current 35-spec scale, declining as fences mature. Operator-
   on-demand passes layer on top of metric/time triggers; they do not replace
   them.

Definition of done for an individual pass:

1. `arch-check.sh` clean on the touched context (including the §5.5 Phase 1
   `cargo clippy -D dead_code` + `cargo machete` step, and — once Phase 2
   ships — the context's `arch-dead-<context>.cypher` rule).
2. `docs/audit/<context>.toml` updated (`last-audited`, `brief-id`,
   `findings-summary`).
3. All newly-anchored `INV-*` either `enforced-by:` an artifact or carrying
   a `prose-only: <why>` waiver, and the `arch-ban-dangling-inv-anchor.cypher`
   meta-check passes (zero dangling anchors workspace-wide).
4. **Zero dead code / dead concepts / dead abstractions** within the
   context's surface (§5.5). Pre-existing carry-over is removed in the same
   PR. The §5.5 acceptance commands return zero violations.
5. Every CREATE in the pass is conjoint with a REMOVE that retires its
   predecessor, or consumes previously-dead surface.
6. Any cross-context homonym surfaced during REMOVE was escalated to
   `/pre-council`, not auto-deleted (§5 REMOVE guard).

There is no global definition of done. The routine does not close. That is the
point: drift discovery is continuous because rules are authored continuously.
What does close, per-context per-pass, is the zero-dead invariant — and once
closed, the §5.5 mechanism keeps it closed via CI.

## 7. Relation to RFC-verb-coverage-harvest

| Concern | verb-coverage-harvest | this RFC |
|---|---|---|
| Diagnosis | graph-specs is a noun vaccine; verbs are blind | every rule was authored retroactively; "0 violations" measures the lens, not the surface |
| Methodology | invariant-harvest with `INV-*` + `enforced-by:` + `retire-when:` | **reused unchanged** |
| Scope | the *verb* axis specifically | every rule class, present and future, including verb |
| Time horizon | one EPIC, burndown to `grep + prose = 0` | a routine that survives the EPIC's closure |
| New abstractions | the X-ray subcommand; `INV-*` id; bijection meta-check | `docs/audit/<context>.toml` operational ledger; `const AUDIT_STALENESS_MONTHS`; `arch-ban-dangling-inv-anchor.cypher`. No new crate. |
| Dogfood | doc-self-host-v0 / agentry-self-host-v0 per context | **same topologies, same per-context shape** |

If RFC-verb-coverage-harvest ratifies first, this RFC consumes it. If both
ratify together, this RFC's phase 1 (§6) is the verb-coverage-harvest EPIC
under another name. If only this RFC ratifies, the burn-down still happens — at
slower cadence, without the X-ray's targeting precision, and serially because
the metric is hand-derived per pass.

## 8. What this RFC explicitly does NOT do

These are doctrine boundaries, not abstraction bans. CREATE remains available
to the council where mandatory — the items below are *outcomes* the design must
not produce, not *components* it must not include.

- No baseline, ratchet, allowlist, ceiling file, or paper-trail issue stream
  for accumulated debt.
- No second spec parser. If a new tool is mandatory, it consumes
  `graph-specs` and `cfdb` output; it does not re-parse `specs/`.
- No `.cfdb/concepts` shadow concept source. cfdb's concept ingest stays
  Phase-A-stub for agentry (consistent with RFC-verb-coverage-harvest §4).
- No automatic trigger on rule changes — the X-ray's measurement *of* the new
  rule is the trigger, mediated by the captain. Council ruled (§9 contested
  point 2) that no separate audit-orchestration unit is mandatory; captain CLI
  is the host, extended with a thin `audit-queue` subcommand when Phase 2
  triggers come online.
- No `last-audited` CI gate. Operational telemetry only; weaponizing it would
  invert the human-directs / fleet-implements axis (CLAUDE.md
  `feedback_human_directs_fleet_implements.md`). The field lives in
  `docs/audit/<context>.toml` (outside `specs/`, outside the CI gate, per
  the council-ratified §3 EXTEND).
- No global definition of done. Audit-pass is a routine because drift is a
  routine.
- No force-fit. If an existing crate, topology, or skill cannot host a new
  responsibility without blurring its bounded context, the correct outcome is
  a CREATE backed by the spec-first bar — never a contorted EXTEND that leaves
  dead code, dead docs, or stranded invariants behind.
- **No carry-over.** No "we'll clean it up next pass." No "out of scope for
  this brief." No `// TODO(#NNN): remove later` paper trail. Pre-existing dead
  code/concepts/abstractions within the touched context are REMOVED in the
  same PR (§5.5). The pass fails its own definition of done otherwise.
- No speculative CREATE. A CREATE without a current caller in the same PR is
  itself dead abstraction (§5.5 third row); it must wait until the consumer
  brief, or land conjointly with that brief.

## 9. Council provenance

4-lens council, 2026-05-23, two-round adversarial protocol (independent r1
deep-dive before the draft existed in this revised form, adversarial r2 after
each lens read the other three's r1). Full record:
`council/drift-audit-cadence/{ddd,clean-arch,solid,rust-systems}-r{1,2}.md`
plus `synthesis.md`. Evidence dumps:
`council/drift-audit-cadence/_evidence/`.

**Verdict: 4 × RATIFY WITH REVISIONS, zero REJECTs.** The 12 required deltas
(D1–D12) enumerated in `synthesis.md §3` are applied to this RFC.

**Contested-point final dispositions** (synthesis §4):

| # | Point | Disposition |
|---|---|---|
| 1 | `last-audited:` leak? | Moved to `docs/audit/<context>.toml` (4/4 unanimous). |
| 2 | Mandatory CREATE for audit-orchestration unit? | NO. EXTEND captain CLI with `audit-queue` subcommand. (3/4 explicit, 1 silent-no-objection.) |
| 3 | Ship order vs RFC-verb-coverage-harvest? | Parallel ratification; first brief serializes on `arch-check.sh` edits with the X-ray delivery PR. |
| 4 | Threshold N location? | `const AUDIT_STALENESS_MONTHS: u32 = 6` in captain Rust source. PR is the audit trail. (SOLID r2 self-correction conceded against own r1.) |
| 5 | X-ray fallback metric (if delayed)? | NOT CREATE-eligible. Fallback is manual derivation at slower cadence (the pre-X-ray current state). Day-1 PRECONDITION §4.1 documents the degradation explicitly. |
| 6 | Zero-dead false-positive net? | Two-stage: Phase 1 = `cargo clippy -D dead_code` + `cargo machete` (workspace, today). Phase 2 = cfdb cypher when reverse-edge ships. ISP-correct. |
| 7 | Test-only abstractions? | Rule wording: "pub trait in `src/` with no `impl` in `src/`" — port traits with test-only doubles are NOT dead. No blanket `cfg(test)` exemption. |
| 8 | Allowlist liveness? | Route the liveness check to the `precommit_callers_gate` context's recurring passes (single owning context), not every per-context pass. Allowlist currently empty (rust-systems r1 §5). |

**Open follow-ups** (not blocking ratification, scheduled by §6 burndown):

- **F1** — `serde_yaml = "0.9"` at `crates/orchestrator-runtime/Cargo.toml:55`
  is dead (rust-systems live find, cargo-machete confirmed 0.103s). First
  audit-pass on orchestrator-runtime's owning context REMOVEs it.
- **F2** — `docs/context-map.md` has a `brief_lifecycle → registry` gap
  (NodeClass/NodeId dependency undocumented). First `brief_lifecycle.md`
  audit-pass updates it as part of RECONCILE.
- **F3** — `docs/public_api_allowlist.toml` is currently empty. First
  `precommit_callers_gate` audit-pass primes it.
- **F4** — Upstream feature request to `yg/graph-specs-rust` (or whichever
  owns cfdb's cypher dialect): `:CALLED_BY` reverse edge OR sub-query
  negation. Once delivered, Phase 2 of D4/§5.5 triggers.
- **F5** — Future `captain audit-queue` subcommand observes the §4.2
  additive-extension doctrine; first implementation should use the
  predicate-list pattern (SOLID r2 advisory).

## 10 — Implementation status (develop @ db11569, 2026-06-02)

This RFC's machinery shipped incrementally under the issue EPICs below; the
council design (§§1–9) is unchanged. This section reconciles the as-authored
prose against develop — the doc↔code drift the routine itself exists to catch,
turned on its own RFC.

**Landed:**

- `docs/audit/<context>.toml` operational ledger — ~22 contexts populated
  (`last-audited` / `brief-id` / `findings-summary`), written by the per-context
  passes under #901 / #902–#906.
- `const AUDIT_STALENESS_MONTHS: u32 = 6` — `captain_ground.rs`, surfaced in
  every grounding sheet (#897 foundation, Slice B).
- `scripts/arch-check.sh` Phase 1 dead-detection (`clippy -D dead_code` +
  `cargo machete`) plus the Phase 2 `arch-dead-*.cypher` loop scaffold.
- 163 `INV-*` operational-invariant anchors across ~30 `specs/concepts/`
  (#902–#906 / #1140).
- `graph-specs report --verb-coverage` X-ray — DELIVERED at pin `f66ff89`
  (2026-05-31, #1379); §4.1 Signal-1 precondition now met (`application/src/report.rs`).
- Follow-ups F1 (`serde_yaml` dead dep) and F2 (`context-map` gap) drained.

**Diverged from the as-authored design (intentional):**

- The §3 / §5 / §9-D9 `arch-ban-dangling-inv-anchor.cypher` bidirectional
  INV↔fence meta-check landed **inline** in `scripts/arch-check.sh:198` rather
  than as a standalone cypher rule — chosen so the check does not have to evolve
  per new context's anchors (rationale recorded in
  `docs/audit/brief_lifecycle.toml`). The §3 CREATE item and §5 D9 conjoint are
  satisfied by the inline form.

**Open (steady-state):**

- #908 — `precommit_callers_gate` pass + prime `docs/public_api_allowlist.toml`
  (still empty, `names = []`).
- #909 — `captain audit-queue` subcommand (Signal 1/2 automated dispatch).
- Signal 2 (staleness) is currently **cosmetic**: `AUDIT_STALENESS_MONTHS` is
  displayed in the grounding sheet but no code reads `docs/audit/*.toml`
  `last-audited` to compute which contexts are stale.
- Phase 2 `arch-dead-*.cypher` rules await the cfdb `:CALLED_BY` reverse edge /
  sub-query negation (F4 upstream).
- X-ray output is coarse (0 cited / all `orphaned`); per-context attribution is
  the next graph-specs increment before Signal 1 is a precise trigger.
