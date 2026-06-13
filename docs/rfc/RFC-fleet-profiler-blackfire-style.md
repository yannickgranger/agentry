# RFC — A Blackfire-style profiler for the fleet: per-brief dispatch→finality wall-clock and per-role phase call-tree

> Status: **DRAFT — Captain-authored, NOT council-ratified.** Grounded
> against develop HEAD `8d5bfc08` and a read-only measurement of the live
> state redis (592 dispatch-stream entries, 303 terminal work briefs).
> Seeds a future agent-team council (the spec-first ownership decision in §3
> is the contested item the council must ratify). The read-side prototype
> (`scripts/profile_briefs.py`) ships WITH this RFC as the precursor that
> proves the data; the durable projection + Rust productization (§5) are
> the slices the council sequences. Author: Captain. 2026-06-14.
>
> **Anti-split-brain headline (§3):** this is **REUSE + EXTEND of the
> existing `trace-query` / `TraceMetric` / `trace-rollup-cli` pipeline**, NOT
> a new parallel profiler. `DispatchLatency` (daemon hot-path µs timing) and
> `TraceMetric` (per-brief folded trace evidence) already own adjacent
> surfaces; the profiler adds two derived measurements to that pipeline and
> builds the already-specced-but-absent `trace-rollup-cli`.

## 0. One-paragraph statement

We can already answer *how often* briefs ship (`shipped_rate.py`) and *why*
they fail (`failure_ledger.py`), but not *where the wall-clock goes* between
dispatch and finality. A Blackfire-style profiler answers the third question:
for each brief, the end-to-end dispatch→finality duration, decomposed into a
per-role call-tree (coder / formatter / verifier band / reviewer-claude /
shipper / ci-watcher), aggregated across the fleet into a distribution. The
data to compute this **already exists** in three durable redis surfaces; a
read-only prototype reconstructs it today. This RFC makes the measurement
**cheap, durable, and trustworthy** by (a) projecting a compact per-role span
ledger from the authoritative trace, (b) folding it into the existing
`TraceMetric`, and (c) building the already-specced `trace-rollup-cli` as the
fleet-aggregate read surface.

## 1. What we can measure today (the grounding evaluation)

Three durable surfaces, joined on brief id, are sufficient for a black-box
profile **without any code change**:

| Surface | Key | Contributes |
|---|---|---|
| Dispatch stream | `agentry:briefs` (stream) | `submitted_at` = dispatch instant; topology; kind |
| Terminal state | `agentry:brief:<id>:state` | `at` = finality instant; verdict; failure reason |
| Per-role trace | `agentry:brief:<id>:trace` (stream) | `agent_event:"spawned"` + `role_name` + `started_at` = phase spine |
| Delivery tail | `agentry:delivery:<id>:attempts` (list) | rework rounds; ci-poll iterations; merge attempt |

`dispatch→finality = state.at − submitted_at`, joinable for **301/303** work
briefs (the 2 misses predate the dispatch stream).

**Measured cycle time (clean, replay-excluded — see §2):**

| Verdict | n | p50 | p90 | p99 | max |
|---|---|---|---|---|---|
| shipped | 120 | **24.7m** | 74.8m | 157m | 442m |
| failed | 134 | 20.6m | 83.8m | 441m | 684m |
| failed:acceptance_failed (dominant) | 86 | 20.4m | 58.1m | 124m | 206m |
| failed:daemon_error (tail outlier) | 4 | **274m** | 624m | — | 684m |

**Measured per-role call-tree (136 shipped briefs, spawn→next-spawn):**

| Phase (role) | p50 | p90 | share of pipeline |
|---|---|---|---|
| coder-claude (recon+write) | 9.3m | 20.1m | **51%** |
| reviewer-claude | 5.0m | 25.3m | **27%** |
| ci-watcher (CI poll) | 2.5m | 4.2m | 14% |
| formatter | 65s | 80s | 6% |
| verifier band (gemini/grok/mechanical/behavior-anchor) | ~0–18s each | 2.9m | ~2% |
| shipper | 10s | — | 1% |

**Coder + reviewer-claude = 78% of wall-clock**; the long tail (reviewer-claude
p90 25m) is where rework rounds compound.

## 2. The three gaps that force the shape

A read-only prototype is enough to *measure*, but three properties make it
unfit to be the durable profiler — each maps to a slice in §5.

**G1 — `submitted_at` is contaminated (data trust).** ~15% of briefs (45/301)
carry a **replayed/synthetic round-minute** `submitted_at` (e.g. the
`1786_complexity_w2_r4..r8` batch, `1379_rev_adopt_v1..v5`) that postdates
their real terminal — back-filled into `agentry:briefs`, producing negative
durations. A trustworthy profiler must either detect-and-exclude these (the
prototype does: it flags negatives) or anchor dispatch on a tamper-evident
signal (UUIDv7-embedded ms for `brf_<uuid>` ids; the redis stream-entry ms
otherwise).

