# DDD r2 — adversarial peer review

## Verdict update

Still RATIFY WITH REVISIONS. The peer reviews collectively surface three structural corrections that, combined with my r1 positions, narrow the required RFC changes to a precise, actionable delta: (1) `DolPort` must be split into `DolEmitPort` + `DolRecordPort` and relocated to `orchestration_ports.rs`; (2) `## TeamOrchestrationLoop` must move from `brief_lifecycle.md` to `orchestration.md`; (3) `setup_brief`'s unnamed `append_trace` call at `daemon.rs:1943` must be added to the step-5 10-caller list. The `background_teardown` + `TraceWriter` `'static` conflict (rust-systems) is the only finding that materially challenges my r1 — I revise my position on it below.

---

## Convergent findings (peer agreements consolidated for synthesis)

### C1 — `DolPort` in `lifecycle_ports.rs` is a cross-context placement error

**My r1 position:** `DolPort` is an orchestration port (`orchestration.md ## DispatchOnLanding`); `lifecycle_ports.rs` is the state-stream context (`brief_state_stream.md`). The file's bounded context spans two specs after merge. (ddd-r1.md, "DolPort placement concern")

**Peer agreement:** SOLID r1 ("Dissent 2 — `DolPort` belongs in a new `orchestration_ports.rs`", solid-r1.md:549-557) reaches the same conclusion via CCP: post-merge, `lifecycle_ports.rs` closes over two bounded contexts. Clean-arch r1 ("A dedicated `dispatch_on_landing_ports.rs` or `orchestration_ports.rs` would be a screaming-architecture improvement", clean-arch-r1.md:58-59) flags it as a placement mismatch but stops short of calling it a blocker.

**Unified council position:** `DolPort` (or its ISP successors — see C2) must be placed in a new `orchestration_ports.rs` file colocated with `dispatch_on_landing.rs`. `lifecycle_ports.rs` owns only `brief_state_stream.md`-anchored ports (`EventSource`, `StateProjector`, `TraceWriter`, `TraceReader`). Three of four lenses converge; this is a council position, not a preference. RFC step 7's brief verbs must name the new file.

---

### C2 — `DolPort` ISP split is structurally required

**My r1 position:** I did not address ISP split directly. I flagged `try_emit_meta_verdict` returning `bool` as a ubiquitous-language regression and recommended a named return enum. (ddd-r1.md, "Council contested points #3")

**Peer agreement:** SOLID r1 ("Dissent 1 — `DolPort` ISP violation is not deferred, it is a pre-merge revision", solid-r1.md:537-545) proves the two methods have disjoint callers: `try_emit_meta_verdict` is called from `compose_meta_verdict`; `record_child_landed` is called from `dol_on_brief_terminal`. Each method has an independent reason to change. The SAP analysis (D=0.6, Zone of Uselessness) provides a quantitative confirmation. Rust-systems r1 independently notes the `bool` return as a design concern (rust-systems-r1.md:68).

**Unified council position:** `DolPort` must be split into `DolEmitPort` + `DolRecordPort` before merge. This is not a style preference — it is structural correctness given the disjoint-caller evidence. `RedisDolAdapter` may implement both. The `bool` return on `try_emit_meta_verdict` should be replaced with a named enum `EmitGuardOutcome { FirstClaim, AlreadyClaimed }` (DDD ubiquitous language, ddd-r1.md "Council contested points #3") — this change is trivially compatible with the ISP split.

---

### C3 — `## TeamOrchestrationLoop` misplacement in `brief_lifecycle.md`

**My r1 position:** `handle_brief` is execution orchestration, not FSM state tracking. `brief_lifecycle.md:10` declares "the position of a brief inside its end-to-end shipping pipeline" — pure FSM. `## TeamOrchestrationLoop` belongs in `orchestration.md`. (ddd-r1.md, "TeamOrchestrationLoop" section)

**Peer agreement:** SOLID r1 confirms from SRP angle: `handle_brief` post-RFC still has 3 reasons to change — topology-fetch semantics, DAG execution model, workspace lifecycle policy (solid-r1.md:83-84). Placing it in `brief_lifecycle.md` mixes FSM ownership with imperative execution concerns. Clean-arch does not directly address the placement but confirms the `bin/captain.rs` path also needs the correct spec anchor after step 3 changes the `run` signature (clean-arch-r1.md:150).

**Unified council position:** `## TeamOrchestrationLoop` (or `## BriefExecutionDriver` per ddd-r1.md naming concern) lands in `orchestration.md`, making `orchestration.md` the home for all three phases: admission (`BriefSequencer`), execution driving (`BriefExecutionDriver`), and terminal processing (`DispatchOnLanding`). `brief_lifecycle.md` remains a pure FSM spec. RFC step 8 must be updated accordingly.

