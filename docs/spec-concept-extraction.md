# Spec concept extraction — methodology

How we surface latent spec content (sub-type headings, behavioral
prose) from `specs/concepts/*.md` into a council worklist, deliberate
ownership and duplication, restructure code in place, then widen the
graph-specs gate to the new granularity.

This is the inverse of authoring forward. Information already exists
in the corpus — buried in H4 subsections, often tagged "(not enforced
by graph-specs)" — but is invisible to the type-level concept gate.
Extraction → council → drain promotes it to canonical without
rewriting from scratch.

## When to run this

- The graph-specs gate is shallow and you want to widen it (e.g. gate
  trait method signatures, gate pub fn surface, gate pub const
  values). The widening is the **consequence** of canonical specs at
  the new grain; you cannot widen without that grain.
- An audit finds spec scars — H4s parented under adapter structs that
  describe abstract behavior, doctrine prose scattered across many
  specs, recurring section titles that suggest a missing canonical
  doc.
- Periodic hygiene (quarterly?) — H4s accumulate as authors fold new
  behavior into existing specs under whichever H2 was closest.

This is **not** for fixing one spec at a time — `/pre-council` already
covers single-scar deliberation. This is for batch extraction across
the corpus.

## Workflow

```
extract H4 inventory
        │
        ▼
cluster + score (heuristic)
        │
        ▼
materialize specs/_temp/concept-extraction.md
        │
        ▼
council ratifies dispositions (one pass over the full file)
        │
        ▼
drain row-by-row: code refactor + spec edit per disposition
        │   (each merge removes a row)
        ▼
file empty → canonical specs are at the new grain
        │
        ▼
widen graph-specs gate (add the new equivalence rule)
```

The temp spec is **transitional**. Empty file = drain complete = gate
can widen. The leading underscore in `specs/_temp/` keeps it outside
`specs/concepts/`, which is the only path graph-specs walks
(`specs/dialect.md` §"Registry boundary"). So the worklist is
invisible to the gate by construction.

## The heuristic pipeline

Three signals per H4, picked in priority order:

1. **Title-derived crate.** Tokenize the H4 title, lowercase, strip
   parens, split on word boundaries. Look up each token (and adjacent
   pairs) against a token→crate index built from cfdb (`:Item.name`
   lowered, plus file basenames without `.rs`). Distinctive tokens
   like `auth_probe`, `daemon`, `reaper`, `materialization` resolve to
   their owning crate with high confidence. Generic tokens like
   `invariants`, `mapping`, `flow` don't resolve.

2. **Parent H2 crate.** Each H2 in `specs/concepts/` is itself a pub
   type name (217 of 217 H2s match a pub type — that's the gate's
   current rule). Look up the parent H2 → cfdb → crate. This is the
   strong signal for generic-title H4s where the parent H2 *is* the
   concept and the H4 is invariants/notes about it (`## ProfileFetchError
   #### Operational invariants`).

3. **Body identifier counts.** Backticked identifiers in the H4 body
   resolved to their crates, picked by mode. Noisy because the typed
   surface (`orchestrator-types`) is cited everywhere; use as a
   fallback signal only.

Priority: title (high-confidence) > parent (high for generic
headings, medium otherwise) > body (low) > `?` (none).

Each row carries `signal: title:<tok>|parent:<H2>|body|none` and
`confidence: high|medium|low|none` so council can skim
high-confidence rows and focus deliberation on low/none.

## Tags

Pre-applied to flag rows that fit a known disposition without
deliberation:

- `UNGATED_BY_DESIGN` — title contains `(not enforced by graph-specs)`
  or `(out of scope ...)`. Council confirms: do we widen the gate to
  cover this, or accept ungated and document why?
- `DOCTRINE_CANDIDATE` — title matches a cross-cutting policy pattern
  (`Trust boundaries`, `Forbidden patterns`, `Intentional non-goals`,
  `Ubiquitous language`, `Cross-references`, `Enforcement`, `Public
  items`, `Aliases`). Likely disposition: `EXTRACT_DOCTRINE_DOC`.
- `TRANSIENT_CANDIDATE` — title matches `Migration` / `Migration plan`
  / `Migration appendix`. Likely disposition: `DELETE_TRANSIENT` once
  the migration has landed.

Tags are hints, not commitments. Council can override.

## Disposition vocabulary

