# Council synthesis — the reconciler concept

**Author:** Council lead (Captain), session 2026-05-28
**Inputs:** `council/reconciler/target.md` (framing) + the five lens
verdicts (`ddd.md`, `clean-arch.md`, `rust-systems.md`, `solid.md`,
`business-domain.md`).
**Output:** `specs/concepts/reconciler.md` (`status: draft`).
**Loop step:** Step 3 (synthesis) of
`docs/architectural-control-loop.md`.

---

## (a) Escalation decision — NO round-2

The framing (`target.md` §8) set the escalation rule: **≥3 contested
Non-negotiables across lenses auto-escalates to a second round.** The
five lens verdicts collectively raised **~9 flags marked CONTESTED**,
which on a literal count would trip the gate.

They do NOT. **Zero of the ~9 are real inter-lens splits.** Each is a
single lens hedging its own Non-negotiable with "CONTESTED — another
lens may disagree," authored under the parallel-isolation rule (a lens
cannot see the others' verdicts during round 1, so it pre-flags
anything it *suspects* might collide). When read together, every flagged
item **resolved convergent** — no two lenses proposed contradictory
shapes for the same surface. The escalation gate counts *genuine
contested splits*, not *defensive self-flags*; the convergent reading
is the correct one and round-2 is not convened.

The flagged-but-convergent items, and where they landed:

| Flag (lens that raised it) | Resolution |
|---|---|
| reaper vs reconciler — rename or keep both? (ddd, solid, rust-systems) | **Unify** — one task, reaper retired as a separate poll loop. 4/4 architecture lenses converged. |
| CAS vs single-writer claim (rust-systems, solid) | **Reconcile** — CAS lands now; claim deferred to #495-beta. Both compose; not exclusive. |
| substrate probe — own port or fold into executor? (clean-arch, solid) | **Separate read-port** `SubstrateProbe`. clean-arch + solid agree. |
| expectation model — first-class struct or implicit detectors? (rust-systems, solid) | **Closed `ReconcileAxis` enum** over open strategy. Convergent on closed-match doctrine. |
| context placement — extend `brief_state_stream` or `monitoring` or new? (ddd) | **Extend `brief_state_stream`** as a sibling doc. ddd-owned, uncontested by others. |
| `version` — local field or ledger sequence? (rust-systems, business-domain) | **Brief-local `u64`**, no B8 ledger coupling. Convergent. |
| Permit as a spec type? (business-domain) | **No** — phantom type; impl detail. business-domain-owned, uncontested. |
| `expected_version` Optional or required? (solid) | **Non-optional** on the new sink method so CAS is visible at the type level. solid-owned, convergent with rust-systems. |
| writers 5 & 6 migration risk (clean-arch) | **Version-0 bootstrap bypass** until they migrate; then drop the bypass. clean-arch + rust-systems converged. |

---

## (b) Per-theme resolution

**Unify the reaper (4/4 lenses agree).** ddd, clean-arch, rust-systems,
and solid all read the live `reaper_ports.rs` archaeology and concluded
the reaper is *already* a multi-axis, port-based, poll-loop absence
engine — not the single-axis wall-clock reaper the converged-shape
session save assumed (`target.md` §6.1). The reconciler is therefore
the **widening of the reaper's outcomes** (terminal-only →
FSM-advancing), not a second task alongside it. A second poll loop on
the same keyspace would also trip the connection-serialization hazard
(`monitoring.md:135`). The reconciler **subsumes** the reaper: the
reaper's three pure detectors (`is_orphan`, `is_trace_orphan`,
`is_no_state_orphan`) become the first three axes of `ReconcileAxis`
(`WallClock`, `StaleTrace`, `NoState`); `FsmAdvancement` is the net-new
fourth.

