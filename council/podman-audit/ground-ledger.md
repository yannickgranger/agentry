# Podman insulation — GROUND LEDGER (Phase 1 converged diagnosis)

Diagnostic only — what the code IS and what is architecturally wrong with it. **No
cure.** The fixes belong to Phase 2 (correct the RFC toward the IaC-ideal) and Phase 3
(cascade RFC → specs → code). This ledger is the territory the map must answer to.

## Method
Four-lens agent-team council (DDD, Clean-Arch, SOLID, rust-systems), shared task list +
mailbox, cross-challenged and revised. **DDD / Clean-Arch / SOLID converged with zero
open conflicts** (files: `ddd.md`, `clean-arch.md`, `solid.md`). The **rust-systems**
teammate marked its task done but never persisted its file and went unresponsive; it had
also asserted a factual error (claimed no daemon→adapter Cargo edge). The lead verified
the crate facts directly and authored the crate axis below from ground truth + the
teammate's valid in-message structural points. Every one of the 32 prod `"podman"`
literals + 6 `Podman*` identifiers + 11 `provisioning_podman::` consumer edges is
accounted for in the per-lens COVERAGE sections and below.

---

## The clean seam (what is RIGHT — the contrast everything else fails against)
All four lenses independently affirm one part is doctrine-correct, and it is the proof the
rest *could* be:
- **The dependency rule holds at the rings.** Kernel (`orchestrator-types`) → only
  `provisioning-model`; engine (`provisioning`) → types + model, **no** `provisioning-podman`
  edge; adapter points inward; the back-dep fence (`scripts/arch-check.sh`) holds. No
  `Command::new("podman")` and no `Podman*` type in kernel or engine.
- **The `Executor` port is pure** (`orchestrator-types/src/executor.rs`): backend-neutral
  signatures, `ExecutorError` carries `String`, a `NomadExecutor` satisfies it with zero
  kernel edits.
- **The backend is chosen as DATA at one composition root.** `build_executor`
  (`orchestratord.rs:165-193`) matches `cfg.substrate_class` (a `provisioning-model` enum),
  **errors loud, never defaults to podman** (`feedback_no_hardcoded_podman_default`).

That seam is the standard the rest of the podman surface should look like and does not.

---

## The central defect (one sentence)
There are **two bounded contexts** — *Provisioning* (assemble + verify the durable
substrate **before** work: redis/meili/net/images/bake; "owns no running-state repair")
and *Execution/Spawner* (run + reap an in-flight brief's agent container) — but **only one
is named on a crate**; the Execution context's podman realisation is **smushed *into*
`provisioning-podman`** (`agent_lifecycle.rs`, `workload.rs` — zero Provisioning callers)
**and simultaneously forked back *out*** into `orchestrator-runtime/src/spawner/*` (the
literal-bearing `podman run`/`stop`/`kill`/`rm`/`port`/`inspect` + teardown). The Execution
context owns **no single coherent podman adapter**, and the Provisioning crate owns code
**no Provisioning caller uses**. The keystone that would draw the line (§722 S3) is
described by the code three times and executed zero times.

---

## Converged findings (each defect once; cross-lens framing)

**F1 — `provisioning-podman` houses TWO contexts' adapters.** `{provisioner, container,
network_probe, image_probe, baker, battery, converge, redis_*, lock_probe, runner}.rs` =
Provisioning substrate (correct). `{agent_lifecycle, workload}.rs` = per-brief Execution
realisation, whose own docstrings say they ride "the **reaper + executor ports**." DDD:
context-blur. SOLID: SRP — two reasons to change grouped by *implementation mechanism*
(both shell `podman`), not by reason. Clean-arch: screaming-architecture — the name
advertises one concern, the contents hold two. The modules *narrate* the boundary they
violate (`//! Distinct from container.rs`).

**F2 — The spawner is a SECOND podman-literal home, inside the high-level daemon crate.**
12 of the 32 prod literals live in `orchestrator-runtime/src/spawner/*` (`spawner.rs:224/244/271`
kill/stop; `command.rs:86` primary `podman run`; `member.rs:107/148/172/193/326/347`
run/rm/kill/port/inspect/logs; `event_loop.rs:174/303` permit-violation stop). The
`Spawner` trait is `orchestrator-runtime`-internal (not a kernel port); `PodmanSpawner` is
brand-named inside the orchestration crate. Clean-arch/SOLID: layer-leak — the detail
compiles into the high-level crate; `LocalPodmanExecutor` delegates to `Arc<dyn Spawner>`
whose impl carries the literals one module over.

**F3 — `agent_lifecycle.rs` + `workload.rs` are mis-homed.** Consumed *exclusively* by
Execution sites (`reaper_redis`, `daemon_resume`, dashboard `briefs`, `executor::localpodman`,
`bin/orchestrator`) — **zero** Provisioning callers. Context membership follows the
consumer; these live one context away from theirs.

**F4 — The "realisation is uniform" doctrine is CONTRADICTED by the code shape.** One
concept (declared `ContainerSpec` → `podman run` argv) has two physical homes split by
member: primary in `command.rs` (`orchestrator-runtime`), members in `workload.rs`
(`provisioning-podman`). The docstrings assert uniformity; the base argv **diverges** —
`command.rs::apply_base_args` → `run --rm -i --pull=missing --network … --name --label`;
`workload.rs::container_base_args` → `run --network … --security-opt label=disable --name
--label`. No shared base fn; a "every member's `podman run`" change has two unsynchronised
edit sites. SOLID/clean-arch: duplication.

