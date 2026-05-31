# DDD lens — r1 council record for RFC-runner-liveness-contract

## Baseline
- arch-check: PASS — all 18 ban rules clean, all 7 dedicated-fence checks pass. Exact tail:
  `==> arch check passed`
- cfdb extract: success — 21123 nodes, 19387 edges, keyspace `agentry` written to `/tmp/cfdb-ddd/agentry.json`

## DDD findings

### Bounded context ownership — trace stream

1. **The RFC's ownership claim is correct but underspecified in current specs.**
   `specs/concepts/agent_contract.md:5` says "every line an agent emits is parsed as one `Event`; every event is mirrored to the brief's trace stream." This establishes the runner (Rust wrapper + agent) as the *producer* context. No existing spec names a *single owning context* for `agentry:brief:<id>:trace` in the domain language the RFC uses.

2. **`brief_state_stream.md` is the closest ownership declaration.** Line 34: "The trace stream (`agentry:brief:{id}:trace`) is the **authoritative** event log." It names the trace stream as authoritative but attributes ownership to the lifecycle / FSM projection context, not the runner context. The daemon (`lifecycle_driver`) is the *consumer*, not the owner, per `brief_state_stream.md:185`: the projector "consumes the trace stream."

3. **The RFC's EXTEND target (`specs/concepts/runner.md`) is doctrinally correct** for placing the liveness invariant. The `runner.md` H1 prose establishes the runner bounded context as the action-execution layer (line 3: "The bounded context that owns *agentry as action-runner*"). The invariant belongs on the runner's contract surface, not on `brief_state_stream` (which is about FSM projection) or `agent_contract` (which is about stdout wire format).

4. **Gap: no spec explicitly declares runner-as-trace-producer.** The RFC closes this gap by adding the H2, but it is a new assertion, not a clarification of existing doctrine. Council should be aware this is a CREATE of a doctrine statement, not an EXTEND of an existing one.

### Synthetic-event prohibition

5. **`agent_contract.md:55` provides the closest analogy.** `DoneGuard::drop` synthesizes a `done failed` event *on the agent's stdout* — which is then mirrored to the trace stream by the parsing layer. This is harness-writing-on-behalf-of-runner, and it is *authorized* by the Agent Contract spec. The RFC's prohibition targets a different injection path: a harness layer writing *directly to Redis* (the trace stream) rather than via the stdout→parser→Redis chain.

6. **The prohibition is coherent with, but not derived from, existing spec.** No existing spec section explicitly prohibits harness-direct Redis writes to the trace stream. The RFC creates this constraint. It is compatible with the `agent_contract.md` DoneGuard pattern (which writes via stdout, not Redis directly), so there is no contradiction — but the RFC should clarify that the prohibition is on *direct Redis injection*, not on the stdout-mediated synthesis that `DoneGuard` already performs.

7. **`monitoring.md:196` sets a precedent supporting the prohibition.** The Watchdog's `summary` field is "intentionally not serialized into `Status` — it lives only in the Watchdog's private state, not on the agent's public trace stream, so the trace stream stays a record of agent behavior rather than Watchdog narration." This is exactly the epistemic-authority argument the RFC makes at §2. The monitoring spec is the closest existing doctrine backing the prohibition.

8. **One authorized harness-writes-to-trace case exists: `BriefEvent::CaptainAccepted`.** `brief_lifecycle.md:185`: the daemon pushes a synthetic `BriefEvent::CaptainAccepted` onto `agentry:brief:{id}:trace`. The actor is `"autonomous-policy"` to distinguish it from operator decisions. This is a daemon-originated synthetic event on the runner's trace stream, and it is doctrinally authorized. The RFC's prohibition does not conflict — `CaptainAccepted` is a lifecycle-control event emitted by the *daemon* in the *daemon's own bounded context*, not a harness injection into the runner's observability surface. The distinction is clean: lifecycle-control events from the daemon are authorized; observability events purporting to be runner-emitted are not.

### Homonym risk

9. **"Liveness" is used in two existing specs with different semantics:**
   - `monitoring.md:179`: "AgentRow is the index's view of the agent's *liveness*" — refers to container alive/terminated status (an infrastructure liveness check).
   - `spawner.md:128`: "Non-blocking liveness probe" — refers to Podman network readiness at spawn time.
   - RFC's "runner liveness contract" — refers to trace-stream observability (did the runner emit ≥1 trace event?).

10. **This is a homonym risk.** Three uses of "liveness," three different semantics. The monitoring use (container alive/terminated) is particularly close to the RFC's use (did the runner do observable work?) — operators reading the spec could conflate "agent is alive" with "agent produced liveness-contract-compliant trace output." Recommendation: the RFC should use "observability contract" or "trace emission contract" in the H2 title rather than "liveness contract" to avoid the collision. "Runner liveness contract" reads as container-level liveness to an operator already familiar with `monitoring.md`.

### Aggregate boundary — ReviewFinding placement

