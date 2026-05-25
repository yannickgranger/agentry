# agentry-role-runtime — Phase 1 Discovery

Snapshot: `origin/develop` @ `08c75c5`. Read-only. Source for Phase 2/3/4.

## Standing constraints (binding on all later phases)

1. **Minimal artifacts** — one doc per phase. No per-agent intermediates.
2. **REUSE > EXTEND > MOVE >> CREATE** — when reuse/extend/move is feasible, new code is forbidden. RFC and dry-run sub-agents are biased accordingly.
3. **Zero dead code post-refactor** — every stub, ghost-V1 path, superseded module, and `Severity::Warn` waiver must be deleted in the same RFC. No `#[allow(dead_code)]` carries forward.

## 1.1 ra-query hotspot inventory

### Cognitive complexity (threshold ≥ 10)

| Rank | File | Function | Score |
|---:|---|---|---:|
| 1 | `src/lib.rs:1723` | `ra_query_pre_pass` | 14 |
| 1 | `src/lib.rs:1336` | `pub_surface_at` | 14 |
| 1 | `src/post_mortem_clusterer.rs:229` | `cluster_and_persist_lesson` | 14 |
| 1 | `src/bin/coder_claude_runner.rs:225` | `exitpoint_phase` | 14 |
| 5 | `src/lib.rs:726` | `run_fence` | 13 |
| 6 | `src/bin/pr_rebaser_runner.rs:55` | `main` | 12 |
| 6 | `src/bin/coder_claude_runner.rs:979` | `run_dead_pub_check_phase` | 12 |
| 8 | `src/lib.rs:2155` | `line_starts_with_verb` | 11 |
| 8 | `src/bin/auditor_claude_runner.rs:972` | `collect_udep_pairs` | 11 |
| 8 | `src/bin/behavior_anchor_verifier_runner.rs:39` | `main` | 11 |

`lib.rs` cognitive total = **62** (avg 12.4). God-module.

### Clones in loop (critical)

- `src/lib.rs:2552` — `parse_unwraps_findings`
- `src/post_mortem_clusterer.rs:229` — `cluster_and_persist_lesson` (also top complexity)
- `src/bin/auditor_claude_runner.rs:465` — `emit_orphan_pub_findings_for_crate`
- `src/bin/auditor_claude_runner.rs:972` — `collect_udep_pairs`

### Unwraps (medium+)

- `src/claude.rs:149` — `spawn_subprocess` `.expect(...)`. **Only** medium+ unwrap in the entire crate.

### Concurrency

Zero Arc-clone-in-loop, zero nested wrappers. All files carry tokio. Clean.

### Smell summary

Two convergence hotspots: `lib.rs` (parsing, fences, self-review classification, pub-surface analysis, ra-query orchestration — all in one file) and the `*_claude_runner` bins (coder/auditor). The bins delegate well; the lib does not factor. `cluster_and_persist_lesson` is the only domain function in the top complexity tier — everything else is infrastructure or parsing.

## 1.2 Backlog archaeology (intended / delivered / missing / drift / future)

### INTENDED

