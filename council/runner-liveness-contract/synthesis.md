# Council synthesis — RFC-runner-liveness-contract

Round: r1 only (r2 not convened; convergence sufficient).
Lenses: ddd, clean-arch, solid, rust-systems.
Date: 2026-05-23.
Records: `ddd-r1.md`, `clean-arch-r1.md`, `solid-r1.md`, `rust-systems-r1.md` (this directory).

## Convergences (4-of-4)

1. **Verdict: ACCEPT WITH AMENDMENTS.** Every lens.
2. **No substantive spec conflicts.** Every lens ran `grep specs/concepts/` for terms relevant to its axis. The only collision surfaced is **lexical**: the word "liveness" appears in `monitoring.md:179` (container alive/terminated) and `spawner.md:128` (network readiness). Clean-arch confirmed the **semantic** distinctness (monitoring's liveness = in-flight stall; the RFC's = post-condition observability). Rename for lexical hygiene; no doctrine retraction needed.
3. **EXTEND `specs/concepts/runner.md` is the correct spec home.** No competing H2 exists.
4. **`ReviewFinding` is the correct finding type and `review.md` the correct owning context.** cfdb confirmed no split-brain (`orchestrator_types::review::ReviewFinding` is the single canonical type).
5. **Tier-2 lands first.** All 4 agree. Rust-systems verified the load-bearing claim — `DoneGuard::drop` at `agentry-role-runtime/src/lib.rs:182-195` calls `emit_done` directly with no prior `emit_event`. Tier-0a does not catch this path. Tier-2 does.
6. **Tier-2 is hexagonally clean.** Trace stream is a shared boundary contract both sides own; XLEN is the daemon reading its own input surface. No daemon→runner-internal dependency introduced. (Clean-arch.)
7. **Tier-0a follow-up is sound when sequenced after Tier-2.** Blast radius is 1 crate — all 15 runners are `[[bin]]` targets in `agentry-role-runtime`, zero external dependents. (Rust-systems.) ISP is not violated by threading `DoneToken`; it's the invariant made concrete. (SOLID.)
8. **`agentry-role-runtime` sits at I=1.0 / A=0.0 / D=0.0 (Zone of Pain boundary).** Architecturally expected for a leaf-node binary crate; RFC does not move it on the main sequence. (SOLID.)

## Decisions on the RFC's open questions

| RFC §5 question | Council decision |
|---|---|
| **Q1 Tier choice** | Tier-2 first (single brief, Tier-1 of the methodology hierarchy), Tier-0a as a sequenced follow-up brief. The RFC's "Tier-2 first, Tier-0a if council judges the panic gap is sufficient" text is consistent with this once "if council judges" is replaced with "as a sequenced follow-up." |
| **Q2 Lesson emission** | If a `LessonKind::FenceGap` lesson is emitted on Tier-2 violation, it is **brief-origin**, not sweep-origin. Per `lessons.md` (as amended by brief 698a v2, shipped 2026-05-23T19:17:06Z), the lesson MUST carry `evidence: vec![brief_id]`. DDD's amendment 3 is binding on the implementing brief. SOLID's preference: emit the `ReviewFinding` always, emit the lesson optionally — keep lesson emission narrow to true patterns, not single-incident reports. |
| **Q3 Severity** | **`Severity::Warn`**, not `Blocker`. SOLID + rust-systems converge: re-dispatch under Blocker would re-hit the same silent runner. Warn preserves operator signal without triggering the rework loop. **This Warn is doctrine-compatible with the just-shipped CrystallizingDrift fence** (698a v2): the prohibition is on Warn as a "ratchet later" deferral; here Warn is the terminal severity for an operator-signal-only finding, exactly the carve-out the RFC anticipated. |
| **Q4 RoleStarted absence fallback** | **Operator decision, deferred.** Not a lens-deliberable axis. Recommendation from rust-systems: treat absence of `RoleStarted` as itself a violation in a future RFC; out of scope here. |

## Required amendments to the RFC text

These land in the RFC body before the implementing brief is authored. Each is sourced to the lens that surfaced it.

