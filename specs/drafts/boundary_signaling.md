---
status: draft
code_landing_pr: null
note: >
  Demoted specs/concepts/ -> specs/drafts/ to clear the graph-specs 0.6.0
  context_without_cohesion_unit gate (tail of #1611). drafts/ is gate-ignored
  per dialect.md. Diagnosis: a testing-discipline context that "produces no
  runtime values"; its CompletionSignal taxonomy exists only in prose, never
  as a pub type. The arch-ban-test-sleep fence enforces the discipline
  regardless of where this prose lives. Lift CompletionSignal into a type and
  promote back, or relocate the discipline doc to docs/, per #1640.
---

# Boundary signaling

The discipline context for how integration tests observe asynchronous
production outcomes. Tests assert on EXTERNALLY-observable boundary
effects — the producer-emitted signal that "the work is done" or
"the event was fired." If a test needs `tokio::time::sleep` to give
the producer time to finish, the gap is on the producer side, not
the test side: the boundary is missing a clean completion signal.

This context produces no runtime values; it consumes the completion-
signal primitives that production modules expose at their boundary.
Production modules own their boundary signals; this spec owns the
contract those signals must satisfy.

The fence `.cfdb/queries/arch-ban-test-sleep.cypher` is in BLOCK mode.
Because cfdb extracts only `src/` items (not `tests/` files), the
tests/-side enforcement is carried by the companion bare-sleep grep
fence in `scripts/arch-check.sh` (the `bare-sleep fence (tests/)`
block). There is no "seen-not-enforced" mode in agentry;
`scripts/arch-check.sh` exits non-zero on any violation.

**Scope.** The discipline and the companion grep fence cover every
workspace crate's `tests/*.rs` files (including nested `tests/`
sub-directories).

