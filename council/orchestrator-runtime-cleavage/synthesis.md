# Council synthesis — orchestrator-runtime cleavage RFC

**Deliberation date:** 2026-05-24
**Lenses:** DDD, clean-arch, rust-systems, SOLID
**Rounds:** r1 (independent) + r2 (adversarial)
**Verdict:** **4/4 RATIFY WITH REVISIONS**

Zero REJECTs. Each lens independently arrived at the same verdict and the same architectural diagnosis (the orchestrator concept is undeclared doctrine; the daemon god-fn is a symptom of that). The revisions below are binding for RFC v4.

## Council positions (convergent — adopted as binding)

### CP-1 — `DolPort` cross-context placement (3-lens convergence)

**Position:** `DolPort` lands in a NEW `crates/orchestrator-runtime/src/orchestration_ports.rs`, NOT in `lifecycle_ports.rs`.

**Lenses agreeing:** DDD (CCP / bounded-context purity), SOLID (CCP / Common Closure), clean-arch (port-placement upgraded from minor to revision required after peer convergence in r2).

**Rationale:** `DolPort` is anchored by `orchestration.md ## DispatchOnLanding`, NOT by `brief_state_stream.md`. Placing it in `lifecycle_ports.rs` makes that file close over two bounded contexts, violating CCP. The new `orchestration_ports.rs` co-locates all orchestration-bounded ports.

**RFC revision:** step 7 brief verbs CREATE `crates/orchestrator-runtime/src/orchestration_ports.rs` and place `DolPort` (after split — see CP-2) there.

### CP-2 — `DolPort` ISP split (3-lens convergence, 1 dissent recorded)

**Position:** Split `DolPort` into TWO traits:
- `DolEmitPort` — `try_emit_meta_verdict(meta_brief_id, verdict, ttl) -> Result<EmitGuardOutcome, ...>`
- `DolRecordPort` — `record_child_landed(parent_brief_id, child_brief_id) -> Result<(), ...>`

Return type replaces `bool` with named `enum EmitGuardOutcome { FirstClaim, AlreadyClaimed }`. The SETNX-guard semantic becomes explicit in the type.

**Lenses agreeing:** SOLID (ISP — disjoint callers), DDD (ubiquitous-language — `bool` regression), rust-systems (the split avoids a single `&mut dyn DolPort` spanning both async paths and an overly broad `Send` constraint).

**Dissent recorded:** clean-arch — calls it premature abstraction for a two-caller boundary; would defer to a future `#TBD-dol-isp-split`. Council vote: 3-1 adopt; clean-arch's dissent stays in the synthesis record.

**SOLID r2 retraction:** SOLID's r1 SAP Main-Sequence-distance D=0.6 argument was overreach (post-split D=0.75 per single-caller, single-method trait is numerically worse). The ISP grounds (caller isolation) stand on their own; the SAP framing is withdrawn.

**RFC revision:** step 7 brief verbs CREATE two narrower traits + named `EmitGuardOutcome` enum.

### CP-3 — `## TeamOrchestrationLoop` relocates to `orchestration.md` (3-lens convergence)

**Position:** Rename the proposed H2 from `brief_lifecycle.md ## TeamOrchestrationLoop` to `orchestration.md ## BriefExecutionDriver` (or similar — ratify the final name in step 8 verbs). `brief_lifecycle.md` stays scoped to pure FSM concerns per its own bounded-context declaration at line 10.

**Lenses agreeing:** DDD (bounded-context blur in `brief_lifecycle.md`), SOLID (SRP for `handle_brief`), clean-arch (revision required, agrees on direction).

**RFC revision:** step 8 brief verbs add `## BriefExecutionDriver` to `orchestration.md`, NOT to `brief_lifecycle.md`. The new H2 anchors `handle_brief`'s pub surface and TeamOrchestrationLoop is the working title for the concept name.

### CP-4 — Step 5 caller list is 11, not 10; cited line numbers stale (4-lens convergence)

**Position:** The RFC's enumerated `append_trace` callers at line numbers 616/1682/1819/2394 are stale. clean-arch r2 grep confirms actual sites are 616/1806/1943/2564. Additionally, `daemon.rs:1943` (inside `setup_brief`) is a previously-missed 11th caller that must be in the step-5 list, otherwise invariant 8 fails the day step 5 merges.

