# Clean Architecture lens — r1 council record for RFC-runner-liveness-contract

## Baseline
- arch-check: PASS — all 18 ban rules clean, all 7 structural fences green (`arch check passed`)
- cfdb extract: success — 21123 nodes, 19387 edges extracted to `/tmp/agentry-cfdb-db-local`

## Clean-arch findings

### Dependency Direction

1. **Tier-2 does NOT introduce a daemon→runner-internal dependency.** The daemon's `lifecycle_driver` already owns the terminal verdict transition (`emit_terminal_verdict` at line 291) and already calls `redis_io::append_trace` (line 501) for workspace-cleanup events. An XLEN check on the same `agentry:brief:<id>:trace` key at the same call site is within the driver's existing responsibility — it reads the trace surface it already writes to.

2. **The trace stream is a shared boundary contract, not runner-internal state.** Both the daemon (`orchestrator_runtime::lifecycle_driver`) and the runner (`agentry_role_runtime::emit_event`) write to `agentry:brief:<id>:trace`. The daemon's `EventSource` port (`orchestrator_runtime::lifecycle_ports::EventSource`) reads from it. An XLEN query is the daemon observing its own input contract — not reaching into the runner's internals.

3. **lifecycle_driver already imports `redis::AsyncCommands` directly (line 21) and uses raw `redis::cmd("SET")` (line 315) for the `verdict_emitted` idempotency flag.** The Tier-2 XLEN check would add one more raw Redis call at the same level. This is a pre-existing hexagonal leak (see Port Purity section), not a new one introduced by this RFC.

### Port Purity

4. **`EventSource` and `StateProjector` traits are clean.** Signatures contain only domain types (`BriefEvent`, `BriefStateRecord`) and `EventSourceError`/`StateProjectorError` — no `redis::`, `tokio::`, `reqwest::` types. Port purity holds for the defined ports.

5. **`lifecycle_driver` is NOT behind a port — it's the composition root that wires the ports together.** It holds a raw `ConnectionManager` (line 21), calls `redis::cmd("SET")` directly (line 315), and calls `redis_io::append_trace` (line 501). The trace stream is accessed as infrastructure at this layer, not through a port abstraction.

6. **Tier-2's XLEN call belongs at the composition root level, not in a port.** The XLEN query is an operational assertion on the infrastructure state, analogous to the existing `verdict_emitted` SETNX. Wrapping it in a port trait would be over-engineering for a single call.

### Composition Root

7. **`lifecycle_driver::projector_task` is the correct placement for Tier-2.** It is the only path that transitions the FSM to terminal state for normal briefs (line 192: `if matches!(state, BriefState::Shipped | BriefState::Failed { .. })`). The sibling path in `daemon::handle_brief` (noted at `emit_terminal_verdict` line 272-278) handles team-orchestration terminal disposition — a separate code path that must also be gated. The RFC must specify both call sites.

8. **`emit_terminal_verdict` is the better injection point than `projector_task`.** The idempotency check (`verdict_emitted` SETNX) already lives in `emit_terminal_verdict` (line 315). The XLEN check is logically a pre-condition to verdict emission, not a post-condition of FSM transition. Placing it in `emit_terminal_verdict` gates both call paths simultaneously and does not require the RFC to enumerate call sites separately.

9. **The projector (the StateProjector port) is the WRONG composition root for this check.** `StateProjector::write` fires on every state transition, not just terminal ones. Placing the XLEN check there would require filtering by terminal state inside the port, which violates the port's single responsibility.

### Screaming Architecture

10. **`ReviewFinding { rule: "runner_silent_fail" }` screams the right responsibility.** It names a runner obligation violation detected by the daemon — operator-facing, action-oriented. No confusion with FSM internals or Redis mechanics.

