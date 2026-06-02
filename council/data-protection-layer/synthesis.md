# Synthesis — RFC-data-protection-layer council

4-lens council (ddd, clean-arch, solid, rust-systems), 2026-06-02, single-round validation
(minimalist RFC; no contested point arose → no adversarial second round).

## Verdict: 4× RATIFY-WITH-REVISIONS, zero REJECT.

The layering (L1 reconcile-derived / L2 least-privilege / L3 backup-authoritative) is sound;
EXTEND-not-CREATE is unanimous; no dependency-rule, port-purity, SRP, or cycle violations.
The findings are **complementary, not contradictory** — each lens corrected a different facet.

## Applied revisions (all folded into the RFC)

| # | Source | Revision |
|---|---|---|
| R1 | ddd (blocking) | Re-classify: `:state`/`:state_log`/`:cursor` are **DERIVED** (trace+cursor rebuilds them); only `:trace` AUTHORITATIVE. Add `agentry:verdicts` → AUTHORITATIVE. |
| R2 | ddd (blocking) | Add `agentry:lessons:*` → AUTHORITATIVE (no regeneration path); L3 must cover it. |
| R3 | solid (blocking) | **Two-axis framing:** classification (DERIVED/AUTHORITATIVE → recovery: L1/L3) vs trust (process identity → access: L2). L2 is cross-class, NOT per-class; not deferrable "when only derived at risk." |
| R4 | rust-systems (blocking-for-dispatch) | L2 injection point = `apply_passthrough_env` (spawner.rs:1118, `AGENTRY_REDIS__URL`, 2 roles), **not** `container_redis_endpoint()` (sccache-only). Cost: config → medium plumbing (~6–10 files / 150–250 LOC). |
| R5 | rust-systems | L1 semantics declared: **heal-missing only** (reuse `register_team_strict` SET-NX); mutated-key enforcement out of scope. |
| R6 | clean-arch + rust-systems | L1 placement: `routine_tick_scheduler` (orchestratord.rs:195) composition root, NOT shared `seed.rs`. |
| R7 | ddd + solid + clean-arch | §3 resolved: **EXTEND**, no `persistence.md` (CRP violation + split-brain). Map invariants: registry.md (reconcile) / brief_state_stream.md (durability on `:trace`) / lessons.md (lessons authoritative). clean-arch: optionally formalize a `## RegistryStore` port. |
| R8 | rust-systems | L3 BGSAVE/fork footgun (noeviction, 4gb) → idle-window scheduling + failure monitoring; scope to authoritative keys only. |
| R9 | rust-systems | Test isolation: name the enforcement location (`redis_io::connect` / test helper), not just the env var. |
| R10 | solid | Document the L2-deferral residual risk explicitly (shared credential = unmitigated vector vs all authoritative keys while deferred). |

## Open-question dispositions
1. EXTEND vs CREATE → **EXTEND** (unanimous).
2. L2 ACL feasibility → feasible (Redis 7) but **medium plumbing**, not config; injection at `apply_passthrough_env`.
3. Reconcile authority → **daemon-side timer** (`routine_tick_scheduler`), not a captain audit-pass.
4. Sequencing → **L1 first** (independent, low-risk); L2 multi-slice; L3 independent; L2-deferral residual risk recorded.

## Contested points
None. Single-round validation complete.

## Status
RFC set to COUNCIL-REVIEWED — **pending operator ratification** (captain does not self-ratify).
