# agentry-role-runtime — Phase 4 Dry-Run Evidence

Three dry-run coders simulated implementing the original 3-slice RFC (S1 Decompose, S2 Stub & V1 deletion, S3 Fence Blocker). They surfaced 8 distinct landing blockers BEFORE any code was written. Each finding drove a captain-applied RFC edit. This doc is the evidence base for the re-ratification council.

## S1 dry-run (Decompose)

### Verdict: NEEDS-RFC-EDIT (3 hard blockers)

1. **HARD CI BLOCK: graph-specs dialect rule 1.** `specs/dialect.md ## The CI gate` rule 1 requires every H2 in `specs/concepts/` to have a matching `pub type/struct/enum/trait` of the same name. The RFC's category-name H2 extensions (`## Prompt assembly`, `## Trace emission`, `## Bundle access`, `## Finding translation`, `## Enforcement entry points`, `## Read-only diff queries`) have NO matching pub type — graph-specs fails with 6 violations on PR landing. **Fix:** S0 precursor PR extending `specs/dialect.md` to permit prose-only H2 sections.

2. **Name collision in cluster F + git_diff.** `lib.rs:2668-2705` has private `DiffLine` / `classify_diff_line` / `parse_hunk_new_start`. `precommit_gate.rs:308-364` ALREADY has the same private names with DIFFERENT semantics. **Fix:** rename lib.rs set to `DiffSpan` / `classify_span` / `parse_hunk_target_start` in S1a.

3. **`parse_findings` mis-placed.** RFC put it in `parse_util.rs` (pure utility). But `parse_findings` builds `ReviewFinding` and emits trace events via `emit_event` — it's reviewer-domain logic, not parsing. **Fix:** re-home to `precommit_gate.rs` with cluster E.

### Secondary findings

- **`precommit_gate.rs` post-S1 = ~1530 LOC** (434 current + 250 cluster E + 600 cluster F + 250 cluster G). New mini-god-module. Need secondary ban rule or further decomposition. The proposed `arch-ban-pub-fn-in-lib-rs.cypher` does NOT prevent recurrence in `precommit_gate.rs`.
- **17 bins + 32 tests = ~63 files in S1.** Big-bang import rewrite. Clean-arch warned against this. **Split S1 into S1a (extract with `pub use` re-exports — zero consumer diff) + S1b (remove re-exports, force qualified imports).**
- **`changed_rs_files` (pure parser, lib.rs)** vs `changed_rs_files_via_git` (shells out, precommit_gate) — split owners for one capability. RFC silent.
- **Per-role payload spec moves** (`PlannerPayload`, `RebaserPayload`, `ShipperPayload`) — RFC said "TBD in Phase 4". Council must decide which slice owns these.

## S2 dry-run (Stub & V1 deletion → Coder retry carve)

### Verdict: NEEDS-RFC-EDIT (3 missing dependencies)

1. **`lessons_writer_claude.rs` has a graph-specs anchor.** `specs/concepts/lessons.md ## LessonsWriterClaude` (lines 309–382, ~70 LOC) anchors the `pub struct LessonsWriterClaude`. Deleting the struct WITHOUT deleting the spec H2 breaks Constraint 5 (`graph-specs check 0 violations`). **Fix:** D2 row must include spec H2 deletion verb in same PR.

2. **`ops_dispatcher_runner.rs` has a seed-role dependency.** `seed/roles/ops-dispatcher-agentry-v1.json` bind-mounts the binary. Deleting `[[bin]]` cascades. **Fix:** D2 row must include seed JSON cascade-delete (verify no topology references first) OR keep bin with `unimplemented!()` body.

3. **D4 V1/V2 framing is empirically wrong.** `coder_self_retry.rs` (14 LOC) is a struct-only config carrier consumed by `coder_claude_runner.rs:46, 246, 410, 429, 445, 707, 710, 712, 928` as the live retry guard. The bounded retry loop already landed via the merged P0 brief — there is no V1 single-shot to delete. **Fix:** D4 reframed as "structural carve of retry orchestration into `CoderSelfRetry::run()` method", not "delete V1, write V2".

### Secondary findings

- **`CoderIo` IO-injection trait missing.** Without it, the carve is structurally pointless (the runner re-imports the struct from the same bin context). Trait shape: `run_acceptance`, `stage_all`, `diff_staged_against_base`, `stream_claude`. EXTEND `agent_contract.md ## CoderSelfRetry`, no new H2.
- **`tests/coder_self_retry_test.rs` missing.** Current test suite has zero coverage of retry-tagged streams (`.coder-retry-ac-<N>`, `.coder-retry-sr-<N>`). Post-carve, the retry orchestration becomes the most complex unit in the crate with zero direct test. S2b brief must include the test.
- **`arch-ban-stub-pub-fn-empty.cypher`** likely needs a cfdb-extractor extension (`body_shape` field). Defer-able to a precursor brief if extractor work non-trivial.
- **Split S2 into S2a (mechanical stub deletions) + S2b (behavioral retry carve)** — different risk profiles.

## S3 dry-run (Fence Blocker + DiffOnly Scope)

### Verdict: BLOCK (S3 as drafted cannot ship — 3 blocking issues)

