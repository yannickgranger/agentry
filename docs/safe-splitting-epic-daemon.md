# EPIC — daemon decomposition by certified recovery from develop_corrupted

> **Status: DRAFT plan, freshened 2026-06-02.** Companion to
> `docs/safe-splitting-methodology.md`. Authored Captain-side 2026-05-30.
> The recovery analysis below (## Premise onward) is preserved as the
> historical record of the develop_corrupted diff-recovery; the current
> live state is in ## Status — 2026-06-02, which supersedes it.

## Status — 2026-06-02 (cascade landed; only the Regime-B split + enablers remain)

The relocation recovery this EPIC was written to drive **has landed on
develop** (tip `5856276`). Verified against the working tree this date:

- `daemon.rs` is a **108-LOC facade** (4 `pub use`, zero fn bodies) — Step 8
  done (#1222 closed).
- `handle_brief` + `setup_brief` + `BriefSetup` relocated to
  `brief_execution_driver.rs` (`handle_brief` at `:787`, **cog 35**) — Step 6c
  done (#1299 closed). `_verifying_key` **still present** (param-removal not
  yet done — see below).
- `BriefSequencer` cluster + `run` relocated to `brief_sequencer.rs`
  (`run` at `:615`, **cog 14**; `dispatch_brief` cog 14) — Step 7 done
  (#1305 closed).
- `RedisTraceReader` port threading done (#1223 closed); `handle_brief`
  constructs its reader inline — the old `_reader` param is gone.
- `orchestration.md` invariants for `## BriefExecutionDriver` /
  `## BriefSequencer` backfilled and merged (#1526 @ `5856276`).
  `graph-specs check` = 0 violations.

The relocations shipped via normal Regime-A review, **not** behind the §5
Phase-0 envelope gate (still unbuilt). That gate's remaining value is the
Regime-A `_verifying_key` removal and as standing infrastructure.

**`run` is cog 14 → the S(k+6) `run` decomposition is MOOT.** The only
remaining god-function is `handle_brief` (cog 35).

### Live remaining slices (supersedes ## Slices below)

| Slice | Issue | Regime | State | Note |
|---|---|---|---|---|
| Envelope predicate + `cfdb-snapshot.sh` | #1419 | gate | **open, unbuilt** | methodology §3 / §5 Phase 0 |
| Behavioural pin / replay harness at `handle_brief` | #1420 | pin | **open, unbuilt** | methodology §4; owns `outcome.md` contract; **gates #1218** |
| Remove dead `_verifying_key` (7→6 params) | #1493 | A | **open** | certifiable by #1419 envelope; updates `brief_sequencer.rs` + the test caller `tests/groups/captain/captain_accept_resumes_role_chain.rs` (issue body's `…_test.rs` path is stale) |
| `handle_brief` → `run_iteration`/`IterationStep`, cog 35→≤15 | #1218 | **B** | **closed — unfulfilled (still cog 35); reopen/re-file** | folds in #1221 sub-7b (`BriefExecutionDriver` marker→body promotion); gated by #1420 pin + council per §4 |
| `ForgePort` trait — remove `reqwest::Client` from `DaemonAdapters` + `setup_brief` | — | A | open (file) | port-purity debt (clean-arch, 2026-06-02 council); land before/alongside #1218 so the carve does not thread `reqwest::Client` deeper |
| Arm `FENCE_MATRIX` Complexity Warn→Blocker (diff-scoped) | — | — | open | S(k+7); after `handle_brief` clean |

Sequencing on current develop: **#1419 → #1493 → (a)/#1221-sub-7b promotion
→ #1420 pin → #1218 (c) split → fence**, with the `ForgePort` debt landing
before/alongside #1218. The (a) marker→body promotion is a Regime-A shim
(public `handle_brief` signature preserved, body delegates to
`BriefExecutionDriver::run`); #1218 is the Regime-B carve behind the pin.

### Ratification amendments (2026-06-02 council) — AC refinements per slice

Folded from `safe-splitting-methodology.md ## 9` (unanimous
RATIFY-WITH-AMENDMENTS, zero blockers):

- **#1419 envelope** — cfdb `Param` emission + `i.signature` text + `i.visibility`
  are **verified present** in installed cfdb 0.5.0 (2026-06-02; meth §9 A1
  updated), so the param-drop oracle is backed at syn level — NOT unproven.
  Residual scope: `--hir` for the CALLS-edge balance (verifier tier);
  `signature_hash` is null at syn-only but redundant given `i.signature`, so
  `--features quality-metrics` is optional. Add a `declared_signature_deltas[]`
  manifest field so #1493's intentional `_verifying_key` removal is
  distinguishable from an accidental drop (A6).
- **#1420 pin** — AC is *behaviourally-equivalent across two runs* (same
  terminal `VerdictKind` + `BriefState` + shipped/failed role-set by name),
  **not** byte-identical stream content (A2); and MUST include a case that
  drives the F6 `F6CaptainRejected` arm (`brief_execution_driver.rs:959`)
  and asserts `:state == BriefState::Failed` after return — that arm
  bypasses the terminal write today (A3).
- **#1218 split** — each phase method carries a one-line "changes when:
  `<event>`" verb (council verifies disjoint reasons; ≤15 cognitive alone is
  insufficient, A4); the carve updates the `## BriefExecutionDriver` H2
  invariant prose in the same PR and a post-carve check confirms each
  invariant still lives in `brief_execution_driver.rs` (A5).
- **(a) promotion** — `conn`/`executor`/`forge_client` stay method params on
  `BriefExecutionDriver::run`, never struct fields; only `workspace`/
  `team_shipped`/`team_failure_detail` may be fields (A8).

## Premise

The daemon decomposition is already designed (RFC-daemon-marker-promotion
v4, RATIFIED 2026-05-26, on develop) and roadmap-#0 (`2026-05-24` draft:
"#968 god-fn splits — structural ceiling, non-negotiable"). It already
**landed** on `develop_corrupted` (RFC #1227 cascade, 14/14) and was
**reverted by the reseed**, so at authoring time (2026-05-30) develop was
back to the `daemon.rs` god module. **As of 2026-06-02 the relocation has
since re-landed on develop** — see ## Status — 2026-06-02; the analysis in
this section described the pre-relocation state.

**We do not re-execute the cascade. We diff-recover it under the
cfdb-envelope** (`methodology §3`): certify the clean relocations, re-do
only the envelope-flagged sites, re-judge the one re-architecture under a
behavioral pin. Recovery is gated by the envelope — never a blind
cherry-pick (`#1396` rule), now safe because the envelope certifies.

## Recovery map (develop_corrupted → develop)

| develop_corrupted commit | PR | What | Class | Action |
|---|---|---|---|---|
| cascade Steps 0.5–6b (precursor relocations) | — | move precondition / rework_dispatch / outcome_processing clusters to owning modules | **A** | diff-recover, certify each |
| `bb242cd` Step 6c | #1299 | MOVE handle_brief cluster **+ DELETE `_verifying_key`** | **A + flag** | split: pure move (certify) **then** param-removal as its own reviewed change |
| `3582e8a` Step 7 | #1305 | MOVE BriefSequencer cluster → `brief_sequencer.rs` | **A** | diff-recover, certify |
| `8b9eea6` | #1222 | public-path migration to module-named imports | **A** | diff-recover, certify |
| `507e3ef` Step 8 (`3a432a1`/`9d33319` `[self_review_disagreed]`) | #1310 | collapse `daemon.rs` → thin facade (18 `pub use`) | **A, broken** | RE-DO (was disagreed); certify ≤300 LOC facade |
| `57efa09` | #1223 | thread `&mut impl TraceReader` through handle_brief | **A + flag** | signature change — certify as declared delta, separate from any move |
| `911e569` | #1342 | decompose handle_brief → `IterationStep`/`run_iteration`/`finalize_team_disposition` | **B** | recover *design*; re-judge under behavioral pin |

Spec-of-record: `orchestration.md` (## DaemonAdapters / BriefSequencer /
BriefExecutionDriver / DispatchOnLanding) — recovered from
develop_corrupted, lands **lockstep** with each relocation slice (graph-specs
equivalence).

## Slices

Each slice is a vertical, independently-verifiable unit. `[A]`=mechanical
(envelope-certified), `[B]`=re-architecture (pin-gated), `[gate]`/`[pin]`
=enablers. Serialized: one worktree off `origin/develop`, integration-compile
between; **no concurrent cascade branches** (the develop_corrupted ref-lock
failure mode).

- **S0 `[gate]` — Equivalence gate.** Build the envelope predicate (consumes
  `cfdb diff --format json` + `{target, new_helpers[]}`; asserts delta ⊆
  `methodology §3`) + `scripts/cfdb-snapshot.sh` (`--rev --hir --features
  quality-metrics`). **AC:** 4 fixtures pass (clean→PASS; param-drop→FAIL;
  dropped-call→FAIL; facade-no-body→FAIL); a sample fn shows non-null
  `signature_hash`+`cyclomatic` and `CALLS` edges >0. *Blocks all.*
- **S1 `[gate]` — Baseline + recovery manifest.** Snapshot develop HEAD and
  the develop_corrupted cascade endpoints; `cfdb diff` each step; emit a
  manifest classifying every cascade commit RECOVER-CLEAN / FLAGGED /
  REGIME-B with the precise out-of-envelope facts. **AC:** manifest covers
  every commit in the recovery map; develop's actual post-reseed relocation
  state (what partially survived) is enumerated. Depends: S0.
- **S2 `[pin]` — Behavioral pin (roadmap B6).** Per-brief outcome-metrics
  stream + deterministic replay at `handle_brief`/`run` **before** touching
  them ("stream contract outlives refactors"). **AC:** the stream replays
  handle_brief's observable outcome (verdict + side-effect set) identically
  across two runs of the same brief. Depends: none (parallel to S0/S1).
- **S3..S(k) `[A]` — Recover the relocation cascade, one cluster per slice.**
  Transplant each RECOVER-CLEAN step's diff onto develop, conflict-resolve,
  certify. Order follows the RFC (precondition → rework_dispatch →
  outcome_processing → BriefSequencer → BriefExecutionDriver bodies). **AC
  per slice:** envelope = pure relocation (`signature_hash` identical, `CALLS`
  edges move with the fn); `graph-specs check` 0 (orchestration.md slice
  lands lockstep); tests green. Depends: S0, S1.
- **S(k+1) `[A]` — handle_brief MOVE (Step 6c, de-confounded).** Recover
  `bb242cd`'s *move only*; the `_verifying_key` removal is a **separate**
  reviewed slice (S(k+2)) so the move certifies as pure. **AC:** envelope =
  pure relocation; `_verifying_key` still present post-move. Depends: S3..k.
- **S(k+2) `[A]` — `_verifying_key` removal.** Standalone: confirm the param
  is genuinely dead (`ra-query callers` / grep), remove it, declare the
  signature delta. **AC:** envelope shows exactly one changed `signature_hash`
  (the declared one); tests green; no caller breakage.
- **S(k+3) `[A]` — TraceReader threading (#1223).** Recover `57efa09` as a
  declared signature change, separate from any move. **AC:** envelope = one
  declared `signature_hash` delta; tests green.
- **S(k+4) `[A]` — Collapse daemon.rs → facade (Step 8, re-done).** Re-author
  the `pub use` facade (the develop_corrupted version was `[self_review_
  disagreed]`). **AC:** `daemon.rs` ≤300 LOC; envelope = relocation (no body
  left behind → no residual high-cyclomatic fn); graph-specs 0; tests green.
- **S(k+5) `[B]` — handle_brief internal decomposition (#968).** Recover the
  `911e569` `IterationStep` design; re-judge as Regime B. **AC:** S2 pin
  shows identical pre/post outcomes; `handle_brief` cog <15; `cfdb diff`
  reviewed as a delta; **NOT shipped on a "Maps to…" assertion**. Depends:
  S2, S(k+1).
- **S(k+6) `[A]` — run decomposition (#968 second god-fn).** Same pattern for
  `daemon::run` if it remains >15 post-relocation. **AC:** cog<15; pin/envelope
  as S(k+5). Depends: S2, cascade.
- **S(k+7) — Arm the fence.** Flip `FENCE_MATRIX` Complexity (+ClonesInLoop)
  Warn→Blocker, diff-scoped via `is_in_diff` (S3b/#1099). **AC:** seeded
  cog>15 on changed lines BLOCKED in the coder belt; clean PR passes.
  Depends: all god-fns clean.

## Dependency graph

```
S0 (gate) ─┬─> S1 (manifest) ─> S3..k (relocations) ─> S(k+1) move
           │                                         ├─> S(k+2) param-removal
           │                                         ├─> S(k+3) TraceReader
           │                                         └─> S(k+4) facade collapse
S2 (pin) ──┴──────────────────────────────> S(k+5) handle_brief split ─┐
                                             S(k+6) run split ──────────┴─> S(k+7) arm fence
```

## What this avoids vs re-execution

- **Discovery + verb-authoring**: recovered from develop_corrupted +
  RFC-1227 (no re-deliberation).
- **Design**: council-ratified, roadmap-#0 (unchanged).
- **Real work remaining**: the gate (S0), the pin (S2), conflict-resolution
  on transplant, the 3 flagged sites (param-removal, TraceReader, facade
  re-do), and the one Regime-B split under the pin.

## S1 validation — executed 2026-05-30 (cfdb syn-level, real develop_corrupted commits)

The envelope was run against the three canonical classes; all classified
correctly. Keyspaces under `/tmp/safe-split-cfdb` are the **S0 fixtures**.

| Class | Commit | cfdb diff (Item/Param level) | Verdict |
|---|---|---|---|
| Clean relocation | Step 7 `3582e8a` | 8 fns `daemon.rs`→`brief_sequencer.rs` (incl. `run`, `dispatch_brief`, `boot`), `removed`-only=∅, `added`-only=∅ | **PASS — recover** |
| Flagged relocation | Step 6c `bb242cd` | `handle_brief`+`setup_brief` moved; `handle_brief` `Param` 7→6, index-5 `&VerifyingKey` gone | **FLAG — de-confound** |
| Re-architecture | `911e569` | new `IterationStep` **enum** + `run_iteration`/`finalize_team_disposition` fns; no clean pairing | **OUT — pin+council** |

Refinements folded into the methodology §3: relocation = `removed`+`added`
paired by **`name`** (qname changes on move); **`Param`-list comparison** is
the param-drop oracle; both work syn-level. `--hir` is needed only for the
`CALLS`-edge balance check. cfdb extract is **sub-second** per rev, so
snapshotting many cascade SHAs is cheap.

This empirically confirms the recovery map: Step 7 is recoverable as-is,
Step 6c needs the move/param split, `911e569` is Regime B.

## Recovery scope (S1, validated 2026-05-30) — the reseed kept most of it

`cfdb diff dev_head ↔ develop_corrupted@507e3ef`, filtered to fns in develop's
`daemon.rs` that the cascade relocated, returns **only 10 fns**:

- → `brief_sequencer.rs` (Step 7, **clean**): `run`, `dispatch_brief`, `boot`,
  `acquire_project_permit`, `backfill_body_key`, `default_work_root`,
  `default_work_root_inner`, `initial_intake_cursor` (8).
- → `brief_execution_driver.rs` (Step 6c, **flagged** param-drop):
  `handle_brief`, `setup_brief` (2) + `BriefSetup` struct.

Everything else relocated by the cascade (`rework_dispatch` / `outcome_processing`
/ `precondition` / `intake_validation` clusters) **survived the reseed** — those
modules exist on develop with content. So recovery is **Steps 6c + 7 + 8 only**,
not the full 14-step cascade. The EPIC's relocation slices collapse to:

- **S-reloc-1 `[A]`** — recover Step 7 BriefSequencer cluster (8 fns, certified
  clean by the validated envelope). `run` lands in `brief_sequencer.rs`.
- **S-reloc-2 `[A]`** — recover Step 6c BriefExecutionDriver move (handle_brief
  + setup_brief + BriefSetup), **pure-move only**; `_verifying_key` removal is
  the separate S(k+2) slice.
- **S-facade `[A]`** — collapse `daemon.rs` → ≤300 LOC facade (Step 8; never
  completed on develop_corrupted either — author fresh, certify no body left).

## Open questions

- ~~Is `57efa09` (#1223 TraceReader threading) already on develop or
  reverted?~~ **Resolved 2026-06-02:** on develop (#1223 closed);
  `handle_brief` constructs its `RedisTraceReader` inline, the `_reader`
  param is gone.
- Was `bb242cd`'s `_verifying_key` removal correct? **Still open** — the
  param is *present* on develop (the relocation kept it); #1493 verifies
  deadness independently before removing it.
- Does `911e569`'s `IterationStep` mapping survive a behavioural pin, or did
  it ever diverge? **Still open and now the crux** — answerable only once
  the #1420 pin exists; the develop_corrupted `IterationStep` design is the
  input to #1218, re-judged under the pin, never shipped on a "maps to the
  original" assertion (methodology §4).
