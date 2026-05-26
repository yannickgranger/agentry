# Dry-run audit — RFC v2 overall

**Auditor:** dryrun-rfc-audit (adversarial dry-run sub-agent)
**Subject:** `docs/rfc/RFC-daemon-marker-promotion.md` v2 DRAFT (council r1 absorbed)
**Authored:** 2026-05-26
**Posture:** hostile — soft pass = failed audit. Prefer reporting a BLOCKER over silence.

## Executive summary

RFC v2 absorbs the 4 council BLOCKERs and the 2+ lens convergent AMENDs *at the
position level*, but the absorption has introduced **new structural defects**
that the council had no chance to catch because they live in the new tables, new
prose, and new step language. The single largest defect is that the RFC's
landing sequence + landing-step spec edits + step-8 `pub use` enumeration are
not mutually consistent — three different sections list three different verb
budgets for the same item. The second-largest defect is a fabricated H2 name
(`## ValidateIntakeFull`) cited by both the discovery document and RFC v2 as
the spec home for intake-validation behavior; no such H2 exists in
`specs/concepts/intake_validation.md`. The third-largest defect is a cited
council ratification (CP-6) for `DispatchContext`/`dispatch_brief` pub-widening
that the cleavage RFC's post-review-post-review pass explicitly **RETRACTED**
on 2026-05-25 (cleavage RFC L3, P9a-redux 4-0 RETRACT).

Counts: **9 BLOCKER, 7 FIX, 4 NIT.**

## BLOCKER findings (must fix before ratification)

### BLOCKER 1 — `## ValidateIntakeFull` H2 does not exist; RFC and discovery both fabricate it

RFC v2 L273: "`intake_validation.md ## ValidateIntakeFull` | EXTEND behavior
anchor coverage to include `emit_brief_rejected`, `emit_intake_reject`,
`backfill_body_key`."

Discovery doc L300-303: "intake_validation.md ## ValidateIntakeFull —
behavior-anchored (test-bound) per cleavage RFC P (CP-5); names
`validate_intake_full` flow [...]"

The DDD verdict at `council/daemon-marker-promotion/ddd-r1.md:194-196` adopts
the same claim verbatim, asserting that "existing `intake_validation.md ##
ValidateIntakeFull` behavior anchor covers" the reject emitters.

Evidence the H2 does not exist: `grep -nE "^## " specs/concepts/intake_validation.md`
returns 6 H2s — `## IntakeError`, `## ProbeOutcome`, `## ProbeError`,
`## ProbeRunner`, `## IntakePort`, `## RedisIntakeAdapter`. There is no
`## ValidateIntakeFull` H2.

The closest doctrinal coverage is prose at `intake_validation.md:132-154`
inside the `## ProbeRunner` H2 block, titled "Full gate chain entry point
(`validate_intake_full`)." This is bold-text in the middle of a different
H2, not an H2 of its own. `graph-specs check` does NOT anchor against
bold-text mid-section; it anchors against H2 headings (per
`specs/dialect.md`). RFC v2 step 2 will produce a spec-edit verb pointing
at a nonexistent H2 → daemon intake rejects the brief at
`SpecConcept` anchor resolution time (per `CLAUDE.md ## Brief discipline ###
SpecConcept anchor`).

This BLOCKER cascades:
- The "Affected spec edits (v2)" table (RFC L273) cites the nonexistent H2 as
  Step 2's spec target.
- The DDD r1 verdict at L195-196 absorbed this fabrication into its RATIFY,
  meaning council r1 ratified a verb against a non-existent anchor.
- Step 2's brief author will discover the H2 missing at brief-authoring time
  (or worse: write a brief that fails intake) and have to renegotiate scope.

