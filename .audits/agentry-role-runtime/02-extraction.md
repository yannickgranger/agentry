# agentry-role-runtime — Phase 2 Extraction

cfdb snapshot: `/tmp/cfdb-agentry/agentry.json` (extracted from `08c75c5`). Read-only. Source for Phase 3 RFC.

**TEMP DISCLAIMER** — the H1/H2 inventory below is the X-ray of current code, NOT the destination doctrine. It will be re-shaped (not adopted as-is) by the council in Phase 3 per SOLID/CLEAN intent. **Do not lift any heading from this doc into `specs/concepts/` verbatim.**

## 2.1 Bounded context — distribution

`cfdb` reports a single `bounded_context = "agentry-role-runtime"` for all 444 items (no `.cfdb/concepts/*.toml` exists in agentry, so the field falls back to crate name). Empirical BC inference must come from file/module structure + doctrine pillars from §1.3.

## 2.2 Per-file pub surface

| file (src/) | fn | struct | enum | trait |
|---|---:|---:|---:|---:|
| **lib.rs** | **70** | **6** | **7** | 0 |
| shipper_runner.rs | 11 | 2 | 2 | 0 |
| planner.rs | 7 | 1 | 0 | 0 |
| ci_watcher_runner.rs | 6 | 0 | 2 | 0 |
| precommit_gate.rs | 6 | 2 | 1 | 0 |
| pr_rebaser.rs | 5 | 1 | 2 | 0 |
| archaeologist.rs | 4 | 0 | 0 | 0 |
| claude.rs | 3 | 0 | 1 | 0 |
| build_provenance.rs | 1 | 1 | 0 | 0 |
| intent_indexer.rs | 1 | 1 | 0 | 0 |
| behavior_anchor.rs | 1 | 0 | 0 | 0 |
| fence_proposer.rs | 1 | 0 | 0 | 0 |
| god_fn_rule.rs | 1 | 0 | 0 | 0 |
| lesson_council.rs | 1 | 0 | 0 | 0 |
| post_mortem_clusterer.rs | 1 | 0 | 0 | 0 |
| coder_self_retry.rs | 0 | 1 | 0 | 0 |
| lessons_writer_claude.rs | 0 | 1 | 0 | 0 |
| **TOTAL** | **119** | **16** | **15** | 0 |

`lib.rs` carries 59% of pub fns and 27% of types. Five files (coder_self_retry, lessons_writer_claude, god_fn_rule, behavior_anchor, fence_proposer, lesson_council, post_mortem_clusterer) have 0–1 pub fn — they're shell modules whose logic lives in `lib.rs`. **17 binaries × 1 god-lib is the actual shape.**

## 2.3 TEMP cluster inventory (lib.rs decomposition X-ray)

Eleven semantic clusters fall out of the 70 lib.rs pub fns + 13 types:

