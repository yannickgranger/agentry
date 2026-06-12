# The callers fence is move-blind: a Portage relocating a spec-anchored zero-caller placeholder (MeilisearchLessonStore) is flagged dead-on-arrival, so the brief structurally cannot pass

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause. -->

**Briefs:** brf_work_1906_memory_crate_v1
**Class:** retry-exhausted (false-red: fence move-blindness, not the diff)

## Proof

- Round 1: the coder itself parked — its draft dropped `pub struct
  MeilisearchLessonStore` from the move; correct self-catch (the orphaned
  spec heading would break graph-specs). Captain rework directive: carry the
  struct.
- Round 2: the coder carried the struct; reviewer-claude's fence emitted
  `split-brain candidate: new pub item MeilisearchLessonStore has zero
  callers` (Blocker) → `Failed{retry_exhausted}`. The struct is a
  pre-existing zero-caller placeholder — lessons.md Slice B (#946) fills it —
  kept alive by its spec heading. It had zero callers in orchestrator-runtime
  too; only the MOVE made it look new.

## Structural truth

Both callers-fence consumers diff pub surfaces per file, so a relocated
declaration's destination has an empty pre-side and the item classifies as
newly-introduced. The CallersZero row's own rationale ("NOT a metric on
pre-existing code") excludes relocations; the implementation didn't.

## Fix

Relocation awareness in both paths (this PR): deletion-side / removed-set
matching by (kind, name) excludes moved items before the callers query.

## Prevention

The spec's relocation clause on `CallersZero` + parser and integration test
pins. Third fence-layer fix of the Phase 1 saga (#1910 canon parity, #1912
class parity, this). v2 of the memory extraction re-dispatches on it.