**Required fix:** Either (a) ADD a new `## ValidateIntakeFull` H2 to
`intake_validation.md` as a precursor step of this RFC and explicitly state
that the H2 doesn't exist today, or (b) rewrite Step 2's spec verb to extend
the existing `## IntakePort` (which is the closest H2 covering the gate
chain's port surface), or (c) extend the existing `## ProbeRunner` prose to
absorb the behavior anchor. The RFC must STOP citing `## ValidateIntakeFull`
as if it were a current H2.

The discovery doc must also be corrected. The "Discovery corrections"
section (RFC L52-58) addresses the `PreconditionSkip` mistake but leaves
this larger fabrication untouched.

### BLOCKER 2 — Cleavage CP-6 was RETRACTED; RFC v2 cites it as ratified

RFC v2 L422 (Step 7 visibility table):
> `DispatchContext` (struct) | `pub` | Cleavage CP-6 ratified pub-widening
> `dispatch_brief` (fn) | `pub` | Cleavage CP-6 ratified

Cleavage RFC L3 (Status line, verbatim):
> Post-review-post-review ratifications: [...] **CP-6 pub-widening of
> `dispatch_brief`/`DispatchContext` formally retracted as
> anticipatory-not-load-bearing — zero external consumers, current
> `pub(crate)` already satisfies in-crate test surface (P9a-redux, 4-0 RETRACT).**

The cleavage RFC's post-review-post-review pass on 2026-05-25 **unanimously
RETRACTED** CP-6. RFC v2 cites the retracted ratification as the justification
for widening `DispatchContext` and `dispatch_brief` to `pub` in Step 7.

This is a direct contradiction of a ratified predecessor RFC. The RFC v2
authoring session is operating on stale knowledge of the cleavage's outcome —
the same Captain authored both RFCs the same day but did not refresh against
the cleavage's post-review-post-review state.

**Cascade:**
- Step 7's `pub` widening on `DispatchContext` introduces a `pub` item with
  no spec H2 anchor (CP-6 was the ratification that authorized widening it
  for an anticipated public path that never materialized). After retraction,
  widening it to `pub` re-introduces the anti-dead-artifact violation the
  retraction closed.
- `dispatch_brief` should stay `pub(crate)` per the retracted CP-6.

**Required fix:** Step 7 visibility table must change `DispatchContext` and
`dispatch_brief` to `pub(crate)` per the P9a-redux retraction. If the RFC
believes a pub-widening is now load-bearing (some external consumer has
appeared since 2026-05-25), it must cite that consumer with file:line
evidence and propose a NEW pub-widening with a new council ratification —
not reference the retracted one.

### BLOCKER 3 — Step 5 spec edit + Cand 8 ratification disagree on what happens to `## ChainTriggerEmission`

RFC v2's Cand 8 (L209-222) absorbs DDD BLOCKER 2 and SOLID concern 4:
> v2 position: ADD new H2 `## OutboxChainTrigger` to `orchestration.md`. Do
> NOT extend `## ChainTriggerEmission`. [...] The existing
> `## ChainTriggerEmission` is untouched.

RFC v2's "Affected spec edits" table at L270 says:
> `orchestration.md ## ChainTriggerEmission` | UNCHANGED [...] | n/a

But Step 5's verb block at L341-342 says:
> ADD H2 `## OutboxChainTrigger` to `orchestration.md`. Prose explicitly:
> "Distinct from `## ChainTriggerEmission` [...]." DO NOT EXTEND `##
> ChainTriggerEmission`.

This is internally consistent on the chain-trigger H2. **But** Step 5's verb
block also moves 5 fns (`collect_chain_paths`, `next_brief_paths`,
`load_next_brief`, `inbound_satisfied`, `downstream_subdag`) to a new
`chain_trigger.rs` module — and `## ChainTriggerEmission` at
`orchestration.md:336` currently anchors at:
> The pub marker type `crates/orchestrator-runtime/src/dispatch_on_landing.rs ::
> ChainTriggerEmission` anchors this H2 for graph-specs equivalence.

This anchor is on a `pub` marker named `ChainTriggerEmission` inside
`dispatch_on_landing.rs`. Step 5 does NOT touch `dispatch_on_landing.rs`,
which means the existing anchor stays valid. **So far so good.**

The real problem is that `## ChainTriggerEmission` at L320-323 currently
distinguishes itself from the outbox flow with:
> Distinct from the role-outbox `_chain_trigger` flow at
> `daemon.rs::finalize_shipped_team` which reads planner / ci_watcher /
> auditor outbox `next_brief_refs` from the trace — this reducer is
> daemon-direct on terminal verdict with no outbox involvement.

After Step 5, the cluster moves to `chain_trigger.rs`, and the prose's
qname citation (`daemon.rs::finalize_shipped_team`) becomes stale.
`finalize_shipped_team` also moves to `brief_execution_driver.rs` (per
Step 6b at RFC L364). The existing `## ChainTriggerEmission` H2 prose
will become factually wrong (cites a path that no longer exists) — but
RFC v2 says `## ChainTriggerEmission` is "UNCHANGED" in the spec-edits
table.

**Required fix:** Step 5 (or Step 6b) MUST update `## ChainTriggerEmission`
prose at `orchestration.md:320-323` to cite the new module paths
(`chain_trigger.rs` for the outbox cluster, `brief_execution_driver.rs::
finalize_shipped_team` for the terminal reducer). The "UNCHANGED" claim in
the spec-edits table is wrong on the prose level even if the H2 anchor
target is unchanged. **Anti-dead-artifact invariant #7** ("every removed
concept is removed everywhere") binds this.

### BLOCKER 4 — `RedisIntakeAdapter` spec prose still cites `daemon::emit_intake_reject` after Step 2

`intake_validation.md:180-189` (current state):
> ## RedisIntakeAdapter
> Production [`IntakePort`](#intakeport) adapter. Wraps a Redis
> `ConnectionManager` and delegates each method to the established
> free-fn helpers: `auth_probe::check_substrate_auth`,
> **`daemon::emit_intake_reject`, `daemon::emit_brief_rejected`**,
> `redis_io::fetch_team`. [...]

Step 2 MOVEs `emit_intake_reject` and `emit_brief_rejected` to
`intake_validation.rs`. After the move, `daemon::emit_intake_reject` and
`daemon::emit_brief_rejected` no longer exist at that qname (they are
either at `intake_validation::*` directly or accessed via `daemon::*`
thin-facade re-export).

The `## RedisIntakeAdapter` H2 at L185 cites the OLD qnames. After Step
2, the H2 prose is stale: a graph-specs cross-reference for free-fn
qnames is informational (not anchor-enforced), but **anti-dead-artifact
invariant #7** says "every removed concept removed everywhere — doc
comments, // TODOs, tests, prose." The spec prose at L185 carries the
removed `daemon::` qname forward.

The "Affected spec edits (v2)" table at RFC L273 lists an EXTEND on `##
ValidateIntakeFull` (which doesn't exist — see BLOCKER 1) but does NOT
list any UPDATE on `## RedisIntakeAdapter`. The RFC misses this dependent
spec edit entirely.

**Required fix:** Add an entry to the spec-edits table:
`intake_validation.md ## RedisIntakeAdapter | UPDATE prose to cite
intake_validation::emit_intake_reject and intake_validation::emit_brief_rejected
(self-references after the move) | Step 2`. Step 2's verb block must include
this UPDATE.

### BLOCKER 5 — Council mandate audit: SOLID's Cand 3 verdict was CONTEST → AMEND, but v2 dropped SOLID's mandate to use OPTION B

SOLID r1 verdict on Cand 3 (`solid-r1.md:181-223`, summary at L447):
> **Verdict: CONTEST** — Captain's Cand 3 OPTION C (no new H2, bury in
> BriefExecutionDriver) is an SRP violation. Replace with OPTION B: EXTEND
> `intake_validation.md` with a new H2 `## PreconditionGate`. Items [...]
> move to a new `precondition_gate.rs` module (co-located with
> `intake_validation.rs` in the same crate, parallel to the existing
> `auth_probe.rs` pattern).

DDD r1 verdict on Cand 3 (`ddd-r1.md:84-119`, summary at L386):
> **BLOCKER — Cand 3**: Update `registry.md ## PreconditionSkip` prose to
> cite the moved qnames when the precondition cluster relocates.

The two lenses' Cand 3 verdicts disagree on the SPEC HOME:
- DDD: Registry (existing `## PreconditionSkip` H2 already owns it).
- SOLID: intake_validation (new `## PreconditionGate` H2 sibling of
  `## IntakePort`, with module `precondition_gate.rs`).

RFC v2 Cand 3 (L147-172) says it resolved this 2-2 split (DDD vs SOLID)
in favor of DDD: "DDD's existing-H2 evidence is binding; doctrine-correct
registry ownership predates the intake gate similarity argument."

This is a Captain split-resolution of a 2-lens contest. The cleavage RFC
established the split-resolution precedent (cleavage RFC L3: "2-2
split-resolved by Captain"). But: a 2-2 split requires two lenses on each
side. Cand 3 was NOT 2-2 — clean-arch was AMEND (acceptable if explicit
sub-section prose, per `clean-arch-r1.md:70-74`), rust-systems was RATIFY
(no objection, per `rust-systems-r1.md:415`). **Only DDD and SOLID
actively contested.** With clean-arch AMEND and rust-systems silent, the
split is 1-1 with two lenses agnostic.

RFC v2's split-resolution language treats this as a 2-2 between DDD and
SOLID, but it's actually 1-1 with clean-arch leaning weakly toward OPTION C
(acceptable with prose) and rust-systems neutral. The Captain's
resolution-to-DDD is defensible BUT the RFC's "2-2 split-resolved" framing
overstates the council split. More importantly, neither DDD nor SOLID's
**mandate** was fully absorbed: SOLID wanted `## PreconditionGate` in
`intake_validation.md`; DDD wanted Registry ownership; the RFC chose
Registry — that's the DDD position — but the SOLID mandate that a new H2
exists somewhere is dropped. SOLID's underlying concern (SRP — independent
reason to change vs orchestration policy) is not preserved by the chosen
Registry path either.

**Required fix:** The RFC must either (a) acknowledge that SOLID's
`## PreconditionGate` mandate is fully dropped and explain why the existing
`## PreconditionSkip` + `## RolePrecondition` H2s together cover SOLID's
SRP concern, or (b) ADD a `## PreconditionGate` H2 to `registry.md` as
DDD-located but SOLID-named. Today the RFC silently drops SOLID's H2
mandate, which is a council-mandate-absorption violation.

### BLOCKER 6 — Issue list claims "10 issues" but lists 10 only on closer read; section headers say "9", "10", and "3 to 9"

RFC v2 has THREE places that count the issues-to-file:

1. L59 (council absorption header): "**Issues to file at RFC merge (expanded
   from 3 to 9)**" — claims 9.
2. L60 (intro prose): "Per anti-dead-artifact invariant #9, deferred items
   track to concrete forge issues, not 'follow-up RFCs':" — followed by 10
   numbered items (L62-72).
3. L508 (later section): "## Issues to file at RFC merge (v2 — 10 issues,
   expanded from 3 to 9)" — claims both "10" and "3 to 9" in the same
   header.

