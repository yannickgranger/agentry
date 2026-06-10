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

---

# v2 (distinct root cause): a zero-change rework round was classified shipped — the nil rework burned the reviewer budget

**Briefs:** brf_work_1728_mission_gatherer_v2
**Class:** harness / rework-loop

## Proof

reviewer-mechanical flagged 12 `unwrap_used` blockers (22:45Z, all in the
new peer-test files). The rework coder session ran 22:55–23:01 and emitted
ZERO changes; the runner exitpoint logged "working tree has zero changes,
skipping cargo gates" and verdicted the round `shipped`. The unchanged diff
re-hit the byte-identical 12 sites (23:04) and reviewer-mechanical's rework
budget (2/2) exhausted to terminal `AcceptanceFailed` (23:13).

## Structural truth

On a rework attempt, outstanding blocker findings exist by definition — a
zero-change reply means the round did nothing, and `shipped` is always the
wrong classification. The no-op was invisible in the verdict: the terminal
reason names the reviewer's budget, not the nil round that consumed it.
Neither the brief nor the coder's competence is the cause; the harness
accepted an empty reply as a completed rework.

## Fix

#1739 — rework-aware zero-change exitpoint: PriorFindings present + zero
changes → failed round (or, post-#1737, an invalid `ReworkDecision`).
Gatherer re-dispatch (v3) carries the workspace-lint reality in its
semantics so attempt 1 avoids the unwrap class entirely.

## Prevention

#1737 papertrail (spec merged, #1738): an empty rework round without a
per-finding conflict entry cannot pass the write-pass gate; the
divergence-identity backstop parks a finding that survives a round
unchanged.

## Re-attribution (2026-06-10, #1746)

The nil rework rounds above have a deeper structural cause than the
runner's zero-change exitpoint: `dispatch_reworks` addresses the findings
Message to `resolve_rework_target` (declared `rework_target` edge, else
first upstream), while the FSM full-reset re-runs the coder at the entry
node. With no `rework_target` declared in `agentry-self-host-v0` and the
formatter inserted upstream of every verifier, all rework findings were
addressed to `formatter-agentry` — the rework coder's inbox never carried
them. The coder did not "do nothing against findings"; it was handed an
empty findings set. Proven on `brf_work_1737_rework_papertrail_r1_v1`'s
trace; historical rounds (trimmed traces) are strong inference. Fix:
explicit `rework_target` on every self-host/bugfix/spec-edit edge
(#1746 data layer) + spec-and-fence slice (#1746 code layer). The #1739
park fence remains correct — it is what surfaced this.
