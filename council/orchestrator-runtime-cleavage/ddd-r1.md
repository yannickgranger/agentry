# DDD r1 — orchestrator-runtime cleavage RFC

## Verdict

RATIFY WITH REVISIONS

The RFC correctly diagnoses bounded-context misalignment as the root cause of the three MIXED offenders and proposes a sound decomposition. Two concerns require revision before dispatch: (1) `## TeamOrchestrationLoop` is misnamed and misplaced — the concept it names is not a lifecycle state concept but an execution orchestration concept, and housing it in `brief_lifecycle.md` blurs that spec's owned language; (2) `## ValidateIntakeFull` must be a new H2, not an extension of `## IntakeOutcome`, because `IntakeOutcome` is a return-type concept while `validate_intake_full` is a gate-coordination concept — merging them creates a synonym trap. All other bounded-context proposals are sound.

---

## Bounded-context analysis

### `## BriefSequencer` proposal

**Naming:** "Sequencer" is accurate ubiquitous language for a component that reads a stream and controls ordering of dispatch operations. Trading-domain parallel: an order sequencer receives orders from the exchange feed and sequences them for execution. The name signals "I control when items enter the pipeline", which matches the XREAD-validate-permit-spawn loop exactly.

**Carving:** The H2's scope is tight: XREAD loop, intake gate delegation, permit acquisition, `tokio::spawn(dispatch_brief(...))`, cursor persistence. All five responsibilities belong to a single decision: "is this brief ready to enter execution, and if so, at what concurrency slot?" This is one bounded context. No leakage detected.

**Ownership:** `BriefSequencer` carves from `daemon.rs:643` (`pub async fn run`) and its direct helpers `boot`, `initial_intake_cursor`, `acquire_project_permit`, `dispatch_brief`. Currently `daemon.rs` has no spec home. `brief_lifecycle.md:10` declares ownership of "the position of a brief inside its end-to-end shipping pipeline" — the intake loop is NOT about position tracking, it is about admission control and dispatch sequencing. The RFC correctly places `BriefSequencer` in a NEW spec (`orchestration.md`), not in `brief_lifecycle.md`. This is the right home.

**Carve-out for `bin/captain.rs::main`:** The explicit carve-out clause ("bin/captain.rs::main is NOT a BriefSequencer; it is a CLI sub-command sequencer pending its own spec H2") is necessary and sufficient. `bin/captain.rs::main` shares the word "sequence" in the lay sense but the concept is orthogonal: CLI argument dispatch vs. stream-driven admission control. The carve-out prevents the `## BriefSequencer` H2 from accreting CLI responsibility. It correctly defers the captain CLI naming to a follow-up issue (`#TBD-captain-cli-spec`).

**Concern (minor):** The RFC's pub-widening of `dispatch_brief` from `pub(crate)` to `pub` "for graph-specs equivalence" (`RFC:319-323`) is architecturally wrong. A function being `pub` so a spec anchor can reference it inverts the relationship: spec anchors should follow code visibility, not dictate it. The real caller (`daemon::run` at line 801) is intra-crate; widening to `pub` adds zero semantic value and creates an accidental API surface. The correct approach is either (a) keep `pub(crate)` and declare graph-specs equivalence at that visibility level, or (b) if graph-specs truly requires `pub`, document the tool constraint rather than framing it as a domain reason. This is a tooling-doctrine tension, not a blocking DDD concern, but it should be noted.

---

### `## DispatchOnLanding` proposal

**Naming:** "DispatchOnLanding" is clear: it fires when a brief lands at terminal verdict. "Dispatch" here means "compose and emit the meta-verdict", not "send a new brief to execute" — that second sense of "dispatch" is used elsewhere in the RFC for `dispatch_brief`. This is a mild synonym risk (one word, two meanings in close proximity). Recommend the H2 body's first sentence make the distinction explicit: "DispatchOnLanding composes and emits meta-verdicts; it does NOT dispatch new briefs (that is BriefSequencer's role)."