**G2 — the parallel verifier band can't be split by spawn→next-spawn
(measurement fidelity).** gemini / grok / reviewer-mechanical /
behavior-anchor spawn within milliseconds of each other, so the
spawn→next-spawn diff reads ~0s for the overlapped roles. The serial spine
(coder, reviewer-claude, ci-watcher) is measured accurately; the band's
internal split is not. Precise attribution needs **spawn→done pairs per
`agent_id`**, not spawn→next-spawn. The markers for this already exist in the
trace (`agent_event` carries `agent_id`); the prototype simply doesn't consume
the `terminated`/done side.

**G3 — reconstruction is expensive and the cheapest path is fragile (cost +
durability).** Today the per-role timeline is reconstructed by re-parsing the
full 500–850-entry raw agent transcript per brief — O(transcript), and only
while the trace survives. The trace **is** authoritative and durable
(`brief_state_stream.md` INV-brief_state_stream-derived-projection: "the trace
stream is the authoritative event log … the state stream may be evicted
without losing brief history"), and empirically **90% of terminal briefs
retain it** (only intake-rejected/never-spawned briefs trim to `XLEN 1`). But
re-folding the transcript on every query is wasteful, and the per-brief
`:trace` is subject to retention eviction. The fix is the same pattern the
state stream already uses: project a **compact derived span ledger** from the
authoritative trace, once, at the point the events arrive.

## 3. Anti-split-brain ownership map (the core — for council ratification)

Per spec-first discipline, the profiler concept is traced to its owning
contexts before any CREATE. Three adjacent concepts already exist:

- **`dispatch_latency.md ## DispatchLatency`** — per-STEP latency *inside* the
  daemon's `handle_brief` hot path (`compute_ready`, `partition_by_precondition`,
  `messages_by_role_from_trace`, `prepare_runs`), microsecond scale, SLA
  "intake→first spawn ≤1s p99". This is the *scheduler's* internal overhead,
  **not** the brief's end-to-end lifecycle. **DISTINCT FROM** the profiler:
  the profiler measures wall-clock *between* daemon steps (container spawn +
  agent runtime), which DispatchLatency explicitly excludes ("daemon-side code
  contributes negligible overhead relative to container spawn times").

- **`trace_metric.md ## TraceMetric`** — *one brief's folded trace evidence*,
  produced by `crates/trace-query`'s `aggregate(brief_id, …)`, which already
  XRANGEs `agentry:brief:<id>:trace`. It already carries a `wall_seconds`
  field — but defined as the *coder transcript* first→last span, NOT
  dispatch→finality, and with NO per-role breakdown. Its field set is
  explicitly **"fixed and additive-only"** with `#[serde(default)]`. **This is
  the owning context to EXTEND.**

- **`monitoring.md ## State`** — the SQLite per-agent projection. Adjacent
  (per-agent state) but not lifecycle timing. Not the owner.

**The dispatch→finality wall-clock itself** (submitted_at→state.at) is owned by
no concept today — `TraceMetric.wall_seconds` is the coder span only, and the
dispatch stream (`agentry:briefs`) is referenced by `orchestration` /
`briefing` / `brief_lifecycle` but none folds it into a per-brief duration.

**Split-brain test** ("is there already a canonical folder of this concept?
two folders = one future bug"): there IS exactly one per-brief trace folder —
`trace-query`/`TraceMetric`. Building a second Rust folder would split-brain
it. Therefore:

| Need | Decision | Rationale |
|---|---|---|
| Per-brief trace folding | **REUSE** `trace-query::aggregate` | already the sole folder of `:trace` |
| Per-role phase spans | **EXTEND** `TraceMetric` (additive fields) | additive-only is the spec's stated contract |
| True dispatch→finality wall | **EXTEND** `TraceMetric` (join dispatch stream) | distinguish from coder `wall_seconds` |
| Durable span ledger at event time | **CREATE** a derived projection (sibling to the state projection) | the authoritative-trace projection pattern already exists in `brief_state_stream` |
| Fleet-aggregate read surface | **REUSE/BUILD** `trace-rollup-cli` | specced as a day-one TraceMetric consumer but **absent on disk** today |

## 4. Decision

Build the profiler as **two derived measurements added to the existing
trace-metric pipeline**, plus the durable projection that makes them cheap:

1. A compact **per-role span ledger** (`role`, `started_at`, `ended_at`,
   `outcome`) projected from the authoritative trace by the same
   spawn/done events the watchdog already reads — written once, durable,
   eviction-independent, O(roles) to read.
2. **`TraceMetric` gains additive fields**: the dispatch→finality wall
   (dispatch-stream-joined) and the per-role span set.
3. **`trace-rollup-cli` is built** (it is already specced as a TraceMetric
   consumer) as the fleet-aggregate read surface — the Rust successor to the
   `scripts/profile_briefs.py` prototype: distributions, percentiles,
   per-role call-tree, recency segmentation, the data-quality (G1) report.

`DispatchLatency` is untouched and remains the daemon-hot-path concept;
the profiler's "Distinct from" callout names it.

## 5. Architecture — the slices

- **S0 — read-side prototype (LANDS WITH THIS RFC).**
  `scripts/profile_briefs.py` (`wall` + `phases` subcommands), sibling to
  `shipped_rate.py` / `failure_ledger.py`. Proves the data, surfaces G1/G2
  honestly, and is the executable spec for `trace-rollup-cli`. Python, read-only,
  env-injected connection. Throwaway-able once S3 lands.

- **S1 — per-role span ledger (durable projection).** A derived projection
  keyed `agentry:brief:<id>:phases` (list of `{role, started_at, ended_at,
  outcome}`), written from `agent_event` spawn/done pairs. Doctrinally a
  sibling of the state projection (`brief_state_stream` — authoritative trace
  in, derived projection out); closes **G2** (spawn→done pairs) and **G3**
  (cheap + eviction-independent). The owning spec section is the council's call
  (extend `trace_metric.md` vs a new `## RolePhaseSpan` heading).

- **S2 — `TraceMetric` additive fields.** `dispatch_to_finality_seconds`
  (dispatch-stream-joined, with the G1 replay guard) + the per-role span set,
  folded by `trace-query::aggregate`. Additive + `#[serde(default)]` per the
  existing contract — no consumer breakage.

- **S3 — `trace-rollup-cli`.** The fleet-aggregate binary (already specced as a
  day-one TraceMetric consumer; absent on disk). Subsumes the S0 prototype:
  verdict/topology/reason breakdowns, percentiles, per-role call-tree, recency
  windows, histogram, G1 report. CSV out for downstream.

- **S4 — dashboard view (deferred).** The TraceMetric dashboard view (#238)
  renders the call-tree per brief + the fleet distribution. Out of scope for
  the first cut; named so the bounded context is visible.

## 6. Sequencing

S0 is independent and lands now (read-only, no daemon coupling). S1 is the
bottleneck — it is daemon-side (writes a projection in the lifecycle path) and
needs its owning spec section ratified first (per the RFC→spec→code pipeline:
specs pre-exist slices). S2 depends on S1 (folds what S1 projects). S3 depends
on S2 but can prototype against the S0 reconstruction in the interim. S4 last.

## 7. Validation

- S0: the two prototype subcommands reproduce the §1 tables against live redis
  (done — this is how §1 was measured).
- S1: a replay test drives a brief's spawn/done events through the projector
  and asserts the `:phases` ledger reconstructs the same per-role spans the S0
  transcript-fold produces (cross-check the cheap path against the authoritative
  path).
- S2: contract test — an older-shape `TraceMetric` consumer deserialises a
  newer payload by zero-filling (the additive-only invariant).
- S3: golden-output test on a captured redis snapshot.

## 8. What this RFC does NOT do

- Does NOT touch `DispatchLatency` (daemon hot-path µs timing — different
  concept, §3).
- Does NOT change brief budget/wall-clock enforcement — it *measures*, it does
  not gate. (The measured distribution may later *inform* the t-shirt presets
  of #1766, but that is a separate decision.)
- Does NOT add token/cost accounting — wall-clock only. Cost profiling is a
  possible later axis (the `watchdog:audit` stream already carries per-tick
  token estimates) but is out of scope.
- Does NOT block dispatch on profiling — the projection is best-effort, like
  the state projection and `DispatchLatency::record_step`.

## 9. Alternatives considered

- **A new standalone profiler crate / parallel redis surface.** Rejected —
  split-brains the sole per-brief trace folder (`trace-query`/`TraceMetric`),
  §3.
- **Keep it as the Python read-side tool only.** Viable as the precursor (S0),
  but G3 (O(transcript) reconstruction, eviction exposure) makes it unfit as the
  durable answer; it cannot feed the dashboard view cleanly.
- **Extend `DispatchLatency` to cover the whole lifecycle.** Rejected — its
  bounded context is explicitly the daemon hot path and excludes container/agent
  time; widening it would blur the boundary its "Distinct from" callout draws.
- **Parse `/transcripts/<id>.jsonl` for phase boundaries.** Rejected — the
  redis trace `agent_event` markers are the structured, role-labelled source;
  the transcript is unstructured prose. (`TraceMetric.wall_seconds` already uses
  the transcript for a coarse coder span; the profiler uses the trace for role
  spans.)

## 10. Open questions (for council / operator)

1. **Ownership of S1's span ledger**: extend `trace_metric.md` with a
   `## RolePhaseSpan` heading, or a new sibling concept doc? (The split-brain
   test says same producer = same context → extend; council confirms.)
2. **G1 dispatch-time canon**: is the durable fix "detect-and-exclude replayed
   `submitted_at`" or "anchor dispatch on UUIDv7/stream-ms"? The latter needs a
   ruling on whether named (`brf_work_*`) briefs get a tamper-evident dispatch
   stamp at submit.
3. **Should the measured cycle-time distribution feed the #1766 t-shirt budget
   presets** automatically, or stay advisory? (Out of scope here; flagged
   because the data is the input that work wants.)
4. **Retention**: does the `:phases` projection need its own retention policy,
   or does it inherit the state-stream's eviction-tolerant posture (rebuildable
   from the trace while the trace survives)?