The actual count enumerated at L62-72 is **10 issues**, numbered 1-10.

The header "(expanded from 3 to 9)" at L59 is wrong (should be "3 to 10").
The header at L508 is internally inconsistent — "10 issues, expanded from
3 to 9". The RFC's anti-dead-artifact invariant #9 requires concrete
forge-title text; the count must be unambiguous.

This is not a content BLOCKER (the 10 items are listed with concrete
forge titles), but it IS a content-management blocker: a Captain
re-reading this in 6 months will not know whether the canonical count is
9 or 10. The earlier 3→9 framing suggests at one point the 10th item
(`refactor(brief-retry-budget): ReworkOutcome semantic promotion`) was
not yet planned to be filed.

**Required fix:** Settle the count at 10 across all three locations. Fix
L59 to "expanded from 3 to 10" and L508 to "10 issues, expanded from 3".

### BLOCKER 7 — Step 8 `pub use` enumeration drops 4 symbols that tests import today

Step 8's authoritative `pub use` enumeration at L437-475 lists:
- `brief_sequencer::*`: BriefSequencer, DaemonAdapters, run, boot,
  default_work_root, default_work_root_inner, initial_intake_cursor.
- `brief_execution_driver::*`: BriefExecutionDriver,
  write_team_terminal_state, group_messages_by_role,
  overrides_from_messages, format_failure_detail, fsm_settled.
- `precondition::*`: build_precondition_skip_finding, precondition_runnable.
- `intake_validation::*`: emit_brief_rejected, backfill_body_key.
- `dispatch_on_landing::*`: compose_meta_verdict.

Cross-reference against the test files' actual imports
(`crates/orchestrator-runtime/tests/*.rs`):
- `intake_reject_state_test.rs` imports `emit_brief_rejected` — covered.
- `daemon_intake_body_backfill.rs` imports `backfill_body_key` — covered.
- `lifecycle.rs` imports `write_team_terminal_state` — covered.
- `messages_by_role.rs` imports `group_messages_by_role`,
  `overrides_from_messages` — covered.
- `precondition_partition_test.rs` imports `build_precondition_skip_finding`,
  `precondition_runnable` — covered.
- `default_work_root_test.rs` imports `default_work_root_inner` — covered.
- `fsm_barrier.rs` imports `fsm_settled` — covered.
- `format_failure_detail_test.rs` imports `format_failure_detail` — covered.
- `captain_accept_resumes_role_chain_test.rs` imports `handle_brief` —
  **NOT COVERED** as a free-fn `pub use`.
- `daemon_test.rs` imports `compose_meta_verdict` — covered.
- `initial_intake_cursor_test.rs` imports `initial_intake_cursor` — covered.
- `bin/orchestratord.rs` imports `daemon::DaemonAdapters`, `daemon::run` —
  covered (DaemonAdapters is in the list; `run` is covered).
- `bin/captain.rs` imports `daemon::default_work_root` — covered.

Step 6c at L374-375 handles `handle_brief` by saying:
> ADD `pub use brief_execution_driver::BriefExecutionDriver;` to `daemon.rs`
> thin facade. Tests update to call `BriefExecutionDriver::handle_brief(...)`
> via the re-exported type.

This means `captain_accept_resumes_role_chain_test.rs:36` — `use
orchestrator_runtime::daemon::handle_brief;` — must change to
`use orchestrator_runtime::daemon::BriefExecutionDriver;` and the
test's call sites must become `BriefExecutionDriver::handle_brief(...)`.

The Step 8 `pub use` enumeration **omits**:
- `daemon::PreconditionSkip` struct (currently `pub` at L1277, has Registry
  spec anchor `registry.md ## PreconditionSkip`). After Step 1.5 the struct
  lives at `precondition::PreconditionSkip`. RFC's spec edit (L272) says
  `registry.md ## PreconditionSkip` will cite the new qname. **But Step 8
  does not re-export `PreconditionSkip`.** If `precondition_runnable` and
  `build_precondition_skip_finding` return a `PreconditionSkip` (which
  `daemon.rs:1380` shows it does — `build_precondition_skip_finding` returns
  a finding derived from `PreconditionSkip`), test consumers may
  transitively need the type. Need to verify; if so, missing re-export.
- `daemon::OutcomeProcessing` enum (currently at L1703). After Step 4 it
  moves to `outcome_processing.rs`. The spec edit at L271 adds a NEW H2
  `## OutcomeProcessing` to `outcome.md`. **But Step 8 does not re-export
  `OutcomeProcessing`.** If the enum is `pub` after the move (per the new
  spec H2 anchor), it MUST be `pub use`-d through `daemon.rs` to preserve
  the public path stability the facade claims to maintain.
- `daemon::BriefSetup` struct (currently at L2071, `pub` per RFC). After
  Step 6b it moves to `brief_execution_driver.rs`. The Step 6c visibility
  table at L385 says `BriefSetup` becomes `pub(crate)` (no cross-crate
  consumer). Verify: zero test file imports `BriefSetup`. ✓ Consistent.
- `daemon::RoleRun` struct (currently at L915). After Step 6b it moves to
  `brief_execution_driver.rs`. Step 6c visibility table at L384 says
  `pub(crate)`. ✓ Consistent.
- `daemon::ReworkOutcome` enum (currently at L1900). Step 6c visibility
  table at L386 says `pub(crate)`. ✓ Consistent.

**Required fix:** Step 8's `pub use` enumeration must add either:
(a) `pub use crate::precondition::PreconditionSkip;` if test consumers need
the type transitively (verify by inspecting `build_precondition_skip_finding`
return type), and
(b) `pub use crate::outcome_processing::OutcomeProcessing;` if the new
`outcome.md ## OutcomeProcessing` H2 requires the enum to be `pub` (the H2
anchor will fail graph-specs check if the enum is `pub(crate)` since
graph-specs gates `pub struct/enum/trait/type` per the discovery doc note
at the rust-systems verdict).

