# Podman insulation — TARGET ARCHITECTURE (Phase 2 converged)

The field-council's converged, cross-challenged design — toward the IaC-ideal, not the
accumulated cruft. This is the design authority Phase 3 cascades (RFC → specs → code). Lead
synthesis of the four `phase2/<lens>.md` proposals + the resolved Q3 fork.

## The target in one sentence
A NEW crate **`execution-podman`** owns ALL per-brief Execution realisation, below the kernel
ports; every consumer reaches it through a PORT (never a crate name); no port — kernel,
engine, or runtime — speaks podman in type OR prose; and the boundary is drawn ONCE (the
§722-S3 keystone IS this crate cut).

## Two bounded contexts, one adapter crate each (split by REASON-TO-CHANGE, not mechanism)
- **Provisioning** (durable substrate: redis/meili/net/images/bake) → keeps `provisioning-podman`,
  which **narrows to substrate-only** (`agent_lifecycle.rs` + `workload.rs` LEAVE). **No rename**
  — the name was never wrong, only over-stuffed; the scope contracts to match it.
- **Spawner/Execution** (run + reap one in-flight brief's container) → a **NEW crate
  `execution-podman`** that folds, by MOVE not rewrite: `LocalPodmanExecutor` + the whole
  `spawner/*` tree (`command/member/env/mounts/event_loop/provisioning`) **out of
  orchestrator-runtime** (today a *module* with no crate identity) + `agent_lifecycle.rs` +
  `workload.rs` **out of provisioning-podman** (zero substrate callers). The ONE coherent podman
  realisation of the Execution context, below the `Executor` port.

Both shell `podman` — but that is *mechanism*, not *reason*. A future `provisioning-nomad` +
`execution-nomad` would be two crates for the same two reasons.

## The five questions — converged answers
- **Q1 (where does the Execution adapter live):** its own crate `execution-podman`, folding the
  three forked homes. A crate (not a module) is what forces the port and gives the adapter the
  compile/change-unit identity it lacks today (RFC-runtime-crate-topology §1 P-2: verifier-scope
  = crate-scope).
- **Q2 (is provisioning-podman one adapter or two):** two today, ONE after the fold; substrate-
  only; name stays.
- **Q3 (the operational seam) — RESOLVED: the 5 free fns split by SCOPE into THREE surfaces,
    two contexts, ONE adapter, ONE mechanism.**
  - **Run-scoped** (caller holds one pre-formed key) → **widen the existing `Executor`**:
    `check_container_running(name)` → `observe(handle) -> Liveness{Live|Gone|Uncertain}`;
    `terminate_container(name,sig)` → `signal(handle, Abort)` (run-scoped abort, the existing
    variant). EXECUTION context, `RunHandle`-keyed. The dashboard/daemon_resume free-fn calls
    become injected `Arc<dyn Executor>`.
  - **Brief-set-scoped** (enumerates a running SET by the Execution context's own `agentry.brief`
    label) → a NEW **`Executor::list_runs(scope) -> Vec<RunHandle>`** capability (scope = one brief,
    or "all"): `reap_brief_containers(brief_label)` (one brief's N members) and
    `stop_all_brief_containers()` (operator `abort --all`, `bin/orchestrator.rs:315`) enumerate then
    `signal` each. EXECUTION context, **`RunHandle`-keyed** — the `agentry.brief`/`agentry.agent`
    labels reconstruct the handle even for daemon-untracked containers
    (`INV-spawner-cleanup-independent-of-fsm`), so no brief-free ref is needed here. **NOT** the
    reconciler's port (it reads `agentry.brief`, not `agentry.fleet`/`agentry.role`). So the
    `Executor` port gains THREE things, all Execution-context + ISP-cohesive: `observe(handle)`,
    `signal(handle, Abort|Retire)`, `list_runs(scope)`.
  - **Fleet-set-scoped** (the standing-role headcount read by `agentry.fleet`/`agentry.role`/version
    — does not exist today) → the reconciler's OWN §9-H3 `FleetObserve` port (`observe_set(scope) ->
    {count, RunRef[]}`), UNCHANGED. RECONCILER context.
  - **`RunRef`** = the RECONCILER fleet-read's brief-free addressing. A standing-role container read
    by `agentry.fleet`/`agentry.role` has NO brief, so the brief-keyed `RunHandle` ({brief_id,
    agent_id, container_name}) cannot address it (clean-arch's catch). `RunRef` is a NEW kernel type
    (`orchestrator-types`), brief-free, backend-opaque — the handle the reconciler's `FleetObserve`
    yields and its `RunSignal::Retire` (§9-H4-b surplus retire) consumes. **The exact scoping —
    whether `RunRef` stays reconciler-only or becomes a Shared Kernel type the Execution `list_runs`
    path also adopts, and the precise `observe`/`list_runs`/`signal` signatures — is a Phase-3
    spec/code detail the coder reconciles against the tree.** The RFC frames only the *ownership* +
    the `agentry.brief`-vs-`agentry.fleet` label boundary; the coder owns the signatures (specs carry
    intent as prose, never pinned types). Its `## RunRef` heading hard-couples to the new type → lands
    in the realizing slice PR (draft→promoted), not pre-landed prose — Phase-3 transcription detail.
  - **One adapter, one mechanism:** all three surfaces realise in `execution-podman` off ONE private
    `podman ps` helper. The reaper (Execution) NEVER depends on the reconciler's port — no ownership
    inversion. The line that holds (DDD): the brief-set read is set-scoped but stays EXECUTION-owned
    (it reads the Execution context's own `agentry.brief` label); folding it onto the reconciler's
    `FleetObserve` would invert ownership and conflate two label vocabularies. Honors topology-
    reconciler §9-H3 verbatim ("the reaper is per-known-brief liveness, NOT a running-SET read") +
    §8 NEW-CONTEXT — NOT reversed.
  - `ReaperSink` stays an Execution port; its kill arm DELEGATES to the Execution reap surface /
    `Executor::signal(Retire)` — F5's "abort has two homes" collapses to one (a port, never a bare
    free fn).
- **Q4 (stop speaking podman, F6) — precise scope (p2-solid verified):** the leak is at the
  **PORT-DOC** level, NOT all podman prose. The fix is a **transcription DOWN**: the spec prose is
  ALREADY backend-neutral (`provisioning.md` reads "the container network", `## NetworkProbe` reads
  "container-network I/O boundary", `NetworkMissing` = "the container network itself does not
  exist"), so the kernel/engine **doc-comments reconcile to the existing neutral spec** — do NOT
  author new prose (two-way rule; the spec is the correct side). The actual leaks to neutralize are
  the **port contracts** reasoning in podman terms: `ReaperSink::kill_containers`
  (`reaper_ports.rs`) and kernel `executor.rs:8-9`. **Legitimate adapter-realization prose is NOT a
  leak** — `podman network exists/create` in the substrate adapter, `podman kill`/`podman ps` in
  the Execution adapter describe how the adapter realises and are correct (after the keystone they
  live in `provisioning-podman` / `execution-podman`). So the NEW **doc-token fence** targets
  `podman|nomad|kube` (literal OR doc-comment) on **PORT items in the kernel/engine crates**
  (`orchestrator-types`, `provisioning`), carving out the two `*-podman` adapter crates — NOT a
  blanket podman-prose ban, which would wrongly flag legitimate adapter-realization docs. (The
  literal fence is prose-blind; this closes F6 at the port boundary precisely.)
- **Q5 (retire §722-S3, F7):** the crate cut IS the keystone. It deletes all three confessions
  (the two `executor.rs` "moves in Phase 2" docs delete; the fence's `spawner*` TRANSITIONAL
  exemption collapses to one `execution-podman/src/` regex). The OBSOLETE provisioning RFC's
  "→ provisioning-podman" target is REJECTED (it re-commits F1 by folding Execution INTO substrate).

## Cargo edges (rust-systems verified; acyclic, minimal, fence-clean by construction)
- **ADD** `execution-podman → {orchestrator-types, provisioning, provisioning-model}`.
- **ADD** `orchestrator-runtime → execution-podman` (root-only — `build_executor` constructs the
  `Arc<dyn Executor>`; held as the port everywhere else).
- **REMOVE** `orchestrator-runtime → provisioning-podman` and `orchestrator-dashboard →
  provisioning-podman` (the F5 edges; dashboard depends on `orchestrator-types` for the injected
  port).
- **UNCHANGED:** the clean seam (kernel→model, engine→types+model no -podman, provisioning-cli→
  provisioning-podman, the diamond). Back-dep fence extends verbatim: `execution-podman ↛
  orchestrator-runtime` (the daemon's needs — verifying key, workspace root, redis conn — are
  CONSTRUCTOR PARAMETERS injected at the root, never imports).
- **Two composition roots, correct:** `provisioning-cli` (substrate) + `orchestratord` (per-brief,
  selects `execution-podman` from `substrate_class`). Each names exactly one adapter, as data.

## RFC reorganization plan (which RFC, what edit — the Phase-2 deliverable, lead authors)
1. **`RFC-orchestration-substrate` (#722)** — §6: the Execution podman adapter (`LocalPodmanExecutor`
   + the `spawner/*` fold + relocated `agent_lifecycle`/`workload`) homes in the NEW
   `execution-podman` crate (NOT provisioning-podman); delete the "moves to provisioning-podman in
   Phase 2" framing. §4/§9: widen `Executor` with `observe(handle)->Liveness` + `RunSignal::Retire`;
   a new resolution pinning per-brief liveness/retire on `Executor` (Execution context), **distinct
   from** the reconciler's fleet observe (homonym callout; `RunHandle` vs `RunRef`); R5 carve-out
   updates to the `execution-podman` qname. §5: the port-prose-neutrality invariant (F6).
2. **`RFC-runtime-crate-topology`** — §4: add `execution-podman` as a net-new leaf below
   orchestrator-runtime (cite §1 P-2 verifier-scope=crate-scope as the extraction justification);
   §8: extend the dependency-direction fence (`execution-podman → {types, provisioning, model}` only;
   nothing depends on it but the daemon root; `execution-podman ↛ orchestrator-runtime`).
3. **`RFC-declarative-workloads` §17 + §8** — correct the adapter home: `LocalPodmanExecutor` +
   the realisation `render` drives live in `execution-podman`, not provisioning-podman; the §8
   SUPERSEDE "§7 spawner fold" row destination → `execution-podman`.
4. **`RFC-topology-reconciler` §5** — add the per-brief-`Executor::observe` ↔ fleet-`ActualTopology`
   homonym as a fence (no contract reversal; H3/H4 already correct); confirm the H3 observe
   realisation lands in `execution-podman` (reconciler stays backend-neutral, daemon root injects).
5. **`RFC-provisioning-bounded-context` (OBSOLETE)** — no edit; the corrected RFCs above explicitly
   SUPERSEDE its §7 "option B (partial)" (the F7 origin: daemon-op calls move to `execution-podman`
   behind ports — the deferred "option A", drawn once).

**Fences the cut lands with** (one rule per PR, zero existing violations): collapse the `spawner*`
exemptions to one `execution-podman/src/` regex; add the kernel/engine doc-token fence (Q4); extend
the back-dep fence to `execution-podman`.

**No RFC reversed.** The §17 `WorkloadBackend` retirement already moved the tree past the obsolete
RFC; these edits finish reconciling the RFC layer to the IaC-ideal the code is converging on. The
"cruft destination" (→ provisioning-podman) was the tree's confession + the obsolete RFC's wrong
target — never a live RFC decision.
