# Watchdog / Reaper / Projector — Deep Study & Bug Post-Mortem

**Date:** 2026-06-21
**Trigger:** A €27.20 Mistral invoice for a "cheap model", current (post-previous-billing) — i.e. ongoing over-consumption, not arrears.
**Method:** Five independent read-only investigators (watchdog behaviour, reaper, projector/lifecycle, test coverage, architecture) + empirical reads of the live state-redis `agentry:watchdog:audit` stream and the `agents` SQLite table. All structural claims cite `file:line`.

---

## 1. Executive summary

- The spend is the **daemon watchdog** (`crates/orchestrator-runtime/src/watchdog.rs`), not the cheap-verifier tier (the `ac-verifier-mistral` role is orphaned from the live topology; the live verifier tier is gemini + grok). The watchdog ticks every 60 s and makes **one paid `mistral-small-2506` call per `status='running'` agent per tick**.
- **Empirical scale:** the `agents` table holds **332 `running` rows vs 9,202 `terminated`** (~3.5 % are zombies). The oldest zombie's `last_event_at` is **2026-05-28** — ~3 weeks stale, still being judged. The audit stream shows **~109 paid calls/min sustained** (10,000 calls over 91.6 min), **400/400 sampled were `tick_kind=cold` with `(no events visible to the watchdog yet)`** across 315 briefs.
- The cost is **call-count, not payload size.** Prior cost-reduction work (delta cursor, signal projection) shrank per-call *bytes* and is entirely bypassed by the cold-start path it was meant to feed. The instrumentation built to validate it measured bytes/tick, never calls/min.
- **The identity-mismatch hypothesis is FALSE** (an early reading, overturned by the empirical check). The watchdog's selected id is a *correct* agents-table row; it is simply a **zombie** (`reviewer-claude-agentry` on `brf_work_2028a`, `running`, frozen 2026-06-14). The real root cause is a **missing reconciliation**: an agent row leaves `running` only via a `terminated` trace event emitted from one place, and every other termination mode strands a permanent `running` row.
- **Test coverage verdict: BLOCK.** The "pays the model for nothing" regression is structurally uncatchable today — the LLM call is not behind a port, `judge_row`/`scan_evidence` have no test hatch, and the projector's state-transition tests were dropped in the inline-`cfg(test)` migration and never replaced.

---

## 2. What the components do

### 2.1 Watchdog — the spend (`watchdog.rs`)
A long-running daemon task (spawned only if `MISTRAL_API_KEY` is set — `brief_sequencer.rs:358`). Loop (`run`, `watchdog.rs:143-170`) ticks a `tokio::time::interval` at `tick_seconds=60` (`config.rs:261`) with `MissedTickBehavior::Delay` (`watchdog.rs:162`). Each tick (`tick`, `:172-207`) runs the single default selector `SELECT … FROM agents WHERE status='running'` (`:98`) and calls `judge_row` for **every** returned row (`:192`).

`judge_row` (`:209-341`) is the decision spine. A **paid** `call_judge` HTTPS POST fires unless one of three local short-circuits engages:
1. **silent path** — `raw_evidence.is_empty() && prior_state.is_some()` → `judge_silent_path`, no call (`:251-264`);
2. **poll-loop** — `poll_loop_verdict(raw_bodies)` returns `Some` for an advancing `ci_poll` window, no call (`:275-296`);
3. (degenerate) provider/transport error — but the POST has already been billed.

Output is capped at `SUMMARY_MAX_TOKENS=1024` (`:58`). Every `call_judge` writes one entry to the `agentry:watchdog:audit` ring (`WATCHDOG_AUDIT_MAXLEN=10_000`, `:51`).

### 2.2 Projector + `agents` table — the materialized view (`orchestrator-observe/`)
The projector (`projector.rs`) consumes brief trace streams and maintains the `agents` SQLite table (`state.rs:47-67`: `agent_id PK`, `brief_id`, `role_name`, `started_at`, `last_event_at`, `status TEXT DEFAULT 'running'`, `verdict`, `exit_code`; no `CHECK` constraint). `status` is **binary** — only `'running'` (set in `build_agent_row`, `projector.rs:303`) and `'terminated'` (set by `mark_terminated`, `state.rs:167`) are ever written; outcome lives in the separate `verdict` column.