1. **DiffOnly mechanism is silently broken.** `unwraps_to_findings` (lib.rs:1463), `clones_to_findings` (1196), `complexity_to_findings` (1242) attribute each finding's `line` to the **function header**, not the body line where the issue sits. The auditor-side `parse_unwraps_findings` (2552) ALREADY emits per-site lines from the same ra-query JSON — split-brain. Without per-site line attribution, an `is_in_diff` filter using `finding.line` against added-lines (body line granularity) drops 100% of findings. The fence becomes silently permissive — strictly worse than the current Warn-everywhere state.

2. **`FenceScope::FileWide` is dead-on-arrival.** `run_fence` has exactly ONE production caller (`reviewer_claude_runner.rs:247`) and that caller always wants DiffOnly. `FileWide` has no consumer = violates Constraint 2 (zero dead code). **Fix:** drop the enum, make scope unconditional DiffOnly filter.

3. **Blast radius wrong.** RFC said 13 assertions in 4 test files. Reality: **≥15 in 6 files**. Missed `tests/run_fence_test.rs:35,91` (2 asserts) and `tests/coder_helpers_test.rs:205` (1 assert).

### Secondary findings

- **Warn demotion is uncommitted.** `git log -p -S "Demoted to Warn until"` returns ZERO hits — the demotion lives only in working-tree code at `lib.rs:680–699`. Hand-authored, not council-ratified.
- **18 `Severity::Warn` call sites in lib.rs.** Categorization:
  - **DELETE (4):** FENCE_MATRIX rows 683, 688, 693, 698 — metric waiver doctrine drift
  - **KEEP (legitimate degraded-path or pre-pass-doctrine):** 294/299 (parse_severity), 1425 (pub_surface_unresolved), 1444 (callers_unresolved), 1615/1626/1654 (RaQueryPrePass — doctrine-Warn per `reviewer_fence.md ## RaQueryPrePass`), 2300 (mech_finding_warn helper), 2499 (preflight_warn_finding), 2617 (orphan_pub_finding), 1680 (formatter rendering)
  - **DEFER classification:** 779, 2541, 2583 — small unlabeled set; classify during S3b implementation
- **Ban rule `arch-ban-fence-severity-warn.cypher` MUST anchor on `FENCE_MATRIX` const literal, NOT on `Severity::Warn` near `FindingOrigin::Mechanical`.** A too-broad rule would kill the pre-pass legitimate Warn.
- **Split S3 into S3a (per-site line refactor + `is_in_diff` helper) + S3b (Blocker restore + filter wrap + ban rule + ≥15 test updates + spec H2 addition).**
- **`reviewer_fence.md ## FenceScope` H2 needed** — S0 dialect permits this. Without it, graph-specs flags `FenceScope` (or whatever name lands) as orphan pub.
- **No cross-crate behavior change** — `orchestrator-runtime`, `orchestrator-infra`, `orchestrator-types` have ZERO Severity::Warn in production code.

## Cumulative RFC edits captain applied

| Edit | Source | Applied to RFC |
|---|---|---|
| Split D3 into D3.a (metric waiver — delete) / D3.b (degraded-path — keep) / D3.c (ban rule scope) | Verifier-lens + S3 dry-run | ✓ |
| Drop `FenceScope::FileWide` enum, unconditional filter | S3 dry-run | ✓ |
| Reframe D4 from "V1 deletion" to "retry orchestration carve into method" | Verifier-lens + S2 dry-run | ✓ |
| Add `CoderIo` trait requirement + `tests/coder_self_retry_test.rs` | S2 dry-run | ✓ |
| Add `lessons.md ## LessonsWriterClaude` H2 deletion to D2 lessons_writer row | S2 dry-run | ✓ |
| Add `[[bin]]` Cargo entry + seed JSON cascade to D2 ops_dispatcher row | Verifier-lens + S2 dry-run | ✓ |
| Add S0 dialect-precursor PR | S1 dry-run hard block | ✓ |
| Split S1 into S1a (with re-exports) + S1b (remove re-exports) | S1 dry-run | ✓ |
| Split S2 into S2a (stubs) + S2b (carve) | S2 dry-run | ✓ |
| Split S3 into S3a (per-site refactor + helper) + S3b (Blocker + filter + ban rule) | S3 dry-run | ✓ |
| Rename lib.rs `DiffLine`/`classify_diff_line`/`parse_hunk_new_start` → `DiffSpan`/`classify_span`/`parse_hunk_target_start` to resolve name collision | S1 dry-run | ✓ (mentioned in S1a) |
| Re-home `parse_findings` from `parse_util.rs` to `precommit_gate.rs` | S1 dry-run | ✓ (mentioned in S1a) |
| Add secondary ban rule for `precommit_gate.rs` LOC ceiling | S1 dry-run | ✓ (mentioned in S1b) |
| Update test blast radius: ≥15 asserts in 6 files | S3 dry-run | ✓ |

**Net result:** 3 slices → 7 slices (S0, S1a, S1b, S2a, S2b, S3a, S3b). All edits evidence-driven from dry-run findings, not captain opinion.

## Items NOT yet resolved

- **Per-role payload spec migration** (PlannerPayload, RebaserPayload, ShipperPayload from agent_contract.md): which slice owns these? Council to decide in re-ratification.
- **`changed_rs_files` vs `changed_rs_files_via_git` split owners** for one capability — unresolved.
- **Three unlabeled Severity::Warn sites** (779, 2541, 2583) — classification deferred to S3b implementation; council should flag if pre-classification is required.
- **cfdb-extractor `body_shape` field** for the stub-pub-fn ban rule — may need precursor brief; council should rule on whether this is in-scope for the RFC.