Council fills `proposed_disposition:` per row (or per cluster) from:

- `PROMOTE_TO_H2` — becomes a concept H2 in some
  `specs/concepts/<name>.md`. Use when the H4 describes a bounded
  context or abstract concept that deserves its own spec entry. The
  `code_refactor` slot names what code moves/renames to match.
- `MERGE_INTO <target>` — fold into another existing concept. Use
  when the H4 is a duplicate or sub-aspect of a concept already
  spec'd elsewhere.
- `EXTRACT_DOCTRINE_DOC` — promote to `docs/<topic>.md`. Use for
  cross-cutting policy that isn't a concept (security boundaries,
  operational doctrine, naming conventions).
- `KEEP_AS_H4_PROSE` — stay as narrative under the current parent;
  never gate. Use when the content is genuinely descriptive prose
  about an existing concept, not a separable concept itself.
- `DELETE_TRANSIENT` — was migration scaffolding for a prior PR,
  drop. Use when the H4 documented a since-completed transition.

## Clustering

H4s are grouped by `dup_class` (the title normalized — parens
stripped, backticks dropped, lowercased). When `cluster_size > 1` the
temp spec emits a cluster header above the group and council ratifies
**one disposition for the whole cluster.** Drain still happens
row-by-row but the decision was made once.

For the 2026-05-23 extraction, the only multi-row clusters were
`operational invariants` (×10) and `context mapping` (×2). The
remaining 38 rows are unique-titled.

## Sort key

Rows are sorted by `(-cluster_size, dup_class, owning_crate, file)`:
multi-row clusters first (so the council header lands before its
rows), then alphabetical within cluster, then grouped by inferred
crate, then by source file. The drain order is whatever council
chooses after dispositions are filled in — the sort is for review
ergonomics during ratification, not for execution.

## Generation

The extraction is mechanical. Reusable Python lives at
`/tmp/gen_temp_spec_v2.py` in the session that produces the file (it
isn't versioned because the inputs — cfdb keyspace + specs corpus —
evolve, and the script is regenerated when re-run). The script reads
two intermediate files: `/tmp/pubname_to_crate.tsv` (pub item name →
crate, from cfdb) and `/tmp/cfdb_tokens.tsv` (token → crate → weight,
from cfdb names + file basenames). Both are derived from a fresh
`cfdb extract --workspace . --keyspace agentry`.

Re-runs should always rebuild the cfdb keyspace before running the
script. The token index is the load-bearing input — a stale index
mis-attributes ownership.

## Drain cleanliness criteria

The drain phase moves H4 prose between locations (cross-spec, cross-doc,
cross-H2). It must not leave dead remnants. Each drain brief MUST verify
the criteria below before merging — they are mandatory acceptance, not
hints.

### Five risk classes

1. **Move-without-delete.** H4 copied to new home, original still
   present. Spec duplication is the very split-brain the extraction
   workflow exists to fix.
2. **Stale cross-references.** Other specs / docs / code reference the
   moved H4 by its old location → broken links, dead pointers.
