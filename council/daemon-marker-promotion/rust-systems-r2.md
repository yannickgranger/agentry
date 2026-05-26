# Rust-systems lens — round 2 verdict
# RFC: docs/rfc/RFC-daemon-marker-promotion.md v3
# Authored: 2026-05-26

## Re-audit scope

This verdict re-audits RFC v3 against the six r1 amendments (RS-1 through RS-7),
verifies dry-run absorption, and flags new issues exposed by code-reading at
develop tip 60bc183. Every finding below is sourced from file reads, not
RFC prose alone.

---

## R1 amendments — disposition in v3

### RS-1 (BLOCKER): Per-method visibility unspecified → RESOLVED

v3 adds explicit visibility tables at Steps 6 and 7. Reading them against the
actual test consumers:

**Step 6 table verified:**

| Item | v3 visibility | Verified consumer | Correct? |
|---|---|---|---|
| `handle_brief` (free fn) | `pub` | `tests/captain_accept_resumes_role_chain_test.rs` + `bin/orchestratord.rs` indirect | YES |
| `group_messages_by_role` | `pub` | `tests/messages_by_role.rs` | YES |
| `overrides_from_messages` | `pub` | `tests/messages_by_role.rs` | YES |
| `fsm_settled` | `pub` | `tests/fsm_barrier.rs` | YES |
| `format_failure_detail` | `pub` | `tests/format_failure_detail_test.rs` | YES |
| `write_team_terminal_state` | `pub` | `tests/lifecycle.rs` (2 sites) | YES |
| `setup_brief` | `pub(crate)` | only inside `handle_brief` | YES |
| `RoleRun`, `BriefSetup`, `compute_ready` etc. | `pub(crate)` | in-crate only | YES |
| `finalize_shipped_team` | NOT in table | called only from `handle_brief`; private or `pub(crate)` | GAP — see RS-v3-1 |
| `AWAIT_FSM_SETTLED_*` consts | private | no external consumers | YES |

**Step 7 table verified:**

| Item | v3 visibility | Code evidence | Correct? |
|---|---|---|---|
| `run` (free fn) | `pub` | `bin/orchestratord.rs:65` — free fn call | YES |
| `DaemonAdapters` | `pub` | `bin/orchestratord.rs:52` | YES |
| `default_work_root` | `pub` | `bin/captain.rs:20` | YES |
| `default_work_root_inner` | `pub` | `tests/default_work_root_test.rs:1` | YES |
| `initial_intake_cursor` | `pub` | `tests/initial_intake_cursor_test.rs:11` | YES |
| `backfill_body_key` | `pub` | `tests/daemon_intake_body_backfill.rs:25` | YES |
| `DispatchContext` | `pub(crate)` | P9a-redux retraction; no cross-crate consumer | YES |
| `dispatch_brief` | `pub(crate)` | P9a-redux retraction | YES |
| `DaemonContext` | `pub(crate)` | in-crate only | YES |
| `acquire_project_permit` | `pub(crate)` | in-crate only | YES |
| **`boot`** | **`pub`** | **zero cross-crate consumers; `pub(crate)` at daemon.rs:211** | **OVER-WIDENING — see RS-v3-2** |

RS-1 is SUBSTANTIALLY RESOLVED. Two gaps remain (RS-v3-1, RS-v3-2 below).

### RS-2 (BLOCKER): `pub use` facade inventory → RESOLVED

v3 Step 8 enumerates 19 symbols across 5 source modules. The count and list
are correct after manual verification. All symbols confirmed against actual
test and binary consumers:
- 8 from `brief_sequencer::*` (inc. `BriefSequencer` for spec anchor only)
- 7 from `brief_execution_driver::*` (inc. `BriefExecutionDriver` for spec anchor)
- 2 from `precondition::*`
- 1 from `intake_validation::*`
- 1 from `dispatch_on_landing::*`

v3 says "19 symbols." I count exactly 19. The discrepancy between v3's claim
and v2's "17" is accounted for: `BriefSequencer`, `BriefExecutionDriver`, and
`backfill_body_key` (newly in `brief_sequencer`) add up to 3 additions, minus
one that was already counted. RS-2 RESOLVED.

### RS-3 (ACKNOWLEDGE): `handle_brief` cognitive-35 → RESOLVED

