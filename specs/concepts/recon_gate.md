# Recon gate

The bounded context that owns *the coder recon decision artifact* —
read-and-reuse-before-scaffolding. When the coder runs under the two-pass
recon lifecycle, the first (read-only) pass must PROVE it read the workspace
before the second (write) pass is allowed to scaffold anything. The proof is
a decision artifact emitted to `/recon/decision.json` (host path
`brief_workspace.md ## BriefWorkspace`'s `scratch_path`); between the two
passes `LocalPodmanExecutor::dispatch` runs a presence / non-empty gate over
it, and unlocks the write pass ONLY when the artifact exists, parses, and
carries at least one citation. No citation → recon incomplete → write pass
blocked, surfaced as a terminal rework outcome (a Blocker), never a silent
ship.

This doc owns the DECISION ARTIFACT — the typed proof and the gate's
presence / non-empty contract. Distinct from `brief_lifecycle.md` and
`spawner.md`, which OWN the lifecycle mechanics: `spawner.md ## PodmanSpawner`
owns the per-pass `:ro` / `:rw` mount + `suppress_fsm_events` wiring, and
`brief_lifecycle.md` owns the FSM that records the coder's `CoderStarted` +
terminal `RoleDone`. The recon gate does not own when the passes run or how
the FSM transitions — it owns only the artifact those passes exchange and
the read-before-write claim that artifact substantiates. The mechanical
verifier that checks each citation RESOLVES to real source is a later slice;
this context lands the type and the presence / non-empty gate only.

## ReconDecision

The read-and-reuse proof the recon pass emits to `/recon/decision.json`. A
`ReconDecision` carries the set of citations the coder produced while reading
the workspace in the read-only recon pass. The write-pass gate unlocks the
write pass ONLY when this artifact exists, parses as a `ReconDecision`, and
carries at least one citation; an empty citation set means recon is
incomplete and the write pass is blocked.

The artifact round-trips through serde so the executor can read it back off
the shared scratch dir between the two passes. The gate reads it file-private
in `LocalPodmanExecutor::dispatch`; it is NOT a `RolePrecondition` — a
precondition evaluates `Brief.payload` pre-spawn and cannot observe a
post-spawn artifact.

## Citation

One citation: an API-call or ownership / borrow claim the coder leans on,
pinned to the source span it was read from. `file` is workspace-relative; the
span is the inclusive line range `line_start..=line_end`. `claim` states the
obligation the cited span substantiates — the concrete API signature the
coder will call, or the ownership / borrow rule it relies on.

A citation is the unit of the read-before-write proof: every API the write
pass will call and every ownership / borrow obligation it leans on must be
pinned to the source span the recon pass actually read. The mechanical
verifier (a later slice) checks that each citation's span resolves to real
source; this context only pins the claim to the span.
