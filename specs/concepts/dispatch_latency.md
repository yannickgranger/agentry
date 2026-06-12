# DispatchLatency

Structured per-step latency observability for the daemon's `handle_brief` dispatch hot path. The `DispatchLatency` surface records the wall-clock duration of each major async step inside `handle_brief`'s outer loop so operators can identify which step contributes the bulk of dispatch latency without resorting to ad-hoc `tracing::info!` instrumentation.

The observability surface is intentionally thin: one structured event per call site, emitted under a dedicated `dispatch_latency` tracing target so log-aggregation pipelines can filter for just these events without scraping every `info`-level log line.

## LatencyEvent

The structured event payload. Fields:

- `brief_id: BriefId` — identifies which brief the step belongs to; enables per-brief latency timelines in log aggregators.
- `step_name: &'static str` — the step label, one of `"compute_ready"`, `"partition_by_precondition"`, `"messages_by_role_from_trace"`, `"prepare_runs"`. Static lifetime avoids allocation on the hot path.
- `duration_micros: u64` — elapsed time from the step's `Instant::now()` capture to the `record_step` call, in microseconds. Saturates at `u64::MAX` if the step duration exceeds `u64::MAX` microseconds (~585 000 years); unreachable in practice given the brief budget ceiling.

Shape contract: the field names and types are stable across refactors. Log-aggregation queries that extract `duration_micros` may depend on the field being a plain integer (not a string).

#### record_step

`pub fn record_step(brief_id: &BriefId, step_name: &'static str, started_at: std::time::Instant)`

Emits exactly one `tracing::info!` event under the `dispatch_latency` target. The event carries three structured fields: `brief` (the `BriefId` display representation), `step` (the step label), and `duration_micros` (the elapsed duration in microseconds, saturating at `u64::MAX`). The message string is `"step latency"`.

The function returns `()`. Tracing-subscriber failures are silently dropped — the call is best-effort observability and MUST NOT propagate errors to the daemon hot path. The saturating cast (`u128 → u64`) is documented inside the function body.

#### SLA targets

Baseline SLA targets for the canonical call sites. These are the first-pass targets informed by the Redis slowlog upper bound (~35 ms) and the expectation that daemon-side code contributes negligible overhead relative to container spawn times:

- Intake → first spawn: ≤ 1 s p99 across the full `handle_brief` outer-loop first iteration.
- Per-step (any single `compute_ready` / `partition_by_precondition` / `messages_by_role_from_trace` / `prepare_runs`): ≤ 100 ms p99.

Violations of the per-step target signal regression in the dispatch hot path and warrant investigation before merge (slice A3 will correlate structured events from a redeployed daemon against these targets).

#### Required call sites

The canonical observability surface consists of exactly four `dispatch_latency::record_step` call sites in `crates/orchestrator-runtime/src/brief_execution_driver.rs::handle_brief`'s outer loop:

1. Around `compute_ready` — `step_name = "compute_ready"`.
2. Around `partition_by_precondition` — `step_name = "partition_by_precondition"`.
3. Around `messages_by_role_from_trace` — `step_name = "messages_by_role_from_trace"`.
4. Around `prepare_runs` — `step_name = "prepare_runs"`.

Each wrap follows the same three-line shape: `let _t = std::time::Instant::now()` immediately before the `.await`, and `dispatch_latency::record_step(...)` immediately after the existing `tracing::info!` that marks the step's return. The `scripts/arch-check.sh` fence (`==> require-dispatch-latency fence`) asserts a minimum of 4 occurrences of the literal `dispatch_latency::record_step` in brief_execution_driver.rs.

#### Distinct from

- `monitoring.md ## State` — that concept describes the SQLite agent-projection surface (per-agent state written by the `projector` module). `DispatchLatency` is per-step daemon latency on the dispatch hot path, not agent-state projection.
- `fsm_merge_rail.md` — that concept describes the forge-mirror rail for FSM state. `DispatchLatency` is internal timing of daemon steps, unrelated to forge HTTP or FSM state synchronization.