Dispatch (`projector.rs:197-238`): only `EventKind::Event` reaches `project_payload`; `Message`/`Status`/`InfraBlocker`/**`Done`** all fall to `_ => update_last_event_at`. Within `project_payload`: `agent_event:"spawned"` → create row; `agent_event:"terminated"` → `mark_terminated`; anything else → bump `last_event_at`. **`mark_terminated` has exactly one caller: `projector.rs:229`.**

### 2.3 Reaper — briefs and containers, **never agent rows** (`reaper_ports.rs`, `reaper_redis.rs`)
Operates on the brief lifecycle FSM (`agentry:brief:*:state`) and containers (`podman kill` by `agentry.brief=` label). Clean hexagonal ports (`BriefInventory`, `ReaperSink`, `ContainerLiveness`) carrying only domain types — the **port-purity exemplar** of the subsystem. Verified three ways that it contains **zero** `mark_terminated` / `UPDATE agents` / `status=` writes: it never touches the `agents` table. Fail-closed liveness invariant (`reapable() == Gone` only; `Uncertain` never reaps — #1559) enforced at `reaper_ports.rs:237`; **must be preserved** by any fix.

### 2.4 `daemon_resume` — briefs, **never agent rows** (`daemon_resume.rs`)
On boot, walks non-terminal brief `:state` keys and either reattaches the projector_task or `mark_failed`s the *brief* (`:460`, writes `:state`+`:state_log`). It never imports `orchestrator_observe::state::State`; a brief it fails leaves its agent row `running`.

### 2.5 Spawner `finalize` — the sole `terminated` emitter (`spawner/event_loop.rs`)
The only producers of `agent_event:"terminated"` are `event_loop.rs:540` (finalize sync path) and `:605` (finalize detach path) — both require the spawner's in-process `Child` handle to be awaited. The agent's own runner never emits it; runners signal completion with `EventKind::Done`, which the projector **ignores** for termination.

---

## 3. The defect chain (root cause)

### RC-1 — Missing agent-row reconciliation (dominant)
A `running` row reaches `terminated` **only** through `spawner.finalize → terminated payload → projector.rs:229`. Every other end path strands a permanent zombie, because nothing reconciles the row on (a) brief reaching terminal, (b) container `Gone`, or (c) `last_event_at` staleness. Leak paths (each evidenced):
- **Spawn-time error** after `announce_spawn` (`provisioning.rs:185`) and before `finalize` — six `?`-returns (`spawner.rs:367-404`) leave a `running` row with no terminated event.
- **Recon-gate block** (`localpodman.rs:444`) emits `spawned` + `Done`; projector ignores `Done` → guaranteed zombie.
- **Lost detach task / redis hiccup** — `background_teardown`'s terminated append is fire-and-forget and swallows write errors (`event_loop.rs:617-624`); daemon exit before it runs loses the event.
- **Daemon restart mid-run** — resume fails the *brief* but never the agent row; the spawner that held the `Child` is gone.
- **Reaper / watchdog / CLI kill** — all `podman kill` only; none emit a terminated event (`reaper_redis.rs:645`, `watchdog.rs:1427`, `cli_abort.rs:247`). (Kills *do* reconcile when the spawner is still alive to observe the container EOF and reach `finalize` — which narrows, but does not close, the zombie class.)
- **prune/srem race** — a brief can go terminal and be `srem`'d from the projector's polling set while its row is still `running`; a late terminated event then lands on a stream the projector no longer reads → **permanent loss** (compounds the detach case). Trace trim-on-terminal (`XLEN→1`) corroborates.

**Empirical confirmation:** 332 zombie rows; role-skewed leak — `intent-indexer-agentry` 108, `ci-watcher-agentry` 66, `reviewer-claude-agentry` 51, `coder-claude-agentry` 41. The 2026-05-28 oldest zombie predates multiple redeploys, i.e. every daemon restart since has been minting permanent zombies.

### RC-2 — The paid call is not gated on local facts
The cold-start branch pays even with empty evidence: `raw_evidence.is_empty()` is true but `prior_state` is `None`, so the silent-path guard (`:252`) is skipped and execution falls through to `call_judge` (`:296-309`) with the prompt literally saying `(no events visible to the watchdog yet)` (`:1059`). Why a zombie yields empty evidence: the cold scan does `XREVRANGE COUNT 50` over the **brief-shared** trace and filters by `agent_id` (`:573`); the newest 50 events belong to whatever agent ran most recently on that brief, so a zombie whose own (old) events sit beyond the window matches **zero** — empty evidence, paid anyway. This is liveness/identity resolution outsourced to a paid model: pure local facts answerable without I/O.

### RC-3 — Self-perpetuating cold-start
`persist_progress_state` early-returns when evidence is empty (`:459-461`), so no state is ever written for an evidence-less agent → `prior_state` stays `None` → `tick_kind` is permanently `cold` (`:958-962`) → the silent-path skip can never engage → it pays **every tick, forever**. RC-2 + RC-3 alone make even a *single* zombie pay every 60 s; RC-1 multiplies it ~330×.

### The identity tension — resolved
An early reading attributed the empty evidence to an *identity-representation mismatch* (selector id ≠ trace `agent` field). The empirical check refutes it: selector id ≡ trace id (both the per-attempt `agt_<uuidv7>` from `mint_permit`, `permit.rs:114`), and the judged id is a real row. The mismatch was a *symptom* of RC-1 + RC-2 (a zombie whose events fall outside the brief-scoped cold window), not a cause. Recording this correction is deliberate: the divergent fifth-lens reading was wrong, and the cheap empirical query was what settled it — keep the query, distrust the plausible-but-unverified narrative.

---

## 4. Likely problems / latent issues (catalogue)

| # | Issue | Evidence | Effect |
|---|---|---|---|
| L1 | Header cost model assumes "5 agents ≈ 300 calls/hr"; reality ~109-332 rows/tick | `watchdog.rs:11-12` vs table count | ~20× under-modelled; nobody alarmed |
| L2 | `SUMMARY_MAX_TOKENS=1024` is 2.5× the stated ~400-token need | `watchdog.rs:56-58` | inflates output billing on every call |
| L3 | `DEFAULT_EVIDENCE_CAP=200` is dead — stored, never read | `watchdog.rs:35,104` vs `evidence_cap_for` | dead config, misleads tuning |
| L4 | Malformed judge JSON → error after the paid POST, no state persisted | `watchdog.rs:308,1031-1116` | a flaky-JSON agent pays forever, zero progress |
| L5 | Empty `summary` from a valid response → next tick computes `cold` → re-pays | `watchdog.rs:958,1100-1109` | second cold-start trap, independent of RC-1 |
| L6 | `tick` is fully sequential, 30 s timeout each; 332 rows × serial ≫ 60 s | `watchdog.rs:150-151,188-199,162` | cannot shed load, only lag; hammers Mistral continuously |
| L7 | Kill targets the *judged* id's container; a zombie has none, the real runaway has a *different* live id | `watchdog.rs:1422-1428` | enforcement teeth aimed at the wrong id |
| L8 | `REAPER_AGENT_ID="wall-clock-reaper"` written as an `agent` field | `reaper_ports.rs:62`, `reaper_redis.rs:636`, `projector.rs:203` | phantom identity the table wasn't designed to hold |
| L9 | `upsert_agent` always writes `status='running'`; a replayed `spawned` resurrects a terminated row | `state.rs:93-118` | correctness landmine under at-least-once redelivery |
| L10 | Reattach completes only the in-flight role; killed-not-exited containers never emit terminated | `daemon_resume.rs:371-386` | compounds zombies on the reattach path |
| L11 | `ci-watcher` (long-poll) and `intent-indexer` dominate the leak | role breakdown | these roles' end paths most often bypass `finalize` |

---

## 5. Test coverage assessment

**Verdict: BLOCK.** All three root causes correspond to untested paths, and the regression class is structurally uncatchable.

**Well covered (high quality):** the watchdog's *pure helpers* — `project_event_to_signal`, `poll_loop_verdict`, `trailing_refusal_tool`, `watchdog_stuck_count_after_update` (peer crate `tests/groups/projector_watchdog/watchdog.rs`); the reaper tier (faithful `MockInventory`/`MockSink`, env-injected real-redis terminal-state test, no bare sleep, no hardcoded conn strings); `state.rs` `mark_terminated` in isolation.

**The three gaps:**
- **A** — no test asserts **zero model calls** when evidence is empty and `prior_state` is `None` (RC-2/RC-3).
- **B** — no test asserts a `running` row reaches terminal when the agent ends **without** a `terminated` event (RC-1).
- **C** — no test drives `scan_evidence` with a multi-agent brief trace and checks the filter/window behaviour.

**Anti-patterns:**
- Projector `project_payload` tests (`project_spawn_then_terminate_roundtrips_to_state`, …) were **dropped in the inline-`cfg(test)` ban migration and never replaced** — the peer file is a stub (`projector.rs:1-15`). Doctrine violation.
- `call_judge` takes a raw `reqwest::Client` — **no `ProgressJudge` port**, so the call count/decision has no test surface without a mock HTTP server. This is the structural reason "pays for nothing" can't be caught by a unit test.
- The only real-redis projection test is `#[ignore]`d → a **vacuous pass** under CI (contrast the reaper sister test, deliberately not ignored).
- `MockInventory::container_liveness` defaults to `Alive` → a test that forgets to set a dead container silently skips the orphan path (latent false-negative).

---

## 6. Architecture correctness

- **SRP / the inversion.** `judge_row` conflates three concerns — (i) identity resolution, (ii) liveness, (iii) progress judgment — and only (iii) needs an LLM. Paying Mistral to confirm the *absence* of evidence (i/ii — pure local facts) is a dependency inversion. Correct shape: a pure `gate_judgment(evidence) -> { Skip(Reason) | Delegate(evidence) }`; only `Delegate` reaches the model port. `poll_loop_verdict` is already a partial instance of this gate — generalise it.
- **Missing port.** The reaper's I/O is cleanly ported; the watchdog's LLM call is not — `reqwest::Client` leaks through `run → tick → judge_row → call_judge`. Extract `trait ProgressJudge { async fn judge(...) -> JudgeOutput }` with a `MistralProgressJudge` adapter; `JudgeOutput` is already a clean domain type (`watchdog.rs:133`). This restores unit-testability of the gating decision.
- **Missing domain concept / DDD.** "the set of trace events belonging to agent X on brief B" is an unnamed concept (`AgentSession`), inlined and duplicated at `watchdog.rs:573` and `:636`, not shared with the projector's own read at `projector.rs:181`. Make it one resolver in `orchestrator-observe`. No `AgentId` newtype enforces the `agt_` invariant or type-equates the two layers.
- **Ownership of liveness truth is ambiguous.** Projector owns `agents.status`, reaper owns `BriefState`, watchdog *reads `agents.status` as ground truth* — but that projection has no guaranteed reconciliation for all termination modes. Either the reaper must emit a synthetic agent-targeted `terminated` event when it reaps (so the projector's single `mark_terminated` path closes all rows uniformly), or a reconciler must own closing rows from brief-terminal / staleness. One owner, not three.
- **Complexity walls (fix-readiness).** `judge_row` is at cognitive **12/15** — a fix *added* here breaches the wall. Required order: (1) behaviour-neutral extract `matches_agent` predicate from `scan_evidence`; (2) extract `determine_judgment(...) -> JudgmentDecision` enum from `judge_row:251-309`; (3) only then add the local liveness/empty gate; (4) port `call_judge` behind `ProgressJudge`. No medium+ unwraps found (clean).

---

## 7. Bug post-mortem

**Root cause (one line):** An agent row leaves `status='running'` only via a `terminated` trace event emitted by the spawner's `finalize`; every other termination mode strands a permanent `running` zombie, and the watchdog pays an LLM call per zombie per 60 s tick — with no local gate to stop paying for empty evidence.

**What happened.** Over weeks, agents that ended by any path bypassing `finalize` (daemon restarts, reaper/watchdog kills, spawn-time errors, recon-blocks, lost detach tasks) accumulated as `running` rows — 332 by 2026-06-21, oldest from 2026-05-28. The watchdog selector returns all of them every tick. For each, the cold-start scan grabs the brief's newest 50 events (belonging to other/later agents on the shared brief stream), filters them out by agent id, finds empty evidence, fails to engage the silent-path skip (no prior state), and pays `mistral-small` to "judge" nothing — continuously, because a sequential 332-row sweep never finishes inside a 60 s tick. ≈ €27.20 of empty calls.

**Contributing factors.**
1. Termination is a single-producer, single-path mechanism with no backstop (RC-1).
2. The paid call isn't gated on local facts (RC-2); the cold-start short-circuit is unreachable for evidence-less agents (RC-3).
3. Prior cost work optimised payload *size*, and the instrumentation (`agentry:watchdog:audit`) was built to answer "are bytes/tick dropping?" — never "how many calls/min?". It answered the wrong question and confirmed success.
4. No test surface for the call decision (no LLM port), so the regression could only ever surface as a vendor invoice.

**Why it wasn't caught.** The header cost model under-estimated by ~20×; the delta/projection mitigations made the cold path *look* optimised while never executing in production; the projector's state-transition tests were deleted in a migration and not replaced; and the one signal that would have screamed — call count — was never measured.

**Prevention (structural, not process).**
- A reconciler that closes `running` rows on brief-terminal / container-`Gone` / `last_event_at` staleness (`last_event_at` already advances on every trace event and is the ready-made signal; guard long-poll roles with the existing poll-loop logic). Preserve the #1559 fail-closed invariant — prefer the brief-terminal/staleness signals, which need no container probe.
- A `ProgressJudge` port + a unit test asserting **zero `judge` calls** when evidence is empty or unmatched (the incident regression).
- A test asserting a `running` row is reconciled to terminal when its agent ends without a `terminated` event.
- An audit/alert on `count(agents WHERE status='running')` and on watchdog **calls/min** — the metric that was missing.

**Fix shape (sequenced, behaviour-neutral extractions first).** Per §6: extract `matches_agent`, extract `determine_judgment`, add the local empty/liveness gate, port `call_judge`; independently, give the reaper/projector a single reconciliation path that closes rows for all termination modes. Captain-direct, feature branch → PR vs `develop`, tests red→green before any landing. Daemon binary changes → `redeploy_required` (this is monitoring code, **not** IaC — normal `just redeploy` applies after merge).

---

## 8. Open questions / to verify

1. **Why do `intent-indexer` (108) and `ci-watcher` (66) dominate the leak?** Likely their end paths most often bypass `finalize` (indexers may complete via a non-spawner path; ci-watchers are long-poll and frequently killed). Trace one of each from spawn to its last event to confirm the exact bypass.
2. **The prune/srem + late-terminated permanent-loss race** (RC-1 last bullet) is reasoned from code, not reproduced — worth a targeted test.
3. **One-time cleanup:** the 332 existing zombies will keep being paid for until reconciled; a backfill (`UPDATE agents SET status='terminated' WHERE status='running' AND last_event_at < now-threshold`) should accompany the fix, gated on the same staleness rule.
4. **Mistral surface area:** the `ac-verifier-mistral` role JSON and the watchdog's `mistral-small` defaults remain in-tree though the live verifier tier is gemini+grok — decide whether the watchdog judge model is intentionally Mistral or should move to the same cheap tier.
