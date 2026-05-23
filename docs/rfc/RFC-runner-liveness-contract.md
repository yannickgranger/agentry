# RFC: Runner trace emission contract — terminal verdict with zero trace events is a type-level impossibility

Status: **OPERATOR-RATIFIED** — 4-lens council deliberation (ddd, clean-arch, solid, rust-systems, 2026-05-23) + operator decisions on 4 open questions, all recorded in `council/runner-liveness-contract/synthesis.md`. Awaiting implementing-brief authoring.
Author: captain (Claude), 2026-05-23. Revised post-council + post-operator-ratification 2026-05-23T20:00:00Z.
Council record: `council/runner-liveness-contract/{ddd,clean-arch,solid,rust-systems}-r1.md` + `synthesis.md` + (this RFC's operator-decision section in synthesis appendix).
Decision driver: operator framing — Bichard / Ona's "stable run records, ephemeral agents" maps to a load-bearing invariant agentry already encodes structurally (the trace stream is durable, the runner container is ephemeral) but did not yet enforce. Brief `brf_work_698a_crystallizing_drift_doctrine_v1` was the first observation of a runner that emitted a terminal verdict with `XLEN(trace) == 0`, leaving operators with zero diagnostic signal. The pattern was rare; it will not stay rare without enforcement. Operator directive on tier choice: *"the strongest option, not playing, going hard"* — Tier-0a (sealed `DoneToken`) is the primary enforcement, not the optional follow-up.

## 0. The finding — silent runner exits are operator-blinding, not "just another failure"

Brief `brf_work_698a_crystallizing_drift_doctrine_v1` (2026-05-23):

- Spawn: `2026-05-23T17:50:04.257762Z` — `coder-claude-agentry` on `rust:1.93`.
- Terminal verdict: `2026-05-23T17:51:36.313908Z` — `role completed verdict=Failed`.
- Wall time inside the container: 92 seconds.
- `XLEN agentry:brief:brf_work_698a_…_v1:trace` = **0**.
- Daemon's view: `acceptance_failed: "coder-claude-agentry verdict=Failed"`.
- Operator's diagnostic signal from the trace surface: **none**.

Contrast with `brf_work_608a1_split_brain_hunter_logic_{v1,v2,v3}` (2026-05-22) — all three coder-claude failures at acceptance, but all three emitted **164 / 131 / 90** trace events respectively. Operators can reconstruct what those runners attempted. The 698a-v1 class is a strict subset of failures: terminal verdict was reached, but no observability was produced en route.

The failure mode requires both halves:

1. The runner reached `emit_done(EventVerdict::Failed, …)` somehow (directly, or via `DoneGuard::drop` after a panic).
2. The runner reached that point without any `emit_event(…)` call having executed.

Empirically rare (1 / N briefs so far) but **operationally fatal when it occurs**: no `--last-tool`, no `--tail`, no `--summary`, no agent-stream record, no `tool_use` history. The operator is reduced to reading daemon logs and inferring. Every minute spent in that mode is a minute outside the trace surface that the rest of the harness is built around.

The root cause for 698a v1 is almost certainly bundle.json escape-mangling per `feedback_brief_json_escape_traps.md`. The fence enforces the **post-condition** — a runner reaching terminal verdict without producing any observability has violated its contract with operators, regardless of the proximate cause.

## 1. REUSE / EXTEND / CREATE ledger (spec-first discipline)

- **REUSE** — `specs/concepts/runner.md` (the bounded context that owns *role binaries*); the existing `agentry:brief:<id>:trace` Redis stream and its `XLEN` primitive; `BriefEvent::RoleStarted` (landed in dream-S1a, commit `0c81c48`); `orchestrator_types::review::ReviewFinding` as the actionable finding shape (no new finding type); `DoneGuard` as the panic-catch RAII pattern (extended in a backwards-compatible way per §4 §DoneGuard recovery-token API); `LessonKind::FenceGap` as the lesson kind for this violation class (no new variant); `orchestrator_infra::redis_io` as the encapsulation point for any Redis read/write.
- **EXTEND** — `specs/concepts/runner.md` gains one new H2 + two H4s (the trace-emission contract). `specs/concepts/agent_contract.md ## DoneGuard` gains the recovery-token API description in the same PR (graph-specs drift prevention per council amendment A7). `agentry_role_runtime::emit_event` signature changes (returns `DoneToken`); `agentry_role_runtime::emit_done` signature changes (requires `DoneToken`); `DoneGuard::drop` internals change (acquires a `DoneToken` via the recovery API and emits an event before terminal verdict).
- **CREATE** — `pub struct DoneToken(())` (sealed type, private constructor) in `agentry_role_runtime`. `pub(crate) fn DoneToken::for_recovery()` accessible only to `DoneGuard::drop`. No new redis stream, no new event kind, no new spec parser. Optional Tier-2 backstop (council A3 + A4 — `redis_io::trace_xlen()` helper + `lifecycle_driver::emit_terminal_verdict` injection point) is implementing-brief scope.

The contract sits on the **post-condition** of every role-runner: a terminal verdict from a role-runner that did not emit at least one trace event is now type-level impossible on direct call paths, and explicit on the panic-recovery path.

## 2. Spec extension to `runner.md` — the invariant (operator-ratified text)

The following H2 + 2 H4 block lands in `specs/concepts/runner.md`, positioned after the existing role-runner enforcement paragraph (current line 67-83) and before the first typed outcome H2 (`## RegisterOutcome`):

> ## Runner trace emission contract
>
> Every role-runner process MUST emit at least one trace event onto
> `agentry:brief:<id>:trace` between container spawn and terminal verdict
> emission. A terminal verdict (`emit_done` with any `EventVerdict`) reached
> with `XLEN(agentry:brief:<id>:trace) == 0` is a violation of the runner's
> observability contract with operators, regardless of whether the verdict
> was emitted directly or via `DoneGuard::drop` after a panic.
>
> The invariant is on the **post-condition**: the runner is free to emit one
> event or many, at startup or interleaved with work, from the wrapper or
> from parsed agent-stream output. What is forbidden is the empty-trace exit,
> because it produces a brief verdict that operators cannot diagnose from
> the trace surface alone.
>
> **Type-level enforcement on direct call paths.** `agentry_role_runtime`
> defines a sealed `DoneToken` (private constructor). `emit_event` returns a
> `DoneToken`; `emit_done` requires one. The Rust type system enforces that
> any direct call to `emit_done` was preceded by at least one `emit_event`.
> Runners that attempt to call `emit_done` without a `DoneToken` fail to
> compile.
>
> **Panic-recovery is the one bounded exception.** `DoneGuard::drop` (the
> panic-catch RAII guard at `agentry_role_runtime::DoneGuard`) acquires a
> `DoneToken` via a `pub(crate) DoneToken::for_recovery()` API accessible
> only from `DoneGuard::drop`. Before invoking `emit_done`, `DoneGuard::drop`
> MUST itself call `emit_event` documenting the panic (panic message,
> backtrace if available), then use the resulting real `DoneToken` to emit
> the terminal verdict. The recovery API is the panic-path fallback only;
> non-panic paths obtain tokens from `emit_event` as normal. The fence on
> the recovery API is its `pub(crate)` visibility (no caller outside the
> harness crate can acquire a recovery token) plus the spec note in
> `specs/concepts/agent_contract.md ## DoneGuard`.
>
> #### Contract is at the wrapper layer, not the agent layer (not enforced by graph-specs)
>
> The runner is a Rust process that wraps an agent (claude, mistral, grok,
> deterministic). Trace event emission MUST be performed by the Rust wrapper
> process via `emit_event(…)` (writing directly to Redis via the harness),
> NOT by routing through an agent tool call. An implementation that satisfies
> the contract by adding a `log_progress` tool to the agent's allowlist is
> doctrinally wrong: it converts an observability requirement into agent-token
> consumption, which is the opposite of the contract's intent. The wrapper
> owns the trace surface; the agent's outputs may be parsed by the wrapper
> into trace events (e.g., parsing claude's `--output-format=stream-json` and
> forking `tool_use` / `tool_result` to the trace stream), but the agent
> itself does not write to the trace stream.
>
> #### Direct Redis writes from non-runner layers are forbidden (not enforced by graph-specs)
>
> Layers outside the `agentry_role_runtime` crate MUST NOT write directly
> into `agentry:brief:<id>:trace`. The trace stream's epistemic authority
> belongs to the runner; a non-runner layer writing into it preserves the
> contract's SHAPE (`XLEN ≥ 1`) while falsifying its SUBSTANCE (operators
> cannot trust that a trace event reflects something the runner actually
> did). This prohibition is specifically on **direct Redis writes** to the
> trace key from outside the runner crate — it does NOT prohibit
> stdout-mediated synthesis that flows through the daemon's existing
> translator path (`brief_lifecycle.md:185`), and it does NOT prohibit the
> runner's own harness (DoneGuard, which IS part of `agentry_role_runtime`)
> from authoring events on the runner's behalf. The closest existing
> doctrine precedent is `monitoring.md:196`: "the Watchdog's `summary` field
> is intentionally not serialized into `Status` — it lives only in the
> Watchdog's private state, not on the agent's public trace stream, so the
> trace stream stays a record of agent behavior rather than Watchdog
> narration." Same epistemic-authority argument.
> Fence: structural — the sealed `DoneToken` makes direct calls
> from outside the crate impossible without a token from the crate's own
> `emit_event`; review-backed for the prohibition on direct Redis
> command-line writes from sibling crates.