11. **The `lifecycle_driver` module name does not scream "observability enforcement" — it screams "FSM driver".** Adding a liveness check here is within the existing "drives the lifecycle" mandate, but if liveness enforcement grows (multiple rules, reporting surface), it should migrate to a dedicated `liveness_enforcer` module. For a single XLEN check, co-location in `lifecycle_driver` is acceptable.

### Hexagonal Boundary

12. **The trace stream (`agentry:brief:<id>:trace`) is NOT modeled as a port anywhere in `lifecycle_ports.rs`.** The `EventSource` port reads from it abstractly, but `lifecycle_driver` accesses Redis directly via `ConnectionManager` + `redis_io::append_trace`. There is no `TraceStreamPort` trait. This is a pre-existing hexagonal gap, not introduced by this RFC.

13. **Tier-2's XLEN call would follow the same direct-Redis pattern already used by `lifecycle_driver` for the `verdict_emitted` SETNX and `cleanup` trace appends.** Consistency with existing architecture (direct Redis at the driver level) is preferable to introducing a new port abstraction for a single query.

### DoneToken (Tier-0a) Port Purity

14. **`emit_done` is NOT declared as a port trait anywhere.** cfdb confirms it is a plain free function: `agentry_role_runtime::emit_done` (kind: `fn`). The Tier-0a `DoneToken` proposal adds a parameter to a free function, not to a trait method. Port purity concerns do not apply.

15. **`DoneGuard::drop` calls `emit_done` internally (lib.rs line 185).** The Tier-0a sealed token cannot gate `DoneGuard`'s internal path without `DoneGuard` holding a token — which requires the token to exist before `emit_event` is called. This is the structural gap the RFC correctly identifies: Tier-0a enforces the direct `emit_done` call path but cannot enforce the `DoneGuard` panic path.

## cfdb evidence

**Query 1: `lifecycle_driver` items**
```json
{"rows": [
  {"i.kind": "fn", "i.qname": "orchestrator_runtime::lifecycle_driver::emit_terminal_verdict"},
  {"i.kind": "fn", "i.qname": "orchestrator_runtime::lifecycle_driver::projector_task"},
  {"i.kind": "fn", "i.qname": "orchestrator_runtime::lifecycle_driver::cleanup_failed_brief"},
  ... (16 total items)
]}
```
Confirms `emit_terminal_verdict` and `projector_task` are the two terminal-path entry points.

**Query 2: `emit_done` items**
```json
{"rows": [{"i.kind": "fn", "i.qname": "agentry_role_runtime::emit_done"}]}
```
Confirms `emit_done` is a free function, not a trait method. Port purity analysis N/A for Tier-0a.

**Query 3: `DoneGuard` and `DoneToken` items**
```json
{"rows": [
  {"i.kind": "struct", "i.qname": "agentry_role_runtime::DoneGuard"},
  {"i.kind": "method", "i.qname": "agentry_role_runtime::DoneGuard::drop"},
  ...
]}
```
Confirms `DoneToken` does not exist yet. `DoneGuard::drop` is the bypass path Tier-0a cannot gate.

**Query 4: `lifecycle_ports` items**
```json
{"rows": [
  {"i.kind": "trait", "i.qname": "orchestrator_runtime::lifecycle_ports::EventSource"},
  {"i.kind": "trait", "i.qname": "orchestrator_runtime::lifecycle_ports::StateProjector"},
  ...
]}
```
Confirms only two ports exist. No trace-stream port. XLEN has no port to place the check behind.

**Query 5: `append_trace` and XLEN functions**
```json
{"rows": [{"i.kind": "fn", "i.qname": "orchestrator_infra::redis_io::append_trace"}]}
```
No `xlen` function exists in the codebase today. Tier-2 requires adding one to `orchestrator_infra::redis_io`.

## Spec-conflict cross-check

