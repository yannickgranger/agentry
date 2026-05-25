# Clean-arch r2 — orchestrator-runtime cleavage RFC (adversarial peer review)

## Verdict: RATIFY WITH REVISIONS (unchanged from r1, additional items confirmed by peers)

Peer review confirms three of my r1 findings and adds two new convergent items I
did not flag. One contested point remains: the SOLID ISP prescription to split
`DolPort` is rejected by the clean-arch lens as over-segregation. The
`background_teardown` borrow conflict identified by rust-systems is
clean-arch-compatible when solved via `Arc<Mutex<dyn TraceWriter>>` on that path
only. The `daemon.rs:1943` unnamed violation (SOLID r1) is confirmed and must be
added to the step-5 caller list.

---

## Convergent findings

### Convergent 1 — `background_teardown` and `'static` incompatibility
(rust-systems BLOCKER at `spawner.rs:759`)

Rust-systems identifies that `background_teardown` at `spawner.rs:717` is a
`tokio::spawn`-ed detach path and cannot hold a `&mut dyn TraceWriter` borrow
(`'static` incompatibility). My r1 noted the RFC claims all 10 `append_trace`
callers route through `TraceWriter` in step 5, but did not trace the
`background_teardown` `'static` constraint.

**Convergence confirmed.** The clean-arch reading of this finding: the RFC's
invariant 8 ("no alive-but-deferred cfdb violators in touched files") cannot be
satisfied for spawner.rs step 5 unless the `background_teardown` path is
explicitly handled. The clean-arch-compatible solution is `Arc<Mutex<dyn
TraceWriter>>` for the background path only — the adapter layer carries the
mutex overhead, the port trait signature stays `&mut self`, and the application
layer (spawner) only sees the trait. This preserves port purity: no `Arc` or
`Mutex` appears in the `TraceWriter` trait signature. The RFC must add a sentence
to step 5 specifying which of the two `tokio::spawn` shapes is used for site 759.

**My r1 missed this.** The `cleanup_*` signature gap I flagged in r1 is a
different issue (lifecycle_driver.rs `Option<&mut ConnectionManager>`); the
background_teardown `'static` constraint is a separate problem on the spawner
side. Both must be resolved.

### Convergent 2 — `daemon.rs:1943` missing from the RFC's 10-caller list
(SOLID unnamed violation)

SOLID r1 identifies `setup_brief` at `daemon.rs:1943` as a direct
`redis_io::append_trace` call not in the RFC's enumerated 10-caller list
(`spawner.rs:386/521/543/699/759, daemon.rs:616/1682/1819/2394,
lifecycle_driver.rs:584`). My grep confirms: the actual `append_trace` sites in
`daemon.rs` are 616, 1806, 1943, and 2564 — not 616/1682/1819/2394 as the RFC
states. This is a stale line-number enumeration combined with a missed caller.

**Convergence confirmed.** The RFC's 10-caller count is wrong. The actual count
is 11 (or more, depending on code drift since the dry-run). Clean-arch
consequence: invariant 8 ("no partial cleanup forbidden") applies here —
if step 5 merges with the RFC's stale list, `setup_brief`'s
`daemon.rs:1943` remains a direct infra caller the day the port lands, making
the fence theatrical. SOLID's prescription ("extend the 10-caller list to 11") is
the correct fix. The brief verbs for step 5 must re-run the grep at dispatch time
and route every live `append_trace` caller, not the dry-run list.

### Convergent 3 — `DolPort` placement in `lifecycle_ports.rs` is a cross-context artifact
(DDD + SOLID agree; my r1 noted this as a minor concern)

Both DDD r1 (at the "DolPort placement concern" section) and SOLID r1 (CCP
analysis, "CCP prescription") independently conclude that `DolPort` belongs in
a new `orchestration_ports.rs` file, not `lifecycle_ports.rs`. My r1 flagged
this as a "mild placement mismatch" and "minor concern — not a blocker."

**Convergence from all three peers.** I revise my severity: three lenses
independently reaching the same structural diagnosis is stronger than my
single-lens assessment. The CCP argument from SOLID is concrete: after the RFC
merges, `lifecycle_ports.rs` will close over two bounded contexts
(`brief_state_stream.md` for `EventSource`/`StateProjector`/`TraceWriter`/
`TraceReader`, and `orchestration.md` for `DolPort`). A file closing over two
bounded contexts is a maintenance liability — changes to the orchestration spec
will touch a file that the state-stream spec considers its own. I upgrade this
from "minor concern" to "revision required" based on peer convergence.

**Clean-arch prescription:** create `orchestration_ports.rs` alongside
`dispatch_on_landing.rs` in step 7. Move `DolPort` (whether kept whole or split)
there. No impact on port purity — the traits themselves remain pure.