3. **Vestigial code.** Types / constants / fns that existed only to
   support a now-moved-or-deleted spec → dead code (the
   `parse_target_repo`-class — survived the spec move only because the
   spec wasn't enforcing).
4. **Vestigial fences.** `.cfdb/queries/*.cypher` rules or graph-specs
   gate entries that protect concepts no longer at the named location
   → fence pointing at nothing, false-green on next CI run.
5. **Worklist orphans.** `specs/_temp/` directory persists after drain
   completes → orphan working dir, future re-extraction confused by
   stale prior-run residue.

### Per-phase guards

| Phase | Critical check |
|---|---|
| **A — doctrine extraction** | Source spec H4 REMOVED (not duplicated). New doctrine doc indexed in `docs/README.md` (existing orphan-doc rule — `docs/README.md:3`). Source spec gets a one-line cross-reference stub pointing to the new doc location so readers don't lose the trail. `git grep -F '<old-h4-title>'` confirms zero residual references. |
| **B / C / D — re-parents** | H4 deleted from OLD parent's body. Old parent's prose body re-read after the move to confirm no orphan sentences left behind (`"see the FSM transition flow below"`-class). For cross-file moves, the destination spec must already own the concept being described (verify against the bounded-context map in the ratified file's preamble §1). `graph-specs check` still `0 violations`. |
| **E — `DELETE_TRANSIENT`** | Pre-delete RE-GREP for each named code symbol — the council's verification may be stale by drain time. For row 36: `git grep -nF parse_target_repo` must still be 0. For row 35: pre-collapse `BriefState` variants (`Authoring`, `Verifying`, `Reviewing`), `PhaseGates`, `ReworkTarget` all 0. For row 49: `BriefKind` 0. If any live reference is found → **STOP, do not delete**, file the live reference as a bug, the row stays in the worklist until the code is cleaned up. |

### Cross-cutting acceptance (every drain brief)

- [ ] `graph-specs check --specs specs/concepts/ --code .` → `0 violations`
- [ ] `cfdb extract` + run all `.cfdb/queries/*.cypher` rules → zero violations
- [ ] `cargo test --workspace` → green
- [ ] `git grep -F '<old-h4-title>'` → 0 matches anywhere outside the row's source location
- [ ] Each H4 drained → row REMOVED from BOTH `specs/_temp/concept-extraction.md` AND `specs/_temp/concept-extraction.ratified.md` (the worklist drains as rows land; the temp files shrink monotonically toward empty)
- [ ] For new doctrine docs (Phase A only): `docs/README.md` entry added in the same PR (existing orphan-doc fence)

### Drain finale (after Phase E completes)

- [ ] `specs/_temp/concept-extraction.md` → deleted
- [ ] `specs/_temp/concept-extraction.ratified.md` → deleted
- [ ] `specs/_temp/` → `rmdir` (no empty directory left in tree)
- [ ] `docs/spec-concept-extraction.md` v3 Deltas (this file): append drain-completion entry summarizing what landed and what didn't
- [ ] Final `graph-specs check`: still `0 violations` — and now the gate-widening conversation (Phase F downstream) can re-open with canonical specs at the new grain

### Dependency-order discipline for re-parenting

Phases B, C, D move H4s between parent H2s. Every move MUST respect
the existing layered dependency direction:

- **Domain types ← Ports (traits) ← Adapters (impls)** at the code level
- **Concept H2 ← Adapter H2** at the spec level (adapter spec H2
  references the concept, not the inverse)
- **`orchestrator-types` ← `orchestrator-infra` ← `orchestrator-runtime`** at the crate level

A re-parent that moves prose FROM a concrete adapter H2 TO an abstract
port/type H2 (the headline RedisReaperSink → BriefState/BriefEvent/
ReaperSink moves) is **clean by construction** — it moves prose UP the
dependency stack, which only deletes a downward dependency (the
adapter's spec stops describing things it doesn't own).

A re-parent that moves prose FROM a concept H2 TO an adapter H2 would
be **forbidden** — it creates a new downward dependency (the concept's
spec would now describe adapter-specific behavior). None of the
ratified rows propose this direction; the criterion exists to catch
future runs.

Cross-file re-parents (e.g. row 17: `brief_contract.md ## AssertionId`
→ `briefing.md ## Brief`) must verify that the destination spec
already conceptually owns the moved content. The bounded-context map
(ratified file preamble §1) is the authority — if the destination is
in the same context, the move is clean; if it crosses contexts without
a doctrine-doc detour (Phase A), STOP and re-deliberate.

## Stage B — Architectural improvement & in-place restructure

> **CRITICAL.** Stage A (everything above) produces specs at the
> as-is grain — an inventory of what exists. Stage A is NOT the
> destination. The methodology does NOT stop here. Stopping at
> Stage A produces "drift documentation," not drift control: the
> PR record shows specs + fences over code that itself was never
> improved. Substrate-auth (PR #876) and the brief_lifecycle drain
> (PR #876 / #873) shipped Stage A only — across 17 files, zero
> were under `crates/`. That is the failure mode this section
> exists to prevent.
>
> Stage B is mandatory before declaring a methodology run complete.

### What Stage B does

Takes the as-is specs (Stage A output) and IMPROVES them to a
canonical shape (better bounded contexts, removed duplications,
killed dead concepts, added missing abstractions, corrected
dependency directions). Then derives the matching code restructure
from the spec diff. The code work IMPLEMENTS the spec evolution; it
is not an independent design step. Then enforcement (graph-specs +
cfdb) locks the new equivalence.

**Specs LEAD code.** Specs are the cheap design medium (text vs.
compile-graph cost). Architecture gets debated and resolved at the
spec layer BEFORE any code rolls. Once specs are canonical, code
moves are mechanical implementation of the spec evolution.

### Workflow (extends the diagram in §"Workflow")

```
Stage A drain complete  →  specs are at the as-is grain
        │
        ▼
Stage B — council improves specs to canonical
   ├─ identify split-brains, missing abstractions, dead concepts,
   │  misplaced behaviors, inverted dependencies
   ├─ EDIT existing specs in place; CREATE new spec ONLY when the
   │  canonical home for misplaced content doesn't yet exist AND
   │  the source content vanishes from its old location
        │
        ▼
spec PR — canonical doctrine lands
        │
        ▼
derive code restructure plan from the spec diff
   ├─ per moved/renamed/deleted/merged concept: a code verb
        │
        ▼
code PR(s) — in-place restructure (MOVE/RENAME/DELETE/MERGE/EDIT)
        │
        ▼
fence PR(s) — graph-specs signature fences + cfdb cypher bans
        │
        ▼
methodology run complete — zero dead artifacts
```

### In-place restructure — binding constraints

Stage B work MUST be **targeted in-place improvement**. Standing
up a parallel architecture and migrating is a banned anti-pattern —
it generates duplication during the migration window, leaves dead
artifacts after, and almost never completes (the old structure
becomes a tombstone the team is too scared to delete).

**Allowed verbs only** (per disposition row, per substrate):

| Verb | Meaning |
|---|---|
| `MOVE <item>` | source vanishes, target receives. Never both. |
| `RENAME <item>` | in-place rename of an existing item. |
| `DELETE <item>` | dead code or spec — gone, no replacement. |
| `MERGE <A,B> → <C>` | one survives, others removed entirely. |
| `EDIT <item>` | in-place modification of an existing item's body / signature. |
| `EXTRACT <from> → <to>` | misplaced content pulled OUT of source; source MUST vanish; target is either an existing under-used home or a single new home that REPLACES the misplaced source. Never parallel. |

**Forbidden patterns** (terminal violations — drain rejected):

- "Create new X alongside old X, migrate later" — that IS the
  parallel-architecture failure mode.
- "Build v2 then sunset v1." Same shape, slower.
- Wrapper / facade / shim layers that preserve the old behind a
  new name. The old is what's wrong; hiding it doesn't fix it.
- Any disposition where source AND target both remain after the
  drain merges.

### Post-drain invariant (the zero-dead-artifacts gate)

Every Stage B drain PR MUST verify:

- [ ] `git diff --stat` shows no orphan files added without
      corresponding deletions for the work they replace. A net
      +N-files PR is suspect — justify each new file as either
      (a) the canonical home for content moved out of an existing
      file (source deleted in same PR), or (b) an extension of
      already-canonical structure (new module under an existing
      crate that doesn't duplicate behavior).
- [ ] `graph-specs check --specs specs/concepts/ --code .` →
      `0 violations` (specs and code remain equivalent at the new
      grain).
- [ ] `cfdb extract` + all `.cfdb/queries/*.cypher` → zero
      violations (no duplicated implementations, no banned literals
      escaping into newly-created code).
- [ ] `cargo build --workspace && cargo test --workspace` → green.
- [ ] Dead-pub gate (precommit_callers_gate) → zero orphan new pubs.
- [ ] `git grep -F '<old-name>'` for every RENAMEd / DELETEd item →
      zero matches outside the changelog.
- [ ] Net LOC trend: per-substrate, code count goes DOWN or stays
      flat. A Stage B PR that increases LOC by N is suspect — the
      restructure should COMPRESS the architecture, not expand it.
      Justify any net-positive LOC PR.

### Per-substrate triplet (the new minimum unit of progress)

Each substrate cleaned up by Stage B ships as a **three-PR triplet**
(or one bundled PR if the changes are small enough to review
together — but the three pieces must be present):

1. **Spec PR** — EDITs to existing `specs/concepts/*.md` files (or a
   single new spec file that REPLACES misplaced content vanishing
   from its source). Declares the canonical shape.
2. **Code PR** — MOVE/RENAME/DELETE/MERGE/EDIT in `crates/**` to
   implement the spec. Source code vanishes from old locations.
   `graph-specs check` → 0 violations.
3. **Fence PR** — `.cfdb/queries/*.cypher` and / or ` ```rust `
   signature fences in the canonical spec to lock the new equivalence
   (catches the next drift). Zero existing violations required pre-
   merge.

**Order matters:** specs land first, code lands second, fences land
third. Reverse order is forbidden — fences over not-yet-canonical
code would either gate the wrong shape or have to be updated
mid-stream.

### Council B framing (distinct from Council A)

Council A (Stage A) lenses asked "which bounded context owns this
concept? what's the right H2 to host this H4?". Their disposition
vocabulary was spec-shape (PROMOTE_TO_H2, MERGE_INTO, EXTRACT_DOCTRINE_DOC,
KEEP_AS_H4_PROSE, DELETE_TRANSIENT) — all spec edits.

Council B (Stage B) lenses ask a different question per row:

> "Given the as-is spec describes the as-is code shape, what is the
> canonical shape, and what TARGETED IN-PLACE moves get us there
> with zero dead artifacts?"

Council B disposition vocabulary uses the in-place verbs above. Each
row outputs:

- `canonical_shape: <short description of the target architecture>`
- `spec_edit: <which spec H2(s) get EDIT/MOVE/MERGE/DELETE>`
- `code_verb: <MOVE/RENAME/DELETE/MERGE/EDIT/EXTRACT — with file:line refs>`
- `enforcement: <which cypher rule or signature fence catches the next drift>`
- `compile_cost_estimate: <none / <50 / 50-200 / >200 LOC>`
- `drain_order_rank: 1..N` (lowest-risk + tightest-blast-radius first)

`CONTESTED — <reason>` remains a valid output for genuinely
unresolvable rows; the drain handles those one at a time with
sharper focus.

Author-of-record discipline (per v3 Deltas) still applies — captain
designates ONE lens at council kickoff; peers contribute via
SendMessage only.

### Stage B is NOT optional

A methodology run that produces Stage A output without Stage B is
**incomplete**. The PR record should reflect a triplet per substrate.
A "spec restructure complete" milestone that has zero `crates/**`
changes is a Stage A milestone, not a methodology-run-complete
milestone.

## Deltas (track changes here)

### v1 — 2026-05-23 (initial)

- Heuristic: body-identifier counts only.
- Result: 14/50 rows had `owning_crate = ?`; 25/50 over-attributed to
  `orchestrator-types` (the central typed surface dominates body
  mentions). Substrate-auth specifically misattributed despite
  living in `orchestrator-runtime::auth_probe`.

### v2 — 2026-05-23 (refined, current)

- Added title-token lookup against cfdb name+basename index.
- Added parent-H2 crate lookup (parent H2 is a pub type → cfdb →
  crate).
- Added priority: title (high) > parent (high for generic titles,
  medium otherwise) > body (low) > `?` (none).
- Added `signal` + `confidence` fields per row.
- Added `UNGATED_BY_DESIGN`, `DOCTRINE_CANDIDATE`,
  `TRANSIENT_CANDIDATE` tags pre-applied.
- Result: `?` dropped from 14 → 2; high-confidence rows: 28; medium:
  19; low: 1; none: 2. Substrate-auth correctly attributed to
  `orchestrator-runtime` via `title:auth_probe`.

### v3 — 2026-05-23 (drain cleanliness criteria + team-stomp lessons)

Added the **Drain cleanliness criteria** section above — codifies the
five risk classes (move-without-delete, stale cross-refs, vestigial
code, vestigial fences, worklist orphans), per-phase guards,
cross-cutting acceptance template, drain finale checklist, and
dependency-order discipline for re-parenting. Each drain brief now
references this section as mandatory acceptance.

Team-stomp lessons from the 2026-05-23 council run (PR #861):

- **Parallel file-edit conflict.** Two lens members (ddd-lens authored
  688 lines, then clean-arch-lens overwrote with 607) both claimed
  authorship of the same ratified file. The first version was lost on
  disk — surviving only in the lens's summary message back to the
  captain. **Fix for next run:** the captain designates ONE
  author-of-record at council kickoff; other lenses contribute via DMs
  only. Or: each lens writes a `concept-extraction.<lens>.md` lens
  file, and the captain synthesizes after all lens files are in.
- **Premature captain synthesis.** Captain committed the synthesis at
  commit `329ece8` after the first round of lens summaries, but lens
  members were still iterating via SendMessage. Their further per-row
  refinements (rows 3, 16, 17, 18, 27) landed on disk AFTER the
  commit, requiring a third commit (`f8175db`) to integrate. **Fix
  for next run:** the captain waits for an explicit "team converged"
  signal — either each lens sends a "DONE" message, or the team
  exchanges no SendMessage messages for N minutes. Synthesizing on
  the first round of summaries is racy.
- **Heuristic false positives via name collision.** Rows 16/17/18 mis-
  attributed to `coder-precommit` because that crate has a local
  `Brief` serde stub with no relation to `orchestrator_types::Brief`.
  The token-index heuristic can't distinguish same-name-different-
  context types. **Fix for next run:** when the heuristic produces an
  `owning_crate_hint` that disagrees with the parent_H2's crate AND
  the parent H2 is a domain type, prefer the parent's crate (the H4
  is more likely about the parent than about the body identifiers).
  Or: have rust-systems-lens always cross-verify each row against
  cfdb early in deliberation, not as the last lens to land.

### v4 — 2026-05-23 (drain complete)

All 50 ratified rows resolved. `specs/_temp/` directory deleted (drain
finale per §"Drain cleanliness criteria"). Phases A.1.a (PR #867) +
A.1.b/A.2/A.3/B/C/D/E (PR #873-integration) covered the corpus.

Execution lesson — **fan-out beats sequential briefs for maintenance
ops** (memory `feedback_maintenance_ops_fanout_pattern`, added during
this drain). The original plan was 7 sequential briefs through
`agentry-self-host-v0`. After A.1.a shipped (PR #867), the rest
bundled into ONE integration worktree (`work/drain-rest-integration`)
+ three parallel captain-spawned sub-agents:

- SA-1 owned `docs/` (CREATE doctrine docs + UPDATE index)
- SA-2 owned `specs/concepts/brief_lifecycle.md` (the 9-row
  RedisReaperSink scar)
- SA-3 owned every other spec file (10 files of small re-parents +
  stubs)

Partition by FILE ownership (not by phase) → zero stomp risk. Source
content for SA-1 read via `git show origin/develop:<file>` to
decouple from SA-3's concurrent edits on the same source files.
~30 min parallel work + ~10 min captain validation pass vs estimated
multi-hour sequential brief loop.

This pattern (parallel sub-agents in integration worktree → single
captain validation → single PR) is the canonical maintenance-op shape
going forward. Sequential brief dispatch is reserved for work with
hard inter-phase ordering or genuinely independent business value per
brief.

Captain decisions during drain finale:

- Rows 36 (`Migration plan` for TargetRepo) and 49 (`Validator-dispatch
  kind legacy`) were `DELETE_TRANSIENT` candidates that SA-3 deferred
  to captain because the broad pre-delete `git grep` hit ban-rules,
  council records, and the doomed specs themselves. Narrow grep
  (`crates/` only, function/type usage patterns) returned zero. Fences
  in `.cfdb/queries/` continue to protect against re-introduction.
  Authorized: both deleted.
- SA-3 flagged the `Fence-rule roadmap` H4 in `spawner.md` (row 29,
  ratified `KEEP_AS_H4_PROSE`) as structurally displaced after row 6's
  move. Left in place — out of ratified scope, boy-scout-extension
  forbidden per CLAUDE.md "Don't add features beyond what the task
  requires."

The gate-widening conversation (originally Phase F downstream in
`graph-specs-rust`) is now unblocked. Specs are at the new grain:
adapter H2s describe adapter implementation only; abstract behavior
lives on port/concept H2s; cross-cutting policy lives in `docs/`.

### v5 — 2026-05-23 (gate widening — signature equivalence on pub traits)

Authored ` ```rust ` fences for all 10 pub trait H2s in `specs/concepts/`
(LessonStore, Spawner, Executor, EventSource, StateProjector,
BriefInventory, ReaperSink, ProbeRunner, AcVerifierProvider, Validator).
Each fence reproduces the pub trait declaration as it appears in code,
including the `#[async_trait]` or `#[async_trait::async_trait]` macro
attribute where the source uses it (the attribute is part of the
signature surface — it transforms `async fn` desugaring).

**Discovery during execution:** `specs/dialect.md` lines 19-20 said
" ```rust blocks reserved for signature-level equivalence (future).
Parsed but not diffed today." This was STALE. graph-specs-rust at
pinned rev `ecaedb9` already enforces signature equivalence in the
existing `check` verb — when a pub trait H2 contains a ` ```rust `
fence, the differ structurally compares fence-trait vs code-trait and
reports `signature drift` violations. The first authoring pass
produced 9 violations (each due to missing `#[async_trait]`); adding
the attribute to each fence brought the gate to `0 violations`.

**Consequence:** The "Phase F downstream in graph-specs-rust" scope
(issue yg/graph-specs-rust#93) was redundant for the differ — the
differ exists. Only the agentry-side fence authoring (this PR) was
needed. Issue #93 closed without code change; the discovery itself is
the resolution. `specs/dialect.md` updated to mark signature
equivalence as CURRENT (was FUTURE).

**Lesson for next gate widening:** check the pinned graph-specs-rust
rev's actual capabilities (the verb help text, the test fixtures, a
fence-then-validate probe) BEFORE scoping a new-verb issue from the
dialect.md doc. The doc lags the binary by silent commits in the
graph-specs-rust repo.

**Gate state after this PR:**
- Rule 1 (concept-equivalence): `0 violations` — unchanged
- Rule 2 (signature-equivalence on pub traits with fences):
  `0 violations` — newly active for 10 traits (9 async + 1 sync)
- The 10 fenced traits become the canonical signature contract;
  drift on rename, signature change, or method addition/removal is
  now blocked at CI.

Future deltas:

- Pub-fn / pub-const / pub-static equivalence — would expand the
  authoring lift 5-10x; deferred until a concrete need surfaces.
- Relationship-level equivalence (`- depends on: X` bullets) — also
  reserved-but-not-diffed per dialect.md:21-23, may already work in
  the pinned graph-specs-rust rev (re-verify before scoping).
- Method-level extraction (port trait method bodies) once a concrete
  worklist surfaces — H4 inventory was the type-grain pipeline;
  method-grain extraction is a parallel pipeline.
- HIR-level resolution of identifiers (cfdb v0.5 surfaces `:Item.kind
  = "method"` with `parent_trait`) once stable, removes ambiguity in
  body-identifier counts.

### v6 — 2026-05-23 (Stage B codified — improvement + in-place restructure)

Added the **Stage B** section above. Codifies what was implicit and
not enforced in v1-v5: the methodology does NOT stop at the Stage A
inventory specs. It continues into improvement (canonical spec
evolution) and in-place code restructure, then enforcement.

**Trigger for this delta:** user observation on 2026-05-23 — the
substrate-auth round (PR #876 / #878 / #879) and the brief_lifecycle
drain (PR #876 — 17 files, ALL under `docs/` and `specs/`, ZERO
under `crates/`) shipped Stage A only. The PR record showed spec
+ fence work over code that itself was never improved. That is
"drift documentation," not drift control. Stage B was implicit in
the original workflow diagram (`drain row-by-row: code refactor +
spec edit per disposition`) but never actually executed — drains
only authored / restructured specs.

**Key constraints codified by Stage B:**

- Specs LEAD code (specs are the cheap design medium; architecture
  resolves at the spec layer before any code rolls).
- In-place verbs only: MOVE, RENAME, DELETE, MERGE, EDIT, EXTRACT-
  with-source-vanishing.
- Forbidden patterns: parallel architecture, "build v2 then sunset
  v1," wrapper / facade / shim layers.
- Post-drain invariant: zero dead artifacts (orphan files,
  duplicated implementations, dead pubs, stale fences). Net LOC
  trends down or flat per substrate.
- Per-substrate triplet: spec PR (canonical) → code PR (in-place
  restructure) → fence PR (cypher / signature enforcement). Order
  matters; reverse order forbidden.
- Council B framing (distinct from Council A): asks "what's the
  canonical shape and what TARGETED moves get us there" not "which
  bounded context owns this concept."

**Lesson for prior rounds:** PR #876 / #878 / #879 are accepted
as-is (no retroactive Stage B re-litigation) but are flagged as
Stage-A-only. Future methodology runs MUST land Stage B before
declaring complete.

**Lesson for the in-flight PR #880** (coder-precommit Stage A
audit): parked until Stage B methodology is proven on the most-
specced crate from the prior round (orchestrator-runtime — Council B
target).