### BLOCKER 8 — `format_failure_detail` ownership unresolved across Step 4 and Step 6b

RFC v2 Step 4 verb block at L327:
> MOVE `daemon.rs:1679` `format_failure_detail` → `outcome_processing.rs`.

RFC v2 Step 6b verb block at L362:
> MOVE `daemon.rs:1544-1679` run preparation (`prepare_runs`, `fan_out_runs`,
> `format_failure_detail`) → `brief_execution_driver.rs`. NOTE:
> `format_failure_detail` is shared with `outcome_processing.rs` if Step 4
> picks it up; Captain position is that Step 4 owns it. The brief authoring
> verifies which step claims it; the late-bound resolution is "wherever it
> ends up, the call site uses that path."

This is unresolved at the RFC level. Two steps declare the same MOVE
verb against the same item. "The brief authoring verifies which step
claims it" defers the resolution to the brief author, which is a Captain
self-certification dodge — the RFC must commit to one home (Captain
position L362 says Step 4 owns it, so Step 6b's verb list MUST drop
`format_failure_detail`).

Additionally, Step 8's `pub use` at L463 says:
> format_failure_detail,    // if Step 4 doesn't claim it; verified at Step 6b

The conditional `pub use` is not a valid landing strategy. Either Step 4
owns it (then Step 8 `pub use crate::outcome_processing::format_failure_detail`)
or Step 6b owns it (then Step 8 `pub use crate::brief_execution_driver::
format_failure_detail`). The RFC must commit.

**Required fix:** Captain commits to Step 4 ownership. Step 6b verb list
drops `format_failure_detail` from its MOVE set. Step 8's `pub use`
statement is unconditionally
`pub use crate::outcome_processing::format_failure_detail;`. The Step 6b
NOTE prose at L362 is deleted (resolution is RFC-time, not
brief-authoring-time).

### BLOCKER 9 — Discovery corrections section is silent on TWO additional discovery errors that DDD's verdict identified

DDD r1 at `ddd-r1.md:25-30` documents three discovery doc errors:
1. `PreconditionSkip` not cited by spec — incorrect (registry.md ##
   PreconditionSkip exists at L127).
2. `mint_permit` cross-reference in `allowed_tools.md:4` is prose only,
   not an H2 — discovery doc treats it as if `permits.md` has no H2 for the
   construction verb (correct, since `permits.md` has `## WorkPermit` /
   `## PermitScope` / `## ToolAllowlist` only).
3. The `_chain_trigger` cluster is conceptually distinct from
   `IntentIndexerChainTrigger` — `orchestration.md:320-323` makes the
   distinction explicit; discovery doc's "Spec ownership map" treats the
   outbox cluster as "NOT cited" but `orchestration.md:320-323` IS a
   citation (just an exclusionary one).

RFC v2's "Discovery corrections" section (L52-58) addresses ONLY error #1.
Errors #2 and #3 are silently inherited.

Additionally, the audit identifies a fourth discovery error not caught by
any council lens: **the discovery doc lists `validate_intake_full` flow as
covered by `## ValidateIntakeFull` H2 (L300-303)**, but this H2 does not
exist. This is the same fabrication that propagates into RFC v2 (BLOCKER 1
above), and it originates in the discovery doc.

**Required fix:** Expand "Discovery corrections" section to address:
- DDD's mint_permit cross-reference observation (discovery doc treats
  `permits.md` as having no construction-verb H2 — which is correct, but
  the "Spec ownership map" L305 should clarify that the allowed_tools.md
  prose mention is NOT spec-anchor ownership).
- DDD's outbox `_chain_trigger` observation (orchestration.md:320-323 IS
  an exclusionary citation, not a non-citation).
- The `## ValidateIntakeFull` fabrication (no such H2 in
  `intake_validation.md`).

The discovery doc itself must be updated in the same precursor edit as RFC
v2's first landing step (Step 0.5).

## FIX findings (should fix, not strictly blocking)

### FIX 1 — Captain position absorbs SOLID's `BriefExecutionDriver` field list verbatim, but the SOLID-mandated `Arc<DaemonConfig>` choice is undercited

RFC v2 Cand 2 at L130-145 lists the field type as
`cfg: Arc<DaemonConfig>`.

SOLID r1 at `solid-r1.md:155` proposes the same shape:
```rust
cfg: Arc<DaemonConfig>,
```

`daemon.rs`'s current `handle_brief` signature at L2159 takes
`cfg: &DaemonConfig` (immutable borrow). Wrapping it in `Arc` for the
struct field means `BriefExecutionDriver` retains a clone of an `Arc`
of `DaemonConfig`. The `Arc` wrap is a NEW allocation pattern not
present in `daemon.rs` today. Is `DaemonConfig` constructed once at boot
and reused, or is it Arc'd today? Need to verify.

`bin/orchestratord.rs:52-70` constructs `DaemonAdapters` and `cfg`, calls
`daemon::run(cfg, ...)` once. Inside `run`, `cfg` is passed by reference
to `dispatch_brief` per-iteration. Wrapping cfg in `Arc` at the struct
field level requires `Arc::new(cfg.clone())` somewhere in the boot path.

**Required fix:** Confirm `DaemonConfig` is `Clone` (it must be, for an
Arc-wrap to be cheap). If not, the Arc wrap adds a clone cost that the
RFC must justify. Add a note in Cand 2 explaining when and where the
`Arc<DaemonConfig>` is constructed.

### FIX 2 — Spec edit on `brief_workspace.md ## BriefWorkspace` order conflict

RFC v2's "Affected spec edits" table at L275 places the
`brief_workspace.md ## BriefWorkspace` edit "Step (NEW Step 0.5 —
materialize move)".

RFC v2's Step 0.5 verb block at L283-289 includes:
> EXTEND `brief_workspace.md ## BriefWorkspace` prose to cite
> `materialize_for_brief` as the construction verb.

Step 0.5 is the FIRST step. The spec edit lands BEFORE step 1's
`mint_permit` move. The `brief_workspace.md ## BriefWorkspace` H2 already
exists at `specs/concepts/brief_workspace.md:16` (verified). Step 0.5's
EXTEND adds verb citation to existing prose. Consistent.

However: the new prose must cite the NEW qname
`workspace::materialize_for_brief`, not the current `daemon::materialize_for_brief`.
graph-specs check on the merged PR's diff verifies the cited qname
resolves. The RFC does not explicitly state the new qname in the spec edit.

**Required fix:** Step 0.5 verb block must state explicitly: "cite
`workspace::materialize_for_brief` as the construction verb (qname after
the move)."

### FIX 3 — `materialize_for_brief` caller list incomplete