**A1 — Rename the H2.** (DDD) "Runner liveness contract" → "**Runner trace emission contract**" (or "Runner observability contract" — DDD-lens equally weighted, pick one). Eliminates the lexical homonym with `monitoring.md` and `spawner.md`. The spec H2 title is durable; the homonym will confuse readers cross-referencing those specs. Apply the rename consistently throughout the RFC (title, §2 spec extension, all section headings, all references).

**A2 — Scope the synthetic-event prohibition.** (DDD) The current §2 H4 "Synthetic events are forbidden" reads too broadly. `DoneGuard` already performs stdout-mediated synthesis that the daemon translates into trace events (per `agent_contract.md`). The prohibition must specifically target **direct Redis writes** into the trace stream by harness layers — not stdout-mediated synthesis that flows through the daemon's existing translator path. Concrete edit: add one sentence to the H4 making this distinction explicit. The `monitoring.md:196` Watchdog precedent (cited by DDD) is the closest existing doctrine backing the scoped prohibition; cite it.

**A3 — Inject point precision: `emit_terminal_verdict`, not `lifecycle_driver` generically.** (Clean-arch) Replace "in `lifecycle_driver`" throughout the RFC with "in `lifecycle_driver::emit_terminal_verdict` (line 291 at draft time)." Rationale: `emit_terminal_verdict` already owns the idempotency gate (`verdict_emitted` SETNX, line 315) and is called from BOTH terminal paths (`projector_task` AND `daemon::handle_brief` for team-orchestration). Landing in `projector_task` alone makes the team-orchestration terminal path a blind spot. Clean-arch also notes the timing constraint: `delete_trace_and_body` (line 524) DELs the trace key after verdict — `emit_terminal_verdict` placement naturally satisfies XLEN-before-DEL ordering.

**A4 — `redis_io` encapsulation.** (Clean-arch) The RFC implies a raw inline `redis::cmd("XLEN")` call in `lifecycle_driver`. The existing pattern (`append_trace`, `append_verdict` in `orchestrator_infra::redis_io`) encapsulates raw Redis commands behind named functions. Add `orchestrator_infra::redis_io::trace_xlen(conn, brief_id) -> Result<u64>` and call that from `emit_terminal_verdict`. The implementing brief includes this helper.

**A5 — Name the DoneGuard architectural tension explicitly.** (Rust-systems) The RFC currently calls the DoneGuard panic-bypass a "logical gap." Rust-systems' verification is sharper: `DoneGuard::drop` at `lib.rs:182-195` calls `emit_done` directly, and **under Tier-0a there is no clean source for a `DoneToken` at that site** (synthetic event is forbidden by §2, and a private bypass defeats the type guard). Reword §3 Tier-0a "Catches panic-before-emit: NO" to: "Tier-0a's compile-time guarantee is structurally bypassed by `DoneGuard::drop` — the DoneGuard layer has no `DoneToken` source and cannot acquire one without violating the synthetic-event prohibition. This is not a logical oversight in Tier-0a; it is an architectural tension between Tier-0a and the panic-recovery layer."

**A6 — Lesson emission as brief-origin (if emitted).** (DDD) The RFC's §5 Q2 should be resolved in the RFC itself, not deferred: if a `FenceGap` lesson is emitted on Tier-2 violation, it MUST be brief-origin with `evidence: vec![brief_id]`. Defer the decision of "always emit lesson" vs "only emit on N-occurrence cluster" to the implementing brief. Per SOLID + DDD: prefer narrow lesson emission (clusters, not single incidents).

**A7 — Sibling-spec obligation for the Tier-0a follow-up brief.** (SOLID) When the Tier-0a brief is authored, it MUST also update `specs/concepts/agent_contract.md ## DoneGuard` in the same PR. The H2 currently scopes DoneGuard to "terminal Done emission"; Tier-0a expands that responsibility to "terminal Done emission, gated on prior event emission." The graph-specs equivalence check will catch the drift if the spec is not updated. Add an §6 out-of-scope clarification to the RFC: "Tier-0a follow-up brief is not in scope for this RFC, but the implementing council MUST update `agent_contract.md ## DoneGuard` in the same PR as the Tier-0a signature migration."

