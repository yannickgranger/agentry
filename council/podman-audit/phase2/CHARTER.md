# Podman insulation — field-council charter (PHASE 2: correct the RFC layer)

Phase 1 is done: `council/podman-audit/ground-ledger.md` is the converged, peer-validated
diagnosis. Phase 2 is the INVERSE of Phase 1 — **constructive, not diagnostic.**

## The loop position
- Phase 1 (done) — ground evaluation: what the code IS and what's wrong with it.
- **Phase 2 (THIS PHASE)** — read all related RFCs, then **design the architecturally-correct,
  IaC-optimal target** and **reorganize the RFC layer** to it.
- Phase 3 (later) — cascade RFC → specs → code.
- Phase 4 (later) — delete every podman-mentioning cruft not in the corrected specs.

## THE ONE BINDING RULE (the operator's correction, verbatim intent)
**Correct the RFC toward the IaC-IDEAL, NOT to match the accumulated cruft.** The ground
ledger tells you what to FIX; it does not tell you what to BUILD. The correct target may be
**none of today's homes** — design what SHOULD exist for clean IaC, then say which RFCs
must change to declare it. Accumulated cruft has no vote. (The two-way rule still applies to
genuine *implementation truths* the ledger surfaced — e.g. the clean composition-root seam,
which is correct and should be the model — but architectural sins are defects to design out,
not ground truth to preserve.)

## Grounding (read these)
- `council/podman-audit/ground-ledger.md` — the diagnosis (the clean seam + the 7 findings +
  the crate axis + the 5 inherited questions). **This is the problem statement.**
- The **related RFCs** (the existing authority to be CORRECTED, not preserved):
  `docs/rfc/RFC-orchestration-substrate.md` (the Executor port, RFC #722),
  `docs/rfc/RFC-declarative-workloads.md` (Workload/render/§17),
  `docs/rfc/RFC-provisioning-bounded-context.md` (**OBSOLETE** — banner says do-not-cite; read
  only to understand what was superseded), `docs/rfc/RFC-topology-reconciler.md` (controller/
  actuator, §9-H3/H4), `docs/rfc/RFC-runtime-crate-topology.md`,
  `docs/rfc/RFC-orchestrator-runtime-cleavage.md`. Skim `specs/concepts/{provisioning,spawner,
  brief_lifecycle}.md` for the enforced contract layer.

## The five questions to ANSWER toward the ideal (from the ledger)
1. **Where does the per-brief Execution podman adapter live** — given it is forked across
   `provisioning-podman` (`agent_lifecycle`/`workload`) and `orchestrator-runtime/spawner/*`,
   and `executor::localpodman` has no crate of its own? (Does the per-brief Execution adapter
   become its own crate? does it fold the spawner tree? what is its name?)
2. **Is `provisioning-podman` one adapter or two** (substrate vs per-brief Execution), and what
   does its scope/name become?
3. **What is the per-brief operational seam** — F5 shows the daemon names the concrete crate
   via free fns, not a port. What port/abstraction mediates reap/liveness/terminate so a
   `NomadExecutor` satisfies it? (Recall topology-reconciler §9-H3 "backend-neutral observe
   port" + §9-H4 retire `RunSignal` — is that the answer, or is it Executor/ReaperSink?)
4. **How does the abstraction stop speaking podman** (F6) — the kernel/engine/`ReaperSink`
   contracts + `DnsResolution::NetworkMissing` that presume the runtime?
5. **What retires the §722 S3 transitional state** (F7) so the boundary is drawn once?

## Per-lens CONSTRUCTIVE focus (design the correct target through YOUR lens)
- **ddd** — the correct bounded contexts + which one OWNS the per-brief Execution adapter;
  the homonym resolutions (reconcile, Container). Name the contexts and their adapter homes.
- **clean-arch** — where the adapter boundary is DRAWN (one place), the operational seam as a
  PORT (not free fns), and how the kernel/engine/port docs become backend-neutral. The
  dependency rule must hold by construction.
- **solid** — the correct SRP split (does provisioning-podman become one-reason; does the
  per-brief Execution adapter separate); the port the operational ops implement against (OCP
  for a real 2nd backend); out of the Zone of Pain.
- **rust-systems** — the correct CRATE topology + Cargo edges: which crates exist, what each
  owns, the edges, whether the per-brief Execution adapter is its own crate, where the
  composition roots sit. Acyclic + minimal + back-dep-fence-clean by construction.

## Deliverable (each lens)
Write your target-design proposal to `council/podman-audit/phase2/<lens>.md`. State: the
TARGET (the correct topology through your lens), and for each of the 5 questions your
answer + WHY (toward the ideal). End with **RFC IMPACT** — which RFC(s) must change and the
specific contract/section, so the lead can author the edits. Mark your task completed ONLY
after the file is on disk (a Phase-1 lens marked done without writing — do not repeat that).

## Coordination (agent-team) + convergence
Claim your task (TaskUpdate owner=<your name>). After writing, read the other three and
cross-challenge by SendMessage; converge on ONE target (or record a contested fork with both
positions + the deciding criterion). The lead (`main`) synthesizes the converged target and
**authors the actual RFC edits** (the intent layer is the Captain's hand — you PROPOSE the
reorganization; the lead transcribes it into the RFCs). Reply approve:true to a shutdown_request.
