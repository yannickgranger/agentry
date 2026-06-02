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

## Status (round 1)
RFC set to COUNCIL-REVIEWED — pending operator ratification.

---

# Round 2 — corrected-RFC re-validation (2026-06-03)

Re-submitted after the captain re-verified every code anchor in the round-1 RFC against
develop TIP and found **three citation errors + one scope contradiction** the round-1 council
had not caught (because round-1 validated the *framing*, not the *anchors*):

1. `register_team_strict` was attributed to `seed.rs`; it lives in `orchestrator-infra::redis_io:450`
   (`seed.rs:423` is the caller). Fixed.
2. L1 placement cited `orchestratord.rs:195` (the spawn-log); the reconcile loop belongs in the
   `routine_tick_scheduler` module, spawned from `:196`. Fixed.
3. L2 `RedisConfig` split target cited `config.rs:355` (inside `load()`); the struct is at
   `config.rs:62`. Fixed.
4. **Scope contradiction:** L1 claimed to reconcile both `team:*` and `role:*` by reusing the
   "additive `register_team_strict` (SET NX)" — but roles have only the overwriting `save_role`;
   no `register_role_strict` exists. L1 narrowed to **team-only**; the role gap surfaced as OQ-R2.

## Verdict: 4× RATIFY, zero REJECT, zero new revisions.

| Lens | Verdict | OQ-R2 |
|---|---|---|
| ddd | RATIFY | (a) DEFER |
| clean-arch | RATIFY | (a) DEFER |
| solid | RATIFY | (a) DEFER |
| rust-systems | RATIFY | (b) FOLD-IN (dissent) |

All four independently re-verified the corrected anchors against develop TIP (rust-systems
ran the full anchor sweep — all OK). No lens found a new defect.

## Contested point — OQ-R2 (role-reconcile scope): resolved (a) DEFER, 3–1.

- **(a) DEFER** (ddd, clean-arch, solid): team/role are separable derived sub-contexts; the
  incident was a team key; team-only is an honest incremental slice, not a half-done unit; the
  `fetch_*` dispatch fence detects a missing role key at submit (same mechanism that caught the
  team key). (b) is "not architecturally wrong, but premature / RFC-minimalism."
- **(b) FOLD-IN** (rust-systems, dissent): the NX-mirror is ~8 lines (drop the team-only
  `MAXIMUM_ATTEMPT_CAP` guard); "CREATE: none" governs concept docs, not sibling functions, so
  symmetry is nearly free.

**Resolution:** (a) DEFER. The dissent's framing point is **accepted and folded** — §3/§5b now
state "CREATE: none" governs concept *docs*, so the deferred role-reconcile follow-up may add
`register_role_strict` (a sibling fn) without reopening the EXTEND-not-CREATE decision. DEFER is
chosen on incident-minimalism grounds; the role gap is detected (not silent) and bounded.

## Status (round 2)
RFC COUNCIL-REVIEWED (round 2) — **pending operator ratification** (captain does not self-ratify).
