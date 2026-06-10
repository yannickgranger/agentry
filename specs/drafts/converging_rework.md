# Converging rework — budget extension for loops that are provably converging

> Draft (pre-promotion). Realizes #1762. Promotes into
> `specs/concepts/brief_retry_budget.md` WITH the wire type when the
> realizing slices land (heading hard-coupled per `specs/dialect.md`).
> Origin: B3b2 v1 (`docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md`):
> round-1 blockers all cleared, round 2 found one NEW blocker on fresh
> surface, `max_retries=2` exhausted while the loop was strictly
> converging. A fixed budget conflates *non-converging* (same findings
> repeat — the budget's real target, the nil-rework family #1739/#1751)
> with *converging* (each round clears its predecessor and findings are
> new).

## ConvergingRework

A rework round N is **converging** iff both:

1. **Predecessor cleared** — every Blocker finding of round N-1 is
   resolved in round N's diff. The role-binary write-pass gate already
   proves complete finding coverage (#1737 R1).
2. **Findings disjoint** — round N's Blocker findings are disjoint from
   round N-1's (the divergence-identity backstop already compares,
   #1737 R2; `rework_decision_prior.json` is the comparison substrate,
   `orchestrator-types/src/recon.rs`).

The daemon cannot see this today: convergence facts live in the role
binary's recon/write-pass passes; the orchestration loop sees only
`attempt`/`max` (`rework_dispatch.rs:84`). Carrying convergence to the
FSM is therefore a **wire change** — producer (role binary stamps a
convergence marker on the ReworkNeeded terminal outcome) and consumer
(FSM `increment_or_fail`) — and per the #1741 RCA split test it ships
as two slices, producer first.

#### Operational invariants (target shape)

- Extension is granted **at most once per brief**, only when the
  breaching round is converging, and never beyond
  `MAXIMUM_ATTEMPT_CAP` (`lifecycle.rs:22`).
- Non-converging exhaustion is byte-for-byte unchanged — same terminal
  `BudgetExhaustedOrNoUpstream` detail string.
- `INV-CaptainRework` (deliberate operator rework does not increment)
  and `INV-InfraBlockerNoBump` (infra failures do not consume budget)
  are untouched (`brief_retry_budget.md`).
- A missing/absent convergence marker means NOT converging (park-style
  conservative default; pre-change producers parse as non-converging).
