# RFC: orchestrator-runtime bounded-context cleavage

**Status:** RATIFIED v4 + POST-REVIEW REVISIONS (P1a / P2a / P3a / P6b / P13a) + POST-REVIEW-POST-REVIEW (P4a-redux RATIFY / P9a-redux RETRACT) — council (DDD, clean-arch, rust-systems, SOLID) voted 4/4 RATIFY WITH REVISIONS on 2026-05-24 (v4 base), reconvened 2026-05-24 (post-review pass) to ratify 5 RFC-level changes addressing landed-code drift, and reconvened again 2026-05-25 (post-review-post-review pass) to resolve the two ratifications left outstanding by the prior pass. v4 ratifications: DOL port 3+2 method split (P1a, 4-0); TraceReader `(count: usize)` signature (P2a, 4-0); `## DispatchOnLanding` spec H2 add (P3a, 4-0; spec-side, no RFC edit); cfdb-fence scope narrowing to singleton infra only (P6b, 4-0); `## RedisDolAdapter` adapter H2 ratification (P13a, 2-2 split-resolved by Captain on workspace-pattern evidence). Post-review-post-review ratifications: port-purity in `orchestration_ports.rs` ratified via local `DolError` enum + `## DolError` spec H2 (P4a-redux, 3-1 RATIFY; rust-systems dissent toward `Box<dyn Error>`); CP-6 pub-widening of `dispatch_brief`/`DispatchContext` formally retracted as anticipatory-not-load-bearing — zero external consumers, current `pub(crate)` already satisfies in-crate test surface (P9a-redux, 4-0 RETRACT). Synthesis at `council/orchestrator-runtime-cleavage/synthesis.md`. v4 folds the 9 council-binding revisions (CP-1 through CP-9).
**Authored:** 2026-05-24 by Captain session. v2 incorporates corrections from three adversarial dry-run sub-agents (rfc-audit, dryrun-1-5, dryrun-6-9): 32 BLOCKERs + 14 FIX + 3 NIT findings resolved. v3 added anti-dead-artifact invariants per operator directive. v4 absorbs the 9 council positions per synthesis. Post-review revisions absorb 5 of 15 post-landing council pass items (10 of 15 ratified as code-only or accept-as-is; no RFC change for those). Post-review-post-review revisions (2026-05-25) resolve the 2 outstanding ratifications from the post-review pass — P4a-redux lands `DolError` in the RFC trait declarations + spec H2, P9a-redux retracts the CP-6 pub-widening.

**Sources:**
- `docs/2026-05-24-orchestrator-runtime-cleavage-discovery.md` (discovery — facts only)
- `specs/concepts/*.md` (39 declared bounded contexts)
- ra-query complexity scan over `crates/*/src/*.rs` (14 offenders ≥ complexity 15 on develop tip 3bf353e)
- DDD + clean-arch specialist sub-agent deliberation (2026-05-24)
- Adversarial dry-run sub-agents (2026-05-24, three passes: rfc-audit / dryrun-1-5 / dryrun-6-9)

## Background

EPIC #968 shrank four named god-fns in `orchestrator-runtime` by 65% in LOC
(`PodmanSpawner::run_agent` body 570 → 137, `daemon::handle_brief` 673 → 330,
`daemon::run` 650 → 182, `seed::seed_m0` 325 → 120). Post-merge ra-query
shows the residual cyclomatic complexity of the same fns is unchanged at
24-28 — the LOC reduction did not reduce control-flow density. The 14
remaining workspace-wide complexity offenders concentrate in
`crates/orchestrator-runtime/src/daemon.rs` (`run` line 643 c28,
`handle_brief` line 1852 c26) and `crates/orchestrator-runtime/src/spawner.rs`
(`pump_events` line 476 c26).

Captain archaeology + offender symptom analysis identified that only
**3 of 14 offenders are symptoms of bounded-context misalignment**
(MIXED): `daemon::run`, `daemon::handle_brief`, `spawner::pump_events`.
The other 11 are internal decomposition or pattern-completion targets,
not architectural concerns.

The architectural diagnosis is bounded-context misalignment, not
function-size: `daemon.rs` (3037 LOC) implicitly implements a sequencer
concept (XREAD intake loop → intake gate chain coordination → anchor
validation → repo materialization → permit acquisition → brief
dispatch → FSM advancement → outcome processing → rework dispatch)
across 7+ existing bounded contexts, with no spec home of its own.
The orchestrator concept itself is undeclared doctrine. graph-specs
cannot enforce equivalence on a context that does not exist in
`specs/concepts/`; the concept accretes responsibilities silently and
becomes the god-module by default.

## Goals

1. Name the missing orchestration concept(s) in `specs/concepts/` so
   graph-specs can enforce equivalence going forward.
2. Relocate cross-context calls out of the three MIXED offenders so
   their resulting purpose maps 1:1 to a single bounded context.
3. Remove direct-infra-dependency leaks in application-layer code via
   port additions in `lifecycle_ports.rs`.
4. Ratify multi-module ownership in five distributed bounded contexts
   via spec edits.
5. Land three cfdb fence rules per boundary so regressions are caught
   at PR time via `arch-check.sh`. Two further rules (redis-streams,
   raw-redis-cmd) are deferred to follow-up RFCs because their scope
   demands cleanup across 25+ sites outside this RFC's bounded
   contexts.
6. **Leave no dead artifacts after every landing step.** Anti-dead
   discipline is per-PR, not end-of-RFC; see invariants below.

## Anti-dead-artifact invariants (binding for every PR in this RFC)

Operator directive (2026-05-24): "No remaining dead code / spec
after". Each landing step MUST satisfy every invariant before merge:

1. **No stub functions left behind by MOVE verbs.** When a function
   relocates from module A to module B, A loses the function
   entirely — no `pub fn foo(args) { B::foo(args) }` aliases, no
   `// moved to B` placeholder comments. If callers in A's
   neighbourhood need access, they import from B. `cargo machete`
   + `cargo clippy -D dead_code` is the enforcement floor.
2. **No orphan spec H2s after MOVE.** When a pub item's owning
   module changes, the spec H2 anchoring that qname is updated in
   the SAME PR to cite the new module path. A spec H2 anchoring a
   qname that no longer exists at the cited path fails
   `graph-specs check`. No exceptions.
3. **No orphan `pub use` re-exports.** Step 2 deletes `lib.rs:47-48`
   re-exports outright; no successor steps re-introduce
   `pub use orchestrator_infra::*` as a "for compatibility" alias.
   Consumers update their imports.
4. **Every new pub item has a same-PR caller.** A new `pub trait`,
   `pub struct`, or `pub fn` introduced in step N MUST have at
   least one in-tree caller in the same PR. The `dead_code` clippy
   lint catches the failure mode; the brief's acceptance command
   includes `-D dead_code`.
5. **Every new spec H2 has a same-PR anchor.** A new `## Concept`
   H2 added in step N MUST anchor a `pub` Rust item that exists at
   the cited module path at the same merge commit. `graph-specs
   check --specs specs/concepts/ --code crates/` is the
   enforcement; `bash scripts/arch-check.sh` runs it.
6. **Every CREATE verb cites the spec section that mandates it.**
   Per `CLAUDE.md ### Spec-cited verbs`: no invented verbs. New
   pub items either anchor an existing H2 or are paired with a
   same-PR H2 addition that the verb cites.
7. **Every removed concept is removed everywhere.** When a moved
   function carries a doc-comment, in-line // TODO, or test
   reference that names the old module path, those references
   update in the same PR. No "(was at daemon.rs:N)" archaeological
   comments left behind.
8. **No alive-but-deferred cfdb violators in touched files.** Steps
   that touch a file MUST also clean every redis_io / redis::cmd
   / podman / direct-Redis violation that becomes visible after the
   touch — i.e. if step 5 touches `spawner.rs`, all five
   `append_trace` callers route via `TraceWriter`; partial cleanup
   forbidden.
9. **Deferred items track to filed issues, not "follow-up RFCs".**
   At RFC merge time the Captain files concrete forge issues for
   each deferred item below; the RFC body cites the issue numbers.
   "Tracked by issue #N" is acceptable; "in a future RFC" is not.

These invariants make `graph-specs check` + `cargo clippy
--workspace --all-targets -- -D warnings -D dead_code` + `cargo
machete` the per-PR enforcement triad. Failing any of the three on
develop tip is a merge blocker, no exceptions, no baseline files.

