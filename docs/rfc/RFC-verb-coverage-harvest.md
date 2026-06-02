# RFC: Verb-coverage harvest — drain behavioral drift from the verb-heavy crates, with a self-enforcing A→B path

Status: COUNCIL-REVIEWED (4-lens: ddd, clean-arch, solid, rust-systems, 2026-05-22). EPIC #793 CLOSED; the §4 `report --verb-coverage` X-ray subcommand SHIPPED at graph-specs pin `f66ff89` (2026-05-31, #1379). Steady-state per-context passes continue under RFC-drift-audit-cadence.
Author: captain (Claude), 2026-05-22.
Council record: `council/verb-coverage-harvest/{ddd,clean-arch,solid,rust-systems}-r{1,2}.md` + `synthesis.md`.
Decision driver: operator — "the most drifted crates (orchestrator-runtime, the orchestratord daemon) are simultaneously the most under-specced; graph-specs / cfdb do not track enough. Find a self-enforcing path / dogfood to resorb the debt — and track A→B to go the full path, not stopping at half A."

## 0. The finding — drift is not "stale specs", it is a tool blind spot

`graph-specs check` reports `0 violations` on develop tip. That number is an
artifact of *what graph-specs measures*, not of architectural health. It enforces
exactly **one** of its four designed equivalence levels: **concept ⟺ `pub type`
name**, bidirectionally. Across all 35 specs there are **0 `rust` fenced blocks,
0 `implements:`, 0 `returns:`, 15 `depends on:`** bullets (all type→type, zero
verbs) — signature- and relationship-level equivalence are dormant. The Rust
reader, by design, **ignores `impl`/`fn`/`const`/`static`.**

So graph-specs is a **noun vaccine**. It inoculates the type *vocabulary* and is
structurally blind to **verbs** — functions, FSM transitions, run-loops,
data-flow. The drift ranking is exactly the verb-to-noun ratio:

| crate | pub fn | pub type | LOC | fraction graph-specs sees |
|---|---|---|---|---|
| **orchestrator-runtime** | 144 | 49 | 16,331 | 49 / 193 |
| **agentry-role-runtime** | 123 | 28 | 10,476 | 28 / 151 |
| orchestrator-types | 43 | 86 | 3,353 | mostly tracked (a type crate) |

`orchestratord`'s run loop is `daemon.rs`: **2,643 LOC, 31 verb-fns, 0 pub type**
(`handle_brief` alone ~670 LOC) — 100% invisible to the vaccine. So are `seed.rs`
(1,269 LOC), `watchdog.rs` (1,058), `lifecycle_driver.rs` (the FSM, 695). Every
repeat-offender outage — #574 FSM stall, #559 await-settled, #495b collapse,
#748/#776 connection sharing — lived in these verbs. The build was green through
all of them because the vaccine does not look there.

**The litmus:** a crate whose value is a *type vocabulary* (orchestrator-types) is
well-fenced. A crate whose value is *behavior over time* (the daemon, the FSM
driver) is unfenced by construction. Drift ⟺ under-spec ⟺ verb-heaviness — the
correlation is mechanical, not coincidental.

## 1. The mechanism already exists — and so does the half-A failure mode