**Lenses agreeing:** clean-arch + SOLID + DDD (self-correction in r2).

**RFC revision:** step 5 brief verbs instruct the coder to re-grep at brief-authoring time:

```bash
grep -n 'redis_io::append_trace' \
    crates/orchestrator-runtime/src/{daemon,spawner,lifecycle_driver,setup_brief}.rs \
    crates/orchestrator-runtime/src/**/*.rs
```

ALL caller sites discovered by the grep route through `TraceWriter`. The RFC's prose pre-enumerates as a starting list but the brief verbs trust the grep, not the prose.

### CP-5 — `validate_intake_full` port-purity gap (4-lens convergence; scope contested)

**Position:** `validate_intake` at `intake_validation.rs:229` takes `&mut ConnectionManager` in its `pub(crate)` signature. Step 8 widens this to `pub` for spec-equivalence. A `pub fn` with `&mut ConnectionManager` in its signature exposes an infra type at a graph-specs-anchored boundary — port-purity violation.

**Lenses agreeing:** clean-arch (layer violation), SOLID (DIP), rust-systems (`pub_in_private_type` audit category), DDD (homonym/bounded-context discipline).

**Scope contested:**
- DDD r2 + rust-systems r2: this is a deferred raw-redis violation, track via `#TBD-raw-redis-cmd-fence`; step 8 brief verbs note it explicitly but do NOT block on it.
- clean-arch + SOLID: pre-merge fix required; either introduce an `IntakePort` abstraction or keep `validate_intake` at `pub(crate)` and use a behavior-anchor for graph-specs equivalence.

**Council resolution:** step 8 brief verbs DO NOT widen `validate_intake` to `pub`. Instead, the H2 in `intake_validation.md ## ValidateIntakeFull` anchors via a behavior-anchor (a test that exercises the gate end-to-end), NOT via a `Cfdb` qname anchor. This honors graph-specs equivalence without forcing the pub-widening.

If a future step requires the `pub` widening, that step also introduces the `IntakePort` abstraction. Filed: `#TBD-intake-port-abstraction`.

### CP-6 — `DispatchContext` widens with `dispatch_brief` (2-lens convergence)

**Position:** Step 8 widens `dispatch_brief` from `pub(crate)` to `pub`. `DispatchContext` (currently `pub(crate)` at `daemon.rs:429`) MUST widen in the same verb, otherwise `pub fn dispatch_brief(ctx: DispatchContext) {...}` triggers `pub_in_private_type` under `cargo clippy -D warnings`.

**Lenses agreeing:** rust-systems (caught the clippy lint name), DDD (self-refinement r2).

**RFC revision:** step 8 brief verbs add `pub` widening for `DispatchContext` alongside `dispatch_brief`.

### CP-7 — `TraceWriter` LSP compound-contract requires doc-comment + contract test (3-lens convergence)

**Position:** `RedisTraceWriter::append` fires both `redis_io::append_trace` AND `delivery::record` internally. This compound side-effect is invisible from the trait signature.

**Lenses agreeing:** SOLID (LSP / double-faithfulness), clean-arch (port-purity framing — calls it a hidden side-effect), DDD (ubiquitous-language).

**Dissent recorded:** rust-systems r1 dismissed as "documentation only, not runtime-enforced." SOLID r2 push-back: §6 Double Faithfulness rule binds — a trait contract claiming X must have a test asserting X under the production impl. Council adopts SOLID's push-back.

**RFC revision:** step 5 brief verbs ADD:
1. A Rust doc-comment on `TraceWriter::append` declaring the compound side-effect (trace append + delivery record).
2. A contract test in `crates/orchestrator-runtime/tests/` that asserts BOTH side-effects fire on a single `append` call against `RedisTraceWriter`.

The doc-comment plus the contract test together close the LSP gap.

### CP-8 — `background_teardown` borrow-shape resolution: Clone, not Mutex (3-lens convergence)