## Non-goals

- Crate splits. The single-crate `orchestrator-runtime` stays intact
  for this RFC. A Captain-CLI extraction is a candidate for a future
  RFC after this cleavage stabilises.
- god-fn ratchet. EPIC #642 / issue #643 / issue #954 own the
  ra-query `god_fn` rule lifecycle; this RFC clears the architectural
  backlog that lets that rule ratchet from Warn to Blocker in
  diff-mode.
- Function-size reductions for SINGLE-COMPLEX offenders. Those are
  internal decomposition tasks that belong in per-context owning
  modules' own slices, not in this RFC.
- New crates, new traits beyond the three ports declared below.
- Fixing the SETNX-then-XADD race in the DOL emit path. `DolPort`
  inherits the existing race; a separate issue tracks the Lua-script
  rewrite to make verdict emission atomic. (See `## Inherited bugs`.)
- The two deferred cfdb rules `arch-ban-redis-streams-in-application`
  and `arch-ban-raw-redis-cmd-outside-adapter` — separate follow-up
  RFCs.

## New bounded contexts

Two new H2s land in a new spec file `specs/concepts/orchestration.md`:

### `## BriefSequencer`

The component that reads `agentry:briefs` via blocking XREAD,
applies the intake gate chain (delegating to `intake_validation` and
`anchor_resolver`), acquires a per-project concurrency permit from
`permits`, and `tokio::spawn`s one `dispatch_brief` task per accepted
brief. Owns the cursor persistence to `STREAM_INTAKE_CURSOR_KEY`.

