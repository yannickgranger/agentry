# Rust-systems lens — round 1 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md
# Authored: 2026-05-26

## Independent discovery findings

### Complexity scan (ra-query, develop tip 60bc183)

Current cognitive complexity readings — distinct from the cyclomatic
figures the discovery doc quotes (which were from cleavage authoring
time, develop tip 3bf353e):

| Function | Cognitive | Cyclomatic (discovery) | Max nesting | Disposition |
|---|---|---|---|---|
| `handle_brief` (L2159) | **35** | 26 | 4 | Very high — strongly refactor |
| `dispatch_brief` (L593) | 14 | — | 2 | Elevated |
| `process_outcomes` (L1750) | 14 | — | 4 | Elevated |
| `run` (L783) | 13 | 28 | 4 | Elevated |
| `dispatch_reworks` (L1947) | 12 | — | 4 | Elevated |
| `boot` (L211) | 11 | — | 2 | Elevated |

Key finding: `handle_brief` has grown from cyclomatic 26 (discovery doc)
to cognitive 35 since the cleavage landed. The cognitive metric penalises
nesting-depth more aggressively than cyclomatic, which explains the
divergence. This is the single highest-complexity item in the workspace.
Body relocation does NOT reduce complexity unless accompanied by structural
decomposition — the RFC explicitly does not decompose, only relocates. The
coder will move a cognitive-35 monolith verbatim into
`brief_execution_driver.rs`. That is the primary Rust-systems risk: the
module boundary changes, the control-flow density does not.

### Unwrap scan

One critical unwrap: `overrides_from_messages` at L1053, `.expect(...)` inside
a loop (`in_loop: true`). This moves to `brief_execution_driver.rs` in step 6
without remediation. The RFC's anti-dead-artifact invariants do not cover
pre-existing panics. The move does not introduce this risk, but it does
permanently embed it in a new module without surfacing it.

### Clone scan

79 total clone calls; 31 in loops. Hot spots:

- `run` (L783): 6 clones-in-loop, 5 arc-clone-in-loop (L893-898) — the
  concurrency scan confirms these as medium-severity issues.
- `group_messages_by_role` (L982): 5 clones-in-loop.
- `partition_by_precondition` (L1219): 4 clones-in-loop.
- `process_outcomes` (L1750): 4 clones-in-loop.
- `dispatch_reworks` (L1947): 3 clones-in-loop.

The `run` function's 5 Arc clones in its outer loop (L893-898) are the
most significant concurrency concern: `Arc::clone` in a tight XREAD loop
allocates reference-count bumps on every iteration. The concurrency scan
flags these as "pass `&Arc<T>` instead of cloning." These relocate to
`brief_sequencer.rs` in step 7 without remediation.

### Feature-flag audit

`Cargo.toml` has zero `[features]` sections. No `cfg(feature = "...")` gating
exists in daemon.rs. The only feature reference is `reqwest = { workspace = true,
features = ["blocking"] }`, which is a dep feature, not a crate feature. The
split adds no new cfg gating; no existing gating changes. Clean.

### Object-safety check

Neither `BriefSequencer` nor `BriefExecutionDriver` is used as `dyn Trait`
anywhere in the workspace today. Grep for `dyn.*BriefSequencer`,
`dyn.*BriefExecutionDriver`, `Arc.*BriefSequencer`, `Arc.*BriefExecutionDriver`
returns zero hits. Both are zero-method marker structs today; after promotion
they become `impl` blocks with inherent methods. Neither is a trait. There are
no object-safety constraints to check — the RFC proposes NO new traits, only
methods on concrete types. The `async_trait` proliferation concern does not
apply: `daemon.rs` contains zero `#[async_trait]` annotations today; methods
on inherent impls never need `#[async_trait]`.

### Trait declarations (orthogonal surface)

11 traits in `crates/orchestrator-runtime/src/*.rs` per the discovery doc.
None of these traits are declared in `daemon.rs`; they are consumed via imports.
The RFC proposes no new traits. Zero orphan rule exposure from this split.

### Public surface consumed by tests (actual count, not RFC estimate)

