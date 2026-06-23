# Hermit-Crab Rescue — agentry → agentry-v2

**Ratified direction, 2026-06-22 (operator-directed).** This supersedes the
in-place strangler-fig IaC rebuild. Read this BEFORE any IaC work; it is the
plan the resume protocol now points at.

> **Bootstrapping a clean repo with the fleet?** Read
> `docs/greenfield-bootstrap.md` first — the catalog of greenfield walls (the
> tool/brief assumptions an empty repo trips) + the clean leaf-hexagon brief
> recipe, so they are cleared once, not re-walked per repo.

## Why (the failure this fixes)

The in-place rebuild drifts every session. The clean hexagons live *adjacent* to
the legacy in one tree, so a resuming session reaches for the legacy as a template
and rewires it (two sessions on 2026-06-22 did exactly this — one rewired legacy
concepts, one rebuilt a Secret hexagon the plan already accounts for). The plan
being written down didn't stop it, because adjacency is the cause, not weak
discipline. More fences don't fix adjacency — a clean cut does.

A second symptom: develop is *still* accreting in-place IaC hexagon work
(`#2219`, the Secret-hexagon crate-lift, landed 2026-06-22) — the exact churn this
plan ends.

## The move (a hermit crab changing shells)

The dirty-but-alive agentry builds a new, clean shell; the living body moves in;
the old shell is discarded. Three operations:

1. **Build `agentry-v2` as a NEW repo — a generic IaC engine, built clean "as if
   any IaC project."** No legacy in the tree, so there is nothing to rewire. The
   drift vector is *removed*, not forbidden. graph-specs + cfdb + fences from day
   zero, in the greenfield conditions they were designed for.
2. **Revert the old fleet to its best-shipping commit** — the throwaway
   transitional engine ("the body") whose only job is to ship the briefs that
   build v2. Dirty is fine; it ships.
3. **When v2 bears all identified use-cases against REAL infra, plumb the data and
   boot.** agentry's roles/topology/state become *data* a generic engine consumes
   (`declare-don't-express`, arriving naturally instead of as a retrofit). The body
   moves shells; the old shell becomes an empty husk and is discarded.

**The load-bearing rule:** *"import" = import the DESIGN, rebuild the CODE clean.*
No legacy code crosses the border. If "import" becomes copy-paste, the solder
crosses with it and it is the same swamp with a new git history.

## A — Import manifest (what crosses to agentry-v2)

specs/ are versioned; they are **re-authored clean on v2 from the unifying RFC**,
not copied. The unifying RFC draws the IaC↔control-plane boundary itself, so every
BODY item below is outside IaC by the authority's own ruling.

| Bin | Items | Meaning |
|---|---|---|
| **CROSS (authority)** | `docs/rfc/RFC-unifying-iac.md` + ALL `docs/roadmap/*` | The sole design authority + the use-case set. Nothing else crosses as authority — unifying already absorbed every IaC RFC. |
| **MINE-once (IaC coverage/scar, NOT authority)** | declarative-workloads, provisioning-bounded-context, uniform-workload-members, orchestration-substrate, topology-reconciler, runtime-crate-topology, orchestrator-runtime-cleavage, ra-query-sidecar, daemon-marker-promotion, data-protection-layer | Absorbed/superseded/promoted by unifying. Consulted once to confirm the use-case set is complete + the scars. Richest for the type/field gaps unifying's §19 left open (esp. topology-reconciler). |
| **BODY (rides with the reverted fleet; not shell spec)** | positionless-briefs, frame-confrontation, verb-coverage-harvest, role-classification-inversion, captain-mission, officer-circle, runner-liveness-contract, legacy-salvation, drift-audit-cadence, fleet-profiler, fleet-self-regression | Fleet-operation. Outside the IaC hexagon. |
| **HUSK (does not cross; park)** | engine-isolation-step-recipe-rule, daemon-redis-connection-ownership | engine-isolation: never built AND explicitly rejected by unifying's "no kernel". redis-ownership: a pre-unifying wiring bug-fix the new model transcends. |

Note on `next-next-legacy-rescue-track.md`: it is a *product feature* (agentry
generating rescue topologies for OTHER projects), not this rescue. It crosses with
the roadmaps, but it is not the authority for this plan.

The IaC unification is complete on the shell side: no IaC-domain forward-intent is
stranded outside the unifying RFC.

## B — The revert commit (the body)

Empirical, from the redis shipped-rate gauge (`scripts/shipped_rate.py`). The
gauge's history only covers **2026-05-31 → 06-20** (instance retention).

- **Glorious window: 2026-06-10 → 06-13.** Peak day 06-11 = 74% (41/55); rolling-15
  hit **93%** at 06-10 23:35. Before it (05-31→06-08) was rough (0–38%; 06-06/07
  were 0%). After 06-14 it declines — the IaC rebuild era begins at PR `#2050`
  (06-14 11:42), and shipping falls with it.
- **Candidate SHA: `336d8bc6`** (PR #2047, 2026-06-14 09:23) — the last develop
  commit before the rebuild era; captures the glorious window plus that morning's
  fleet-hardening fixes (cheap-model provider collapse, container-teardown dedup).
- **Conservative alternative: `4132beef`** (end of 06-13, zero 06-14 content).
- **Criterion: ships-reliably, dirty-is-fine. Do not perfect the husk.** The body
  is a throwaway vehicle with a short life (until cutover). Resist cherry-picking
  later improvements back onto it — that is the Frankenstein move that re-introduces
  drift. Brief discipline lives in the captain's CLAUDE.md, not the daemon, so an
  old daemon + current captain doctrine ships fine.
- **Blind spot:** no shipping data before 05-31. A *pre-cleavage* (pre-05-24)
  glorious era cannot be confirmed by the gauge — open if the operator's instinct
  says earlier; resolvable only by git-content archaeology.

## Cutover — the one irreversible step

The body leaves the old shell ONLY when v2 ships the fleet against **real infra**
(not in-memory fakes) and bears all identified use-cases. A hermit crab is exposed
between shells: do not abandon the old shell on a fake-green v2. Until that boot,
the old shell stays live and everything is reversible. The completeness of the
use-case set (mined from the MINE bin + roadmaps) is the gate condition.

## Open execution decisions (not yet made — operator's call)

1. Forge + name for `agentry-v2`.
2. Revert SHA: `336d8bc6` vs `4132beef` vs pre-cleavage git-content archaeology.
3. Park the husk in old-agentry **now** (strip the in-place IaC-rebuild scaffolding
   so no session resumes it) vs at cutover. Develop accreting #2219 today argues for
   "now."