Owning module: `crates/orchestrator-runtime/src/daemon.rs` (the
`pub async fn run` body and its direct helpers `boot`,
`initial_intake_cursor`, `acquire_project_permit`, plus
`dispatch_brief` after pub-widening per ## v2 corrections below).

Distinct from:
- `intake_validation` — owns gate rules; `BriefSequencer` delegates to
  it via `validate_intake_full`.
- `permits` — owns permit policy; `BriefSequencer` consumes the API.
- `brief_lifecycle` — owns brief execution after dispatch;
  `BriefSequencer` hands off via `dispatch_brief`.
- `bin/captain.rs::main` — captain CLI sub-command dispatch is a
  DIFFERENT sequencer concept (CLI-shaped, not XREAD-shaped); it is
  EXPLICITLY EXCLUDED from `## BriefSequencer` ownership. A future
  RFC names the captain CLI sequencer; until then `bin/captain.rs`
  remains spec-orphan. The H2 body MUST contain the carve-out clause
  verbatim: "`bin/captain.rs::main` is NOT a `BriefSequencer`; it is
  a CLI sub-command sequencer pending its own spec H2."

### `## DispatchOnLanding`

The post-terminal composition hook invoked once per brief terminal
verdict. Owns the tree of: child-verdict accumulation, verifier
sub-brief synthesis, meta-verdict composition (`compose_meta_verdict`,
`compose_verdict_parts`, `downgrade_empty_rework`,
`children_all_shipped`), and meta-verdict emission for `parent_brief`
chains.

Owning module: `crates/orchestrator-runtime/src/dispatch_on_landing.rs`
(new module, extracted from `daemon.rs:2437-2738`).

H2 body MUST enumerate all six pub item qnames: `dol_on_brief_terminal`,
`on_all_children_resolved`, `compose_meta_verdict`,
`compose_verdict_parts`, `downgrade_empty_rework`,
`children_all_shipped`. Steps 7's verbs widen the last three from
file-private to `pub(crate)` (minimum) for cross-module access by
`tests/daemon_test.rs`.

Distinct from:
- `outcome` — owns `Verdict` shape and persistence; DOL composes
  meta-verdicts and writes them via `outcome`'s API.
- `briefing` — owns Brief structure and `parent_brief` linkage; DOL
  walks the chain at terminal time.

Two ports `DolEmitPort` + `DolRecordPort` (per council CP-1 + CP-2) abstract
the idempotency-guarded write (SETNX + XADD; race inherited from current
code, see `## Inherited bugs`). Trait declarations land in a NEW file
`crates/orchestrator-runtime/src/orchestration_ports.rs` — NOT
`lifecycle_ports.rs` (CCP: orchestration-bounded ports are not
state-stream ports; co-locating them blurs bounded-context closure).
Production impl `RedisDolAdapter` (implements both traits) lands in
`lifecycle_redis.rs`. See `## New ports ### DolEmitPort + DolRecordPort`
below for the trait signatures.

## New ports

### `TraceWriter` (in `lifecycle_ports.rs`)

```rust
#[async_trait]
pub trait TraceWriter: Send + Sync {
    async fn append(
        &mut self,
        brief_id: &BriefId,
        agent_id: &str,
        event: &Event,
    ) -> Result<(), EventSourceError>;
}
```

Owning spec H2: `brief_state_stream.md ## TraceWriter` (new H2, lands
in step 5 with the trait, NOT in step 1).

**Scope expansion from v1, council-revised in v4:** every
`redis_io::append_trace` caller in the workspace routes through
`TraceWriter`, not just `pump_events`. Per council CP-4 (4-lens
convergence), the RFC's pre-enumerated line numbers are STALE; the
step-5 brief verbs MUST re-grep at dispatch time as the source of
truth:

```bash
grep -nE 'redis_io::append_trace' \
    crates/orchestrator-runtime/src/{daemon,spawner,lifecycle_driver}.rs \
    crates/orchestrator-runtime/src/**/*.rs
```

For RFC documentation purposes the count is **11 callers** (clean-arch
r2 grep confirmed at council time): 5 in `spawner.rs`, 5 in `daemon.rs`
(including `setup_brief` at line 1943 missed in v3 prose), 1 in
`lifecycle_driver.rs`. The grep at dispatch is authoritative; the
prose is a sanity check.

Step 5 routes ALL grep-discovered callers behind the port. If any
subset stays direct, the port is theatre and `brief_state_stream.md
## TraceWriter` becomes a partial fence — explicitly forbidden by the
cfdb-and-graph-specs-first-class constraint.

**Compound side-effect (council CP-7):** Production impl
`RedisTraceWriter` fires BOTH `redis_io::append_trace` AND
`delivery::record` on each `append` call. This compound contract MUST
appear in the Rust doc-comment on `TraceWriter::append` (not only in
`outcome.md`) per the §6 Double Faithfulness rule. Step 5 verbs ALSO
introduce a contract test
`crates/orchestrator-runtime/tests/trace_writer_contract_test.rs`
that asserts both side-effects fire on a single `append` call against
`RedisTraceWriter`. The trait + doc-comment + contract test together
close the LSP gap.

**Clone discipline (council CP-8):** `RedisTraceWriter: Clone` (since
`ConnectionManager: Clone` is arc-backed). `background_teardown` at
`spawner.rs:759` takes an OWNED `RedisTraceWriter` (moved in from
`writer.clone()`); no `Arc<Mutex<dyn TraceWriter>>` is introduced
anywhere. Brief acceptance for step 5 must verify zero
`Arc<Mutex<TraceWriter>>` usage.

### `TraceReader` (in `lifecycle_ports.rs`)

```rust
#[async_trait]
pub trait TraceReader: Send + Sync {
    async fn read_range(
        &mut self,
        brief: &BriefId,
        count: usize,
    ) -> Result<Vec<(String, Event)>, EventSourceError>;
}
```

Owning spec H2: `brief_state_stream.md ## TraceReader` (new H2, lands
in step 6 with the trait, NOT in step 1).

Eliminates `daemon.rs:992-1008` raw `conn.xrange_count` returning
`redis::streams::StreamRangeReply`. Production impl `RedisTraceReader`
in `lifecycle_redis.rs`. `messages_by_role_from_trace` is rewritten
to use the port and moves to `lifecycle_driver.rs` (per the DDD
synthesis); the move requires threading `&mut impl TraceReader`
through `handle_brief`'s 340-LOC body — acknowledged as a wider
signature change, NOT a "relocate the body" simplification.

**Signature post-review (council pass P2a, 4-0).** Original v4 draft
declared `read_range(brief_id: &BriefId, start: &str, end: &str)`
mirroring the Redis XRANGE cursor API. The post-review council
ratified `(brief: &BriefId, count: usize)` — `count` matches the
single caller's bounded-prefix read pattern via `redis_io::read_trace_range`
and avoids leaking XRANGE stream-ID cursor semantics through the port
boundary.

### `DolEmitPort` + `DolRecordPort` (in NEW `orchestration_ports.rs`)

Per council CP-1 (3-lens convergence on CCP/bounded-context) + CP-2
(3-lens convergence on ISP). v4 SPLITS the original `DolPort` into two
narrower traits, replaces the `bool` return with a named
`EmitGuardOutcome` enum, and relocates them to a NEW file
`crates/orchestrator-runtime/src/orchestration_ports.rs` (NOT
`lifecycle_ports.rs`). Dissent recorded: clean-arch called the split
premature; vote was 3-1.

```rust
/// Outcome of a SETNX-guarded meta-verdict emission attempt.
/// `FirstClaim` indicates this caller atomically won the idempotency
/// claim and MUST emit the verdict via `emit_meta_verdict` followed
/// by `cleanup_meta_keys`. `AlreadyClaimed` indicates a sibling
/// caller already won the claim — the meta verdict has been (or is
/// being) emitted by another path; this caller MUST skip the XADD.
pub enum EmitGuardOutcome {
    FirstClaim,
    AlreadyClaimed,
}

/// Error surface for the DOL port traits. Two variants: `Backend`
/// for Redis (or infra-helper) failures, `Encode` for verdict JSON
/// serialisation failures. Collocated with the traits per CCP;
/// follows the `lifecycle_ports.rs ::EventSourceError` precedent.
#[derive(Debug, thiserror::Error)]
pub enum DolError {
    #[error("dol backend: {0}")]
    Backend(String),
    #[error("dol encode: {0}")]
    Encode(String),
}

#[async_trait]
pub trait DolEmitPort: Send + Sync {
    /// Atomic SETNX-style claim on the per-meta emission marker.
    /// Returns `FirstClaim` exactly once per `meta_id` per 24h
    /// retention window; subsequent calls return `AlreadyClaimed`.
    async fn try_claim_emit(
        &mut self,
        meta_id: &str,
    ) -> Result<EmitGuardOutcome, DolError>;

    /// Emit the composed meta verdict to `agentry:verdicts`. MUST be
    /// preceded by a successful `try_claim_emit` returning
    /// `FirstClaim` — calling this without a winning claim risks
    /// double-emit.
    async fn emit_meta_verdict(
        &mut self,
        verdict: &Verdict,
    ) -> Result<String, DolError>;

    /// Delete the per-meta helper keys (children_verdicts,
    /// children_pending, verifier_pending, verifier_verdict). Called
    /// AFTER a successful `emit_meta_verdict`. The claim marker is
    /// NOT cleaned up — its 24h TTL is its retention.
    async fn cleanup_meta_keys(
        &mut self,
        meta_id: &str,
    ) -> Result<(), DolError>;
}

#[async_trait]
pub trait DolRecordPort: Send + Sync {
    /// Record a child brief's terminal verdict against its meta:
    /// SREM the brief id from `children_pending` and RPUSH the
    /// verdict JSON onto `children_verdicts`. Returns the remaining
    /// pending count after the SREM so the caller can decide whether
    /// to advance to `on_all_children_resolved`.
    async fn record_child_verdict(
        &mut self,
        meta_id: &str,
        brief_id: &BriefId,
        verdict: &Verdict,
    ) -> Result<i64, DolError>;

    /// Record a verifier brief's terminal verdict against the meta it
    /// verifies: SET `verifier_verdict` + DEL `verifier_pending`.
    /// Caller then invokes the compose path.
    async fn record_verifier_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<(), DolError>;
}
```

Owning spec H2: `orchestration.md ## DispatchOnLanding` (covers the
concept; lands in step 7 with the traits) + `orchestration.md ## DolError`
(error surface; lands in the post-review-post-review pass per P4a-redux).
The production adapter `RedisDolAdapter` (implementing both traits) is
ratified as a top-level H2 `orchestration.md ## RedisDolAdapter` per
the workspace pattern established by `brief_state_stream.md ##
{RedisTraceWriter,RedisTraceReader,RedisEventSource,RedisStateProjector}`
H2s — adapter H2s anchor the production wiring against graph-specs.

**Trait shape post-review (council pass P1a, 4-0).** Original v4 draft
declared a single `try_emit_meta_verdict(meta_brief_id, verdict,
idempotency_ttl_seconds) -> Result<EmitGuardOutcome, EventSourceError>`
and a single `record_child_landed(parent_brief_id, child_brief_id) -> Result<()>`.
The post-review council ratified the landed 3-method `DolEmitPort`
(`try_claim_emit` / `emit_meta_verdict` / `cleanup_meta_keys`) +
2-method `DolRecordPort` (`record_child_verdict` /
`record_verifier_verdict`) as a more faithful ISP decomposition: the
original single-method `try_emit_meta_verdict` fused claim + emit +
cleanup, which made the `AlreadyClaimed` short-circuit path ambiguous
about whether helper keys had been cleaned up.

**Error type post-review-post-review (council pass P4a-redux, 3-1
RATIFY).** The post-review P1a landing shifted the error type from
`EventSourceError` to `orchestrator_infra::Result<T>` to match a
purported workspace-wide infra-error pattern. The post-review-post-review
pass found that pattern claim mis-stated: `lifecycle_ports.rs` uses
LOCAL `EventSourceError` + `StateProjectorError` enums, NOT the
infra alias, so the actual workspace pattern is context-local error
enums collocated with the trait. P4a-redux ratifies that the DOL ports
follow the same pattern: a local `DolError` enum in
`orchestration_ports.rs` with `Backend` + `Encode` variants. The
`RedisDolAdapter` impl propagates via `?` through `impl From<redis::RedisError>`,
`impl From<serde_json::Error>`, and `impl From<orchestrator_infra::Error>`
for `DolError`. The DOL reducer callers in `crate::dispatch_on_landing`
convert back to `orchestrator_infra::Error` at the call boundary via
a local `pub(crate) fn dol_to_infra` helper — the Rust orphan rule
forbids a direct `impl From<DolError> for orchestrator_infra::Error`
in either crate without a circular dep, so a boundary helper carries
the conversion. Rust-systems dissented toward `Box<dyn Error>` for
zero spec-H2 cost; outvoted on closed-discriminant grounds (callers
lose pattern-matching, ubiquitous language drops).

The SETNX-then-XADD race remains an inherited bug (see `## Inherited
bugs`); the 3-method split does not fix it but exposes the
claim/emit/cleanup phases so a future Lua-script atomic rewrite can
replace `try_claim_emit + emit_meta_verdict` with a single guarded
write.

## MIXED offender relocation maps

### `daemon.rs::run` (line 643, complexity 28)

**Stays in `BriefSequencer` context:**
- `redis_io::read_next_brief` call + cursor persistence
  (`daemon.rs:661-673`).
- `acquire_project_permit` call (`daemon.rs:796-800`).
- `tokio::spawn(dispatch_brief(...))` (`daemon.rs:801-813`).

**Leaves to `intake_validation` context:**
- Post-`Accept` anchor-validation block (`daemon.rs:710-784`) —
  including the `materialize_for_brief` call, the
  `validate_brief_contract_for_target` call, and the
  `emit_brief_rejected` / `Verdict::new(VerdictKind::Failed)` failure
  paths. These belong inside a unified
  `intake_validation::validate_intake_full` entry point that calls
  the existing `validate_intake` (gates 1-5) and then the anchor +
  contract validation as gate 6.
- `backfill_body_key` call (`daemon.rs:792`) — fires from inside
  `validate_intake_full` on Accept return.

**Post-relocation complexity estimate:** ~14-16 cyclomatic.
Marginal reduction; the irreducible control-flow remains in the
XREAD-validate-permit-spawn loop. The architectural win is
bounded-context purity, not raw cyclomatic decrease. NOT a
complexity-15-threshold pass; the `god_fn` rule (in diff-mode) would
still flag this fn if pre-existing — but it WOULD pass on the
post-relocation `daemon::run` because the cleanup is in-PR.

**pub-widening required for cross-step anchor resolution (council
CP-6):** `dispatch_brief` widens from `pub(crate)` (current) to `pub`.
Per CLAUDE.md `### Quality-sensitive brief verb-narrowing`, the
widening verb's `pub justification` line: "downstream graph-specs
equivalence against `orchestration.md ## BriefSequencer` requires
the qname to be pub-visible." The actual call site (the only one) is
`daemon::run` at line 801, intra-crate; widening to `pub` has zero
new external consumers but is required for spec-equivalence.

**`DispatchContext` widens with `dispatch_brief` (council CP-6):**
`DispatchContext` is `pub(crate)` at `daemon.rs:429`. A `pub fn
dispatch_brief(ctx: DispatchContext)` triggers `pub_in_private_type`
under `cargo clippy -D warnings`. Step 8 brief verbs MUST widen
`DispatchContext` to `pub` alongside `dispatch_brief`. Same `pub
justification` rationale: graph-specs tooling constraint, not a new
public API.

### `daemon.rs::handle_brief` (line 1852, complexity 26)

**Stays in `brief_lifecycle` context (under the proposed new
`## TeamOrchestrationLoop` H2):**
- `compute_ready` (`daemon.rs:1911`), `prepare_runs` (`daemon.rs:1929`),
  `fan_out_runs` (`daemon.rs:1941`), `process_outcomes`
  (`daemon.rs:1948`), `dispatch_reworks` (`daemon.rs:1979`),
  `await_fsm_settled` barrier (`daemon.rs:2008+`).

**Leaves to `brief_state_stream` (via `TraceReader` port):**
- `messages_by_role_from_trace` body (`daemon.rs:992-1008`) — moves
  to `lifecycle_driver.rs` as a `TraceReader::read_range`-backed
  helper. Threading: `handle_brief` gains a `&mut impl TraceReader`
  parameter; spawner production composition root constructs
  `RedisTraceReader` once per brief.

**Leaves to `lifecycle_driver` (consolidated close):**
- `write_team_terminal_state` + `emit_terminal_verdict` calls at
  `daemon.rs:2103, 2120-2128, 2148` — collapse into a new
  `lifecycle_driver::close_team_brief(brief_id, state)` that wraps
  both the `:state` write and the verdict emission under the existing
  SETNX guard at `agentry:brief:{id}:verdict_emitted` (24h TTL). The
  composite path is documented as preserving the existing
  `LUA_PROJECTOR_WRITE` Lua script invariants (state log XADD + state
  SET + cursor SET); the verdict XADD remains a separate Redis
  command. The atomicity gap is acknowledged inherited; see
  `## Inherited bugs`.

**Post-relocation purpose:** `handle_brief` walks the ready-set DAG
one iteration at a time, delegating inbox reconstruction and terminal
writes to dedicated helpers. Returns the final `VerdictKind`.

### `spawner.rs::pump_events` (line 476, complexity 26)

**Stays in `spawner` context (file-private helper):**
- `BufReader::lines()` loop + `reader.next_line()`.
- `outbox`, `findings` accumulation.
- Terminal detection (`ev.is_terminal()`).
- `permit_violation` kill path (`spawner.rs:511-528`) — kept; the
  `tokio::process::Command::new("podman")` invocation is replaced by
  the same `Executor::stop` abstraction `finalize` uses.

**Leaves to `brief_state_stream` (via `TraceWriter` port):**
- `redis_io::append_trace` calls at `spawner.rs:521, 543` (inside
  `pump_events`); `:386` (SpawnRequested, in `run_agent`); `:699,
  :759` (in `finalize`/teardown). All five call sites move behind
  the port.
- `delivery::record` calls at `spawner.rs:522, 544` — collapsed into
  the `RedisTraceWriter` impl so the conformist call from spawner to
  `outcome` is fired once per trace event from inside the adapter.

`pump_events` and its callers gain a `&mut impl TraceWriter`
parameter. Borrow shape: passed as `&'a mut dyn TraceWriter` via
`RunAgentCtx<'a>` requires either (a) a single mutable borrow per
agent lifetime, or (b) interior mutability on the writer (Mutex/etc).
**v2 decision: (a) — single mutable borrow.** The writer is
constructed once per `run_agent` invocation, threaded into
`RunAgentCtx<'a>` as a mutable field. Each agent owns its writer
across the agent's lifetime; cross-agent contention is impossible by
construction.

**Post-relocation purpose:** `pump_events` is the agent stdout parser:
read lines, enforce permit, accumulate outbox/findings, stop on
terminal. All Redis side-effects injected via `TraceWriter`.

## Distributed-context spec ratifications

| Spec file | Edit |
|---|---|
| `brief_lifecycle.md` | UNCHANGED in v4. v3 proposed `## TeamOrchestrationLoop` here; council CP-3 (3-lens convergence) moves it to `orchestration.md ## BriefExecutionDriver` instead. `brief_lifecycle.md` stays scoped to pure FSM concerns. List `lifecycle_driver.rs` + `lifecycle_ports.rs` + `lifecycle_redis.rs` + `daemon_resume.rs` + `reaper_ports.rs` + `reaper_redis.rs` as owning modules of the existing H2s (no new H2). |
| `orchestration.md` (NEW) | Per council CP-3 in v4: add `## BriefExecutionDriver` H2 anchoring `daemon::handle_brief`'s pub surface (covers `compute_ready`, `prepare_runs`, `fan_out_runs`, `process_outcomes`, `dispatch_reworks`, `await_fsm_settled`). Lands in step 8 with the `handle_brief` anchor work. Also covers `## BriefSequencer` (step 8, `daemon::run`) and `## DispatchOnLanding` (step 7, `dispatch_on_landing.rs`). |
| `brief_state_stream.md` | Fix stale `lifecycle.rs` module path → `lifecycle_redis.rs` (lands step 1, doctrine-only fix). `## TraceWriter` + `## TraceReader` H2s land in steps 5 and 6 respectively, WITH their traits. Add `reaper_ports.rs` + `reaper_redis.rs` as sub-adapter modules + `delivery.rs` cross-ref to `outcome` (lands step 1). |
| `orchestration.md` (Adapter H2 — post-review P13a, council 4-0 split-resolved by Captain on workspace-pattern evidence) | Add `## RedisDolAdapter` H2 anchoring the production adapter that implements both `DolEmitPort` and `DolRecordPort`. Workspace pattern: `brief_state_stream.md` already carries `## RedisTraceWriter`, `## RedisTraceReader`, `## RedisEventSource`, `## RedisStateProjector` adapter H2s — `## RedisDolAdapter` is the symmetric ratification. Lands with the post-review integration commit. |
| `intake_validation.md` | Per council CP-5 in v4: add `## ValidateIntakeFull` H2 covering the unified gate entry point, but anchored via BEHAVIOR-ANCHOR (a test that exercises gates 1-6 end-to-end), NOT a `Cfdb` qname anchor. This avoids pub-widening `validate_intake` which would expose `&mut ConnectionManager` in a graph-specs-anchored signature. `validate_intake` stays `pub(crate)`. Future broader cleanup tracked by #1041. Lands in step 8. |
| `lessons.md` | Under `## LessonStore`, cite module paths `orchestrator_infra::lesson_store_redis` (Redis adapter) and `orchestrator_runtime::memory_init` (Meilisearch init scaffold). Lands step 1. |
| `monitoring.md` | Cite implementing modules `watchdog.rs`, `orchestrator-infra/transcript.rs`. Add Published-Language callout for `orchestrator-dashboard/` as conformist consumer. Lands step 1. |
| `dreaming.md` | Add file path `fleet_idle_tracker.rs` to the existing fully-qualified-fn citation; otherwise complete. Lands step 1. |
| `outcome.md` | Add one-line declaration: "Spawner is a conformist caller of `delivery::record` via the `TraceWriter` port — fires the write best-effort on every trace event and discards errors." Lands step 5 with `TraceWriter`. |

## cfdb rules added (3, down from 5)

**Fence-scope clarification (council pass P6b, 4-0).** The
`arch-ban-adapter-construction-in-lib` fence targets **singleton
infra adapters** whose construction belongs in the composition root
(`bin/orchestratord.rs`) — `LocalPodmanExecutor::new`,
`RedisInventory::new`, `RedisReaperSink::new`. Per-brief adapter
construction at the dispatch boundary (`RedisTraceWriter::new`,
`RedisTraceReader::new`, `RedisDolAdapter::new`,
`RedisStateProjector::new` — constructed inside `daemon::dispatch_brief`
and adjacent helpers, one instance per brief) is **architecturally
distinct** and explicitly OUT of the fence's scope. The CP-8
`Clone`-discipline ratification (per-call `conn.clone()` on the
Arc-multiplexed `ConnectionManager`) is the load-bearing structural
invariant for the per-brief case; the fence is not.

| Rule | Pattern | Owning spec | Lands with |
|---|---|---|---|
| `arch-ban-connectionmanager-in-ports.cypher` | `:Use { module =~ "redis.*", target =~ ".*ConnectionManager" }` in `*_ports.rs` files. Pattern matches use-graph nodes if cfdb captures them; fallback is `:Item { file =~ ".*_ports\\.rs$", uses =~ ".*ConnectionManager.*" }`. v2 NOTE per dry-run: requires verifying cfdb schema supports the matched node type. If schema gap exists, rule reduces to `:Literal { value="ConnectionManager", is_test=false, file=~"_ports.rs$" }` — partial coverage. | `brief_state_stream.md ## EventSource` | Step 9a |
| `arch-ban-adapter-construction-in-lib.cypher` | `:CallSite { callee_path = "new", target_qname =~ ".*Inventory|.*Sink|.*Executor", file =~ "(lib\\.rs$|boot)" }`. cfdb-schema constraint: `:CallSite` may lack receiver-type today (per `arch-ban-podman-outside-spawner.cypher:27`). Fallback: `:Literal { value =~ "RedisInventory::new|RedisReaperSink::new|LocalPodmanExecutor::new" }`. **Scope (P6b ratified):** singleton infra adapters only; per-brief `Redis{TraceWriter,TraceReader,DolAdapter,StateProjector}::new` at the dispatch boundary is legitimate and unfenced. | `spawner.md ## Executor` | Step 9b (after step 3 clears existing constructions) |
| `arch-ban-dol-callers.cypher` | `:CallSite { callee_path IN ['dol_on_brief_terminal', 'compose_meta_verdict'] }`, joined to caller via `[:INVOKES_AT]`. Exempts callers inside `dispatch_on_landing.rs` (intra-module recursive helper calls) plus standard `is_test = false` filter. The single in-daemon caller is `daemon::dispatch_brief`'s terminal-handler hook (lines ~669 + ~693); after RFC v4 step 9c landing the daemon-side blanket exemption is permitted because the file-scope exemption covers all legitimate callers and the `is_test` filter handles the integration-test surface. **Callee-path list post-review (P1a ratified):** the rule enumerates only the two `pub` reducer entry points; the internal helpers (`compose_verdict_parts`, `downgrade_empty_rework`, `children_all_shipped`, `on_all_children_resolved`) became `pub(crate)` during landing and are no longer cross-module callable, so listing them in the fence is redundant. The original v4 enumeration also referenced `try_emit_meta_verdict` and `record_child_landed`; those names were superseded by the post-review P1a-ratified `DolEmitPort`/`DolRecordPort` 3+2 method split (`try_claim_emit` / `emit_meta_verdict` / `cleanup_meta_keys` + `record_child_verdict` / `record_verifier_verdict`). The fence does not need to enumerate trait methods — calls flow through the trait dispatch and are already abstracted at the port boundary; the fence's job is to prevent direct calls to the free reducer entry points, which it does. | `orchestration.md ## DispatchOnLanding` | Step 9c (after step 7 extracts) |

**Deferred to follow-up RFCs (not in this RFC's scope):**
- `arch-ban-redis-streams-in-application.cypher` — 7+ pre-existing
  violators outside this RFC's contexts (bin/orchestrator.rs:194,
  cli_agents.rs:48, projector.rs:24/90,
  executor/localpodman.rs:108, meta_captain_dispatcher.rs:24,
  dream_listener.rs:21, watchdog.rs:437/447). Cleanup scope exceeds
  this RFC; defer to a sweep-style follow-up.
- `arch-ban-raw-redis-cmd-outside-adapter.cypher` — 18+ pre-existing
  `redis::cmd(` callsites + cfdb schema gap (no receiver-type
  matching). Defer to follow-up that either expands cfdb schema or
  defines per-command literal proxies.

Every shipping rule lands with zero pre-existing violations after the
corresponding code move in its sequenced slice. No baseline files. No
allowlists.

## Inherited bugs (acknowledged, not fixed)

In-place refactoring doctrine forbids fixing bugs not ratified for
fixing in scope. The following bugs are inherited by post-relocation
code AS-IS; separate issues track each fix:

1. **DOL emit SETNX-then-XADD race — RESOLVED in #1038.**
   `daemon.rs:2645-2660` did `SET NX EX` followed by
   `XADD agentry:verdicts` as two distinct round trips. If the
   daemon crashed between, SETNX persisted for 24h but the verdict
   never appeared. The post-review-ratified 3-method `DolEmitPort`
   (council CP-2 + post-review P1a) made the phases explicit
   (`try_claim_emit` → `emit_meta_verdict` → `cleanup_meta_keys`)
   but preserved the race across the phase split. #1038 collapsed
   the two write-side methods into one EVAL-backed atomic call
   (`try_emit_meta_verdict(meta_id, verdict)`) backed by
   `LUA_DOL_EMIT_ATOMIC` in `lifecycle_redis.rs`;
   `EmitGuardOutcome::FirstClaim` now carries the XADD entry id
   (`verdict_stream_id`) for trace correlation. Cleanup
   (`cleanup_meta_keys`) stays separate per P1a's cleanup-ambiguity
   rationale. Race window: zero.
2. **handle_brief terminal dual-writer.** Both
   `lifecycle_driver::projector_task` and `daemon::handle_brief` can
   write terminal state + verdict, guarded by SETNX at
   `agentry:brief:{id}:verdict_emitted`. The consolidated
   `close_team_brief` helper preserves this dual-writer shape; if
   the LUA_PROJECTOR_WRITE script doesn't atomically also XADD the
   verdict, the race window remains. Verify in step 8's brief verbs
   whether the existing Lua script covers the composite path; if
   not, file a follow-up to extend it.

## Landing sequence (v2)

Each numbered step is one PR / brief, dispatched into
`agentry-self-host-v0` with verbs cited per `CLAUDE.md ##
Brief discipline ### Spec-cited verbs`. Spec H2s land WITH their
backing code in the same PR (not as a separate doctrine step), so
graph-specs equivalence is satisfied at every merge.

1. **Spec scaffolding — RFC merge + stale-path fix + distributed
   context citations.** Create `specs/concepts/orchestration.md`
   with H1 + introductory prose only (NO H2s yet — they land with
   their backing code in steps 5-8). Fix `brief_state_stream.md`
   stale path reference (`lifecycle.rs` → `lifecycle_redis.rs`).
   Add distributed-context citations to `lessons.md`,
   `monitoring.md`, `dreaming.md`. Behavior anchor: a new
   `tests/specs_orchestration_smoke.rs` that asserts the file
   exists and parses as markdown. NO code moves.

2. **Remove `lib.rs:47-48` re-exports.** Delete
   `pub use orchestrator_infra::{redis_io, transcript}; pub use
   orchestrator_infra::{Config, Error, RedisConfig, Result};`.
   Update enumerated consumers:
   - `bin/orchestratord.rs:7` `use orchestrator_runtime::redis_io;`
     → `use orchestrator_infra::redis_io;`
   - `bin/orchestratord.rs:8` (which also imports `daemon`) — split
     into `use orchestrator_runtime::daemon;` +
     `use orchestrator_infra::Config;`
   - `bin/orchestratord.rs:19, :59` return type
     `orchestrator_runtime::Result<()>` →
     `orchestrator_infra::Result<()>`
   - All 18 test files in `crates/orchestrator-runtime/tests/*.rs`
     that import via `orchestrator_runtime::{Config|Error|RedisConfig|
     redis_io|transcript}`. Enumerated in step 2's brief verb list
     by running `grep -l 'orchestrator_runtime::\(redis_io\|transcript\|Config\|Error\|RedisConfig\|Result\)' crates/orchestrator-runtime/tests/*.rs`
     at brief-authoring time.

   Anchor: `Cfdb { qname: "orchestrator_runtime" }` (crate root).
   Quality-sensitive: `lib.rs` is NOT on the canonical list, but
   the 22 consumer files include test files; brief verbs use a
   single `UPDATE-all-consumers` verb with `find/grep` reproducer.

3. **Move adapter construction out of `daemon::boot` into
   `bin/orchestratord.rs`.**
   - `RedisInventory::new(conn.clone())` + `RedisReaperSink::new(conn.clone())`
     (`daemon.rs:198-199`) move to `bin/orchestratord.rs`.
   - `LocalPodmanExecutor::new(conn.clone(), *verifying_key)`
     (`daemon.rs:234`) moves to `bin/orchestratord.rs`.
   - `boot`'s signature gains `inventory: impl BriefInventory + 'static`,
     `sink: impl ReaperSink + 'static`, `executor: impl Executor + 'static`
     parameters. The `signing_key`/`verifying_key` loading also
     moves to the binary because executor construction needs the
     verifying key.
   - `daemon::run`'s signature gains the same parameters and
     forwards them into `boot`.
   - Integration test `tests/daemon_test.rs` updated to construct
     test doubles for the new parameters.
   - `scripts/arch-check.sh:84-115` reaper-connection-isolation
     fence: re-point from `daemon.rs` to
     `bin/orchestratord.rs` OR move the `connect()`-as-dedicated-
     connection-for-reaper invariant into the new
     `arch-ban-adapter-construction-in-lib.cypher` rule (step 9b)
     scope.

   Quality-sensitive narrowing (daemon.rs is on the canonical list):
   - RETURN TYPES: `boot` continues to return `Result<DaemonContext>`,
     `run` continues to return `Result<()>`.
   - LOOP SEMANTICS: n/a for construction.
   - REGEX ANCHORING: n/a.
   - pub JUSTIFICATION: new parameters use `impl Trait + 'static`
     bounds; bounds are minimal needed for ownership transfer to
     `tokio::spawn`ed tasks.

4. **Extract `messages_by_role_from_trace` raw redis call** to
   `redis_io::read_trace_range`. `messages_by_role_from_trace`
   continues to live in `daemon.rs` for now; only its raw
   `conn.xrange_count` (`daemon.rs:998`) extracts. Step 4 wires the
   only caller (which is `messages_by_role_from_trace` itself) in
   the same PR to avoid `dead_code` clippy. Step 6 then moves
   `messages_by_role_from_trace` to `lifecycle_driver.rs` behind
   `TraceReader`. Anchor: `Cfdb { qname:
   "orchestrator_infra::redis_io::read_trace_range" }` (new pub fn,
   anchored on the enclosing module per `CLAUDE.md ### Contract
   anchor pattern`).

5. **Introduce `TraceWriter` port** in `lifecycle_ports.rs`. Lands
   the `## TraceWriter` H2 in `brief_state_stream.md` IN THE SAME
   PR. Add `RedisTraceWriter` impl in `lifecycle_redis.rs` with
   `#[derive(Clone)]` (council CP-8 — `ConnectionManager: Clone`
   makes this trivial). Add `outcome.md` declaration: "Spawner is a
   conformist caller of `delivery::record` via the `TraceWriter`
   port." Thread `&mut impl TraceWriter` through `RunAgentCtx<'a>`;
   `background_teardown` at `spawner.rs:759` takes an OWNED
   `RedisTraceWriter` (moved in from `writer.clone()`). NO
   `Arc<Mutex<>>` is introduced — brief acceptance must verify zero
   `Arc<Mutex<TraceWriter>>` usage workspace-wide.

   **Caller fan-out (council CP-4 — re-grep at dispatch):** the
   brief verbs MUST run `grep -nE 'redis_io::append_trace'
   crates/orchestrator-runtime/src/**/*.rs` at brief-authoring time
   and route EVERY discovered caller through the port. Pre-enumerated
   count (clean-arch r2): 11 sites (5 in spawner.rs, 5 in daemon.rs
   including `setup_brief`, 1 in lifecycle_driver.rs). Treat the
   prose count as a sanity check; the grep is authoritative.

   **Compound contract artifacts (council CP-7 + CP-9):**
   - Rust doc-comment on `TraceWriter::append` declaring the
     compound side-effect (trace append + delivery record fire
     together).
   - NEW test file
     `crates/orchestrator-runtime/tests/trace_writer_contract_test.rs`
     with two assertions: (1) `RedisTraceWriter::append` writes a
     trace entry to `agentry:brief:<id>:trace`; (2) the same call
     writes a delivery record to `agentry:delivery:<id>`. This is
     the §6 Double Faithfulness contract test.

   Quality-sensitive narrowing (lifecycle_ports.rs is on the
   canonical list):
   - RETURN TYPES: `Result<(), EventSourceError>` — re-use existing
     enum from `lifecycle_ports.rs:36`; do NOT introduce a new
     error type. Justification: writer error path is the same
     surface as the existing `EventSource` error path.
   - LOOP SEMANTICS: `pump_events`' loop uses `await?` on the new
     `writer.append(...)` — short-circuit on first failure. This
     MATCHES current `spawner.rs:521` (`await?`) but DIVERGES from
     current `:759` (warn-and-continue with `let _ = ...`). v2
     decision: post-port, all callers short-circuit. The warn-and-
     continue at `:759` is upgraded to short-circuit because the
     write is best-effort for delivery but load-bearing for trace;
     existing inconsistency was a bug.
   - REGEX ANCHORING: n/a.
   - pub JUSTIFICATION: `pub trait TraceWriter` + `#[derive(Clone)]
     pub struct RedisTraceWriter` — required for graph-specs
     equivalence to `brief_state_stream.md ## TraceWriter` and for
     the owned-Clone borrow resolution per CP-8.

6. **Introduce `TraceReader` port** in `lifecycle_ports.rs`. Lands
   `## TraceReader` H2 in `brief_state_stream.md` SAME PR. Add
   `RedisTraceReader` impl in `lifecycle_redis.rs`. Move
   `messages_by_role_from_trace` from `daemon.rs` to
   `lifecycle_driver.rs`. Thread `&mut impl TraceReader` through
   `handle_brief`'s body (this is a wider signature change than
   "relocate the body" — explicitly acknowledged).

   Quality-sensitive narrowing (lifecycle_ports.rs + daemon.rs both
   on canonical list):
   - RETURN TYPES: `Result<Vec<(String, Event)>, EventSourceError>`
     — Vec of (agent_id, event) pairs. Justification: matches the
     existing `XREAD` reply shape; no new type.
   - LOOP SEMANTICS: read_range is non-iterative; the caller
     accumulates into HashMap. No `?` in a loop.
   - REGEX ANCHORING: n/a.
   - pub JUSTIFICATION: `pub trait TraceReader` — graph-specs
     equivalence requirement.

