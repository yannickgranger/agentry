# Safe splitting methodology — regression-free reduction of god-objects / god-functions

> **Status: DRAFT — for ratification.** Authored Captain-side 2026-05-30,
> grounded in the `develop_corrupted` forensics (#1396) and the live cfdb
> (schema 0.4) / graph-specs capabilities. Persisted for review on branch
> `docs/safe-splitting-methodology`.
>
> **Freshness note (2026-06-02).** The doctrine below (§1–§4 regime split,
> §6 invariants, §7 run-procedure) is timeless and unchanged. What moved is
> its *application*: the daemon relocation cascade the §5 plan anchored on
> has since **landed on develop** via normal Regime-A review — `daemon.rs`
> is now a 108-LOC facade, `handle_brief` (cog 35) lives in
> `brief_execution_driver.rs`, `run` (now cog 14) in `brief_sequencer.rs`
> (#1299/#1305/#1222/#1223 closed; #1526 invariant backfill merged at
> develop `5856276`). The two §5 enablers — the envelope predicate (Phase 0
> / #1419) and the behavioural pin (§4 / #1420) — remain **unbuilt**, and
> the one remaining god-function is `handle_brief` (#1218). Live status is
> tracked in `docs/safe-splitting-epic-daemon.md ## Status — 2026-06-02`.

## 0. Problem

God-objects (files >~1000 LOC) and god-functions (cognitive complexity
>15) need reducing. On this codebase reduction has a bad history
(`develop_corrupted`: refacto unachieved, concurrent splits, debug-loops
patched with workarounds), and **it is unresolved whether past splits
introduced bugs**. The hard constraint: behaviour-preservation cannot be
human-reviewed (Rust-expertise gap) and the coder cannot run tests (reads
code only). The only machine oracle is the test suite, compiled **once**
by the verifier tier. Therefore regression-freedom must come primarily
from **construction** and **structural equivalence**, not from after-the-fact
review.

## 1. Two regimes — the load-bearing distinction

Every reduction is exactly one of:

| | **Regime A — Mechanical** | **Regime B — Re-architecture** |
|---|---|---|
| What | relocate whole items (re-export seam) **or** extract a block at a *clean seam* (no escaping control flow) | deliberate design change — e.g. control-flow (`continue`/`break`/`return`) → explicit state enum; collapse/merge of responsibilities |
| Behaviour preserved by | **construction** (bytes relocated, not rewritten) | **intent**, vetted by council lenses; *not* by construction |
| Churn | near net-zero | large + expected |
| Guarantee | **structural** — cfdb-envelope + graph-specs prove the contract is unchanged | **behavioural** — a comprehensive pin at the public entrypoint; structure intentionally changed so structural tools cannot certify it |
| Gate | the cfdb-envelope (§4) | behavioural pin (§5) **+** council-lens review **+** cfdb diff read as a *reviewed delta*, not a pass/fail |

**Rule: maximise A, minimise B.** Reduce by mechanical relocation /
clean-seam extraction as far as it goes. Escalate to B only when no clean
seam exists (tangled control flow / state), and only behind a behavioural
pin + council.

**The cfdb-envelope is the classifier.** A change whose `cfdb diff` is
*within* the envelope is Regime A and is structurally certified. A change
*outside* the envelope is Regime B — it MUST take the behavioural path. A
Regime-B change shipped on a coder's *"Maps to the original sites"*
assertion (the `911e569` `handle_brief`→`IterationStep` shape) is the
exact unverified risk this methodology closes.

## 2. The tools — what they do and how they work

### 2.1 cfdb (code facts database)

A static analyser that extracts a Rust workspace into a graph of facts
(nodes + edges) as on-disk JSONL keyspaces. Structural only — it knows
*shapes, signatures, the call graph*; it does **not** know runtime
behaviour, intra-function call order, conditionals, or argument values.

- **Extraction.** `cfdb extract --workspace <root> --db <dir> --keyspace <name>`.
  - **syn tier (default):** AST facts — `Item` (qname, kind, **signature**,
    visibility, line), `Param` (index, name, type), `Field`, `Variant`,
    `ConstTable` (`entries_hash`), `Literal`, unresolved `CallSite`.
  - **`--hir`:** rust-analyzer-resolved facts — **`CALLS`** edges (fn→fn
    call graph), resolved `CallSite` (`arg_count`, `callee_resolved`),
    `EntryPoint`, `EXPOSES`.
  - **`--features quality-metrics`:** `cyclomatic`, `unwrap_count`,
    `test_coverage`, `dup_cluster_id`, **`signature_hash`** on fn nodes.
  - **`--rev <git-sha>`:** extracts from a temporary worktree at any
    commit — snapshot *base* and *HEAD* without checking out.
- **Model (schema 0.4).** Nodes: Crate, Module, File, **Item**, Param,
  Field, Variant, CallSite, EntryPoint, ConstTable, Concept, Context.
  Edges: IN_CRATE, IN_MODULE, HAS_PARAM/FIELD/VARIANT, TYPE_OF, RETURNS,
  IMPLEMENTS, **CALLS**, INVOKES_AT, EXPOSES, LABELED_AS, CANONICAL_FOR.
- **Diff.** `cfdb diff --a <before> --b <after> --kinds node,edge` →
  `{added, removed, changed}` over the canonical sorted dump. This is the
  before/after differ the envelope (§4) consumes.
- **Query / rules.** `cfdb query --keyspace <ks> '<cypher-subset>'`;
  `cfdb violations --rule *.cypher` (exit 30 on any). The agentry ban
  rules live in `.cfdb/queries/*.cypher`, run by `scripts/arch-check.sh`.

The decisive property for us: a fn `Item` carries its full **`signature`**
(and `signature_hash`), so a dropped/changed parameter — the canonical
"pure move" drift (e.g. the `_verifying_key` drop in `bb242cd`) — surfaces
as a **changed** node. `CALLS` edges make the call-graph topology
diffable. graph-specs cannot see either (it ignores free fns); cfdb closes
that gap.

### 2.2 graph-specs

Enforces equivalence between `specs/concepts/*.md` (doctrine) and the
code's **public surface**. `graph-specs check --specs specs/concepts/
--code .` → non-zero on any drift. Structural, not behavioural. Two rules
(`specs/dialect.md ## The CI gate`):

1. **Concept-level equivalence.** Every `pub struct|enum|trait|type` ↔ a
   `## H2` heading, and vice versa. Zero tolerance, no baseline. (Excludes
   free `fn`, `const`, `impl`, non-`pub`, `cfg(test)`.)
2. **Signature-level equivalence (pub trait).** When a `pub trait` H2
   carries a ` ```rust ` fence, the fence's trait declaration must match
   the code (method count, per-method ident / async / self-binding /
   param types / return). Drift = `signature drift`.

A refactor must keep `graph-specs check = 0`. Re-export shims preserve
qnames so it survives mechanical relocation; deleting a pub type without
its H2 breaks it.

### 2.3 Why these two suffice for Regime A (and why mutation is shelved)

For a mechanical relocation / clean-seam extract, behaviour is preserved
**by construction** (bytes moved, not rewritten). cfdb proves the external
structural contract is unchanged (signatures, call-graph, const tables);
graph-specs proves the public-type + spec contract is unchanged; the
verifier **compile** (Rust's borrow-checker) proves the relocated code
type-checks with the same types flowing in/out. Mutation testing only
earns its cost when logic is *rewritten* — i.e. Regime B — and even there
the oracle is the behavioural pin, not a mutant survivor count. Mutation
is therefore **shelved**, not part of the gate.

## 3. The verification envelope (Regime A)

For an extract-method of `F` (block `B` → helper `H`), `cfdb diff
base↔HEAD --kinds node,edge` must show **only**:

- **added:** `H` (`:Item{kind:fn}`); edge `F –CALLS→ H`; edges
  `H –CALLS→ {callees of B}`
- **removed:** edges `F –CALLS→ {callees of B}`
- **changed:** `F` only — `cyclomatic` ↓, `line/loc` shift,
  **`signature_hash` identical**

Any fact outside that envelope means the change is **not** a mechanical
extract. Each out-of-envelope fact maps to a real `develop_corrupted`
failure mode:

| Out-of-envelope fact | Catches | Mode |
|---|---|---|
| a pre-existing Item's `signature_hash` changed | param drop in a "pure move" | `bb242cd` `_verifying_key` |
| a `removed` CALLS edge not re-added under `H` | a call silently dropped | lost behaviour |
| `F.cyclomatic` did not drop | header rewritten, body intact | facade collapse (Step 8) |
| `ConstTable.entries_hash` changed / new pub item w/o H2 | moved const/pub diverged | test-copy split-brain (#1393) |
| `graph-specs ≠ 0` | pub type/trait drift, missing spec | spec drift |
| incoming CALLS to `F` changed | a caller lost/rewired | contract break |

For a **relocate** (god-object), the qname changes with the module, so the
fn appears as **`removed` (old qname) + `added` (new qname), paired by
`name`** — not `changed`. The relocation certifies clean iff: every removed
fn has a name-matched added fn (no `removed`-only = nothing lost, no
`added`-only = nothing invented) **and** each pair's ordered `Param` list +
return type are identical. Param-list equality is the load-bearing check —
the `bb242cd` `_verifying_key` drop shows as `Param` count 7→6 (validated
2026-05-30, syn-level). The S1a re-export seam (`pub use` shims) keeps
graph-specs at 0 across the move.

> **Tooling note (validated):** Item `signature`/`name`/`file` and `Param`
> nodes are populated at **syn level** — sufficient for the relocation +
> param-drop checks. The `CALLS`-edge call-graph balance check (extract
> helper → callees rebalance) needs **`--hir`**; syn `CallSite` nodes are
> re-keyed by `caller_qname` on a move and are noise, so the predicate keys
> on Item + Param (syn) and resolved `CALLS` (hir), never syn `CallSite`.

## 4. Regime B verification (re-architecture)

When no clean seam exists (e.g. `handle_brief`'s `'outer` loop with
`continue`/`break`/`return` escaping the candidate block), a design change
is required. It is **not** structurally certifiable. Gate:

1. **Behavioural pin first, separately.** Before the redesign, the
   entrypoint's observable behaviour must be pinned by tests at the public
   boundary (for I/O-bound fns, the live-infra integration tests). The
   redesign is only as safe as this pin — this is the precondition, and the
   place to invest (coverage now; mutation later if ever).
2. **Council-lens design review** of the new shape (the `IterationStep`
   enum was council-vetted — that is the *correct* process; the churn is
   legitimate).
3. **cfdb diff as a reviewed delta**, not a pass/fail — to surface what
   moved and confirm no *unintended* signature/caller change rode along.
4. **Hard rule:** never ship a Regime-B change on a coder's *"Maps to the
   original sites"* assertion alone. The pin (1) is the proof; the
   assertion is a hypothesis.

**Case study — `911e569` (`handle_brief`→`IterationStep`).** Council-lens
re-architecture, +249/−305 across 544 lines. Correctly a Regime-B change;
its regression-safety reduces entirely to whether `handle_brief`'s
behaviour was pinned before the redesign. The cfdb-envelope would (rightly)
reject it as "not a mechanical extract" — i.e. route it to this section,
not green-light it.

## 5. Plan — actionable, each step self-verifying

### Phase 0 — Stand up the gate (blocks every reduction)
- **0.1** Reproducible `cfdb extract --rev <sha> --hir --features quality-metrics`
  (`scripts/cfdb-snapshot.sh`). **VERIFY:** `MATCH (a)-[:CALLS]->(b)` count
  >0 and a sample fn has non-null `signature_hash` + `cyclomatic`.
- **0.2** Envelope predicate (the only new code): consumes
  `cfdb diff --format json` + a manifest `{target_fn, new_helpers[]}`;
  asserts the delta ⊆ §3 envelope. **VERIFY (its own regression suite):**
  clean-extract→PASS; param-drop→FAIL; dropped-call→FAIL;
  header-only-facade→FAIL.
- **0.3** Wire into the verifier + `arch-ban-refactor-escapes-envelope`.
  **VERIFY:** known-clean extract passes end-to-end; seeded-dirty is BLOCKED
  naming the offending fact. *Outside-envelope ⇒ routed to Regime B, not
  failed.*

### Phase 1 — Validate on the safest real case (relocate, not carve)
A god-object relocation via the S1a re-export seam, or the pure fn
`collect_udep_pairs`. **VERIFY:** cfdb diff = pure relocation; graph-specs
0; tests green; envelope PASS.

### Phase 2 — Reduce the god-functions, serialized, easiest-first
`collect_udep_pairs` (pure) → `pump_events` → `handle_brief`. Per target:
seam-find (clean seam? else relocate-only or Regime B); pin; mechanical
extract brief (exact `lines X–Y → fn helper(params) -> ret` + manifest,
literal cut-paste, zero coder latitude). **VERIFY:** envelope PASS +
`cyclomatic < 15` + tests green. One worktree per target off
`origin/develop`, integration-compile between — **no concurrent split
branches.**

### Phase 3 — Arm the standing rework loop
Once clean at cog>15, flip `FENCE_MATRIX` `Complexity`/`ClonesInLoop`
Warn→Blocker, diff-scoped via the landed `is_in_diff` (S3b/#1099).
**VERIFY:** a seeded cog>15 fn on changed lines is BLOCKED in the coder
belt; a clean PR passes.

## 6. Hard invariants (every phase)

- **No ship-on-disagreement for refactors** — incomplete ⇒ revert.
- **Serialized, isolated worktree** off `origin/develop` — no concurrent
  split branches on a shared clone (the `develop` ref-lock failure mode).
- **Revert-not-workaround** on any envelope/test failure — never layer a
  workaround.
- **Dry-run rehearsal** before each carve — enumerate landing blockers
  (import cascades, spec H2s, seed manifests, escaping control-flow).
- **Regime B is council-gated + pin-gated** — never structurally
  green-lit.

## 7. How to run it safely (spec-first)

1. **Spec-first constraint discovery (before touching anything).** Run
   `graph-specs check --specs specs/concepts/ --code .` → confirm `0`.
   Grep `specs/concepts/` for every type / surface the target touches;
   read the owning H1s to fix the bounded context. The reduction must not
   change ownership — only shape.
2. **Snapshot the base.** `cfdb extract --rev <base-sha> --hir --features
   quality-metrics` → keyspace `base`. This is the equivalence anchor.
3. **Classify the target** (Regime A vs B) by seam-finding: does a block
   with no escaping control flow exist that drops `cyclomatic` <15? If
   yes → A. If no → B (council + pin).
4. **Author the change** at the right granularity (A: exact mechanical
   extract verbs + manifest; B: council-reviewed design + behavioural pin
   precursor). Coder edits code only; never compiles.
5. **Snapshot HEAD + verify.** Extract `head`; `cfdb diff base↔head`;
   run the envelope predicate (A) or review the delta (B); `graph-specs
   check` = 0; verifier compile + tests green.
6. **Ship or revert.** Envelope/tests green ⇒ ship one target. Any failure
   ⇒ revert + root-cause; never workaround. Then the next target, serially.

## 8. Open / unproven

- The envelope predicate (0.2) is unbuilt — the one new artifact.
- The installed cfdb is syn-only; `--hir` + `quality-metrics` builds must
  be provisioned in the verifier tier.
- Regime-B's guarantee is the behavioural pin; for I/O-bound entrypoints
  (`handle_brief`) that pin needs live-infra tests — comprehensiveness is
  the residual risk, and the place a future coverage/mutation step would
  attach.

## 9. Ratification (2026-06-02) — council verdict + binding amendments

Convened as an agent team (per `~/.claude/CLAUDE.md §2b`): five lenses —
rust-systems, SOLID, clean-arch, DDD, adversarial verifier — read this doc,
the companion epic, and the live `handle_brief`/facade tree. **Verdict:
unanimous RATIFY-WITH-AMENDMENTS, zero blockers.** The Regime-A/B split,
construction-first guarantee for A, council+pin gate for B, the CALLS-edge
balance, and the graph-specs invariant all held under adversarial review.
The amendments below are honesty/scope corrections, not design changes; each
cites the section it amends and supersedes any conflicting prior text.

- **A1 [§3, §8] — param-drop oracle: VERIFIED backed (updated 2026-06-02).**
  The council's adversarial-lens claim (source-audit of cfdb 0.5.0: neither
  `HAS_PARAM`/`Param` nodes nor `signature_hash` emitted) was **empirically
  checked against the installed cfdb 0.5.0 on develop and is half-refuted.**
  `cfdb extract --workspace . --keyspace agentry` emits **2602 `HAS_PARAM`
  edges**; `handle_brief` carries all 7 named, indexed params
  (`conn`[0] … `_verifying_key`[5] … `forge_client`[6]), and `i.signature`
  text is populated (`async fn(&mut ConnectionManager, …, &VerifyingKey,
  &reqwest::Client) -> Result`). So the §3 param-drop oracle (ordered
  Param-list **by name+index+count**, plus `i.signature` text) **is backed
  at syn level**, and the epic's "Param 7→6 validated 2026-05-30" claim is
  consistent with the installed build. The verifier was right only on
  `signature_hash` — **null at syn-only** (needs `--features
  quality-metrics`) — but it is **redundant** given `i.signature` + the
  Param list, so it is NOT load-bearing for param-drop detection. Two
  residual nuances for #1419's predicate: (a) syn-only `Param.type` is
  unpopulated, so a param *type* change on an existing name+index is caught
  by `i.signature`-text diff, not the Param list; (b) `i.visibility` IS
  populated (`pub`), so the A6 visibility check is implementable.
  **#1419's residual cfdb-provisioning need therefore narrows to `--hir`
  for the CALLS-edge balance** (verifier tier), with `quality-metrics`
  optional if a single `signature_hash` is preferred over `i.signature`
  text comparison. The Regime-A param-drop guarantee is **no longer
  provisional**.

- **A2 [§4, §5 Phase 0] — the pin AC is *behaviourally-equivalent*, never
  byte-identical.** `handle_brief` runs concurrently with the FSM projector
  task and emits timestamped Redis stream entries; XADD ordering and stream
  IDs are nondeterministic across two live-infra runs. The pin's oracle is:
  same terminal `VerdictKind`, same terminal `BriefState` written to
  `:state`, same set of shipped/failed roles by name — **not** a diff of
  stream contents. The epic's historical `## Slices` S2 wording
  ("replays … identically across two runs") is superseded by this.

- **A3 [§4, #1420 AC] — the pin MUST exercise the F6 arm.** `handle_brief`'s
  `OutcomeProcessing::F6CaptainRejected` arm (`brief_execution_driver.rs:959`)
  returns `Ok(VerdictKind::Failed)` *before* the post-loop terminal-`:state`
  write, violating the `orchestration.md ## BriefExecutionDriver` "terminal
  disposition written before return" invariant **today**. The pin MUST
  include a case that drives F6 and asserts `:state == BriefState::Failed`
  after return. Whether the Regime-B carve preserves or corrects this bypass
  is a load-bearing decision the pin must answer first.

- **A4 [§4 step 2] — "≤15 cognitive" is necessary but not sufficient.** Each
  phase method extracted by #1218 MUST carry a one-line "changes when:
  `<domain event>`" in the brief verbs; the council/reviewer verifies the
  reasons are disjoint. A method can score ≤15 by line-splitting while still
  straddling two concerns; the stated single reason-to-change is what
  distinguishes an SRP decomposition from a chop.

- **A5 [§7] — ownership guard made operational.** For Regime-B changes:
  (i) the invariant prose in the owning H2 (`orchestration.md ##
  BriefExecutionDriver`) is part of the spec surface and MUST be updated in
  the same PR as the carve; (ii) a post-carve check MUST confirm every
  load-bearing invariant in that H2 (FSM authority, settle barrier, terminal
  `:state` write, chain-trigger-before-teardown, precondition-elide
  synthesis) remains implemented in `brief_execution_driver.rs`, not migrated
  to a module owned by another bounded context.

- **A6 [§3] — envelope blind spots to acknowledge** (closed by the verifier
  compile / construction discipline, NOT the envelope): visibility narrowing
  (`pub`→`pub(crate)`) is invisible to `signature_hash`; `#[cfg(feature)]`
  add/remove is not in cfdb's syn schema; `CallSite.arg_count` drift at
  existing call sites is not in the CALLS-edge balance. Add a
  `declared_signature_deltas: []` field to the manifest schema so an
  intentional param removal (#1493 `_verifying_key`) is distinguishable from
  an accidental drop.

- **A7 [§5 Phase 2] — construction-discipline rationale.** "Zero coder
  latitude / literal cut-paste" is also the defense against (a)
  collapsed-responsibility extracts (two concerns merged into one helper —
  structurally clean to the envelope, semantically merged) and (b) call-*order*
  changes within the moved body (CALLS edges verify set membership, not
  sequence). The envelope cannot distinguish these; the discipline is the
  primary defense and the test suite is the backstop.

- **A8 [epic, (a) promotion] — borrow invariant.** On the `BriefExecutionDriver`
  marker→body promotion, the borrowed infra handles (`conn: &mut
  ConnectionManager`, `executor`, `forge_client`) MUST stay method parameters
  on `BriefExecutionDriver::run`, never struct fields — a `conn` struct field
  requires a self-lifetime that propagates to every caller and breaks the
  `tokio::spawn` target. Only per-brief *owned* state (`workspace`,
  `team_shipped`, `team_failure_detail`) may be fields.

**Recorded debt (not a methodology amendment).** clean-arch flagged that
`forge_client: reqwest::Client` on `DaemonAdapters` and in `setup_brief`'s
signature violates `orchestration.md ## DaemonAdapters` ("the lib never names
a concrete adapter type"). A `ForgePort` trait should land before/alongside
#1218 so the Regime-B carve does not thread `reqwest::Client` deeper. Tracked
as a separate issue.