### Convergent 4 — `validate_intake` port-purity gap in step 8
(my r1 Miss 1; DDD r1 confirms at `intake_validation.rs:229`)

DDD r1 confirms my finding: `validate_intake` at `intake_validation.rs:229`
exposes `&mut ConnectionManager` in its signature. DDD notes this is the same
function the RFC widens to `pub` in step 8 for spec-equivalence.

**Convergence.** Both lenses agree the RFC must either wrap the
`ConnectionManager` usage behind a new `IntakePort` before widening, or keep
`validate_intake` at `pub(crate)` and make the new `pub` entry point
(`validate_intake_full`) accept a port instead. The RFC's current plan does
neither. This remains a step-8 blocker.

---

## Contested findings

### Contest 1 — SOLID ISP prescription to split `DolPort` into `DolEmitPort` + `DolRecordPort`

SOLID r1 flags a confirmed ISP violation: `try_emit_meta_verdict` and
`record_child_landed` are consumed by disjoint callers and have independent
reasons to change. SOLID prescribes splitting into two traits as a pre-merge
revision requirement.

**Clean-arch dissents — this is over-segregation for the current crate shape.**

The ISP argument is technically correct: no single caller uses both methods in
one code path. But the clean-arch lens applies a different test: will the split
produce a composition-root wiring burden disproportionate to the benefit?

`RedisDolAdapter` will implement both traits, and the composition root
(`bin/orchestratord.rs`) will need to inject TWO port references to `dispatch_on_landing.rs`
instead of one. Since `orchestrator-runtime` has zero external library consumers
(rust-systems confirms: `crates/*/Cargo.toml` has no `orchestrator-runtime`
entry), the "forced dependency on methods you don't use" ISP harm is contained
within the same crate. There is no cross-crate API pollution.

The SOLID SAP analysis (D=0.6 for `DolPort`, "Zone of Uselessness") is
technically valid but overstated: D=0.6 with only two afferent callers means
the trait is abstract but narrowly used. Splitting doubles the afferent count
per trait (1 each) while keeping Ce the same — yes, D approaches 0 per trait,
but this is a micro-optimization on a two-caller, one-crate boundary.

**My position:** keep `DolPort` whole for this RFC. If `dispatch_on_landing.rs`
accretes a third method in a future session, the split becomes warranted. Adding
the `DolRecordPort` split now is premature abstraction the RFC's own non-goal
("no new traits beyond the three declared") should prevent. The RFC should
acknowledge the ISP finding in the deferred items list with a `#TBD-dol-isp-split`
tracking issue rather than requiring a pre-merge split.

**Evidence against splitting now:** the SOLID r1 also notes `DolPort` will land
in `lifecycle_ports.rs` — but that file is already being revised to remove
`DolPort` to `orchestration_ports.rs` (Convergent 3 above). In the
`orchestration_ports.rs` context, a two-method trait that serves one small
module (`dispatch_on_landing.rs`) is not a maintenance burden.

### Contest 2 — `TeamOrchestrationLoop` placement in `brief_lifecycle.md`
(DDD blocking concern; clean-arch position: revision but not blocker)

DDD r1 labels the `## TeamOrchestrationLoop` placement in `brief_lifecycle.md`
as BLOCKING. DDD argues `handle_brief` is execution orchestration, not lifecycle
state management, and belongs in `orchestration.md`.

**Clean-arch partially agrees but downgrades severity.**

From the Dependency Rule lens: `brief_lifecycle.md`'s scope as
"position tracking inside the pipeline" is a pure FSM abstraction. `handle_brief`
at `daemon.rs:1976` is an imperative driver — it calls `compute_ready`,
`fan_out_runs`, and `process_outcomes`. These ARE execution orchestration, not
state-position declarations. Placing the H2 in `brief_lifecycle.md` blurs the
spec's screaming-architecture signal.

However, this is a spec placement issue, not a Dependency Rule violation in the
code. The code in `daemon.rs:1976` does not import from `brief_lifecycle.md` —
it is a function in the application ring with no wrongly-directed dependency edge.
The harm is linguistic (spec imprecision) rather than structural (layer
violation). DDD elevates this because ubiquitous language blurring is a
first-class DDD failure mode; clean-arch rates it lower because no dependency
direction is reversed.

**Clean-arch prescription:** agree with DDD's direction (`orchestration.md` is
the right home) but classify as "revision required" not "blocking rejection."
The brief verbs for step 8 must place `## TeamOrchestrationLoop` (or the
better name `## BriefExecutionDriver` per DDD suggestion) in `orchestration.md`
alongside `## BriefSequencer` and `## DispatchOnLanding`. The three H2s form a
coherent orchestration bounded context: admission (`BriefSequencer`), execution
driving (`BriefExecutionDriver`), terminal processing (`DispatchOnLanding`).

