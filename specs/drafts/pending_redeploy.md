---
status: promoted
code_landing_pr: auto/brf_work_1834a_pending_redeploy_marker_v1
note: >
  ## PendingRedeploy was promoted into specs/concepts/briefing.md beside
  ## RedeployTarget in the same PR that landed the pub type (#1834a).
  This file retains the bounded-context prose for historical reference;
  the gated heading has moved to its owning concept doc.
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

The `## PendingRedeploy` type heading has been promoted into
`specs/concepts/briefing.md` alongside the pub type landing in
`orchestrator-types`. See that file for the authoritative spec.
