# Monitoring

The bounded context that owns *observation of the running fleet*. While
`execution` runs work and `outcome` records the verdict, `monitoring` keeps
a queryable shadow of which agents are alive, what they are doing right now,
and which cohorts they belong to. The shadow is a SQLite store materialized
by a projector task that consumes brief trace streams and folds spawn,
heartbeat, and termination events into typed rows. Monitoring is the
customer of `execution`'s trace stream and `briefing`'s `cohort_labels`; it
is the supplier of fleet state to dashboards, watchdogs, and selectors that
address subsets of the fleet by cohort.

**Implementing modules.** The Watchdog tick + escalation surface lives
at `crates/orchestrator-runtime/src/watchdog.rs`. The transcript parser
(`TranscriptEvent`, `TranscriptSummary`, `LastToolCall`, `ToolUse`,
`ToolResult`) lives at `crates/orchestrator-infra/src/transcript.rs` —
pure, no I/O, callers supply the JSONL string and `TranscriptTimes`.

**Published Language (Context Map).** The `orchestrator-dashboard/`
crate (`AppState`, `AppError`, `BriefsState`, `RoleForm`, `TeamForm`,
`ProjectForm`, `DashboardStore`) is a **conformist consumer** of this
context — it reads the SQLite agent index, the transcript parser
output, and the brief state stream verbatim through their existing
shapes; it does not own a translation layer and does not negotiate
upstream changes. The dashboard's request handlers project monitoring
data into HTML / SSE responses without re-interpretation.

**Rolling shipped-rate.** The dashboard charts the fleet's rolling
shipped-rate — the share of recent terminal **work** briefs that
shipped. The metric's invariants: bookkeeping briefs are excluded via
the single `BriefId` bookkeeping resolver (never a re-derived id-prefix
match); briefs order chronologically by their terminal timestamp; the
rolling window is the last 10 terminal work briefs — the same gauge the
operator's shipped-rate report uses (one definition, two surfaces); the
cumulative all-time rate may be shown alongside as context, never in
place of the rolling figure. The chart is a server-rendered projection
of the same brief state records the Recent-briefs panel consumes — no
new store, no new stream.

## State

The agent-state SQLite store. Owns the schema (the `agents` table joined
to `cohort_labels` on agent id) and the operations that maintain it:
upsert on spawn, update on heartbeat, mark-terminated on the agent's
final verdict, attach cohort labels. State also exposes a read-only
`query` escape hatch — any SQL whose first whitespace-trimmed token isn't
`SELECT` or `WITH` is rejected — so future monitoring layers can express
selectors as arbitrary SQL without the store handing out write access.
The store is opened once at daemon startup (path driven by `cfg.state.path`,
overridable via `AGENTRY_STATE__PATH`, defaulting under `$HOME/.config/agentry/`) and
shared across the daemon by Arc.

The store is also exposed via the `orchestrator agents` CLI for ad-hoc
operator queries (`agents list`, `agents query <sql>`); the same
SELECT/WITH guard applies to CLI passthru.

## AgentRow

The materialized record for one agent: id, brief id, role name, optional
project slug, started-at and last-event-at timestamps, status (`running`
or `terminated`), optional verdict and exit code, and the list of cohort
labels propagated from the brief that spawned the agent. AgentRow is the
unit returned by typed reads against the store; the rows fall out of the
projector folding `agent_event=spawned` and `agent_event=terminated`
events emitted by the spawner around the container's lifecycle. Watchdog
and diagnostic LLM layers in subsequent briefs read AgentRow snapshots
to decide whether an agent looks stuck and what to do about it.

## Selector

A named read-only SQL query against the agent index. The watchdog tick
iterates registered Selectors; each row in a Selector's result becomes
one diagnostic LLM call and one Status event. Selectors are how
monitoring addresses "which agents to look at" without coupling to
brief, cohort, or squad shape — any subset expressible as SQL against
`agents` and `cohort_labels` is reachable. v1 ships a single hardcoded
Selector (`all_running`); persisted-Selector storage is a later brief.
The Selector's `sql` string flows through `State::query`'s SELECT/WITH
guard, so write access is structurally impossible from this path.