7. **Extract `dol_*` functions** (`daemon.rs:2437-2738`) into
   `dispatch_on_landing.rs`. Lands `orchestration.md ## DispatchOnLanding`
   H2 SAME PR with the 6 enumerated pub item qnames. Per council
   CP-1 + CP-2 (v4): CREATE NEW file
   `crates/orchestrator-runtime/src/orchestration_ports.rs` (NOT
   `lifecycle_ports.rs`) and introduce TWO traits:
   `DolEmitPort` + `DolRecordPort` (split per ISP). Replace the
   `bool` return on the meta-verdict emission with a named
   `EmitGuardOutcome { FirstClaim, AlreadyClaimed }` enum
   (ubiquitous-language). **Post-review (council pass P1a, 4-0):**
   the v4 single-method draft for `DolEmitPort` was refined to a
   3-method shape (`try_claim_emit` / `emit_meta_verdict` /
   `cleanup_meta_keys`) and `DolRecordPort` to a 2-method shape
   (`record_child_verdict` / `record_verifier_verdict`); the
   return-type alias shifted from `Result<T, EventSourceError>` to
   `orchestrator_infra::Result<T>` to match the workspace-wide infra
   error pattern.
   Production impl `RedisDolAdapter` in
   `lifecycle_redis.rs` implements BOTH traits. Widen
   `compose_verdict_parts` (`daemon.rs:2686`) +
   `downgrade_empty_rework` (`daemon.rs:2721`) to `pub(crate)` for
   cross-module access; widen `dol_on_brief_terminal` to `pub` for
   graph-specs equivalence. `tests/daemon_test.rs` imports
   `compose_meta_verdict` directly from `dispatch_on_landing`
   post-review (no `lib.rs` re-export).

   Quality-sensitive narrowing (daemon.rs + orchestration_ports.rs):
   - RETURN TYPES: the meta-verdict emission entry point returns
     `orchestrator_infra::Result<EmitGuardOutcome>` (council CP-2 +
     post-review P1a — replaces `bool` and `EventSourceError`). The
     enum's `FirstClaim` documents which attempt claimed the SETNX
     guard; `AlreadyClaimed` documents idempotency-preserved no-op.
     The SETNX-then-XADD race remains inherited (see `## Inherited
     bugs`); the enum does not paper over it.
   - LOOP SEMANTICS: DOL is non-iterative composition.
   - REGEX ANCHORING: n/a.
   - pub JUSTIFICATION: `pub trait DolEmitPort`,
     `pub trait DolRecordPort`, `pub enum EmitGuardOutcome`, and
     `pub fn dol_on_brief_terminal` — graph-specs equivalence; the
     four sibling DOL helpers widen to `pub(crate)` only.
   - INHERITED BUG: documented in `EmitGuardOutcome` doc-comment.
     See `## Inherited bugs`.

