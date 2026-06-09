# Captain sliced a new pub surface apart from its production consumer — the callers_zero fence rejects that shape by design

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1728_mission_gatherer_v1
**Class:** semantic-review

## Proof

Terminal: `AcceptanceFailed — reviewer-claude rework budget exhausted
(attempt=2, max=2)`. Both attempts died on the identical mechanical fence
blocker: `ra-query callers_zero` → "split-brain candidate: new pub item
`assemble_wake` has zero callers in workspace" (`mission_gatherer.rs:339`).
`claude_blockers: 0` — the model review passed; only the fence killed it.

## Structural truth

The brief's own scope boundary ("NO runner bin — follow-up slice")
guaranteed the new pub entry point had no production caller; peer-test
callers don't satisfy the fence. No verb rephrasing can pass — the slicing
is the defect, and it is the Captain's. This is the const-introduction
failure family (`docs/brief-anchors.md ## Const-introduction pattern`,
resolution 3: "an actual production caller introduced in the same brief"),
documented for consts but never generalized to all new pub surface.

## Fix

v2 re-frame: the same lib module PLUS its production caller in the same
brief — a thin wake observation bin (real ORIENT/SELECT read path, logs the
choice, dispatches nothing). Also folds the legit reviewer warn: a bounded
pagination ceiling on `fetch_open_issues`.

## Prevention

Generalize `docs/brief-anchors.md ## Const-introduction pattern` to all new
pub items: a brief introducing pub surface MUST name its production caller
(same brief) or pre-declare the sanctioned annotation. Lands in the same PR
as this RCA.