## Watchdog

The long-running task that consumes the agent index through registered
Selectors, diagnoses each selected agent via an external LLM probe
(the diagnostic LLM, Mistral small by default), and emits one typed
Status event per agent per tick. The Watchdog runs alongside the
projector inside the daemon. Without a `MISTRAL_API_KEY` in the daemon
environment, the daemon does not spawn the Watchdog at all — diagnostics
are an optional augmentation, never a hard requirement for brief
execution. The key comes from `MISTRAL_API_KEY` in the daemon env. Tick
cadence, judge endpoint (default `api.mistral.ai`), and judge model name
(default `mistral-small-2506`) are env-overridable via
`AGENTRY_WATCHDOG__TICK_SECONDS`, `AGENTRY_WATCHDOG__JUDGE_API_URL`,
`AGENTRY_WATCHDOG__JUDGE_MODEL`. Per-agent failures (judge LLM HTTP,
malformed JSON, evidence-scan errors) are logged and skipped — the
Watchdog never crashes the daemon nor blocks brief execution.

Beyond observation, the Watchdog escalates: after `stuck_threshold`
consecutive `stuck=true` Status verdicts on the same agent (default 3,
overridable via `AGENTRY_WATCHDOG__STUCK_THRESHOLD`), it XADDs a
`watchdog_kill` annotation event to the agent's brief trace stream and
issues `podman kill` against the agent's container. The spawner's
stdout reader then sees EOF without a Done event, and its
`compute_verdict` fall-through emits a Failed verdict naturally; the
daemon's team-failure path preserves the workspace for audit. The
counter resets when an `ok=true` verdict arrives, so a transient stall
followed by recovery does not escalate. Counters live in memory only;
daemon restart resets them and the next tick begins fresh.

Kill escalation is also gated on the *distinct-payload count* of the
recent evidence tail. If `stuck_threshold` consecutive `stuck=true`
verdicts arrive but the tail consists of fewer than
`distinct_payload_threshold` (default 2, env-overridable via
`AGENTRY_WATCHDOG__DISTINCT_PAYLOAD_THRESHOLD`) distinct payload
bodies, the Watchdog logs at debug and skips the kill. This
defends against false positives on legitimate long-poll-loop
agents (e.g. ci-watcher) whose tail is the same payload repeating
but whose work is healthy. The consecutive-stuck counter still
increments, so an agent that subsequently emits variety while
remaining stuck does escalate correctly.

