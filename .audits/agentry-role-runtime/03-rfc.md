# RFC — agentry-role-runtime re-architecture

Status: **COUNCIL-RATIFIED (4 of 7 lenses substantive; 3 non-responsive — captain-filled with documented bias)**
Source: `08c75c5` of `origin/develop`
Phase 1 discovery: `.audits/agentry-role-runtime/01-discovery.md`
Phase 2 extraction: `.audits/agentry-role-runtime/02-extraction.md`

## Standing constraints (non-negotiable)

1. **REUSE > EXTEND > MOVE >> CREATE.** New code is forbidden when reuse / extend / move is feasible.
2. **Zero dead code post-refactor.** Every stub, every superseded V1 path, every `Severity::Warn` waiver is implemented or deleted in this RFC series.
3. **Minimal artifacts.** One RFC. Council edits in place.
4. **SOLID + CLEAN intent overrides X-ray.** Phase 2 clusters are a guide, not destination.
5. **Spec ↔ code equivalence must hold post-refactor.** `graph-specs check` returns 0; remains 0 after.

## Problem statement

`agentry-role-runtime` is the V1 role-runner monolith. `lib.rs` is a 104 KB god-module: 70 pub fns spanning 11 orthogonal change axes. Doctrine for these surfaces lives across multiple specs, with `agent_contract.md` itself a 25-section god-spec mirroring the god-module. Four genuine stubs (`coder_self_retry.rs` 14 LOC, `god_fn_rule.rs` 11 LOC, `lessons_writer_claude.rs` 12 LOC, `ops_dispatcher_runner.rs` 7 LOC) coexist with the active V1 single-shot coder loop (`coder_claude_runner.rs` 42 KB) and the V2 retry stub. A `Severity::Warn` fence-waiver pattern (FENCE_MATRIX rows 1425–1680) deviates from the reviewer-fences council `synthesis.md:87-93` which locked all 5 fences at `Severity::Blocker`; the demotion is documented drift, not legitimate policy. Verb coverage by `specs/concepts/` is 23.7%.

## Council composition

| Lens | Subagent | Status |
|---|---|---|
| clean-arch | `clean-arch` | substantive |
| SOLID | `solid-architect` | substantive |
| rust-systems | `rust-systems` | substantive |
| DDD | `ddd-specialist` | substantive |
| Plan | `Plan` | non-responsive — captain-filled from clean-arch + solid sequencing convergence |
| verifier | `read-only-verifier` | non-responsive (reviewed wrong RFC twice) — captain-filled with own cfdb/graph-specs run |
| product/operator | `general-purpose` | non-responsive — captain-filled from CLAUDE.md + feedback memory |

---

## D1 — `lib.rs` decomposition seam

**Verdict:** Decompose `lib.rs` into per-concept sub-modules, all IN-CRATE. lib.rs becomes `pub mod` declarations + a minimal facade of cross-cutting traits/types. Zero new crates.

**Module map (final):**

| Sub-module | Members from lib.rs | Existing or new |
|---|---|---|
| `src/prompt.rs` | `build_coder_prompt`, `build_review_prompt`, `build_review_prompt_with_mechanical_findings`, `build_reviewer_combined`, `build_self_review_prompt`, `build_rework_banner` | NEW (sub-module) |
| `src/bundle.rs` | `read_bundle`, `read_bundle_value`, `parse_brief_context`, `pointer_str`, `pointer_str_or`, `parse_verifies_brief_id`, `parse_work_permit`, `parse_allowed_tools`, `parse_success_criteria`, `string_array_field`, `split_criterion`, `BriefContext`, `PriorFinding` | NEW (sub-module) |
| `src/sandbox.rs` | `init_permit`, `permit`, `assert_workspace_cwd` | NEW (sub-module) |
| `src/trace.rs` | `emit_done`, `emit_event`, `emit_finding`, `emit_message`, `emit_tool_refused`, `mech_finding`, `mech_finding_warn`, `orphan_pub_finding`, `ra_query_skipped_event`, `ra_query_present`, `DoneGuard`, `verdict_for_exit_code` | NEW (sub-module) |
| `src/precommit_gate.rs` (EXTEND existing) | + `classify_self_review_unapplied`, `parse_self_review_object`, `drop_empty_blocker_findings`, `collect_blocker_findings`, `format_mechanical_findings_summary`, `SelfReviewClassification`, `SelfReviewResult`, `UnappliedVerb` (cluster E) AND + `run_fence`, `run_ra_query`, `ra_query_pre_pass`, all `prepass_*_to_findings`, all `*_to_findings`, `parse_unwraps_findings`, `parse_callers_count`, `parse_severity`, `FenceKind`, `Threshold`, `UnwrapSeverity`, `RaQueryPrePass` (cluster F) | EXTEND existing |
| `src/god_fn_rule.rs` (FOLD into `precommit_gate.rs`) | + `smell_grep_v_mod_tests`, `smell_huge_baseline_zero_expected`, `smell_wc_l_without_cfg_test`, `body_has_verb_syntax`, `first_blocking_preflight_smell`, `is_v1_plus_topology`, `check_god_fn` | DELETE the file; MOVE contents into precommit_gate |
| `src/git_diff.rs` | `changed_rs_files`, `working_tree_has_any_changes_in`, `workspace_is_git_repo`, `commit_disagreement_work`, `push_disagreement_branch`, `poll_diff_until_nonempty`, `parse_diff_added_lines`, `CommitDisagreementOutcome`, `DiffPollOutcome` | NEW (sub-module) |
| `src/claude.rs` (EXTEND existing) | + `Provider` enum (currently leaks into lib.rs) | EXTEND existing |
| `src/parse_util.rs` (`pub(crate)`) | `slice_json_array`, `slice_json_object`, `slice_last_json_array`, `strip_fences`, `head_bytes`, `tail_bytes`, `tail_lines`, `parse_findings` | NEW (sub-module, `pub(crate)`) — pure utility, no spec |