RFC v2 Step 0.5 at L286 says:
> UPDATE callers (currently `dispatch_brief` at `daemon.rs:593+`).

Verify: is `dispatch_brief` the ONLY caller of `materialize_for_brief`?

The discovery doc at L48 lists `materialize_for_brief` at `daemon.rs:379`.
At brief authoring time, `grep -n "materialize_for_brief" crates/` would
confirm; the RFC verb does not enumerate.

**Required fix:** Step 0.5 verb block must enumerate all callers of
`materialize_for_brief` (likely just `dispatch_brief`, but verify) before
brief dispatch.

### FIX 4 — `pub use BriefExecutionDriver` blocks `bin/orchestratord.rs:7`

RFC v2 Step 6c at L374:
> ADD `pub use brief_execution_driver::BriefExecutionDriver;` to `daemon.rs`
> thin facade.

`bin/orchestratord.rs:7` currently has `use orchestrator_runtime::daemon;`
and uses `daemon::DaemonAdapters`, `daemon::run`, etc. After step 8, the
binary's call chain is `daemon::run(adapters)` via the facade re-export.

But `bin/orchestratord.rs` does NOT construct a `BriefExecutionDriver`
today — `daemon::run` constructs it internally. So the `BriefExecutionDriver`
type is internally constructed; the cross-crate `pub` is for **test**
access (`captain_accept_resumes_role_chain_test.rs`), not binary access.

This is consistent. But the RFC should state explicitly: "Cross-crate
visibility is for the integration test
`tests/captain_accept_resumes_role_chain_test.rs`, not for the binary."
Otherwise reviewers may inflate the `BriefExecutionDriver` API surface
expecting binary callers that don't exist.

**Required fix:** Add a one-sentence clarification in the Step 6c
visibility table that `BriefExecutionDriver`'s `pub` visibility is
test-driven, not binary-driven.

### FIX 5 — `validate_intake_full` is `pub(crate)` per CP-5; the discovery doc text contradicts this

Discovery doc L300-303 says:
> `intake_validation.md ## ValidateIntakeFull` — behavior-anchored
> (test-bound) per cleavage RFC P (CP-5)

`intake_validation.md:150-154` (current state):
> The helper STAYS `pub(crate)` per council CP-5 so its `&mut
> ConnectionManager` does not leak through a spec-anchored `pub`
> signature; the surface is described in prose here rather than a
> graph-specs-tracked H2.

So `validate_intake_full` is `pub(crate)`. This is part of why
`## ValidateIntakeFull` H2 does NOT exist — CP-5 deliberately AVOIDS
giving it an H2 anchor (since H2 anchors require `pub` items, and the
helper is `pub(crate)` for ConnectionManager isolation).

**The discovery doc and RFC v2 both treat this `pub(crate)` helper as if
it had a spec H2.** The CP-5 ratification said the helper STAYS prose-only,
not H2-anchored. The fact that v2 RFC tries to "EXTEND ##
ValidateIntakeFull" violates the CP-5 ratification by trying to upgrade
the helper to H2-anchored.

**Required fix:** The RFC must either: (a) propose a NEW spec H2 to anchor
the moved emitters (`## EmitIntakeReject` or similar) in `intake_validation.md`,
OR (b) describe the new home in PROSE inside an existing H2 (e.g. extend
`## ProbeRunner`'s "Full gate chain entry point" prose block to cite the
moved emitters). The Captain must NOT cite a fabricated H2 as the spec
anchor.

### FIX 6 — Roadmap edit ordering conflict

RFC v2 L514 says:
> Two roadmap edits land WITH step 0.5 of this RFC

But the "Affected spec edits" table at L264-276 does not list the roadmap
file as a touched file. The roadmap edits are doctrine edits in
`docs/2025-05-23-roadmap.md`, not spec edits — they don't need a graph-specs
anchor — but they DO need to be in a verb block somewhere.

Step 0.5's verb block at L283-289 lists three verbs:
1. MOVE `materialize_for_brief`
2. UPDATE callers
3. EXTEND `brief_workspace.md`

The roadmap edits are NOT in Step 0.5's verb block. Either the RFC's L514
statement is wrong (the edits land elsewhere) or Step 0.5's verb block is
incomplete (must add UPDATE `docs/2025-05-23-roadmap.md ## Hot spots` +
UPDATE `docs/2025-05-23-roadmap.md ## P1 — Foundation`).

**Required fix:** Add the two roadmap UPDATE verbs to Step 0.5's verb
block, OR move the roadmap-integration paragraph from `## Roadmap
integration` into a dedicated landing step.

### FIX 7 — Cleavage RFC P9a-redux retraction means `pub use DispatchContext` is invalid

This is a corollary of BLOCKER 2. If `DispatchContext` stays `pub(crate)`
per the P9a-redux retraction, then `daemon.rs`'s thin facade cannot
`pub use crate::brief_sequencer::DispatchContext` (re-exporting a
`pub(crate)` item is a compiler error). Step 7's visibility table
declares `DispatchContext` as `pub`, but per the retraction it MUST stay
`pub(crate)`. The facade re-export at Step 8 L457 will not include
`DispatchContext` — but that's fine because there is no cross-crate
consumer for it.

**Required fix:** Step 7 visibility table changes `DispatchContext` to
`pub(crate)`. Step 8 `pub use` enumeration does NOT include
`DispatchContext`. The "Authoritative `pub use` enumeration" count drops
from 17 to 16.

## NIT findings (style / wording only)

### NIT 1 — "v2 absorbs council r1 the same day" claim is verifiable but unusual

RFC v2 L7: "v1 draft 2026-05-26 (same day); v2 absorbs council r1 the
same day."

A same-day v1 + 4-lens council + v2 turn is fast. This is not a defect
but it is a flag for the council r2 to verify: was each lens given enough
context to deliberate, or did the same-day pressure produce the
fabrications and contradictions surfaced above? The audit's BLOCKER count
(9) suggests the same-day cycle exceeded the Captain's careful-review
budget.

### NIT 2 — Status header redundancy

RFC v2 L3 (Status line) and L5 (Council r1 outcome line) both describe the
v2-vs-v1 absorption. The status line is dense (4 lenses, 4 BLOCKERs, 14
AMENDs, 6 new issues, 2-2 split resolution). Easier to read split into two
shorter lines: (a) Status / authorship, (b) Council r1 outcome.

### NIT 3 — Step 6 prose contradicts the council r1 absorption table

The council absorption table at L47 says:
> Step 6 | 6a/6b scaffold-then-fill | 6a scaffold / 6b helper ring / 6c
> body promotion | rust-systems RS-7 AMEND

The "Landing sequence" section at L280 says:
> Step 6 splits into 6a/6b/6c.

The "Step 6 — Promote `BriefExecutionDriver` marker to body-bearing type
(REVISED v2 — 3-way split)" header at L346 confirms the 3-way split.

