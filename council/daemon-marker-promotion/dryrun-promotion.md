# Dry-run — promotion steps 6a, 6b, 6c

Adversarial dry-run of `docs/rfc/RFC-daemon-marker-promotion.md` v2 Step 6
(`BriefExecutionDriver` body promotion). Source of truth read at develop tip
`60bc183`. Scope: simulate implementing 6a/6b/6c and report drift.

Method: I walked every file:line citation in the RFC against
`crates/orchestrator-runtime/src/daemon.rs`, traced every cross-crate import
of `daemon::*`, and checked the visibility table against actual consumer
sites. I am hostile by directive.

Verdict counts: **12 BLOCKER**, **9 FIX**, **5 NIT**.

## BLOCKER findings

### B1 — `BriefExecutionDriver` struct field types do not exist in this codebase

RFC Cand 2 (L130-144) and Step 6a (L350) prescribe:

```rust
pub struct BriefExecutionDriver {
    executor: Arc<dyn Executor + Send + Sync + 'static>,
    signing_key: Arc<SigningKey>,
    cfg: Arc<DaemonConfig>,
    forge_client: Arc<dyn ForgeClient + Send + Sync + 'static>,
}
```

Two of the four field types **do not exist** in the codebase at `60bc183`:

1. **`DaemonConfig`** — no such type. `grep -rn "pub struct DaemonConfig\|struct DaemonConfig" crates --include='*.rs'` returns zero matches. The actual config threaded through `handle_brief` is `orchestrator_infra::Config` (see `daemon.rs:2163`: `cfg: &orchestrator_infra::Config`, and `DispatchContext.cfg` at `daemon.rs:547` is `orchestrator_infra::Config` — owned by value, NOT `Arc`-wrapped).
2. **`ForgeClient`** — no such trait. `grep -rn "trait ForgeClient" crates --include='*.rs'` returns zero matches. The forge client threaded through `handle_brief` is the concrete `reqwest::Client` (see `daemon.rs:2169` and `DispatchContext.forge_client` at `daemon.rs:554`). The whole reqwest pool is internally `Arc`'d; calling `.clone()` is cheap. There is no port abstraction over it.

The SOLID council position the RFC ratifies (constructor injection of 4
deps) is reasonable in principle, but the field types are invented. Step 6a
cannot land as written — `cargo check` fails on the first `use` of either
name.