8. **Relocate post-`Accept` anchor-validation block** from
   `daemon::run` into `intake_validation::validate_intake_full`.
   Lands `intake_validation.md ## ValidateIntakeFull` H2 SAME PR
   with the new function. Per council CP-5 (v4): the H2 anchors via
   BEHAVIOR-ANCHOR (a test that exercises gates 1-6 end-to-end), NOT
   via a `Cfdb` qname anchor; `validate_intake` STAYS `pub(crate)`
   so its `&mut ConnectionManager` does not leak through a
   spec-anchored `pub` signature. Broader cleanup (introducing an
   `IntakePort` to invert the dependency) tracked by
   #1041. Per council CP-3 (v4): Lands
   `orchestration.md ## BriefExecutionDriver` H2 SAME PR for
   `handle_brief` (NOT `brief_lifecycle.md ## TeamOrchestrationLoop`
   as v3 said). Lands `orchestration.md ## BriefSequencer` H2 SAME
   PR for `daemon::run`. Widen `materialize_for_brief` from
   `pub(crate)` to `pub`, `dispatch_brief` from `pub(crate)` to
   `pub` AND `DispatchContext` from `pub(crate)` to `pub` (council
   CP-6 — required for `pub_in_private_type` clippy under `-D
   warnings`), `emit_brief_rejected` from `pub` (already) — verify.

   Post-relocation complexity estimate for `daemon::run`: ~14-16
   cyclomatic. Marginal reduction; the architectural win is
   bounded-context purity, not raw cyclomatic decrease.

   Quality-sensitive narrowing (daemon.rs + intake_validation.rs):
   - RETURN TYPES: `validate_intake_full` returns
     `Result<IntakeOutcome>` — same shape as existing
     `validate_intake`, extended with the new gate-6 anchor failure
     path. Justification: preserves existing caller's match arms.
   - LOOP SEMANTICS: post-Accept block uses `?` propagation in
     `validate_intake_full`; `daemon::run` continues to `continue`
     on `Rejected`. The transformation from `continue` (in `run`)
     to `?` (in `validate_intake_full`) is semantically equivalent
     because `validate_intake_full` returns `Rejected` and `run`
     continues on `Rejected`.
   - REGEX ANCHORING: n/a.
   - pub JUSTIFICATION: pub-widenings on `validate_intake`,
     `materialize_for_brief`, `dispatch_brief` are required for
     graph-specs equivalence to the new H2s. Justification line:
     "intra-crate caller surface unchanged; widening required for
     spec equivalence — zero new external consumers."