The absorption table's v1 column ("6a/6b scaffold-then-fill") is wrong —
the v1 RFC had no 6a/6b at all (it was a single Step 6 per the spec-draft
candidate doc). The absorption table should say:
> Step 6 | (monolithic) | 6a scaffold / 6b helper ring / 6c body promotion | rust-systems RS-7 AMEND

### NIT 4 — DDD's `ReworkOutcome` semantic position is "preserved as follow-up issue #10" but the spec edits table at L271 omits the `## ReworkOutcome` H2 deletion

The spec edits table at L271 says:
> `outcome.md ## OutcomeProcessing` (NEW) | ADD H2 anchoring [...] No `##
> ReworkOutcome` H2 (revised per Cand 5).

This is correct on the action (no new H2). But the SDP-cycle resolution
(Cand 5 v2 position) means `ReworkOutcome` stays `pub(crate)` in
`brief_execution_driver.rs` per L185:
> `ReworkOutcome` + `dispatch_reworks` + `resolve_rework_target` move to
> `brief_execution_driver.rs` (NOT `outcome_processing.rs`). NO new H2
> for `ReworkOutcome`; the enum becomes `pub(crate)`.

The `pub(crate)` visibility is fine (no spec H2 needed). But the enum is
currently `pub` at `daemon.rs:1900`. The move + visibility narrowing
(`pub` → `pub(crate)`) is a breaking change for any external consumer.
Grep shows no test imports `ReworkOutcome`, so this is fine in practice,
but the RFC should state explicitly: "`ReworkOutcome` narrows from `pub`
to `pub(crate)` in the move."

## Council mandate audit — did v2 absorb every BLOCKER?

| Council | BLOCKER | v2 absorption | Verdict |
|---------|---------|---------------|---------|
| Clean-arch | RC-1 (`pub use BriefExecutionDriver::handle_brief` not valid Rust) | Step 6c re-exports the TYPE | ✓ ABSORBED |
| Rust-systems | RS-1 (per-method visibility) | Step 6/7 visibility tables added | ✓ ABSORBED (but see BLOCKER 7 above — table dropped 4 transitive types) |
| Rust-systems | RS-2 (`pub use` facade enumeration) | Step 8 lists 17 symbols | △ ABSORBED but enumeration has BLOCKER 7/8 gaps |
| DDD | BLOCKER 1 (`PreconditionSkip` already has H2 in registry.md) | Discovery corrections section + Cand 3 revised | ✓ ABSORBED |
| DDD | BLOCKER 2 (Cand 8 homonym) | `## OutboxChainTrigger` H2 ADD + `## ChainTriggerEmission` UNCHANGED | △ ABSORBED on H2 name but BLOCKER 3 above (existing H2 prose has stale qnames after Step 5) |
| SOLID | Concern 4 (OCP — preserve `dispatch_on_landing.rs` pattern for `emit_*` fns) | Cand 8 v2 position preserves the existing pattern | ✓ ABSORBED |
| SOLID | Concern A (Cand 3 OPTION B vs OPTION C) | Captain split-resolved to DDD (Registry) | △ PARTIAL — SOLID's mandate to ADD a new H2 is dropped (see BLOCKER 5) |
| SOLID | Concern C (struct field list) | Cand 2 v2 explicit field list per SOLID's proposal | ✓ ABSORBED |
| SOLID | AMEND D (SDP cycle: outcome→dispatch_brief→...→outcome) | Cand 5 v2 routes `dispatch_reworks` to `brief_execution_driver.rs` | ✓ ABSORBED |
| SOLID | AMEND G (roadmap P1 wording) | Softened from "Prerequisite for P2" to "Reduces blast radius" | ✓ ABSORBED |
| Rust-systems | RS-7 AMEND (step 6 3-way split) | Step 6a/6b/6c | ✓ ABSORBED |
| Rust-systems | RS-3/RS-4/RS-5 ACKNOWLEDGE → file issues | Issues #4, #5, #6 in the list | ✓ ABSORBED |
| Clean-arch | RC-9 (verify cleavage step 8 didn't already move emitters) | Step 2 pre-flight verb added (L309) | ✓ ABSORBED |
| Clean-arch | RC-4 (acknowledge RedisTraceReader inline carry-forward) | Inherited bugs item 6 (L506) | ✓ ABSORBED |
| Clean-arch | RC-3 (verify backfill_body_key call chain before placement) | Step 2 call-chain verification verb (L311) | ✓ ABSORBED |
| Clean-arch | RC-2 / DDD CONTEST (materialize_for_brief → workspace.rs) | Cand 1 v2 + Step 0.5 | ✓ ABSORBED |
| Clean-arch / DDD | Cand 9 (target_repo.md vs orchestration.md adapter pattern) | Cand 9 v2: `## RepoResolution` in orchestration.md | ✓ ABSORBED |

**Absorption summary:** All four 1-line BLOCKERs from the council are
mechanically absorbed at the position level. Two BLOCKERs are absorbed
on the H2-name surface but have hidden dependent edits the RFC misses
(BLOCKER 3, BLOCKER 4). SOLID's Cand 3 mandate is partially absorbed
(BLOCKER 5).

## Cleavage RFC contradictions

| RFC v2 clause | Cleavage RFC clause | Verdict |
|---------------|---------------------|---------|
| Step 7 visibility: `DispatchContext` `pub`, `dispatch_brief` `pub` (cites CP-6) | Cleavage L3: "CP-6 pub-widening of `dispatch_brief`/`DispatchContext` formally retracted [...] (P9a-redux, 4-0 RETRACT)" | **DIRECT CONTRADICTION** (BLOCKER 2) |
| Cand 2 struct shape `executor: Arc<dyn Executor>`, `cfg: Arc<DaemonConfig>` | Cleavage CP-8: "Arc-multiplexed ConnectionManager [...] cheap clone of the Arc-multiplexed daemon connection" (L255) — and L1014 names it as load-bearing on per-brief mutable state | No contradiction — RFC v2 preserves CP-8 by keeping `conn` as a call-site parameter |
| `## ChainTriggerEmission` "UNCHANGED" claim (L270) | Cleavage RFC's `## ChainTriggerEmission` is the H2 that landed in cleavage v4. Cleavage RFC L325-386 (spec-side, post-ratification) sets the H2 prose that names `daemon.rs::finalize_shipped_team` | Indirect contradiction (BLOCKER 3) — Step 5 + Step 6b will invalidate the prose claim by moving `finalize_shipped_team` |
| Cand 5 v2: `dispatch_reworks` co-located with `BriefExecutionDriver` | Cleavage RFC §New bounded contexts at L101-122 names `## BriefExecutionDriver` as the per-brief team-orchestration loop owner. Cleavage RFC explicitly listed `dispatch_reworks` as one of the body's "downstream" functions per the cleavage v4 step 8 MIXED offender map | No contradiction — RFC v2 is consistent with cleavage's bounded-context analysis |
| Anti-dead-artifact invariant inheritance | Cleavage RFC L60-113: 9 invariants | RFC v2 L111-116: "Inherited verbatim" — language is fine, but actual compliance has BLOCKER 7/8 gaps |

## Anti-dead-artifact invariant simulation

For each of cleavage's 9 invariants at L60-113, simulate v2's compliance at
each step's merge:

### Invariant #1 — No stub functions left behind by MOVE verbs

Every MOVE verb in v2 deletes the source-site declaration. `daemon.rs` after
each step shrinks; no `pub fn foo() { B::foo() }` aliases proposed.
**STATUS: ✓ Compliant.** Cargo machete enforcement at Step 8 catches any
residual.

### Invariant #2 — No orphan spec H2s after MOVE

`PreconditionSkip` move (Step 1.5) is paired with `registry.md ##
PreconditionSkip` prose update — covered.

`OutcomeProcessing` enum move (Step 4) lands ADD `outcome.md ##
OutcomeProcessing` — covered.

`BriefSequencer` + `BriefExecutionDriver` body moves (Step 6c + Step 7)
land EXTEND `orchestration.md ##` for both H2s — covered.

`materialize_for_brief` move (Step 0.5) lands EXTEND `brief_workspace.md
## BriefWorkspace` prose — covered.

`mint_permit` move (Step 1) lands EXTEND `permits.md ## WorkPermit` —
covered.

`emit_brief_rejected` / `emit_intake_reject` move (Step 2) lands EXTEND
**of a fabricated H2 `## ValidateIntakeFull`** — **NOT compliant** (see
BLOCKER 1, BLOCKER 4).

`resolve_repo_for_brief` family move (Step 3) lands ADD `orchestration.md
## RepoResolution` — covered.

`chain_trigger.rs` cluster move (Step 5) lands ADD `orchestration.md ##
OutboxChainTrigger` — covered. BUT existing `## ChainTriggerEmission` H2
prose is stale after the move (BLOCKER 3) — **NOT fully compliant**.

`RedisIntakeAdapter` H2 prose stale after Step 2 (BLOCKER 4) — **NOT
compliant**.

**STATUS: ✗ FAILS** on Step 2 (BLOCKER 1 + 4) and Step 5 (BLOCKER 3).

### Invariant #3 — No orphan `pub use` re-exports

Step 8 enumerates 17 `pub use` re-exports. BLOCKER 7 above identifies 4
transitive types that may need re-exports (`PreconditionSkip`,
`OutcomeProcessing`, plus 2 uncertain). If any of those is `pub` and not
in the facade, **NOT compliant**.

**STATUS: △ Uncertain — depends on verification of `PreconditionSkip` /
`OutcomeProcessing` transitive usage.**

### Invariant #4 — Every new pub item has a same-PR caller

`BriefSequencer` (Step 7) — `bin/orchestratord.rs` is the caller via
facade re-export. Same PR. ✓

`BriefExecutionDriver` (Step 6c) — `dispatch_brief` constructs it.
`captain_accept_resumes_role_chain_test.rs` is a cross-crate consumer.
Same PR. ✓

`OutcomeProcessing` (Step 4) — `process_outcomes` consumes it. Same PR. ✓

`## RepoResolution`, `## OutboxChainTrigger`, `## OutcomeProcessing` H2s
— each anchors a `pub` item in the same PR. ✓ (assuming the anchors
resolve correctly; BLOCKER 1 means the `## ValidateIntakeFull`
"extension" anchor does not.)

**STATUS: ✓ Compliant** *except* the fabricated H2 case.

### Invariant #5 — Every new spec H2 has a same-PR anchor

`## OutboxChainTrigger` — anchors `chain_trigger.rs` module. Module-level
anchor? Or a `pub` item inside? The RFC says "SpecConcept { path:
"orchestration.md", section: "OutboxChainTrigger" }" anchor. The anchor
must resolve to a `pub` item per `specs/dialect.md`. The verb block at
L341 doesn't enumerate which `pub` item anchors the H2 (the marker-struct
pattern would require `pub struct OutboxChainTrigger;` in `chain_trigger.rs`,
but the RFC does not propose this). **Possibly NOT compliant** — needs
explicit anchor item identification.