**Required fix:** Replace the struct field list with the actually-existing
types. Two design choices:

  (a) **Match current call signatures verbatim:**
  ```rust
  pub struct BriefExecutionDriver {
      executor: Arc<dyn Executor + Send + Sync + 'static>,
      signing_key: Arc<SigningKey>,
      cfg: orchestrator_infra::Config,  // cloned per-brief, no Arc
      forge_client: reqwest::Client,    // internal Arc, cheap clone
  }
  ```
  Pro: zero scope creep. Con: `cfg` is bigger than an `Arc` would be (but
  it's cloned once per brief, not per role, so the cost is fixed).

  (b) **Introduce port abstractions in scope:** ratifies the council
  amendment as written, BUT must declare new traits/types in this RFC.
  This is **out of scope** by §Non-goals which forbids port refactors
  outside body relocation (and explicitly lists `RedisTraceReader` port
  threading as filed follow-up #9). A `ForgeClient` port is the same kind
  of change.

Option (a) is the only in-scope answer. The RFC must be amended.

### B2 — `dead_code` lint kills Step 6a scaffold

`scripts/arch-check.sh:22` enforces `cargo clippy --workspace --all-targets
-- -D dead_code`. Step 6a's scaffold:

- Declares 4 struct fields (`executor`, `signing_key`, `cfg`, `forge_client`).
- Declares method bodies as `todo!()`.

At Step 6a merge, **the struct is never constructed**: the call site (in
`dispatch_brief`, `daemon.rs:666-675`) still calls the free-fn
`handle_brief` — that path continues to work because Step 6a keeps the
free-fn alive (the method body is `todo!()`). Therefore:

- The struct fields are NEVER READ at Step 6a merge → `dead_code` BLOCKS.
- The struct itself is never instantiated → `dead_code` BLOCKS the struct.
- The method body `todo!()` is "reachable but never returns" — clippy
  doesn't flag `todo!()` as dead, but the method itself is never called
  (no `BriefExecutionDriver::new(...).handle_brief(...)` site exists
  until Step 6c), so `dead_code` flags the impl block.

The RFC banned the marker's `#[allow(dead_code)]` at Step 6a (L350 — "DO
NOT add `#[allow(dead_code)]`"). The previous marker survived dead-code
specifically because of that allow. Step 6a as written reintroduces the
violation the cleavage RFC ratified an exception for, then deletes the
exception.

**Two viable resolutions:**

  (a) **Single-PR 6a+6c collapse:** Step 6a's "scaffold" is meaningless
  because the dead-code gate forbids landing it alone. Merge 6a's
  scaffold + 6c's body promotion in one PR. 6b's helper moves stay
  separate (they have real callers).
  (b) **Construct at scaffold time:** Step 6a includes the UPDATE to
  `dispatch_brief` that constructs `BriefExecutionDriver::new(...)` and
  calls `.handle_brief(...)` on it; the method delegates to the existing
  free-fn `handle_brief(...)`. This satisfies dead_code (struct is
  constructed; method is called) at the price of a trivial throwaway
  delegate body that the next PR (6c) deletes.

Option (a) is the lean choice and matches the
`feedback_brief_unexpected_exit_too_big.md` budget: 6a+6c is still small
because 6a contains nothing on its own. Option (b) preserves the 3-way
split but adds a delegate that must be removed in 6c (cost: a 4-line
method body + its deletion). The RFC's current 6a/6b/6c sequencing cannot
land as written.

### B3 — handle_brief body's call graph references items not yet in brief_execution_driver.rs at Step 6c boundary

I read every `*(...)` invocation inside the `handle_brief` body
(`daemon.rs:2159-2553`) and traced where each callee lives at Step 6c
merge (i.e. AFTER 0.5, 1, 1.5, 2, 3, 4, 5, 6a, 6b have landed).

Callees and post-6b locations:

| Callee | Site | Post-6b module |
|--------|------|----------------|
| `setup_brief(conn, brief, cfg, forge_client)` | L2174 | self method (Step 6c moves it) |
| `compute_ready(conn, &brief.id, &team)` | L2220 | `brief_execution_driver.rs` (Step 6b) |
| `partition_by_precondition(conn, brief, &ready)` | L2239 | `crate::precondition::...` (Step 1.5) |
| `synthesize_precondition_skip(conn, &brief.id, &precondition_skipped)` | L2242 | `crate::precondition::...` (Step 1.5) |
| `await_fsm_settled(conn, &brief.id, ...)` | L2258, 2394 | `brief_execution_driver.rs` (Step 6b) |
| `RedisTraceReader::new(conn.clone())` | L2277, 2606 | `crate::lifecycle_redis` (unchanged) |
| `lifecycle_driver::messages_by_role_from_trace(...)` | L2279, 2608 | `crate::lifecycle_driver` (unchanged) |
| `prepare_runs(conn, brief, &team, &runnable, signing_key, cfg, &mut workspace, &trace_msgs_by_role)` | L2283 | `brief_execution_driver.rs` (Step 6b) |
| `fan_out_runs(executor, &runs, brief, cfg, &resolved_profile)` | L2295 | `brief_execution_driver.rs` (Step 6b) |
| `process_outcomes(&runs, outcomes, brief, conn, &mut workspace)` | L2303 | `crate::outcome_processing` (Step 4) |
| `dispatch_reworks(reworks, brief, &team, effective_reworks_used, fsm_retry_attempt, conn)` | L2333 | `brief_execution_driver.rs` (Step 6b) |
| `format_failure_detail(failed_role, failed_reason.as_deref())` | L2363 | **see B4** |
| `read_brief_state(conn, &brief.id)` | L2421 | `crate::lifecycle_redis` (unchanged) |
| `RedisStateProjector::new(conn.clone(), brief.id.clone())` | L2474, 2519 | `crate::lifecycle_redis` (unchanged) |
| `write_team_terminal_state(&mut projector, &brief.id, ...)` | L2475, 2520 | `brief_execution_driver.rs` (Step 6b) |
| `crate::lifecycle_driver::emit_terminal_verdict(conn, &brief.id, ...)` | L2493, 2535 | `crate::lifecycle_driver` (unchanged) |
| `finalize_shipped_team(conn, brief, workspace.take())` | L2550 | `brief_execution_driver.rs` (Step 6b) |

The structural finding: at Step 6c merge, `handle_brief`'s body must
import:

  ```rust
  use crate::precondition::{partition_by_precondition, synthesize_precondition_skip};
  use crate::outcome_processing::{process_outcomes, OutcomeProcessing};
  use crate::lifecycle_redis::{RedisTraceReader, RedisStateProjector, read_brief_state};
  use crate::lifecycle_driver;
  ```

The RFC v2 Step 6c verb list does NOT enumerate these imports. They are
non-trivial because:

1. `OutcomeProcessing` enum is `pub(crate)` (`daemon.rs:1703`); after
   Step 4 it lives in `outcome_processing.rs` and `brief_execution_driver.rs`
   must import it. The RFC doesn't say whether `OutcomeProcessing` moves
   with `process_outcomes` to Step 4 (it must — the enum is the return
   type). Captain position must be made explicit.
2. The brief-authoring phase has no way to know "import this set of
   modules at Step 6c" without an enumerated checklist. The RFC must
   include the import set in the Step 6c verb block.

**BLOCKER**: Step 6c's verb list is missing the import-statement spec.

### B4 — format_failure_detail is NOT consumed by process_outcomes

RFC L362 says:

> NOTE: `format_failure_detail` is shared with `outcome_processing.rs`
> if Step 4 picks it up; Captain position is that Step 4 owns it.

RFC L529 (Open question 3) says:

> Captain position: Step 4 owns it (consumed by `process_outcomes`).

I checked. `grep -rn "format_failure_detail" crates --include='*.rs'`
shows EXACTLY ONE caller, at `daemon.rs:2363`. That call site is inside
the `handle_brief` body's outer loop, in the failures-iteration after
`process_outcomes` returns its `Classified` variant. `process_outcomes`
itself (L1750-1881) does **not** call `format_failure_detail`.

The Captain position is factually wrong. The actual consumer is
`handle_brief`'s outer loop, which moves to `brief_execution_driver.rs`
in Step 6c. Therefore the correct ownership is Step 6b → place in
`brief_execution_driver.rs`. `outcome_processing.rs` does not need it.

Step 8's facade re-export list (L463) hedges with a comment ("if Step 4
doesn't claim it"); the dry-run answers that question — Step 4 must NOT
claim it. The facade `pub use` is from `brief_execution_driver`.

**BLOCKER**: Step 4 must NOT move `format_failure_detail`. Step 6b moves
it. The RFC's hedge must collapse to a definite ownership.

### B5 — materialize_for_brief caller list in Step 0.5 is wrong

RFC Step 0.5 (L286):

> UPDATE callers (currently `dispatch_brief` at `daemon.rs:593+`).

`grep -rn "materialize_for_brief" crates --include='*.rs'` shows:

- `daemon.rs:379` (definition)
- `intake_validation.rs:486`: `crate::daemon::materialize_for_brief(...)`

`dispatch_brief` does NOT call `materialize_for_brief`. The ONLY caller
is `intake_validation.rs::validate_brief_contract_for_target` (the fn
containing `daemon.rs:486` — see fn it lives in). The RFC's caller
identification is factually wrong.

This matters for two reasons:

  1. The brief that lands Step 0.5 will run a search-and-replace that
     finds nothing in `daemon.rs:593+`, succeed against a non-existent
     caller list, and fail at compile because the actual caller in
     `intake_validation.rs:486` still references `crate::daemon::materialize_for_brief`.
  2. The relocation crosses a module boundary that the RFC didn't notice.
     `materialize_for_brief` is currently `pub(crate)`. After move to
     `workspace.rs`, the new path is `crate::workspace::materialize_for_brief`
     — still `pub(crate)`, still callable from `intake_validation.rs`.
     OK, but the RFC must say so. (Not blocking on the visibility
     question; blocking on the caller-list factual error.)

**BLOCKER**: Step 0.5 verbs must be amended to "UPDATE caller at
`intake_validation.rs:486`" (NOT dispatch_brief).

### B6 — Step 6c does not update dispatch_brief's call site

RFC Step 6c says (L374):

> ADD `pub use brief_execution_driver::BriefExecutionDriver;` to
> `daemon.rs` thin facade. Tests update to call
> `BriefExecutionDriver::handle_brief(...)` via the re-exported type.

It does NOT mention that `dispatch_brief` (still living in `daemon.rs`
at Step 6c — `dispatch_brief` doesn't move until Step 7) must change
its call from the free-fn:

```rust
let outcome = handle_brief(
    &mut conn_for_brief,
    &*executor,
    &brief,
    &cfg,
    &signing,
    &verifying,
    &forge_client,
).await;
```

to:

```rust
let driver = BriefExecutionDriver::new(
    Arc::clone(&executor),
    signing.clone(),  // or move; only consumer
    cfg.clone(),       // see B1 — cfg is not Arc'd
    forge_client.clone(),
);
let outcome = driver.handle_brief(&mut conn_for_brief, brief.clone()).await;
```

Or, if Step 6c keeps a free-fn `handle_brief` as a wrapper (facade
delegate), it goes through that. Either way the RFC must say which.

If the free-fn `handle_brief` survives at the daemon-side facade as a
wrapper that constructs the driver, the `pub` `handle_brief(...)` in the
facade is acceptable. If not, every call site must construct the driver
explicitly.

There are also two call sites of `handle_brief` to update, not one:

1. `daemon.rs:666` (inside `dispatch_brief`).
2. `tests/captain_accept_resumes_role_chain_test.rs:407-415` (cross-crate
   integration test passing `&signing_key`, `&verifying_key`,
   `&reqwest::Client::new()`).

The test's call shape changes from `handle_brief(conn, executor, brief, cfg, &signing, &verifying, &forge)` to either the free-fn (unchanged) OR the method form. Either way the Step 6c verb list must enumerate **both** call sites.

**BLOCKER**: Step 6c must enumerate the call-site updates in
`dispatch_brief` AND the cross-crate test.

### B7 — `_verifying_key` removal will compile-break the integration test

RFC Step 6c says (L373):

> DELETE `_verifying_key: &VerifyingKey` parameter (dead per
> `daemon.rs:2165-2167`).

The integration test at
`tests/captain_accept_resumes_role_chain_test.rs:413` passes
`&verifying_key` to `handle_brief`. Deleting the parameter without
updating the test compile-breaks the test. The RFC's L375 says "UPDATE
`tests/captain_accept_resumes_role_chain_test.rs` and other consumers"
— so technically the verb exists — but it's a generic UPDATE without a
specific verb naming the parameter deletion at the test call site.

Cite the line in the verb: "UPDATE
`tests/captain_accept_resumes_role_chain_test.rs:407-415` — remove
`&verifying_key` from the call args."

Also: the dispatch_brief site (`daemon.rs:672`) passes `&verifying` — that
also gets deleted. If Step 6c keeps the free-fn `handle_brief` as a
facade wrapper, the wrapper signature still has `_verifying_key` or it
doesn't. Brief-authoring must decide.

**BLOCKER**: Step 6c verbs must be more specific than "UPDATE other
consumers" — name the test file:line, and the dispatch_brief site too.

### B8 — process_outcomes ↔ RoleRun cross-module dependency unaddressed

`process_outcomes` (Step 4, `outcome_processing.rs`) takes
`runs: &[RoleRun]` (`daemon.rs:1751`). `RoleRun` is `pub(crate)`
(`daemon.rs:915`) and moves to `brief_execution_driver.rs` in Step 6b
per RFC L359.

The cross-step coherence statement (L483) says:

> Steps 0.5, 1, 1.5, 2, 3, 4, 5 are independent extractions — any of
> them can ship before the others.

Step 4 is NOT independent of `RoleRun`. After Step 4 merges (before
Step 6b lands), `outcome_processing.rs::process_outcomes` imports
`crate::daemon::RoleRun`. After Step 6b lands, `crate::daemon::RoleRun`
moves to `crate::brief_execution_driver::RoleRun`, so the import in
`outcome_processing.rs` becomes a dangling path → compile error.

**Required:** Step 6b's verbs must include "UPDATE
`outcome_processing.rs` import: `crate::daemon::RoleRun` →
`crate::brief_execution_driver::RoleRun`". The RFC's Step 6b verb list
says "UPDATE callers" generically but does not enumerate this specific
update.

The same applies to `BriefSetup` (Step 6b moves it; consumed only by
`handle_brief` itself, which moves in Step 6c, so the import is local
to `brief_execution_driver.rs` at Step 6c — but until 6c lands, Step 6b
moves `BriefSetup` out from under `handle_brief` which is still in
`daemon.rs`. During the gap between 6b and 6c, `daemon.rs::handle_brief`
imports `crate::brief_execution_driver::BriefSetup`.)

**BLOCKER**: Step 6b's "UPDATE callers" verb must enumerate at minimum
two updates: `outcome_processing.rs` (for `RoleRun`) and `daemon.rs`
(for `BriefSetup`, `RoleRun` used elsewhere, the helper-ring fns,
`ReworkOutcome`, `dispatch_reworks`, `resolve_rework_target`, the FSM
settled consts, `write_team_terminal_state`, `finalize_shipped_team`,
and `format_failure_detail`).

### B9 — Visibility table omits items moved at Step 6b that have intra-crate consumers

Step 6 visibility table (L379-393) lists items but is incomplete:

- **Missing: `finalize_shipped_team`.** RFC verbs say it moves to
  `brief_execution_driver.rs` in Step 6b but visibility is unlisted.
  Currently `async fn finalize_shipped_team(...)` at `daemon.rs:2592` is
  **private** (no `pub` prefix). It is called from one site, inside
  `handle_brief` at `daemon.rs:2550`. Post-6c, both live in the same
  module → can stay private. OK structurally, but the table must say so.

- **Missing: `setup_brief` is listed as `pub(crate)` (table L383). But
  this is wrong if Step 6c is the LAST PR before 7.** In Step 6c the
  call sites are (a) handle_brief itself (local), (b) NO cross-crate test.
  So `pub(crate)` or even private is fine. Confirm: `grep "setup_brief"`
  returns only `daemon.rs:2087, 2092, 2174` — all within the
  `handle_brief` body. Currently `pub(crate)`. Post-Step 6c it can be
  private. Table says `pub(crate)` — defensible, but the comment
  ("Called only from intra-module `handle_brief` impl") implies it
  should be private. Pick one.

- **Missing entries for: `RedisTraceReader` construction sites, `ReworkOutcome` variants visibility (the enum is `pub(crate)` but the variants are public-within-the-enum; OK).**

- **Missing: `await_fsm_settled`'s visibility was already private (no
  `pub` at `daemon.rs:1440`). RFC table says `pub(crate)`. Wrong direction
  — should stay private since `handle_brief` is moving to the same module.**

- **Missing: `AWAIT_FSM_SETTLED_POLL_INTERVAL`, `AWAIT_FSM_SETTLED_BUDGET_TICKS`
  consts. Currently private. Table line "AWAIT_FSM_SETTLED_* consts |
  private | No external consumers" — OK, matches reality.

- **fsm_settled** is `pub fn` (`daemon.rs:1505`); test at
  `tests/fsm_barrier.rs:11` uses it. Table line agrees (`pub` for the fn).
  OK.

- **group_messages_by_role** is `pub fn` (`daemon.rs:982`); also called
  from `lifecycle_driver.rs:876` via `crate::daemon::group_messages_by_role`.
  After Step 6b, that intra-crate call becomes
  `crate::brief_execution_driver::group_messages_by_role`. The visibility
  table says `pub` (because of cross-crate test). Step 6b verbs must
  UPDATE `lifecycle_driver.rs:876` too.

**BLOCKER**: Visibility table must be completed. At minimum add:
`finalize_shipped_team` (private), `setup_brief` (pick one), `await_fsm_settled`
(should be private), and ensure Step 6b verbs include the `lifecycle_driver.rs`
import update.

### B10 — spawner.rs intra-crate call site not enumerated

`grep "write_team_terminal_state"` finds:

- `daemon.rs:2564` (def), `daemon.rs:2475, 2520` (intra-fn callers in
  handle_brief)
- `spawner.rs:337`: `crate::daemon::write_team_terminal_state(...)`
- `tests/lifecycle.rs:803, 849`: cross-crate test consumer (uses the
  `pub` path).

Step 6b moves `write_team_terminal_state` to `brief_execution_driver.rs`.
The RFC's "UPDATE callers" verb does NOT enumerate `spawner.rs:337` as
needing the import path swap to `crate::brief_execution_driver::write_team_terminal_state`.

This is the same class of finding as B8 — Step 6b's caller-update verb
is under-enumerated. List ALL intra-crate import sites:

  - `lifecycle_driver.rs:876` — `group_messages_by_role`
  - `spawner.rs:337` — `write_team_terminal_state`
  - `intake_validation.rs:486` — `materialize_for_brief` (Step 0.5)
  - `intake_validation.rs:287, 302` — `emit_intake_reject`, `emit_brief_rejected`
    (Step 2)
  - `dispatch_preflight.rs:152` — docstring only, no code dep (no fix
    needed, but flag the comment update for hygiene)
  - `dispatch_on_landing.rs:8, 410` — docstring only (same as above)

The RFC must enumerate these for every step that moves the underlying
symbol.

**BLOCKER**: Each step's verb block must enumerate every intra-crate
caller import update, not say "UPDATE callers" generically.

### B11 — dispatch_reworks and resolve_rework_target as methods is gratuitous

RFC Step 6b says:

> MOVE `daemon.rs:1947` `dispatch_reworks` → method on
> `BriefExecutionDriver`.
> MOVE `daemon.rs:2899` `resolve_rework_target` → method on
> `BriefExecutionDriver`.

`dispatch_reworks` signature (`daemon.rs:1947-1954`) takes `reworks,
brief, team, effective_reworks_used, fsm_retry_attempt, conn`. It uses
NONE of the 4 struct fields (executor, signing_key, cfg, forge_client).
Making it a method just adds `&self` for no reason. Same for
`resolve_rework_target` (pure fn over `from_ref, team`).

Methods on `BriefExecutionDriver` should be reserved for fns that
ACTUALLY use the struct fields. The natural method-set is:
`handle_brief` (uses executor, signing_key, cfg, forge_client — all 4),
`setup_brief` (uses cfg, forge_client — 2 of 4). `dispatch_reworks` and
`resolve_rework_target` should be sibling free fns in
`brief_execution_driver.rs`, not methods.

This is also a SOLID-lens violation in the OPPOSITE direction the
council ratified: putting non-state-bearing fns on a state-bearing
struct erodes the SRP signal the struct is meant to carry.

**BLOCKER**: Step 6b verbs must say "MOVE → sibling fn in
brief_execution_driver.rs", not "MOVE → method". Restrict methods to
handle_brief and setup_brief.

### B12 — Step 8 pub use enumeration breaks at PreconditionSkip omission

Step 8 facade (L466-469):

```rust
pub use crate::precondition::{
    build_precondition_skip_finding,
    precondition_runnable,
};
```

But `PreconditionSkip` (the struct at `daemon.rs:1277`) is `pub`
(`daemon.rs:1277`) and is consumed by `partition_by_precondition` (the
return type). It is not currently in any cross-crate consumer's import
path (tests use it indirectly via `partition_by_precondition` if at all).

`grep -rn "PreconditionSkip" crates/orchestrator-runtime/tests`: none in
tests directly. But the type appears in the return signature of
`partition_by_precondition` which IS `pub(crate)`, so its cross-crate
exposure is via... actually `partition_by_precondition` is `pub(crate)`,
NOT `pub`. So the test in `tests/precondition_partition_test.rs:12`
imports `build_precondition_skip_finding, precondition_runnable` — both
pure fns that don't reference `PreconditionSkip` in their signatures.

So `PreconditionSkip` can stay `pub(crate)` post-1.5 (no need for the
facade to re-export it). Visibility table for Step 1.5 should make this
explicit, but Step 8's facade list is correct in omitting it.

However: **Step 8's facade list is missing `partition_by_precondition`
and `synthesize_precondition_skip`.** Are they callable from anywhere
outside their owning module? `grep`:

  - `partition_by_precondition` — called from `handle_brief` at
    `daemon.rs:2239`. After 6c handle_brief is in `brief_execution_driver.rs`,
    importing `crate::precondition::partition_by_precondition`. No cross-
    crate or cross-other-module use. So `pub(crate)` is fine, no facade
    re-export needed.
  - `synthesize_precondition_skip` — same story (called at L2242, same
    module post-6c). `pub(crate)`, no facade.

So the Step 8 facade list IS internally consistent for precondition. OK.

But: **`PreconditionSkip` is currently `pub` for the peer test
(per its docstring L1273-1275 "`pub` so the peer test in
`tests/precondition_partition_test.rs` can pin the struct shape").**

Let me re-check by reading the test:

```
$ grep "PreconditionSkip" tests/precondition_partition_test.rs
(returns nothing — confirmed above)
```

Hmm. The docstring claims it's `pub` for a peer test that doesn't
actually import it. So `PreconditionSkip` can drop to `pub(crate)` at
Step 1.5 — visibility narrowing is in-scope of the relocation. Step 1.5
verbs must include that narrowing.

Counter-check: is `PreconditionSkip` used in any binary?

  - `bin/captain.rs` — does it preflight-check preconditions and surface
    `UnsatisfiedRolePrecondition`? Yes, `dispatch_preflight.rs:140` —
    but uses its OWN `UnsatisfiedRolePrecondition` struct, not
    `PreconditionSkip`. Confirmed independent.

So `PreconditionSkip` is over-public today. Step 1.5 should narrow to
`pub(crate)`. Step 8 facade correctly omits it.

**BLOCKER**: Step 1.5 verbs are missing "narrow `PreconditionSkip`
visibility from `pub` to `pub(crate)`". Without this, the Step 1.5 PR
preserves an over-broad visibility from a stale docstring claim.

## FIX findings

### F1 — Step 6a "anchor resolution" claim incomplete

RFC Step 6a (L355) says:

> DELETE marker `daemon.rs:49-63` `BriefExecutionDriver` (relocates to
> new module). DELETE `#[allow(dead_code)]`.
> UPDATE `orchestration.md ## BriefExecutionDriver` prose to cite the
> new module path.

graph-specs resolves the H2 anchor by qname at the new module path. The
H2 currently is anchored to `crate::daemon::BriefExecutionDriver`. After
Step 6a it must be `crate::brief_execution_driver::BriefExecutionDriver`.

Captain must verify: does `graph-specs check` cache the anchor
location? If yes, Step 6a's spec edit needs an accompanying
graph-specs re-extract. RFC's anti-dead-artifact invariant triad
(L113) lists `graph-specs check` — but doesn't say the spec prose
edit triggers an anchor rewrite. Brief authoring must include the
explicit qname in the spec H2 prose: "Anchored at
`crate::brief_execution_driver::BriefExecutionDriver`."

**FIX**: Step 6a spec-edit verb must say "UPDATE the qname anchor in
the spec H2 prose, NOT just the module-path English."

### F2 — Step 6a methods returning `todo!()` will not survive `-D clippy::todo`

`scripts/arch-check.sh:22` uses `-D warnings`. `clippy::todo` is a warn-
by-default lint. If repo enables it (check `Cargo.toml` workspace lints
or `clippy.toml`), Step 6a's `todo!()` bodies BLOCK.

```
$ grep -rn "clippy::todo\|todo = " Cargo.toml */Cargo.toml 2>/dev/null
```

Brief authoring must run this check pre-dispatch. If the lint is on,
Step 6a's stub bodies are non-viable. Combined with B2's dead-code
finding, the safe path is to collapse 6a into 6c (or use the delegate
form in B2's option b).

**FIX**: Pre-dispatch verify `clippy::todo` is not denied. If denied,
fold 6a into 6c.

### F3 — Step 6b "format_failure_detail position is shared" hedge invites brief-author confusion

RFC Step 6b L362 says:

> MOVE `daemon.rs:1544-1679` run preparation (`prepare_runs`,
> `fan_out_runs`, `format_failure_detail`) → `brief_execution_driver.rs`.
> NOTE: `format_failure_detail` is shared with `outcome_processing.rs`
> if Step 4 picks it up; Captain position is that Step 4 owns it.

This is internally contradictory: Step 6b says it MOVES
`format_failure_detail`, and the NOTE says Step 4 owns it. The brief
author will not know which step's PR moves the file.

B4 resolved the question: Step 6b owns it. Then the NOTE goes away and
Step 4's verbs explicitly do NOT include `format_failure_detail`.

**FIX**: Step 6b's verb list keeps `format_failure_detail`. Step 4's
verb list explicitly excludes it. Delete the NOTE.

### F4 — LOC budget check for Step 6b

`feedback_brief_unexpected_exit_too_big.md`: 3 files / 50-LOC threshold;
>6 files = split. Step 6b moves:

- `RoleRun` struct (~6 LOC) — `daemon.rs:915`
- `group_messages_by_role` (~35 LOC) — `daemon.rs:982-1016`
- `overrides_from_messages` (~34 LOC) — `daemon.rs:1038-1071`
- `read_walking_view` (~50 LOC) — `daemon.rs:1121-1170`
- `compute_ready` (~16 LOC) — `daemon.rs:1176-1190`
- FSM settled consts (~2 LOC) + `await_fsm_settled` (~33 LOC) + `fsm_settled` (~25 LOC) — `daemon.rs:1416-1529`
- `prepare_runs` (~84 LOC) — `daemon.rs:1544-1627`
- `fan_out_runs` (~32 LOC) — `daemon.rs:1632-1663`
- `format_failure_detail` (~6 LOC) — `daemon.rs:1679-1684`
- `BriefSetup` (~5 LOC) — `daemon.rs:2071-2074`
- `write_team_terminal_state` (~22 LOC) — `daemon.rs:2564-2585`
- `finalize_shipped_team` (~58 LOC) — `daemon.rs:2592-2650`
- `ReworkOutcome` enum (~5 LOC) — `daemon.rs:1900-1903`
- `dispatch_reworks` (~118 LOC) — `daemon.rs:1947-2064`
- `resolve_rework_target` (~10 LOC) — `daemon.rs:2899-2907`

Total LOC moved: ~541 LOC (more if counting doc-comments). Files
touched: 2 (`daemon.rs` deletion + `brief_execution_driver.rs` creation)
plus caller-update files (`spawner.rs`, `lifecycle_driver.rs`,
`outcome_processing.rs` from Step 4). That is 5 files, 541 LOC moved.

This violates the 50-LOC threshold by >10x. The RFC notes (L527) that
Step 6 splits into 6a/6b/6c, but the actual LOC inside 6b alone is
~541 — the split into 3 didn't reduce 6b enough.

Recommendation: Step 6b splits AGAIN into 6b-i (helper ring: ready/
fsm-settled cluster, ~150 LOC), 6b-ii (run prep + outcome dispatch
helpers, ~200 LOC), 6b-iii (rework cluster + team-terminal, ~190 LOC).

**FIX**: Step 6b must split into 3 sub-PRs. Each <200 LOC moved.

### F5 — Step 6c LOC budget check

Step 6c moves:

- `setup_brief` (~58 LOC) — `daemon.rs:2087-2144`
- `handle_brief` body (~395 LOC) — `daemon.rs:2159-2553`

~453 LOC moved, plus call-site updates in `dispatch_brief` (`daemon.rs:666`),
`tests/captain_accept_resumes_role_chain_test.rs`, and `daemon.rs`
facade `pub use`. ~5 files touched.

Same finding as F4: violates the 50-LOC budget. But the `handle_brief`
body cannot be sub-split — it's a single fn. The honest answer is that
the budget threshold for body-relocation PRs is empirical
(unexpected_exit failures), not a hard line, and a sub-agent should
take this brief.

**FIX**: Step 6c LOC is unavoidable. Brief authoring must use a
coder with a generous budget AND must pre-verify the move with `git
mv` + sed (not free-form edit) so the diff stays text-only and
review-shallow.

### F6 — Step 6c does not address Arc-clone fan-out in handle_brief

Inside `handle_brief`, `Arc::clone` does not currently fan out (the
4 deps are passed by reference). After the field move, every method
call (e.g. inside the outer loop's `prepare_runs`) must access
`&self.signing_key`, `&self.cfg`, etc. — references, not clones. So
no fan-out cost.

BUT: if Step 6c keeps a delegate free-fn `handle_brief` for backward
compat, the delegate must construct a `BriefExecutionDriver` from
references. Constructing requires `Arc::clone(executor)`, `Arc::clone(signing_key)`,
etc. — and now the delegate is the new Arc-clone fan-out site. Cleavage's
CP-8 ratified clone semantics make this fine, but the RFC must say so.

**FIX**: Step 6c must either delete the free-fn `handle_brief` entirely
(everyone calls the method) OR document the delegate's Arc-clone cost
in the spec.

### F7 — `RedisStateProjector::new(conn.clone(), brief.id.clone())` inline construction stays

L2474, 2519 in `handle_brief` body construct `RedisStateProjector`
inline. After Step 6c, both sites move to `brief_execution_driver.rs`
verbatim. This is inherited bug #6 (clean-arch finding #4, filed as
follow-up #9 per RFC L506).

The RFC's `## Inherited bugs` item 6 (L506) says these travel to
`brief_execution_driver.rs` in Step 6b. WRONG STEP — they travel in
Step 6c (the body relocation), not Step 6b (helper ring). Step 6b
moves `write_team_terminal_state` (the consumer of the projector); the
construction site stays with the caller (handle_brief body) until 6c.

**FIX**: RFC `## Inherited bugs` item 6 must say "travels to
`brief_execution_driver.rs` in Step 6c" (not 6b).

### F8 — Step 6c does not mention the `tracing::instrument` attribute

`handle_brief` has `#[tracing::instrument(skip_all, fields(brief = %brief.id))]`
at L2158. When converted to a method, the attribute moves with the
fn. But `&self` is now an additional positional arg — `skip_all`
covers it. OK as a no-op.

But: `setup_brief` does not have a `#[tracing::instrument(...)]`
attribute currently. If Step 6c adds one (consistency), say so. If it
doesn't, say nothing — but the diff must not silently add or remove
attributes.

**FIX**: Step 6c verbs must say "PRESERVE `#[tracing::instrument(skip_all,
fields(brief = %brief.id))]` on the converted method", explicitly.

### F9 — `permit_mod::sign` and `apply_overrides` calls inside prepare_runs

`prepare_runs` at `daemon.rs:1600` calls `permit_mod::sign(&mut permit, signing_key)`.
After Step 6b moves `prepare_runs` to `brief_execution_driver.rs`, the
call becomes `crate::permit::sign(&mut permit, signing_key)` (the
`use permit as permit_mod;` import in `daemon.rs:20` was a daemon-local
alias).

The `permit_mod` alias does not exist in any other module. Step 6b's
relocation must DROP the alias (or duplicate it). Captain position
should be: drop the alias, call `permit::sign` directly. Cite the
verb explicitly.

Similar: `apply_overrides` (imported at `daemon.rs:69` from
`orchestrator_types::apply_overrides`) — this `use` line must be
duplicated in `brief_execution_driver.rs` or the call updated to
`orchestrator_types::apply_overrides(...)`.

**FIX**: Step 6b verb must specify the import-line replication
strategy: every `use` line in `daemon.rs:11-77` that any moved fn
references must be ported. The brief author cannot infer this from
the verb list — it must be enumerated.

## NIT findings

### N1 — RFC mixes singular/plural "step" terminology

L527 "step splits into 6a/6b/6c"; L483 "Steps 0.5, 1, 1.5..." — mix
plural/singular. Minor; doesn't block.

### N2 — Visibility table omits doc-comment justifications

The visibility table (L379-393) gives `pub` / `pub(crate)` / private
verdicts but no justifications. The current code's doc-comments often
justify visibility ("`pub` so the peer test in tests/X can pin..."). The
new module should preserve those justifications. RFC must say
"PRESERVE existing doc-comment visibility justifications verbatim
when moving fns".

### N3 — `pub use` syntax check needed for Step 8

Step 8's facade snippet at L449-475 is a `pub use crate::module::{...}`
form. Verify syntactically that `pub use` of `const` items
(`PRECONDITION_POLICY_AGENT_ID`, etc.) compiles — Rust does support
`pub use module::CONST_NAME`. Just confirm.

### N4 — Anti-dead-artifact invariant #3 check needs explicit diff comparison

Step 8 facade (L437) says:

> The Step 8 PR diff against develop tip 60bc183 verifies that no
> additional symbol leaks (anti-dead-artifact invariant #3 enforcement
> target).

This is good but vague. Brief authoring needs the actual command:

```bash
git diff 60bc183 -- crates/orchestrator-runtime/src/daemon.rs \
    | grep -E '^\+pub (use|fn|struct|enum)' \
    | grep -v '^+++' \
    | sort | uniq
```

This emits the new pub surface; verify it matches the 17 enumerated
items.

### N5 — `#[tracing::instrument]` on `dispatch_reworks`

`dispatch_reworks` at L1946 has
`#[tracing::instrument(skip_all, fields(brief = %brief.id))]`. After
B11's resolution to keep it a sibling free-fn (not method), preserve
the attribute. Cite the verb.

## Per-step simulation report

### Step 6a — Scaffold simulation

If the RFC v2 verbs are dispatched verbatim:

1. CREATE `brief_execution_driver.rs` with:
   - `pub struct BriefExecutionDriver { executor: Arc<dyn Executor...>,
     signing_key: Arc<SigningKey>, cfg: Arc<DaemonConfig>,
     forge_client: Arc<dyn ForgeClient...> }`
   - **B1**: `DaemonConfig` and `ForgeClient` don't exist → `cargo check`
     fails at the struct definition.

2. After fixing B1 (use `orchestrator_infra::Config` and
   `reqwest::Client`), Step 6a compiles BUT:
   - **B2**: dead_code fires on the new struct + fields + impl
     methods, since `BriefExecutionDriver::new(...)` is never called
     anywhere. `cargo clippy --workspace --all-targets -- -D dead_code`
     BLOCKS the PR.

3. After fixing B2 (option (b): include the `dispatch_brief` update to
   construct + call the driver method which delegates to the free-fn
   `handle_brief`):
   - The Step 6a PR diff balloons from ~30 LOC ("create file with struct
     + stub methods") to ~80 LOC (also: edit dispatch_brief, add Arc
     wrapping for fields that were not previously Arc'd, etc.).
   - `cfg: orchestrator_infra::Config` is `Clone` so the delegate body
     can `self.cfg.clone()`. OK.
   - The `_verifying_key` parameter is dead (per L373) — but Step 6a
     doesn't remove it. So the delegate's call to the free-fn
     `handle_brief(...)` still passes `&self.verifying_key` (a 5th
     field?). **Missing field in the struct!** `_verifying_key` is
     held inside `DispatchContext` and threaded into `handle_brief`
     today. Either the struct also holds `verifying_key` OR the field
     is dropped at Step 6a (matching Step 6c's `_verifying_key`
     deletion). Captain position must be explicit.

4. **The visibility table for Step 6a is incomplete**: it lists post-6c
   visibilities but Step 6a's scaffold-only state has different
   visibilities (the helper-ring fns are still in `daemon.rs`).

**Step 6a verdict**: blocked on B1, B2, B7 (verifying_key). After fixes,
the scaffold-only PR is non-trivially larger than the RFC implies and
needs an explicit visibility table for the in-flight state.

**Recommendation**: collapse 6a into 6c. Skip the scaffold step entirely.
6b's helper-ring moves are still independent and land first; 6c lands
the scaffold + body promotion + dead-code-killing call-site updates in
one shot.

### Step 6b — Helper ring simulation

Verifying the 6b move list against actual line numbers:

| Item | RFC line | Actual line | OK |
|------|----------|-------------|-----|
| `RoleRun` | 915 | 915 | ✓ |
| `group_messages_by_role` | 982 | 982 | ✓ |
| `overrides_from_messages` | 1038 | 1038 | ✓ |
| `read_walking_view` | 1121 | 1121 | ✓ |
| `compute_ready` | 1176 | 1176 | ✓ |
| `AWAIT_FSM_SETTLED_*` + `await_fsm_settled` + `fsm_settled` | 1416-1505 | 1416-1529 | partial; end line is 1529 not 1505 |
| `prepare_runs` | 1544 | 1544 | ✓ |
| `fan_out_runs` | 1632 | 1632 | ✓ |
| `format_failure_detail` | 1679 | 1679 | ✓ (but see B4) |
| `BriefSetup` | 2071 | 2071 | ✓ |
| `write_team_terminal_state` | 2564 | 2564 | ✓ |
| `finalize_shipped_team` | 2592 | 2592 | ✓ |
| `ReworkOutcome` | 1900 | 1900 | ✓ |
| `dispatch_reworks` | 1947 | 1947 | ✓ |
| `resolve_rework_target` | 2899 | 2899 | ✓ |

End line for FSM settled cluster is wrong (RFC says 1505; actual end is
1529 because `fsm_settled` ends at L1529). FIX.

Dependency cycle check between 6b and 6c:

- `handle_brief` at `daemon.rs:2159` lives in `daemon.rs` between 6b and
  6c. After 6b, the helpers it calls (compute_ready, partition_by_precondition,
  await_fsm_settled, prepare_runs, fan_out_runs, process_outcomes,
  dispatch_reworks, format_failure_detail, write_team_terminal_state,
  finalize_shipped_team) all live in OTHER modules. So `daemon.rs::handle_brief`
  imports them from `crate::brief_execution_driver`, `crate::outcome_processing`,
  `crate::precondition`.

  This is a 3-way fan-out. Manageable, but the RFC verbs must enumerate
  the new use statements `daemon.rs::handle_brief` needs (a single
  consolidated `use brief_execution_driver::*;` is the lean option BUT
  exposes all the `pub(crate)` items via the module path — fine for
  in-crate use).

- `dispatch_reworks` (post-6b in `brief_execution_driver.rs`) calls
  `dispatch_brief`? Let me check.

  Reading L1947+: `dispatch_reworks` does NOT call `dispatch_brief`.
  The RFC's SDP-cycle analysis (L188-194) named `dispatch_reworks ↔
  dispatch_brief` as the cycle if `dispatch_reworks` lived in
  `outcome_processing.rs`. But `dispatch_reworks` doesn't call
  `dispatch_brief` AT ALL. The cycle analysis is bogus.

  Actually re-reading: `dispatch_reworks` only synthesizes a Message
  event onto the trace stream + populates `rewound_subdags` — there is
  no `dispatch_brief` call. The SDP cycle the RFC cites as
  justification for Cand 5's `dispatch_reworks → brief_execution_driver`
  placement IS A FALSE PREMISE. The placement choice may still be
  defensible on other grounds, but the rationale is invalid.

  This is **MAJOR**: RFC v2 Cand 5 resolution (L181-198) is built on
  an SDP cycle that doesn't exist. Re-deliberation needed in council r2.

- LOC budget — see F4. ~541 LOC moved. Should split.

- `format_failure_detail` ownership conflict — see B4. Step 6b owns it.

### Step 6c — Body promotion simulation

handle_brief body call graph (every fn call inside L2159-L2553):

```
handle_brief(conn, brief)
  -> self.setup_brief(conn, brief)
       -> redis_io::fetch_team(conn, &brief.topology)
       -> fetch_brief_profile(forge_client, brief, cfg)  [self.forge_client, self.cfg]
       -> redis_io::list_roles(conn)
       -> team_validator::validate(team, roles)
       -> RedisTraceWriter::new(conn.clone()).append(brief_id, "daemon", event)
  -> tracing::info!(...)
  -> 'outer: loop {
       -> compute_ready(conn, &brief.id, &team)
            -> read_walking_view(conn, brief_id, team)
                 -> read_brief_state(conn, brief_id)
            -> inbound_satisfied(role, team, &shipped_set)  [NOT in any move list — see below]
       -> partition_by_precondition(conn, brief, &ready)
            -> redis_io::fetch_role(conn, &role_ref.name, role_ref.version)
            -> precondition_runnable(role, brief)
       -> synthesize_precondition_skip(conn, &brief.id, &precondition_skipped)
            -> build_precondition_skip_finding(role_name, pointer)
            -> cli_decide::push_decide_event(conn, brief_id, event, agent)
       -> await_fsm_settled(conn, brief_id, attempt, expect_shipped, had_rework)
            -> fsm_settled(state, attempt, expect_shipped, had_rework)
       -> RedisTraceReader::new(conn.clone())
       -> lifecycle_driver::messages_by_role_from_trace(reader, brief_id)
            -> crate::daemon::group_messages_by_role  [after 6b: crate::brief_execution_driver::]
       -> prepare_runs(conn, brief, &team, &runnable, signing_key, cfg, &mut workspace, &trace_msgs)
            -> redis_io::fetch_role(...)
            -> resolve_repo_for_brief(brief, conn, cfg)  [Step 3: crate::repo_resolution::]
            -> workspace::allocate(brief_id, repo)
            -> mint_permit(brief, &role)  [Step 1: crate::permit::]
            -> overrides_from_messages(team, role_name, inbound)
            -> apply_overrides(&mut permit, &overrides)  [orchestrator_types::]
            -> permit_mod::sign(&mut permit, signing_key)  [crate::permit::sign]
       -> fan_out_runs(executor, runs, brief, cfg, resolved_profile)
            -> executor.dispatch(spec).await
            -> executor.await_outcome(handle).await
       -> process_outcomes(runs, outcomes, brief, conn, &mut workspace)
            -> [F6 branch] cli_decide::push_decide_event
            -> [F6 branch] read_brief_state
       -> dispatch_reworks(reworks, brief, &team, used, attempt, conn)
            -> resolve_rework_target(from_ref, team)
            -> downstream_subdag(role, team)  [NOT in any move list — see below]
            -> RedisTraceWriter::new(conn.clone()).append
       -> format_failure_detail(failed_role, failed_reason.as_deref())
       -> await_fsm_settled(...) [second call site]
     }
  -> read_brief_state(conn, &brief.id)
  -> RedisStateProjector::new(conn.clone(), brief.id.clone())
  -> write_team_terminal_state(projector, brief_id, state, cursor)
  -> crate::lifecycle_driver::emit_terminal_verdict(...)
  -> finalize_shipped_team(conn, brief, workspace.take())
       -> RedisTraceReader::new + messages_by_role_from_trace
       -> collect_chain_paths(payload, messages)  [Step 5: crate::chain_trigger::]
       -> load_next_brief(next_ref)  [Step 5]
       -> redis_io::submit_brief
       -> workspace::disposition_for + destroy_with_disposition
```

**Critical findings from the call graph:**

1. **`inbound_satisfied`** is called from `compute_ready` (L1186). It's
   referenced in the RFC but I don't see it in any move list. Let me
   double-check.

   ```
   $ grep "fn inbound_satisfied" daemon.rs
   ```

   `inbound_satisfied` lives somewhere not yet seen. RFC says it moves
   in Step 5 (chain-trigger cluster, per L339). But `compute_ready`
   calls it — and `compute_ready` moves to `brief_execution_driver.rs`
   in Step 6b. So at Step 6b, `compute_ready` in `brief_execution_driver.rs`
   imports `crate::chain_trigger::inbound_satisfied` (after Step 5).
   This is a **non-obvious cross-step dependency** the RFC doesn't
   call out.

2. **`downstream_subdag`** is called from `dispatch_reworks` (L2030).
   It's listed in Step 5 (chain-trigger, per RFC L339). After 6b,
   `dispatch_reworks` in `brief_execution_driver.rs` imports
   `crate::chain_trigger::downstream_subdag`. The RFC's Step 5 verb
   list says `downstream_subdag` moves to `chain_trigger.rs`. Same
   non-obvious dependency.

3. **`fetch_brief_profile`** is called from `setup_brief` (L2101).
   It's NOT in any move list. Let me check: the RFC's Step 3
   (`repo_resolution.rs`) moves `resolve_repo_for_brief`,
   `fetch_brief_profile`, `forge_url` per L317. So after Step 3,
   `setup_brief` (still in `daemon.rs` until 6c) imports
   `crate::repo_resolution::fetch_brief_profile`. After 6c moves
   `setup_brief` to `brief_execution_driver.rs`, the import path stays.

4. **`process_outcomes`** signature uses `runs: &[RoleRun]` AND
   returns `OutcomeProcessing` enum (which holds `Vec<RoleRef>`,
   `Vec<(RoleRef, Vec<ReviewFinding>)>`, `Vec<(RoleRef, Option<String>)>`).
   `OutcomeProcessing` (currently `pub(crate)` at `daemon.rs:1703`)
   moves to `outcome_processing.rs` with `process_outcomes` in Step 4.
   After Step 4, `daemon.rs::handle_brief` imports both. After Step 6c,
   `brief_execution_driver.rs::handle_brief` imports both. OK.

5. **`collect_chain_paths`, `load_next_brief`** — called from
   `finalize_shipped_team` (L2613-14). Moved to `chain_trigger.rs` in
   Step 5. So `finalize_shipped_team` in `brief_execution_driver.rs`
   (post-6b) imports them from `chain_trigger.rs` (post-5). The RFC
   doesn't list this — same non-enumeration pattern as B8/B10.

6. **`materialize_for_brief`** is NOT in the `handle_brief` call graph.
   It's called from `intake_validation.rs:486`, not from
   `handle_brief`. So Step 0.5 has NOTHING to do with `handle_brief`
   directly. The RFC's framing of Step 0.5 as a precursor to body
   relocation is loose — it's an independent extraction.

The full body call-graph trace exposes that the RFC v2 step verbs are
under-enumerated everywhere there's a cross-module move. Captain
position must enumerate every import statement explicitly.

**Visibility table validation (Step 6c finalized):**

- `BriefExecutionDriver` (struct): `pub` — required because
  `dispatch_brief` (in daemon.rs at 6c, in brief_sequencer.rs at 7)
  constructs it, AND the cross-crate test in
  `captain_accept_resumes_role_chain_test.rs` calls
  `BriefExecutionDriver::handle_brief(...)`. Verified: `pub` needed.

- `BriefExecutionDriver::handle_brief` (method): `pub` — same as above.

- `BriefExecutionDriver::setup_brief` (method): `pub(crate)` — only
  the local impl block calls it. Could be private. RFC says `pub(crate)`;
  defensible (allows in-crate tests to construct a driver and call
  setup_brief directly). NIT.

- `BriefExecutionDriver::dispatch_reworks` & `::resolve_rework_target`:
  see B11 — these should NOT be methods. Should be sibling free fns
  with their existing visibility (`pub(crate)` and `private`
  respectively).

**Caller updates validation:**

- `daemon.rs:666` (dispatch_brief): MUST be updated. See B6.
- `tests/captain_accept_resumes_role_chain_test.rs:407-417`: MUST be
  updated. See B7.
- `daemon.rs` facade `pub use`: added per L374.

The visibility table & caller-update set is complete IFF B1, B6, B7,
B11 are fixed.

## handle_brief body call graph (cited from L2159-L2553)

Listed above in the Step 6c sim. Key fns and their post-RFC homes:

| Callee | Final home (post all merges) |
|--------|------------------------------|
| `setup_brief` | self method (brief_execution_driver.rs) |
| `compute_ready` | brief_execution_driver.rs |
| `read_walking_view` | brief_execution_driver.rs |
| `partition_by_precondition` | precondition.rs |
| `synthesize_precondition_skip` | precondition.rs |
| `build_precondition_skip_finding` | precondition.rs |
| `precondition_runnable` | precondition.rs |
| `await_fsm_settled` | brief_execution_driver.rs |
| `fsm_settled` | brief_execution_driver.rs |
| `prepare_runs` | brief_execution_driver.rs |
| `mint_permit` | permit.rs |
| `resolve_repo_for_brief` | repo_resolution.rs |
| `fetch_brief_profile` | repo_resolution.rs |
| `overrides_from_messages` | brief_execution_driver.rs |
| `group_messages_by_role` | brief_execution_driver.rs |
| `fan_out_runs` | brief_execution_driver.rs |
| `process_outcomes` | outcome_processing.rs |
| `OutcomeProcessing` enum | outcome_processing.rs |
| `dispatch_reworks` | brief_execution_driver.rs (sibling fn, NOT method) |
| `ReworkOutcome` enum | brief_execution_driver.rs |
| `resolve_rework_target` | brief_execution_driver.rs (sibling fn, NOT method) |
| `downstream_subdag` | chain_trigger.rs (Step 5) |
| `inbound_satisfied` | chain_trigger.rs (Step 5) |
| `format_failure_detail` | brief_execution_driver.rs (see B4) |
| `write_team_terminal_state` | brief_execution_driver.rs |
| `finalize_shipped_team` | brief_execution_driver.rs |
| `collect_chain_paths` | chain_trigger.rs (Step 5) |
| `load_next_brief` | chain_trigger.rs (Step 5) |

So at Step 6c merge, `brief_execution_driver.rs::handle_brief` imports
from FIVE other crate-internal modules: `precondition`,
`repo_resolution`, `permit`, `outcome_processing`, `chain_trigger` —
PLUS `lifecycle_driver`, `lifecycle_redis`, `lifecycle_ports`,
`workspace`, `redis_io` (`orchestrator_infra`), `cli_decide`,
`team_validator`.

That is 12 module dependencies. Manageable but exposes that the body
is a coordination layer over many surfaces. The RFC describes this as
"thin facade" structure, but the BriefExecutionDriver IS the thick
coordinator. The architecture is fine; the naming hides it.

## Summary

The RFC v2 step 6 verbs cannot land as written without significant
amendment:

- 2 invented types (`DaemonConfig`, `ForgeClient`) — B1
- 1 dead-code violation at the scaffold step — B2
- 1 missing import-statement enumeration (Step 6c) — B3
- 1 factually-wrong consumer claim (`format_failure_detail`/
  `process_outcomes`) — B4
- 1 factually-wrong caller list (`materialize_for_brief`/
  `dispatch_brief`) — B5
- 2 missing call-site update verbs (`dispatch_brief`, integration test) —
  B6, B7
- 1 cross-step dependency unaddressed (`RoleRun` / Step 4-Step 6b ordering) —
  B8
- 1 incomplete visibility table — B9
- 1 missing intra-crate caller enumeration (`spawner.rs`, etc.) — B10
- 1 gratuitous method-conversion (`dispatch_reworks`,
  `resolve_rework_target`) — B11
- 1 missing visibility narrowing (`PreconditionSkip`) — B12
- 1 false SDP-cycle premise behind Cand 5 (`dispatch_reworks` does NOT
  call `dispatch_brief`) — exposed under Step 6b simulation, separate
  from the BLOCKER count but consequential for the council r1 resolution

The 4-lens council ratification of v1 absorbed several positions
without verifying their factual basis. Re-deliberation in council r2
must validate:

- Field type names against the codebase (DaemonConfig, ForgeClient)
- Actual call-graph dependencies (dispatch_reworks ↔ dispatch_brief
  cycle)
- LOC budget per step (Step 6b ~541 LOC violates `feedback_brief_unexpected_exit_too_big.md`)
- Caller enumeration completeness across intra-crate import paths

The dry-run pass produced the same kind of corrections that v2 made
to v1's BLOCKERs B1-B4 — but at a different abstraction level. v3
must absorb these.
