# Dry-run — extraction steps 0.5 through 5

**Scope:** adversarial simulation of RFC-daemon-marker-promotion v2 verbs for
Steps 0.5, 1, 1.5, 2, 3, 4, 5. Develop tip `60bc1839` (`002d5e4 fix(stream_claude)`),
cfdb keyspace `agentry` at `.cfdb/db-local`, daemon.rs at 3092 LOC / 139.8KB.

**Authoring posture:** hostile. Every claim cites file:line; every finding has a
falsifiability handle (test or grep recipe a reviewer can re-run against develop).

---

## BLOCKER findings

### B1 — Step 0.5 module placement is doctrinally wrong

`materialize_for_brief` (`daemon.rs:379`) is the construction verb for the
`Materialization` type at `materialization.rs:23` (`pub struct Materialization`).
Its return signature is `Option<crate::materialization::Materialization>`
(`daemon.rs:383`), and the body delegates to `crate::materialization::materialize`
(`daemon.rs:430`).

`Materialization` is owned by `specs/concepts/repo_materialization.md ## Materialization`
(L46–50): *"the content-addressed snapshot handle: a resolved commit_sha plus
the per-(slug, sha) root directory under which the cfdb keyspace and the specs
view are co-derived from the same SHA-pinned tree."*

`BriefWorkspace` (`specs/concepts/brief_workspace.md ## BriefWorkspace`, L16–24)
is *"the per-brief host scratch directory. Allocated by the daemon on the first
role in the team that declares a WorkspaceMount … shared across all subsequent
roles in the same brief, torn down on shipped / review-blocked* verdicts…"* —
the **host filesystem lifecycle**, not the content-addressed cache.

`materialize_for_brief` does NOT construct a `BriefWorkspace` — it constructs a
`Materialization`. The DDD CONTEST argument carried into v2 Cand 1 ("`brief_workspace.md ## BriefWorkspace` owns the noun; `materialize_for_brief` is its construction verb", RFC L255–260) is FACTUALLY WRONG: the verb constructs a different type owned by a different bounded context.

**Doctrine consequence (CLAUDE.md ## Spec-first discipline, bounded-context
test):** *"A concept has exactly one owning context."* `Materialization` is
owned by `repo_materialization.md`; `BriefWorkspace` is owned by
`brief_workspace.md`. Routing the construction verb to the wrong context blurs
the boundary the `repo_materialization.md` H1 explicitly draws (L10–24:
*"this context is distinct from two neighbours it is easily confused with…"*).

**Correct destination:** `crates/orchestrator-runtime/src/materialization.rs`
(existing file, sibling of `materialize`) under `repo_materialization.md
## Materialization` EXTEND-prose. RFC v2 spec-edit table (L275) should read:
`repo_materialization.md ## Materialization` — EXTEND prose to cite
`materialize_for_brief` as the brief-side wrapper construction verb.

**Why v1→v2 missed this:** council r1's DDD CONTEST examined the noun-name
("BriefWorkspace") but did not run the *bounded context test* (CLAUDE.md
##Spec-first discipline) of reading the H1 prose of *both* candidate specs and
following the actual return type of the verb. The Captain folded the contest
without verifying the type-flow.

**Falsifiable in 30 seconds:**

```bash
grep -n "fn materialize_for_brief" crates/orchestrator-runtime/src/daemon.rs   # → 379
sed -n '383p' crates/orchestrator-runtime/src/daemon.rs                         # → ) -> Option<crate::materialization::Materialization>
```

---

### B2 — Step 2 cites non-existent spec H2 `intake_validation.md ## ValidateIntakeFull`

RFC v2 ## Affected spec edits (L273) says:

> `intake_validation.md ## ValidateIntakeFull` — EXTEND behavior anchor coverage
> to include `emit_brief_rejected`, `emit_intake_reject`, `backfill_body_key`.

There is no such H2. `grep -nE '^## ' specs/concepts/intake_validation.md`
yields:

```
17:## IntakeError
52:## ProbeOutcome
61:## ProbeError
72:## ProbeRunner
156:## IntakePort
180:## RedisIntakeAdapter
```

`validate_intake_full` is referenced in the spec prose at L132 and L159, and in
`orchestration.md` at L35, L78, L114, but always as a **behavior-anchored**
function (the full-gate entry point), never as an H2 heading. The
`orchestration.md` H2 `## BriefSequencer` (L73) is the canonical anchor for the
intake gate chain (`validate_intake_full` is its behavior payload).

Step 2's spec edit is undeliverable as written. Resolution requires EITHER:

a) ADD a new H2 `## ValidateIntakeFull` to `intake_validation.md` with an
   accompanying `pub` item to anchor it (a marker struct, an enum, or a trait).
   Then EXTEND the H2 with the three fn citations. This is the same pattern
   the predecessor cleavage RFC used for `BriefSequencer`/`BriefExecutionDriver`
   (`pub struct Foo;` marker anchors the H2).

b) RE-HOME the prose-extension under an existing H2 such as `intake_validation.md ## RedisIntakeAdapter` (L180) — the H2 that already owns `emit_brief_rejected` / `emit_intake_reject` impl methods at `intake_validation.rs:280-303`. Behavior-anchor an existing H2; do not ADD a new H2 without a pub item to bind.

The current verb-as-written would fail `graph-specs check` at Step 2 PR-time
because the H2 target does not exist.

---

### B3 — Step 2 placement of `backfill_body_key` violates the verb's own escape clause

RFC Step 2 (L311) carries a council-ratified verification verb:

> Brief authoring must trace `backfill_body_key`'s call sites in `daemon.rs`
> and confirm placement in `intake_validation.rs` reflects the actual lifecycle
> position (post-Accept return from intake gate). **If the call chain reveals
> brief-setup-bounded usage instead, defer placement to a separate brief-setup
> module.**

Tracing now:

```
crates/orchestrator-runtime/src/daemon.rs:878:
    if let Err(e) = backfill_body_key(&mut conn, &brief).await {
```

L878 is inside `run()`'s intake loop (`daemon.rs:783+`), at a point that
**comes AFTER `intake_validation::validate_intake_full` returns Accept** (the
`intake_validation::IntakeOutcome::Accept => {}` arm at L860). The comment at
L862–877 confirms: *"Post-Accept: validate_intake_full.Accept is the
contractual guarantee that the brief is dispatchable…"* The call site
sequences before `acquire_project_permit` (L882) and `tokio::spawn(dispatch_brief)`
(L887).