| Tag | Cluster (TEMP H1 candidate) | Members | Where it naturally MOVES to |
|---|---|---|---|
| A | **Prompt construction** | `build_coder_prompt`, `build_review_prompt`, `build_review_prompt_with_mechanical_findings`, `build_reviewer_combined`, `build_self_review_prompt`, `build_rework_banner` | new `src/prompt.rs` OR per-role file (coder.rs/reviewer.rs) — see §2.5 |
| B | **Brief bundle access** | `read_bundle`, `read_bundle_value`, `parse_brief_context`, `pointer_str`, `pointer_str_or`, `parse_verifies_brief_id`, `parse_work_permit`, `parse_allowed_tools`, `parse_success_criteria`, `string_array_field`, `split_criterion` + struct `BriefContext`, `PriorFinding` | EXTEND existing `orchestrator-types::brief_context` (the BC owner) |
| C | **Sandbox / permit** | `init_permit`, `permit`, `assert_workspace_cwd` | MOVE to existing `precommit_gate.rs` OR new `src/sandbox.rs` |
| D | **Trace event emission** | `emit_done`, `emit_event`, `emit_finding`, `emit_message`, `emit_tool_refused`, `mech_finding`, `mech_finding_warn`, `orphan_pub_finding`, `ra_query_skipped_event`, `ra_query_present` + struct `DoneGuard` | MOVE to existing `orchestrator-types::trace` (BC owner per `runner.md ## Runner trace emission`) |
| E | **Self-review classification** | `classify_self_review_unapplied`, `parse_self_review_object`, `drop_empty_blocker_findings`, `collect_blocker_findings`, `format_mechanical_findings_summary` + enums `SelfReviewClassification`, struct `SelfReviewResult`, `UnappliedVerb` | EXTEND existing `precommit_gate.rs` (already has 6 fns / 2 structs / 1 enum) |
| F | **Fence execution + finding translation** | `run_fence`, `run_ra_query`, `ra_query_pre_pass`, `prepass_callers_to_findings`, `prepass_complexity_to_findings`, `prepass_unwraps_to_findings`, `clones_to_findings`, `complexity_to_findings`, `unwraps_to_findings`, `parse_unwraps_findings`, `parse_callers_count`, `parse_severity` + `FenceKind`, `Threshold`, `UnwrapSeverity`, `RaQueryPrePass` | MOVE to existing `precommit_gate.rs` (it IS the fence module) |
| G | **Test-quality smell detection** | `smell_grep_v_mod_tests`, `smell_huge_baseline_zero_expected`, `smell_wc_l_without_cfg_test`, `body_has_verb_syntax`, `first_blocking_preflight_smell`, `is_v1_plus_topology`, `check_god_fn` (in `god_fn_rule.rs`) | MOVE to existing `god_fn_rule.rs` (already the smell module) + EXTEND its scope |
| H | **JSON tail/head slicing utility** | `slice_json_array`, `slice_json_object`, `slice_last_json_array`, `strip_fences`, `head_bytes`, `tail_bytes`, `tail_lines`, `parse_findings` | DEFER — these are pure parsing utilities; consider `pub(crate)` in a `mod parse` (no spec needed for pure utility code) |
| I | **Git diff orchestration** | `changed_rs_files`, `working_tree_has_any_changes_in`, `workspace_is_git_repo`, `commit_disagreement_work`, `push_disagreement_branch`, `poll_diff_until_nonempty`, `parse_diff_added_lines` + enum `CommitDisagreementOutcome`, `DiffPollOutcome` | EXTEND existing `orchestrator-infra::git_operator` (BC owner per `git_operator.md`) |
| J | **Runner liveness primitives** | `verdict_for_exit_code`, `DoneGuard` (also in D), `emit_done` (also in D) | EXTEND existing `agent_contract.md` surface; live in `src/liveness.rs` or under `claude.rs` |
| K | **Provider abstraction** | enum `Provider` | already in `claude.rs` — but `Provider` definition leaks into `lib.rs`. MOVE to `claude.rs`. |

**Five MOVEs to existing modules, four EXTENDs to existing concept owners, one DEFER (pure utility), zero net-new modules required.** No CREATE.

## 2.4 Conflation findings (split-brain risk surface)

### Concepts owned by ≥2 specs (homonym risk)

| Concept | # owning specs | Specs | Verdict |
|---|---:|---|---|
| `emit_done` | 4 | `ac_verifier.md`, `agent_contract.md`, `runner.md`, `spawner.md` | **agent_contract.md owns DoneToken; others reference** — needs explicit "Owned-by" callout |
| `DoneGuard` | 3 | `ac_verifier.md`, `agent_contract.md`, `preflight_criterion.md` | **agent_contract.md owns** (per RFC-runner-liveness-contract) |
| `Provider` | 2 | `ac_verifier.md`, `agent_contract.md` | **agent_contract.md owns** |
| `SelfReviewClassification` | 2 | `agent_contract.md`, `runner.md` | **agent_contract.md owns** |
| `emit_event` | 2 | `git_operator.md`, `runner.md` | **runner.md owns trace; git_operator references** |
| `UnappliedVerb` | 2 | `agent_contract.md`, `brief_lifecycle.md` | **agent_contract.md owns** |
| `Threshold` | 2 | `brief_contract.md`, `reviewer_fence.md` | **homonym** — these are two different `Threshold` semantics; rename one |

### god-spec mirroring god-module

`agent_contract.md` owns 6 of the 11 cluster concepts (D Trace, E SelfReview, J Liveness, K Provider, parts of B Bundle, parts of F Fence). It is the **doctrine mirror of lib.rs's god-module**. Refactor target: split `agent_contract.md` along the same lines as the lib.rs MOVE plan (D → `trace_emission.md`-or-extend `runner.md`; E → extend `reviewer_fence.md`; J → keep in `agent_contract.md`; etc.).

