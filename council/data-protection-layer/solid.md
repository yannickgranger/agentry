# SOLID / component-principles lens — RFC-data-protection-layer

**Verdict: RATIFY-WITH-REVISIONS** (one blocking framing revision)

## SRP across L1/L2/L3
Each has a single reason to change (L1: derived-keyspace set / cadence; L2: trust boundaries; L3: durability SLO). Genuinely separable. Reconciler internals (detect / re-register / alert) share one signature + change together → correctly ONE unit per CCP; do not split.

## BLOCKING — classification-axis misattribution
Draft framing "classify, then protect per class" makes L2 look like an application of the DERIVED/AUTHORITATIVE classification. It is **not**. L2 is keyed on **process identity (trust axis)**, orthogonal to classification. L2's own grant conditions ("daemon=full, agents=write-own-trace…") key on caller, not on key class — it protects BOTH classes. Conflation risks the wrong lesson: that L2 is deferrable "when only derived keys are at risk." The shared credential is dangerous against every class. **Fix:** state explicitly — classification axis → recovery strategy (L1/L3); trust axis → access rights (L2); both load-bearing, orthogonal.

## CREATE / speculative generality
EXTEND is correct per CRP: L1 and L3 consumers of any hypothetical persistence concept are non-overlapping (L1 = derived regeneration; L3 = authoritative durability) — forcing one doc would make each depend on sections it doesn't use. No new concept doc. EXTEND-first respects OCP/CRP. No speculative generality.

## SDP/ADP
L1/L2/L3 depend only on stable things (`seed/`, ACL config, ratified `brief_state_stream.md`); no inter-layer deps; no cycle.

## OQ#4 — L1 alone sufficient near-term: **Yes**, with a condition — the RFC must explicitly record that deferring L2 leaves the shared credential as an **unmitigated write/delete vector against all AUTHORITATIVE keyspaces** (residual risk acceptance, not "L1 makes L2 unnecessary").

## Revisions
- §1/§2 (blocking): add the two-axis distinction; reframe L2 as trust-axis, not per-class.
- §5 (non-blocking): name the L2-deferral residual risk explicitly.

## Round 2 (2026-06-03) — corrected RFC re-validation

**Verdict: RATIFY. OQ-R2: (a) DEFER. New revisions: none.**

Two-axis framing (§1/§2/§5) survives intact — the round-1 "protect per class" confusion does
not reappear. Scoping L1 to team-only does not reintroduce the conflation, because the RFC
distinguishes *why L1 is team-only* (no NX primitive for roles) from *why L2 is needed* (shared
credential dangerous against every class). §5 residual-risk note present verbatim.

Anchors re-verified against develop TIP: `apply_passthrough_env` `spawner.rs:1118` (rewrite at
:1122); `container_redis_endpoint` `spawner.rs:1691` returns the sccache endpoint;
`spawn_routine_tick_scheduler` `orchestratord.rs:196` (log at :195); `RedisConfig` `config.rs:62`
(`url` + two timeouts); `register_team_strict` `redis_io.rs:450` / `save_role` `redis_io.rs:418`;
no `register_role_strict` anywhere. §1 delivery/SQLite/`:state` → trace-replay preserves SRP for
L1 (derived registry only) and L3 (authoritative only); no recovery mechanism spans a single
layer.

**OQ-R2 (a):** team-reconcile and role-reconcile are separable units under CCP — same domain
(derived registry) but they change for different implementation reasons (team has an additive
NX write path; role does not). (b)'s CREATE is not architecturally wrong but is premature:
shipping a 10-line NX-mirror inside an RFC whose §3 claims "CREATE: none", for an incident that
was a team key, expands scope beyond the motivating event. Fold (b) into a subsequent slice once
a real need (a missing-role-key incident, or a symmetric-registry spec change) materialises. The
residual risk is bounded and detected by the `fetch_*` dispatch fence.
