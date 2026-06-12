# Compile-oracle footprint fence killed a recon-compliant coder: the write-window-only engagement scan is incoherent with mandatory recon

## Proof
Terminal `acceptance_failed: compile_oracle_footprint` at 19:47:13Z on the
FIRST compile-class blocker, zero rework rounds granted. The brief's recon
decision (verified in the trace pre-trim) had analyzed the spawner module
boundary (`pub(super)` set, re-export shims, all four cfdb fences against
the new directory layout) — a fully engaged attempt. v5 is also the FIRST
version of this lineage to fail on pipeline content at all: v1-v4 all died
to infrastructure (redeploy kills, force-redeploy orphaning, the #1965
stranding chain).

## Structural truth
The 1954b detector counts `mcp__ra-query__` ToolCalls only in the
write-pass window (scan stops at the spawn boundary; recon spawns are
FSM-suppressed and excluded). Mandatory recon (#1962, same day) moves
discovery into the recon pass, so a compliant write pass legitimately
holds zero queries — the fence's gaming signature became the compliant
shape. `recon_gate.md` (terminal-on-detection) also diverged from
`brief_retry_budget.md INV-CompileOracleTerminal` (first compile round
consumes budget; second consecutive terminal).

## Fix
`classify_compile_round` (#1977 PR): engagement counted across the full
attempt incl. recon (spawnless-agent ToolCalls ARE the recon marker);
terminal only on second consecutive compile round, or first round with
zero engagement anywhere (the true gamer).

## Prevention
Regression pins in `compile_oracle_footprint.rs` (recon-pass engagement
clears; read-only recon clears; second-consecutive terminal). Spec prose
amended in `recon_gate.md` to the reconciled semantics.
