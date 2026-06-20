# Podman insulation — field-council charter (PHASE 1: ground evaluation)

A four-lens agent-team council. We run a **loop**; this charter governs **Phase 1 only**.

## The loop (for context — do NOT run ahead)
1. **Phase 1 — ground evaluation (THIS PHASE).** Audit *every* `podman` occurrence in
   the code. Diagnostic only. **NO RFC. NO prescription. NO "should" / "we need".**
   Output = a findings ledger of *what the code IS* and *what is architecturally wrong
   with it*, judged by your lens. Present-tense facts + a per-finding lens verdict.
2. Phase 2 — correct the RFC layer toward the architecturally-correct, IaC-optimal
   target (NOT to match the accumulated cruft). *Later. Not now.*
3. Phase 3 — top-down cascade RFC → specs → code.
4. Phase 4 — delete all podman-mentioning code not in the corrected specs.

**Phase-1 discipline:** you are reading the territory, not drawing the map. Report the
disease, never the cure. A sentence containing "should", "I propose", "move X to Y", or
an RFC edit is OUT OF SCOPE for Phase 1 — record it instead as a *symptom* ("X is in
crate C but is consumed only by context E" — fact; not "move X to E" — prescription).

## The territory (enumerate it yourself; completion = every site accounted for)
Crates carrying `podman` (case-insensitive), by file count:
`provisioning-podman` (37), `orchestrator-runtime` (37), `provisioning` (11),
`orchestrator-types` (7), `provisioning-cli` (6), `agentry-role-runtime` (5),
`provisioning-model` (2), `orchestrator-infra` (2), `orchestrator-dashboard` (2),
`provisioning-secrets` (1). ~32 prod `"podman"` literals, 123 distinct `Podman*`
identifiers, 72 `provisioning_podman` refs.

Enumerate with, at minimum:
- `grep -rn '"podman"' crates/ --include='*.rs' | grep -v /tests/`  (process-call literals)
- `grep -rno '\bPodman[A-Za-z]*' crates/ --include='*.rs' | sort -u`  (identifiers/types)
- `grep -rn 'provisioning_podman' crates/ --include='*.rs'`  (who depends on the adapter)
- per-crate `Cargo.toml` dependency edges for the podman crates.

## The central question this council exists to answer
Is podman properly INSULATED? Today `provisioning-podman` declares itself *"the
local-podman-substrate adapter for the **Provisioning** bounded context"* — yet it also
holds the per-brief AGENT realization (`workload.rs` argv, `agent_lifecycle.rs`
reap/liveness/terminate). The Executor PORT adapter (`executor::localpodman`) lives in
`orchestrator-runtime` and calls *into* `provisioning-podman`. Is that one coherent
adapter, two contexts smushed into one crate, or a layer/edge that is upside-down?
Diagnose — do not fix.

## Per-lens focus (audit the FULL surface through YOUR lens)
- **ddd** — bounded contexts. Which context OWNS podman vs USES it? Is *Provisioning
  (durable substrate: redis/meili/net/images/bake)* vs *per-brief Execution
  (dispatch/run/reap of agent containers)* one context or two? Homonyms ("Container",
  "reconcile", "Workload" across contexts). Aggregate boundaries. Context mapping.
- **clean-arch** — the dependency rule + layers. Does podman (a detail) leak above the
  adapter? Is the kernel (`orchestrator-types`) podman-free? Is the engine
  (`provisioning`) podman-free? Are the ports (Executor / ReaperSink / BriefInventory /
  Provisioner / *Probe) pure? Composition root. Does each crate's name SCREAM its concern?
- **solid** — SRP (does `provisioning-podman` have ONE reason to change, or two —
  substrate + per-brief?). ISP, DIP (daemon depends on abstractions, not podman?), OCP
  (could a `NomadExecutor` drop in with zero daemon edits?). Main-sequence / Zone-of-Pain.
- **rust-systems** — crate granularity + Cargo edges. Is `provisioning-podman` the right
  crate boundary? Back-dep + forward-dep reality. Compile fan-out. Trait object safety.
  Where does podman live as a CRATE, and is that edge acyclic + minimal?

## Output (each lens)
Write your findings to `council/podman-audit/<lens>.md` (lens ∈ ddd | clean-arch | solid
| rust-systems). Per finding:
```
### <site / type / crate-edge — short title>
- WHERE: <file:line | crate | edge>
- IS: <present-tense fact>
- VERDICT: correct | cruft | mis-homed | layer-leak | context-blur | duplication | dead | red-flag
- WHY: <the architectural reason, in your lens>
```
End your file with a **COVERAGE** section listing the podman sites you examined, so the
synthesis can verify every occurrence was audited. Keep it tight; no cure, only diagnosis.

## Coordination (agent-team)
- Claim your lens task on the shared task list (TaskUpdate owner=<your name>); mark it
  `completed` when your `<lens>.md` is written.
- After writing, READ the other three `<lens>.md` files and **cross-challenge** via
  SendMessage: where another lens's verdict conflicts with yours, or misses something your
  lens sees, message that teammate by name. Revise your file on a genuine correction.
- The lead (`main`) synthesizes the converged ground ledger and will request shutdown when
  the council converges. Reply to a `shutdown_request` with `approve: true`.