11. **`ReviewFinding { rule: "runner_silent_fail" }` placed in the `review` context is correct.** `review.md` H1: "The bounded context that owns *structured findings from any quality gate*. Produced by any role that acts as a gate." The daemon's lifecycle_driver, when it detects `XLEN==0` at terminal verdict, is acting as a gate. Using `ReviewFinding` with `origin: Mechanical` and `category: "observability"` is consistent with how existing gate findings are typed.

12. **The `FenceGap` lesson emission proposed in §4 is placed in the `lessons` context — correct.** `lessons.md:33`: "FenceGap — a brief introduced a structurally preventable defect that no cfdb ban / lint / validator catches." A runner producing zero trace events is structurally preventable (by Tier-0a) but currently uncaught. The lesson fits the kind exactly.

13. **Open issue: lesson emission is sweep-origin vs. brief-origin.** The RFC at §5 Q2 asks whether the Tier-2 finding ALSO emits a `LessonKind::FenceGap`. Per `lessons.md:96-99`: "Sweep-origin lessons (the routine-tick scan crew) permit empty evidence because the pattern is derived from workspace state." But a `runner_silent_fail` finding is brief-origin — it's tied to a specific `brf_…`. This matters: brief-origin lessons reject empty evidence at the producer's constructor. The lesson must carry `evidence: vec![brief_id]`, not be emitted as a sweep-origin record.

### Ubiquitous language

14. **"Wrapper layer" vs. "runner" language is inconsistent.** The RFC H4 at §2 says "Contract is at the wrapper layer" but the spec extension lands in `runner.md`. The term "wrapper" does not appear in `runner.md` H1 prose. Operators will encounter "wrapper" in the spec and have no existing definition for it. Recommend using "role-runner process" or "Rust wrapper" consistently, with a parenthetical defining the term once.

15. **"Epistemic authority" in the RFC body is not ubiquitous-language.** It's clear in context, but no other spec uses this term. Not a blocker, but worth noting for spec coherence.

## cfdb evidence

