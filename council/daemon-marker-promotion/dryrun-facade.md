# Dry-run — facade steps 7, 8 + cross-step coherence

**Scope:** Adversarial simulation of RFC-daemon-marker-promotion v2 (`docs/rfc/RFC-daemon-marker-promotion.md`) Step 7 (BriefSequencer body promotion), Step 8 (facade collapse), and cross-step coherence claims at L481-491. Develop tip `60bc183`.

## BLOCKER findings

### B-7.1 — Step 7 `daemon::run` re-export is invalid Rust if `run` becomes a method

Step 7's verb at RFC L408 says:

> MOVE `daemon.rs:783` `run` body → method on `BriefSequencer::run` **or sibling fn**.

The visibility table at RFC L418 commits to method:

> `BriefSequencer::run` (method) | `pub` | `bin/orchestratord.rs` cross-crate consumer

The Step 8 facade at RFC L452 says:

> `pub use crate::brief_sequencer::{ BriefSequencer, DaemonAdapters, run, boot, ... };`

These are mutually contradictory. `pub use crate::brief_sequencer::run` requires `run` to be a free fn in `brief_sequencer`. If `run` is a method on `BriefSequencer`, the line `pub use crate::brief_sequencer::run` is **invalid Rust** — exactly the failure that B1 resolved for `handle_brief` (clean-arch RC-1).

`bin/orchestratord.rs:65` invokes `daemon::run(&cfg, factory, factory, adapters)` as a free fn (verified at the cited line). After promotion, two paths exist:

1. **`run` stays a free fn in `brief_sequencer.rs`** — then `BriefSequencer::run` does not exist; the visibility table at L418 is wrong; `bin/orchestratord.rs` and the facade re-export both keep working. The marker struct stays a marker (the RFC's premise that the marker becomes "body-bearing" is half-fulfilled — methods on the type are absent).
2. **`run` becomes a method on `BriefSequencer`** — then the facade re-export at L452 breaks; `bin/orchestratord.rs:65` becomes `BriefSequencer::new(...).run(...)` or similar, requiring a constructor. The RFC does not define a `BriefSequencer::new(...)` signature.

The verb's "or sibling fn" escape hatch defers the resolution to brief-authoring time, which is exactly the kind of conditional commit the RFC's anti-dead-artifact discipline forbids. Either route requires an explicit RFC commitment.

**Cf. cleavage RFC's clean-arch B1 resolution at v2 L31-32:** for `handle_brief`, the RFC chose route A (re-export the TYPE, callers invoke `BriefExecutionDriver::handle_brief(...)`). Step 7 has no equivalent commitment for `run`; the verb says either route is acceptable. The visibility table picks route B (method) without acknowledging the facade contradiction. This is a v2 internal inconsistency that the council must resolve before brief authoring.

### B-7.2 — `BriefExecutionDriver` field list cites phantom `DaemonConfig` type

RFC L132 specifies:

```rust
pub struct BriefExecutionDriver {
    executor: Arc<dyn Executor + Send + Sync + 'static>,
    signing_key: Arc<SigningKey>,
    cfg: Arc<DaemonConfig>,
    forge_client: Arc<dyn ForgeClient + Send + Sync + 'static>,
}
```

`DaemonConfig` does not exist in the codebase. `grep -rE "struct DaemonConfig" crates/` returns empty. The actual config type is `orchestrator_infra::Config` (used at `daemon.rs:2163` in the current `handle_brief` signature: `cfg: &orchestrator_infra::Config`).

`ForgeClient` is also unverified. `daemon.rs:168` declares `pub forge_client: reqwest::Client` (concrete type, no trait). The current `handle_brief` at `daemon.rs:2169` takes `forge_client: &reqwest::Client`. If the RFC commits to `Arc<dyn ForgeClient + Send + Sync + 'static>`, it is introducing a NEW port abstraction; this is not a body relocation but a structural redesign — and the RFC's non-goals at L97-109 explicitly EXCLUDE such redesigns ("body relocation only").

The brief authoring cannot reconcile this. Either:
- v3 commits to `cfg: Arc<orchestrator_infra::Config>` + `forge_client: reqwest::Client` (concrete pass-through), preserving the no-redesign discipline, OR
- v3 acknowledges that this RFC introduces a `ForgeClient` port and a `DaemonConfig` newtype, escalating scope beyond "body relocation."

The SOLID council's C-AMEND (RFC L48) cited "constructor injection of the 4 Arc-wrapped dependencies" without verifying the types exist. The Captain's v1→v2 fold copied the suggestion verbatim. v3 must commit to actual codebase types.

### B-7.3 — Step 6c test-restructuring complexity materially understated

`tests/captain_accept_resumes_role_chain_test.rs:407-417` (verified read):

```rust
handle_brief(
    &mut handle_brief_conn,
    handle_brief_spawner.as_ref(),    // &(dyn Executor + Send + Sync)
    &handle_brief_brief,
    &handle_brief_cfg,
    &signing_key,
    &verifying_key,
    &reqwest::Client::new(),
)
```

After Step 6c (B1-resolution form: `BriefExecutionDriver::handle_brief(&self, conn, brief)`), this becomes:

```rust
let driver = BriefExecutionDriver {
    executor: Arc::new(/*?*/),         // spawner is &(dyn Executor); must Arc::clone — but `spawner` is `Arc<dyn ...>` only if test wraps it
    signing_key: Arc::new(signing_key.clone()),  // SigningKey is not Clone in ed25519_dalek; must consume or own
    cfg: Arc::new(cfg.clone()),
    forge_client: Arc::new(reqwest::Client::new()),
};
driver.handle_brief(&mut handle_brief_conn, handle_brief_brief.clone()).await
```

The complications:
- `SigningKey` from `ed25519_dalek` is `Clone` only via `from_bytes(self.to_bytes())` (not derive-Clone in 2.x); the test currently uses `&signing_key` (borrow). Wrapping in `Arc` requires owned construction.
- `brief: Brief` is passed by value in the method signature per RFC L138-143, but the test currently borrows `&handle_brief_brief`. The test must `clone()` the brief — verify `Brief: Clone`.
- The `spawner` is `Arc<dyn Spawner + ...>` or similar in the test; the executor field wants `Arc<dyn Executor + Send + Sync + 'static>`. Need to verify the test's spawner type satisfies the new bound.
- The `_verifying_key` removal (Step 6c) propagates: the test currently passes `&verifying_key` at L413; this argument disappears.

The RFC's Step 6c verb at L373 says "UPDATE `tests/captain_accept_resumes_role_chain_test.rs` and other consumers to use the new call form." This is a one-line summary of a ~10-line test-rewrite involving Arc-wrapping decisions and ownership shifts. Brief-authoring must enumerate these as explicit verbs, not paper over with "update test."

### B-7.4 — Step 8 symbol count is off-by-one (17 claimed, 18 listed)

RFC L477 says: "17 symbols total (3 brief_sequencer items as struct/types + 4 fns; 5 brief_execution_driver items; 2 precondition; 2 intake; 1 dispatch_on_landing)."

Counting the actual `pub use` block at L449-474:

- `brief_sequencer::{BriefSequencer, DaemonAdapters, run, boot, default_work_root, default_work_root_inner, initial_intake_cursor}` = **7** (2 types + 5 fns)
- `brief_execution_driver::{BriefExecutionDriver, write_team_terminal_state, group_messages_by_role, overrides_from_messages, format_failure_detail, fsm_settled}` = **6** (1 type + 5 fns)
- `precondition::{build_precondition_skip_finding, precondition_runnable}` = **2**
- `intake_validation::{emit_brief_rejected, backfill_body_key}` = **2**
- `dispatch_on_landing::compose_meta_verdict` = **1**

Total: **18**, not 17. The RFC's accompanying prose ("3+4=7 brief_sequencer, 5 brief_execution_driver, ...") miscounts each block:
- brief_sequencer should be "2 types + 5 fns = 7", RFC says "3 types + 4 fns = 7" (counts add to 7 but mis-classify)
- brief_execution_driver should be "1 type + 5 fns = 6", RFC says "5 items" total

This is a anti-dead-artifact invariant #3 enforcement target ("the Step 8 PR diff verifies that no additional symbol leaks"). If the brief authoring uses the RFC's stated count of 17, one symbol is under-enumerated; if it uses the list of 18, the RFC prose is wrong. v3 must reconcile.

### B-7.5 — `format_failure_detail` triple-claimed (Step 4, Step 6b, Step 8)

Three places in the RFC place `format_failure_detail`:

- **RFC L327 (Step 4 verbs):** "MOVE `daemon.rs:1679` `format_failure_detail` → `outcome_processing.rs`."
- **RFC L362 (Step 6b verbs):** "MOVE `daemon.rs:1544-1679` run preparation (`prepare_runs`, `fan_out_runs`, `format_failure_detail`) → `brief_execution_driver.rs`."
- **RFC L463 (Step 8 facade):** `pub use crate::brief_execution_driver::format_failure_detail` with a comment "if Step 4 doesn't claim it; verified at Step 6b"

This is the open question at RFC L529 ("`format_failure_detail` ownership at Step 4 vs Step 6 — Captain position: Step 4 owns it") — but the open question is at the bottom of the document, while Step 6b at L362 still has the verb in its list AND Step 8 facade re-exports from brief_execution_driver. Three places, three different homes. v3 must pick one and propagate.

The verified caller graph (grep):
- `tests/format_failure_detail_test.rs:12` — cross-crate consumer via `daemon::format_failure_detail`. Step 8 facade must re-export from wherever it lands; test stays unchanged.
- `daemon.rs` internal call site for `format_failure_detail` — verify by reading `daemon.rs` around the new `process_outcomes` (line 1750) and the `prepare_runs/fan_out_runs` cluster (lines 1544-1679). Internal-only call would land it at `process_outcomes`-adjacent, supporting Step 4 ownership.

Captain's open-question position aligns with Step 4. The Step 6b verb at L362 is residual v1 text that the v1→v2 fold did not cleanse. The Step 8 facade comment is residual ambiguity. v3 must resolve.

### B-7.6 — Step 2 spec edit targets non-existent H2 `## ValidateIntakeFull`

RFC L273 spec edit row:

> `intake_validation.md ## ValidateIntakeFull` | EXTEND behavior anchor coverage to include `emit_brief_rejected`, `emit_intake_reject`, `backfill_body_key`.

Verified by `grep -nE "^## " specs/concepts/intake_validation.md` — the file has H2s `## IntakeError`, `## ProbeOutcome`, `## ProbeError`, `## ProbeRunner`, `## IntakePort`, `## RedisIntakeAdapter`. There is **no** `## ValidateIntakeFull` H2. The Step 2 spec edit cannot EXTEND a section that does not exist.

The fn `validate_intake_full` is mentioned in `## IntakePort` prose at L159 ("the four Redis-shaped operations the intake validators (`validate_intake` + `validate_intake_full`) perform"), but it does not have its own H2. Two corrections are possible:

1. **Re-target the spec edit:** EXTEND `## IntakePort` prose to cite the moved helpers (preserves existing H2 ownership).
2. **Add a new H2 `## ValidateIntakeFull`:** anchors the moved helpers as `intake_validation::validate_intake_full` and its delegates.

v3 must pick. If (2) is chosen, the brief authoring adds an H2 — which is a new anchor responsibility, not just a prose update.

### B-7.7 — Cross-step coherence claim "0.5, 1, 1.5, 2, 3, 4, 5 are independent" is conditionally false

RFC L481: "Steps 0.5, 1, 1.5, 2, 3, 4, 5 are independent extractions — any of them can ship before the others."

This is **true for destination** (each step's MOVE target is a disjoint module file) but **false for caller-update**. Verified by grepping `daemon.rs` call sites:

- Step 1.5 moves `partition_by_precondition` + `synthesize_precondition_skip`. `handle_brief` at `daemon.rs:2239, 2242` calls these directly. Step 1.5's caller-update verb modifies `daemon.rs:2239+` to use `precondition::partition_by_precondition`. After Step 6c, that call site has moved to `brief_execution_driver.rs`. If Step 1.5 lands AFTER Step 6c, brief_execution_driver.rs has already imported `crate::daemon::partition_by_precondition`, and Step 1.5 breaks the import.
- Step 2 moves `emit_brief_rejected` + `emit_intake_reject`. `emit_brief_rejected` is called at `daemon.rs:2724` (verified by grep). After Step 6c moves the surrounding body, the import follows. Same dependency.
- Step 4 moves `process_outcomes`. `handle_brief` is the call site (line tbd; verify in v3). Same dependency.

The interregnum problem: between Step 6c merging and Step 1.5/2/4 merging, the new `brief_execution_driver.rs` carries imports `crate::daemon::partition_by_precondition` / `crate::daemon::emit_brief_rejected` / etc. These imports continue to work because the helpers ARE still in `daemon.rs` until the move step lands. Then the move step lands and the helpers disappear from daemon.rs — but the import in brief_execution_driver.rs is now broken.

The RFC says steps 0.5-5 should land BEFORE step 6 (RFC L485: "Steps 6a, 6b, 6c depend on steps 0.5-5 being merged first"). This commits the ordering. The L481 "independent" claim is for the 0.5-5 cluster amongst themselves, not for 0.5-5 vs 6a/b/c. The wording is imprecise — a brief author skimming L481 might land Step 1.5 after Step 6c and break the build.

v3 should restate as: "Steps 0.5, 1, 1.5, 2, 3, 4, 5 have disjoint destinations and can ship in any order WITHIN the 0.5-5 cluster. The 0.5-5 cluster MUST complete before 6a opens."

### B-7.8 — Step 6a clippy fail on new BriefExecutionDriver field set

Step 6a (RFC L348-357) creates a NEW `BriefExecutionDriver` struct with 4 fields (`executor`, `signing_key`, `cfg`, `forge_client`) and methods with `todo!()` bodies. The marker `daemon.rs:49-63` is deleted; `#[allow(dead_code)]` is removed.

At Step 6a merge:
- No production caller constructs `BriefExecutionDriver` (Step 6c does that).
- The struct fields (4 Arc-wrapped types) are never assigned (no constructor).
- `cargo clippy --workspace --all-targets -- -D warnings -D dead_code` will flag the struct as dead OR the fields as unused.

The RFC's anti-dead-artifact invariants (L113) require this to pass on every merge. Step 6a's incremental scaffold creates a dead struct between Step 6a and Step 6c.

The Step 6a scaffold needs either:
- A no-op constructor `pub fn new(...) -> Self { ... }` that is called by a Step 6a test (`tests/brief_execution_driver_scaffold.rs`), OR
- `#[allow(dead_code)]` on the struct + a TODO referencing Step 6c, OR
- Step 6a and Step 6b and Step 6c become a single atomic PR (no scaffold-then-fill).

The RFC's anti-dead-artifact discipline forbids the second option (no `#[allow]` shortcuts post-marker-promotion). The first option requires the brief authoring to add the constructor + the smoke test as part of Step 6a verbs. v3 must enumerate.

### B-7.9 — `cargo machete` open question (RFC L531) is misframed

RFC Open Question 4 at L531: "`pub use` facade survives `cargo machete`? Rust-systems caveat: verify at Step 8 acceptance."

`cargo machete` detects unused **dependencies in Cargo.toml**, not unused **items in source code**. Verified by reading `cargo-machete`'s docs and confirmed by the existing `daemon.rs:27` `pub use crate::dispatch_on_landing::compose_meta_verdict` re-export passing the current CI (`.gitea/workflows/arch.yml` invokes `cargo-machete` via `cargo install`) with no `#[allow(unused_imports)]` annotation.

The lint that COULD flag a `pub use` of an unreferenced item is `cargo clippy -D dead_code`, but `pub use X` of a `pub` item in the same crate is generally not flagged dead — the `pub` re-export IS the use. The RFC's open question is solving a non-problem; the `#[allow(unused_imports)]` workaround it proposes (RFC L435, L531) targets the wrong tool.

v3 should remove the machete concern (or re-frame to clippy `dead_code` if any of the 18 re-exports has zero internal use AND zero external `daemon::*` consumer — which DOES happen for `BriefSequencer` as a marker, see B-8.1 below).

## FIX findings

### F-7.1 — RFC L123 says `permits.rs`, file is `permit.rs` (singular)

RFC L123 (Cand 1 RATIFY block): "`mint_permit` MOVES to `permits.rs` alongside `WorkPermit`."

The actual module file is `crates/orchestrator-runtime/src/permit.rs` (singular). RFC L274 (spec edit table) and L291 (Step 1 verb) both correctly say `permit.rs`. L123 is a stray typo from v1 that v2 did not cleanse. The spec file is `permits.md` (plural) — only the spec is plural, the module is singular. Likely confused author.

Brief authoring at Step 1 would just use the module path (matching the existing file), but a council member reading L123 may flag the discrepancy. Fix in v3 to `permit.rs`.

### F-7.2 — Step 6a verb deletes `#[allow(dead_code)]` while struct is still unused

Step 6a verb at RFC L351: "Declare `pub struct BriefExecutionDriver { executor, signing_key, cfg, forge_client }` with the SOLID-ratified field list. **DO NOT add `#[allow(dead_code)]`**."

Combined with Step 6a's deletion of the marker at L355: "DELETE marker `daemon.rs:49-63` `BriefExecutionDriver` (relocates to new module). DELETE `#[allow(dead_code)]`."

Without a constructor or external consumer at Step 6a (Step 6c populates this), the struct is dead. See B-7.8. The "DO NOT add `#[allow(dead_code)]`" verb is doctrinally correct (anti-dead-artifact invariant #6) but mechanically impossible without a Step 6a-internal construction site.

Fix: Step 6a authoring adds `pub fn new(executor, signing_key, cfg, forge_client) -> Self` + a Step 6a smoke test in `tests/brief_execution_driver_scaffold_smoke.rs` that constructs an instance and asserts the type compiles. The smoke test's `Behavior` anchor format is specified in CLAUDE.md `## Brief discipline #### Contract anchor pattern`.

### F-7.3 — Step 7 verbs don't enumerate `dispatch_brief` import-path update

Step 7 (RFC L398-411) moves `dispatch_brief` to `brief_sequencer.rs`. The `dispatch_brief` body at `daemon.rs:666` invokes `handle_brief(...)`. After Step 6c, that call site is `BriefExecutionDriver::handle_brief(...)`. Step 7 then moves `dispatch_brief` to brief_sequencer.rs — at which point the call site (now in brief_sequencer.rs) imports `crate::brief_execution_driver::BriefExecutionDriver` and constructs an instance.

The Step 7 verbs do not enumerate:
- The constructor call inside `dispatch_brief`'s new home (Arc-wrapping 4 dependencies).
- The import `use crate::brief_execution_driver::BriefExecutionDriver;`.
- The behavioral question of WHERE `BriefExecutionDriver` is constructed (per-brief in `dispatch_brief`, or once at boot in `boot()` and threaded through?).

If `BriefExecutionDriver` is per-brief, then the Arc-clones happen at every brief — same fan-out cost as today's `Arc::clone` of `executor`, `signing_key`, etc. inside `DispatchContext`. If it's once at boot, the construction lives in `boot()` and threads through `DispatchContext` as a new field — adding a 5th Arc to DispatchContext.

This is a structural decision the RFC defers. v3 should commit.

### F-7.4 — `spawner.rs` cross-module caller of `write_team_terminal_state` not enumerated

`grep -rE "write_team_terminal_state" crates/` shows:

- `crates/orchestrator-runtime/src/spawner.rs` — intra-crate call: `crate::daemon::write_team_terminal_state(...)`.
- `crates/orchestrator-runtime/tests/lifecycle.rs` (2 call sites) — cross-crate: `orchestrator_runtime::daemon::write_team_terminal_state`.

Step 6b moves `write_team_terminal_state` to `brief_execution_driver.rs`. The Step 8 facade re-exports `pub use crate::brief_execution_driver::write_team_terminal_state` so `tests/lifecycle.rs` keeps working (via daemon::*). But `spawner.rs:tbd` uses `crate::daemon::write_team_terminal_state` — after Step 6b, this still works via the same facade re-export. Verified: the facade keeps intra-crate `crate::daemon::*` paths stable.

This is a non-blocker (the facade covers it), but the Step 6b verbs should explicitly note that `spawner.rs` continues to work without modification because of the facade — otherwise a brief author may add an unnecessary import-path update verb.

### F-7.5 — Step 7 `default_work_root_inner` cross-crate consumer mis-cited

RFC L424 visibility table:

> `default_work_root_inner` (fn) | `pub` | `tests/default_work_root_test.rs` cross-crate consumer

Verified at `tests/default_work_root_test.rs:1`: `use orchestrator_runtime::daemon::default_work_root_inner;` — yes, cross-crate consumer.

`default_work_root` (without `_inner`) is consumed at `bin/captain.rs:20`: `use orchestrator_runtime::daemon::default_work_root;`. RFC visibility table at L423 says `default_work_root (fn) | pub | bin/captain.rs cross-crate consumer` — correct.

Both visibility commitments are correct. No fix needed — this is verification noise, but flagging for the council that I confirmed.

### F-7.6 — Step 8 `BriefSequencer` re-export rationale: spec anchor only

RFC L477: "Each is bound to a known test or binary consumer."

`grep -rE "BriefSequencer" crates/` outside `src/daemon.rs` returns empty (no consumers). The RFC's claim that all 18 (or 17) re-exports have test/binary consumers is wrong for `BriefSequencer`. It's a marker type whose ONLY purpose post-promotion is to anchor `orchestration.md ## BriefSequencer` against `graph-specs check`. Same for `DispatchContext` (RFC L420 visibility table claims `pub` — verify), `DaemonContext` (private — RFC L419 says `pub(crate)`).

The Step 8 facade SHOULD re-export `BriefSequencer` to keep the spec anchor stable across the `daemon::*` qname migration window (DDD #4 — public-path migration filed as issue #8). But the rationale is "spec anchor preservation," not "test/binary consumer." v3 should update the L477 claim to be honest.

### F-7.7 — RFC L483 "Steps 6a, 6b, 6c depend on steps 0.5-5" is incomplete

L485: "Steps 6a, 6b, 6c depend on steps 0.5-5 being merged first (the body relocation references the relocated helpers' new module paths)."

This is correct in spirit, but elides a sub-dependency: Step 6b moves `dispatch_reworks` (a method on BriefExecutionDriver per RFC L367), which calls `dispatch_brief`. `dispatch_brief` is in `daemon.rs` at Step 6b merge time (Step 7 moves it). So `dispatch_reworks` in `brief_execution_driver.rs` at Step 6b imports `crate::daemon::dispatch_brief`. After Step 7, that import updates.

The interregnum between Step 6b and Step 7 is consistent (Step 6b imports from daemon, Step 7 moves dispatch_brief and updates the import in brief_execution_driver.rs). v3 should document this.

## NIT findings

### N-7.1 — RFC L457 trailing comma in `pub use crate::brief_sequencer::{ ... };`

Style nit: the Step 8 facade `pub use` block uses trailing commas after the last item in each group, which is rustfmt-idiomatic. No change needed but worth confirming rustfmt accepts the layout.

### N-7.2 — RFC L463 inline comment "if Step 4 doesn't claim it; verified at Step 6b"

Comments in source code are a smell; the RFC author left this as a TODO marker. Resolve before brief authoring (per B-7.5).

### N-7.3 — RFC L444 module doc-comment proposed prose

L444-447 proposed module doc-comment for the thin facade is short and clean. No nit on content. Verify the doc-comment renders correctly with `cargo doc --no-deps` after Step 8 lands.

### N-7.4 — `bin/orchestratord.rs:41` comment references `daemon::run` paths

After step 8, the orchestratord binary's comments still reference `daemon::run` paths (the call site at line 65 reads `daemon::run(...)` via the facade). No update needed — the facade preserves the call form. Just confirming the facade's value at the binary surface.

## Step 7 simulation

### Per-item move sim

| RFC verb (line) | Current site | Move target | Cross-crate consumer | Visibility commitment |
|---|---|---|---|---|
| MOVE `daemon.rs:47` `BriefSequencer` marker | `daemon.rs:47` (`pub struct BriefSequencer;`) | `brief_sequencer.rs` | none found via grep | `pub` (spec anchor only — F-7.6) |
| MOVE `daemon.rs:84` `default_work_root_inner` | `daemon.rs:84` | `brief_sequencer.rs` | `tests/default_work_root_test.rs:1` | `pub` |
| MOVE `daemon.rs:102` `default_work_root` | `daemon.rs:102` | `brief_sequencer.rs` | `bin/captain.rs:20` | `pub` |
| MOVE `daemon.rs:117` `initial_intake_cursor` | `daemon.rs:117` | `brief_sequencer.rs` | `tests/initial_intake_cursor_test.rs:11` | `pub` |
| MOVE `daemon.rs:147` `DaemonAdapters` | `daemon.rs:147` | `brief_sequencer.rs` | `bin/orchestratord.rs:52` | `pub` |
| MOVE `daemon.rs:171` `DaemonContext` | `daemon.rs:171` | `brief_sequencer.rs` | none found (intra-crate) | `pub(crate)` |
| MOVE `daemon.rs:211` `boot` | `daemon.rs:211` (`pub(crate) async fn`) | `brief_sequencer.rs` | none found (intra-crate; only called from `run`) | `pub(crate)` — but RFC L418 says `pub`; resolve |
| MOVE `daemon.rs:481` `acquire_project_permit` | `daemon.rs:481` (`pub(crate)`) | `brief_sequencer.rs` | none found (intra-crate) | `pub(crate)` |
| MOVE `daemon.rs:529` `DispatchContext` | `daemon.rs:529` (`pub(crate) struct`) | `brief_sequencer.rs` | none cross-crate; intra: `daemon.rs:887` constructor in `run` | RFC L421 says `pub`; current is `pub(crate)`; flagged as "cleavage CP-6 ratified pub-widening" — verify |
| MOVE `daemon.rs:593` `dispatch_brief` | `daemon.rs:593` (`pub(crate) async fn`) | `brief_sequencer.rs` | none cross-crate; intra: `daemon.rs:887` in `run` | RFC L422 says `pub` with same CP-6 ratification — verify |
| MOVE `daemon.rs:783` `run` body | `daemon.rs:783` (`pub async fn run`) | `brief_sequencer.rs` (method OR free fn) | `bin/orchestratord.rs:65` | B-7.1 unresolved |

**Sub-finding on RFC L418 `boot` visibility:** current `boot` is `pub(crate)` (L211: `pub(crate) async fn boot`). RFC L418 visibility table says `pub`. The widening is **not justified** by any new caller — the only caller is `run()` (intra-module) which becomes intra-module within `brief_sequencer.rs` after Step 7. The widening to `pub` is a regression on encapsulation. v3 should commit `pub(crate)` (matches current state).

**Sub-finding on RFC L421 `DispatchContext` and L422 `dispatch_brief` "cleavage CP-6 ratified pub-widening":** check cleavage RFC for the CP-6 reference.

I read the cleavage RFC: CP-6 is about `pub(crate)` widening for fields in `DispatchContext` so that `dispatch_brief` can destructure the bundle. CP-6 was at field-level, not struct-level. The struct itself was `pub(crate)` not `pub`. Verify: `daemon.rs:529` `pub(crate) struct DispatchContext`. The RFC v2 widening to `pub` has no consumer outside the crate — same as `boot`. Reject the widening.

### `bin/orchestratord.rs` compile check

After Step 7 lands:
- `daemon::DaemonAdapters` (L52) — re-exported from `brief_sequencer::DaemonAdapters` via Step 8 facade. Compiles.
- `daemon::run(...)` (L65) — same as B-7.1; if `run` becomes a method, the binary fails to compile. If `run` stays a free fn in `brief_sequencer.rs` with `pub` visibility, the facade re-export `pub use crate::brief_sequencer::run` works and the binary compiles.

The route B-7.1 picks dictates whether bin/orchestratord.rs compiles after Step 7 + Step 8 merge.

### Visibility resolution table — items moving to `brief_sequencer.rs`

The RFC's visibility table at L412-426 has 3 inconsistencies (flagged above):
- L418 `boot` → `pub` (over-widening; current is `pub(crate)`; no cross-crate consumer).
- L421 `DispatchContext` → `pub` (over-widening; current is `pub(crate)`; CP-6 was field-level not struct).
- L422 `dispatch_brief` → `pub` (over-widening; current is `pub(crate)`; CP-6 was its co-located struct's fields, not the fn).

The remaining 8 items (L416-L426 minus the 3) have correct visibilities aligned with current consumers.

## Step 8 simulation

### Per-`pub use` validation

| Re-export | Current item state | After 0.5-7 land | Visibility at target | Test/binary consumer |
|---|---|---|---|---|
| `brief_sequencer::BriefSequencer` | exists at `daemon.rs:47` | moved to `brief_sequencer.rs` | `pub` | none (spec anchor only — F-7.6) |
| `brief_sequencer::DaemonAdapters` | exists at `daemon.rs:147` | moved | `pub` | `bin/orchestratord.rs:52` |
| `brief_sequencer::run` | exists at `daemon.rs:783` | moved | depends on B-7.1 | `bin/orchestratord.rs:65` |
| `brief_sequencer::boot` | exists at `daemon.rs:211` (`pub(crate)`) | moved | should be `pub(crate)` (F-7.6 sub) | none |
| `brief_sequencer::default_work_root` | exists at `daemon.rs:102` | moved | `pub` | `bin/captain.rs:20` |
| `brief_sequencer::default_work_root_inner` | exists at `daemon.rs:84` | moved | `pub` | `tests/default_work_root_test.rs:1` |
| `brief_sequencer::initial_intake_cursor` | exists at `daemon.rs:117` | moved | `pub` | `tests/initial_intake_cursor_test.rs:11` |
| `brief_execution_driver::BriefExecutionDriver` | promoted from marker at `daemon.rs:62` | new struct in `brief_execution_driver.rs` | `pub` | `tests/captain_accept_resumes_role_chain_test.rs:36` (currently imports `handle_brief` free fn — needs B1-resolution-pattern restructure per B-7.3) |
| `brief_execution_driver::write_team_terminal_state` | exists at `daemon.rs:2564` (`pub async fn`) | moved | `pub` | `tests/lifecycle.rs:803, 849` |
| `brief_execution_driver::group_messages_by_role` | exists at `daemon.rs:982` (`pub fn`) | moved | `pub` | `tests/messages_by_role.rs:11` |
| `brief_execution_driver::overrides_from_messages` | exists at `daemon.rs:1038` (`pub fn`) | moved | `pub` | `tests/messages_by_role.rs:11` |
| `brief_execution_driver::format_failure_detail` | exists at `daemon.rs:1679` (`pub fn`) | moved (B-7.5 unresolved) | `pub` | `tests/format_failure_detail_test.rs:12` |
| `brief_execution_driver::fsm_settled` | exists at `daemon.rs:1505` (`pub fn`) | moved | `pub` | `tests/fsm_barrier.rs:11` |
| `precondition::build_precondition_skip_finding` | exists at `daemon.rs:1380` (`pub fn`) | moved | `pub` | `tests/precondition_partition_test.rs:12` |
| `precondition::precondition_runnable` | exists at `daemon.rs:1299` (`pub fn`) | moved | `pub` | `tests/precondition_partition_test.rs:12` |
| `intake_validation::emit_brief_rejected` | exists at `daemon.rs:2712` (`pub async fn`) | moved | `pub` | `tests/intake_reject_state_test.rs:18` |
| `intake_validation::backfill_body_key` | exists at `daemon.rs:2698` (`pub async fn`) | moved | `pub` | `tests/daemon_intake_body_backfill.rs:25` |
| `dispatch_on_landing::compose_meta_verdict` | exists at `dispatch_on_landing.rs:256` | already moved (cleavage v4 step 7) | `pub async fn` | `tests/daemon_test.rs:23` |

**All 18 items have a documented either-test-or-binary consumer except `BriefSequencer` itself (the spec-anchor-only case).** RFC L477 should be corrected from "Each is bound to a known test or binary consumer" to "Each is bound to a known test, binary, or spec-anchor consumer."

### `cargo machete` audit

`cargo machete` audits unused **dependencies in Cargo.toml**, not unused **source items**. The RFC's L435 + L531 worry about machete flagging `pub use` re-exports is misframed (B-7.9). The real lint that could trigger is `cargo clippy -D dead_code`; but the existing `daemon.rs:27` `pub use compose_meta_verdict` re-export passes clippy with no `#[allow]`, so the marker-promotion facade's 18 re-exports should too — provided each target item is `pub` and has at least one consumer (the bulk of which is the cross-crate test/binary surface).

**Machete fail scenario:** if Step 8 removes a `use crate::X` from daemon.rs that was the only intra-crate consumer of dependency X (e.g., a `redis` crate import), machete flags `redis` as unused. The brief authoring should `cargo machete` post-Step 8 and remove unused entries from `Cargo.toml` in the same PR. This is a separate concern from `pub use`; the RFC should note it as a verb at Step 8: "after relocation, run `cargo machete` and prune unused entries from `crates/orchestrator-runtime/Cargo.toml`."

### LOC budget verification

RFC L434: "VERIFY `daemon.rs` LOC ≤ 300."

Estimated Step 8 LOC: 8-line module doc-comment + 18 `pub use` statements (5 groups via `use {a, b, c};`) + 2-3 module-declaration lines + blank lines. Realistic: 30-50 LOC. The 300-line target is comfortably met, even with verbose pub-use blocks. No issue.

## Cross-step coherence

### Independence verification

The RFC's L481 claim ("Steps 0.5, 1, 1.5, 2, 3, 4, 5 are independent") is **conditionally true** — independent in destination, but caller-update verbs in each step are conflicts-free amongst themselves (each modifies different call sites in daemon.rs). The constraint that breaks is BETWEEN this cluster and Step 6c (B-7.7); v3 should restate.

Pair-by-pair check:
- **0.5 ↔ 1:** `materialize_for_brief` (move to workspace.rs) vs `mint_permit` (move to permit.rs). Disjoint call sites. Independent.
- **0.5 ↔ 1.5:** workspace.rs vs precondition.rs. Disjoint. Independent.
- **0.5 ↔ 2:** workspace.rs vs intake_validation.rs. Disjoint. Independent.
- **0.5 ↔ 3:** workspace.rs vs repo_resolution.rs. Both touch infra; verify no overlap in callers. `materialize_for_brief` is called from `dispatch_brief` (daemon.rs:tbd); `resolve_repo_for_brief` is called from `setup_brief` (daemon.rs:2087-ish, called from handle_brief). Different call chains; independent.
- **1 ↔ 1.5:** permit.rs vs precondition.rs. Disjoint. Independent.
- **2 ↔ 3:** intake_validation.rs vs repo_resolution.rs. Caller overlap: `validate_intake_full` may call `resolve_repo_for_brief`-adjacent code. Verify in v3.
- **4 ↔ 5:** outcome_processing.rs vs chain_trigger.rs. `dispatch_reworks` would have been a bridge but RFC moves it to brief_execution_driver.rs (Cand 5 revision). Independent.
- **5 ↔ rest:** chain_trigger.rs is leaf-like. Independent.

### Step 6a not really independent from Step 4

Step 6a (scaffold) declares `BriefExecutionDriver` with `handle_brief` method signature returning `todo!()`. At Step 6a merge, the helpers `process_outcomes`, `format_failure_detail` etc. are in `daemon.rs` (Step 4 has not landed). Step 6b moves them to brief_execution_driver.rs and updates handle_brief call sites in daemon.rs. Step 6c body-moves handle_brief.

If Step 4 lands BEFORE Step 6a, `process_outcomes` is in `outcome_processing.rs`. Step 6b's "MOVE process_outcomes" verb is invalid (already moved). Hence v3 should commit: Step 4 is BLOCKING for Step 6b — confirmed RFC L485 ordering. But the L481 "independent" wording obscures this.

Counter-direction: Step 6a depends on no helpers (it's just the scaffold). So Step 6a is independent of Step 4. But Step 6b depends on Step 4. The RFC's L483-485 already commits 6a/6b/6c after 0.5-5. So this is doctrinally captured; only the wording at L481 is imprecise.

### Interregnum analysis (Step 6c lands; Step 7 takes 2 weeks)

After Step 6c merges:
- `daemon.rs` contains: `BriefSequencer` marker (still), `default_work_root_inner`, `default_work_root`, `initial_intake_cursor`, `DaemonAdapters`, `DaemonContext`, `boot`, `acquire_project_permit`, `DispatchContext`, `dispatch_brief`, `run` body, helpers used only by them.
- `daemon.rs` no longer contains: `handle_brief` (moved to brief_execution_driver.rs), all the helpers from Step 4/5/6b, precondition cluster (moved Step 1.5).
- Estimated daemon.rs LOC after Step 6c: still 800-1200 lines (run body is ~600 lines including XREAD loop, intake-validation chain, dispatch_brief tokio::spawn).
- `dispatch_brief` at the new daemon.rs invokes `BriefExecutionDriver::handle_brief(...)` — via the facade's `pub use crate::brief_execution_driver::BriefExecutionDriver;` re-export.

This is a coherent state. The codebase compiles. The 3 enforcement gates (graph-specs check, clippy, machete) pass. The architecture is partially-clean: BriefExecutionDriver is alive, BriefSequencer is still a marker. The user can ship features that touch the dispatch loop without entering the marker-promotion turmoil.

The interregnum is sustainable for >2 weeks. The RFC's roadmap integration at L514-521 (P1 — Foundation, softened per SOLID G) anticipates this.

### `tests/daemon_test.rs` `compose_meta_verdict` invariant

Verified: `tests/daemon_test.rs:23` imports `compose_meta_verdict` via `daemon::compose_meta_verdict`. The Step 8 facade at RFC L474 explicitly re-exports `pub use crate::dispatch_on_landing::compose_meta_verdict;`. The existing `daemon.rs:27` already has this re-export (verified via grep). Marker-promotion preserves it.

After Step 8, daemon.rs facade lists `compose_meta_verdict` as the only `dispatch_on_landing::*` re-export. The `tests/daemon_test.rs:23` `use orchestrator_runtime::daemon::compose_meta_verdict;` continues to work. **Invariant preserved.**

## Contradictions found

1. **B-7.1 (Step 7 `run` method-vs-free-fn ambiguity).** RFC L408 says "method or sibling fn"; L418 visibility table commits to method; L452 facade re-export assumes free fn. Internal inconsistency.

2. **B-7.5 (`format_failure_detail` triple-claimed).** Step 4 (L327), Step 6b (L362), Step 8 facade (L463) all claim different homes. Three steps, three locations.

3. **F-7.1 (`permits.rs` vs `permit.rs`).** L123 says `permits.rs` (file does not exist; spec name confused with module name). L274, L291 say `permit.rs` (correct).

4. **B-7.4 (count mismatch).** L477 says 17 symbols; the listed block at L449-474 contains 18. Block-by-block prose mis-classifies counts.

5. **B-7.6 (non-existent spec H2).** L273 spec edit row targets `intake_validation.md ## ValidateIntakeFull` — H2 does not exist in current spec file.

6. **F-7.2 + B-7.8 (Step 6a `#[allow(dead_code)]` directive conflicts with scaffold reality).** L351 says "DO NOT add `#[allow(dead_code)]`" but the struct has no constructor at Step 6a merge — clippy-fail guaranteed.

7. **Cand 5 revision and Step 6b verb collision.** Cand 5 (L184-185) moves `dispatch_reworks` to brief_execution_driver.rs as a method. Step 6b verb (L366) confirms this — but the Cand 5 prose at L190-193 cites the SDP cycle that the move avoids. If `dispatch_reworks` calls `dispatch_brief` (still in brief_sequencer.rs at Step 6b merge), then brief_execution_driver.rs depends on brief_sequencer.rs (forward) AND brief_sequencer.rs depends on brief_execution_driver.rs (it spawns BriefExecutionDriver::handle_brief). The cycle the RFC's Cand 5 claims to BREAK is still present — both modules cross-depend, just at different method granularities. v3 should re-verify the SDP claim.

8. **B-7.9 (`cargo machete` open question is misframed).** Machete audits Cargo.toml dependencies, not source-level `pub use`. The open question and the `#[allow(unused_imports)]` workaround target the wrong tool.

9. **F-7.5, F-7.6, F-7.7 (visibility-widening regressions).** L418 `boot`, L421 `DispatchContext`, L422 `dispatch_brief` all widened from `pub(crate)` to `pub` without a cross-crate consumer justifying the widening. CP-6 ratification cited but CP-6 was field-level on DispatchContext, not struct- or fn-level.

10. **B-7.7 (independence claim L481).** "0.5, 1, 1.5, 2, 3, 4, 5 are independent" is true within the cluster but obscures the hard dependency between the cluster and Step 6c. v3 should restate.

## Summary

**BLOCKER: 9.** Step 7 method-vs-free-fn (B-7.1), phantom DaemonConfig/ForgeClient types (B-7.2), Step 6c test restructure understated (B-7.3), count off-by-one (B-7.4), format_failure_detail triple-claimed (B-7.5), non-existent intake_validation H2 (B-7.6), interregnum/cluster ordering (B-7.7), Step 6a dead struct without `#[allow]` (B-7.8), cargo machete misframed (B-7.9).

**FIX: 7.** Stray `permits.rs` typo (F-7.1), Step 6a constructor needed (F-7.2), Step 7 dispatch_brief import verbs (F-7.3), spawner.rs caller (F-7.4), default_work_root visibility verification (F-7.5), BriefSequencer rationale (F-7.6), Step 6b dispatch_reworks transitive dependency on Step 7 (F-7.7).

**NIT: 4.** Trailing commas, TODO comments, doc-comment render verification, orchestratord comment references.

The RFC v2 is sound in its high-level structure (council r1 absorption is clean, the 4-lens convergence is real) but has multiple unresolved low-level commitments that will trip brief authoring. v3 should:

1. Pick a side on B-7.1 (`run` is a free fn).
2. Replace `DaemonConfig` / `ForgeClient` with real types (B-7.2).
3. Enumerate Step 6c test restructure verbs (B-7.3).
4. Fix the count + reconcile `format_failure_detail` placement (B-7.4, B-7.5).
5. Re-target the intake_validation.md spec edit (B-7.6).
6. Restate cluster independence (B-7.7).
7. Resolve Step 6a clippy fail (B-7.8).
8. Remove the cargo machete worry (B-7.9).
9. Walk back over-widening (F-7.5, F-7.6, F-7.7).

After these resolutions, v3 is ready for council r2. The dry-run otherwise validates that the proposed sequence does land daemon.rs at a ~30-50 LOC thin facade with all spec anchors preserved, all test invariants honored (subject to the test restructures), and all 3 enforcement gates green at each step's merge.
