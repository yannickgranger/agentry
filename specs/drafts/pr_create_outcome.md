---
status: promoted
code_landing_pr: auto/brf_work_1899_shipper_pr_adoption_v1
promote_into: specs/concepts/agent_contract.md
promote_as: "## PrCreateOutcome (sibling of ## PrCreateResponse, before #### Operational invariants)"
realizes: "#1899 (shipper ship-after-push idempotency); scar brf_work_1863_frame_anchor_existence_v1 (409 verdicted a converged brief Failed); companion defect #1920 (duplicate-walk traversal of the non-idempotent leg)"
---

The realizing slice (#1899) MOVES the `## PrCreateOutcome` section below,
verbatim, into `specs/concepts/agent_contract.md` — placed beside the sibling
shipper type (`## PrCreateResponse`), immediately before
`#### Operational invariants` — in the SAME PR that lands the
`pub enum PrCreateOutcome` type, then sets `code_landing_pr` and
`status: promoted` here. This is mechanical promotion of a pre-authored
heading, not spec design (CLAUDE.md ## Mechanics; the #1656 scar).

## PrCreateOutcome

The classified result of the shipper's ship-after-push PR step, replacing the
create-only success/failure binary. Ship-after-push is idempotent: the branch
push has already updated whatever PR exists for `(head, base)`, so the PR step's
job is to GUARANTEE an open-or-merged PR exists and hand its identity to the
ci-watcher — not to insist on having created it.

- `Created` — the forge accepted the create call; carries the new PR's number,
  URL, and head SHA (the `PrCreateResponse` fields).
- `AdoptedExisting` — an OPEN PR for the same `(head, base)` already exists
  (forge 409 on create, or found by a pre-create query). The push already
  updated its head; the shipper adopts it: re-emits the shipper-shaped handoff
  (pr_number, pr_url, post-push head SHA — the same message contract the
  `RebaseOutcome` rail re-emits) and the leg verdicts Shipped. At most the
  title/body are updated.
- `AlreadyMerged` — a MERGED PR for the same head exists; the work is on the
  base branch. Success: nothing to watch, the leg verdicts Shipped with the
  merged PR identity.
- `RejectedClosed` — a CLOSED-unmerged PR for the same head exists and the
  forge refuses a new one. A genuine failure carrying that motive — the only
  variant that routes to Failed.

A second traversal of the ship leg — rework re-ship after a CI-red round,
a re-walk, any future legitimate repeat — lands on `AdoptedExisting` instead
of dying on the forge's duplicate-PR 409. An existing open PR is the success
state of ship-after-push, never an error (#1899; the
brf_work_1863_frame_anchor_existence_v1 scar where a 409 verdicted a
converged, green, subsequently-merged brief `acceptance_failed`).

Distinct from `PrCreateResponse`, which is the parsed shape of one successful
forge create/lookup response (the pr_number + pr_url handoff payload);
`PrCreateOutcome` classifies WHICH ship-after-push situation produced that
identity (or the one failure that produces none). Distinct from
`RebaseOutcome`, which classifies the pr-rebaser's rebase attempt on an
already-adopted PR.