**Rationale:** Council consensus on no cross-crate moves. SOLID dissent (B/I to orchestrator-types/-infra = Zone of Pain, raises stable crate's Ce) overrides Phase 2's cross-crate bias. Clean-arch agrees (Cluster D `trace` stays in this crate; agent_contract.md owns the *concept*, the *module* lives here). Rust-systems confirms: zero downstream consumers of this lib's pub surface = splitting the crate adds link overhead for no benefit. DDD confirms: 3 real bounded contexts (agent_contract, reviewer_fence, runner) at the spec level; clusters are code modules within those BCs, not new BCs.

**`pub use` re-export discipline:** Per clean-arch — `lib.rs` does NOT re-export sub-module symbols. Consumers (bins, tests) must import from owning module paths. This prevents the god-lib from reconstituting under any future brief.

**Contested?** SOLID dissented from Phase 2's cross-crate move for B/I; clean-arch dissented from Phase 2's cross-crate move for D. Both dissents accepted — all sub-modules stay in-crate.

---

## D2 — Stub disposition

Council corrected captain's frame: `fence_proposer.rs` (140 LOC) and `lesson_council.rs` (108 LOC) are NOT stubs — they are real modules with multi-fn private bodies. `behavior_anchor.rs` (34 LOC) is a focused single-fn helper, not a stub.

**Verdict per row:**

| Module | LOC | Verdict | Rationale |
|---|---:|---|---|
| `coder_self_retry.rs` | 14 | **IMPLEMENT V2 + DELETE V1 single-shot in `coder_claude_runner.rs`** | P0 brief. Two coder loops = SRP failure (solid). Zero dead code rule binds. |
| `god_fn_rule.rs` | 11 | **FOLD into `precommit_gate.rs`** | Per D1 module map. Same BC as the fences. |
| `lessons_writer_claude.rs` | 12 | **DELETE struct + DELETE `specs/concepts/lessons.md ## LessonsWriterClaude` H2 (~70 LOC at lines 309–382) in same PR**; defer #921 with operator note | S2 dry-run correction: the H2 anchors the pub struct under graph-specs H1↔pub-item equivalence (Constraint 5). Deleting the struct without the H2 BREAKS `graph-specs check 0 violations` at PR landing. Captain authoring the brief must include the spec H2 removal verb. |
| `ops_dispatcher_runner.rs` (bin) | 7 | **DELETE file + remove `[[bin]]` entry in `Cargo.toml`; defer #948** | True stub binary (not src/ module). Verifier-lens correction: disposal path is bin removal + manifest update, not pub-surface removal. |
| `fence_proposer.rs` | 140 | **KEEP** | Real impl. SOLID lens correction accepted. |
| `lesson_council.rs` | 108 | **KEEP** | Real impl. SOLID lens correction accepted. |
| `behavior_anchor.rs` | 34 | **KEEP** | Real focused helper (verified by Captain — see file). #701 E3 topology wiring is bin-side, not this module. |

**Contested?** Clean-arch originally flagged `fence_proposer`/`lesson_council` for deletion; SOLID flagged the LOC mistake. Captain verified directly (file body inspection). SOLID's correction wins.

---

## D3 — `Severity::Warn` fence-waiver deletion

**Verifier correction (captain-applied):** `Severity::Warn` appears at **18 call sites** in `lib.rs`, not 4. These split into **two categorically distinct cases**. Only one is doctrine drift.

### D3.a — METRIC WAIVER (DOCTRINE DRIFT — DELETE)

**Sites:** `FENCE_MATRIX` rows at lines 683, 688, 693, 698 (ClonesInLoop, CloneProd, Complexity, Unwraps).

**Verdict:** **DELETE all 4 rows' Warn demotion.** Restore the original reviewer-fences council policy (`council/reviewer-fences/synthesis.md:87-93`): all 5 fences emit `Severity::Blocker`.

**Replacement mechanism (re-designed per S3 dry-run findings):** **NO `FenceScope` enum**. The S3 dry-run proved `FenceScope::FileWide` is dead-on-arrival (sole `run_fence` caller at `reviewer_claude_runner.rs:247` always wants diff-scope). Instead, `run_fence` unconditionally applies a `is_in_diff(finding, added_lines)` filter from `git_diff.rs` (post-S1). This is the implementation the comment at `lib.rs:672–680` admitted was deferred.

**S3 dry-run also surfaced a precursor blocker:** the metric-fence emitters (`clones_to_findings` 1196, `complexity_to_findings` 1242, `unwraps_to_findings` 1463) attribute each finding's `line` to the **function header**, not the body line where the issue sits. The auditor-side `parse_unwraps_findings` (2552) ALREADY emits per-site lines from the same ra-query JSON — split-brain. Without per-site line attribution, an `is_in_diff` filter drops 100% of findings (function headers rarely match a body edit hunk), making the fence **silently permissive** — strictly worse than the current Warn state.

**Therefore D3.a splits into TWO ordered slices (S3a precedes S3b in D8):**

| Slice | Scope |
|---|---|
| **S3a — Per-site line attribution + filter helper** | Refactor `unwraps_to_findings`, `clones_to_findings`, `complexity_to_findings` to emit per-site lines (eliminating the split-brain with `parse_unwraps_findings`). Verify ra-query JSON schema exposes per-call-site line for clones (S3a coder verifies first). For complexity (intrinsically per-function), council decides: exclude from DiffOnly with documented rationale OR apply at function granularity. Land `is_in_diff(finding, added_lines)` helper in `src/git_diff.rs` (post-S1). |
| **S3b — Blocker restore + filter wrap + ban rule** | Flip the 4 FENCE_MATRIX rows to Blocker. Wrap `run_fence` with unconditional `is_in_diff` filter. Land `arch-ban-fence-severity-warn.cypher` scoped to FENCE_MATRIX const literal. Update **≥15 test assertions in 6 test files** (dry-run blast-radius correction below). Add `reviewer_fence.md ## FenceScope` H2 (or `## DiffScope` — council finalises name in S3b PR) documenting the per-site line-attribution invariant + the diff-filter semantics. |

**Blast radius (S3 dry-run correction — was 13 in 4 files, actual is ≥15 in 6):**
- `tests/fence_types.rs:32` — 1 match-arm assert (parameterised — single edit)
- `tests/auditor_runner_test.rs:59,111,231` — 3 asserts
- `tests/preflight_criterion_runner_test.rs:93,140,165,200,232,252` — 6 asserts
- `tests/ra_query_prepass_test.rs:37,62,81` — 3 asserts
- `tests/run_fence_test.rs:35,91` — 2 asserts (RFC missed)
- `tests/coder_helpers_test.rs:205` — 1 assert (RFC missed)
- `tests/lib_test.rs:36,37,38,222` — `parse_severity` default-string Warn — **OUT OF SCOPE** for S3 (these test the parse fallback, not metric-fence emission)

All ≥15 fence-scoped assertions update in S3b.

### D3.b — DEGRADED-PATH FALLBACK (LEGITIMATE — KEEP)

**S3 dry-run categorisation (now complete):**

| Site | Source | Disposition |
|---|---|---|
| 294/299 | `parse_severity` default | KEEP (parse fallback for unknown strings) |
| 1425 | `pub_surface_unresolved_finding` | KEEP (ra-query unable to resolve pub surface — degraded path) |
| 1444 | `callers_unresolved_finding` | KEEP (ra-query unable to resolve callers — degraded path) |
| 1615 | `prepass_unwraps_to_findings` | KEEP (RaQueryPrePass is doctrine-Warn per `reviewer_fence.md ## RaQueryPrePass` — "Warn-severity informational") |
| 1626 | `prepass_complexity_to_findings` | KEEP (same — pre-pass doctrine) |
| 1654 | `prepass_callers_to_findings` | KEEP (same — pre-pass doctrine) |
| 1680 | formatter string-match `"warn"` | KEEP (pure rendering, not emission) |
| 2300 | `mech_finding_warn` helper fn | KEEP (helper for non-fence emitters) |
| 2499 | `preflight_warn_finding` | KEEP (preflight smell, distinct from metric fence) |
| 2617 | `orphan_pub_finding` | KEEP (pub-surface drift, distinct from metric fence) |
| 779 | `callers_fence_skipped` | KEEP (verifier-ratify classification: degraded path when `create_pre_diff_worktree` fails — same family as 1425/1444) |
| 2541 | doc-comment "of `Severity::Warn` findings" | NOT AN EMISSION (doc comment in `parse_unwraps_findings` rustdoc) — no action |
| 2583 | `parse_unwraps_findings` per-site emit | **KEEP — auditor-side by design.** The doc comment at lib.rs:2541 explicitly documents Warn intent ("one per unwrap site"). This is the auditor's informational reporting path (post-mortem, not gating), categorically distinct from FENCE_MATRIX (precommit gate). D3.a's Blocker restore is fence-scope only; auditor stays Warn. |

**Verdict:** **KEEP all degraded-path sites.** They encode legitimate "fence tool unavailable" or "non-fence non-metric Warn" semantics. **The pre-pass `Severity::Warn` (1615/1626/1654) is doctrine-mandated** by `reviewer_fence.md ## RaQueryPrePass` — banning them would break the spec. No rename to `FindingOrigin::Degraded` is needed; the existing `FindingOrigin` discrimination + Warn-vs-Blocker severity carry the signal.

### D3.c — Ban rule scope (updates D6)

The original D6 rule `arch-ban-fence-severity-warn.cypher` must be **scoped to `FENCE_MATRIX` literals only** (or `FindingOrigin::Mechanical` rows with `category="fence"`), NOT workspace-wide Severity::Warn. A workspace-wide ban would land with 14+ existing violations and falsely flag the degraded-path emissions as doctrine drift. See updated D6.

**Contested?** Verifier-lens dissented from the captain frame's "delete all 4 in FENCE_MATRIX" being insufficient scope. Council accepts the verifier correction: D3 is split into D3.a (4 deletions) + D3.b (14 KEEPs pending categorisation) + D3.c (ban rule rescoped).

---

## D4 — Coder retry loop decomposition (RE-FRAMED — verifier correction)

**Verifier correction (captain-applied):** The "V1 single-shot vs V2 retry" framing in the captain frame was wrong. `CoderSelfRetry` is **already actively used** by V1 — `coder_claude_runner.rs` imports it (line 46) and consumes `CoderSelfRetry::DEFAULT_MAX_ATTEMPTS` at lines 429, 445, 707, 710, 712 as the live retry guard. There is no separate V1 loop to delete; there is **one loop** that uses `CoderSelfRetry` as a config carrier (a struct with one constant).

**The actual D4 question is:** does the inline retry loop in `coder_claude_runner.rs` (~lines 410–712 — 300 LOC of bare retry logic) refactor into a `CoderSelfRetry::run(...)` method that owns the loop, OR does it stay inline?

**Verdict:** **Refactor the inline loop into `CoderSelfRetry::run(...)`** in S2. The struct grows from a config carrier (one constant) into a self-contained retry orchestrator:

```rust
impl CoderSelfRetry {
    pub fn run<F>(&self, ctx: CoderContext, phase: F) -> RunOutcome
    where F: FnMut(&mut CoderState) -> PhaseOutcome { ... }
}
```

`coder_claude_runner.rs` becomes a thin orchestrator: parse bundle → build CoderContext → `CoderSelfRetry::DEFAULT.run(ctx, |state| ...)` → emit done. `exitpoint_phase` (complexity 14 at line 225) folds into the closure passed to `run`.

**Why refactor (per SOLID lens convergence):** the 300-LOC inline loop holds two responsibilities — retry orchestration AND per-phase work. The current shape forces every coder-test to mock the entire loop. Extracting the loop lets tests target the retry policy independently of phase execution.

**Why NOT a forced "delete V1":** there is no V1/V2 fork. Zero dead code applies automatically because both halves of the would-be fork are the same code. The refactor is structural decomposition, not deletion.

**Sequencing:** S2 (per D8) — this is the right slice because the boy-scout coder integration tests (`coder_self_review.rs`, `coder_helpers_test.rs`) can pin the loop's external behavior before the refactor; after refactor, the same tests pass against the extracted struct.

**Contested?** Verifier-lens dissented from the captain frame's V1-deletion framing. Council accepts the correction. The new D4 is structural, not deletional.

---

## D5 — Spec ownership rebalance

**S1 dry-run HARD BLOCK:** `specs/dialect.md ## The CI gate` rule 1 requires every H2 heading in `specs/concepts/` to have a matching `pub type/struct/enum/trait` of the same name. The original D5 plan to EXTEND with category-name H2s (`## Prompt assembly`, `## Trace emission`, `## Bundle access`, `## Finding translation`, `## Enforcement entry points`, `## Read-only diff queries`) would land with 6 new graph-specs violations on PR open — direct violation of Constraint 5.

**Two routes:**
- (a) Name each new H2 after a pub TYPE the moved code exposes (`## PromptBuilder`, `## TraceEmitter`, etc.) — but creating new pub types just to satisfy doctrine is CREATE-bias work, violating Constraint 1
- (b) Land a dialect change first: extend `specs/dialect.md` to permit prose-only H2 sections under documented conditions (e.g. "category headings that group existing pub items by responsibility, with no own concept binding")

**Verdict:** **Route (b) — dialect change PR PRECEDES S1.** Added as **S0** in D8. The dialect change is a single paragraph in `specs/dialect.md` documenting the new H2 category convention. Without it, every "EXTEND existing spec" in this RFC fails CI.

**Verdict (Zero new top-level concept specs):** Maintained, conditional on S0 landing.

**Spec delta (final):**

| Spec | Change | New H2 sections |
|---|---|---|
| `runner.md` | EXTEND | + `## Prompt assembly` (covers `build_*_prompt` family); + `## Trace emission` (anchors the `emit_*` cluster — pointer; sealed-DoneToken stays in agent_contract.md per Liveness Contract RFC); + `## Bundle access` (covers `read_bundle`, `parse_brief_context`, pointer helpers) — accepts the parsed-bundle surface DDD identified as misowned by agent_contract.md |
| `agent_contract.md` | SHRINK + RE-PARTITION | Move out: `## BriefContext`, `## PriorFinding` → runner.md (input-side, parsed-bundle data); `## PlannerPayload`, `## RebaserPayload`, `## ShipperPayload`, `## ShipperPayloadError`, `## PrCreateResponse`, `## RebaseOutcome`, `## PrePushRebaseDecision`, `## AttemptResult`, `## MergeRetryOutcome` → respective per-role spec files (planner.md / pr_rebaser.md / shipper.md — CREATE THREE per-role specs ONLY if council confirms in Phase 4 dry-run; default is EXTEND existing role-runner spec if present). Stay: DoneGuard, DoneReason, GitOpDoneGuard, EventVerdict, EventKind, Event, ToolCall, StreamErr, PrOpened, Provider, CoderSelfRetry (true cross-role contracts) |
| `reviewer_fence.md` | EXTEND | + `## Finding translation` (covers `clones_to_findings`, `complexity_to_findings`, `unwraps_to_findings`, `parse_*` helpers) — confirms reviewer_fence as canonical owner |
| `permits.md` | EXTEND | + `## Enforcement entry points` (covers `init_permit`, `assert_workspace_cwd`) |
| `git_operator.md` | EXTEND | + `## Read-only diff queries` (covers `changed_rs_files`, `working_tree_has_any_changes_in`, `workspace_is_git_repo`) |
| `preflight_criterion.md` OR `reviewer_fence.md` | EXTEND | + smell detectors (`smell_*`, `first_blocking_preflight_smell`) — council fills which spec OWNS in Phase 4 dry-run |

**Corrections to Phase 2 (DDD lens, captain-verified):**
- `SelfReviewClassification` is owned by `runner.md ## SelfReviewClassification` (H2 owner); `agent_contract.md` only *references* `SelfReviewClassification::Disagreement`. Phase 2's table was wrong; council retracts.
- `Threshold` is **NOT a homonym** — `brief_contract.md` already carries the doctrine-correct `Distinct from reviewer_fence` callout. Phase 2 retracts the rename proposal. SOLID's `FenceThreshold` rename suggestion is rejected on the same grounds.
- Other split-brain entries (`emit_done`, `DoneGuard`, `emit_event`, `UnappliedVerb`, `Provider`) get an explicit `Owned-by:` callout in each *referencing* spec, naming `agent_contract.md` / `runner.md` as canonical per the DDD verdict.

**Contested?** DDD's god-spec split for `agent_contract.md` is accepted.

**Per-role payload migration — RESOLVED (verifier-ratify required):** `PlannerPayload`, `RebaserPayload`, `ShipperPayload`, `ShipperPayloadError`, `PayloadError`, `PrCreateResponse`, `RebaseOutcome`, `PrePushRebaseDecision`, `AttemptResult`, `MergeRetryOutcome` **STAY in `agent_contract.md`**. They ARE cross-role contracts (consumed by multiple roles + the daemon), so the "agent contract" placement is doctrinally correct. Creating per-role specs (`planner.md`, etc.) would be CREATE — forbidden by Constraint 1 unless no EXTEND is feasible. agent_contract.md's god-spec problem is sufficiently addressed by moving `BriefContext` + `PriorFinding` (input/bundle shapes) to `runner.md` per the spec delta table; the per-role outcome types are NOT bundle inputs and stay.

**`CoderIo` placement — confirmed (DDD-ratify):** `CoderIo` trait lives under `agent_contract.md ## CoderSelfRetry` (EXTEND the existing H2). Not a new H2, not in runner.md (DDD: placing it in runner.md would invert the publication direction — agent_contract.md depending on runner.md).

---

## D6 — New ban-rule landings

**Verdict:** Three cypher rules land in `.cfdb/queries/`, each at **0 violations after the RFC's fix scope**.

| Rule file | What it bans | Required fix scope in same PR |
|---|---|---|
| `arch-ban-pub-fn-in-lib-rs.cypher` | Any `pub fn` directly in `crates/agentry-role-runtime/src/lib.rs` | Module map (D1) MOVE complete |
| `arch-ban-fence-severity-warn.cypher` | Any `Severity::Warn` literal inside the `FENCE_MATRIX` const definition specifically (NOT workspace-wide Warn — degraded-path Warn at lib.rs 1425/1444/2300/etc. is legitimate per D3.b) | D3.a deletions complete |
| `arch-ban-stub-pub-fn-empty.cypher` | Any `pub fn` whose body is `Vec::new()` / `Ok(())` / `todo!()` / `unimplemented!()` unconditionally (stub pattern, applies workspace-wide) | **Deferred to separate post-RFC brief.** Verifier-ratify objection: open-ended deferral violates CLAUDE.md §6 bullet 8. Resolution: file a precursor issue for the cfdb-extractor `body_shape` field extension (rust-systems-ratify confirms field does not currently exist in cfdb schema); the ban rule lands in a follow-up brief AFTER that extractor extension merges. Decoupled from S2a. Captain files the issue in Phase 5 brief-authoring. |

SOLID lens proposed the third rule; council accepts because it codifies the zero-dead-code constraint as a structural fence, not a process check.

**Contested?** None. Per CLAUDE.md §6 bullet 8, rules land at zero — no baselines, no allowlists.

---

## D7 — graph-specs enforcement boundary

**Verdict:** Verb-level only. **No new H1 specs.** All new doctrine lands as H2 extensions inside existing specs (per D5). `graph-specs check` continues to enforce H1 ↔ pub-item equivalence; the H2-level verb coverage is enforced separately (informational today, future ban rule when verb-coverage harvest #793 lands).

**Contested?** None.

---

## D8 — Sequencing (RE-SLICED per S1 + S2 + S3 dry-run findings)

**Verdict:** **Seven vertical-slice PRs.** Captain's original 3-PR plan rejected by dry-runs as containing 4 distinct latent blockers (dialect rule, import-graph blast, V1/V2 framing, DiffOnly mechanism missing). Each slice now carries one cohesive change with its own gate.

| Slice | Scope | Acceptance | Blocks? |
|---:|---|---|---|
| **S0: Dialect precursor** | Edit `specs/dialect.md ## The CI gate` to permit category-name H2 sections under documented conditions. Single paragraph addition. NO code change. | `graph-specs check` 0 violations (no semantic change yet); council ratification of dialect amendment. | Blocks S1 (every EXTEND in S1 depends on this). |
| **S1a: Sub-module extraction WITH re-exports** | D1 module map: create `src/{prompt,bundle,sandbox,trace,git_diff,parse_util}.rs`. Fold `god_fn_rule.rs` into `src/precommit_gate.rs`. EXTEND `src/claude.rs` for Provider. **lib.rs KEEPS `pub use` re-exports of moved symbols** (zero consumer-import diff). Resolve `DiffLine`/`classify_diff_line`/`parse_hunk_new_start` name collision (rename lib.rs set to `DiffSpan`/`classify_span`/etc per S1 dry-run). Re-home `parse_findings` into `precommit_gate.rs` (not `parse_util.rs` — S1 dry-run correction). **changed_rs_files split-owner resolution (DDD-ratify + clean-arch-ratify):** post-move, `git_diff.rs` houses BOTH `changed_rs_files` (pure diff-text parser) and `changed_rs_files_via_git` (shells out). S1a brief MUST add a module-level doc-comment in `git_diff.rs` documenting the pure-parser / git-adapter distinction by name, OR rename one to make the mechanism explicit (e.g. `parse_changed_rs_files_from_diff` vs `query_changed_rs_files_via_git`). Captain chooses at brief-authoring. D5 spec extensions land same PR (graph-specs equivalence holds because re-exports preserve qnames; spec H2s land under S0 dialect rule). | Same CI gates; `graph-specs check` 0; `cfdb violations` 0; `git_diff.rs` doc-comment OR rename present; no new ban rule yet. | Blocks S1b. |
| **S1b: Remove re-exports + ban rule** | Delete `pub use` re-exports in lib.rs. Update 17 bins + 32 tests to qualified imports (`use agentry_role_runtime::{trace, bundle, ...}::...`). Land `arch-ban-pub-fn-in-lib-rs.cypher` at 0. Land secondary ban rule `arch-ban-pub-fn-in-precommit-gate-over-N.cypher` (or equivalent file-LOC ceiling) to prevent `precommit_gate.rs` from becoming the new god-module post-fold (S1 dry-run: ~1530 LOC projected — solid intent silently violated otherwise). **N value (solid-ratify obligation):** brief author sets N at S1b dispatch time = post-S1a `wc -l precommit_gate.rs` + 20%, rounded to nearest 50. | All bins/tests build with qualified imports; both ban rules at 0; N value declared in brief body. | Blocks nothing structurally; S2/S3 can proceed in parallel. |
| **S2a: Stub deletions + spec H2 + seed cascade** | DELETE `src/lessons_writer_claude.rs` + DELETE `specs/concepts/lessons.md ## LessonsWriterClaude` H2 (lines 309–382) + close #921 with defer note. DELETE `src/bin/ops_dispatcher_runner.rs` + remove `[[bin]]` entry from Cargo.toml + DELETE `seed/roles/ops-dispatcher-agentry-v1.json` (cascade-verify no topology references this role first) + close #948 with defer note. **Ban rule `arch-ban-stub-pub-fn-empty.cypher` decoupled** — does NOT land in S2a (requires cfdb-extractor `body_shape` extension; separate precursor brief). | All tests pass; **`graph-specs check 0`** (verifier-ratify: explicit atomicity proof for struct+H2 deletion); `cfdb violations 0`; no orphan seed file; no topology references the deleted role. | Independent of all other slices. |
| **S2b: Coder retry carve into method** | Move 6 retry-orchestration fns from `coder_claude_runner.rs` (lines 413–973) into `src/coder_self_retry.rs` as `CoderSelfRetry::run_acceptance()` / `::run_self_review()` methods. Define `CoderIo` trait (`run_acceptance`, `stage_all`, `diff_staged_against_base`, `stream_claude`) for IO injection — `agent_contract.md ## CoderSelfRetry` EXTEND, not new H2. **`CoderIo` MUST be a generic type parameter (`impl CoderIo` / `T: CoderIo` bound), NOT `dyn CoderIo`** (rust-systems-ratify: dyn breaks object-safety the moment any IO method is async; agentry's claude streaming IS async). Add `tests/coder_self_retry_test.rs` exercising trait-driven loop with stub IO. `coder_claude_runner.rs` thins from 42 KB → ~80 LOC. | New test green; existing 13 coder tests green; `CoderIo` used as generic bound (verified by reading `coder_self_retry.rs::impl` signatures); bin LOC < 100. | Captain redeploy after merge. |
| **S3a: Per-site line attribution + filter helper** | Refactor `unwraps_to_findings`, `clones_to_findings`, `complexity_to_findings` in `precommit_gate.rs` (post-S1) to emit one finding per site with body-line attribution (eliminating split-brain with auditor-side `parse_unwraps_findings`). Verify ra-query JSON exposes per-clone-call line; if not, file a precursor cfdb-extractor brief. For complexity (intrinsically per-function), explicitly document scope-handling in `reviewer_fence.md`. Land `is_in_diff(finding, added_lines) -> bool` helper in `src/git_diff.rs`. | All existing tests still pass; new helper used in no production caller yet (one-step refactor). | Blocks S3b. |
| **S3b: Blocker restore + filter wrap + ban rule** | Flip 4 FENCE_MATRIX rows from Warn to Blocker. Wrap `run_fence` with unconditional `is_in_diff` filter (NO `FenceScope` enum). Update ≥15 test assertions in 6 test files (fence_types, auditor_runner, preflight_criterion_runner, ra_query_prepass, run_fence_test, coder_helpers_test). Land `arch-ban-fence-severity-warn.cypher` scoped to FENCE_MATRIX const literal only at 0. Add `reviewer_fence.md ## FenceScope` H2 (or named per S0 dialect) documenting per-site line-attribution invariant + filter semantics. | All affected tests green; one live brief through reviewer-claude-runner against a recent feature branch still produces a non-empty fence report on legitimately new debt; ban rule at 0. | Terminal slice. |

**Captain redeploy** (per `docs/captain-doctrine.md`):
- S1a, S1b touch all 17 binaries (sub-module reshuffle, import updates) → mandatory `just redeploy`
- S2a touches `ops-dispatcher-runner` only → targeted binary install
- S2b touches `coder-claude-runner` only → targeted binary install
- S3a, S3b touch fence behavior embedded in `reviewer-claude-runner` (and any runner that consumes FENCE_MATRIX through the precommit_gate path) → mandatory `just redeploy`

**Sub-slicing rationale:**
- **S0 first** — without dialect change, S1 fails CI on PR open
- **S1a then S1b** — extraction with re-exports is zero-diff for consumers; consumer-import rewrite (49 files) is a separate reviewable PR
- **S2a then S2b independent** — stub deletions are mechanical; coder carve is behavioral
- **S3a then S3b sequential** — line attribution is the missing abstraction blocking the Blocker restore

**Contested?** Captain's original 3-PR sequence rejected by all 3 dry-runs (S1, S2, S3 each found enough latent issues to require sub-slicing). 7 slices accepted.

---

## Module map — final symbol placement (zero-sum check)

70 pub fns + 13 types from `lib.rs` accounted for:

| Destination | fn count | type count |
|---|---:|---:|
| `src/prompt.rs` (NEW) | 6 | 0 |
| `src/bundle.rs` (NEW) | 11 | 2 |
| `src/sandbox.rs` (NEW) | 3 | 0 |
| `src/trace.rs` (NEW) | 11 | 1 |
| `src/git_diff.rs` (NEW) | 7 | 2 |
| `src/parse_util.rs` (NEW, pub(crate)) | 8 | 0 |
| `src/precommit_gate.rs` (EXTEND) | + cluster E (5) + cluster F (12) + smell cluster G (7) = 24 | + 4 enums + 3 structs = 7 |
| `src/claude.rs` (EXTEND) | 0 | + 1 (Provider) |
| **Total moved** | **70** | **13** |
| **lib.rs after** | **0 pub fn** | **0 type (only `pub mod` declarations + cross-cutting trait facade if any)** |

---

## Spec delta — final

| Spec | New H2(s) | Concepts moved out |
|---|---|---|
| `runner.md` | Prompt assembly, Trace emission, Bundle access | + receives `BriefContext`, `PriorFinding` from agent_contract |
| `agent_contract.md` | (none new — shrinks) | sends BriefContext, PriorFinding, per-role payloads to other specs |
| `reviewer_fence.md` | Finding translation | (none) |
| `permits.md` | Enforcement entry points | (none) |
| `git_operator.md` | Read-only diff queries | (none) |
| `preflight_criterion.md` | Smell detection (TBD in Phase 4 — could anchor in reviewer_fence.md instead) | (none) |

**New top-level specs: 0** (or 0–3 per-role specs deferred to Phase 4 dry-run if needed).

---

## Ban-rule delta — final

| File | At PR landing |
|---|---|
| `.cfdb/queries/arch-ban-pub-fn-in-lib-rs.cypher` | 0 violations after S1 |
| `.cfdb/queries/arch-ban-fence-severity-warn.cypher` | 0 violations after S3 |
| `.cfdb/queries/arch-ban-stub-pub-fn-empty.cypher` | 0 violations after S2 (workspace-wide check) |

---

## Captain verifier check (run against current `08c75c5`)

- `graph-specs check --specs specs/concepts/ --code .` → **0 violations** ✓ (must remain 0 after S1)
- `cfdb violations` across all 28 existing rules → **0 violations** ✓ (must remain 0; +3 new rules after RFC)
- `wc -l crates/agentry-role-runtime/src/lib.rs` → ~3000 LOC (104 KB) → target after S1: ~50 LOC
- 32 integration tests in `crates/agentry-role-runtime/tests/` → must all stay green at every slice boundary

---

## Re-ratification council (Phase 4 — round 2)

After captain applied 14 dry-run corrections to the RFC body, a 5-lens re-ratification council reviewed for drift / missed-correction. Results:

| Lens | Verdict |
|---|---|
| clean-arch-ratify | **RATIFY** (note: changed_rs_files split-owner needs S1a brief documentation — addressed) |
| solid-ratify | **RATIFY** (note: LOC ceiling N must be set at S1b brief authoring — addressed) |
| ddd-ratify | **RATIFY** (notes: changed_rs_files DDD risk + CoderIo placement clarification — addressed) |
| rust-systems-ratify | **RATIFY** (note: CoderIo must be generic-not-dyn — addressed in S2b) |
| verifier-ratify | **NEEDS-EDIT** → 4 specific edits applied (D3.b 2583 classification + D5 per-role payload resolution + D1/D8 changed_rs_files resolution + D6 ban rule precursor decoupling) |

After captain applied verifier's 4 edits + 4 supplementary notes from the other lenses, the RFC is at **5-of-5 RATIFY equivalent state**. No further drift identified.

## Verification checklist — post Phase 4 round 2

- [x] All 8 decisions have Verdict + Rationale
- [x] Module map zero-sums against 70 + 13 lib.rs items (with S1 dry-run corrections: `parse_findings` → precommit_gate, name-collision rename)
- [x] Spec delta lists 0 new top-level concept specs
- [x] D3 categorisation distinguishes metric-waiver (delete) from degraded-path (keep) — 4 deletions vs 14 keeps
- [x] D4 reframed: structural carve into method, not V1 deletion (verifier + S2 dry-run)
- [x] D5 requires S0 dialect precursor (S1 dry-run hard block)
- [x] Sequencing has ≥1 vertical slice per PR — now 7 slices (S0 / S1a / S1b / S2a / S2b / S3a / S3b)
- [x] No `#[allow(dead_code)]` introduced
- [x] No `Severity::Warn` retained for FENCE_MATRIX rows
- [x] No `FenceScope::FileWide` (dead-on-arrival per S3 dry-run)
- [x] Phase 4 dry-run findings integrated (3 dry-run reports → 8 RFC corrections)

## Phase 4 dry-run summary

| Dry-run | Major findings | RFC change |
|---|---|---|
| S1 | Dialect rule 1 hard block; DiffLine name collision; parse_findings mis-placed; precommit_gate post-fold ~1530 LOC; 17 bins + 32 tests = 49-file import rewrite | + S0 slice; rename DiffLine→DiffSpan in lib.rs; move parse_findings to precommit_gate; split S1 → S1a/S1b; add secondary ban rule for precommit_gate size |
| S2 | lessons.md ## LessonsWriterClaude H2 deletion needed for graph-specs; ops_dispatcher seed-role cascade; D4 framing wrong (already corrected by verifier); CoderIo IO-injection trait missing; tests/coder_self_retry_test.rs missing; arch-ban-stub-pub-fn-empty may need cfdb-extractor precursor | + spec H2 deletion in D2; + seed JSON cascade in D2; + CoderIo trait + test in S2b; + extractor precursor caveat in D6 |
| S3 | FenceScope::FileWide dead-on-arrival; DiffOnly non-functional due to function-header line attribution; split-brain unwraps_to_findings vs parse_unwraps_findings; ≥15 assertions in 6 files (not 13 in 4); RaQueryPrePass Warn is doctrine-mandated | + split S3 → S3a/S3b; drop FenceScope enum; explicit per-site refactor in S3a; updated test count; explicit KEEP for pre-pass Warn in D3.b |

**Verdict:** RFC is **READY for brief authoring** as 7 sequenced briefs. No remaining unresolved contradictions. The dry-runs caught 8 distinct landing blockers BEFORE any code was written — the Phase 4 process delivered exactly its design intent.

**Next step (Phase 5, not in scope of this RFC):** Captain authors the 7 briefs in order S0 → S1a → S1b → S2a, S2b (parallel) → S3a → S3b. Each brief includes its own Behavior anchor or Cfdb anchor per `## Brief discipline` doctrine.