---

## Self-refinement

### Self-refinement 1 — `daemon.rs` append_trace line numbers were stale in my r1

My r1 cited `daemon.rs:616, 1682, 1819, 2394` as the four daemon-side
`append_trace` callers, matching the RFC's dry-run enumeration. My grep now
shows actual sites are 616, 1806, 1943, and 2564. The RFC's 1682/1819/2394
figures are stale. SOLID's unnamed violation at 1943 is confirmed. My r1 did not
independently verify the line numbers against current code — I accepted the
RFC's enumeration. This was an error. All lenses should note: the RFC's
10-caller list was stale at r1 time; the brief verbs for step 5 MUST re-grep
at dispatch, not rely on the RFC's static enumeration.

### Self-refinement 2 — `compose_meta_verdict` test surface needs explicit resolution

My r1 noted that `compose_meta_verdict` at `daemon.rs:2766` is `pub` with a
`&mut ConnectionManager` signature, and that the integration test
`tests/daemon_test.rs` "drives the gate directly with a real Redis connection."
I stated the RFC does not address whether the integration test will be updated
to use `RedisDolAdapter`. Rust-systems r1 confirms the test must be updated via
the step-7 extraction. The brief verbs for step 7 must enumerate
`tests/daemon_test.rs` as a consumer of the post-extraction signature, not just
`daemon.rs` callers. This is a concrete addition to my r1 finding.

### Self-refinement 3 — `arch-ban-adapter-construction-in-lib.cypher` exemption gap

My r1 noted that the cfdb rule lacks an `is_test=false` qualifier to exempt
integration tests that legitimately construct `RedisInventory::new`. No peer
challenged this. It stands as a revision item: the rule's pattern should add
the exemption following `arch-ban-podman-outside-spawner.cypher:46-66` precedent.

---

## Cross-lens proposals

1. **Step 5 brief verbs must include a fresh grep, not the RFC's static
   10-caller list.** All four lenses are affected by the stale enumeration.
   Proposal: the step-5 brief header must contain `grep -rn "append_trace"
   crates/orchestrator-runtime/src/` output at brief-authoring time, and the
   verb count must match that output. (clean-arch + rust-systems + SOLID
   convergent)

2. **Move `DolPort` to `orchestration_ports.rs` in step 7.** Three lenses
   (DDD, SOLID, clean-arch after r2 revision) agree. Implementation detail:
   step 7 creates `dispatch_on_landing.rs` AND `orchestration_ports.rs` in the
   same brief. The `orchestration_ports.rs` file has one trait (`DolPort`); the
   brief adds `pub mod orchestration_ports;` to `lib.rs`. (DDD + SOLID +
   clean-arch)

3. **`TraceWriter` trait doc-comment must state the compound contract.** SOLID
   r1 identifies this as an LSP contract hazard; clean-arch agrees because the
   absent doc-comment enables unfaithful test doubles (violating double-faithfulness
   rule §6 in the project CLAUDE.md). The trait doc-comment must read:
   "Implementations MUST write to both the trace stream and the delivery ledger
   in a single call." (SOLID + clean-arch)

4. **`TeamOrchestrationLoop` H2 must land in `orchestration.md`, not
   `brief_lifecycle.md`.** DDD (blocking) + clean-arch (revision required) agree.
   The trio `BriefSequencer` / `BriefExecutionDriver` / `DispatchOnLanding` in
   `orchestration.md` forms a coherent screaming-architecture signal for the
   orchestration bounded context. (DDD + clean-arch)

---

## Citations

Files re-read for r2:
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/clean-arch-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/ddd-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/rust-systems-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/solid-r1.md`
- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md` (lines 210-232, 535-545)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs` (lines 710-770)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs` (grep: append_trace)

Key line references:
- `spawner.rs:717` — `background_teardown` function start (`'static` borrow conflict)
- `spawner.rs:759` — append_trace call inside background_teardown (site excluded from RFC's plan)
- `daemon.rs:616` — append_trace site (confirmed in current code)
- `daemon.rs:1806` — append_trace site (RFC says 1682 — stale)
- `daemon.rs:1943` — append_trace inside `setup_brief` (SOLID unnamed violation; confirmed)
- `daemon.rs:2564` — append_trace site (RFC says 2394 — stale)
- `intake_validation.rs:229` — `validate_intake` with `&mut ConnectionManager` in signature
- `RFC:220-226` — stale 10-caller enumeration
- `RFC:539` — step 5 caller list (spawner:386/521/543/699/759, daemon:616/1682/1819/2394)
