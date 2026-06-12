---
status: promoted
code_landing_pr: auto/brf_work_1917_composer_qname_grounding_v6
promote_into: specs/concepts/mission.md
promote_as: "## QnameGroundingOutcome (sibling of the other ## sections, before #### Operational invariants)"
realizes: "#1917 (mission composer qname grounding); governing invariant mission.md INV-mission-qname-grounding"
---

The realizing slice (#1917) MOVES the `## QnameGroundingOutcome` section below,
verbatim, into `specs/concepts/mission.md` — before `#### Operational
invariants` — in the SAME PR that lands the `pub enum QnameGroundingOutcome`
type, then sets `code_landing_pr` and `status: promoted` here. This is
mechanical promotion of a pre-authored heading, not spec design (CLAUDE.md
## Mechanics; the #1656 scar). If the slice implements grounding without a new
top-level `pub` type, this draft stays dormant — a draft is a pre-declaration,
not a mandate to introduce the type.

## QnameGroundingOutcome

The rich outcome of grounding one `Cfdb` anchor qname against the SHA-pinned
cfdb snapshot during FRAME contract composition (`INV-mission-qname-grounding`).
Three outcomes, one per rung of the grounding ladder: the qname resolved
**exactly** and is kept untouched; the qname resolved as a **unique suffix**
and is canonicalized — the outcome carries the full canonical qname that
replaces the composed one; the qname **did not resolve or was ambiguous** and
the assertion downgrades to a `Behavior` anchor. Never a bare `bool`: the
canonicalized qname and the downgrade reason are what the mission trace event
carries, so a stalled objective's grounding history is readable from the
stream.

Distinct from `anchor_resolver.md ## AnchorResolution`, which is the
*intake-side, daemon-owned* verdict on a submitted brief's anchors
(resolve / `FactAbsent` reject / `ToolUnavailable` retry): grounding is
*composer-side and corrective* — it runs pre-submit and rewrites the contract
so intake's verdict never fires on a guessable defect. Both walk the same
snapshot; only intake's verdict is authoritative.