9. **Land cfdb rules** one per PR. Order:
   - 9a — `arch-ban-connectionmanager-in-ports.cypher`. Pre-existing
     violations expected: 0 today (verify by grep — current
     `lifecycle_ports.rs` has zero `ConnectionManager` references
     beyond doc-comment, which `:Literal` does NOT capture).
     Schema risk: if cfdb's `:Use` model is unavailable, fall back
     to `:Literal { value="ConnectionManager" }` which partially
     covers.
   - 9b — `arch-ban-adapter-construction-in-lib.cypher`. Pre-existing
     violations: 0 after step 3 lands.
   - 9c — `arch-ban-dol-callers.cypher`. Pre-existing violations: 0
     after step 7 lands. Exemption list spelled out file-by-file.

Each cfdb rule lands as one PR per the existing convention.

## Out of scope (tracked by filed issues, not "follow-up RFCs")

Per `## Anti-dead-artifact invariants` #9: each item below has a
filed forge issue. Placeholders were replaced with concrete issue
numbers at council ratification (2026-05-24).

- **Captain-CLI crate extraction** (`Cluster E` per discovery doc) —
  tracked by issue #1032. Compile-cost
  re-measurement runs after this RFC's steps 1-9 land; the issue
  decides extraction on the post-RFC data.