**Commands run:**
```bash
grep -rn "liveness|silent|XLEN|runner_silent|trace.*contract" specs/concepts/ --include="*.md" -l
grep -rn "liveness|XLEN|silent|trace.*invariant" specs/concepts/monitoring.md
grep -rn "liveness|silent|XLEN|emit_event|emit_done|runner.*contract" specs/concepts/runner.md
grep -rn "trace.*stream|liveness|empty.*trace|runner.*observ" specs/concepts/brief_lifecycle.md
grep -rn "composition root|FSM.*terminal|verdict.*emission" specs/concepts/
```

**Findings:**

- `specs/concepts/runner.md` — NO existing H2 on runner liveness, trace post-condition, or XLEN invariant. The only mention of `emit_done` is line 111 in a description of `classify_self_review_unapplied` purity. The RFC's proposed H2 (`## Runner liveness contract`) is a genuine gap.

- `specs/concepts/monitoring.md` — Defines a "liveness" concept (line 179) scoped to the Watchdog's `stuck=true` detection via the agent state SQLite store, NOT the trace stream XLEN. The monitoring spec's liveness is about wall-clock stall detection on running agents; the RFC's liveness is about the post-condition on terminal agents. These are doctrine-distinct: one is in-flight observation, the other is terminal-state verification. NO conflict.

- `specs/concepts/brief_lifecycle.md` — Mentions trace stream reads and FSM terminal transitions extensively but establishes NO invariant on `XLEN` at verdict time. The "silent drop" mentions (lines 113, 127, 382) are about FSM event handling, not runner trace output. NO conflict.

- `specs/concepts/brief_state_stream.md` (line 130-133) — Documents `emit_terminal_verdict`'s two call sites and the idempotency gate. Does NOT establish an observability post-condition. The RFC extends this surface correctly.

**VERDICT: NO CONFLICTS.** No existing spec H2 establishes a conflicting boundary for the RFC's proposed `## Runner liveness contract` in `specs/concepts/runner.md`.

## Verdict on the RFC

**ACCEPT WITH AMENDMENTS**

The clean architecture analysis supports Tier-2 as the implementation site. Two amendments required:

**Amendment 1 — Injection point.** Place the XLEN check inside `emit_terminal_verdict` (line 291 of `lifecycle_driver.rs`), not in `projector_task`. Rationale: `emit_terminal_verdict` already owns the idempotency gate (the `verdict_emitted` SETNX) and is called from BOTH terminal paths (`projector_task` AND `daemon::handle_brief`). Placing the check in `projector_task` only covers one of the two paths. The RFC does not address this split; it must.

**Amendment 2 — Redis I/O encapsulation.** Add `orchestrator_infra::redis_io::trace_xlen(conn, brief_id) -> Result<u64>` rather than inlining a raw `redis::cmd("XLEN")` in `lifecycle_driver`. The existing pattern (`append_trace`, `append_verdict` in `redis_io`) encapsulates raw Redis commands behind named functions. Consistency demands the same here.

## Open questions for r2

1. **Does `daemon::handle_brief`'s terminal path (the team-orchestration `Failed` disposition) need the XLEN check?** It calls `emit_terminal_verdict` directly — if Amendment 1 is accepted (check inside `emit_terminal_verdict`), this is automatically covered. If the check stays in `projector_task`, the team-orchestration path is a blind spot.

2. **Is `delete_trace_and_body` (line 524) a timing hazard for the XLEN check?** The cleanup helper DELs the `:trace` key after verdict emission. If the XLEN check runs after DEL, it will always see 0. The check must precede the `delete_trace_and_body` call, which already follows `emit_terminal_verdict`. Amendment 1's placement naturally satisfies this ordering.

3. **For the Rust-systems lens:** what is the interaction between `DoneGuard::drop` and a future `DoneToken`? If `DoneGuard` must hold a `DoneToken` to gate its internal `emit_done` call, it must receive one at construction (`DoneGuard::new(token)`) — which means the caller must have called `emit_event` before constructing `DoneGuard`. That inverts the current usage pattern where `DoneGuard` is constructed first at the top of `main`.
