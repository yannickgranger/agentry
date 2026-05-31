# Reconciler re-council — synthesis (amended draft)

Re-ratification of `specs/concepts/reconciler.md` after the 7
surface-archaeology amendments (the original 5-lens pre-council ratified
the *pre*-amendment draft). Mechanism: `TeamCreate` agent team
`reconciler-recouncil` (per CLAUDE.md §2b), 5 lenses.

## Verdict

**RATIFIED (draft) — SHIP-AS-DRAFT-READY** after a bounded edit set.

- lens-ddd — SHIP-AS-DRAFT-READY (1 blocking: asymmetric-error invariant)
- lens-cleanarch — SHIP-AS-DRAFT-READY (1 gap: `kill_containers` inheritance)
- lens-rust — SHIP-AS-DRAFT-READY (1 required: `AdvancementView` transient)
- lens-solid — SHIP-AS-DRAFT-READY (2 items: match-site audit; `advance_state` cursor param)
- lens-safety — NEEDS-REVISION (1 blocking: `742d1bf` mischaracterised)

4/5 ship-ready; the one NEEDS-REVISION resolved by a prose fix. No real
split (the safety blocker was a factual correction, not a design
dispute).

## Contested point — resolved against the code

lens-safety contradicted the archaeology dossier (and my amendment 4) on
what `742d1bf` does. Tiebreaker = reading the actual commit:

`lifecycle_driver.rs` `742d1bf` gates its orphan-guard terminal write on
`matches!(state, Submitted | Walking)` — the **dying `projector_task`'s
own in-memory `state`**, never the persisted `:state`. It is a
single-task orphan-exit *liveness* guard, NOT cross-writer
Shipped-downgrade protection. The dossier (and my amendment) overread
the commit comment's intent. lens-safety was correct.

**Consequence:** cross-writer terminal→terminal (Shipped-downgrade) is
closed by the **Lua CAS `StateVersionGuard`** (once `expected_version
!= 0`), not by the Rust gate. `INV-reconciler-idempotent-republish`
already named only CAS + `TERMINAL_GUARD` + SETNX (correct) — only the
`StateVersionGuard` WHY-prose needed correcting.

## Applied to the draft (commit on `work/reconciler-precouncil-framing`)

1. `## StateVersionGuard` WHY-prose — corrected three-fence topology
   (Lua TERMINAL_GUARD = non-terminal-over-terminal; Lua CAS = sole
   cross-writer + Shipped-downgrade once `expected_version != 0`; Rust
   `742d1bf` = single-task liveness, not relied on by idempotency).
   [lens-safety blocking]
2. `## ReconcilerSink` — `INV-reconciler-sink-asymmetric-error-discipline`
   (terminate best-effort `()` vs advance CAS-strict `Result`;
   `VersionGuardRejected` → abandon-and-re-derive, never stale retry).
   [lens-ddd blocking]
3. `## ReconcilerSink` trait — added inherited `kill_containers` (kill
   effect stays; alive-check moves to `SubstrateProbe`). [lens-cleanarch]
4. `## ReconcilerSink` — cursor-param note: `advance_state` re-reads the
   brief's existing `last_trace_id` for `StateProjector::write`; the
   poll-driven reconciler never fabricates a trace id. [lens-solid B]
5. `## ReconcileAxis` FsmAdvancement dep — `AdvancementView` declared
   **transient, not `Serialize`** (parallel to `Decide`). [lens-rust]
6. `INV-reconciler-cas-migration-window` — abandoned-`version`-0 caveat
   (pair the sweep with terminal-cleanup TTL/DEL; detection-latency, not
   loss). [lens-safety new issue]
7. `#### Build obligations` block — match-site audit + no
   `#[non_exhaustive]`; `version` `#[serde(default)]`; `walk_topology`
   `Box` forwarding impl; `desired_next` before any caller. [lens-rust,
   lens-solid A]

## Already resolved (out of this draft)

- `registry.md` stale `#495` forward-ref + `operator_gated` invariant:
  fixed in PR #1355 (merged to develop). The lenses reviewed the
  pre-#1355 worktree.

## Follow-ons

- #1354 (open) — owns the NodeClassPredicate multi-Captain partition seam.
- Build-time EXTENDs (land with the reconciler code, cannot precede it in
  live specs): `brief_lifecycle.md ## DesiredAdvancement`,
  `brief_state_stream.md BriefInventory::walk_topology`.