**Carving:** The proposed scope is `daemon.rs:2437-2738`: child-verdict accumulation, verifier sub-brief synthesis, meta-verdict composition, meta-verdict emission. This is a coherent single responsibility: "given that a child brief finished, update the meta-brief's aggregated view and emit a terminal verdict when all children are resolved." The six pub items (`dol_on_brief_terminal`, `on_all_children_resolved`, `compose_meta_verdict`, `compose_verdict_parts`, `downgrade_empty_rework`, `children_all_shipped`) all serve this single purpose. Carving is clean.

**Ownership:** Currently all six functions are private/file-private in `daemon.rs`. The RFC extracts them to `dispatch_on_landing.rs`. Current `daemon.rs:2437+` has no spec home. `outcome.md:25` (`## Verdict`) owns the `Verdict` shape; `briefing.md:33` (`## Brief`) owns `parent_brief` linkage. DOL composes on top of both — it is a consumer of `outcome` and `briefing`, not an owner of either. The new `orchestration.md ## DispatchOnLanding` is the correct placement.

**Context relationships:** DOL is a **conformist** of `outcome` (consumes `Verdict` shape without translating it) and a **customer-supplier** of `briefing` (`parent_brief` chain walking). The RFC's "Distinct from" clauses at RFC:185-189 name both relationships correctly.

**DolPort placement concern:** `DolPort` is declared in `lifecycle_ports.rs` but its owning spec H2 is `orchestration.md ## DispatchOnLanding`. This creates a split: the port trait lives in the `brief_state_stream` module file (`lifecycle_ports.rs`) but is owned by the `orchestration` spec. This is a cross-context artifact — `lifecycle_ports.rs` is the home for `EventSource`/`StateProjector` (state stream context), but `DolPort` abstracts meta-verdict emission (orchestration context). The RFC should either (a) create a new `orchestration_ports.rs` file for `DolPort`, or (b) justify why `lifecycle_ports.rs` is the right home. As written, a future reader of `lifecycle_ports.rs` will find a port that belongs to a different bounded context than the file's other contents.

---

### `## TraceWriter` / `## TraceReader` (in `brief_state_stream.md`)

**Naming:** "TraceWriter" and "TraceReader" are clear and match the existing naming pattern in the spec (`EventSource` = reads, `StateProjector` = writes). However there is a mild homonym risk with `EventSource`: both `EventSource` (brief_state_stream.md:41) and `TraceReader` would read from the same Redis stream (`agentry:brief:{id}:state_log`). The spec must contain an explicit "Distinct from `## EventSource`" callout: `EventSource` reads FSM-triggering events for the lifecycle driver; `TraceReader` reads raw trace entries for message reconstruction. Same storage substrate, different consumers, different abstraction shape.

