# Rework papertrail (draft — promotes into `recon_gate.md`)

Drafts for the rework-phase decision artifact (#1737). The realizing slice
promotes the `## ReworkDecision` heading below into `specs/concepts/
recon_gate.md` WITH the new pub type (the heading is hard-coupled to the
type per `dialect.md`); the lifecycle prose already lives in
`recon_gate.md #### The rework papertrail`.

## ReworkDecision

The root-cause proof the recon pass of a REWORK attempt emits alongside its
`ReconDecision` — the rework twin of the read-and-reuse proof. Where
`ReconDecision` proves the coder read the workspace, `ReworkDecision` proves
the rework coder diagnosed the failure before re-attempting: a fresh coder
session has no memory of the prior round, so the diagnosis must be an
artifact, not a recollection.

Carries one entry per `PriorFinding` (`runner.md ## PriorFinding`), each
with exactly one of:

- **`root_cause`** — the diagnosed cause, span-cited with the same
  `Citation` discipline as recon (`recon_gate.md ## Citation`); a symptom
  restatement is not a root cause. Plus **`divergence`** — what this round
  changes versus the prior round's approach. A divergence equivalent to the
  prior round's is invalid by construction (the same-path re-attempt is the
  waste the gate kills).
- **`conflict`** — the typed out-of-reach case: the finding cannot be
  resolved without violating a brief boundary or a governing spec clause
  (both cited). A conflict entry routes the brief to the existing
  `CoderDisagreed → operator_decision` park
  (`brief_lifecycle.md`), budget-neutral — the papertrail IS the park
  payload; no re-attempt is spawned.

Round-trips through serde to `/recon/decision.json`'s sibling path on the
shared scratch dir; the write-pass gate and the verifier-tier honesty check
read it back (`recon_gate.md #### The rework papertrail`). Inputs to the
emitting pass: the `PriorFinding` set AND the prior round's
`ReworkDecision` (absent on the first rework round) — recurrence is an
in-context diff, never a memory.

Maps to `pub struct ReworkDecision`.
