---
status: promoted
code_landing_pr: auto/brf_work_1656_ci_infra_classify_v2
promote_into: specs/concepts/agent_contract.md
promote_as: "## CiFailureKind (sibling of ## AttemptResult / ## PollExhaustOutcome, before #### Operational invariants)"
realizes: "#1656 (ci-watcher infra classification); governing invariant brief_retry_budget.md INV-InfraBlockerNoBump"
---

The realizing slice (#1656) MOVES the `## CiFailureKind` section below, verbatim,
into `specs/concepts/agent_contract.md` — placed beside the sibling ci-watcher
enums (`## AttemptResult`, `## MergeRetryOutcome`, `## PollExhaustOutcome`),
immediately before `#### Operational invariants` — in the SAME PR that lands the
`pub enum CiFailureKind` type, then sets `code_landing_pr` and `status: promoted`
here. This is mechanical promotion of a pre-authored heading, not spec design
(CLAUDE.md ## Mechanics; the #1656 scar).

## CiFailureKind

The kind of a red CI result, as judged by the ci-watcher: a failure of the
*infrastructure* CI ran on versus a failure of the *code* under review.
`Infrastructure` is the runner failing for reasons unrelated to the code — it
ran out of disk, went offline, was cancelled by the system, or hit a system
error. `Code` is a genuine code failure: a failing test, clippy, or build check.

The ci-watcher classifies a red CI result before routing it. An `Infrastructure`
failure is surfaced as the advisory observer-source `infra_blocker`
(`## EventKind`) and escalated for an operator decision — it does **not** route
back to the coder as a budget-consuming rework, because an infra flake is not a
defect the coder can act on and burning the bounded retry budget on it would
orphan a brief whose code is fine (`brief_retry_budget.md`
`INV-InfraBlockerNoBump`). A `Code` failure keeps the existing budget-consuming
rework path. Classification is conservative: only a positive infrastructure
signature diverts a failure off the default `Code` path, so an unrecognised or
genuine code failure is never mis-surfaced as infrastructure.

Distinct from `PollExhaustOutcome`, which classifies why the *poll loop*
exhausted without CI ever concluding (transient pending vs an unreachable status
endpoint); `CiFailureKind` classifies an observed *conclusive* red result.