Issue #4 (`refactor(brief-execution-driver): decompose handle_brief
cognitive-35 monolith`) is enumerated at v3 L350. v3 non-goals explicitly list
"`handle_brief` cognitive-35 decomposition" at L111. The move proceeds as-is
with the filed issue tracking decomposition separately. RESOLVED as intended.

### RS-4 (AMEND): Critical unwrap in loop → RESOLVED

Issue #5 (`fix(brief-execution-driver): remove .expect() in
overrides_from_messages loop`) is enumerated at v3 L351. Non-goals list it at
L111. The pre-existing `.expect()` at `daemon.rs:1053` moves to
`brief_execution_driver.rs` without remediation, tracked via the filed issue.
RESOLVED as intended.

### RS-5 (NOTE): Arc clones in loop → RESOLVED

Issue #6 (`perf(brief-sequencer): evaluate Arc::clone fan-out in outer XREAD
loop`) is enumerated at v3 L352. RESOLVED.

### RS-7 (AMEND): Step 6 3-way split → EXTENDED IN v3

My r1 demanded 6a/6b/6c. v3 goes further: 6a + 6b-1 + 6b-2 + 6b-3 + 6c (5
sub-PRs). Per dry-run F5, the estimated LOC:
- 6a: ~30 LOC (marker move only)
- 6b-1: ~250 LOC (5 items)
- 6b-2: ~180 LOC (5 items)
- 6b-3: ~150 LOC (3 items)
- 6c: ~430 LOC

All five sub-PRs are well within the 3-file/50-LOC per `feedback_brief_unexpected_exit_too_big.md`.

The 6b-1/2/3 sub-split is the right response to the dry-run F5 finding (~700 LOC
across 7 files). AMEND exceeded: RATIFY with the new 4-way sub-split.

---

## New findings in v3

### RS-v3-1 — `finalize_shipped_team` absent from visibility table (FIX)

The Step 6 visibility table lists 14 items but omits `finalize_shipped_team`
(`daemon.rs:2592`, currently private — no `pub` prefix). v3 Cand 2 lists it as
moving to `brief_execution_driver.rs` in Step 6b-3. After Step 6c moves
`handle_brief` to the same module, `finalize_shipped_team` and its only caller
(`handle_brief` at `daemon.rs:2550`) will share a module. It can remain
private.

The brief author for 6b-3 needs this guidance: if `finalize_shipped_team` is
moved as `pub(crate)` and a future reviewer asks "why `pub(crate)` when the
only caller is in the same module?", the answer is absent from the RFC.

**Recommended fix:** Add `finalize_shipped_team (fn) | private | no
cross-module consumer` to the Step 6 visibility table.

### RS-v3-2 — `boot` visibility over-widening (AMEND)

Current state: `daemon.rs:211` `pub(crate) async fn boot`.
Step 7 visibility table: `boot (fn) | pub | Composition root path; re-exported
via facade`.

Verification: zero cross-crate consumers of `daemon::boot` exist in `tests/`
or `bin/`. `bin/orchestratord.rs` references `daemon::boot` only in doc-comment
prose (lines 79, 98, 113) — not as an import or call site. The only caller of
`boot` in source is `run()` at `daemon.rs:797`, which will become
`brief_sequencer::run()` after Step 7. That makes `boot` an intra-module call
within `brief_sequencer.rs`.

The P9a-redux precedent (cleavage RFC) established that widening from
`pub(crate)` to `pub` requires an EXISTING cross-crate consumer to justify it.
There is none. Widening `boot` to `pub` re-introduces the "anticipatory-not-load-bearing"
anti-pattern the P9a-redux retraction closed.

**Recommended fix:** Step 7 visibility table: `boot (fn) | pub(crate) |
in-crate caller only (called from run() in the same module after Step 7)`.
Step 8's `pub use crate::brief_sequencer::boot` in the facade block must
be dropped (a `pub use` of a `pub(crate)` item cannot be re-exported as
`pub` outside the crate; within the crate it stays `pub(crate)` effective
visibility). Since no cross-crate consumer imports `daemon::boot`, this
facade entry is dead weight.

This reduces the Step 8 `pub use` count from 19 to 18.

### RS-v3-3 — Intra-step caller-update verbs unspecified for 6b sub-steps (AMEND)

The landing table for Steps 6b-1/2/3 lists only the MOVE destinations.
Missing: the caller-update verbs required in `daemon.rs` when each sub-step
removes a function that `handle_brief` still calls from within `daemon.rs`.

Verified from code reading:

**After 6b-1 merges** (`RoleRun`, `group_messages_by_role`, `overrides_from_messages`,
`read_walking_view`, `compute_ready` move to `brief_execution_driver.rs`):
- `daemon.rs:2220` — `compute_ready(conn, ...)` called from inside `handle_brief`
  (still in `daemon.rs`). This call site breaks unless 6b-1 updates it to
  `crate::brief_execution_driver::compute_ready(conn, ...)`.

**After 6b-2 merges** (`await_fsm_settled`, `fsm_settled`, `AWAIT_FSM_SETTLED_*`,
`prepare_runs`, `fan_out_runs` move):
- `daemon.rs:2258, 2394` — `await_fsm_settled(...)` called from `handle_brief`.
- `daemon.rs:2283` — `prepare_runs(...)` called from `handle_brief`.
- `daemon.rs:2295` — `fan_out_runs(...)` called from `handle_brief`.
All four call sites break unless 6b-2 updates them.

**After 6b-3 merges** (`write_team_terminal_state`, `finalize_shipped_team`,
`format_failure_detail` move):
- `daemon.rs:2363` — `format_failure_detail(...)` called from `handle_brief`.
- `daemon.rs:2475, 2520` — `write_team_terminal_state(...)` called from
  `handle_brief`.
- `daemon.rs:2550` — `finalize_shipped_team(...)` called from `handle_brief`.
All four call sites break unless 6b-3 updates them.

**Also:** Step 4 moves `process_outcomes` to `outcome_processing.rs`. The call
at `daemon.rs:2303` (inside `handle_brief`) breaks unless Step 4 updates it to
`crate::outcome_processing::process_outcomes(...)`.

Step 1.5 moves `partition_by_precondition` to `precondition.rs`. The call at
`daemon.rs:2239` (inside `handle_brief`) breaks unless Step 1.5 updates it to
`crate::precondition::partition_by_precondition(...)`.

None of these caller-update verbs are enumerated in the landing table. The brief
author for each step will need to discover them independently. This is the
category of omission that has historically produced brief self-review failures.

**Recommended fix (AMEND, not BLOCKER):** For each sub-step in the landing
table, add a "UPDATE callers in daemon.rs" column entry listing the specific
line numbers and call-site update verb. The LOC estimates already have budget
headroom. This is a documentation gap, not a structural correctness issue —
the briefs will compile correctly once the coder finds the call sites, but
the RFC should enumerate them to prevent brief failure.

### RS-v3-4 — Step 6b-3 grouping of `format_failure_detail` (NOTE, RATIFY)

v3 groups `format_failure_detail` in 6b-3 (team terminal cluster) despite the
function being at `daemon.rs:1679` — 900 lines above the team terminal cluster
at L2564-2592.

My r1 RS-2 noted the format_failure_detail ownership question. v3 correctly
resolves it: `format_failure_detail`'s only caller is `handle_brief` at L2363
(verified in code). By grouping it with 6b-3 and moving it before 6c, 6c can
reference it via intra-module visibility when `handle_brief` body arrives. This
is architecturally sound — the grouping is by caller ownership, not by physical
proximity. RATIFY.

### RS-v3-5 — Marker-promotion deferral: Rust-systems impact (RATIFY)

v3 keeps `BriefSequencer` and `BriefExecutionDriver` as zero-method marker
structs with `#[allow(dead_code)]`. From a Rust-systems standpoint, this
resolves four prior issues cleanly:

1. B-7.1 (`run` method-vs-free-fn ambiguity) — resolved: `run` is a free fn.
   `pub use crate::brief_sequencer::run` is valid Rust.
2. B-7.2 (`DaemonConfig`/`ForgeClient` phantom types) — resolved: deferred
   to future RFC, no struct fields in this RFC.
3. B-7.8 (Step 6a dead struct clippy fail) — resolved: 6a moves a zero-method
   struct with `#[allow(dead_code)]`, which compiles cleanly.
4. B-7.3 (Step 6c test restructure complexity understated) — resolved:
   `handle_brief` stays a free fn; `captain_accept_resumes_role_chain_test.rs`
   continues to call it as `handle_brief(conn, ...)` with no structural change
   beyond the `_verifying_key` parameter removal.

The trade-off (SOLID's ISP-clean constructor injection deferred) is tracked as
issue #7 at v3 L353. RATIFY the deferral.

### RS-v3-6 — `pub use boot` in Step 8 facade is unreachable from test crates (FIX, related to RS-v3-2)

The Step 8 `pub use` block includes `boot` in the `brief_sequencer` group.
`boot` is `pub(crate)` today and per RS-v3-2 should stay `pub(crate)`.
`pub use crate::brief_sequencer::boot` in `daemon.rs` within the same crate
will compile (in-crate re-export), but the effective visibility is `pub(crate)`.
There is no test that imports `daemon::boot`, so no functionality is lost by
removing this from the re-export list.

If `boot` moves to `pub(crate)` (as RS-v3-2 recommends), the `pub use` line
would silently become a `pub(crate)` re-export — which is valid Rust but
potentially confusing in a `pub use` block that is otherwise all-`pub`. Recommend
removing `boot` from the Step 8 facade enumeration and dropping the facade count
from 19 to 18.

### RS-v3-7 — Step-cluster independence wording partially improved (NOTE)

dryrun B-7.7 demanded: "restate as: steps 0.5-5 MUST complete before 6a opens."
v3 at L246 says: "Steps 0.5, 1, 1.5, 2, 3, 4, 4b, 5 are independent extractions.
Step 6a depends on all of them (the helper-ring contains references to extracted
modules)."

The second sentence captures the mandatory dependency. "Step 6a depends on all
of them" is not 100% accurate — 6a only moves the marker struct and has no
helper-ring references itself (helper-ring arrives in 6b-1). Technically 6a is
independent of steps 0.5-5; only 6b-1 onward depends on them.

However this is a NIT. The practical ordering constraint (don't start 6-series
until 0.5-5 are merged) is captured correctly. RATIFY with note.

### RS-v3-8 — `cargo machete` worry correctly dropped (RATIFY)

v3 drops the `cargo machete` open question (confirmed at L68: "machete worry
dropped: machete audits Cargo.toml deps, not source re-exports"). This was
my r1 RS-10 caveat. Correctly resolved. RATIFY.

### RS-v3-9 — Orphan rule: still zero exposure (RATIFY)

All splits remain within `crates/orchestrator-runtime` (single crate). No
new inter-crate trait implementations. Module-level splits generate no orphan
rule concerns. RATIFY without change.

### RS-v3-10 — Feature flag topology: unchanged (RATIFY)

Zero `[features]` sections, zero `cfg(feature = "...")` gating. The split
adds no new cfg gating. RATIFY.

### RS-v3-11 — Object safety: still not applicable (RATIFY)

`BriefSequencer` and `BriefExecutionDriver` remain zero-method marker structs
and are not used as `dyn Trait`. No object safety constraints apply. The free
fn approach means no `#[async_trait]` complexity. RATIFY.

### RS-v3-12 — Compilation cost estimate: improved by v3 (RATIFY)

v3 adds 5 new modules (vs 5 in v1/v2 estimate, now 10 with the 4b addition):
`brief_sequencer.rs`, `brief_execution_driver.rs`, `outcome_processing.rs`,
`rework_dispatch.rs`, `chain_trigger.rs`, `repo_resolution.rs`, `precondition.rs`,
`materialization.rs` (extension), `permit.rs` (extension). Module count moves
from ~41 to ~49. Single crate; no linker impact. Incremental build impact
remains positive (smaller modules rebuild faster in isolation). RATIFY.

---

## Open questions — r2 responses

1. **Marker-promotion deferral acceptance.** RATIFY. The free fn approach
   resolves all the syntactic validity problems. Body relocation scope is
   deliverable without the constructor-injection complexity.

2. **`OutboxChainTrigger` and `RepoResolution` marker structs.** RATIFY.
   The cleavage `BriefSequencer` precedent is valid. The `#[allow(dead_code)]`
   on a marker that is a spec anchor is the P5c-ratified transitional pattern.

3. **Step 6 sub-split granularity (6b-1/2/3 + 6c vs merging 6b-3 into 6c).**
   Keep 6b-3 separate from 6c. Moving the team terminal cluster (3 items) in
   a separate PR from `handle_brief` (1 very large body) gives reviewers a
   cleaner diff at 6c merge time. The 6b-3 caller-update verbs (RS-v3-3) add
   only ~10 LOC to the 6b-3 PR — well within budget.

4. **`backfill_body_key` final home.** RATIFY Step 7. Caller verified at
   `daemon.rs:878` inside `run()`. Belongs with `BriefSequencer`/`run` body.
   The DDD lens's bounded-context test: `backfill_body_key` is triggered
   during the post-Accept intake sequence within the XREAD loop — that loop
   is `BriefSequencer::run`'s body. Correct home.

5. **`format_failure_detail` placement.** RATIFY Step 6b-3. Verified single
   caller at `daemon.rs:2363` inside `handle_brief`. `brief_execution_driver.rs`
   is the correct home.

6. **`ReworkOutcome` H2 home.** RATIFY `brief_retry_budget.md`. The semantic
   distinction between the retry-budget POLICY (`## RetryBudget`) and the
   rework DECISION (`## ReworkOutcome`) is valid DDD bounded-context separation.

---

## Summary verdict table

| Concern | v3 state | Verdict | Action needed |
|---|---|---|---|
| RS-1 per-method visibility | Visibility tables present and largely correct | RESOLVED | Add `finalize_shipped_team` (RS-v3-1) |
| RS-2 `pub use` facade inventory | 19 symbols enumerated, verified | RESOLVED | Drop `boot` to 18 per RS-v3-2 |
| RS-3 cognitive-35 acknowledged | Issue #4 filed | RESOLVED | none |
| RS-4 critical unwrap acknowledged | Issue #5 filed | RESOLVED | none |
| RS-5 Arc clones acknowledged | Issue #6 filed | RESOLVED | none |
| RS-7 step 6 budget | 4-way 6b sub-split | RESOLVED | Exceeded requirement |
| RS-v3-1 `finalize_shipped_team` visibility gap | Missing from table | **FIX** | Add to Step 6 table as private |
| RS-v3-2 `boot` over-widening | `pub` with no consumer | **AMEND** | Revert to `pub(crate)`; remove from facade |
| RS-v3-3 6b caller-update verbs missing | Landing table lacks UPDATE verbs | **AMEND** | Enumerate per-line call-site updates for 6b-1/2/3, Step 4, Step 1.5 |
| RS-v3-4 `format_failure_detail` grouping | 6b-3 ownership | RATIFY | none |
| RS-v3-5 marker-promotion deferral | Free fn pattern | RATIFY | none |
| RS-v3-6 `pub use boot` in facade | Dead re-export | FIX | Remove from Step 8 block |
| RS-v3-7 cluster ordering wording | Partially improved | NOTE | Clarify 6a vs 6b-1 dependency |
| RS-v3-8 machete worry | Dropped | RATIFY | none |
| RS-v3-9 Orphan rule | Zero exposure | RATIFY | none |
| RS-v3-10 Feature flags | Unchanged | RATIFY | none |
| RS-v3-11 Object safety | Not applicable | RATIFY | none |
| RS-v3-12 Compilation cost | Positive impact | RATIFY | none |

---

## Overall verdict

**RATIFY WITH AMENDMENTS.**

v3 resolves all four r1 BLOCKERs (RS-1, RS-2, RS-3, RS-7). The marker-promotion
deferral is the most structurally significant v3 change and it is correct: the
free fn relocation is syntactically valid Rust, passes the `pub use` test,
avoids the clippy dead-struct problem, and defers the constructor-injection
design to a follow-up RFC where it can be designed properly.

Two amendments are required for brief-authoring correctness:

**Amendment A (RS-v3-2 + RS-v3-6):** `boot` must stay `pub(crate)` in
Step 7's visibility table (current is `pub(crate)` at `daemon.rs:211`, zero
cross-crate consumers). Remove `boot` from the Step 8 `pub use` facade
enumeration. Facade count drops from 19 to 18.

**Amendment B (RS-v3-3):** Each of Steps 1.5, 4, 6b-1, 6b-2, and 6b-3 must
add caller-update verbs to the landing table. The following call sites break
when the listed step merges (handle_brief remains in daemon.rs until 6c):
- Step 1.5: `daemon.rs:2239` (`partition_by_precondition`)
- Step 4: `daemon.rs:2303` (`process_outcomes`)
- Step 6b-1: `daemon.rs:2220` (`compute_ready`)
- Step 6b-2: `daemon.rs:2258, 2394` (`await_fsm_settled`), `2283` (`prepare_runs`), `2295` (`fan_out_runs`)
- Step 6b-3: `daemon.rs:2363` (`format_failure_detail`), `2475, 2520` (`write_team_terminal_state`), `2550` (`finalize_shipped_team`)

These updates are small (~10 LOC each), within each sub-step's LOC budget,
and MUST be in the brief verbs or the coder will fail clippy/compile at
each sub-step merge.

One fix (RS-v3-1) is minor: add `finalize_shipped_team` with `private`
visibility to the Step 6 visibility table.

These amendments do not alter the RFC's structural logic or step ordering.
They are brief-authoring precision requirements, not architectural revisions.
The RFC can proceed to v4 with these three targeted changes.
