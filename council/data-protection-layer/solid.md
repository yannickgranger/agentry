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