**CAS now + claim deferred to #495-beta (reconcile, both compose).**
rust-systems and solid each flagged the CAS-vs-claim fork (`target.md`
Q4) as contested. The resolution is that they are **not mutually
exclusive primitives**: CAS (`StateVersionGuard`, per-version optimistic
concurrency) is the load-bearing fence for the *single-daemon* world and
lands now; the single-writer `SET NX EX` claim
(`fleet_idle_tracker::claim_emission_window` seed) is a
*multi-Captain-partition* belt-and-suspenders that only earns its keep
once node-partitioned reconciliation exists (#495-beta). CAS composes
*inside* `LUA_PROJECTOR_WRITE` alongside the existing `TERMINAL_GUARD`
in one EVALSHA; the claim, if added later, wraps the whole
read-then-write at the task level. Deferring the claim costs nothing the
CAS guard does not already cover for one daemon.

**SubstrateProbe — separate read-port (solid + clean-arch agree).** The
`podman ps` liveness check open-coded in
`reaper_redis.rs::kill_containers:360` is an infra leak (raw
`tokio::process::Command`). clean-arch (dependency-rule) and solid (ISP)
converged on a dedicated `SubstrateProbe` read-port — the
read/detection complement to the kill *effect* — with zero infra types
in its signature, aligned with the #722 executor-port boundary. It is a
*read* port, distinct from the executor's *kill/spawn effect* surface;
they share a backend (podman) but not a contract.

**Closed `ReconcileAxis` enum over open `Box<dyn>` strategy.** The
"expectation model as a type" (`target.md` Q3 — the spec's most novel
surface) resolved to a **closed enum**, not an open strategy registry
(`Box<dyn ReconcileStrategy>`). agentry's closed-match doctrine
(`dreaming.md` closed-`Trigger`-set / no-skipped-arm rule) governs:
a closed enum is compiler-exhaustive and cfdb-fenceable; an open runtime
registry hides which axes exist behind a dyn-dispatch boundary that no
static check can enumerate. The axis set is small and known; closed wins.

**EXTEND `brief_state_stream` context (ddd).** ddd adjudicated the
homonym (`target.md` Q1): reaper / reconciler / projector are **not
three contexts**. The reconciler is a sibling concept *within* the
`brief_state_stream` bounded context — that context already owns the
durable state substrate, `INV-derived-projection`, and
`INV-reaper-direct-terminal-write`. The reconciler EXTENDS those two
invariants rather than founding a new context. It is authored as a
*separate file* (`reconciler.md`) only because `/pre-council` does not
overwrite the existing `brief_state_stream.md`; the H1 prose declares
the context membership explicitly so the file boundary is not read as a
context boundary.

**No phantom Permit type.** business-domain confirmed the
per-project semaphore permit (whose non-release is the scar's
intake-stall cascade, `target.md` §1) is an **implementation detail of
brief admission, not a reconciler spec concept**. The reconciler's job
is to drive the stalled brief terminal so the permit *releases* through
the existing gate — it does not own, model, or mint the permit. No
`## Permit*` heading.

**No B8 coupling.** rust-systems and business-domain converged
(`target.md` Q7) that the `version` field is **brief-local optimistic
concurrency**, NOT a global ledger sequence. The B8 amendment ledger
(preview-v3) is a forward concern; sourcing `version` from a ledger
sequence would couple every `:state` write to a not-yet-built ledger and
invert the dependency. Local `u64` on `BriefStateRecord`, incremented
per projector write, is sufficient and decoupled.

**Writers 5 & 6 migrate with version-0 bootstrap bypass.** clean-arch
(dependency-rule) and rust-systems converged on the migration shape for
the two raw-`SET` bypassers (`daemon_resume::mark_failed:361`,
`intake_validation::emit_intake_reject:732`). They must route through
`StateProjector` for CAS to cover all `:state` writers, but a hard
cutover risks rejecting legitimate writes against records written before
the `version` field existed. Resolution: **version 0 = unversioned
bootstrap = CAS bypass** (`#[serde(default)]` makes pre-existing records
deserialize to `version: 0`); the guard only enforces when
`expected_version != 0`. Once writers 5 & 6 migrate and all live records
carry a non-zero version, the bypass is dropped
(`INV-reconciler-cas-migration-window`).

---

## (c) Per-lens unique contribution

- **ddd-specialist** — **context placement + homonym.** Adjudicated
  that reaper/reconciler/projector are one bounded context
  (`brief_state_stream`), not three; established the reconciler as a
  sibling concept doc extending `INV-derived-projection` +
  `INV-reaper-direct-terminal-write`; narrowed the `reaper` alias to
  "terminal-axis of the reconciler" rather than a retired-or-kept
  ambiguity.

- **clean-arch** — **SubstrateProbe + writer-migration dependency-rule.**
  Named the `podman ps` infra leak and prescribed the `SubstrateProbe`
  read-port (zero infra types, #722-aligned); applied the dependency
  rule to force writers 5 & 6 through the `StateProjector` port so the
  domain never depends on a raw Redis `SET`.

- **rust-systems** — **serde-default + version-0-bypass + CAS reasoning.**
  Specified `#[serde(default)]` on the `version` field so pre-existing
  records bootstrap to 0; designed the version-0 CAS-bypass migration
  window; established that CAS (`StateVersionGuard`) is a *distinct*
  fence from `TERMINAL_GUARD` (monotonicity-only) that *composes* with
  it in one EVALSHA rather than replacing it.

- **solid** — **axis-strategy/OCP + expected_version-in-signature.**
  Argued the closed `ReconcileAxis` enum is OCP-clean (new axes are
  added as variants behind an exhaustive match, not a god-object of
  `if`-cascades) and ISP-clean (read/write/probe ports stay separate);
  insisted `expected_version` be **non-optional** on
  `advance_state` so CAS is visible at the type level, not an
  easily-forgotten `Option`.

- **business-domain** — **idempotency-make-or-break +
  no-escape-from-terminal-accounting + permit-is-phantom.** Identified
  idempotent republish as the make-or-break fleet-safety property (the
  reconciler writes to *live* briefs; a non-idempotent re-run corrupts
  state); established that an `Advanced` non-terminal write must not let
  a brief escape the terminal-accounting contract that intake-reject
  #625 relies on; confirmed the permit is a phantom (impl detail, not a
  spec concept).