- **`bin/captain.rs::main` spec ownership** — tracked by issue
  #1033. `## BriefSequencer` v2 carve-out
  explicitly excludes captain CLI sequencing; the tracking issue
  files `specs/concepts/captain_cli.md` covering captain's
  command surface (consumes `cli_*` modules + sub-commands).
- **BORDERLINE offenders** `bin/captain.rs::main` (c18) and
  `agentry-role-runtime/claude.rs::stream_claude_inner` (c17) —
  tracked by issue #1034. Pattern-completion
  and internal-decomposition slices; ride the `god_fn` Warn surface
  per #643/#954 once that rule lands.
- **9 SINGLE-COMPLEX offenders** (`projector_task`,
  `init_meilisearch_indexes`, `build_forward_workspace_deps`,
  `extract_last_tool_call`, `reaper_ports::tick`,
  `trace_tail_shows_terminal_shipped`, `validators::run`,
  `lifecycle_redis::next`, `scan_allowed_names_block`) — each
  tracked by an issue per owning context's maintainer. Issue list
  filed under #1035 (9 issues).
- **god_fn ra-query rule diff-mode ratchet** (#643/#954 → Slice 4
  Blocker). Independent timeline; enabled by this RFC clearing
  architectural backlog. Already filed: #643 (Slice A), #954
  (Slice B).
- **`arch-ban-redis-streams-in-application.cypher`** — 7+
  pre-existing violators outside this RFC's contexts
  (bin/orchestrator.rs:194, cli_agents.rs:48, projector.rs:24/90,
  executor/localpodman.rs:108, meta_captain_dispatcher.rs:24,
  dream_listener.rs:21, watchdog.rs:437/447). Tracked by issue
  #1036 with the violator file:line list
  enumerated.
- **`arch-ban-raw-redis-cmd-outside-adapter.cypher`** — 18+
  pre-existing violators + cfdb schema gap (no receiver-type on
  `:CallSite`). Tracked by issue #1037 with
  two sub-tasks: (a) extend cfdb schema for call-receiver
  matching, OR (b) define per-command literal proxies. Violator
  list enumerated in issue body.
- **DOL emit atomicity fix** (SETNX-then-XADD → Lua script). See
  `## Inherited bugs` #1. Tracked by issue #1038.
- **handle_brief terminal dual-writer Lua extension.** See
  `## Inherited bugs` #2. Tracked by issue
  #1039.
- **`spawner::preflight` projector construction** at
  `spawner.rs:309-310` (per dry-run finding). Tracked by issue
  #1040. Requires threading a
  `StateProjector` reference through `RunAgentCtx`, which is a
  wider signature change than this RFC absorbs.
- **`IntakePort` abstraction for `validate_intake`** (per council
  CP-5 v4). `validate_intake` at `intake_validation.rs:229` takes
  `&mut ConnectionManager` in its `pub(crate)` signature; v4 keeps
  it `pub(crate)` and uses a behavior-anchor for graph-specs
  equivalence on `validate_intake_full` (the wrapper). Broader
  fix — introducing an `IntakePort` to invert the dependency,
  letting `validate_intake` accept `&mut impl IntakePort` instead
  of the raw connection — tracked by #1041.
- **`DolPort` ISP split timing** (council CP-2 dissent — clean-arch
  position). v4 adopts the split now; clean-arch's "premature
  abstraction" dissent is recorded in
  `council/orchestrator-runtime-cleavage/synthesis.md ## Dissent
  #1` for future revisit if the two narrower traits prove
  over-segregated. No follow-up issue filed; the dissent is the
  audit trail.