Poll-loop liveness — the verdict itself must be honest, not just the
kill gated. A role whose contract is wait-on-external-state (the
ci-watcher polling CI, any future poller) emits monotonic progress
events (e.g. `ci_poll` records with an advancing `iteration` counter
and an unchanged external `state: pending`). Pending IS such a role's
duty cycle: CI on this forge routinely takes 5–10 minutes under queue
contention, so dozens of identical-looking poll events are health, not
hang. The stuck judgment must treat advancing poll-iteration progress
as liveness and not emit `stuck:true` for an agent whose only "symptom"
is that the external system has not concluded yet — a false `stuck`
verdict is noise today (only the distinct-payload gate stands between
it and a kill) and a latent landmine for any future consumer of Status
verdicts. WHY: brf_work_1863_frame_anchor_existence_v1 — the watchdog
judged a healthy ci-watcher stuck at 24 pending iterations ("CI state
remains pending for 24 iterations") while the watcher went on to a
successful merge at iteration 54; the verdict played no causal role in
that brief's death (the duplicate-walk defect did, #1920) but the noise
mis-directed the first RCA (#1898, rescoped). Realizing slice: #1898 —
either the judge prompt/projection teaches the poll-loop shape, or
poll-loop roles get a per-role stuck threshold sized to the external
system's real latency; the distinct-payload kill gate stays as the
backstop either way.

Per-tick payload is delta-only after the first judgment for each
agent. The first tick (cold start) ships the most recent `DEFAULT_COLD_CAP`
trace events to the diagnostic LLM; every subsequent tick ships only events
strictly newer than the prior cursor plus the prior rolling summary. This
avoids the structural waste of re-sending an overlapping ~50K-token window
every minute when only 1-3 bytes of trace state are new. Silent agents (state
exists, zero new events since cursor) skip the diagnostic LLM call entirely; the
wall-clock reaper catches truly-hung silent agents at the daemon's
`default_budget_secs`. EXCEPTION — refusal-aware silence: when the last
substantive (non-`Status`) event at the cursor is a `tool_refused`, the
silent path is forbidden. Per `runner.md`, a scope-violation refusal kills
the child inline, so post-refusal silence is not a healthy long-poll — it
is a child that was told to die and has not died. The Watchdog judges that
window stuck (`ok:false, stuck:true`, reason naming the trailing refusal)
without consulting the diagnostic LLM, and the consecutive-stuck counter
increments so the kill path escalates on the normal threshold instead of
waiting out the brief's wall-clock budget (the B3b2 v2 18-minute zombie,
`docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md` v2 section).
Beyond the wall-clock and stale-trace sweeps,
the reaper runs a third pass — the no-state-orphan reaper — which
deletes the residual `:body`, `:trace`, `:state_log`, `:walker_claim`,
and `:reaper_first_seen` keys of briefs that wrote a `:body` but never
projected any `:state` (submit-before-daemon-death residue: the
`:body` lands, then the daemon restarts before the FSM writes a
`:state`). These orphans never reach `cleanup_brief_at` and are
invisible to the state-based sweep; briefs that were CONSUMED before
the death (a `:walker_claim` exists) are failed loudly by the boot
resume scan's stranded-claim pass instead
(`brief_lifecycle.md ## ResumeReport`, #1965), so this GC owns only
the never-claimed residue. The sweep is gated by
`NO_STATE_ORPHAN_THRESHOLD_SECONDS` (1h) so a brief whose `:body` was
just written but whose `:state` has not yet been projected — a live
intake in flight — is never raced. The age it checks is the reaper's
OWN first-sighting clock (`BriefInventory::observed_no_state_age`,
#1964): a server-side `SET NX` stamp at
`agentry:brief:{id}:reaper_first_seen` written when the sweep first
observes the orphan. Client-supplied `submitted_at` stamps and
inherited trace-stream ages never feed the gate — both were live
false-kill clocks (a stale-drafted brief was reaped 28 seconds after
submit; a stranded brief was reaped while its siblings were still
dispatching). A no-state orphan with no readable age signal is left
for a later sweep rather than reaped on faith.

The connection-ownership invariant governs how the reaper reaches
Redis: a continuous non-blocking sweeper (the reaper) MUST NOT share a
`ConnectionManager` with a continuous blocking reader. A blocking
`XREAD` occupies that single multiplexed client socket for the whole
block window, so a reaper sharing it has every non-blocking
`SCAN`/`GET`/`XINFO`/`DEL` queued behind the in-flight read — its
sweeps are client-side-serialized and an O(N) tick may never reach its
no-state pass. The reaper therefore obtains a dedicated connection from
`redis_io::connect`, exactly as the bin-level stream listeners do, so
its sweeps are not serialized behind the daemon's blocking `XREAD`
loops. The agent-state projector ALSO obtains its own dedicated
`redis_io::connect` (slice D), and the main brief loop's blocking intake
`XREAD` runs on its own dedicated `IntakeConn` (see `## IntakeConn`) — NOT
the dispatch connection — so the dispatch connection (cloned into every
`handle_brief`) carries only non-blocking commands and never stalls behind
the 5s intake block. The Watchdog loop (`brief_sequencer.rs`, spawned only when
`MISTRAL_API_KEY` is set) is an audited NON-blocking co-tenant of that
same dispatch connection: it issues only interval-polled
`GET`/`SET EX`/`DEL`/`XRANGE` commands, never a blocking read, so it
does not violate the invariant. This co-tenancy is sanctioned ONLY
while the Watchdog stays non-blocking — if it ever gains a blocking
read it must move to its own `redis_io::connect`, exactly as the reaper
and agent-state projector did. The invariant generalizes to: no two
continuous Redis consumers — blocking or non-blocking — share one
multiplexed client socket where one of them blocks. The bound is real in the other
direction too: a blocking `XREAD` window must stay
under `RedisConfig.response_timeout_ms` (configuration.md) or a starved
command crosses the response watchdog and errors.

Each delta event is then **projected to a signal line** before the
prompt is built — the raw event body wraps Claude-Code-SDK output
verbatim (`tool_use_id`, `session_id`, `uuid`, `parent_tool_use_id`,
timestamps; plus full file-content snapshots in tool args like Edit's
`oldString` / `newString`) which is ~90% structural noise the LLM
doesn't need. The projection extracts the actionable signal (kind, tool
name, target path, short summary) into a single ≤200-char line and
drops the envelope. Raw events stay in `agentry:brief:<id>:trace` as
the audit log; only the judge LLM-facing prompt is projected. The
kill-escalation `distinct_payload_count` is computed on PROJECTED
evidence — two raw events that perform the same action collapse to the
same signal line, so "stuck repeating same action" still escalates
correctly. Bounded length per line means no single runaway event
(massive assistant message, huge tool input) can dominate the per-tick
prompt and re-introduce the noise problem at the per-event level.

## IntakeConn

The dedicated Redis connection for the daemon intake loop's continuous
blocking `XREAD BLOCK` on `agentry:briefs`. A newtype over
`ConnectionManager` whose inner field is private and whose ONLY
constructor opens a fresh `redis_io::connect` — there is deliberately no
constructor from an existing connection, so an `IntakeConn` can never be a
clone of the dispatch/command connection. `read_next_brief` takes
`&mut IntakeConn`, which makes the connection-ownership invariant above
**compiler-enforced** for the intake reader: the dispatch `ConnectionManager`
(cloned into every `handle_brief`) cannot be passed to the blocking read, so
per-step dispatch reads never serialize behind the 5s intake block (the
2026-05-29 ~5s/step dispatch latency). Mirrors the dedicated connections the
reaper and agent-state projector already hold; distinct from them only in
that the type makes the dedication non-bypassable rather than conventional.

## WatchdogAgentState

Per-agent state the Watchdog persists between ticks so the next
judgment is a delta against the prior cursor instead of a full
trace-tail re-send. Stored as JSON at
`agentry:watchdog:agent:<agent_id>` with a 24-hour TTL (the safety
net for abandoned agent ids so a recycled id starts fresh rather
than mis-attributing to a stale summary).

Fields: `last_event_id` is the Redis stream id of the newest trace
event the Watchdog has already judged; the next tick's XRANGE uses
`(last_event_id` as an exclusive lower bound. `summary` is the
rolling state the diagnostic LLM produces on every tick — a self-contained
narrative of what the agent is trying to do and where it stands,
written so a fresh reader can pick up the agent's mission from the
summary alone. `first_seen_at` is the ISO-8601 timestamp of the
cold-start tick, preserved across delta ticks for diagnostic
attribution.

Distinct from `AgentRow`, which is the state-DB view of the agent's
container lifecycle (status, verdict, exit_code) consumed by the
selector. `WatchdogAgentState` is the Watchdog's private memory of
the agent's *narrative*; `AgentRow` is the index's view of the
agent's *liveness*. The selector decides whether to judge;
`WatchdogAgentState` decides what evidence to send.

## JudgeOutput

The parsed return of one diagnostic LLM call. Carries the four
fields the Watchdog needs from each judgment: `ok` and `stuck`
(mutually exclusive booleans driving the kill counter), `reason`
(a one-sentence rationale rendered into the Status event), and
`summary` (the updated rolling state, persisted into
`WatchdogAgentState` for the next tick to consume).

Distinct from `Status` event payload, which is the event-stream
projection visible to the dashboard and projector. `JudgeOutput`
is the internal parse target of the LLM response; `Status` is the
downstream serialization. The `summary` field is intentionally not
serialized into `Status` — it lives only in the Watchdog's private
state, not on the agent's public trace stream, so the trace stream
stays a record of agent behavior rather than Watchdog narration.

Every diagnostic LLM call (success or HTTP failure) emits one entry into
`agentry:watchdog:audit` capturing the full request body, response
body or error, and crude token-volume estimates. The audit stream
is the calibration surface for tuning tick interval, cold cap,
delta cap, and summary token budget — `XRANGE agentry:watchdog:audit
- +` shows exactly what each tick ships to the diagnostic LLM (Mistral)
and lets an operator verify the cold-vs-delta payload-size delta directly.

## TranscriptEvent

One parsed line from a `claude -p --output-format stream-json --verbose`
transcript: `SystemInit`, `Assistant`, `User`, `Result`, or `Other`
(unknown event kinds preserved verbatim). The transcript module is pure —
callers feed it the JSONL string read from
`/var/lib/agentry/transcripts/<brief>[.<role>].jsonl` and receive typed
events with no I/O. Mid-stream truncation (the `timeout`-kill case) is
tolerated: a partial trailing line is dropped silently.

## TranscriptTimes

Caller-supplied wall-clock pair injected into the parser so durations
and `wall_clock_secs` reflect real progress without the module reading
the system clock itself. `started_at` is typically the transcript
file's birth time (or brief spawn time) and `last_event_at` is its
mtime; the parser stamps the first parsed event with `started_at` and
every subsequent event with `last_event_at`. The dashboard handler
threads its own `Utc::now()` into `extract_last_tool_call` so an
in-flight tool's `duration_so_far_secs` measures real wall-clock
progress against the file's mtime.

## ToolUse

One `tool_use` block extracted from an assistant turn: id, tool name,
input JSON, parse-time started_at. Drives the `tool_histogram` in
`TranscriptSummary` and the `tool` field in `LastToolCall`.

## ToolResult

One `tool_result` block from a user turn paired with its `ToolUse` by
`tool_use_id`. Distinguishes a still-running tool call (no matching
result yet) from a completed one in `LastToolCall.completed`.

## LastToolCall

The transcript's most recent tool invocation, projected for the
dashboard's "what is this agent doing right now" view: tool name, input
JSON, started_at, duration so far in seconds, and a `completed` flag.
Returned by `GET /briefs/{id}/transcript/last-tool-call`.

## TranscriptSummary

Aggregate stats over a transcript: tool histogram, token totals, wall
clock, event count, and first/last timestamps. Cheap to compute on every
request because transcripts are small. Returned by
`GET /briefs/{id}/transcript/summary`.

## AppState

The dashboard's request-handler state: a `DashboardStore` clone for Redis
access plus the optional webhook shared secret resolved at startup. Defined
in the dashboard library crate (rather than the binary `main.rs`) so route
modules in `routes::views` can name it as their `State<...>` extractor type
— the binary crate cannot expose its own types to its own lib. Constructed
only in `main()`, threaded into the router via `with_state`.

## AppError

The dashboard's handler error wrapper: a thin `anyhow::Error` newtype that
implements `IntoResponse` so handlers can use `?`. Logs the underlying error
at `error` level and returns an `INTERNAL_SERVER_ERROR` body with the
rendered message. Lives in the library crate alongside `AppState` so
`routes::views` handlers can name it.

## BriefsState

The dashboard's brief-routes state: the transcripts root directory under
which `<brief>[.<role>].jsonl` files are read. Constructed with a
production default of `/var/lib/agentry/transcripts` and overridable in
integration tests so the routes can be exercised against a tempdir
without touching the host filesystem.

## TraceQuery

The deserialised query string for `GET /sse/brief/{id}/trace`. Single
optional `from` parameter — when set to `"0-0"` the SSE handler prepends
the most recent 200 historical events from the brief's Redis trace stream
before tailing live broadcasts. Any other value (or unset) skips history
and only tails live events.

## RoleForm

The form payload for `POST /roles`. Mirrors the registry's `AgentRole`
shape in the wire format the dashboard's HTML form renders: name and image
as plain strings, substrate class and package manager as enum-string
selects, binaries / tool-allowlist / passthru-env as comma-separated
values, permit scope and bind mounts as line-delimited blobs, mcp-servers
as a JSON array. The handler parses and validates each field, mints the
next version via `DashboardStore::next_version`, and saves the constructed
`AgentRole`.

## TeamForm

The form payload for `POST /teams`. Carries the team name, comma-separated
role list (each token optionally `name@vN`), line-delimited message graph
(`from -> to` with optional `:overrides_key` suffix), terminal role token,
and `max_retries`. The handler parses each field through the per-edge and
per-role-ref helpers, mints the next version, and saves the constructed
`TeamTopology`.

## ProjectForm

The form payload for `POST /projects`. Carries slug, display name,
line-delimited forge entries, default and steward topology names, and the
standing-orders fields (tokens/day, usd/day, default escalation,
line-delimited priorities and forbidden lists). The handler parses and
saves the constructed `Project` at version 1 — projects use the unversioned
key shape `agentry:project:{slug}` (see `DashboardStore`).

## DashboardStore

The typed adapter the dashboard interposes between request handlers and
Redis. Owns a `redis::aio::ConnectionManager` privately so handlers never
hold a connection lock; every method clones the manager (cheap — its
internals are `Arc`-multiplexed) for its own work. Provides the dashboard's
read paths (`fetch_recent_briefs`, `fetch_recent_verdicts`,
`fetch_trace`), its write paths (`save`, `next_version`,
`submit_brief`), and its live-stream subscribers (`subscribe_trace`,
`subscribe_verdicts`). The subscribers maintain a `HashMap<String,
broadcast::Sender<String>>` keyed by Redis stream name, lazily spawning
ONE tail loop per stream and fanning out to every subscribed receiver —
viewer count grows independently of Redis xread cost. The fanout HashMap
is the only mutex the store holds, and it is a `std::sync::Mutex` released
synchronously around the lookup-or-insert; no lock is ever held across
`.await`. Listings flow through the `agentry:{kind}:_index` ZSET (single
ZRANGE + single MGET per call) instead of the legacy SCAN+N×GET nesting
that made dashboard pages take 12-20 seconds. Writes through `save`
maintain the same index. Briefs in flight are derived from the per-brief
FSM state-key projection (`agentry:brief:*:state`, see
`brief_state_stream.md`), not from a daemon-maintained set. The
module-level `derive_active_briefs`
(`crates/orchestrator-dashboard/src/routes/views.rs`) SCAN_MATCHes the
state-key namespace, filters out terminal `BriefState` variants
(`Shipped`, `Failed`), and MGETs the matching `agentry:brief:<id>:body`
keys. The legacy `agentry:active_briefs` set is deprecated; the daemon
no longer SADD/SREM-maintains it (enforced by
`.cfdb/queries/arch-ban-active-briefs-legacy.cypher`).

**Recon visibility (#1968, operator-ratified 2026-06-12).** A brief
whose coder is in the recon pass has no `:state` key yet (recon runs
before the FSM mints state — `recon_gate.md`), so a purely
state-key-derived in-flight view shows it as "no briefs in flight"
while a coder is actively working. The dashboard displays such briefs
with a derived **`recon` status**: a brief that is claimed but not yet
state-minted (its `walker_claim` and `body` keys exist, its `:state`
key does not) is in recon. This is a DISPLAY-LAYER derivation over
existing keys — explicitly NOT a new `BriefState` variant and NOT a
daemon-side write; the FSM's state vocabulary
(`brief_state_stream.md`) is unchanged. The derivation lives beside
`derive_active_briefs` and shares its bounded-scan exception.

**Index backfill (startup migration).** `DashboardStore::new` runs a
one-shot SCAN of `agentry:role:*`, `agentry:team:*`, and
`agentry:project:*` and ZADDs every record key (skipping the `_index`
ZSETs themselves and the `:_v` version counters) into the corresponding
`agentry:{kind}:_index`. ZADD is idempotent for the same `(key, score)`
pair, so re-runs are safe. The score is the parsed `:v{n}` suffix when
present, else 1. Without this step records that pre-date the index —
every role, team, and project already in the dogfood Redis — would
silently drop out of the listings the moment the new code rolled out.
SCAN is forbidden from runtime read paths inside
`crates/orchestrator-dashboard/` with two known exceptions: (1) this
startup migration, called once and only once from `new`; (2)
`derive_active_briefs` in `routes/views.rs`, which SCAN_MATCHes
`agentry:brief:*:state` per render of the index page. The second
exception is intrinsic to the FSM-derived briefs-in-flight model — the
per-brief state-key namespace is the source of truth and there is no
ZSET index over it. The scan is bounded by in-flight brief count
(typically O(10s), not O(1000s)); a follow-up could introduce an
`agentry:briefs:_index` ZSET if scale demands it.

**Project key shape.** Roles and teams are stored at
`agentry:role:{name}:v{version}` and `agentry:team:{name}:v{version}` —
the legacy versioned shape. Projects are stored at
`agentry:project:{slug}` (unversioned), which is also the legacy shape
and the shape `redis_io::fetch_project` reads from. The `save` method
special-cases the project kind to honor that shape; swapping projects
to a versioned key would orphan every existing project record in the
dogfood instance and break the daemon's project fetch path.

**Fanout eviction.** Every fanout entry is reaped by its own tail loop.
Between XREAD iterations the loop checks `tx.receiver_count()`; if it
is zero for at least `eviction_grace` (30s default), the loop acquires
the fanout map lock, re-checks the count under the lock, removes the
entry if still zero, and returns. The `ConnectionManager` clone the
loop owned is dropped with the task. A new subscriber for the same
stream simply re-enters `subscribe_stream`, finds no entry, creates a
fresh `Sender`, and spawns a new tail loop. The grace period exists so
a burst of viewers reconnecting (page refresh, transient network
hiccup) doesn't cause loop teardown-then-respawn churn — the original
anti-pattern this fanout was introduced to fix.

#### Operational invariants

- INV-monitoring-watchdog-optional-spawn: **Watchdog spawns only when `MISTRAL_API_KEY` is set in the daemon environment.** Without the key, the daemon does not spawn the Watchdog at all — diagnostics are an optional augmentation, never a hard requirement for brief execution. The decision is made at daemon startup; runtime key changes do not affect already-running daemons.
  [enforced-by: prose-only — daemon startup conditional on `MISTRAL_API_KEY` env; behavioural coverage in daemon-startup integration tests with and without the key; retire-when: tier0-watchdog-config-newtype — when the watchdog's runtime presence is encoded as a typed `Option<Watchdog>` field on the daemon, the conditional becomes structurally explicit]

- INV-monitoring-watchdog-failure-isolation: **Per-agent diagnostic failures never crash the daemon nor block brief execution.** Judge LLM HTTP errors, malformed JSON, evidence-scan errors are logged at warn and skipped. The Watchdog tick continues iterating selectors. Brief execution is independent of watchdog liveness.
  [enforced-by: prose-only — error handling in the Watchdog tick loop at `crates/orchestrator-runtime/src/watchdog.rs`; behavioural coverage in watchdog failure-isolation tests; retire-when: never — failure-isolation is a doctrine boundary protecting brief execution]

- INV-monitoring-watchdog-stuck-threshold-escalation: **After `stuck_threshold` consecutive `stuck=true` Status verdicts on the same agent, the Watchdog XADDs a `watchdog_kill` annotation event to the agent's brief trace stream and issues `podman kill` against the agent's container.** Default threshold is 3, overridable via `AGENTRY_WATCHDOG__STUCK_THRESHOLD`. The annotation is the doctrine signal; the container kill is the substrate action. The spawner's reaper observes the resulting terminal event via the standard FSM event path.
  [enforced-by: prose-only — escalation path in `watchdog.rs` after the stuck-threshold check; behavioural coverage in watchdog escalation integration tests; retire-when: arch-ban-watchdog-kill-without-annotation — when a cypher rule can pair the `podman kill` invocation with the preceding `agentry:brief:*:trace XADD watchdog_kill`, the pairing becomes structurally enforced]
