# Healthy convergence cut short — two rework rounds each cleared their blockers and the loop ran out of budget one round before the last panic guard

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_475_b3b2_mission_frame_dispatch_v1
**Class:** semantic-review / budget-exhausted-while-converging

## Proof

Round 1 blockers: mechanical (fmt raw-string prefix error in tests, clippy
too-many-arguments 8/7, test compile fail). Round 2: all cleared; the model
review then found one NEW Blocker — `extract_contract_json` slice panic on
a stray `</contract>` before the first `<contract>` — plus 3 warns.
`max_retries=2` exhausted with the loop still converging. NOTE: rework
findings reached the coder correctly (`upstream=coder-claude-agentry`) —
first post-#1747 confirmation the repaired loop iterates.

## Structural truth

Not a closed verb path and not a sizing miss: distinct findings each round,
real fixes between rounds. A fresh-surface model review after each fix pass
can always surface one more finding; a 2-round budget assumes the review
surface is static.

## Fix

v2 re-dispatch grounded on the residuals as boundaries (panic-safe tag
extraction; no blocking I/O on the async path; temp-file hygiene;
string-literal-honest brace scanning), with the v1 branch cited as
reusable prior work.

## Prevention

Carry forward: residual findings from an exhausted-but-converging brief
become v2 boundaries verbatim — never a blind re-run.