**Carving:** `TraceWriter` owns all `redis_io::append_trace` calls (10 sites enumerated in RFC:218-227). `TraceReader` owns `messages_by_role_from_trace` reconstruction (currently `daemon.rs:992-1008`). Both are narrow, single-responsibility ports. The "all 10 callers, no partial cleanup" constraint (RFC:224-226, Anti-dead invariant #8) is correct — partial port introduction would leave the spec H2 as theatrical.

**Ownership:** Both H2s land in `brief_state_stream.md`. This is correct: the trace stream IS the brief state stream. The existing `brief_state_stream.md` already owns the `EventSource`/`StateProjector` pair; extending it with `TraceWriter`/`TraceReader` is a consistent bounded-context extension.

**Cross-context analysis:** `TraceWriter` is called from `spawner.rs` (spawner context), `daemon.rs` (sequencer/orchestration context), and `lifecycle_driver.rs` (lifecycle context). The port is the correct anti-corruption layer: each context writes through the port without touching Redis directly. This is textbook ACL use.

---

### `## TeamOrchestrationLoop` (in `brief_lifecycle.md`)

**Naming concern — HIGH:** "TeamOrchestrationLoop" is not ubiquitous language in the domain. A domain expert (orchestrator operator) would say "the brief execution driver" or "the role chain runner", not "team orchestration loop". More importantly, the name embeds implementation detail ("loop") in the concept name — DDD principle: concept names describe WHAT, not HOW.

**Carving concern — BLOCKING:** `brief_lifecycle.md:10` declares its bounded context as "the position of a brief inside its end-to-end shipping pipeline" — pure state transitions, no execution concerns. `handle_brief` at `daemon.rs:1976` is the in-process loop that drives execution: it calls `compute_ready`, `fan_out_runs`, `process_outcomes`, `dispatch_reworks`. This is execution orchestration, not state position tracking. Placing `## TeamOrchestrationLoop` in `brief_lifecycle.md` mixes two distinct concerns: (1) what state a brief is in (the existing spec), and (2) how the daemon drives execution through states (the proposed new H2). These are different bounded contexts: one is a pure FSM description, the other is an imperative execution driver.

**Recommendation:** `## TeamOrchestrationLoop` (or better: `## BriefExecutionDriver`) belongs in `orchestration.md`, not `brief_lifecycle.md`. The two concepts proposed for `orchestration.md` — `BriefSequencer` (admission) and `DispatchOnLanding` (terminal processing) — form a natural trio with an execution driver concept. `orchestration.md` should own all three phases: admission, execution driving, and terminal processing. `brief_lifecycle.md` should remain a pure FSM specification.

**Distinct from clause missing:** There is no "Distinct from `## BriefSequencer`" callout proposed for `TeamOrchestrationLoop`. A reader of the spec could conflate them. The two concepts operate at different scopes: `BriefSequencer` admits ONE brief per XREAD iteration; `TeamOrchestrationLoop` drives ONE brief through its full role chain. The distinction requires an explicit callout.

---

### `## ValidateIntakeFull` (in `intake_validation.md`, alternative: extend `## IntakeOutcome`)

**Which framing is doctrine-correct?** `IntakeOutcome` at `intake_validation.rs:198` is `pub(crate) enum IntakeOutcome { Rejected, Accept }` — it is a RETURN TYPE concept. `intake_validation.md` currently has NO H2 for `IntakeOutcome` (confirmed: `intake_validation.md` H2s are `## IntakeError`, `## ProbeOutcome`, `## ProbeError`, `## ProbeRunner`). The RFC proposes either a new `## ValidateIntakeFull` H2 or extending `## IntakeOutcome`.

**DDD verdict: new `## ValidateIntakeFull` H2 is correct.** The RFC would add it to `intake_validation.md`. `IntakeOutcome` is a data shape; `validate_intake_full` is a gate-coordination function that combines gates 1-5 (existing `validate_intake`) with gate 6 (anchor validation). These are different concepts: one is a return type, the other is a named entry point. Merging them under `## IntakeOutcome` would make the H2 own both a type and a function — a mixed responsibility that blurs the concept boundary. A separate `## ValidateIntakeFull` H2 that anchors the function is clean.

**Note:** `IntakeOutcome` itself (`intake_validation.rs:198`) is `pub(crate)` — it has no graph-specs H2 and presumably does not need one if graph-specs only tracks `pub` types. The RFC's "return type is `Result<IntakeOutcome>`" at RFC:623 confirms `validate_intake_full` preserves the existing return shape, meaning the existing `IntakeOutcome` enum is reused without modification. Clean.

---

## Distributed-context ratifications (5 specs)

### `brief_state_stream.md` — stale path fix + `reaper_ports.rs`/`reaper_redis.rs` addition

The stale path fix (`lifecycle.rs` → `lifecycle_redis.rs`) is a pure correctness fix with no bounded-context implications. The addition of `reaper_ports.rs` + `reaper_redis.rs` as sub-adapter modules is sound: the reaper's Redis adapters ARE part of the brief state stream substrate (they scan and clean brief state keys). The cross-reference to `outcome.md` via `delivery.rs` is appropriate — delivery is an outcome sub-concept.

**No violations detected.** The spec's bounded context boundary remains clean.

### `brief_lifecycle.md` — `## TeamOrchestrationLoop`

See `## TeamOrchestrationLoop` section above. **This ratification is BLOCKED** pending the rename and relocation to `orchestration.md`.

### `intake_validation.md` — `## ValidateIntakeFull`

Sound. See analysis above. **RATIFY** as a new H2, not an extension of `## IntakeOutcome`.

### `lessons.md` — module path citations

Module path additions (`orchestrator_infra::lesson_store_redis`, `orchestrator_runtime::memory_init`) are administrative correctness fixes, not bounded-context changes. **RATIFY.**

### `monitoring.md` — Published-Language callout for dashboard

Adding `orchestrator-dashboard/` as a conformist consumer of the monitoring Published Language is correct DDD — the dashboard observes monitoring events without modifying the monitoring context's types. **RATIFY.**

### `dreaming.md` — `fleet_idle_tracker.rs` path addition

Administrative. **RATIFY.**

### `outcome.md` — conformist declaration for spawner

"Spawner is a conformist caller of `delivery::record` via the `TraceWriter` port" is factually correct and the correct context-mapping relationship. Spawner adopts `outcome`'s delivery schema without translation. **RATIFY.**

---

## Homonym sweep

### "Verdict"

Three distinct types named with "Verdict":
- `orchestrator_types::Verdict` (`verdict.rs:46`) — brief terminal record (owned by `outcome.md`)
- `orchestrator_types::EventVerdict` (`event.rs:21`) — agent self-report (owned by `agent_contract.md` via `outcome.md:7` cross-ref: "Distinct from `agent_contract::EventVerdict`")
- `orchestrator_types::CouncilVerdict` (`lesson_council.rs:13`) — owned by `dreaming.md:378`

These three are correctly distinguished. `outcome.md` callout at line 7 names the `EventVerdict` distinction. `CouncilVerdict` is in dreaming context. No split-brain risk.

**RFC introduces a fourth "verdict" surface**: `DolPort::try_emit_meta_verdict` returns a `Result<bool, ...>` where `bool` means "SETNX guard claimed". The doc-comment at RFC:591-595 correctly documents the semantic: `true` = first claimer, `false` = already claimed. However the word "verdict" in the method name collides with `Verdict` (the struct) — callers unfamiliar with the SETNX pattern may confuse "emit meta verdict" (the method's primary action) with the `bool` return indicating idempotency guard status. Recommend returning a named enum `EmitOutcome { FirstClaim, AlreadyClaimed }` to eliminate the ambiguity, or at minimum a named type alias. Using `bool` here is a ubiquitous-language regression.

### "Reader" / "Writer" vs "EventSource" / "StateProjector"

- `TraceWriter` (proposed) — append trace events
- `TraceReader` (proposed) — read trace entries
- `EventSource` (existing, `brief_state_stream.md:41`) — yield `BriefEvent`s for FSM driving
- `StateProjector` (existing, `brief_state_stream.md:81`) — write FSM state records

All four touch `agentry:brief:{id}:state_log` (the same Redis stream). The naming asymmetry is a mild ubiquitous-language concern: `EventSource`/`StateProjector` use role-describing nouns; `TraceWriter`/`TraceReader` use action-describing nouns. A domain expert reading the spec would find four names for four roles over one substrate — that is correct (each has a distinct consumer and distinct data shape) but the mixed naming convention makes the relationships non-obvious. The RFC should add a "Four ports, one stream" callout in `brief_state_stream.md` explaining the four roles. This is a **documentation concern, not a blocking issue**.

Explicit "Distinct from" clauses required in the new H2s:
- `## TraceWriter`: "Distinct from `## StateProjector` — `StateProjector` writes FSM transitions via the Lua script; `TraceWriter` appends raw trace events."
- `## TraceReader`: "Distinct from `## EventSource` — `EventSource` yields `BriefEvent`s for the lifecycle FSM; `TraceReader` returns raw trace entries for message reconstruction."

### "Inventory"

- `BriefInventory` (`brief_lifecycle.md:531`, `reaper_ports.rs:116`) — port for scanning brief state records (reaper context)
- No `workspace` inventory concept detected with this name

Single owner, no homonym. Clean.

### "dispatch"

Used in two senses:
- `dispatch_brief` — spawn an execution task for a brief (BriefSequencer context)
- `DispatchOnLanding` — compose and emit meta-verdict on terminal event

As noted in the DispatchOnLanding section, this is a mild synonym risk. The RFC should add a "Disambiguation" paragraph to `orchestration.md` explaining the two uses.

---

## Anti-dead-artifact invariants (9 invariants)

1. **No stub functions** — enforced by `cargo machete` + `-D dead_code`. DDD perspective: correct. The invariant prevents the "forwarding alias" anti-pattern that creates phantom bounded-context boundaries.
2. **No orphan spec H2s** — graph-specs equivalence check. DDD correct.
3. **No orphan `pub use` re-exports** — step 2 deletes `lib.rs:47-48`. DDD correct; re-exports were a shared-kernel smell.
4. **Every new pub item has a same-PR caller** — prevents dead API. DDD correct.
5. **Every new spec H2 has a same-PR anchor** — enforced by graph-specs. DDD correct.
6. **Every CREATE verb cites spec section** — prevents invented concepts. DDD correct and directly implements spec-first discipline.
7. **Every removed concept removed everywhere** — prevents archaeological comments. DDD correct.
8. **No partial cleanup in touched files** — prevents theatre ports. Critical for `TraceWriter`: 10 callers must all route through the port or the boundary is fictional.
9. **Deferred items tracked to filed issues** — prevents "future RFC" orphan debt. DDD correct; deferred items without issue numbers become invisible bounded-context debt.

All 9 invariants preserve bounded-context discipline. No DDD concerns beyond the `TeamOrchestrationLoop` placement issue already noted.

---

## Landing sequence (9 steps)

### Step 7 — widening 3 DOL helpers from file-private to `pub(crate)`

RFC:580-588 widens `compose_verdict_parts` and `downgrade_empty_rework` to `pub(crate)` for `tests/daemon_test.rs` access. DDD concern: test access is NOT a valid justification for widening visibility from the bounded-context perspective. `tests/daemon_test.rs` is a peer test, not an external consumer. The correct pattern (per `feedback_arch_ban_inline_cfg_test.md`) is a `pub(crate)` helper in a `tests/` crate, not widening production visibility. However the RFC's `pub(crate)` (not `pub`) is the minimum widening and stays intra-crate. The spec anchor does not require `pub` for these three helpers — only `dol_on_brief_terminal` needs `pub` for graph-specs. **Acceptable but note: the test-access justification should be replaced with "intra-crate callers in `tests/`" rather than implying external consumers.**

### Step 8 — widening `validate_intake`, `materialize_for_brief`, `dispatch_brief` from `pub(crate)` to `pub`

RFC:613-614 widens three functions to `pub`. The justification is "intra-crate caller surface unchanged; widening required for spec equivalence." This is a tooling constraint driving a language-visibility decision — the same concern raised for `dispatch_brief` above. **The RFC should explicitly note this as a graph-specs tooling constraint, not a domain-driven visibility decision**, so future maintainers do not add external consumers under the assumption these functions are intended as a public API.

---

## Deferred items (Out of scope) — doctrine honesty

**`#TBD-captain-cli-spec`:** Honest deferral. The RFC explicitly excludes `bin/captain.rs::main` and names the gap.

**`#TBD-borderline-decompose` for `bin/captain.rs::main` (c18) and `claude.rs::stream_claude_inner` (c17):** Honest; these are pattern-completion items, not architectural misalignments.

**`#TBD-dol-atomic-emit` (DOL SETNX-then-XADD race):** Honest acknowledgment. The `DolPort::try_emit_meta_verdict` doc-comment inheritance of the race is correct discipline — the port documents what it inherits, not what it fixes.

**`#TBD-spawner-preflight-projector`:** The RFC defers `spawner.rs:309-310` projector construction because it requires "threading a `StateProjector` reference through `RunAgentCtx`." DDD perspective: this deferral is a bounded-context debt. `spawner.rs:309` constructs a `StateProjector` directly, which means the spawner context has a direct dependency on the state stream adapter. This should belong in `orchestration.md` as a known violation of the `brief_state_stream` boundary. The tracking issue should cite this as a context-leakage issue, not merely a "wider signature change."

**`#TBD-*` placeholders at merge:** The RFC's invariant #9 (all placeholders replaced with issue numbers before merge) is correct and binding.

---

## Council contested points (DDD lens dissents)

1. **`## TeamOrchestrationLoop` in `brief_lifecycle.md` is misplaced.** `handle_brief` is execution orchestration, not lifecycle state management. It belongs in `orchestration.md` alongside `BriefSequencer` and `DispatchOnLanding`. The trio forms one coherent bounded context: orchestration owns admission, execution driving, and terminal processing. `brief_lifecycle.md`'s bounded context is pure FSM state transitions. Mixing the two blurs both specs' linguistic precision.

2. **`DolPort` in `lifecycle_ports.rs` is a cross-context artifact.** `lifecycle_ports.rs` owns the state-stream substrate ports (`EventSource`, `StateProjector`). `DolPort` abstracts meta-verdict emission — an orchestration concern. It should live in `orchestration_ports.rs` or a similarly-named file that belongs to the `orchestration.md` bounded context. The RFC places it in `lifecycle_ports.rs` for convenience, not for domain coherence.

3. **`DolPort::try_emit_meta_verdict` returning `bool` is a ubiquitous-language regression.** The `bool` semantic (SETNX guard claimed vs. already claimed) is not expressed in the type. A named return enum removes the ambiguity and prevents future callers from treating `false` as a failure. This is a small change with large long-term language clarity benefit.

4. **"Dispatch" is used in two conflicting senses in `orchestration.md`.** `dispatch_brief` (spawn execution) and `DispatchOnLanding` (emit meta-verdict) both use "dispatch." A disambiguation note in the spec prevents the language from splitting.

---

## Citations

**Files opened:**
- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md`
- `/var/mnt/workspaces/agentry/specs/concepts/brief_lifecycle.md`
- `/var/mnt/workspaces/agentry/specs/concepts/brief_state_stream.md`
- `/var/mnt/workspaces/agentry/specs/concepts/intake_validation.md`
- `/var/mnt/workspaces/agentry/specs/concepts/outcome.md`
- `/var/mnt/workspaces/agentry/specs/concepts/spawner.md`
- `/var/mnt/workspaces/agentry/specs/concepts/briefing.md`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs` (lines 643-720, 1976-2010, 2437-2660)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_ports.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/intake_validation.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/reaper_ports.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-types/src/verdict.rs` (grep)
- `/var/mnt/workspaces/agentry/crates/orchestrator-types/src/event.rs` (grep)
- `/var/mnt/workspaces/agentry/crates/orchestrator-types/src/lesson_council.rs` (grep)

**Key line references:**
- `brief_lifecycle.md:10` — bounded context declaration (pure FSM state position)
- `brief_state_stream.md:41` — `## EventSource` H2
- `intake_validation.md:17` — `## IntakeError` (only H2; no `## IntakeOutcome`)
- `intake_validation.rs:198` — `pub(crate) enum IntakeOutcome`
- `intake_validation.rs:229` — `pub(crate) async fn validate_intake`
- `outcome.md:7` — "Distinct from `agent_contract::EventVerdict`"
- `outcome.md:25` — `## Verdict`
- `dreaming.md:378` — `## CouncilVerdict`
- `daemon.rs:643` — `pub async fn run` (BriefSequencer context)
- `daemon.rs:1976` — `pub async fn handle_brief` (TeamOrchestrationLoop context)
- `daemon.rs:2437` — DOL section start
- `daemon.rs:2607` — `async fn dol_on_brief_terminal` (file-private)
- `reaper_ports.rs:116` — `pub trait BriefInventory`
- `RFC:319-323` — `dispatch_brief` pub-widening justification
- `RFC:580-588` — step 7 DOL pub widening
- `RFC:613-614` — step 8 pub widening
