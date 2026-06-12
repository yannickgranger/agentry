---
status: draft
code_landing_pr: null
promote_into: specs/concepts/brief_state_stream.md (beside #### Retention bounds)
issue: 1970
note: >
  Pre-authored type heading for the durable failure-motive record
  (brief_state_stream.md #### Retention bounds, "Failure-motive
  durability"). The realizing slice promotes the heading into
  brief_state_stream.md in the same PR that lands the pub type, per
  the spec pre-existence mechanics. If the implementation can carry
  the motive entirely through existing typed payloads (ReviewFinding /
  blocker structures serialized to the key) with no new top-level pub
  type, this draft retires unpromoted — the prose contract in
  brief_state_stream.md stands on its own.
---

# Failure motive

The durable record of WHY a brief failed, written by the daemon at
terminal-Failed verdict time to `agentry:brief:{id}:motive` before
trace deletion (`brief_state_stream.md #### Retention bounds`,
"Failure-motive durability").

Distinct from the shallow terminal `reason` on the `:state` record —
that is the one-line classification (e.g. `acceptance_failed`); the
motive carries the deep blocker (findings with file:line, rule names,
cause chain) the failure ledger needs for class attribution.
Distinct from the failure ledger itself (`agentry:failure_ledger`) —
the ledger is the harvested, classified index; the motive key is the
per-brief source it harvests from.

## FailureMotive

The motive record serialized to `agentry:brief:{id}:motive`: the
terminal failure's cause classification, the blocker payload that
drove it (reviewer findings, acceptance diagnostics, or failure cause
chain — reusing the existing typed finding structures, never a
re-derived parallel shape), and the verdict timestamp. Written once
at terminal-Failed verdict, before trace deletion; 30-day TTL with
its sibling keys.