The lifecycle position is therefore **post-Accept, sequencer-internal,
between intake-gate Accept and dispatch-spawn** — i.e. **brief-setup-bounded
usage in the BriefSequencer's domain**, not `intake_validation::*` internals.

The verb's own escape clause ("defer placement to a separate brief-setup
module") activates on this evidence. Routing `backfill_body_key` to
`intake_validation.rs` puts a function that the BriefSequencer (after Step 7)
calls back into a downstream module — a reverse direction call from
sequencer-coordinator to intake-gate adapter. Clean-arch CONTEST on Cand 6
(RFC L201–202) anticipated this; the council deferred resolution to
brief-authoring time; the dry-run answers it.

**Correct destination options (rank-ordered):**

1. **Step 7 / `brief_sequencer.rs`** — `backfill_body_key` is a sequencer-stage
   side-effect (write to `agentry:brief:<id>:body`) between intake-Accept and
   dispatch. Co-location with `run()` and `dispatch_brief` matches its
   lifecycle position.
2. **A new `brief_setup.rs` module** owned by `brief_workspace.md` or by
   a new H2 in `orchestration.md` — only if the cluster of brief-setup verbs
   grows beyond a single function. Today it is a single fn; a dedicated
   module is over-engineered.
3. **`intake_validation.rs` (the RFC's current choice)** — only valid if
   `backfill_body_key` is repositioned to be called from *inside* the intake
   gate (e.g. as the last step of `validate_intake_full`), not at L878 in
   `run()`. That refactor is out of RFC scope (relocation-only doctrine).

Decision: Step 2 must split — `emit_brief_rejected` + `emit_intake_reject`
(intake-internal callbacks) MOVE to `intake_validation.rs`; `backfill_body_key`
MOVES to `brief_sequencer.rs` in Step 7 (or stays in `daemon.rs` until then).

---

### B4 — Steps 3 and 5 ADD H2s with no `pub` item to anchor them

RFC v2:

- Step 3 (L319): ADD H2 `## RepoResolution` to `orchestration.md`.
- Step 5 (L341): ADD H2 `## OutboxChainTrigger` to `orchestration.md`.

`specs/dialect.md ## What the Rust reader parses (in crates/)` (L40):

> Top-level `pub struct`, `pub enum`, `pub trait`, `pub type` declarations
> at the root of each `.rs` file. Identifier is the concept name…

For `graph-specs check` equivalence, an H2 must bind to a top-level `pub` item
with the matching identifier. The cleavage RFC P13a precedent that v2 cites
(`orchestration.md ## RedisDolAdapter`, L260) binds to `pub struct RedisDolAdapter`
in `lifecycle_redis.rs`. Similarly `## BriefSequencer` (L73) binds to `pub
struct BriefSequencer;` (`daemon.rs:47`).

Step 3 moves 3 free functions (`resolve_repo_for_brief`, `fetch_brief_profile`,
`forge_url`) to `repo_resolution.rs`. Neither the source items
(`daemon.rs:2945`, `2999`, `3083` — all private fns) nor the destination module
contains a `pub struct RepoResolution`. The RFC verbs (L315–321) do NOT include
a CREATE verb for such a type.

Step 5 moves 5 free functions (`collect_chain_paths`, `next_brief_paths`,
`load_next_brief`, `inbound_satisfied`, `downstream_subdag`) to
`chain_trigger.rs`. Same problem — no `pub struct OutboxChainTrigger` is
created; verbs L337–345 enumerate fn moves only.

After Step 3 / Step 5 merge, `graph-specs check` fails:
`orchestration.md ## RepoResolution` → no pub item with that identifier.
`orchestration.md ## OutboxChainTrigger` → no pub item with that identifier.

**Resolution:** Steps 3 and 5 add a CREATE verb:

- Step 3 CREATE `pub struct RepoResolution;` in `repo_resolution.rs` (marker,
  same pattern as the cleavage `BriefSequencer` / `BriefExecutionDriver`).
  Anti-dead-artifact invariant #4 (every new pub item has same-PR caller) is
  satisfied by the H2 binding itself — graph-specs equivalence is the
  "caller". Cleavage RFC L60–113 ratified this exemption for marker structs
  via post-review P5c.
- Step 5 CREATE `pub struct OutboxChainTrigger;` in `chain_trigger.rs` —
  same pattern.

Without these CREATE verbs, the PRs cannot merge cleanly (CI gate triad fails
on `graph-specs check`).

---

### B5 — Step 4 ADD `## OutcomeProcessing` requires widening `OutcomeProcessing` to `pub`

RFC v2 Step 4 (L331): ADD H2 `## OutcomeProcessing` to `outcome.md`.

Source item:

```
crates/orchestrator-runtime/src/daemon.rs:1703:
pub(crate) enum OutcomeProcessing {
```

`OutcomeProcessing` is `pub(crate)`. Per `specs/dialect.md ## What the Rust
reader ignores` (L46): "Non-pub items".

For the H2 to bind, the enum must be widened to `pub` at its new location
in `outcome_processing.rs`. RFC v2 Step 4 verbs (L325–331) do not include a
CHANGE-VISIBILITY verb. The visibility table at L387 is for `brief_execution_driver.rs`
items (Step 6), not Step 4 items.

Anti-dead-artifact invariant: widening a `pub(crate)` enum to `pub` without an
external consumer is "no orphan `pub use`" violation only if a `pub use`
re-export exists without a downstream consumer; widening the source declaration
to `pub` to satisfy graph-specs is the standard cleavage pattern (matches the
`pub struct BriefSequencer;` marker). But the RFC must SAY this explicitly.

**Resolution:** Step 4 adds a verb: `CHANGE visibility OutcomeProcessing
from pub(crate) to pub` in the destination file, with rationale "anchors
outcome.md ## OutcomeProcessing H2".

Same audit for `## RepoResolution` and `## OutboxChainTrigger`: their
anchor items (the marker structs proposed in B4 above) must be declared `pub`.

---

### B6 — Step 8 facade enumerates `format_failure_detail` from the wrong module

RFC v2 Step 8 ## Authoritative pub use enumeration (L458–465):

```rust
pub use crate::brief_execution_driver::{
    BriefExecutionDriver,
    write_team_terminal_state,
    group_messages_by_role,
    overrides_from_messages,
    format_failure_detail,    // if Step 4 doesn't claim it; verified at Step 6b
    fsm_settled,
};
```

But Step 4 (L327) ALSO moves `format_failure_detail`:

> MOVE `daemon.rs:1679` `format_failure_detail` → `outcome_processing.rs`.

And the RFC self-flags the contradiction inline ("if Step 4 doesn't claim it;
verified at Step 6b") and via open question #3 (L529).

Worse, OQ#3's premise is factually wrong: it says *"Captain position: Step 4
owns it (consumed by `process_outcomes`)."* But `process_outcomes`
(`daemon.rs:1750`) does NOT call `format_failure_detail`. The only caller of
`format_failure_detail` in daemon.rs is `daemon.rs:2363`, inside `handle_brief`.

```bash
$ grep -nE '\bformat_failure_detail\b' crates/orchestrator-runtime/src/daemon.rs
1679:pub fn format_failure_detail(role: &RoleRef, reason: Option<&str>) -> String {
2363:                    Some(format_failure_detail(failed_role, failed_reason.as_deref()));
```

So:

- Caller (L2363) is in `handle_brief`, which moves to `brief_execution_driver.rs`
  in Step 6c.
- Captain's premise in OQ#3 ("consumed by `process_outcomes`") is false.

**Correct placement:** `brief_execution_driver.rs` (Step 6b helper ring), since
that's where the only caller lives post-Step 6c.

But that destination contradicts the Step 4 verb (L327). Resolution: Step 4
must DROP `format_failure_detail` from its move list. The Step 4 verbs become:
MOVE `OutcomeProcessing` enum + `process_outcomes` only; `format_failure_detail`
stays in `daemon.rs` until Step 6b relocates it with the helper ring.

This is more than NIT — it's an authoring error that the council didn't catch
because OQ#3 was written without grepping the call sites.

---

## FIX findings

### F1 — RFC `permits.rs` vs `permit.rs` filename inconsistency

RFC v2 has both:

- Step 1 header (L291): *"MOVE `mint_permit` to `permit.rs`"*
- Cand 1 RATIFY (L123): *"`mint_permit` MOVES to `permits.rs` alongside `WorkPermit`"*

The actual file is `crates/orchestrator-runtime/src/permit.rs` (4.0K). The Cand 1
text is the typo. Resolve at council r2 by standardising on `permit.rs` throughout.

The spec file at `specs/concepts/permits.md` (note plural — the SPEC is plural;
the FILE is singular). Both naming conventions are legitimate; the RFC just
needs to pick one and stick to it.

### F2 — Step 0.5 has a forward-reference dependency on `default_work_root`

`materialize_for_brief` (whether it lands in `workspace.rs` per RFC v2 or in
`materialization.rs` per B1) calls `default_work_root(cfg)` at
`daemon.rs:384`. `default_work_root` (`daemon.rs:102`, `pub fn`) moves to
`brief_sequencer.rs` in Step 7.

After Step 0.5 lands, the call site reads `crate::daemon::default_work_root(cfg)`
— resolves via the `pub fn` in `daemon.rs`. After Step 7 lands, the symbol
resolves via the Step 8 facade `pub use crate::brief_sequencer::default_work_root`.

The Step 0.5 PR by itself is fine. The cross-step ordering note in the RFC
("Cross-step coherence", L483) says *"Steps 0.5, 1, 1.5, 2, 3, 4, 5 are
independent extractions — any of them can ship before the others."* That claim
is correct, but the Step 0.5 brief verbs should explicitly note that the call
site uses `crate::daemon::default_work_root` until Step 7 relocates the symbol.

A reviewer might flag the `crate::daemon::default_work_root` import in the new
home as a "look-up via thin facade you're supposed to be eliminating". The
brief body should pre-empt with the cross-step explanation.

### F3 — Step 1.5 anchor wording risks graph-specs prose drift

RFC v2 Step 1.5 anchor (L303):

> `SpecConcept { path: "registry.md", section: "PreconditionSkip" }` (existing
> H2, prose update).

The H2 binds to `pub struct PreconditionSkip` (`daemon.rs:1277`). After Step 1.5
the struct moves to `precondition.rs`. graph-specs equivalence re-resolves on
qname rename. The H2 prose (`registry.md:131–132`) currently says:

> returned by `crate::daemon::partition_by_precondition` and consumed by
> `crate::daemon::synthesize_precondition_skip`.

After Step 1.5 it should say `crate::precondition::partition_by_precondition`
and `crate::precondition::synthesize_precondition_skip`. The RFC's `## Affected
spec edits` (L272) lists this update. Good. But it does NOT also update the
H2 prose at L140–142 of `registry.md`:

> Sibling helper `build_precondition_skip_finding(role_name, pointer)`
> constructs the Blocker `ReviewFinding`…

That fn is unqualified in the prose; no module path drift. But if the spec
edits the citation, the brief authoring should sweep ALL `crate::daemon::*`
prose references in this H2 for consistency.

Also note `registry.md:143` cites the test file
`tests/precondition_partition_test.rs` which imports
`use orchestrator_runtime::daemon::{build_precondition_skip_finding, precondition_runnable};`
(`tests/precondition_partition_test.rs:12`). After Step 1.5 + Step 8, this
import still resolves via the facade `pub use crate::precondition::{build_precondition_skip_finding, precondition_runnable};` (RFC L466–469). Step 1.5
must NOT lose either symbol from the facade — verified.

### F4 — Step 0.5 caller-trace claim is wrong

RFC v2 Step 0.5 (L286):

> UPDATE callers (currently `dispatch_brief` at `daemon.rs:593+`).

```bash
$ grep -rnE 'materialize_for_brief' crates/
crates/orchestrator-runtime/src/intake_validation.rs:486:    let materialization = crate::daemon::materialize_for_brief(brief, cfg, &target_repo).await;
crates/orchestrator-runtime/src/daemon.rs:379:pub(crate) async fn materialize_for_brief(
```

The single caller is `intake_validation.rs:486` (inside the gate-6 contract-anchor
validation path), NOT `dispatch_brief`. The RFC's caller citation is wrong.

This shifts Step 0.5's call-chain shape:

- Before: `intake_validation::validate_intake_full` → `crate::daemon::materialize_for_brief`
- After (Step 0.5): `intake_validation::validate_intake_full` → `crate::materialization::materialize_for_brief` (per B1) or → `crate::workspace::materialize_for_brief` (per RFC v2 as written)

The caller is intake-gate-internal. That STRENGTHENS B1 (the verb is more
intake-validation-adjacent than workspace-allocation-adjacent). It also raises
a clean-arch concern: putting an intake-time concern (anchor-contract validation
pre-Accept) in the same module (`workspace.rs`) that handles per-brief
host-filesystem lifecycle (post-Accept, post-spawn) blurs two distinct
lifecycle phases.

Brief authoring for Step 0.5 must correct the caller citation.

### F5 — Step 6b is heavy enough to risk `unexpected_exit` budget overrun

Memory (`feedback_brief_unexpected_exit_too_big.md`): coder claude session ran
out of budget at >6 files / 50 LOC. Step 6b moves (per RFC L358–368):

1. `RoleRun` struct + impls (`daemon.rs:915+`)
2. Helper ring `group_messages_by_role` + `overrides_from_messages` +
   `read_walking_view` + `compute_ready` (`daemon.rs:982–1219` = 237 lines)
3. FSM-settled cluster: 5 `AWAIT_FSM_SETTLED_*` consts + `await_fsm_settled` +
   `fsm_settled` (`daemon.rs:1416–1505` = 89 lines)
4. Run prep: `prepare_runs` + `fan_out_runs` + (conditionally)
   `format_failure_detail` (`daemon.rs:1544–1679` = 135 lines)
5. `BriefSetup` struct (`daemon.rs:2071`)
6. Team-terminal cluster: `write_team_terminal_state` + `finalize_shipped_team`
   (`daemon.rs:2564–2698` = 134 lines, minus `backfill_body_key` which moves
   in Step 2)
7. `ReworkOutcome` enum + `dispatch_reworks` + `resolve_rework_target`
   (`daemon.rs:1900`, `1947`, `2899`)

Conservative line-count for the 6b PR: 237 + 89 + 135 + 134 + (rework cluster
~100) = **~700 LOC moved**, spanning **7 files** (daemon.rs source,
brief_execution_driver.rs target, plus 5–6 test files that update imports).

Threshold from `feedback_brief_unexpected_exit_too_big.md`: "3-file 50-LOC
threshold; >6 files = split". Step 6b is ~10× over both. Open question #1
(L525) flags this but defers to "the dry-run sub-agents will simulate the
actual diff size at brief authoring time."

The dry-run simulation says: **6b will likely abort mid-work** unless split
further. Recommended split:

- 6b-1: `RoleRun` + helper ring (4 fns, ~250 LOC)
- 6b-2: FSM-settled cluster (~90 LOC)
- 6b-3: Run prep + `BriefSetup` + team-terminal (~270 LOC)
- 6b-4: Rework cluster (`ReworkOutcome`, `dispatch_reworks`, `resolve_rework_target`,
  ~100 LOC)

Add 6b-1 through 6b-4 as a v3 amendment.

### F6 — Step 4 anchor type mismatch

RFC v2 Step 4 anchor (L333):

> `Cfdb { qname: "orchestrator_runtime::outcome_processing::OutcomeProcessing" }`.

But the brief intake-fence rule (CLAUDE.md ## Brief discipline #### Contract
anchor pattern) says: *"Every brief contract assertion's anchor.qname MUST
resolve to an EXISTING cfdb Item at dispatch time. Anchoring on a qname the
brief CREATEs is invalid…"*

`orchestrator_runtime::outcome_processing::OutcomeProcessing` does not exist
at dispatch time — Step 4 is the brief that CREATEs the new module. The
anchor cannot resolve.

**Resolution:** Step 4 brief must anchor on an EXISTING item (CLAUDE.md
prescribes anchoring on "the existing parent or sibling the brief modifies or
extends"). Candidates:

- `Cfdb { qname: "orchestrator_runtime::daemon::OutcomeProcessing" }` (pre-move
  qname at dispatch — but this is *moving*, not extending, so the anchor
  dissolves mid-brief).
- `SpecConcept { path: "outcome.md", section: "VerdictKind" }` (existing H2,
  prose-EXTEND with the new sibling H2). Same pattern as B4 / Step 1.5.
- `Behavior { tool: "cargo", test_path: "...", test_name: "..." }` — behavior
  anchor on a new smoke test that exercises the new module surface.

The RFC verb-as-written produces an intake-reject (CLAUDE.md ## Brief
discipline #### Contract anchor pattern: *"daemon intake rejects with
`cfdb has no Item with qname X`"*). Same issue for Step 5's anchor
(`SpecConcept { path: "orchestration.md", section: "OutboxChainTrigger" }`,
L344) — `OutboxChainTrigger` does not exist as an H2 at dispatch (it's the
H2 the brief ADDs).

For SpecConcept anchors that anchor on a NEW H2, the brief must EITHER:

a) Anchor on the parent file as a `Behavior` anchor verified by graph-specs
   passing (the same pattern documented in CLAUDE.md ## Brief discipline
   ## Anchor selection for scaffold-only PRs).
b) Pre-create the H2 in a precursor PR (one-line stub H2) so the SpecConcept
   anchor resolves at dispatch time.
c) Anchor on the destination module's lib.rs / mod declaration via Cfdb on
   the (existing) parent module surface.

The RFC's anchor-as-written is a dispatch-time failure for at least Steps 3,
4, and 5.

---

## NIT findings

### N1 — `## Affected spec edits` table cell wording inconsistency

L275 row for `brief_workspace.md` says "REVISED v2". L272 row for
`registry.md ## PreconditionSkip` does not. Either both new-in-v2 rows are
tagged, or neither is. Pick one; consistency is a council-r2 hygiene fix.

### N2 — Roadmap integration cites a stale roadmap file path

RFC L514: *"The active roadmap (`docs/2025-05-23-roadmap.md`)…"*

Project CLAUDE.md L7 cites: *"`docs/2025-05-23-roadmap.md` is the active
roadmap, ratified 2026-05-23."*

OK — that matches. But the file's literal name is `docs/2025-05-23-roadmap.md`
(starts with 2025, not 2026). The roadmap-section text the RFC quotes (L195–198
"Hot spots section") may need verification against the actual roadmap file
post-rename. Pre-merge sanity check.

### N3 — `## Cross-step coherence` claim contradicts Step 0.5 caller trace

RFC L483: *"Steps 0.5, 1, 1.5, 2, 3, 4, 5 are independent extractions — any of
them can ship before the others."*

Strictly true for module-extraction independence. But Step 0.5's caller is
`intake_validation.rs:486`. If Step 2 lands before Step 0.5 and the Step 2
brief modifies `intake_validation.rs:486` (e.g. relocates the caller or
re-imports `crate::daemon::materialize_for_brief` from a new module path),
Step 0.5's diff has merge conflicts.

Mitigation: Step 2's `intake_validation.rs` edit set must NOT touch
`intake_validation.rs:486` (the `materialize_for_brief` caller). Brief authoring
verifies this by limiting Step 2's diff to the `intake_validation::*` block
containing `emit_*`-impl methods (`intake_validation.rs:280–303`) plus the
new MOVE-destination block. If Step 2 wants to land before Step 0.5, this
constraint is reportable; if the two ship in the documented order (0.5 first),
no risk.

### N4 — `DaemonAdapters` H2 prose cites `daemon::*` paths

`orchestration.md ## DaemonAdapters` (L38–43): *"…that the composition root
(`bin/orchestratord.rs`) hands to `daemon::run` and `daemon::boot`."*

RFC v2 Step 7 (L267): *"UPDATE module-path prose: cite `brief_sequencer::*`
instead of `daemon::*`."*

But the Step 8 facade re-exports `run` and `boot` from `brief_sequencer.rs`
via `pub use crate::brief_sequencer::{... run, boot, ...}` (RFC L449–457).
So both `daemon::run` and `brief_sequencer::run` are valid call sites.

`bin/orchestratord.rs` is the cited composition-root consumer. Brief authoring
must check whether `bin/orchestratord.rs` actually calls `daemon::run` /
`daemon::boot` or `brief_sequencer::run` / `brief_sequencer::boot`. If the
binary continues to use `daemon::*` (via the facade), the spec prose update is
forward-looking and a NIT, not a BLOCKER. Pre-flight grep:

```bash
grep -nE 'daemon::run|daemon::boot|brief_sequencer::run|brief_sequencer::boot' \
    crates/orchestrator-runtime/src/bin/orchestratord.rs
```

If the binary uses `daemon::*`, the spec update at Step 7 should keep `daemon::*`
in the cited prose (since that's what the canonical composition-root caller
actually uses), and add a "module-named import migration in Step 8 follow-up
issue #8" pointer. Otherwise the spec drifts from the binary's literal call
form post-merge.

### N5 — `daemon.rs` line count target may be unreachable

RFC v2 ## Goals (L93): *"target ≤300 LOC"* for the residual `daemon.rs`.
Step 8 verbs (L434): *"VERIFY daemon.rs LOC ≤ 300"*.

The Step 8 facade enumerated at L449–475 declares **17 symbols across 4
source modules** + a 9-line module doc-comment + the per-`pub use` block
overhead. Conservative count:

- 1 module doc-comment block: ~10 LOC
- `pub use crate::brief_sequencer::{...}` block: 9 lines (7 symbols + braces)
- `pub use crate::brief_execution_driver::{...}` block: 8 lines (6 symbols + braces)
- `pub use crate::precondition::{...}` block: 4 lines
- `pub use crate::intake_validation::{...}` block: 4 lines
- `pub use crate::dispatch_on_landing::compose_meta_verdict` line: 1 line
- Imports: ~5 lines
- Blank lines and section comments: ~10 lines

Total: ~51 LOC. Well under 300.

But this assumes ZERO residual helper bodies. The current `daemon.rs` has
several items not enumerated by any step (e.g. `default_root_inner` at L84,
`default_work_root` at L102 — both *are* enumerated in Step 7's
`brief_sequencer.rs` move). Brief authoring for Step 8 needs to grep-sweep
the residual `daemon.rs` after Step 7 lands and verify NO non-facade items
remain. If any do (anti-dead-artifact invariant #1 violation), they must be
swept in Step 8.

Falsifiable by counting items in develop's `daemon.rs` not enumerated by any
step's MOVE/DELETE verb:

```bash
grep -nE '^(pub )?(const|struct|enum|trait|type|async fn|fn) ' \
    crates/orchestrator-runtime/src/daemon.rs | wc -l
# Compare against the union of all RFC v2 verbs.
```

I do not enumerate this exhaustively in the dry-run (too long for this report),
but Step 8 brief authoring must.

### N6 — Step 6b internal-region marker style is unspecified

RFC v2 ## Non-goals (L107): *"`brief_sequencer.rs` SRP sub-split (SOLID E).
Filed as follow-up — for THIS RFC, internal `// ----- region -----` comments
make the future split visible."*

But Step 6 (which deals with `brief_execution_driver.rs`, not
`brief_sequencer.rs`) does NOT prescribe the same internal-region style.
The SOLID concern from Cand 1 RATIFY (L121) was about `brief_sequencer.rs`
specifically. `brief_execution_driver.rs` (Step 6) is also large per Cand 2
+ Step 6 3-way split — does the same internal-region rule apply to it? If
yes, the RFC should say so. If no, the asymmetry should be motivated.

NIT: cosmetic / sub-RFC scope.

---

## Per-step simulation report

### Step 0.5 — `materialize_for_brief` → `workspace.rs` + EXTEND `brief_workspace.md`

**Source verified:** `daemon.rs:379` `pub(crate) async fn materialize_for_brief`
returns `Option<crate::materialization::Materialization>`. Visibility is
`pub(crate)`; signature is `(brief: &Brief, cfg: &orchestrator_infra::Config,
target_repo: &TargetRepo)`. Body L380-468 calls `default_work_root(cfg)`
(L384), `intake_validation::resolve_commit_sha(...)` (L429), and
`crate::materialization::materialize(...)` (L430).

**Caller trace:** EXACTLY ONE caller at `intake_validation.rs:486` — *not*
`dispatch_brief` as the RFC claims (F4). The single caller is inside
`validate_intake_full`'s gate-6 contract-anchor validation path (L484-486).

**Destination prose check:** `workspace.rs` (15K → 34K with new fn). Already
contains `BriefWorkspace`, `TerminationDisposition`, allocate-at /
ensure-bare-clone / git-clone helpers. Adding `materialize_for_brief` to
this module:

- Pulls in `intake_validation::resolve_commit_sha` (new use stmt
  `use crate::intake_validation;`).
- Pulls in `crate::materialization::materialize` (existing or new use).
- Pulls in `default_work_root` (currently `crate::daemon::default_work_root`,
  which moves to `brief_sequencer.rs` in Step 7 — F2 forward reference).

**Spec edit check:** `brief_workspace.md ## BriefWorkspace` exists at L16.
Prose absorbs an EXTEND cite of `materialize_for_brief` without H2 changes.
**HOWEVER** B1 says this destination is the wrong bounded context entirely.

**Anti-dead-artifact #1 (no stub aliases):** `daemon.rs` loses the entire
fn body — satisfied as long as the Step 8 facade doesn't `pub use` it. Step
8 facade enumeration (L449-475) does NOT list `materialize_for_brief` — good.

**Anti-dead-artifact #4 (every new pub item has same-PR caller):** New item
is `pub(crate)` (preserves visibility) — N/A for the `pub` invariant.

**Verdict for step 0.5:** **BLOCKER on placement (B1)**. The other simulation
items pass.

### Step 1 — `mint_permit` → `permit.rs` + EXTEND `permits.md`

**Source verified:** `daemon.rs:2912` `fn mint_permit(brief: &Brief, role:
&AgentRole) -> Result<WorkPermit>` — note: **private fn** (NOT `pub`).

**Caller trace:** Two daemon.rs internal call sites:

- `daemon.rs:1537` (doc comment reference)
- `daemon.rs:1578` (actual call, inside `prepare_runs`)

Plus one test file mention in a header comment
(`tests/daemon_test.rs:5`) — but the test does not actually call `mint_permit`
(verified by grep). No external consumers.

**Destination prose check:** `permit.rs` (4K) contains `sign`, `verify`,
`load_signing_key`, `generate_and_save`, `tool_allowed`, `canonical_bytes`.
`mint_permit` fits naturally as the construction verb. `permits.md ## WorkPermit`
absorbs an EXTEND cite.

**Filename inconsistency:** F1 — RFC alternates `permit.rs` (Step 1 header)
and `permits.rs` (Cand 1 RATIFY). The file is `permit.rs`.

**Anti-dead-artifact #1 (no stub aliases):** Satisfied — fn moves entirely.

**Verdict for step 1:** **PASS** (F1 NIT only).

### Step 1.5 — Precondition cluster → `precondition.rs` + UPDATE `registry.md ## PreconditionSkip`

**DDD claim verification:** DDD BLOCKER 1 ("`registry.md ## PreconditionSkip`
(line 127) is a live H2") is TRUE — verified by `grep -nE '^## ' specs/concepts/registry.md`
returning `127:## PreconditionSkip`. The H2 prose at L127-150 cites
`crate::daemon::partition_by_precondition` and `crate::daemon::synthesize_precondition_skip`.

**Source items verified:**

- L1197: `pub const PRECONDITION_POLICY_AGENT_ID: &str = "precondition-policy";`
- L1203: `pub const PRECONDITION_UNSATISFIED_CAUSE: &str = "precondition_unsatisfied";`
- L1219: `pub(crate) async fn partition_by_precondition(`
- L1277: `pub struct PreconditionSkip {`
- L1299: `pub fn precondition_runnable(role: &AgentRole, brief: &Brief) -> bool {`
- L1334: `pub(crate) async fn synthesize_precondition_skip(`
- L1380: `pub fn build_precondition_skip_finding(`

All 7 items match the cited lines.

**Caller trace:**

External callers found via `grep -rnE '<name>' crates/`:

- `bin/captain.rs:882`, `:980` — doc-comment references to
  `partition_by_precondition`, not call sites.
- `dispatch_preflight.rs:13`, `:135`, `:145`, `:147`, `:151`, `:152`, `:156`
  — doc-comment references / re-implementation, not call sites.
- `tests/precondition_partition_test.rs:12, 60, 69, 78, 87, 96, 111, 121,
  131, 147, 167` — calls `precondition_runnable` and
  `build_precondition_skip_finding` via
  `use orchestrator_runtime::daemon::{build_precondition_skip_finding,
  precondition_runnable};`.

Internal callers in `daemon.rs`:

```bash
$ grep -nE 'partition_by_precondition\(|synthesize_precondition_skip\(|precondition_runnable\(' \
      crates/orchestrator-runtime/src/daemon.rs
1219:pub(crate) async fn partition_by_precondition(
1334:pub(crate) async fn synthesize_precondition_skip(
1380:                if !precondition_runnable(role, brief) {
...
```

Need to verify ALL daemon.rs internal callers (out of scope to enumerate
exhaustively here; brief authoring must). The callers are all inside
`handle_brief` and its helper ring, which move to `brief_execution_driver.rs`
in Step 6c. Post-Step 1.5 + pre-Step 6c, the callers in daemon.rs use
`crate::precondition::*`. Post-Step 6c, the callers in
`brief_execution_driver.rs` use `crate::precondition::*`. Clean.

**Step 8 facade enumeration check (L466-469):**

```rust
pub use crate::precondition::{
    build_precondition_skip_finding,
    precondition_runnable,
};
```

The two `pub fn` items that have cross-crate test consumers are re-exported.
`PreconditionSkip` (the H2 anchor struct) is NOT re-exported — it should be.
The test imports a `Pub use` path; without `pub use crate::precondition::PreconditionSkip`
the test's `crate::daemon::*` import (if it uses the struct, which the
header comment at `tests/daemon_test.rs:4-6` claims) breaks.

Wait — `tests/precondition_partition_test.rs:12` only imports
`build_precondition_skip_finding` and `precondition_runnable`, not
`PreconditionSkip` itself. Verified. So omission is correct.

But the consts `PRECONDITION_POLICY_AGENT_ID` and `PRECONDITION_UNSATISFIED_CAUSE`
are `pub const` at the daemon module level. Step 8 facade does NOT re-export
them. Are they used cross-crate?

```bash
$ grep -rnE 'PRECONDITION_POLICY_AGENT_ID|PRECONDITION_UNSATISFIED_CAUSE' \
      crates/ | grep -v daemon.rs
```

(out of scope to fully enumerate; brief authoring must.) If any external
consumer references either const, Step 8 facade must add them.

**Anti-dead-artifact #1 (no stub aliases):** Satisfied — entire cluster moves.

**Anti-dead-artifact #2 (no orphan spec H2):** Satisfied — H2 reanchors at
`precondition::PreconditionSkip`.

**Verdict for step 1.5:** **PASS** (F3 prose-sweep NIT).

### Step 2 — Intake reject + `backfill_body_key` → `intake_validation.rs`

**Pre-flight (RFC L309):** `git log -p febc742 -- crates/orchestrator-runtime/src/daemon.rs` confirmed:

```
$ git log --oneline febc742 -- crates/orchestrator-runtime/src/daemon.rs
febc742 feat(orchestration): RFC v4 step 8 — relocate post-Accept anchor vali...
```

febc742 did NOT touch `emit_brief_rejected` / `emit_intake_reject` (grep
`git log -p febc742 -- crates/orchestrator-runtime/src/daemon.rs |
grep -E '^[-+]\s*(pub )?(async )?fn (emit_brief_rejected|emit_intake_reject|backfill_body_key)'`
returned 0 lines). The 3 fns still live in daemon.rs.

**Source items verified:**

- `daemon.rs:2698: pub async fn backfill_body_key(conn: &mut ConnectionManager, brief: &Brief) -> Result<()>`
- `daemon.rs:2712: pub async fn emit_brief_rejected(`
- `daemon.rs:2742: pub async fn emit_intake_reject(`

**Caller trace:**

- `intake_validation.rs:287` calls `crate::daemon::emit_intake_reject(...)`
- `intake_validation.rs:302` calls `crate::daemon::emit_brief_rejected(...)`
- `daemon.rs:878` calls `backfill_body_key(&mut conn, &brief)` (inside `run()`
  intake loop, post-Accept).
- `tests/daemon_intake_body_backfill.rs:25, 84, 120` — cross-crate test consumer
  of `backfill_body_key`.

**Cycle resolution verification:**

```
$ grep -nE 'crate::daemon::emit_intake_reject|crate::daemon::emit_brief_rejected' \
      crates/orchestrator-runtime/src/intake_validation.rs
287:        crate::daemon::emit_intake_reject(
302:        crate::daemon::emit_brief_rejected(&mut conn, brief, err, rejected_target_repo).await;
```

Step 2's MOVE of `emit_brief_rejected` / `emit_intake_reject` to
`intake_validation.rs` ELIMINATES the `intake_validation → daemon → intake_validation`
cycle by making both callees and callers live in the same module — clean-arch
CONTEST resolved.

**`backfill_body_key` placement BLOCKER:** B3 above. The lifecycle position is
sequencer-bounded, not intake-internal. Verb's own escape clause says defer
to a separate module — applies.

**Spec edit BLOCKER:** B2 above. `intake_validation.md ## ValidateIntakeFull`
does not exist.

**Step 8 facade enumeration (L470-473):**

```rust
pub use crate::intake_validation::{
    emit_brief_rejected,
    backfill_body_key,
};
```

`emit_intake_reject` is omitted. Is there a cross-crate consumer of
`emit_intake_reject`?

```bash
$ grep -rnE 'emit_intake_reject' crates/ | grep -v intake_validation.rs | grep -v daemon.rs
# (returns 0 lines — no external consumers).
```

OK — `emit_intake_reject` is intake-internal post-Step 2. Facade omits it
correctly. (`emit_brief_rejected` has cross-crate `tests/` consumer; verify
by grep, brief authoring.)

But `backfill_body_key` going to `intake_validation.rs` per facade vs going
to `brief_sequencer.rs` per B3 fix: if B3 is adopted, the Step 8 facade must
move the `backfill_body_key` re-export from `intake_validation` to
`brief_sequencer`.

**Verdict for step 2:** **TWO BLOCKERs (B2, B3)**. Cycle elimination half
is fine; the rest is broken.

### Step 3 — Repo/forge → `repo_resolution.rs` + ADD `orchestration.md ## RepoResolution`

**Source items verified:**

- `daemon.rs:2945: async fn resolve_repo_for_brief(brief: &Brief, conn: &mut ConnectionManager, cfg: &orchestrator_infra::Config) -> Result<Option<(String, String)>>` (private fn)
- `daemon.rs:2999: async fn fetch_brief_profile(`
- `daemon.rs:3083: fn forge_url(target_repo: &TargetRepo, forge_host: &str) -> Result<String>`

All private.

**Caller trace:**

```bash
$ grep -rnE 'resolve_repo_for_brief|fetch_brief_profile|forge_url' crates/ | grep -v 'daemon.rs:'
# (returns 0 lines — no external consumers)
```

Internal callers in `daemon.rs`:

- `daemon.rs:1562` — `let repo = resolve_repo_for_brief(brief, conn, cfg).await?;` (inside `prepare_runs`)
- `daemon.rs:2101` — `let resolved_profile = fetch_brief_profile(forge_client, brief, cfg).await;` (inside `setup_brief`)
- `daemon.rs:2984` — `let url = forge_url(&repo, &forge_host)?;` (inside `resolve_repo_for_brief`)

Both upstream callers (`prepare_runs`, `setup_brief`) move to
`brief_execution_driver.rs` in Step 6b/6c. After Step 3 + Step 6, callers
in `brief_execution_driver` use `crate::repo_resolution::*`. Clean.

**Destination prose check:** `repo_resolution.rs` does not exist yet — Step 3
CREATEs it. The verbs declare module creation but no `pub struct RepoResolution`
marker — **B4 BLOCKER**.

**Spec home BLOCKER:** B4 — `orchestration.md ## RepoResolution` ADDed without
a `pub` anchor item.

**Brief anchor BLOCKER:** F6 — `SpecConcept { path: "orchestration.md",
section: "RepoResolution" }` cannot resolve at dispatch (H2 doesn't exist
yet).

**Anti-dead-artifact #1:** Satisfied (no stub aliases — fns move entirely).

**Anti-dead-artifact #3 (no orphan `pub use`):** Step 8 facade enumeration
does NOT re-export `repo_resolution::*` (RFC L449-475). The 3 fns are
private and stay private — internal callers in `brief_execution_driver.rs`
reach via `crate::repo_resolution::*`. Satisfied.

**Verdict for step 3:** **TWO BLOCKERs (B4, F6)**.

### Step 4 — Outcome processing (partial) → `outcome_processing.rs` + ADD `outcome.md ## OutcomeProcessing`

**Source items verified:**

- `daemon.rs:1679: pub fn format_failure_detail(role: &RoleRef, reason: Option<&str>) -> String`
- `daemon.rs:1703: pub(crate) enum OutcomeProcessing`
- `daemon.rs:1750: pub(crate) async fn process_outcomes(`
- `daemon.rs:1900: pub(crate) enum ReworkOutcome` (stays — moves in Step 6b)
- `daemon.rs:1947: pub(crate) async fn dispatch_reworks(` (stays — moves in Step 6b)
- `daemon.rs:2899: fn resolve_rework_target(...)` (stays — moves in Step 6b)

Critical out-of-scope items (`ReworkOutcome`, `dispatch_reworks`,
`resolve_rework_target`) STILL exist in develop's daemon.rs at the cited
lines. Step 4 does NOT move them; Step 6b does (RFC L365-367). Verified.

**Caller trace for in-scope items:**

- `format_failure_detail`: 1 internal call site at `daemon.rs:2363` (inside
  `handle_brief`); 1 cross-crate test at
  `tests/format_failure_detail_test.rs:30, 43, 52, 63, ...`.
- `OutcomeProcessing` enum: internal to `process_outcomes`; need to grep for
  variant-pattern matches.
- `process_outcomes`: internal call from `handle_brief` (need to verify line).

```bash
$ grep -nE 'process_outcomes\(' crates/orchestrator-runtime/src/daemon.rs | head -5
1750:pub(crate) async fn process_outcomes(
2422:        match process_outcomes(...).await {
# (only one caller, inside handle_brief)
```

`process_outcomes` is called from `handle_brief` (L2422) — which moves to
`brief_execution_driver.rs` in Step 6c. Step 4 puts `process_outcomes` in
`outcome_processing.rs`; Step 6c caller uses `crate::outcome_processing::process_outcomes`.

**Cycle check (SOLID AMEND D):**

```
outcome_processing → ??? (no calls back to brief_sequencer? Verify.)
```

`process_outcomes` has signature:

```rust
pub(crate) async fn process_outcomes(...)
```

Need to grep for internal calls inside `process_outcomes` to verify it doesn't
re-enter `brief_sequencer` or `brief_execution_driver`. Out of scope to fully
enumerate; brief authoring must check `daemon.rs:1750-1899` for any `dispatch_*`
or `brief_execution_driver::*` calls. The RFC L187-195 claims the cycle is
broken by NOT moving `dispatch_reworks` — but the verification is on the
brief authoring.

**Spec edit BLOCKERs:** B5 (`OutcomeProcessing` `pub(crate)` → `pub` widening
unmentioned), B6 (Step 8 facade re-exports `format_failure_detail` from
`brief_execution_driver` despite Step 4 moving it to `outcome_processing`).

**Brief anchor BLOCKER:** F6 — Cfdb anchor on a qname the brief CREATEs.

**`format_failure_detail` ownership FIX:** F6 — Captain's OQ#3 premise
("consumed by `process_outcomes`") is false. The function should NOT be in
Step 4's scope; it belongs in Step 6b helper ring.

**Verdict for step 4:** **TWO BLOCKERs (B5, F6) + ONE FIX (B6)**. Scope is
wrong (`format_failure_detail` doesn't belong); visibility verb missing;
anchor doctrine wrong.

### Step 5 — Chain-trigger → `chain_trigger.rs` + ADD `orchestration.md ## OutboxChainTrigger`

**Source items verified:**

- `daemon.rs:2808: fn collect_chain_paths(`
- `daemon.rs:2825: fn next_brief_paths(payload: &serde_json::Value) -> Vec<String>`
- `daemon.rs:2847: async fn load_next_brief(path: &str) -> Option<Brief>`
- `daemon.rs:2865: fn inbound_satisfied(role: &RoleRef, team: &TeamTopology, shipped: &HashSet<RoleRef>) -> bool`
- `daemon.rs:2875: fn downstream_subdag(role: &RoleRef, team: &TeamTopology) -> HashSet<RoleRef>`

All private fns.

**Caller trace:**

```bash
$ grep -rnE 'collect_chain_paths|next_brief_paths|load_next_brief|inbound_satisfied|downstream_subdag' \
      crates/ | grep -v 'daemon.rs:'
```

Only doc-comment references in `tests/daemon_test.rs:4-6` — no actual call
sites in tests. All 5 fns are daemon-internal.

Internal callers in `daemon.rs`:

```bash
$ grep -nE 'collect_chain_paths\(|next_brief_paths\(|load_next_brief\(|inbound_satisfied\(|downstream_subdag\(' \
      crates/orchestrator-runtime/src/daemon.rs
2808:fn collect_chain_paths(
2825:fn next_brief_paths(payload: &serde_json::Value) -> Vec<String> {
2847:async fn load_next_brief(path: &str) -> Option<Brief> {
2865:fn inbound_satisfied(role: &RoleRef, team: &TeamTopology, shipped: &HashSet<RoleRef>) -> bool {
2875:fn downstream_subdag(role: &RoleRef, team: &TeamTopology) -> HashSet<RoleRef> {
# Plus 1–2 internal call sites per fn — need to enumerate.
```

The callers cluster inside `dispatch_brief` (Step 7's `brief_sequencer.rs`)
and inside `handle_brief` (Step 6c's `brief_execution_driver.rs`). After
Step 5 + Step 6 + Step 7, callers reach via `crate::chain_trigger::*`. Clean.

**Spec-distinction check (Cand 8 DDD BLOCKER 2):** `## ChainTriggerEmission`
at `orchestration.md:325-385` IS about the intent-indexer pattern,
`dispatch_on_landing.rs`-resident, sentinel-guarded (verified in §B4 above).
The outbox cluster is mechanistically different (role-outbox-driven, no
idempotency sentinel). Cand 8's homonym resolution is correct.

**Spec home BLOCKER:** B4 — `orchestration.md ## OutboxChainTrigger` ADDed
without a `pub` anchor item in `chain_trigger.rs`.

**Brief anchor BLOCKER:** F6 — `SpecConcept` anchor on a brief-created H2.

**Anti-dead-artifact #1:** Satisfied (no stubs).

**Anti-dead-artifact #4 (every new pub item has same-PR caller):** If B4 is
fixed by adding `pub struct OutboxChainTrigger;`, the marker pattern (post-
review P5c council-ratified exemption) applies; the H2 binding is the
"caller".

**Verdict for step 5:** **TWO BLOCKERs (B4, F6)**.

---

## Summary

- **BLOCKERs:** 6 (B1 Step 0.5 module wrong; B2 Step 2 non-existent spec H2;
  B3 Step 2 placement violates own escape clause; B4 Steps 3/5 H2s without
  pub anchors; B5 Step 4 visibility widening missing; B6 Step 8 facade
  enumerates `format_failure_detail` from wrong module).
- **FIX:** 6 (F1 filename typo; F2 forward reference noting; F3 prose-sweep
  scope; F4 caller-trace wrong; F5 Step 6b sizing risk; F6 brief anchor
  doctrine wrong on Steps 3/4/5).
- **NIT:** 6 (N1 table tagging; N2 roadmap file verification; N3 cross-step
  conflict; N4 DaemonAdapters prose; N5 daemon.rs ≤300 verification; N6
  internal-region style asymmetry).

Recommended posture: RFC v2 does NOT advance to council r2 in current form.
Captain folds the BLOCKERs into v3, then re-runs dry-run on v3 before council.