Seven test files import from `orchestrator_runtime::daemon::` today:

| Test file | Imported symbol | Current path |
|---|---|---|
| `tests/daemon_test.rs` | `compose_meta_verdict` | via `pub use dispatch_on_landing` |
| `tests/default_work_root_test.rs` | `default_work_root_inner` | daemon.rs:84 |
| `tests/fsm_barrier.rs` | `fsm_settled` | daemon.rs:1505 |
| `tests/messages_by_role.rs` | `group_messages_by_role`, `overrides_from_messages` | daemon.rs:982,1038 |
| `tests/initial_intake_cursor_test.rs` | `initial_intake_cursor` | daemon.rs:117 |
| `tests/daemon_intake_body_backfill.rs` | `backfill_body_key` | daemon.rs:2698 |
| `tests/intake_reject_state_test.rs` | `emit_brief_rejected` | daemon.rs:2712 |
| `tests/captain_accept_resumes_role_chain_test.rs` | `handle_brief` | daemon.rs:2159 |
| `tests/lifecycle.rs` | `write_team_terminal_state` | daemon.rs:2564 |
| `tests/format_failure_detail_test.rs` | `format_failure_detail` | daemon.rs:1679 |
| `tests/precondition_partition_test.rs` | `build_precondition_skip_finding`, `precondition_runnable` | daemon.rs:1380,1299 |

Two binary consumers import from `daemon::`:

- `bin/orchestratord.rs`: `daemon::DaemonAdapters`, `daemon::run`
- `bin/captain.rs`: `daemon::default_work_root`

The RFC's step 8 thin-facade strategy maintains `pub use` re-exports at
`daemon.rs` so all of these paths remain syntactically valid. This is
the correct approach. However: every function listed above must become
`pub` at its new location for the `pub use` re-export to compile. The RFC
step 6 body is silent on per-method visibility — this is a gap (see
Rust-systems concerns below).

### Current module count

`lib.rs` declares 41 `pub mod` items today. The RFC adds 5 new modules
(`brief_sequencer`, `brief_execution_driver`, `outcome_processing`,
`chain_trigger`, `repo_resolution`). Post-promotion module count: 46.
This is well within manageable range and does not approach a threshold
where linker overhead becomes measurable.

---

## Position on Captain RFC v1

**Overall: RATIFY WITH AMENDMENTS.**

The RFC correctly identifies the debt, correctly inherits the cleavage's
anti-dead-artifact invariants, and correctly sizes the 8-step landing
sequence at scaffold-then-fill granularity. The structural logic — extract
small clusters first (steps 1-5), then promote the body-bearing types
(steps 6-7), then collapse the facade (step 8) — is sound from a
compilation and code-review standpoint.

The primary amendments concern:
1. Undeclared per-method visibility on the promoted types (steps 6 and 7).
2. The re-export surface is larger than the RFC acknowledges (11 test
   consumers vs the RFC's implicit "boot, run, handle_brief" framing).
3. The cognitive-35 `handle_brief` monolith should not move without at
   least acknowledgment that step 6 does not improve measurable metrics.
4. Three pre-existing Rust-quality issues (one critical unwrap, five
   Arc-clones-in-loop) embed permanently into new modules without RFC
   acknowledgment.

---

## Rust-systems-specific concerns

### RS-1 — Per-method visibility unspecified (BLOCKER for steps 6 and 7)

RFC step 6 states: "MOVE `daemon.rs:63` `BriefExecutionDriver` marker struct
→ `brief_execution_driver.rs`. Promote from zero-method `#[allow(dead_code)]
pub struct` to body-bearing type". The verb block lists ~20 items to MOVE but
nowhere specifies which methods are `pub` vs `pub(crate)` vs private.

Current call surface from test files:
- `tests/captain_accept_resumes_role_chain_test.rs` imports `handle_brief` via
  `orchestrator_runtime::daemon::handle_brief` (cross-crate) — requires `pub`.
- `tests/lifecycle.rs` imports `write_team_terminal_state` (cross-crate) —
  requires `pub`.
- `tests/format_failure_detail_test.rs` imports `format_failure_detail` —
  requires `pub`.
- `tests/messages_by_role.rs` imports `group_messages_by_role`,
  `overrides_from_messages` — requires `pub`.
- `tests/fsm_barrier.rs` imports `fsm_settled` — requires `pub`.
- `tests/precondition_partition_test.rs` imports `build_precondition_skip_finding`,
  `precondition_runnable` — requires `pub`.

All these symbols live at the NEW module's path (`brief_execution_driver::*`
or `brief_sequencer::*`). For the `pub use` re-export in the daemon facade to
compile, every one of these must be declared `pub` in the new module. The RFC
does not enumerate this. The coder will make an ad-hoc call on each method's
visibility, breaking either the tests (too restrictive) or the module boundary
(too permissive).