### Genuinely owner-less clusters (no spec covers — pure code drift)

| Cluster | Pub items missing from all specs | Recommended owner (REUSE first) |
|---|---|---|
| A Prompt | 5 of 6 build_* fns | EXTEND `runner.md ## Prompt assembly` (one new H2 inside existing spec) |
| C Permit (impl entry) | `init_permit`, `assert_workspace_cwd` | EXTEND `permits.md ## Enforcement entry points` (one new H2) |
| F Fence (impl) | All 6 `*_to_findings` fns | EXTEND `reviewer_fence.md ## Finding translation` (one new H2) |
| G Smell | 5 smell_* fns | EXTEND `preflight_criterion.md` OR `reviewer_fence.md` — same concept family |
| H JsonSlice | 4 slice_* + strip_fences | NO SPEC — pure utility, `pub(crate)` |
| I Diff (3 fns) | `changed_rs_files`, `working_tree_has_any_changes_in`, `workspace_is_git_repo` | EXTEND `git_operator.md ## Read-only queries` |
| J Liveness (1 fn) | `verdict_for_exit_code` | EXTEND `agent_contract.md ## Exit-code mapping` |

**Total new top-level concept specs needed: ZERO.** Every owner-less cluster maps to an EXTEND of an existing spec.

## 2.5 17-binary blast radius

The 17 `src/bin/*.rs` files are thin entry points that delegate to lib.rs functions. After the MOVE pass:

- bins import from per-concept modules, not from a god-lib
- some bins (ac_verifier × 4 providers) likely collapse to 1 generic binary parameterised by `Provider` (RFC #1092 territory — already roadmapped)
- `coder_claude_runner.rs` (42 KB) is the V1 single-shot coder; `coder_self_retry.rs` (14 LOC) is the V2 stub. **Refactor must commit to V2 and delete V1.** Per zero-dead-code rule, both cannot coexist after.

## 2.6 Stub modules — DELETE candidates (zero-dead-code rule)

These modules exist with ≤1 pub fn and exist primarily as placeholders for open issues. Each is either (a) deletable as part of the refactor (delete + close issue with deferral note) or (b) must be fully implemented in the same RFC:

| File | LOC | Open issue | Decision lever |
|---|---:|---|---|
| `coder_self_retry.rs` | 14 | P0 brief | **Implement now** (it's P0); delete V1 coder loop |
| `god_fn_rule.rs` | ~30 | #954 Slice B | Implement OR fold into `precommit_gate.rs` |
| `lessons_writer_claude.rs` | 12 | #921 M3 | DEFER + delete stub, OR implement now |
| `ops_dispatcher_runner.rs` | 7 | #948 | DEFER + delete stub, OR implement now |
| `fence_proposer.rs` | (1 pub fn) | dreaming-crew P3 | DEFER + delete stub |
| `lesson_council.rs` | (1 pub fn) | dreaming-crew P3 | DEFER + delete stub |
| `behavior_anchor.rs` | (1 pub fn) | #701 E3 | EVAL — may already be the wiring point |

Council must rule on each. Pure deferral (leave stub, leave issue open) violates the zero-dead-code rule.

## 2.7 Phase 3 RFC drafting brief

Inputs for the council:
- This doc (`02-extraction.md`)
- `01-discovery.md`
- The TEMP cluster table (§2.3) — for X-ray reference only, NOT as destination doctrine
- The conflation matrix (§2.4)
- The 11 cluster names act as **proposed module boundaries** post-refactor (not as new spec headings)

**Constraints baked into the RFC drafting prompt**:
1. REUSE > EXTEND > MOVE >> CREATE. The TEMP cluster table is already biased: 5 MOVE, 4 EXTEND, 1 DEFER, 0 CREATE.
2. Zero dead code post-refactor. Every stub in §2.6 either implemented or deleted in the same PR series. The Severity::Warn fence pattern (`lib.rs` ~1425–1680) deleted, not migrated.
3. Single RFC artifact per phase. No "v1/v2 of the RFC". Council edits in place.
4. Council does its own discovery before consuming these materials.
5. Captain stays open-minded — does not defend the cluster boundaries proposed here. If the council finds a better seam, it wins.