**Council ratification gate (satisfied 2026-05-24):** all 10
tracking issues filed — #1032, #1033, #1034, #1035, #1036, #1037,
#1038, #1039, #1040, #1041. No `#TBD-*` placeholders remain in the
out-of-scope list.

## Risks

1. **`emit_terminal_verdict` dual-writer.** Today both
   `lifecycle_driver::projector_task` and `daemon::handle_brief` can
   write terminal state + verdict, guarded by SETNX at
   `agentry:brief:{id}:verdict_emitted` (24h TTL). Step 8's
   `close_team_brief` consolidation preserves the SETNX guard but
   inherits the existing non-atomic state+verdict shape (see
   `## Inherited bugs` #2). Verify in step-8 brief verbs that the
   Lua script at `lifecycle_redis.rs::LUA_PROJECTOR_WRITE` covers
   the state-write half of the composite path. The verdict-XADD
   half remains non-atomic in this RFC's scope.
2. **`spawner::preflight` projector construction** at `spawner.rs:309-310`
   is out-of-scope for this RFC. File as a sibling issue post-step-9.
3. **Spec ordering — RESOLVED in v2.** Each H2 lands in the SAME PR
   as its backing code; step 1 lands no H2s, only RFC + stale-path
   fix + distributed-context citations. graph-specs equivalence is
   satisfied at every merge.
4. **Stale-cfdb risk.** Per `feedback_daemon_cfdb_cache_stale`, the
   daemon cfdb cache must be re-extracted after each redeploy.
   Steps 3, 5, 6, 7, 8 all change pub surfaces; any brief that
   anchors on the new types must come AFTER the redeploy + cache
   refresh. `redeploy_required: ["daemon"]` on every brief in steps
   3-8.
5. **`async_trait` + `RunAgentCtx<'a>` borrow shape.** v2 decision
   is single mutable borrow per agent lifetime — verify in step 5
   brief verbs that the resulting signature change compiles before
   dispatch. If interior mutability is needed instead, brief must
   be re-dispatched with a `Mutex<RedisTraceWriter>` rationale.

## v3 → v4 council revisions (binding)

Council ratified 4/4 RATIFY WITH REVISIONS on 2026-05-24. Synthesis at
`council/orchestrator-runtime-cleavage/synthesis.md`. v4 folds these
9 positions into the RFC:

- **CP-1** (3-lens DDD + SOLID + clean-arch) — `DolPort` placement
  moves to NEW `crates/orchestrator-runtime/src/orchestration_ports.rs`,
  not `lifecycle_ports.rs`. Bounded-context closure preserved.
- **CP-2** (3-lens SOLID + DDD + rust-systems; 1 dissent clean-arch) —
  Split `DolPort` into `DolEmitPort` + `DolRecordPort`. Replace
  `bool` return with named `EmitGuardOutcome { FirstClaim,
  AlreadyClaimed }` enum.
- **CP-3** (3-lens DDD + SOLID + clean-arch) — `TeamOrchestrationLoop`
  relocates from `brief_lifecycle.md` to `orchestration.md`, renamed
  to `BriefExecutionDriver`. `brief_lifecycle.md` stays pure FSM.
- **CP-4** (4-lens convergence) — step 5 caller list = `grep` at
  dispatch time. v3 prose enumerations were stale; 11 sites total
  (clean-arch r2 count).
- **CP-5** (4-lens, scope contested) — `validate_intake_full`
  anchors via behavior-anchor, not Cfdb qname; `validate_intake`
  STAYS `pub(crate)` to avoid `&mut ConnectionManager` exposure
  through a spec-anchored pub signature. Broader cleanup tracked
  #1041.
- **CP-6** (2-lens rust-systems + DDD r2) — Step 8 widens
  `DispatchContext` to `pub` alongside `dispatch_brief` to avoid
  `pub_in_private_type` clippy under `-D warnings`.
- **CP-7** (3-lens SOLID + clean-arch + DDD; 1 dissent rust-systems
  r1) — `TraceWriter::append` doc-comment declares compound
  side-effect (`append_trace` + `delivery::record` fire together);
  contract test asserts both side-effects per §6 Double Faithfulness.
- **CP-8** (3-lens rust-systems + clean-arch + DDD; 1 alternative
  SOLID) — `background_teardown` borrow resolved via
  `RedisTraceWriter: Clone` (since `ConnectionManager: Clone`);
  owned `RedisTraceWriter` parameter; no `Arc<Mutex<>>`.
- **CP-9** (synthesized) — step 5 CREATEs
  `crates/orchestrator-runtime/tests/trace_writer_contract_test.rs`
  with two assertions (trace + delivery).

Dissents recorded but resolved by vote:
- clean-arch on CP-2 (premature abstraction) — 3-1 adopt.
- SOLID on CP-8 alternative (named exception over Clone fix) — Clone
  fix adopted; SOLID's concern about lock contention addressed
  since no Mutex is introduced.

No further council convocation needed.

## v2 corrections vs v1

This RFC's v1 was reviewed by three adversarial dry-run sub-agents
(rfc-audit, dryrun-1-5, dryrun-6-9) producing 32 BLOCKER + 14 FIX +
3 NIT findings. v2 corrections applied:

- Sequencing inverted: each H2 lands in the SAME PR as its backing
  code, not in a separate step 1 (resolves the graph-specs deadlock
  flagged by all three agents).
- 5 cfdb rules reduced to 3; the two with 25+ pre-existing violators
  deferred to follow-up RFCs (resolves zero-violation invariant).
- DOL atomicity claim dropped; race acknowledged as inherited
  (resolves the phantom-fence finding).
- `append_trace` writer fan-out expanded from 4 sites to 10 sites
  (resolves split-brain risk in spawner.rs / daemon.rs /
  lifecycle_driver.rs).
- `bin/captain.rs::main` carve-out added to `## BriefSequencer` H2
  body (resolves orphan qname collision).
- `pub(crate)` → `pub` widening verbs added explicitly to steps 5,
  6, 7, 8 (resolves graph-specs equivalence failures for
  `dispatch_brief`, `validate_intake`, `materialize_for_brief`,
  three DOL helpers).
- Step 2 enumerates all 18 test consumers + bin/orchestratord
  signature lines 19 + 59 (resolves underestimated fan-out).
- `intake_validation.md` added to step 8 spec ratifications
  (resolves missing-anchor blocker for `validate_intake_full`).
- Citation corrections: DOL range 2437-2738 (not 2681);
  `setup_brief` at 1783 (not 1788); bin/orchestratord.rs:8 also
  imports `daemon`; reaper-construction at 198-199 (not 196-205).
- Quality-sensitive verb-narrowing pre-authored for all steps
  touching daemon.rs / spawner.rs / lifecycle_ports.rs /
  intake_validation.rs.

## Verification before council

The following sub-agent passes ran before convening the council:

1. **Adversarial dry-run sub-agents** — three parallel passes
   (rfc-audit, dryrun-1-5, dryrun-6-9), simulating coder-claude
   attempting to dispatch the briefs. 32 BLOCKER + 14 FIX + 3 NIT
   findings produced. Captain incorporated all corrections into v2
   above.
2. **Council reunion (next)** — DDD, clean-arch, rust-systems, SOLID
   lenses, r1 independent + r2 adversarial pass each, with every
   position citing file:line. Synthesis under
   `council/orchestrator-runtime-cleavage/synthesis.md`. Output:
   verdict + delta table + contested-point dispositions. RFC
   ratified for merge after synthesis.

## Sources

- Discovery: `docs/2026-05-24-orchestrator-runtime-cleavage-discovery.md`
- Captain archaeology (this session, 2026-05-24)
- DDD specialist proposal (agent `ddd-split`, this session)
- Clean-arch specialist proposal (agent `clean-arch-layers`, this
  session)
- Adversarial dry-run reports (agents `rfc-audit`, `dryrun-1-5`,
  `dryrun-6-9`, this session)
- Precedent: `arch-ban-podman-outside-spawner.cypher` (cfdb rule
  pattern), `RFC-drift-audit-cadence.md` (council shape), EPIC #968
  (LOC reduction without complexity reduction, motivating this RFC)