**Query 1 — DoneGuard items:**
```
cfdb query --db /tmp/cfdb-ddd --keyspace agentry 'MATCH (i:Item) WHERE i.qname =~ ".*DoneGuard.*" RETURN i.qname, i.kind'
```
Result: `agentry_role_runtime::DoneGuard` (struct, impl_block ×3, method ×3), `coder_precommit::git_operator::GitOpDoneGuard` (struct, impl_block ×2, method ×3). Two distinct DoneGuard types exist. The RFC correctly identifies the canonical guard at `agentry_role_runtime::DoneGuard` and notes `GitOpDoneGuard` as a pending collapse (#808 per `agent_contract.md:76`).

**Query 2 — emit_event items:**
```
cfdb query --db /tmp/cfdb-ddd --keyspace agentry 'MATCH (i:Item) WHERE i.qname =~ ".*emit_event.*" RETURN i.qname, i.kind'
```
Result: `agentry_role_runtime::emit_event` (fn), `coder_precommit::git_operator::emit_event` (fn), `coder_precommit::git_operator::emit_event_to` (fn). Three distinct emit_event functions across two crates. The sealed-token Tier-0a approach would need to be applied to `agentry_role_runtime::emit_event` only (the canonical harness path). The `coder_precommit` functions are in a different crate and may not share the token type — the RFC's 15-runner migration estimate may be conservative if the coder family uses the precommit path.

**Query 3 — ReviewFinding items:**
```
cfdb query --db /tmp/cfdb-ddd --keyspace agentry 'MATCH (i:Item) WHERE i.qname =~ ".*ReviewFinding.*" RETURN i.qname, i.kind'
```
Result: `orchestrator_types::review::ReviewFinding` (struct) — single canonical location. No split-brain. The RFC's claim to REUSE this type is confirmed.

**Query 4 — emit_done items:**
```
cfdb query --db /tmp/cfdb-ddd --keyspace agentry 'MATCH (i:Item) WHERE i.qname =~ ".*emit_done.*" RETURN i.qname, i.kind'
```
Result: `agentry_role_runtime::emit_done` (fn) — single canonical location. The Tier-0a token threading applies to one function signature. Migration scope is correctly bounded.

**Query 5 — BriefEvent items:**
```
cfdb query --db /tmp/cfdb-ddd --keyspace agentry 'MATCH (i:Item) WHERE i.qname =~ ".*BriefEvent.*" RETURN i.qname, i.kind'
```
Result: `orchestrator_types::lifecycle::BriefEvent` (enum) — single canonical location. The RFC's claim that no new `BriefEvent` variant is needed is consistent with the code shape.

## Spec-conflict cross-check

**Search 1 — liveness across all specs:**
```bash
grep -rn "liveness" specs/concepts/
```
Results: `monitoring.md:179` (AgentRow liveness = container alive/terminated), `spawner.md:128` (liveness probe = network readiness). Neither establishes a "runner must emit trace events" invariant. **No conflict on the invariant itself — but homonym collision on the term "liveness" is confirmed.**

**Search 2 — synthetic events across all specs:**
```bash
grep -rn "synthetic" specs/concepts/
```
Results: `brief_lifecycle.md:191,204,205` (daemon-synthesized `CaptainAccepted` on trace stream — authorized), `brief_lifecycle.md:738`, `brief_state_stream.md:21` (synthetic step-N cursor — internal projection, not trace stream events), `captain_ground.md:24` (symbol references), `validation.md:171` (task Err capture). **No existing spec authorizes a harness layer injecting observability events directly to the runner's trace stream.** The RFC's prohibition is consistent with all existing synthetic-event authorizations, which are daemon-lifecycle or projection-layer events, not runner-observability ones.

**Search 3 — trace stream ownership:**
```bash
grep -rn "trace.*own\|own.*trace\|runner.*own\|daemon.*consume" specs/concepts/
```
Key result: `brief_state_stream.md:34`: "The trace stream is the **authoritative** event log." `monitoring.md:7`: monitoring "is the customer of `execution`'s trace stream." `brief_lifecycle.md:711`: lifecycle driver is "the projector that consumes the trace stream." **No existing spec declares the runner as the exclusive producer. The RFC creates this doctrine.**

**Search 4 — FenceGap, runner_silent_fail across all specs:**
```bash
grep -rn "FenceGap\|runner_silent\|silent_fail" specs/concepts/
```
Results: `lessons.md:33` defines `FenceGap`. No existing spec defines `runner_silent_fail` or any equivalent rule name. **No conflict. The rule name is new.**

**Search 5 — observability contract invariants:**
```bash
grep -rn "observability" specs/concepts/
```
Results: `brief_lifecycle.md:128,250,483`, `monitoring.md` (extensive), `brief_state_stream.md`. None establish a "runner MUST emit ≥1 trace event" invariant. **No conflict. The invariant is genuinely new doctrine.**

**Verdict: NO CONFLICTS with existing specs.** The RFC extends `runner.md` with new doctrine that is compatible with all existing spec sections. The only tensions are:
- Homonym collision on "liveness" (terminology, not a doctrinal conflict)
- Ambiguity on whether the lesson at Q2/§5 is sweep-origin or brief-origin (needs resolution per `lessons.md` evidence rules)

## Verdict on the RFC

**ACCEPT WITH AMENDMENTS**

The RFC's bounded context analysis is sound. The invariant is genuine new doctrine with no conflicts. The `ReviewFinding` placement is correct. The `FenceGap` lesson kind is correctly applied. The prohibition on synthetic event injection is compatible with all existing authorized harness-write patterns.

**Required amendments before landing the spec H2:**

1. **Rename "Runner liveness contract" → "Runner trace emission contract" (or "Runner observability contract")** to eliminate the homonym collision with `monitoring.md`'s container-liveness use of the term. The spec H2 title is durable; the homonym will confuse readers who cross-reference monitoring and runner docs.

2. **Clarify the synthetic-event prohibition scope**: add one sentence to the H4 specifying that the prohibition is on *direct Redis writes* to the trace stream by a harness layer, not on stdout-mediated synthesis (which `DoneGuard` already performs). Without this, the prohibition appears to conflict with the existing `DoneGuard` pattern, which also synthesizes events on the runner's behalf.

3. **Resolve lesson emission brief-origin vs. sweep-origin (§5 Q2)**: if the Tier-2 `FenceGap` lesson is emitted, it MUST carry `evidence: vec![brief_id]` (it is brief-origin, not sweep-origin). The `Lesson` struct imposes no construction-time check but the producer invariant is per-kind — the RFC or the implementing brief must state this explicitly.

## Open questions for r2

1. **For the SOLID/rust-systems lens:** does `coder_precommit::git_operator::emit_event` participate in the liveness contract? It is a distinct function from `agentry_role_runtime::emit_event`. If `coder_precommit` emits events via its own path, does a `XLEN==0` check at the daemon correctly capture violations in that runner family, or does the coder-precommit event path write to a different stream key?

2. **For the observability/operator lens:** the RFC proposes `Severity::Blocker` as the ReviewFinding severity but §5 Q3 flags this as potentially wrong (re-dispatch would re-hit the same silent failure). Is `Severity::Warn` consistent with how the daemon's rework loop operates for findings that are operator-signal-only, not coder-correctness findings? The `review.md` spec says "Producers decide: a role that only has warnings to report emits `VerdictKind::Shipped` with warnings attached." If the Tier-2 check produces a `Warn`, does the daemon attach it to the verdict envelope correctly without treating it as rework?

3. **For all lenses:** the RFC's RFC-verb-coverage-harvest §3.0 discipline says "if an invariant can be made a type-level impossibility, an external fence for it is a code smell." The RFC acknowledges Tier-0a doesn't fully close the panic path. Is the council comfortable landing Tier-2 as the *primary* fence (a detection fence, not a prevention fence) as a permanent architectural choice, or only as a temporary measure pending Tier-0a?