**Position:** `spawner.rs:759` (`background_teardown`) is a detached `tokio::spawn` path; cannot hold `&mut dyn TraceWriter`. Resolution: `RedisTraceWriter: Clone` (since `ConnectionManager: Clone` is arc-backed); `background_teardown` takes owned `RedisTraceWriter` moved in from `writer.clone()`. No `Arc<Mutex<>>` introduced.

**Lenses agreeing:** rust-systems (self-resolved the BLOCKER in r2), clean-arch (Arc<Mutex<>> was its first instinct; concedes Clone is cleaner), DDD.

**SOLID r2 alternative position recorded:** named exception for site 759 (fire-and-forget by design) — SOLID concerned Mutex wrapping introduces lock contention on a verdict-return-critical path. Council adopts the Clone-based fix which avoids both the Mutex AND the named exception.

**RFC revision:** step 5 brief verbs declare `RedisTraceWriter: Clone`; `background_teardown` signature gains owned `RedisTraceWriter` parameter; brief acceptance must show no `Arc<Mutex<TraceWriter>>` introduced anywhere.

### CP-9 — Step 5 LSP contract test new artifact

**Position (synthesized from CP-7):** Step 5 brief verbs include a `CREATE crates/orchestrator-runtime/tests/trace_writer_contract_test.rs` that asserts the LSP-compound-contract:
- Test 1: `RedisTraceWriter::append` writes a trace entry to `agentry:brief:<id>:trace`.
- Test 2: same call writes a delivery record to `agentry:delivery:<id>`.

This is the contract test the §6 Double Faithfulness rule requires. Lands in step 5, not deferred.

## Contested points (recorded but resolved by vote)

### Dissent #1 — DolPort ISP split timing
**clean-arch position:** premature abstraction for two-caller boundary; defer to `#TBD-dol-isp-split`.
**Council vote:** 3-1 adopt the split in this RFC (per CP-2). clean-arch's dissent stands in the record; future councils may revisit if the split proves over-segregated.

### Dissent #2 — `validate_intake` scope
**Scope-contained position (DDD, rust-systems):** track via existing `#TBD-raw-redis-cmd-fence`; do not block this RFC.
**Pre-merge position (clean-arch, SOLID):** block step 8 until `validate_intake` port-purity is fixed.
**Council resolution (CP-5):** behavior-anchor for graph-specs equivalence avoids the pub-widening, both sides honored.

### Dissent #3 — `LUA_PROJECTOR_WRITE` atomicity claim
Verified by rust-systems r1 (atomic at Redis level via Lua + single round-trip). Not contested.

## Council-binding RFC v4 revisions

The Captain incorporates the following revisions into RFC v4:

1. **CP-1** — step 7 brief verbs: CREATE `orchestration_ports.rs`; `DolPort` (split) lives here.
2. **CP-2** — step 7 brief verbs: split `DolPort` into `DolEmitPort` + `DolRecordPort`; named `EmitGuardOutcome` enum replaces `bool` return.
3. **CP-3** — step 8 brief verbs: add `## BriefExecutionDriver` H2 to `orchestration.md` (NOT `brief_lifecycle.md`); the H2 anchors `handle_brief`.
4. **CP-4** — step 5 brief verbs: caller list = grep result, not the RFC prose enumeration; pre-enumeration updated to 11 sites with re-grep instruction.
5. **CP-5** — step 8 brief verbs: `validate_intake_full` anchors via behavior-anchor, NOT Cfdb qname; `validate_intake` stays `pub(crate)`; file `#TBD-intake-port-abstraction` follow-up.
6. **CP-6** — step 8 brief verbs: widen `DispatchContext` to `pub` with `dispatch_brief`.
7. **CP-7** — step 5 brief verbs: add Rust doc-comment + contract test for `TraceWriter::append` compound side-effect.
8. **CP-8** — step 5 brief verbs: `RedisTraceWriter: Clone`; `background_teardown` takes owned `RedisTraceWriter`; no `Arc<Mutex<>>`.
9. **CP-9** — step 5 verbs CREATE `crates/orchestrator-runtime/tests/trace_writer_contract_test.rs`.