**A8 — Tier-0a migration scope clarification (`emit_event` family).** (DDD + rust-systems) The RFC's "~15 runner sig updates" estimate is for `agentry_role_runtime::emit_event` only. cfdb (DDD-r1) found **two additional `emit_event`-named functions** in `coder_precommit::git_operator::{emit_event, emit_event_to}`. These are in a different crate and may not share the token type. Add to §6 out-of-scope: "Tier-0a applies to `agentry_role_runtime::emit_event` exclusively. The `coder_precommit::git_operator` `emit_event` family is a separate decision; whether to apply the same discipline there is deferred to a sibling RFC (cross-ref #808 `GitOpDoneGuard` collapse)."

## Sequenced implementation

**Brief A — Tier-2 daemon-side check** (the implementing brief for this RFC):

- Add `orchestrator_infra::redis_io::trace_xlen(conn, brief_id) -> Result<u64>` helper.
- Add XLEN check to `lifecycle_driver::emit_terminal_verdict` (positioned before the existing idempotency SETNX, before the verdict XADD).
- On `XLEN == 0` AND `BriefEvent::RoleStarted` was observed for the role: attach a `ReviewFinding { rule: "runner_trace_empty", severity: Warn, role: <role_name>, category: "observability" }` to the verdict envelope. (Note: rule name aligns with A1 renamed contract; `runner_silent_fail` from the draft text rewrites accordingly.)
- Optional brief-origin `LessonKind::FenceGap` with `evidence: vec![brief_id]` — decision deferred to implementing brief per A6.
- Land the renamed H2 (A1) + the scoped synthetic-event prohibition (A2) in `specs/concepts/runner.md` in the same PR.
- Acceptance: `cargo run -p quality-fast --bin quality-mech --release --quiet && bash scripts/arch-check.sh` (must stay green; graph-specs concept ↔ pub-item equivalence for the new H2).
- Anti-bias: NO `Severity::Warn` introduced as a fence-rule attenuation (this Warn is terminal-state operator signal, not deferred enforcement — the doctrine carve-out is explicit per Q3 above).

**Brief B — Tier-0a sealed `DoneToken` (sequenced follow-up, separate RFC track):**

- Add `pub struct DoneToken(())` (sealed) in `agentry-role-runtime`.
- `pub fn emit_event(payload) -> DoneToken` with `#[must_use]`.
- `pub fn emit_done(verdict, token, evidence)` requires the token.
- Update all 15 runner binaries in `crates/agentry-role-runtime/src/bin/*.rs` (sequenced or batch — operator preference).
- Update `agent_contract.md ## DoneGuard` H2 (A7).
- Address the DoneGuard panic-recovery tension (A5) — likely by introducing a `DoneToken::for_recovery()` private constructor accessible only to `DoneGuard::drop` via a `pub(crate)` API, OR by making the Tier-2 check primary and Tier-0a compile-time-best-effort.
- Acceptance + anti-bias as Brief A.

## Deferred / out of scope