`## RepoResolution` — same concern. The "Anchor: `SpecConcept { path:
"orchestration.md", section: "RepoResolution" }`" line at L321 says the
SPEC anchor is the H2; what's the H2's qname anchor (the `pub` item the
H2 anchors)? Not specified. **Possibly NOT compliant.**

`## OutcomeProcessing` — anchor specified at L333: `Cfdb { qname:
"orchestrator_runtime::outcome_processing::OutcomeProcessing" }`. ✓

**STATUS: △ MIXED — `## OutcomeProcessing` compliant; `## OutboxChainTrigger`
and `## RepoResolution` need explicit qname anchors.**

### Invariant #6 — Every CREATE verb cites the spec section that mandates it

Per CLAUDE.md ### Spec-cited verbs, every verb in issue_body must cite a
spec section.

Step 0.5: MOVE `materialize_for_brief` (per `brief_workspace.md ##
BriefWorkspace`) — covered.

Step 1.5: MOVE precondition cluster (per `registry.md ## PreconditionSkip`)
— covered.

Step 2: MOVE `emit_brief_rejected`, `emit_intake_reject` (per
`intake_validation.md ## ValidateIntakeFull` — FABRICATED, BLOCKER 1).
MOVE `backfill_body_key` (per `intake_validation.md ## ValidateIntakeFull`
— FABRICATED). **NOT compliant**.

Step 3: CREATE `repo_resolution.rs` + MOVE 3 fns (per
`orchestration.md ## RepoResolution` — NEW H2 added in same step,
cleavage P13a precedent cited). ✓

Step 4: CREATE `outcome_processing.rs` + MOVE 3 items (per `outcome.md ##
OutcomeProcessing` — NEW H2 added in same step). ✓

Step 5: CREATE `chain_trigger.rs` + MOVE 5 fns (per `orchestration.md ##
OutboxChainTrigger` — NEW H2 added in same step). ✓

Step 6a/6b/6c: CREATE `brief_execution_driver.rs` + MOVE many items (per
`orchestration.md ## BriefExecutionDriver` — existing H2 from cleavage).
✓

Step 7: CREATE `brief_sequencer.rs` (per `orchestration.md ##
BriefSequencer` — existing H2). ✓

Step 8: thin facade collapse — no new verbs, just `pub use` enumeration.
Behavior anchor `daemon_facade_imports_through_promoted_modules` cited as
a test anchor (L479). ✓

**STATUS: ✗ FAILS on Step 2 (BLOCKER 1).**

### Invariant #7 — Every removed concept is removed everywhere

