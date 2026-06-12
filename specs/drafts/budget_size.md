---
status: draft
code_landing_pr: null
promote_into: specs/concepts/brief_contract.md (beside the budget prose) or specs/concepts/intake_validation.md — realizing slice picks the owning doc and records why
issue: 1766
note: >
  Pre-authored type heading for the t-shirt wall-clock preset
  (operator-directed 2026-06-10, design ratified in issue #1766). The
  realizing slice promotes ## BudgetSize into the owning concept doc in
  the same PR that lands the pub type.
---

# Budget size

Captain shorthand for the per-attempt wall-clock budget: `budget.size`
(`S` | `M` | `L`) resolved to `max_wall_seconds` at intake in ONE place
(const table in tool source — no config ceilings, no baseline files,
per the no-metric-ratchets rule). Every downstream consumer (reaper,
dashboard, drivers) keeps reading `max_wall_seconds` unchanged — zero
consumer churn, no split-brain second source of the budget.

- `S` → 1200 — one-seam mechanical change, gated on READ surface, not
  diff LOC (a 10-LOC fix in a tangled chain is an `M`; brf 1741 v1
  died in pure discovery: ~2500 LOC read, 0 written).
- `M` → 2400 — the daemon default (`DEFAULT_WALL_CLOCK_SECONDS`,
  two-boot-aware: recon boot + write boot per attempt); also the
  meaning of size-absent.
- `L` → 3600 — REQUIRES a `size_rationale` naming why the
  split-the-slice test does not apply (mechanical sweep / doc-heavy /
  test-heavy). Intake rejects an `L` without rationale — the guardrail
  that keeps presets from becoming budget-up-instead-of-split
  (`docs/rca/brf_work_1741_two_lane_disagreement.md`: split first,
  never budget up).
- No `XL` — past 3600 the slice is mis-sized by definition.

`size` and an explicit `max_wall_seconds` are mutually exclusive;
intake rejects a brief carrying both. Distinct from the per-attempt
reaper accounting (`brief_retry_budget.md`) — this is the SUBMIT-side
shorthand; the reaper never sees `size`, only the resolved seconds.

## BudgetSize

Rich enum (`S` | `M` | `L`) on the brief's budget — never a bare
string or integer at the contract layer. Resolved to
`max_wall_seconds` by intake via the const table above; absent means
`M`/default. Carried beside (mutually exclusive with) the explicit
`max_wall_seconds` field; `L` carries its mandatory rationale.