## 3. Tier ranking — historical reference; operator picked Tier-0a

Per the verb-coverage RFC's discipline (RFC-verb-coverage-harvest.md §3.0): "if an invariant can be made a type-level impossibility, an external fence for it is a code smell."

| Tier | Mechanism | When caught | Migration | Catches panic-via-DoneGuard | Synthetic-event risk | Operator pick |
|---|---|---|---|---|---|---|
| **0a** | Sealed `DoneToken` + `pub(crate) DoneToken::for_recovery()` for DoneGuard | compile time + spec'd panic path | ~15 runner sig updates within `agentry-role-runtime` crate only (rust-systems-r1 confirmed: 1-crate scope, zero external dependents) | YES (via the in-RFC recovery API) | nil (DoneGuard IS in the runner crate, scoped synthetic-event prohibition is on non-runner layers only) | **CHOSEN** |
| 0b | Typestate `LifecycleContext<NoEventsYet>` → `<EventsEmitted>` | compile time | ~15 runner body refactors | YES (with recovery API) | nil | not chosen — over-built for the declared invariant; revisit if a future RFC declares richer lifecycle invariants |
| 1 | `run_role_lifecycle("name", \|ctx\| { ... })` wrapper | runtime, before user code | ~15 runner main() rewrites | YES (wrapper owns lifecycle) | medium (wrapper emits on runner's behalf — would require careful scoping vs §2 H4) | not chosen — Tier-0a delivers the invariant with smaller blast radius |
| 2 | Daemon-side `XLEN` check at `lifecycle_driver::emit_terminal_verdict` | runtime, at verdict | zero runner-side | YES (post-hoc detection) | nil (daemon's ReviewFinding is on its own surface) | NOT primary; implementing brief may retain as optional backstop |

The earlier RFC draft recommended Tier-2 first because of the DoneGuard panic-bypass tension. The operator override resolves that tension structurally — the `pub(crate) DoneToken::for_recovery()` API closes the bypass at the same crate boundary, eliminating the argument for Tier-2 as primary. Tier-2 may still be retained as a cheap belt-and-suspenders backstop (covers e.g. a bug in the recovery API itself, or a bypass from a future code path), but it is implementing-brief scope, not RFC scope.

## 4. The implementing brief shape (operator-ratified target)

The implementing brief lands the following, as a single vertical slice (sized per `feedback_brief_unexpected_exit_too_big.md` — expect to split into 2-3 sub-briefs if the diff exceeds the 6-file threshold):

### Type machinery (`crates/agentry-role-runtime/src/lib.rs`)

```rust
/// A token proving that at least one trace event was emitted in this
/// runner's lifetime. Required by `emit_done`. Sealed: the only public
/// constructor is `emit_event`; the only crate-internal constructor is
/// `DoneToken::for_recovery`, accessible only to `DoneGuard::drop`.
#[must_use = "DoneToken is the type-level proof that a trace event was emitted; passing it to emit_done is the only legal use"]
pub struct DoneToken(());

impl DoneToken {
    /// PANIC-PATH FALLBACK ONLY. Accessible only to `DoneGuard::drop`.
    /// Non-panic paths obtain tokens from `emit_event`.
    pub(crate) fn for_recovery() -> Self { DoneToken(()) }
}

pub fn emit_event(payload: serde_json::Value) -> DoneToken { /* …write to redis…*/ DoneToken(()) }

pub fn emit_done(verdict: EventVerdict, _token: DoneToken, evidence: Option<&str>) { /* … */ }
```

### Migration

All 15 runner binaries under `crates/agentry-role-runtime/src/bin/*.rs` are updated to thread the token through their `emit_done` call. Rust-systems-r1 confirmed: the migration is 1-crate scope, zero external dependents. Per the council's A8 scoping, the migration covers `agentry_role_runtime::emit_event` ONLY. `coder_precommit::git_operator::{emit_event, emit_event_to}` are a separate decision tracked under #808 (`GitOpDoneGuard` collapse) and out of scope for this RFC.

### DoneGuard panic-path internals

`DoneGuard::drop` (currently `agentry-role-runtime/src/lib.rs:182-195`) is updated to:

```rust
impl Drop for DoneGuard {
    fn drop(&mut self) {
        if /* terminal verdict was not yet emitted */ {
            // The runner panicked or exited without explicit emit_done.
            // The harness (DoneGuard IS in agentry_role_runtime) emits a
            // real trace event documenting the panic, then uses the
            // resulting token to call emit_done.
            let token = emit_event(serde_json::json!({
                "kind": "runner_panic_recovery",
                "panic_message": /* captured if available */,
                "backtrace": /* captured if available */,
            }));
            emit_done(EventVerdict::Failed, token, Some("DoneGuard recovery"));
        }
    }
}
```

This satisfies BOTH the type invariant (real token, not `for_recovery()` — the recovery API is the fallback if `emit_event` itself panics inside drop, which is the bounded edge case) AND the scoped synthetic-event prohibition (DoneGuard IS in the runner crate, so its `emit_event` call is doctrinally legitimate — it's the runner's own harness authoring on the runner's own surface).

The `pub(crate) for_recovery()` exists for the doubly-bounded edge case where `emit_event` itself fails (e.g., Redis unreachable from the runner container in drop context). The DoneGuard then constructs a recovery token and emits a verdict without an event, accepting the trace-emission contract violation rather than panicking inside drop (which would abort the process and lose the verdict entirely). The implementing brief documents this trade-off in the recovery API's rustdoc.

### Three-surface Warn visibility (operator-ratified)

Even with Tier-0a, the lifecycle_driver layer SHOULD continue to detect any silent-fail that slips through (defense in depth — e.g., a runner that uses `for_recovery()` because Redis was down) and emit the finding to three persistent places:

1. **`ReviewFinding`** on the verdict envelope: `ReviewFinding { rule: "runner_trace_empty", severity: Severity::Warn, role: <role_name>, category: "observability", ... }`. Existing pattern.
2. **`tracing::warn!`** in the daemon log, structured: `tracing::warn!(brief_id = %id, role = %role, "runner trace empty at terminal verdict — observability contract violation")`. Automatic via `lifecycle_driver`.
3. **`Lesson`** in the durable lessons corpus: `Lesson { kind: LessonKind::FenceGap, evidence: vec![brief_id], summary: "runner_trace_empty on <role>: <brief_id>", proposed_fence: Some("Tier-0a sealed DoneToken — already in force; investigate why this brief slipped (likely Redis unreachable from container)"), discovered_at: now(), status: LessonStatus::Provisional, superseded_by: None }`. Brief-origin per the lessons.md doctrine landed in 698a v2 (2026-05-23T19:17:06Z).

The three-surface emission is binding per operator directive *"do not let them vanish like thin air."*

Severity is `Warn`, not `Blocker`: the rework loop must not re-dispatch on this finding (re-dispatching would re-hit the same silent-fail). This `Warn` is doctrine-compatible with the just-shipped CrystallizingDrift fence — the prohibition is on `Warn` as deferred enforcement; this `Warn` is a terminal operator-signal for a finding that doesn't represent a structural defect to fix in code (the structural defect is already type-enforced by Tier-0a).

### Sibling-spec update (binding per council A7)

The same PR that lands the Tier-0a signature migration MUST update `specs/concepts/agent_contract.md ## DoneGuard` to describe the recovery-token API. Currently `agent_contract.md` scopes DoneGuard to "terminal Done emission"; the amended description: "terminal Done emission, gated on prior event emission via the type-enforced `DoneToken` invariant. Panic-recovery path uses the `pub(crate) DoneToken::for_recovery()` fallback constructor — see RFC-runner-trace-emission-contract.md §4." The graph-specs equivalence check between `agent_contract.md ## DoneGuard` and the `DoneGuard` Rust struct will catch the drift if the spec is not updated.

## 5. Open questions — resolved per operator decisions

| Question | Resolution |
|---|---|
| **Q1 Tier choice** | **Tier-0a (sealed DoneToken with in-RFC DoneGuard recovery API).** Operator override of council's Tier-2-first compromise. Implementing brief is single primary track; Tier-2 backstop is implementing-brief scope (optional). |
| **Q2 Lesson emission** | **Always emit a brief-origin `LessonKind::FenceGap` lesson** with `evidence: vec![brief_id]` on every violation. Operator override of council's narrow-emission preference. Reason: lessons are infrastructure for downstream consumers (`captain ground`, `fence-proposer`, future planning roles); density is a feature. |
| **Q3 Severity** | **`Severity::Warn`** + three-surface persistent visibility (ReviewFinding + tracing::warn! + Lesson). Operator directive *"do not let them vanish."* Doctrine-compatible with CrystallizingDrift carve-out. |
| **Q4 RoleStarted absence fallback** | **DEFERRED** to a future RFC scoped to lifecycle-event-stream integrity. |

## 6. Out of scope

- Diagnosing the specific root cause of 698a v1 (likely bundle.json escape mangling per `feedback_brief_json_escape_traps.md`). The fence enforces the post-condition; the proximate causes are separate forensic work.
- Richer lifecycle invariants beyond "≥ 1 event" (events-around-work, structured `role_started` / `role_progress` / `role_completed`, etc.). Future RFC; Tier-0b is the natural mechanism if/when those land.
- Cross-runner trace conventions (a future "trace event taxonomy" RFC would standardize event kinds like `tool_use`, `tool_result`, `agent_message`, etc.). Out of scope.
- Adding `BriefEvent::RoleSilentFail` variant — the Tier-0a / Tier-2 finding lives on `ReviewFinding`, not `BriefEvent`. The lifecycle event surface stays unchanged.
- **`coder_precommit::git_operator::{emit_event, emit_event_to}`** — these are in a sibling crate and follow a different code path. Tier-0a applies to `agentry_role_runtime::emit_event` ONLY. Cross-ref #808 (`GitOpDoneGuard` collapse) for a future sibling-RFC track that would apply analogous discipline to the git_operator family.
- **`RoleStarted` absence fallback** (Q4 deferred).

## 7. Refs

- Spec home: `specs/concepts/runner.md` (the H2 + 2 H4 block in §2 lands here).
- Sibling spec: `specs/concepts/agent_contract.md ## DoneGuard` (binding same-PR update per council A7).
- Sibling spec: `specs/concepts/review.md` (`ReviewFinding` consumer at the Warn-emission surface).
- Sibling spec: `specs/concepts/lessons.md` (`LessonKind::FenceGap` consumer; brief-origin evidence rules per the doctrine landed in 698a v2 = `brf_work_698a_crystallizing_drift_doctrine_v2`, shipped 2026-05-23T19:17:06Z).
- Brief-evidence anchor: `agentry:brief:brf_work_698a_crystallizing_drift_doctrine_v1` (the 698a v1 brief whose trace XLEN=0 motivated this RFC).
- Sibling brief (precursor doctrine): `brf_work_698a_crystallizing_drift_doctrine_v2` (shipped, lands the sweep-origin empty-evidence amendment that brief-origin lessons-emit here piggybacks on).
- Operator framing: AI Engineer Europe 2026 — Lou Bichard (Ona), "The Missing Primitive for Agent Swarms," slides 7 + 10 (the dev-container substrate critique and the harness-engineering checklist).
- Predecessor: `feedback_brief_json_escape_traps.md` (the suspected proximate cause of 698a v1).
- Sibling RFC: `RFC-verb-coverage-harvest.md` §3.0 (tier ranking: Tier-0 > Tier-1 > Tier-2; the tier-pick discipline this RFC inherits and operator overrides to "strongest").
- Council record: `council/runner-liveness-contract/` — `ddd-r1.md`, `clean-arch-r1.md`, `solid-r1.md`, `rust-systems-r1.md`, `synthesis.md` (including operator-decision appendix).
- Cross-ref: #808 (`GitOpDoneGuard` collapse; sibling RFC track for the git_operator family).