After Step 5 + Step 6b, `daemon.rs::finalize_shipped_team` no longer
exists at that qname (it's in `brief_execution_driver.rs`).
`orchestration.md:320-323` cites `daemon.rs::finalize_shipped_team` —
this prose becomes stale (BLOCKER 3). **NOT compliant.**

After Step 2, `daemon::emit_intake_reject` and `daemon::emit_brief_rejected`
qnames cease to exist at `daemon.rs` (move to `intake_validation.rs`).
`intake_validation.md:185` cites the OLD qnames in `## RedisIntakeAdapter`
prose — stale (BLOCKER 4). **NOT compliant.**

After Step 1.5, `daemon::PreconditionSkip` qname moves to
`precondition::PreconditionSkip`. `registry.md ## PreconditionSkip`
update is in the RFC verbs. ✓

After Step 6c, `daemon::handle_brief` qname moves to
`brief_execution_driver::BriefExecutionDriver::handle_brief`.
`orchestration.md ## BriefExecutionDriver` prose updated per Step 6a
verbs. ✓ — but `terminal_failed_verdict_parity_test.rs` (per
rust-systems' independent test discovery) at line 2 has a doc-comment:
> `daemon::handle_brief` on...

This is a non-anchored doc-comment cite. After Step 6c, it's stale. The
RFC must verify all doc-comment cites of `daemon::*` qnames are updated.

**STATUS: ✗ FAILS** on Step 2, Step 5, possibly Step 6c (test
doc-comments).

### Invariant #8 — No alive-but-deferred cfdb violators in touched files

Step 5 touches `chain_trigger.rs` (new file). New code, no pre-existing
violators. ✓

Step 6b touches `brief_execution_driver.rs` (new file). Inherits
`overrides_from_messages` `.expect()` panic (per issue #5 filed). The
"Inherited bugs" section explicitly defers this (L506). The invariant
says "steps that touch a file MUST clean every redis_io / redis::cmd /
podman / direct-Redis violation." The `.expect()` panic is NOT one of
those categories — it's a unwrap, not a cfdb-rule violation. ✓

Step 7 touches `brief_sequencer.rs` (new file). Inherits Arc-clone-in-loop
pattern (issue #6). Same exemption — not a cfdb-rule violation. ✓

**STATUS: ✓ Compliant.**

### Invariant #9 — Deferred items track to filed issues, not "follow-up RFCs"

10 issues listed at L62-72 (BLOCKER 6 — count inconsistency, but the items
exist). Each has a concrete forge-title text. No "in a future RFC" language.

**STATUS: ✓ Compliant** (modulo BLOCKER 6 count fix).

### Summary of invariant compliance

| Invariant | Status |
|-----------|--------|
| #1 — No stub functions | ✓ |
| #2 — No orphan spec H2s | ✗ (BLOCKER 1, 3, 4) |
| #3 — No orphan `pub use` | △ (BLOCKER 7) |
| #4 — Every new pub has a same-PR caller | ✓ |
| #5 — Every new H2 has a same-PR anchor | △ (FIX 5 for OutboxChainTrigger, RepoResolution) |
| #6 — Every CREATE verb cites spec section | ✗ (BLOCKER 1) |
| #7 — Every removed concept removed everywhere | ✗ (BLOCKER 3, 4) |
| #8 — No alive-but-deferred cfdb violators | ✓ |
| #9 — Deferred items track to filed issues | ✓ (modulo NIT count) |

**5 of 9 invariants pass cleanly. 3 fail outright (#2, #6, #7). 2 marginal
(#3, #5).**

## Issues-to-file completeness — every "deferred to follow-up" tracks a concrete issue

Per RFC v2 L60-72, 10 issues are enumerated. Verify each has concrete
forge-title text:

1. ✓ `feat(brief-execution-driver): event-driven settled barrier` —
   concrete, cites audit F6.
2. ✓ `refactor(lifecycle-driver): close_team_brief consolidation` —
   concrete, cites cleavage L494-503.
3. ✓ `feat(spawner): marker-struct promotion (spawner.rs)` — concrete.
4. ✓ `refactor(brief-execution-driver): decompose handle_brief cognitive-35
   monolith` — concrete, cites ra-query finding L2159.
5. ✓ `fix(brief-execution-driver): remove .expect() in overrides_from_messages
   loop` — concrete, cites `daemon.rs:1053`.
6. ✓ `perf(brief-sequencer): evaluate Arc::clone fan-out in outer XREAD loop`
   — concrete, cites L893-898.
7. ✓ `refactor(brief-sequencer): sub-split XREAD intake loop from dispatch
   coordinator` — concrete, cites SOLID E.
8. ✓ `refactor(daemon): public-path migration to module-named imports` —
   concrete, cites DDD #4.
9. ✓ `refactor(brief-execution-driver): RedisTraceReader port threading` —
   concrete, cites clean-arch #4 + daemon.rs:2277, 2606.
10. ✓ `refactor(brief-retry-budget): ReworkOutcome semantic promotion` —
    concrete, cites DDD AMEND 1.

**Result: all 10 issues have concrete forge-title text.** ✓ Invariant #9
compliant on content. NIT 4 count discrepancy is the only issue here.

## Final adversarial verdict

The RFC v2 cannot be ratified as-is. 9 BLOCKERs reduce to three structural
defect classes:

**Class A — Fabricated spec anchor (BLOCKER 1, 4, 5; FIX 5):** The RFC
cites `intake_validation.md ## ValidateIntakeFull` as if it were a live H2;
it is not. The cleavage CP-5 ratification deliberately kept the gate
chain's entry point as `pub(crate)` prose-only. The RFC's Step 2 verb
block + spec edit table cannot be authored against this H2. The discovery
doc shares this defect and must be corrected alongside the RFC.

**Class B — Predecessor retraction not absorbed (BLOCKER 2; FIX 7):** RFC
v2 cites the RETRACTED CP-6 as a live ratification, widening
`DispatchContext` and `dispatch_brief` to `pub` against the P9a-redux 4-0
unanimous retraction.

**Class C — Internal inconsistency across landing steps (BLOCKER 3, 6, 7,
8, 9; FIX 1-6; NIT 1-4):** Multiple steps and tables disagree on what
each verb actually does (Step 4 vs Step 6b on `format_failure_detail`),
what H2s are touched (`## ChainTriggerEmission` "UNCHANGED" claim
contradicted by Step 5 + Step 6b's qname moves), and what symbols are
re-exported (Step 8 facade enumeration omits `PreconditionSkip` and
`OutcomeProcessing`).

These three classes cannot be resolved by a council r2 deliberation — they
require Captain re-authoring of RFC v2 sections before any further
council pass adds value. Council r2 should not be convened until the
Captain produces v3 with at least the 9 BLOCKERs and 7 FIXes resolved.

The discovery doc requires re-authoring in parallel. The discovery
corrections section in RFC v2 addresses only one of four discovery defects;
the discovery itself must absorb the others.

This audit is the dry-run pass that RFC v1 + council r1 failed to catch.
The same-day cycle exceeded the careful-review budget; v3 should be
authored on 2026-05-27 with no schedule pressure.