`spawner.md` is a **completed worked instance** of the *invariant-harvest
methodology* (#660 / #661 / #664): declare each contract under
`#### Operational invariants (not enforced by graph-specs)` → maintain a
`#### Fence-rule roadmap` → land the cypher rules. spawner's three shipped and
live in `.cfdb/queries/`. spawner *finished* its harvest.

But: **10 specs declare `Operational invariants`; only `spawner.md` has a
roadmap.** `brief_lifecycle.md` carries ~11 prose invariants (`:392-521`) and no
roadmap — harvested then orphaned. Only 6 of 14 cypher rules cite an owning spec.
The roadmap is a **hand-rolled A→B tracker with no forcing function** — spawner
drained it; the daemon/FSM never started. That is the "stop at half A" failure
mode, already latent on nine specs.

## 2. Decision — scale the harvest, add the forcing function, keep one parser

This RFC (a) generalizes the invariant-harvest methodology into a metric-driven,
**per-bounded-context** program; (b) adds the A→B forcing function the methodology
lacks; (c) preserves exactly one spec parser.

REUSE / EXTEND / CREATE ledger (spec-first discipline):

- **REUSE** — the harvest methodology; the `## Operational invariants` spec
  convention (extended, not duplicated); `.cfdb/queries/*.cypher` as the
  zero-tolerance fence surface; `arch-check.sh` + `arch.yml` as the **single
  composition root**; `/pre-council`; the `doc-self-host-v0` / `agentry-self-host-v0`
  dogfood topologies.
- **EXTEND** — graph-specs gains (i) an *informational* verb-coverage X-ray and
  (ii) opt-in verb-anchoring. Same parser, same AST walk; no second spec reader.
- **CREATE** — only the `INV-<context>-<anchor>` invariant id + the bidirectional
  referential-integrity meta-check. No central registry, no tier enum, no baseline
  file, no `.cfdb/concepts` shadow concept source.

## 3.0 Tier-0 — make illegal states unrepresentable (strictly preferred)

**Before any external fence is considered:** if an invariant can be made a
type-level impossibility, an external fence for it is a code smell. The compiler is
the strongest fence; it never goes stale and needs no CI rule. Of the 6 hand-greps
in `arch-check.sh` today, the council found **3–4 are structural-retirement
candidates**, not fence candidates (see §8). Reach for a newtype / capability-
narrowed constructor / signature change first; fall back to a CI fence only when
the type system genuinely cannot express it. (Caveat, rust-systems: a foreign-type
newtype such as wrapping `ConnectionManager` hits the orphan rule + a caller
cascade, and every Tier-0 `pub type` auto-enrolls in graph-specs L1 — budget the
same-PR spec edit.)

## 3. The invariant contract — one canonical owner, back-linked fences

The draft's original "enforcement-tier tag" is **withdrawn**: all four lenses
found it a *fourth encoding* of the invariant that enforces a tag's presence but
not its truth (a `[tier:cfdb]` bullet whose cypher was never written would pass
CI), and a leaky enum (its values are tool names — OCP churn, SDP-inversion).
Replaced by a back-linked contract (the tree already prefers this form —
`dreaming.md:157`):

- **Canonical record** = one bullet under the **owning** spec's
  `## Operational invariants`, carrying **`INV-<context>-<anchor>`**. The prefix
  *is* the ownership claim — mechanical and greppable.
- **`enforced-by:`** — a pointer to exactly one artifact: a `.cypher` rule, a
  fence file, a named type-level guarantee (Tier-0), or `prose-only: <why>`.
- **`retire-when:`** — a predicate naming the tool-feature or type-change that will
  convert or delete this fence (the forcing function — §5).
- Every fence **back-links** its single `INV-<context>-<anchor>` in its header.
- **Tier is *derived* from the `enforced-by:` artifact's location — never written
  on the invariant.** The §4 histogram is therefore *computed* and cannot lie.

**The CI meta-check** (zero-tolerance, a cfdb-style negative rule / header grep —
**no new parser**): forward — every `INV-*` is cited by a real fence OR carries a
`prose-only:` waiver, else fail; backward — every fence cites a real `INV-*`, else
fail. "fenced vs prose-only" becomes a *computed* state, not an asserted one.

## 4. The X-ray — the metric (informational, never a gate), in graph-specs

A read-only `graph-specs report --verb-coverage` subcommand. **Council-ratified
home: graph-specs**, the sole `specs/` parser. Empirically settled (rust-systems,
against pinned `cfdb 0.4.1`): cfdb's `:Concept` is materialized from
`.cfdb/concepts/*.toml` (a Phase-A stub; agentry has none → zero concept nodes),
and cfdb's markdown scanner *excludes* `specs/` by design. Sourcing the spec-half
from cfdb would manufacture a **second concept source** CLAUDE.md forbids. So:
graph-specs holds the spec verbs and computes `code_fns − cited_verbs`; cfdb
supplies the code-fact fn list; the join lives in graph-specs. No bash re-parse of
`specs/` in `arch-check.sh`; no standalone X-ray tool.

It reports, **partitioned by bounded context (not flat per-crate** — else
`daemon.rs`'s number is a meaningless lump):

- **verb-coverage** — pub fns not cited by any spec, attributed to their owning
  context.
- **derived tier histogram** — counts per `enforced-by:` location. **`grep + prose`
  is the B-debt** — the quantity "stopping at half A" would freeze.

**Homonym guard:** the X-ray *detects* cross-context name collisions and escalates
to council — it **never** auto-resolves them. A name appearing N× across contexts
(e.g. the deliberate `Verdict` / `VerdictKind` / `EventVerdict` / `Outcome` /
`RunOutcome` separation, `outcome.md` H1) is a council question, not a coverage
gap. The X-ray runs as a **step inside `arch-check.sh`**, informational only — not
a gate, not a baseline (nothing to bump; numbers trend to zero).

## 5. The forcing function — DRAIN, do not TAG

The draft's original §5 ("tag the grep `[tier:grep]` + cite an open `b-migration`
issue") is **withdrawn**: it makes each grep legal forever behind a paper trail —
"humans doing what the binary should do" (`08-paired-tools.md:41`). Replaced by:

1. **The `retire-when:` predicate is machine-checkable and tripped by the
   tool-capability's *arrival itself* in CI** — not by a human closing an issue.
   When the named cfdb feature / graph-specs capability / type-change lands, the
   predicate fires and the weaker fence must convert or delete in the same PR.
2. **The 6 greps are *drained* into first-class self-describing fence files** with
   the cypher rules' header discipline, looped by the existing runner — not left as
   tagged bash.
3. **B's definition-of-done remains `grep + prose = 0`**, now enforced by the
   bijection meta-check (§3) + the `retire-when:` predicates, not promised by
   issues.

**Not a ratchet.** No list of *tolerated* violations is bumped. There is a set of
*claimed* contexts, each at zero tolerance, and a *computed* frontier the X-ray
reports. Existing debt is finite and shrinks per-slice; new debt is structurally
impossible (`/gate-contract` blocks unspecced new surface; a new pub fn in a
claimed context fails its bijection). The frontier moves one direction only.

## 6. Dogfooding is first-class — and provably acyclic

The harvest is executed by agentry's own fleet. This is safe because **fences are
static analyzers over source text, run by pinned external binaries
(`arch.yml:80-88`), never importing or executing `orchestrator-runtime`** — the
X-ray works on a corpse, so a broken daemon cannot corrupt its own verdict. Three
rules make the loop acyclic and are binding:

1. **Judging stays in CI, never the daemon** — author ≠ judge at the fleet level,
   the same separation as the methodology gates.
2. **Fences are CI-time on a fresh extract — never consulted from the daemon's
   stale `#620` intake cache.**
3. **Ratification is owned by a context OUTSIDE the dreaming loop (human/council).
   Fleet-authored fences land INERT** (modelled like spec `status: draft` — they do
   not count toward the bijection and block no brief) until ratified. Otherwise the
   system redefines the concepts it is judged against and the control loop becomes a
   tautology.

**The dogfood unit:** one `/pre-council` + harvest brief per bounded context into
`doc-self-host-v0` (spec edits) / `agentry-self-host-v0` (cypher + Tier-0
refactors). Briefs are **EXTEND-only on existing owning specs** — never CREATE a
cross-cutting behavioral-fence doc (a bounded-context violation). Acceptance =
`bash scripts/arch-check.sh` (the fence validates the work that extends it). Slices
parallelize when each adds a new globbed `.cfdb/queries/*.cypher`; they serialize
only on `arch-check.sh` edits.

## 7. Prioritization — by bounded context, worst first

**`daemon.rs` gets no spec.** It is a composition root spanning ≥6 contexts;
authoring `daemon.md` would CREATE a context duplicating six specs (fails the
spec-first CREATE bar — ddd/clean-arch/rust-systems unanimous). Its invariants are
**reattributed** to owning specs, and the file is decomposed into context-conformist
modules as the harvest reaches each:

| daemon.rs invariant | owning spec |
|---|---|
| `dol_*`, `on_all_children`, `compose_meta_verdict` | `dreaming.md` |
| `finalize_shipped_team`, `compose_verdict` | `outcome.md` |
| `await_fsm_settled`, `resolve_rework_target`, reaper+projector conn | `brief_lifecycle.md` + `brief_state_stream.md` |
| `mint_permit` | `permits.md` |
| `resolve_repo`, `fetch_profile` | `repo_materialization.md` / `profile.md` |

**First slice = `brief_lifecycle.md`** (ddd + clean-arch chose it independently):
~11 fully-authored *unfenced* prose invariants already present, a real H1-owned
context, owner of 4 of the 6 greps. Then `outcome.md` / `dreaming.md` (recently
churned), then `watchdog.rs` / `seed.rs` contexts, then `agentry-role-runtime`.

### 7.1 Folded audit worklist — reconciliation is step 0 of each slice

The `spec-consistency-audit.md` findings (~45 contradictions, all in the
unchecked prose layer) are **not a separate fix-stream and are not filed as
standalone issues** — they are folded into the harvest, **routed to each
finding's owning context**, because *you cannot anchor an `INV-*` onto an
invariant whose prose contradicts the code*. Reconciling the contradiction is the
harvest slice's **step 0**; anchoring + fencing follow. Cross-context findings are
NOT crammed into the first slice (that rebuilds the horizontal burger §9 forbids).

| audit findings | owning context / slice | when |
|---|---|---|
| **BL-01…11, XC-06** (FSM-collapse phantom names, Reason/GateConfig, retry predicate, BriefKind) | `brief_lifecycle.md` (+ `brief_state_stream.md`, `brief_retry_budget.md`, `briefing.md`, `intake_validation.md`) | **first slice — step 0** |
| OD-01, OD-02, OD-05, OD-08, **XC-01/XC-02** (`Finding`/`Severity` homonym split-brains), AR-14, OD-03/04 | `outcome.md` / `dreaming.md` / `validation.md` / `review.md` slice | slice 2 — homonyms are **council-escalation** (detect, never auto-resolve) |
| AR-01…13, **XC-04** (`DoneGuard` split-brain) | `spawner.md` / `agent_contract.md` / `registry.md` slice | slice 3 — `DoneGuard` is **council-escalation** |
| MC-01…11 (config-key + brief-1b/S2 future-tense drift) | `configuration.md` / `target_repo.md` / `repo_materialization.md` slice | slice 4 |

The three homonym split-brains (`validators::Finding`, `validators::Severity`,
`coder_precommit::DoneGuard`) are flagged `council-decision-required` in their
owning slice's brief — the slice corrects the *prose* and raises the *ownership*
question; it never unilaterally renames or merges a type (§4 homonym guard).

## 8. Cross-dogfood — the two tool features that *are* B (corrected split)

Verb-anchoring (B2) closes the *coverage* gap; it does **not** retire the
data-flow greps — that is B1. Per `cfdb schema-describe` (rust-systems), the 6
greps split:

- **2 are cfdb `:Literal`-expressible TODAY** (dream_listener no-XADD; triggers-emit
  reach to be implementer-verified) → promote to `.cypher` now, not B-debt.
- **~2 retire structurally (Tier-0)** — `synthesize` non-async (`:Item` has no
  `is_async`; kill via a pure-fn signature) and reaper/projector (the `DedicatedConn`
  newtype, orphan-rule caveat per §3.0).
- **~2 are true residual fences** — `RoleStarted` emit (control-flow presence,
  needs modeling beyond B1's call edges) stays a fence until then.
- **B1 = cfdb receiver-typed `:CallSite` edges** — needed only for the
  reaper/projector pair *if* the newtype is rejected.
- **B2 = graph-specs verb-anchoring** — additive (the Rust reader already ignores
  `fn`; collect `pub fn` + parse one `- verb:` bullet). **Opt-in per spec** (a
  verb-less spec stays L1-only) so the `.cfdb/graph-specs.rev` bump is non-breaking
  and verbs land one PR each. Cross-facts locked as bytes (`cross-locked.json`),
  not SHA-pin + cron.

A→B completes when the `retire-when:` predicates have all fired and the X-ray
prints `grep + prose = 0` — measured, not asserted.

## 9. Execution order (per-slice vertical — never corpus-wide)

1. Operator ratifies this RFC.
2. EPIC "Verb-coverage harvest": children = the §7 contexts (in order), the §4
   X-ray cross-dogfood, the §8 B1/B2 cross-dogfood.
3. **First vertical slice = `brief_lifecycle.md`, end-to-end:**
   - **Step 0 — reconcile (the folded audit, §7.1):** correct BL-01…11 + XC-06 so
     every lifecycle invariant's prose matches code (phantom enum variants, stale
     state/event names, the `Reason`/`GateConfig` gaps, the retry predicate, the
     dead `BriefKind`). You cannot anchor a contradiction.
   - **Step 1 — anchor:** `INV-brief_lifecycle-*` ids on the now-correct invariants.
   - **Step 2 — fence:** each anchor gets `enforced-by:` (cypher / Tier-0 /
     `prose-only:` waiver) + `retire-when:`; the 4 owned greps drain (3 retire
     structurally or to cypher; 1 stays a self-describing fence); the bijection
     meta-check scoped to this context such that deleting an invariant fails CI.
   - Steps 0–1 need no new tooling and dispatch now; step 2's meta-check + cypher
     promotion ride the §9.2 EPIC child that lands the bijection checker.
4. Each later context adopts by precedent; the meta-check widens as contexts are
   claimed; the global mandatory bijection gate flips on only after the last
   context. Same teeth, sliced vertically.
5. Burn down. EPIC closes on X-ray `grep + prose = 0`.

## 10. What this RFC explicitly does NOT do

- No baseline, ratchet, allowlist, ceiling file, or `b-migration`-issue paper trail.
- No second spec parser; no `.cfdb/concepts` shadow concept source; no standalone
  X-ray tool or rival orchestrator script (`arch-check.sh` stays the one root).
- No `daemon.md` or any cross-cutting behavioral-fence doc.
- No central tier enum / registry; tier is derived, invariants are owned per-spec.
- The Captain does not author the specs/fences — those are dogfooded as briefs,
  authored inert, judged in CI, ratified by human/council.
- It does not block on B: A delivers fenced behavioral invariants with today's
  tools (cypher + Tier-0); B is tracked by `retire-when:` predicates and measured
  by the X-ray.

## 11. Council provenance

4-lens council, 2026-05-22, anchoring-free protocol (independent r1 deep-dive
before the draft, adversarial r2 after). Fork (X-ray home) resolved on empirical
interrogation of the pinned cfdb binary. Verdict: RATIFY WITH REVISIONS; all
dissents resolved. Full record in `council/verb-coverage-harvest/`.