---

## Contested points (peer disagreements I dissent on)

### P1 — Clean-arch treats `validate_intake` ConnectionManager leak as a required pre-merge fix; I disagree

Clean-arch r1 ("Council contested point 1 — validate_intake port-purity gap in step 8", clean-arch-r1.md:160-164) requires wrapping `validate_intake`'s `&mut ConnectionManager` parameter behind a new `IntakePort` before widening to `pub`. The prescription: either (a) wrap in `IntakePort` before widening, or (b) keep `validate_intake` as `pub(crate)` and only expose `validate_intake_full` publicly.

**DDD objection:** `validate_intake` is a gate-coordination function, not a domain function. Gate coordination is inherently infrastructure-coupled — each gate (auth probe, schema probe, anchor check) makes Redis calls. The RFC's explicit non-goal is "no new traits beyond the three ports declared below" (RFC:127). Introducing an `IntakePort` here would be scope expansion beyond the bounded-context diagnosis. The DDD concern is not "does this function touch Redis" but "does this function mix bounded contexts." `validate_intake` lives in `intake_validation` — it does not cross context boundaries; it is the application layer coordinating within its own context. The `ConnectionManager` parameter is an accepted residual of the deferred `arch-ban-raw-redis-cmd-outside-adapter.cypher` fence.

**Test that would resolve this:** Check whether `validate_intake`'s `ConnectionManager` usage is enumerated in the deferred `#TBD-raw-redis-cmd-fence` issue. If yes, clean-arch's concern is already tracked by the correct mechanism. If no, the issue body should be extended — not the RFC scope.

**My position:** clean-arch's concern is real but misclassified as a pre-merge revision. It belongs in `#TBD-raw-redis-cmd-fence`. The RFC should add an explicit note in the step-8 quality-sensitive narrowing section acknowledging `validate_intake`'s `ConnectionManager` parameter as a known deferred violation.

---

### P2 — Rust-systems classifies `background_teardown` as a BLOCKER for invariant 8; I partially agree but dispute the severity

Rust-systems r1 ("Council contested point 1 — background_teardown + TraceWriter incompatibility", rust-systems-r1.md:222-223) identifies that `spawner.rs:759` is inside a `tokio::spawn`'d detach path requiring `'static`, making it incompatible with `&mut dyn TraceWriter`. This conflicts with invariant 8's "all 10 callers route behind the port."

**Where I agree:** The borrow-shape analysis is factually correct. Site 759 cannot receive `&'a mut dyn TraceWriter` across a `tokio::spawn` boundary. Rust-systems is right that the RFC's "v2 decision: (a) single mutable borrow" claim is incompatible with this specific site.

**Where I dispute the severity:** Rust-systems calls this a BLOCKER for step 5's dispatch. DDD perspective: the invariant 8 violation is real but the resolution is local. The RFC's options are: (a) exclude site 759 explicitly with a documented exception in step 5's brief verbs, or (b) use `Arc<Mutex<dyn TraceWriter>>` for the background path only. Neither requires redesigning the port or restructuring the RFC. The RFC should add a sentence to step 5 resolving the `background_teardown` case — this is a brief-verb precision issue, not a BLOCKER that re-orders the landing sequence.

**Test that would resolve this:** The step-5 brief verbs must explicitly state: "site `spawner.rs:759` (`background_teardown`) uses `Arc<Mutex<RedisTraceWriter>>` because it is a `tokio::spawn`'d detach path." If the verbs contain this, invariant 8 is satisfied (full coverage, with the correct borrow shape per call site). If the verbs do not, the brief will fail.

---

## Self-refinement

### SR1 — `setup_brief`'s unnamed `append_trace` caller must be in step 5's 10-caller list

SOLID r1 ("Unnamed violation 1 — setup_brief is an SRP violation", solid-r1.md:568-587) identifies `daemon.rs:1943` as a direct `redis_io::append_trace` call inside `setup_brief` that is NOT in the RFC's 10-caller list. If step 5 lands without covering this site, `setup_brief` becomes the only remaining direct `append_trace` caller in `daemon.rs` — invisible to the `brief_state_stream.md ## TraceWriter` fence.

**r1 revision:** My r1 did not catch this. The RFC's 10-caller enumeration (RFC:218-227) omits `daemon.rs:1943`. My r1 confirmed "Anti-dead invariant #8 is correct" without verifying the caller count against the codebase. I was wrong to ratify invariant 8 without checking the enumeration for completeness. The revised position: the step-5 caller list must be extended to 11, with `daemon.rs:1943` added. This is a pre-dispatch requirement.

