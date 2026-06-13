---
status: promoted
code_landing_pr: auto/brf_work_1892a_rejection_record_write_v1
promote_into: specs/concepts/mission.md (beside ## MissionState)
issue: 1892
note: >
  Pre-authored type heading for the durable objective-keyed child
  intake-rejection record (mission.md #### Operational invariants,
  INV-mission-rejection-feedback). Promoted into mission.md in the same
  PR as the pub struct ObjectiveRejectionRecord.
---

# Objective rejection record

The durable, objective-keyed record of a mission-advance child brief
rejected at the pre-mint intake gate — the feedback channel that makes
a stalled objective visible to ORIENT (`mission.md #### Operational
invariants`, the INV-mission-anchor-surface-existence stall: the
mission brief ships before the child's intake verdict lands, so the
next tick re-gathers, sees no in-flight brief, and re-frames
identically forever).

Distinct from the per-brief terminal `:state` record (`Failed {
IntakeRejected }` with `parent_brief_id`) — that is brief-keyed and
answers "what happened to this brief"; the rejection record is
objective-keyed and answers "is this GOAL stalled across many child
briefs". Distinct from `BriefOutcome` (`outcome.md`, gated B6) — an
outcome is a verifier-tier ruling on work that ran; an intake
rejection means no work ever started.

## ObjectiveRejectionRecord

One child intake rejection, recorded against the objective the child
was advancing: `brief_id` (the rejected brief's id), `reason_kind`
(the intake reject reason kind, e.g. `AnchorUnresolved`), and
`rejected_at` (the rejection timestamp). Written
best-effort by the intake reject path when the rejected brief carries
an objective join key (the `issue_number` provenance the mission
dispatcher stamps) — a write failure never blocks or alters the
reject itself. Records for an objective accumulate consecutively; an
accepted child dispatch for the same objective resets the consecutive
run (acceptance proves the frame moved past the rejection). The
consecutive-identical count derived from the run is the stall signal
ORIENT consumes: at the stall threshold (a `const` in tool source,
aligned with the three-strikes doctrine), the objective's derived
`ObjectiveState` is `Blocked` with the rejection cause visible in
mission state — SELECT skips it and the stall is readable from
mission state alone, no log archaeology.