- **RoleStarted absence fallback** (RFC §5 Q4). Not a lens-deliberable axis. Future RFC.
- **`GitOpDoneGuard` collapse** (#808). Sibling RFC track; A8 amendment notes this explicitly.
- **`coder_precommit::emit_event` family** (DDD finding). Tier-0a does not apply transitively; addressed in A8.
- **DoneGuard panic-recovery API redesign** for Tier-0a (A5). Deferred to the Tier-0a brief; this RFC declares the tension, the Tier-0a brief resolves it.

## Council audit trail

- 4 lens records, ~14K each, all citing `arch-check.sh` baseline PASS, all running `cfdb extract` + ≥3 `cfdb query` calls quoted verbatim.
- 4 lens records, all running `grep specs/concepts/` cross-checks with verdicts of NO CONFLICTS (substantive) on every axis examined.
- r2 not convened — convergence is sufficient. Remaining open questions are operator decisions (Q4) or deferred to sibling RFCs (#808), not lens-deliberable.
- Lesson learned (for the council methodology): when r1 yields uniform ACCEPT WITH AMENDMENTS and amendments are non-conflicting across lenses, r2 is ceremony. The verb-coverage-harvest RFC ran 2 rounds because lenses had cross-conflicts; this RFC's amendments were lens-disjoint.

## Operator decisions (2026-05-23T20:00:00Z)

Following the 4-lens r1 deliberation and synthesis above, the operator ratified the following, **OVERRIDING the council's compromise positions where applicable**:

- **Q1 — Tier choice: Tier-0a (sealed `DoneToken`) as PRIMARY, not as sequenced follow-up.** Operator framing: *"the strongest option, not playing, going hard."* The council's "Tier-2 first" recommendation is **overridden**. Tier-2 is not the primary enforcement; Tier-0a is. The implementing brief MUST resolve the DoneGuard panic-bypass tension (A5) in-RFC via a `pub(crate) DoneToken::for_recovery()` API restricted to `DoneGuard::drop` — not defer the resolution. Whether to retain Tier-2 as a cheap belt-and-suspenders backstop is an open question for the implementing brief; operator did not rule it out, but Tier-0a alone is sufficient enforcement. Tier-0b (typestate) is over-built — the declared invariant is "≥1 event before done," Tier-0a delivers it exactly; Tier-0b's extra machinery is justified only when richer lifecycle invariants are declared (out of scope here).

- **Q2 — Lesson emission: ALWAYS emit on violation (brief-origin), not narrow-to-clusters.** Operator framing: *"lessons will not only be stacked but next features are a consumer for lessons. You need to think about it."* The council's SOLID-aligned "narrow emission, clusters only" recommendation is **overridden**. Lessons are infrastructure for downstream consumers — `captain ground` at planning time, `fence-proposer` at sweep time, future dreaming-crew planning roles. Density of the lessons corpus is a feature, not pollution. Per A6, lessons are brief-origin with `evidence: vec![brief_id]`.

- **Q3 — Severity: Warn, AND warnings must not vanish.** Operator framing: *"Warn, but log warnings, do not let them vanish like thin air."* Council's Warn pick is **confirmed**. Operator **additionally requires**: every Warn finding emitted by Tier-0a (or Tier-2 if retained) MUST surface in at least **three persistent places**:
  1. `ReviewFinding` attached to the verdict envelope (current pattern).
  2. `tracing::warn!` in the daemon log (automatic via `lifecycle_driver`).
  3. `Lesson` in the durable lessons corpus per Q2.
  A Warn finding that lives ONLY on the verdict envelope is operationally invisible; the three-surface emission is binding for the implementing brief.

- **Q4 — RoleStarted absence fallback: DEFERRED.** Council recommendation **confirmed**. Future RFC scope.

### Operator-decision implementation directives

The RFC's §4 recommendation ("Tier-2 first") is superseded. The implementing brief lands:

- **Tier-0a as primary**, with sealed `DoneToken(())` + `pub fn emit_event(...) -> DoneToken` (`#[must_use]`) + `pub fn emit_done(verdict, token, evidence)`.
- **DoneGuard panic-bypass resolved in-RFC**: `pub(crate) DoneToken::for_recovery()` API accessible only to `DoneGuard::drop`. The recovery token is constructed only on panic-recovery paths; non-panic paths must obtain a real token from `emit_event`. The DoneGuard's drop path emits a real `emit_event` describing the panic (the runner-authored, runner-owned surface — not a synthetic event from a non-runner layer) and uses the resulting token to call `emit_done`. This satisfies both the type invariant AND the scoped synthetic-event prohibition (A2): the harness IS in the runner crate, so its emit_event is doctrinally legitimate.
- **Always-emit-lesson** on every Tier-0a violation (brief-origin, `evidence: vec![brief_id]`, `kind: FenceGap`).
- **Three-surface Warn visibility** as listed above.
- **Same-PR `agent_contract.md ## DoneGuard` update** per A7 (graph-specs drift prevention).
- **Scope: `agentry_role_runtime::emit_event` only**; `coder_precommit::git_operator::*` deferred per A8.
