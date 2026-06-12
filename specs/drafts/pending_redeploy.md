---
status: draft
code_landing_pr: null
note: >
  Pre-authored type heading for #1834 v0 (pending-redeploy admission hold,
  notify-only). The realizing slice promotes ## PendingRedeploy into the
  owning concept doc (briefing.md, beside ## RedeployTarget) in the SAME PR
  that lands the pub type. Prose invariants already pre-landed gate-green in
  orchestration.md ## BriefSequencer ("Pending-redeploy admission hold") and
  briefing.md ## RedeployTarget (second-consumer paragraph).
---

# Pending redeploy

Daemon-side scheduling of a captain-requested redeploy (#1834, v0
notify-only). The marker is the single source of "a redeploy is owed":
while it exists the `BriefSequencer` holds intake admission
(`orchestration.md ## BriefSequencer`, "Pending-redeploy admission
hold") so the fleet drains; on quiescence the daemon notifies. The
marker schedules WHEN a redeploy happens; the sanctioned `just
redeploy` protocol (SHA fence, atomic all-runner rebuild —
`docs/captain-doctrine.md`) stays the only executor and owns WHAT.

Distinct from `briefing.md ## RedeployTarget` — that names WHICH
binaries a single brief touches (per-brief data); this marker is the
fleet-level aggregation of those requests into one pending obligation.
Distinct from `brief_lifecycle.md`'s `redeploy_preflight::scan_inflight`
— that classifies quiescence (REUSED here, never re-derived); the
marker is what makes the quiescent window worth watching for.

## PendingRedeploy

The pending-redeploy marker record, persisted at a single well-known
state-redis key with a canonical accessor (no hand-formatted key
literals — the `arch-ban-brief-key-literal` discipline applies to this
namespace from birth). Carries:

- the requesting session (opaque identifier, mirrors
  `Brief.submitted_by`),
- the merged base SHA the redeploy must build from,
- the union of `RedeployTarget` values from the landed briefs that
  requested it (`briefing.md ## RedeployTarget`),
- the request timestamp.

Created by a captain CLI request subcommand (the captain REQUESTS, the
daemon schedules); cleared on redeploy completion or explicit captain
cancel. While present: sequencer admission holds, in-flight briefs run
to terminal, and on `scan_inflight` quiescence the daemon emits the
notify trace event + log line naming the SHA and target union. The
daemon never executes the redeploy and never restarts itself in v0 —
the self-restart handoff is #1834's explicitly deferred hard part.