Plus three structural fixes from r2 cross-lens findings already addressed in v3:
- `#TBD-*` placeholders stay (council confirms tracking-issue discipline).
- `bin/captain.rs::main` orphan deferral to `#TBD-captain-cli-spec` stands (DDD's r1 finding; no peer dissent in r2).
- Inherited-bug framing for DOL SETNX-then-XADD race stands.

## Verdict (council, ratified)

**RATIFY WITH REVISIONS** — RFC v4 lands per the 9 revisions above. No further council convocation required for this RFC; synthesis is binding.

Steps 1-9 of the landing sequence proceed as RFC v3 specifies, with v4 revisions folded into step 5, 7, 8 brief verbs at dispatch time.

## Citations

Each council position cites lens r1 + r2 artifacts:
- `council/orchestrator-runtime-cleavage/ddd-r1.md` + `ddd-r2.md`
- `council/orchestrator-runtime-cleavage/clean-arch-r1.md` + `clean-arch-r2.md`
- `council/orchestrator-runtime-cleavage/rust-systems-r1.md` + `rust-systems-r2.md`
- `council/orchestrator-runtime-cleavage/solid-r1.md` + `solid-r2.md`

RFC under review: `docs/rfc/RFC-orchestrator-runtime-cleavage.md` (v3 at council convocation).

---

## Post-review amendment (2026-05-24 post-review council pass)

After the original v4 ratification landed and the per-step PRs (steps 5-9c) reached merge state, an adversarial review surface flagged 5 BLOCK findings on the in-flight PRs. The council reconvened (same 4 lenses) for a post-review pass and ratified 15 resolutions; the RFC was amended accordingly (see RFC top-of-status block).

**Amendments to this synthesis (override the corresponding CP):**

- **P1a → overrides CP-2 method names.** CP-2 above declared the split as `try_emit_meta_verdict` + `record_child_landed` (single-method each). Post-review P1a (council 4-0) ratified the 3-method `DolEmitPort` (`try_claim_emit` / `emit_meta_verdict` / `cleanup_meta_keys`) + 2-method `DolRecordPort` (`record_child_verdict` / `record_verifier_verdict`) as a more faithful ISP decomposition, with `orchestrator_infra::Result<T>` return-type alias matching the workspace pattern. RFC §297-393, spec `orchestration.md ## DolEmitPort` + `## DolRecordPort`, and code `orchestration_ports.rs` are aligned on the post-P1a shape; the original CP-2 names above are superseded.

- **P2a → refines `TraceReader::read_range` signature.** Original v4 draft declared `(start: &str, end: &str)` cursor-style range. Post-review P2a (council 4-0) ratified `(brief, count: usize)` to avoid leaking XRANGE stream-id semantics through the port boundary. RFC §266-274 + spec `brief_state_stream.md ## TraceReader` + code aligned on `count`.

- **P3a → adds `## DispatchOnLanding` spec H2 + marker.** Spec H2 promoted from sub-paragraph to top-level H2 with enumeration of the 6 reducer qnames per RFC §178-183. Code carries `pub struct DispatchOnLanding;` marker (P5c pattern).

- **P5c → carve-out for spec-anchor markers under §4.** Council 2-2 Captain-resolved (on §4 invariant strength). Markers `BriefSequencer`, `BriefExecutionDriver`, `DispatchOnLanding` retain `#[allow(dead_code)]` with cite to this amendment.

- **P6b → narrows `arch-ban-adapter-construction-in-lib.cypher` scope.** Fence targets singleton infra adapters (`LocalPodmanExecutor::new`, `RedisInventory::new`, `RedisReaperSink::new`) constructed at the composition root only. Per-brief adapter construction at the dispatch boundary (`Redis{TraceWriter,TraceReader,DolAdapter,StateProjector}::new`) is OUT of fence scope; CP-8 `Clone` discipline is the load-bearing structural invariant for the per-brief case.

- **P8a → deletes the `_reader` dead parameter from `handle_brief`.** CP-6's pub-widening of `dispatch_brief` / `DispatchContext` does not depend on `_reader` threading; per-call `RedisTraceReader::new(conn.clone())` at the 3 `messages_by_role_from_trace` sites is CP-8-compliant.

- **P13a → ratifies `## RedisDolAdapter` H2.** Adapter H2 follows the workspace pattern set by `brief_state_stream.md ## Redis{TraceWriter,TraceReader,EventSource,StateProjector}`.

- **P14a → drops stale `IntakeValidation` from `orchestration.md` H1 prose.** CP-5 confirmed `IntakeValidation` belongs in its own spec; the H1's promise of a `## IntakeValidation` H2 here was stale and is removed.

**Outstanding (not in this post-review pass):**

- **P4a (port-purity)** ratified by council 2-2 Captain-resolved (file-evidence) but NOT landed in code — applying it would introduce `pub enum DolError` which requires a corresponding spec H2 the post-review pass did not authorise. The port-purity violation (`orchestrator_infra::Result<T>` in `DolEmitPort` / `DolRecordPort` method signatures) persists.

- **P9a (CP-6 pub-widening)** ratified by council 4-0 but NOT landed — applying it would introduce `pub struct DispatchContext` which requires a corresponding spec H2 the post-review pass did not authorise.

Both items are tracked here for the next council convocation.

Original CP-1 through CP-9 above remain binding except where superseded by the amendments above.

---

## Post-review-post-review pass (2026-05-25)

The next council convocation took up the two outstanding ratifications carried from the post-review pass. Same 4 lenses (DDD, clean-arch, rust-systems, SOLID), discovery-only first round, structured options round for voting.

**Vote tabulation:**

- **P4a-redux** — Authorize `## DolError` H2 in `orchestration.md`; land `pub enum DolError` in `orchestration_ports.rs` (2 variants: `Backend`, `Encode`), change 5 trait method signatures from `orchestrator_infra::Result<T>` to `Result<T, DolError>`, add `From<redis::RedisError>` + `From<serde_json::Error>` + `From<orchestrator_infra::Error>` impls, update `RedisDolAdapter` impl in `lifecycle_redis.rs`. DOL reducer callers in `dispatch_on_landing.rs` convert back to `orchestrator_infra::Error` via local `pub(crate) fn dol_to_infra` helper (orphan-rule workaround).
  - **Vote: 3-1 RATIFY** (DDD, clean-arch, SOLID for; rust-systems dissented toward `Box<dyn Error + Send + Sync>` on zero-spec-H2-cost grounds, outvoted on closed-discriminant / ubiquitous-language preservation).

- **P9a-redux** — Authorize `## DispatchContext` H2; widen `dispatch_brief` and `DispatchContext` from `pub(crate)` to `pub`.
  - **Vote: 4-0 RETRACT** (all 4 lenses converged: zero external callers of `dispatch_brief` exist workspace-wide; current `pub(crate)` already satisfies the in-crate test surface per `daemon.rs:560-564`; the widening was anticipatory not load-bearing; the `pub_in_private_type` lint concern is moot while `dispatch_brief` itself stays `pub(crate)`). CP-6 / P9a parent ratification formally retracted on doctrinally-honest grounds. If a future external consumer emerges, the widening can be revisited in a focused RFC.

**Cascade applied (council → RFC → spec → code, 2026-05-25):**

- RFC: top-of-status block records P4a-redux RATIFY + P9a-redux RETRACT; §297-393 trait declarations updated with `pub enum DolError` + `Result<T, DolError>` return types; §389-392 "trait shape" paragraph updated to record the workspace-pattern correction (the prior post-review P1a justification cited `orchestrator_infra::Result<T>` as workspace pattern, but `lifecycle_ports.rs` uses LOCAL error enums — P4a-redux corrects this).
- Spec: `orchestration.md ## DolError` H2 added, sibling to `## EmitGuardOutcome` + `## RedisDolAdapter`.
- Code: `orchestration_ports.rs` adds `pub enum DolError` + 3 `From` impls + `pub(crate) fn dol_to_infra` helper, changes 5 trait method signatures; `lifecycle_redis.rs` updates `RedisDolAdapter` impl signatures; `dispatch_on_landing.rs` adds `.map_err(dol_to_infra)?` at 5 call sites + imports the helper.
- P9a-redux: NO code change (retracted); `daemon.rs::dispatch_brief` + `DispatchContext` remain `pub(crate)`.

This pass closes the CRITICAL flagged by the post-review adversarial sub-agent sweep (clean-arch on port-purity in `orchestration_ports.rs`) and resolves the P9a anticipatory-widening concern by acknowledging zero external consumer demand. No further outstanding items.