**F5 — Consumers reach the adapter by CRATE NAME, not through a port (DIP defect — the
unifying root).** Six+ sites (`dashboard/briefs.rs:264`, `reaper_redis.rs:299/634`,
`daemon_resume.rs:547`, `bin/orchestrator.rs:315`, `executor/localpodman.rs:187/866`,
`spawner/member.rs`) call **crate-level free functions** (`terminate_container`,
`check_container_running`, `reap_brief_containers`, `stop_all_brief_containers`,
`container_run_args`) — no `dyn` boundary, no injection, no substitutability. The dashboard
carries a **direct `provisioning-podman` path dep**. A `NomadExecutor` cannot satisfy
`provisioning_podman::terminate_container`. **Literal-containment was achieved (the #2187
work); dependency-inversion was NOT** — the callers still name the concrete crate. The
abort effect has two homes: `Executor::signal(Abort)` (the clean port) AND the bare free
fn the dashboard calls. SOLID names this the root the OCP-realization-locality and
Zone-of-Pain findings are faces of.

**F6 — Doc/contract-level leaks above the adapter (the literal fence is blind to these).**
Code-clean, narrative-impure: the kernel `executor.rs:8-9` hard-codes the migration plan;
`workspace.rs`/`role.rs`/`role_precondition.rs` reason about "the podman backend"; the
engine's own ports speak podman dialect — `DnsResolution::NetworkMissing` documented as
"the **podman** network does not exist", `NetworkProbe` as "the podman-network boundary";
and a *runtime port one ring below the kernel*, `ReaperSink` (`reaper_ports.rs:451-468`),
pins its contract to "kill any running **podman** containers." DDD: ubiquitous-language
contamination — the abstraction absorbed its first implementor's mental model. The
`arch-ban-podman-outside-spawner` fence matches only `'podman'` string-literals, so none of
this is caught.

**F7 — THREE code-confessed unfinished relocations; the keystone never landed.** (a) the
fence self-declares the spawner exemption "TRANSITIONAL … relocates into `provisioning-podman`
at the §722 S3 keystone"; (b) `orchestrator-runtime/src/executor.rs:5-6` "the podman adapter
`LocalPodmanExecutor` … moves to provisioning-podman in Phase 2"; (c) kernel
`orchestrator-types/src/executor.rs:8-9` repeats the Phase-2 plan. The intended boundary
(one adapter owning all per-brief Execution realisation, below the Executor port) is
described three times and drawn zero times. The smush is a known, multiply-documented,
in-flight state — not an oversight.

---

## Crate axis (lead-authored from verified ground truth + rust-systems' in-message points)
- **Cargo edges (verified):** `orchestrator-types → provisioning-model` only;
  `provisioning → types + model` (no `-podman`); `provisioning-podman → types + provisioning
  + model + redis + reqwest` (all inward, no daemon back-dep); `orchestrator-runtime →
  provisioning + model + provisioning-podman` (the edge EXISTS — `Cargo.toml:34`);
  `orchestrator-dashboard → provisioning-podman` (direct); `orchestrator-infra → nothing
  podman`. **Correction of record:** rust-systems' "no daemon→adapter edge / executor::localpodman
  does not call provisioning-podman" was FALSE — `executor/localpodman.rs:187` (`container_run_args`)
  and `:866` (`terminate_container`) call it; the daemon links and calls the adapter.
- **Two podman SURFACES, connected — not disjoint:** the literal-bearing spawner tree
  INSIDE `orchestrator-runtime`, and the `provisioning-podman` crate; bridged by the
  daemon→adapter dep edge. (rust-systems' valid structural point, re-grounded.)
- **`executor::localpodman` is a MODULE in `orchestrator-runtime`, not its own crate** — so
  "the Executor adapter" has no crate identity; the Executor-port realisation is interleaved
  with the daemon monolith.
- **Two composition roots:** `orchestratord` (agent-containers, `build_executor`) and
  `provisioning-cli` (substrate-containers, the battery/converge). Two podman entry points.
- **Zone of Pain (SOLID):** `provisioning-podman` is maximally concrete (A≈0) yet
  depended-upon by 3 crates via **concrete free fns** that bypass the ports — stable +
  concrete + port-bypassing edges = rigid, the worst quadrant.

---

## Coverage
Every podman site is enumerated with a verdict in the per-lens COVERAGE sections
(`ddd.md`, `clean-arch.md`, `solid.md`) — 32 prod literals (12 in `orchestrator-runtime/spawner/*`,
20 in `provisioning-podman/src/*`), 6 `Podman*` identifiers, 11 `provisioning_podman::`
consumer edges, the kernel/engine/`ReaperSink` doc tokens, `provisioning-model::SubstrateClass::Podman`,
the `views.rs` UX-label false-positive, and the two fences. No occurrence is unaccounted for.

---

## The questions Phase 2 inherits (framing only — NOT answered here)
The diagnosis poses, but does not resolve, the questions the RFC correction must settle:
1. **Where does the per-brief Execution podman adapter live** — given it is currently
   forked across `provisioning-podman` (`agent_lifecycle`/`workload`) and
   `orchestrator-runtime/spawner/*`, and `executor::localpodman` has no crate of its own?
2. **Is `provisioning-podman` one adapter or two** (substrate vs per-brief Execution), and
   does its name match its scope?
3. **What is the per-brief operational seam** — given F5 shows the daemon names the concrete
   crate, not a port (so even #2187's literal-containment is not dependency-inversion)?
4. **How does the abstraction stop speaking podman** (F6) — the kernel/engine/`ReaperSink`
   contracts that presume the runtime?
5. **What retires the §722 S3 transitional state** (F7) so the boundary is drawn once, not
   confessed thrice?

These are for the RFC to answer toward the IaC-ideal, NOT to ratify the cruft.
