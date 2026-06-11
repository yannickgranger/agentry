# The slice needed a new top-level pub type with no pre-authored spec draft — the coder ground the graph-specs rail to terminal, with the reviewer misclassifying each strike as infra

**Briefs:** brf_work_1823a_fence_scope_parity_v1
**Class:** spec-gap-grind (raise-don't-grind family, #1656)

## Proof

Round 1: private `FenceScope` on the pub `FENCE_MATRIX` → clippy
`private_interfaces` blocker. Round 2: pub `FenceScope`, no `##` H2 →
graph-specs reject inside `scripts/arch-check.sh` → acceptance exit 1
with quality-mech all green; reviewer emitted `infra_blocker`
("not actionable by a coder rework") and `done failed
cause:infra_acceptance`. Round 3: same rail, second infra strike →
terminal `acceptance_failed`.

## Structural truth

Expressing per-fence-kind scope on the pub matrix REQUIRES a new pub
type; the coder cannot author its spec heading. No
`specs/drafts/` draft existed at the brief's base SHA, so every shape
the coder could reach was fenced. Secondary: the reviewer classifies a
graph-specs arch-check failure as infra — it is the diff's own pub
surface, fully coder-actionable with the right context.

## Fix

`specs/drafts/fence_scope.md` pre-authored + merged (PR #1878); v2
brief instructs promotion into `reviewer_fence.md` WITH the type.

## Prevention

Pre-dispatch: any brief whose AC implies a new pub type ships with a
pre-authored draft + promotion verb. Reviewer-side: classify
graph-specs failures as coder-actionable findings, not infra (filed).