The operator-flagged binding (`feedback_test_no_hardcoded_conn_no_poll`,
verbatim user 2026-05-25: *"AGAIN 2 anti-patterns you keep repeating:
hardcoded connection strings + poll/wait !!!!"*) is what this
discipline closes.

#### CompletionSignal — taxonomy

The labelled registry of producer-exposed boundary-signal SHAPES.
Each entry leads with the semantic role; the Rust tokio type listed
under "Current implementation" is today's binding, not the eternal
contract. A producer on a future non-tokio runtime substitutes the
analogous primitive; the SHAPE is what this spec owns. Append-only:
future signal shapes extend with a new BS-* entry, never by
reordering or restructuring.

- **BS-completion** — single-fire signal that the producer's work
  is done. Test awaits once and consumes the outcome.
  Current implementation: `tokio::task::JoinHandle<T>` (for tasks
  with natural end-of-life) or `tokio::sync::oneshot::Receiver<T>`
  (when the task itself stays running but one boundary event is the
  assertion target).
- **BS-state-watch** — observability over a state that changes over
  time. Test awaits the next change or reads the latest value.
  Current implementation: `tokio::sync::watch::Receiver<State>`
  exposed by a long-running producer holding a `watch::Sender<State>`.
- **BS-multi-event** — multiple boundary events fire over the
  producer's lifetime; the test asserts on a sequence. Test
  subscribes once and pulls each event.
  Current implementation: `tokio::sync::broadcast::Receiver<Event>`
  obtained via `pub fn subscribe(&self) -> broadcast::Receiver<Event>`
  on the producer's owning type. Canonical example:
  `DashboardStore::subscribe_trace` / `subscribe_verdicts` in
  `monitoring.md`.

#### Canonical producer pattern (long-running loops)

For long-running producers without a natural end-of-life
(`fleet_idle_tracker`, `dream_listener`, `meta_captain_dispatcher`,
`routine_tick_scheduler`, `reaper`), the canonical shape that
satisfies BS-state-watch is: the producer (e.g. `FleetIdleTracker`) publishes its
boundary state on a **subscribable completion signal**, and exposes a
`completion_signal()` accessor that hands a caller a fresh subscriber to that
signal. A watch channel is the natural carrier, but the contract is only "the
producer's boundary state is observable on a subscribable signal."

The watched `State` type carries enough information for the test to
assert on the boundary outcome (e.g., "fired count", "last cursor
position", "current observed elapsed"). The producer updates the
watch via `self.completion.send_replace(new_state)` at each loop
boundary the test cares about. The test calls `.changed().await`
inside a `TestDeadline` and inspects `.borrow()`.

`pub fn subscribe` / `pub fn completion_signal` exposed on the
producer's primary type for test consumption is NOT a test-double
violation — the accessor is unconditional `pub`, NOT gated by
`#[cfg(test)]` (which would conflict with
`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`). The
production observability contract is the same accessor production
consumers use (dashboard, monitoring, future integrations).

#### TestDeadline

The wall-clock budget a test allots to receive a CompletionSignal
before declaring failure. Always paired with a CompletionSignal,
never standalone. The deadline primitive is the runtime's
timeout-wrapper; the spec mandates the SHAPE (a future that
resolves to a "timed out" outcome after a bounded wall-clock
duration), not a specific tokio type.

Current implementation: `tokio::time::timeout(Duration::from_secs(N), fut).await`
where `fut` is the CompletionSignal await. Returns `Err(Elapsed)`
when the budget expires.

The deadline upper bound is 30 seconds per assertion. Past that the
test is hanging CI rather than failing fast. A test legitimately
needing a longer total budget composes multiple deadline-capped
operations sequentially, never extending one timeout indefinitely.

The 30-second ceiling is REVIEWER-ENFORCED. cfdb has no path to
match a literal `Duration::from_secs(N)` argument value against the
ceiling; the fence `arch-ban-test-sleep.cypher` catches the
absence of any signal binding (bare `sleep` calls) but cannot
inspect timeout argument values. Reviewers verify the ceiling
during code review.

A `TestDeadline` without an accompanying CompletionSignal is a bare
sleep masquerading as a deadline and is fence-violating.

#### Operational invariants

* INV-boundary_signaling-no-bare-sleep: A `tests/*.rs` file in any
  workspace crate MUST NOT call `tokio::time::sleep` or
  `std::thread::sleep` to await an asynchronous effect. Permitted
  exceptions: (a) fixture-duration sleep inside a mock's body to
  simulate observable work duration (e.g., `MockSpawner::run_agent`
  in `dispatch_concurrency_cap.rs` sleeps so a peak-concurrency
  counter can be observed — the boundary IS the duration); (b)
  asserting a bounded-duration negative property ("the retry must
  NOT sleep longer than X"); (c) explicit allow-listed call sites
  annotated with `// allow-sleep: <reason> (#<issue>)` — REVIEWER
  ENFORCES exception (c); cfdb has no Comment node and cannot read
  comments, so the fence cypher does NOT suppress comment-annotated
  call sites. The fence flags every sleep call in `tests/*.rs`
  regardless of annotation; the reviewer reads the comment and
  upholds or rejects the carve-out.
  [enforced-by: `.cfdb/queries/arch-ban-test-sleep.cypher` (BLOCK) +
  `scripts/arch-check.sh` bare-sleep grep fence (tests/ across all
  crates); retire-when: never — operator-binding discipline]

* INV-boundary_signaling-producer-side-fix: When a test cannot
  observe an asynchronous outcome without sleeping, the structural
  fix is on the PRODUCER side: expose a CompletionSignal from the
  production type. For long-running producers, the canonical pattern
  is the `watch::Sender<State>` field + `pub fn completion_signal(&self)
  -> watch::Receiver<State>` accessor described above. Adding a
  polling loop in the test, or subscribing the test to
  internal-plumbing streams the producer happens to use for its
  own work, is forbidden.
  [prose-only: structural — reviewer enforces during code review;
  retire-when: never]

* INV-boundary_signaling-deadline-bound: Every CompletionSignal
  await in a test MUST be wrapped in a TestDeadline
  (`tokio::time::timeout` or equivalent). Bare `.await` on a
  CompletionSignal hangs CI on producer bugs. The 30-second upper
  bound is REVIEWER-ENFORCED (cfdb cannot inspect timeout argument
  values).
  [prose-only: structural pairing + reviewer enforces the 30s
  ceiling; retire-when: never]

* INV-boundary_signaling-internal-stream-vs-declared-boundary: A
  Redis stream a producer writes to as PRIVATE implementation
  detail (e.g., the producer's own work queue, scratch storage,
  retry buffer) is NOT a CompletionSignal for a test to subscribe
  to. The producer must expose an explicit BS-* accessor instead.

  **Declared-output exception:** when the Redis stream IS the
  producer's externally-declared inter-subsystem handoff — i.e.,
  the stream name is named in a `specs/concepts/*.md` file as the
  producer's owned output surface and a downstream subsystem
  consumes from it (e.g., `agentry:dreaming:triggers` per
  `dreaming.md`, where `fleet_idle_tracker` produces and the
  dreaming crew consumes) — the test MAY assert on the stream
  via `XREAD BLOCK <ms>` as a CompletionSignal-equivalent. This
  is not "subscribing to internal plumbing"; it is asserting on
  the declared boundary contract. Reviewers distinguish the two
  cases by checking whether the stream name appears in a
  `specs/concepts/` spec as an owned output surface (declared
  boundary, exception applies) vs. as an incidental implementation
  key (internal plumbing, ban applies).

  The producer-side fix in INV-boundary_signaling-producer-side-fix
  remains preferred — expose a `completion_signal` BS-state-watch
  alongside the stream — but for legacy producers where the stream
  is the long-standing contract, the XREAD BLOCK path is permitted
  per this exception.
  [prose-only: reviewer checks against `specs/concepts/` for the
  stream-name declaration; retire-when: never]

#### Distinct from `brief_state_stream`

`brief_state_stream.md` owns the production EventSource trait and
BriefEvent variants — the substrate the daemon's projector uses to
ingest brief lifecycle events. Tests for brief lifecycle behaviour
assert on STATE TRANSITIONS (via the projector's writes to the
state-stream and state-key) as boundary outcomes — they do NOT
subscribe to the raw `EventSource` directly. `boundary_signaling`
is the test-side contract; `brief_state_stream` is the production
substrate. Both specs hold simultaneously.

#### Distinct from `monitoring` (Conformist relationship)

`monitoring.md` owns the `DashboardStore::subscribe_trace` /
`subscribe_verdicts` `broadcast::Sender<String>` surfaces. These
were designed as external boundary signals for dashboard consumers
and they ARE legitimate BS-multi-event accessors per the taxonomy
above. `boundary_signaling` is a Conformist consumer of monitoring's
Published Language: it adopts those broadcast surfaces as the
canonical example of a producer-side BS-multi-event signal and
defers to `monitoring.md` for changes to their shape. The reverse
direction does not hold — `monitoring` does not depend on this spec.