### SR2 — `DispatchContext` visibility must accompany the `dispatch_brief` pub-widening

Rust-systems r1 ("Step 8: dispatch_brief, validate_intake, materialize_for_brief", rust-systems-r1.md:136-138) identifies that `pub fn dispatch_brief` with `pub(crate) struct DispatchContext` produces a `pub_in_private_type` clippy error under `-D warnings`. My r1 flagged the pub-widening as a "tooling-doctrine tension" but did not trace it to this concrete clippy failure. I update my position: `DispatchContext` must be widened to `pub` in step 8's brief verbs, or the acceptance command `cargo clippy --workspace --all-targets -- -D warnings` fails. This is a required revision, not a minor concern.

---

## Cross-lens proposals

### XL1 — DolPort relocation + ISP split (DDD CCP + SOLID ISP + SOLID CCP converge)

**Proposed RFC revision for step 7:** Replace `DolPort` (two methods, `lifecycle_ports.rs`) with:
- `DolEmitPort` (one method: `try_emit_meta_verdict` returning `Result<EmitGuardOutcome, EventSourceError>`) in new `orchestration_ports.rs`
- `DolRecordPort` (one method: `record_child_landed`) in same `orchestration_ports.rs`
- `RedisDolAdapter` implements both traits, lives in `lifecycle_redis.rs` (acceptable until crate split)
- `orchestration_ports.rs` is anchored by `orchestration.md ## DispatchOnLanding`

This unified proposal resolves: my r1 `DolPort` placement concern, SOLID r1 ISP dissents 1 and 2, clean-arch r1 screaming-architecture note (clean-arch-r1.md:57-59), and the DDD ubiquitous-language `bool` regression from my r1.

### XL2 — `## TeamOrchestrationLoop` relocation to `orchestration.md` (DDD + SOLID SRP converge)

**Proposed RFC revision for step 8:** Move `## TeamOrchestrationLoop` H2 from `brief_lifecycle.md` to `orchestration.md`. Rename to `## BriefExecutionDriver` (removes the implementation-detail word "Loop" from the concept name). `orchestration.md` then owns the complete orchestration trio: `## BriefSequencer` (admission), `## BriefExecutionDriver` (execution driving), `## DispatchOnLanding` (terminal processing). `brief_lifecycle.md` remains a pure FSM spec with no execution concern accreted.

### XL3 — Step-5 caller list extension to 11 (SOLID SRP unnamed violation + DDD invariant 8)

**Proposed RFC revision for step 5:** Add `daemon.rs:1943` to the step-5 verb list. The updated enumeration: spawner.rs:386/521/543/699/759, daemon.rs:616/1682/1819/2394/**1943**, lifecycle_driver.rs:584 = 11 callers. The `background_teardown` borrow resolution (SR2 from rust-systems) must also be called out explicitly in the step-5 brief verbs.

---

## Citations

**Peer artifact citations:**
- ddd-r1.md: "DolPort placement concern" (line 37-38), "Council contested points #1-#4" (lines 196-203), "TeamOrchestrationLoop" section (lines 53-63)
- clean-arch-r1.md:57-59 (DolPort screaming-architecture), clean-arch-r1.md:160-164 (validate_intake contested point), clean-arch-r1.md:150 (bin/captain.rs path)
- rust-systems-r1.md:115-118 (background_teardown BLOCKER), rust-systems-r1.md:136-138 (DispatchContext visibility), rust-systems-r1.md:222-223 (contested point 1)
- solid-r1.md:537-545 (DolPort ISP dissent 1), solid-r1.md:549-557 (DolPort CCP dissent 2), solid-r1.md:568-587 (setup_brief unnamed violation), solid-r1.md:83-84 (handle_brief SRP residual)

**RFC citations:**
- RFC:127 ("no new traits beyond the three ports declared below" — non-goal)
- RFC:192-195 (`DolPort` placement in `lifecycle_ports.rs`)
- RFC:218-227 (10-caller enumeration for step 5)
- RFC:319-323 (`dispatch_brief` pub-widening justification)
- RFC:394-395 (`## TeamOrchestrationLoop` in `brief_lifecycle.md`)
- RFC:613-614 (step 8 pub-widenings)

**Source files:**
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs:1943` (setup_brief append_trace — unnamed violation)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_ports.rs` (DolPort placement target)
- `/var/mnt/workspaces/agentry/specs/concepts/brief_lifecycle.md:10` (FSM-only bounded context declaration)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs:717` (background_teardown tokio::spawn detach path)
