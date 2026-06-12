# Captain authored a truncated spec-anchor section — `body_has_heading` is exact-match and the heading carries a parenthetical suffix

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** brf_work_1917_composer_qname_grounding_v1, brf_work_1917_composer_qname_grounding_v3
**Class:** captain-authoring (anchor section truncated)

## Proof

Intake trace: `intake-reject: anchor unresolved — A1=spec file at
.../specs/concepts/mission.md has no heading matching "#### Operational
invariants"`. The real heading on develop @ `01e38ef8` is
`specs/concepts/mission.md:57` → `#### Operational invariants (not enforced
by graph-specs)`. `anchor_resolver.rs::body_has_heading` compares the full
heading text case-insensitively after stripping `#`s — a prefix is not a
match, by design.

## Structural truth

A spec_concept anchor's `section` must carry the heading **verbatim,
including suffixes**. Nothing pre-submit resolves spec anchors: `captain
dispatch --dry-run` validates schema only, so the mismatch surfaces only at
intake. v3 (sibling session) was a blind re-stamp of the same anchor —
second strike on an undiagnosed blocker.

## Fix

v2 dispatched with the verbatim section; passed intake 2026-06-12 17:34.

## Prevention

Pre-submit anchor resolution in `captain dispatch` — run the same
`resolve_spec_concept_anchor` path against the local tree and fail the
dry-run on unresolved anchors (#1966).

---

# v5: pin/binary split-brain + footprint classifier terminates on a SUBSTRATE blocker

## Proof

v5's only review blocker (trace 1781296798037-0): the callers fence's
fail-closed `ra_query_unavailable` finding — `ra-query exit: error:
unexpected argument '<second position>'` — while `claude_blockers: 0`.
Host repro: `ra-query callers <p1> <p2> -p . -f json` → same usage
error. `.cfdb/ra-query.rev` = 030dcbe6 (batch contract); installed
binary = pre-batch 0.3.3. Terminal verdict: `acceptance_failed /
compile_oracle_footprint` (zero `mcp__ra-query__` coder calls).

## Structural truth

Two independent invariants broken. (1) The rev pin is not an
installer: PR #1960 shipped the batched consumer; `just
ra-query-binary` (the #1943-documented post-merge step) never ran, so
every ≥2-new-pub-item diff fails the fence. (2) `classify_compile_round`
(#1978) classifies a Mechanical substrate blocker as compile-class and
engagement-gates it — a substrate failure terminated a healthy brief
as gamed, the third footprint-family false terminal in 24h.

## Fix

`just ra-query-binary` at the pin (run 2026-06-12 ~20:50Z); coder work
preserved (`backup/1917v5-coder-work`, remote `auto/...v5` @ 0591d19f).

## Prevention

#1985 — substrate-class blockers are never compile-class, never
engagement-gated; route to the infra-shaped path
(INV-InfraBlockerNoBump), with a regression pin.

---

# v6: engagement predicate blind to Bash/cfdb discovery — an honest first-round clippy slip verdicts terminal gamer

## Proof

v6's only blocker (trace 21:30Z): genuine clippy `too_many_arguments
(8/7)` in the coder's new fn — `origin: Mechanical { tool: "cargo" }`,
correctly compile-class. The coder ran a ~20-min verified recon and
discovered via Bash + cfdb (provisioned in its own container). Terminal:
`compile_oracle_footprint ... zero query-surface invocations (absent:
mcp__ra-query__ MCP tools)` — identical reason string to v5, different
underlying blocker. Substrate was healthy (post-rebuild).

## Structural truth

The deployed classifier equates engagement with `mcp__ra-query__` MCP
calls. Sanctioned discovery surfaces (Bash file reads, cfdb CLI) and
the recon pass itself are invisible to it, so any coder that picks
cfdb-over-MCP is terminal'd on its first honest compile slip — rework
never happens. Second consecutive identical terminal on #1917; fourth
footprint-family false terminal in 24h.

## Fix

No v7 (crisis mode, fleet halted). #1917 lands Captain-direct; v6's
near-green implementation preserved at `backup/1917v6-coder-work`
(one clippy fix from green).

## Prevention

The unmerged classifier iteration (spawnless-agent ToolCalls = recon
engagement; substrate-class exclusion) covers both the v5 and v6 kill
legs — #1985 tracks it with both live cases as regression pins.