**Recommended amendment:** The RFC must enumerate the pub surface of each
promoted type explicitly. Minimum: list which moved functions require `pub`
(cross-crate consumers) vs `pub(crate)` (in-crate callers only) vs private
(called only within the same module). This prevents the coder from defaulting
everything to `pub` and breaking the invariant that `pub` items require spec
H2 anchors per `graph-specs check`.

Note: `pub fn` items are NOT required to have spec H2 anchors per the
discovery doc comment at `daemon.rs:115` ("graph-specs gates only
`pub struct/enum/trait/type`, so a `pub fn` needs no spec entry"). This
reduces the scope of the problem but does not eliminate it: pub structs
`PreconditionSkip` (L1277) and `BriefSetup` (L2071) must carry `pub use`
re-exports or the crate-test surface breaks. The RFC is silent on both.

### RS-2 — `pub use` facade proliferation (AMEND steps 6, 7, 8)

The cleavage RFC warned against orphan `pub use` re-exports (anti-dead-artifact
invariant #3). Step 8 explicitly relies on `pub use` to maintain import path
stability. This creates a tension: the invariant says "no orphan pub use
re-exports", but the thin-facade strategy requires them.

The cleavage precedent is `daemon.rs:27`: `pub use
crate::dispatch_on_landing::compose_meta_verdict;` — this is explicitly
documented as a compatibility re-export for `tests/daemon_test.rs`. The
marker-promotion RFC will require the same pattern for at minimum 10+ symbols
(enumerated above). Step 8 needs to explicitly list every `pub use` that the
facade retains, or the coder has no authoritative list to validate against.

**Recommended amendment:** Step 8 verb block must enumerate the complete
`pub use` surface the thin facade exposes. This is the anti-dead-artifact
enforcement point for re-exports specifically.

### RS-3 — `handle_brief` cognitive complexity does not decrease (ACKNOWLEDGE)

The RFC's goals state "Relocate every body-bearing fn out of `daemon.rs` so
the residual `daemon.rs` is a thin module-level facade". This is a structural
reorganization goal, not a complexity reduction goal — the RFC explicitly
acknowledges this in its non-goals. However, the ra-query scan shows
`handle_brief` at cognitive 35 — significantly higher than the cyclomatic 26
figure the discovery doc carried forward from pre-cleavage readings. The
cognitive metric grew because nesting-depth increases the score nonlinearly.

The body moves as-is into `brief_execution_driver.rs`. The module boundary
improves discoverability but `brief_execution_driver::BriefExecutionDriver::
handle_brief` will still be the workspace's highest-complexity function.
Future reviewers unfamiliar with this history will open `handle_brief` and
see cognitive 35 in what is marketed as the execution-driver's "clean" type.

**Position: RATIFY the relocation as-is, with one addition**: the RFC's
"Issues to file at RFC merge" section should include a third issue alongside
the park-and-poll refactor:
`refactor(brief-execution-driver): decompose handle_brief cognitive-35 monolith`
citing this ra-query finding. The move is not the time to decompose; but the
follow-up must be filed, not silent.

### RS-4 — Pre-existing critical unwrap embeds in new module without acknowledgment (AMEND)

`overrides_from_messages` at L1053 has a critical `.expect(...)` inside a loop.
This moves to `brief_execution_driver.rs` in step 6. The RFC's anti-dead-artifact
invariants (inherited from cleavage RFC L60-113) do not include a "no
pre-existing panics" rule. But the move is an opportunity to surface the risk:
a panic in `overrides_from_messages` at L1053 terminates the tokio task for
that brief and surfaces as a non-graceful abort.

**Recommended amendment:** Add to step 6's acceptance criteria: `cargo clippy
... | grep -c 'expect\|unwrap'` on the new `brief_execution_driver.rs` matches
zero — or explicitly acknowledge each retained `expect` with a comment citing
an issue number per `CLAUDE.md §6 rule 5` ("No bare TODO — every TODO must
reference a tracking issue").

### RS-5 — Arc clones in loop (run, L893-898) embed in `brief_sequencer.rs` (NOTE)

The concurrency scan finds 5 medium-severity `arc_clone_in_loop` issues in
`daemon::run` at L893-898. These move to `brief_sequencer::BriefSequencer::run`.
Medium severity (not blocking), but they are architectural concerns: `Arc::clone`
inside the XREAD outer loop increments the reference count on every brief
processed. For a high-throughput daemon this is measurable overhead.

**Position: RATIFY the move as-is.** The RFC correctly classifies
`ConnectionManager` Arc pattern as load-bearing (cleavage CP-8). The five
`Arc::clone` calls are likely adapter-fan-out inside the per-brief dispatch
path, not gratuitous. Add to the "Issues to file at RFC merge" section:
`perf(brief-sequencer): evaluate Arc clone fan-out in outer XREAD loop`
citing the concurrency scan's findings at L893-898.

### RS-6 — Orphan rule: zero exposure (RATIFY)

No new inter-crate trait implementations are proposed. All trait impls remain
in-crate. The RFC adds modules within `orchestrator-runtime` (single-crate).
The orphan rule has no effect on module-level splits within a single crate.
This concern is fully resolved.

### RS-7 — Step 6/7 scaffold-then-fill split may be insufficient (AMEND)

The `feedback_brief_unexpected_exit_too_big.md` memory entry states: "3-file
50-LOC threshold; >6 files = split." Step 6 lists ~23 MOVE items across a
1500-LOC block. Even split into 6a/6b, the fill sub-step (6b) involves moving
~20 function bodies, replacing free-function calls with method calls on the
new type, and threading `&self` or `&mut self` parameters through the migrated
helpers — all in one coder session.

The functional clusters within `BriefExecutionDriver`'s scope are:
- Precondition cluster (L1197-1380): 7 items
- FSM settled cluster (L1416-1505): 4 items
- Run preparation cluster (L1544-1679): 3 items + `format_failure_detail`
- Outcome processing cluster (already moved to `outcome_processing.rs` in step 4)
- Team terminal cluster (L2564-2698): 3 items (already moved in RFC positions)
- `handle_brief` body itself + `setup_brief` + `RoleRun` + `BriefSetup`

Steps 4 (outcome_processing) and 5 (chain_trigger) already extract some
dependencies. But 6b still moves approximately 14 bodies plus the type
promotion. This is likely above the safe budget boundary.

**Recommended amendment:** Split step 6 into 6a/6b/6c:
- 6a: scaffold (empty struct + signature stubs)
- 6b: move precondition cluster + FSM settled cluster + run preparation
  cluster (the "helper ring" that `handle_brief` calls)
- 6c: promote `handle_brief` body + `setup_brief` + `RoleRun` + `BriefSetup`
  into the final impl block (depends on 6b's helpers being present)

This is consistent with the "brief too big" memory entry's structural
recommendation and directly analogous to the cleavage RFC's sub-step pattern.

### RS-8 — Compilation cost estimate (RATIFY WITH NOTE)

Current module count: 41. Post-promotion: 46. The added modules
(`brief_sequencer`, `brief_execution_driver`, `outcome_processing`,
`chain_trigger`, `repo_resolution`) total an estimated 2500-3000 LOC
redistributed from `daemon.rs`'s 3092 LOC. The crate itself does not split;
all modules compile in the same codegen unit. Incremental compile impact is
POSITIVE: smaller modules with focused imports rebuild faster when their deps
change. `daemon.rs` currently needs to recompile whenever any of its 20+
`ConnectionManager` call-site dependencies change; distributing that surface
reduces the recompile fan-out.

Linker impact is zero: no new crate boundaries = no additional linking step.

### RS-9 — Step ordering: handle_brief (6) before run (7) (RATIFY)

Captain position: "handle_brief first (bigger; clearing it first makes
daemon.rs LOC drop more steeply)." From a Rust-systems standpoint this is
correct. `handle_brief` imports `group_messages_by_role`, `compute_ready`,
`partition_by_precondition`, etc., which are all moving to
`brief_execution_driver.rs` in step 6. `run` imports `dispatch_brief`, `boot`,
`acquire_project_permit`, which stay together in step 7. The dependency graph
favors clearing `handle_brief`'s cluster first; its extracted helpers from
steps 1-5 become imports in the new module. RATIFY.

### RS-10 — `daemon.rs` thin facade survives (RATIFY with caveat)

Captain position: `daemon.rs` survives because `bin/orchestratord.rs` and
`tests/daemon_test.rs` import via `orchestrator_runtime::daemon::*`. This is
correct — deleting `daemon.rs` would require touching all 7 test files and
both binaries simultaneously, inflating blast radius beyond one PR.

**Caveat:** `cargo machete` may flag the thin-facade `daemon.rs` as unused
(it only re-exports). Add to step 8's acceptance: verify `cargo machete`
treats `pub use` re-exports as satisfying the usage requirement. If machete
flags them, the `daemon.rs` module must be annotated with `#[allow(unused_imports)]`
or the facade strategy collapses.

---

## Open questions for round 2

1. **Visibility enumeration (RS-1):** Does the council want the RFC to
   enumerate per-method visibility for each moved function, or leave it to the
   coder's judgment with test-compilation as the enforcement signal?

2. **Step 6 three-way split (RS-7):** Does the council ratify 6a/6b/6c
   granularity, or does the 6a/6b split per the RFC suffice with an expanded
   6b budget?

3. **`PreconditionSkip` visibility:** Currently `pub struct PreconditionSkip`
   at L1277. The test file `tests/precondition_partition_test.rs` imports
   `build_precondition_skip_finding` and `precondition_runnable` — not
   `PreconditionSkip` directly. Can `PreconditionSkip` narrow from `pub` to
   `pub(crate)` in the move? This would satisfy the "pub items need spec H2
   anchors" question for structs (no spec H2 exists for `PreconditionSkip`
   today). The discovery doc confirms it has no spec H2.

4. **`_verifying_key` parameter removal scope (RFC Cand 2):** The RFC positions
   say "remove in the same slice." From a test-surface standpoint,
   `captain_accept_resumes_role_chain_test.rs` calls `handle_brief` with the
   full current signature. Removing `_verifying_key` changes the test call site.
   Is the test update in scope for step 6c, or does it require a separate
   pre-step?

---

## Recommended changes to RFC v1

### RC-1 — BLOCKER: Add per-method visibility enumeration to steps 6 and 7

**Steps 6 and 7 must each carry a visibility table.** Minimum required columns:
`symbol | new-module path | required visibility | reason`. The reason must
cite either "cross-crate consumer (list test file)" or "in-crate only" or
"module-private". Without this, the coder produces an ad-hoc visibility
assignment that may (a) break the `pub use` re-export chain, (b) expose
internal helpers as `pub` without spec H2 anchors, or (c) fail the
`cargo clippy -D dead_code` gate on narrower-than-necessary visibility.

### RC-2 — BLOCKER: Step 8 must enumerate the complete `pub use` facade

Step 8's verb block must list every `pub use` statement the facade retains.
This is the only enforcement-time anchor for anti-dead-artifact invariant #3
("no orphan `pub use` re-exports"). At minimum, based on observed test and
binary consumers:
- `pub use brief_sequencer::{run, boot, DaemonAdapters, DaemonContext, default_work_root, default_work_root_inner, initial_intake_cursor}`
- `pub use brief_execution_driver::{handle_brief, write_team_terminal_state, group_messages_by_role, overrides_from_messages, format_failure_detail, fsm_settled, build_precondition_skip_finding, precondition_runnable}`
- `pub use intake_validation::{emit_brief_rejected, backfill_body_key}`
- `pub use dispatch_on_landing::compose_meta_verdict` (already present at L27)

Any symbol not in this list but still imported by a test will produce a
compile error at step 8 merge. The RFC must commit to this list so it can
be diff-reviewed.

### RC-3 — AMEND: Split step 6 into 6a/6b/6c

See RS-7 above. The 6b budget is too large as written. Recommend:
- 6a: scaffold (struct skeleton + method signatures, no bodies)
- 6b: migrate helper ring (precondition cluster + FSM settled + run prep)
- 6c: migrate `handle_brief` + `setup_brief` + `BriefSetup` + `RoleRun`; remove
  `_verifying_key` param; delete `#[allow(dead_code)]`

### RC-4 — AMEND: Add "Issues to file at RFC merge" entries for embedded quality debt

Add two entries to the "Issues to file at RFC merge" section:
1. `refactor(brief-execution-driver): decompose handle_brief cognitive-35 monolith`
   — citing the ra-query cognitive score of 35 measured at develop tip 60bc183.
2. `fix(brief-execution-driver): remove expect() in overrides_from_messages loop`
   — citing `daemon.rs:1053`, critical severity per ra-query unwrap scan.

### RC-5 — NOTE: RATIFY all other Captain positions

The following Captain positions are RATIFIED without amendment from the
Rust-systems lens:
- Cand 1: single `brief_sequencer.rs` module (no further sub-split) — RATIFY
- Cand 2: `DaemonContext` keeps its name — RATIFY
- Cand 3: `mint_permit` → `permits.rs` — RATIFY (verb-noun co-location)
- Cand 4: `setup_brief` → method on `BriefExecutionDriver` — RATIFY
- Cand 5: precondition cluster absorbs into `## BriefExecutionDriver` — RATIFY
- Cand 6: `fsm_settled` → EXTEND `## BriefExecutionDriver` — RATIFY
- Cand 7: outcome processing → `outcome_processing.rs` / EXTEND `outcome.md` — RATIFY
- Cand 8: team-terminal cluster → `## BriefExecutionDriver` extension — RATIFY
- Cand 9: `emit_brief_rejected` + `emit_intake_reject` + `backfill_body_key` → `intake_validation.rs` — RATIFY
- Cand 10: chain-trigger → `chain_trigger.rs` / EXTEND `## ChainTriggerEmission` — RATIFY
- Cand 11: repo/forge → `repo_resolution.rs` / EXTEND `target_repo.md` — RATIFY
- Cand 12: `DaemonContext` + `DispatchContext` → `brief_sequencer.rs` — RATIFY
- Feature-flag surface: none added, none removed — RATIFY
- Orphan rule: zero exposure — RATIFY
- Crate granularity: 46 modules, no crate split — RATIFY
- Step ordering 6-before-7 — RATIFY
- `daemon.rs` thin facade survives — RATIFY with cargo machete caveat (RC-5 note)

### Summary verdict table

| Concern | Verdict | RFC change required |
|---|---|---|
| RS-1 Per-method visibility | BLOCKER | RC-1: add visibility table to steps 6 and 7 |
| RS-2 pub use facade inventory | BLOCKER | RC-2: enumerate all pub use in step 8 |
| RS-3 handle_brief cognitive 35 | ACKNOWLEDGE | RC-4: file issue at merge |
| RS-4 critical unwrap in loop | AMEND | RC-4: file issue at merge |
| RS-5 Arc clones in loop | NOTE | RC-4: file issue at merge |
| RS-6 Orphan rule | RATIFY | none |
| RS-7 Step 6 budget overflow | AMEND | RC-3: 6a/6b/6c split |
| RS-8 Compilation cost | RATIFY | none |
| RS-9 Step ordering | RATIFY | none |
| RS-10 daemon.rs facade survives | RATIFY | cargo machete note |