Roster: coder, reviewer-claude, reviewer-mechanical, shipper, ci-watcher (#1002), ac-verifier × {claude,gemini,grok,mistral} (#822), archaeologist, planner, pr-rebaser, preflight-criterion, verifier-dol, intent-indexer (#474 M2), post-mortem-clusterer (#599), auditor-claude, ops-dispatcher (#692/#948), behavior-anchor-verifier (#701), null-agent. Coder self-retry V2. Staged-diff self-review (#717). CWD guard (#958). Permit enforcement (#724). god_fn detector (#642/#643/#954). Callers gate (#717/#908). Lesson council + fence proposer + post-mortem clusterer + lessons_writer_claude (#474 M3, #1091, #921). Build provenance + behavior anchor (#701). Intent indexer (#474 M2; #1061/#1069/#1082). Dreaming crew #606–#610, #698, #702. Generic role-runner (#1092). Long-lived coder (#194). Reproducer-judge-claude (#702).

### DELIVERED

All 17 bins present. Working src modules: archaeologist, behavior_anchor, build_provenance, ci_watcher_runner, claude, fence_proposer, intent_indexer, lesson_council, planner, post_mortem_clusterer, precommit_gate, pr_rebaser, shipper_runner. Closed precursors: #897, #920 A1/A2/B1, #822b, #724b, #717.

### MISSING (genuinely)

- `coder_self_retry.rs` — **14-LOC stub**. P0 brief never closed. V1 single-shot path in `coder_claude_runner.rs` (42 KB) still active.
- `god_fn_rule.rs` — **11-LOC stub**. #954 Slice B open.
- `lessons_writer_claude.rs` — **12-LOC stub**. #921 M3 fill open after #1091 spec landed.
- `ops_dispatcher_runner.rs` — **7-LOC stub**. #948 open (dispatcher routing + SETNX lock).
- `lessons-indexer-agentry` (#922 M4) — not in crate.
- `reproducer-judge-claude` (#702) — no runner.
- `crystallizing-drift-hunter` (#698) — no role.
- All other dreaming-crew runners (#606–#610): cfdb-sweeper, graph-specs-checker, split-brain-hunter, clean-arch-auditor, gate.violation trigger.
- Generic role-runner binary (#1092) — not started.
- Long-lived coder lifecycle / idle-hold (#194).
- Self-audit pass (#906 Slice 4 of #897).
- Behavior-anchor-verifier topology wiring (#701 Slice E3).

### DRIFT (re-architected mid-flight)

- **`lib.rs` = 104.6 KB / ~3000 LOC**. Holds parsing utilities + fence-running + self-review classification + pub-surface analysis + ra-query prepass. Same crate's #2 god-module concentration in the workspace (only `orchestrator-runtime` is worse).
- **`Severity::Warn` waiver pattern** (lib.rs ~1425–1680) on ClonesInLoop / CloneProd / Complexity / Unwraps fences — operator flagged this verbatim as "THE WORST PATTERN" (#698). Violates global CLAUDE.md §6 ("no metric ratchets"). In-code excuse ("until the fence learns scope-by-diff") never landed. **Refactor MUST delete the Warn pattern, not migrate it.**
- **Spawner / Executor split-brain**. Per-role bin runners = LocalPodman path; RFC #722/#723 calls for an Executor port that REPLACES `PodmanSpawner`. Both designs coexist. #1092 (generic-runner) is V3 asking the per-binary runners to retire.
- **RFC v4 orchestration cleavage** (#1042–#1077) carved orchestration out of `brief_lifecycle.md`; role-runner invariants migrated to `orchestration.md` but the code anchors in this crate are unaudited.
- **Coder loop V1 vs V2**: V2 stub at `coder_self_retry.rs:14`; V1 single-shot in `coder_claude_runner.rs` is the active path. Two coder loops at the same time.
- **Bash glue smell** (`feedback_no_bash_glue.md` / EPIC #161): runners shell out to `cargo`, `graph-specs`, `cfdb`, `captain dispatch`, `audit-crate`. Should be Rust ports.

### FUTURE-ROADMAP CANDIDATES (V2/V3)

| Candidate | Phase | Seed? |
|---|---|---|
| Composer role / in-agentry Captain (#475) | P2 | No |
| Officer roster / archivist (#611) | P2 | No |
| Commandant promotion (#612) — stateful + stdin-daemon | P2 | No |
| ops-dispatcher autoloader (#692/#948) | P2 | Stub (7 LOC) |
| MetaCaptain dispatcher (#598/#603/#604) | P3 | Partial (in `orchestrator-runtime`, FleetIdle routing empty) |
| Dreaming crew #606–#610, #698, #702 | P3 | None |
| Crystallizing-drift-hunter (#698) | P3 | None (would self-detect Severity::Warn drift in lib.rs) |
| Reproducer-judge-claude (#702) | P3 | None |
| Lesson-to-rule promotion bridge (#928) | P3 | None |
| Generic role-runner driven by role JSON (#1092) | V3 | None |
| Long-lived coder lifecycle (#194) | V2 perf | None |
| NomadExecutor + Tailscale mesh (#728) | V2 | None — depends on Executor port #725 |

**Nine of ten V2/V3 candidates have zero seed.** The crate is the V1 role-runner monolith; V2 reshapes via Executor port (#723), V3 reshapes via generic role-runner (#1092). Both reshapes are ghost-architecture today.

## 1.3 Doctrine pillars

**Specs that touch role-runner concerns** (citation surface for Phase 3 RFC):

1. **Role/runner ownership** — `runner.md` ("agentry as action-runner"), `captain-doctrine.md` (redeploy: `cargo install --path crates/agentry-role-runtime --bins` rebuilds ALL bins atomically), `agent-contract.md` (`DoneGuard::drop`, sealed `DoneToken`).
2. **Reviewer composition** — `reviewer-fence.md` (five deterministic fence kinds before LLM review).
3. **Lessons + memory** — `lessons.md` (closed `LessonKind` set + `IntentIndexer`), `dreaming.md` (`DiagnosticCrew` topology; post-mortem-clusterer is the only wired member).
4. **Fence + anchor** — `build-provenance.md` (build SHA marker + pre-spawn freshness check), `agent-contract.md` (DoneGuard recovery-token, Tier-0a enforcement).
5. **Liveness** — `RFC-runner-liveness-contract.md` (operator-ratified: every role-runner emits ≥1 trace event between spawn and verdict).

## 1.4 Discrepancies to verify in Phase 2

- Phase 0 verb-coverage said 90 pub fns in this crate missing from `specs/concepts/`. Docs agent claimed "All 42 concept specs mention role-runner concerns". Both can be true (specs mention runners as a *referenced concept*; but no spec OWNS the verbs). Phase 2 must confirm with cfdb whether the role-runner concept HAS A CANONICAL OWNER SPEC, or is referenced everywhere but owned nowhere — the textbook split-brain shape.
- 17 binaries × 1 lib.rs : is the bounded context "agentry-role-runtime" actually ONE context, or 4-5 conflated (role-runner-shell vs reviewer-composition vs lesson-memory vs fence-emission vs ra-query-prepass)? Phase 2 inference target.
- Severity::Warn waiver — is it concept-anchored in any spec, or pure in-code drift?

## Phase 2 plan

1. cfdb extract has been done already (`/tmp/cfdb-agentry/agentry.json`). Query the bounded_context attribute distribution for items whose crate = `agentry-role-runtime`. If >1 bounded_context appears, conflation is empirically present.
2. For the 90 missing pub fns + 30 types: cluster by file → propose H1 / H2 spec headings that would mirror the code (THESE ARE TEMP — they are the X-ray, not the doctrine).
3. Cross-check each TEMP spec heading against existing `specs/concepts/*.md` H1/H2 — every conflation surfaces as "two existing specs claim the same heading" or "no existing spec covers this heading at all".
4. Output: ONE doc `02-extraction.md` with: bounded_context distribution table, TEMP spec inventory (marked TEMP throughout), conflation findings.
