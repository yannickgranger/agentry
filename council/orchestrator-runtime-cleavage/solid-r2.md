# SOLID r2 — orchestrator-runtime cleavage RFC (adversarial peer review)

## Summary verdict

r1 findings survive peer scrutiny with three refinements: (1) ISP split for
`DolPort` is validated by DDD convergence and partially resolves the rust-systems
borrow conflict for `DolRecordPort`; (2) `background_teardown` is a genuine
blocker that the ISP split does NOT fully resolve; (3) DDD's `bool` → enum
proposal for `try_emit_meta_verdict` is within LSP scope, not scope creep.

---

## Peer agreements

### Agreement 1 — `DolPort` cross-context placement: DDD + SOLID converge

DDD-r1 Contested Point #2 and SOLID-r1 Dissent #2 independently reach the same
conclusion via different paths.

DDD lens: `lifecycle_ports.rs` owns the `brief_state_stream` bounded context;
`DolPort` is owned by `orchestration.md ## DispatchOnLanding`. Placing it in
`lifecycle_ports.rs` makes the file span two bounded contexts (CCP violation in
DDD framing).

SOLID lens: same finding via CCP metric — the file's domain import signature
gains a second axis of change (orchestration context joins the state-stream
context at the same file).

Both lenses prescribe `orchestration_ports.rs` as the correct home.
clean-arch-r1 also notes the placement as "a mild placement mismatch" and
mentions a "screaming-architecture improvement" via `orchestration_ports.rs`
(clean-arch-r1:57-59), making this a 3-lens convergence.

**Consolidated prescription:** a new `orchestration_ports.rs` file in
`crates/orchestrator-runtime/src/` hosts `DolPort` (and after the ISP split,
`DolEmitPort` + `DolRecordPort`). The file is anchored by a companion H2 in
`specs/concepts/orchestration.md`. This is a pre-merge revision requirement
across three lenses.

### Agreement 2 — `validate_intake` port-purity gap is a named revision item

clean-arch-r1 Miss 1 (`intake_validation.rs:229`: `validate_intake` leaks
`ConnectionManager` into a `pub` signature while the RFC widens it in step 8)
and SOLID-r1 DIP analysis (residual `&mut ConnectionManager` threading through
every call frame, acknowledged as deliberate non-goal) are convergent.

clean-arch correctly classifies this as a port-purity regression specific to
step 8's widening: the RFC simultaneously widens `validate_intake` to `pub` AND
leaves `ConnectionManager` in its signature. The function becomes a
spec-anchored bounded-context entry point whose parameter type is an infra type.
This is the DIP violation the RFC's three new ports were designed to eliminate —
but only for `spawner.rs`, `daemon.rs`, and `lifecycle_driver.rs`; not for
`intake_validation.rs`.

SOLID framing: widening to `pub` without porting the signature is a DIP regression
at the port boundary. The DAP prescription: `validate_intake_full` (the NEW `pub`
function in step 8) must accept an injected `IntakePort` trait (or at minimum a
`&mut impl TraceWriter`) rather than `&mut ConnectionManager`.

**Consolidated prescription:** step 8's brief verbs must include either (a)
introduction of a minimal `IntakeGatePort` trait abstracting the Redis calls
inside `validate_intake`, or (b) explicit deferral with a filed issue that names
`intake_validation.rs:229` as a known violator of the `arch-ban-connectionmanager-
in-ports` rule once step 9a lands. Option (a) is correct; option (b) defers a
regression introduced by this RFC's own widening.

---

## Peer disagreements

### Disagreement 1 — rust-systems BLOCKER on `background_teardown`: ISP split
provides partial relief, not full resolution

rust-systems-r1 Contested Point #1 identifies that `background_teardown` at
`spawner.rs:717` is a `tokio::spawn`'d detach path and cannot hold a `&mut dyn
TraceWriter`. The RFC's invariant 8 claims all 10 `append_trace` callers route
through `TraceWriter`. Site 759 (`spawner.rs:759`) is `background_teardown`'s
call — it is the only site that requires `'static` compatibility.

SOLID-r1 proposed splitting `DolPort` into `DolEmitPort` + `DolRecordPort` on ISP
grounds. The question is whether the same split pattern — using
`Arc<Mutex<dyn TraceWriter>>` for the background path — resolves the borrow conflict.

**Assessment:** ISP split is orthogonal to the `background_teardown` conflict.
The borrow conflict exists on `TraceWriter` (which is single-method and ISP-clean);
it is NOT caused by `DolPort` being two-method. No ISP split of `DolPort` touches
the `TraceWriter` borrow shape in `spawner.rs`.

The resolution paths are:

(a) `Arc<Mutex<dyn TraceWriter>>` for `background_teardown` only. This means the
`spawner.rs:759` site uses a different ownership model than the other 9 sites.
The RFC must explicitly document this asymmetry in step 5's brief verbs; invariant
8's "all 10 callers" claim requires a footnote: "site 759 uses
`Arc<Mutex<dyn TraceWriter>>` rather than `&mut dyn TraceWriter` due to `'static`
constraint on `tokio::spawn`."

(b) Exclude site 759 from the port routing and keep it as a direct
`redis_io::append_trace` call, with `background_teardown` listed as a named
violator in the deferred `arch-ban-raw-redis-cmd-outside-adapter` rule.

Option (b) is structurally honest: `background_teardown` is explicitly designed
to "continue silently on Redis errors" (`spawner.rs:714`) — it is observability-
only by contract. Routing it through a `Mutex`-wrapped port introduces lock
contention on a path intentionally designed to be fire-and-forget. The SRP of
`TraceWriter` ("append a trace event") should not be compromised by the borrow
shape of a background cleanup path.

**SOLID verdict on rust-systems BLOCKER:** confirmed as a genuine blocker, NOT
resolved by ISP split. Recommend option (b) — explicit named exception. The brief
verbs for step 5 must list site 759 as excluded from invariant 8 with the
rationale: "background_teardown is 'static + fire-and-forget by design; Mutex
wrapping would introduce lock contention on a path that must not block the
verdict return path." This is a revision item, not a new finding.

### Disagreement 2 — DDD's `bool` → `EmitOutcome` enum proposal is an LSP
correction, not scope creep

DDD-r1 Contested Point #3 proposes replacing `Result<bool, EventSourceError>` with
`Result<EmitOutcome, EventSourceError>` where `EmitOutcome` is
`{ FirstClaim, AlreadyClaimed }`.

rust-systems-r1 accepts the `bool` as "acceptable given the doc-comment mandate"
and treats the issue as a design smell rather than a correctness concern
(rust-systems-r1:68).

SOLID-r1 LSP analysis named a specific contract ambiguity: `Ok(true)` ≠ "emission
completed"; `Ok(true)` = "SETNX guard claimed." The method name
`try_emit_meta_verdict` does not express this distinction. A caller reading the
name assumes the return value reflects whether the verdict was emitted, not whether
a Redis lock was acquired. This is a Liskov contract ambiguity: a re-implementation
of `DolPort` (e.g., using Lua for atomicity) might interpret `Ok(true)` as
"verdict stream write succeeded" rather than "SETNX claimed" — diverging on
the idempotency semantics.

DDD's prescription (named enum) directly resolves the LSP ambiguity: if the
return type is `EmitOutcome::FirstClaim`, the contract is unambiguous —
"this caller is responsible for the XADD." `EmitOutcome::AlreadyClaimed` means
"another caller did the XADD; skip it." No trait re-implementor can misread this.

**SOLID verdict:** DDD's `bool` → `EmitOutcome` proposal is an LSP correction
with no scope expansion. The trait's contract ambiguity is precisely the kind of
LSP defect that causes test doubles to diverge from production behavior (a test
double that returns `Ok(true)` to mean "emitted" would pass tests but mask the
SETNX-then-XADD race in production). This should be adopted as a revision
requirement on the same step as `DolPort` introduction (step 7), not deferred.

**Where I push back on DDD framing:** DDD calls this a "ubiquitous-language
regression." The LSP lens is more precise: the issue is a contract
underspecification that creates observable divergence between faithful test
doubles and the production adapter. The ubiquitous-language framing understates
the defect; LSP overstates it slightly (it is a comprehension hazard rather than
a true substitutability violation today). The named enum fixes both.

### Disagreement 3 — rust-systems dismisses LSP concerns as "documentation
issues"

rust-systems-r1 Contested Point #3 states: "`EventSourceError` shared across all
three ports is acceptable short-term" and the `Parse` variant being semantically
unreachable on write paths is "a design smell, not a compile error."

SOLID r1 identified a different but related LSP concern: the `TraceWriter::append`
contract is silent about the mandatory second side-effect (`delivery::record`).
rust-systems does not engage with this finding at all.

**The LSP lens pushes back on "documentation is sufficient."** The Double
Faithfulness Rules (§6 of project doctrine) state: "Implementations MUST record
the event in the delivery ledger in the same call." If this obligation is only in
a doc-comment, a test double author who reads the trait signature and skips the
delivery side will produce an unfaithful double that passes the contract test
(`TraceWriter::append` returns `Ok(())`) but diverges on production behavior.
Documentation is not a structural fence. The structural fence is either:

(a) A separate `DeliveryWriter` port that `RedisTraceWriter` composes — callers
that need delivery atomicity inject both. But the RFC's design intent is to keep
these coupled in the adapter (delivery is always co-incident with trace append in
production). This is the correct call; breaking them apart would force every
caller to manage both, increasing coupling in the wrong direction.

(b) A compound contract test that runs `RedisTraceWriter::append` and asserts the
delivery ledger was also written — this is the correct enforcement path. The
contract test is NOT mentioned in the RFC. A test double that fails this contract
test is caught structurally, not documentationally.

**Consolidated prescription:** Step 5's brief verbs must include a contract test
for `RedisTraceWriter` that asserts both `redis_io::append_trace` AND
`delivery::record` fire on a single `append` call. This is a §6 Double
Faithfulness requirement, not a stylistic preference. rust-systems is wrong to
classify this as documentation-only.

---

## Self-refinement — ISP split + cross-context placement: tension analysis

SOLID-r1 made two claims about `DolPort`:

1. `DolPort` is an ISP violation requiring split into `DolEmitPort` +
   `DolRecordPort` (r1 Dissent #1).
2. `DolPort` belongs in `orchestration_ports.rs`, not `lifecycle_ports.rs`
   (r1 Dissent #2, confirmed by DDD convergence above).

The question is whether the ISP split and the file relocation tension each other.

**Assessment: they compose cleanly.** The ISP split produces two traits
(`DolEmitPort`, `DolRecordPort`) with distinct caller sets. The file relocation
moves both traits to `orchestration_ports.rs`. The bounded-context boundary
(`orchestration.md`) owns both traits. The SAP metric for each trait post-split
improves: D moves from 0.6 (SOLID-r1:401) toward 0 because splitting from 2
callers to 1 caller per trait reduces I (more callers per trait = lower I = lower
D when A=1.0). Specifically:

- `DolEmitPort`: Ca=1 (`compose_meta_verdict`), Ce=3, I=3/4=0.75, D=|1+0.75-1|=0.75 — still in Zone of Uselessness.
- `DolRecordPort`: Ca=1 (`dol_on_brief_terminal`), Ce=3, I=3/4=0.75, D=0.75 — same.

Wait — this worsens, not improves. Re-examining: with BOTH methods in `DolPort`,
Ca=2, Ce=3, I=3/5=0.6, D=0.6. After split, each has Ca=1, Ce=3, I=3/4=0.75,
D=0.75. The Zone of Uselessness score increases per trait.

**Self-correction:** the ISP split does NOT improve the SAP metric per-trait when
Ca drops from 2 to 1. The correct SAP argument for the split is ISP purity
(callers don't depend on methods they don't use), not Main Sequence positioning.
The D score of 0.75 for a single-method, single-caller trait is expected — it
reflects a very narrow abstraction. This is not a problem; highly specific ports
are supposed to have high D-above-main-sequence scores when they serve exactly
one caller. The Zone of Uselessness classification applies when MANY callers exist
but the abstraction is too specific for them to all need. With Ca=1, the
"Uselessness" label is misleading — the trait is simply very precise.

**Revised SOLID position:** ISP split is still correct for caller isolation, NOT
for SAP improvement. The r1 SAP metric (D=0.6) was used to motivate the split;
this was an overreach. The split is correct on ISP grounds alone. The SAP metric
for single-caller single-method traits is not a useful signal — retract that
supporting argument.

---

## New finding surfaced by peer review

### `setup_brief` trace call excluded from step 5's 10-caller list

SOLID-r1 Unnamed Violation #1 named `daemon.rs:1943` as a direct
`redis_io::append_trace` call inside `setup_brief` that is NOT in the RFC's
10-caller list (RFC:218-227). No peer r1 engaged with this finding.

Confirming: the RFC's step 5 scope says "all 10 callers in spawner.rs and daemon.rs."
If `daemon.rs:1943` is omitted, the `arch-ban-connectionmanager-in-ports` fence
(step 9a) will NOT catch it because `setup_brief` is not a `_ports.rs` function.
After step 5 merges, `daemon.rs` will have exactly ONE remaining direct
`redis_io::append_trace` caller — `setup_brief` — that is invisible to the fence.

The clean-arch r1 does not enumerate this site; rust-systems confirms
`daemon.rs:1943` is not in its dependency-direction violation list. This suggests
the RFC's "4 daemon.rs sites" enumeration at RFC:221-224 is incomplete.

**Prescription (reaffirmed):** step 5's brief verbs must explicitly add
`daemon.rs:1943` as the 11th site. Without this, invariant 8 is violated the
moment step 5 merges: `daemon.rs` is a touched file, and a live
`redis_io::append_trace` call remains.

---

## Revised verdict

RATIFY WITH REVISIONS. Required revisions before step 5 and step 7 briefs dispatch:

1. **Step 5 — `background_teardown` exception.** Brief verbs must explicitly
   classify `spawner.rs:759` (site 759) as excluded from the `&mut dyn TraceWriter`
   routing with rationale (fire-and-forget `'static` constraint). Invariant 8's
   "all 10 callers" must be amended to "9 callers via port + 1 exception."
   Alternatively: `Arc<Mutex<dyn TraceWriter>>` for site 759 with documented
   rationale.

2. **Step 5 — add 11th caller.** `daemon.rs:1943` inside `setup_brief` must be
   included in the `TraceWriter` routing or named as a known exception with a
   filed issue.

3. **Step 7 — `DolEmitPort` + `DolRecordPort` in `orchestration_ports.rs`.**
   Replace single `DolPort` with two single-method traits. New file
   `orchestration_ports.rs` is the home (convergent with DDD and clean-arch).
   `try_emit_meta_verdict` returns `Result<EmitOutcome, EventSourceError>` where
   `EmitOutcome { FirstClaim, AlreadyClaimed }` (adopt DDD Contested Point #3).
   Contract test for `RedisTraceWriter` includes delivery ledger assertion.

4. **Step 8 — `validate_intake` port-purity.** `validate_intake_full` must not
   expose `&mut ConnectionManager` in its `pub` signature. File an issue tracking
   `intake_validation.rs:229` as a named violator if deferring, or introduce a
   minimal `IntakeGatePort` in this step.

---

## Citations

Files read this round:
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/solid-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/ddd-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/clean-arch-r1.md`
- `/var/mnt/workspaces/agentry/council/orchestrator-runtime-cleavage/rust-systems-r1.md`
- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md` (lines 1-100)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs` (lines 710-767)

Key line citations:
- `spawner.rs:717-767` — `background_teardown` function (fire-and-forget `'static` constraint)
- `spawner.rs:759` — `redis_io::append_trace` site excluded from TraceWriter by borrow shape
- `daemon.rs:1943` — `redis_io::append_trace` inside `setup_brief` (missing from 10-caller list)
- `lifecycle_ports.rs:67,80` — `EventSource`, `StateProjector` (state-stream context, not orchestration)
- solid-r1:399-404 — SAP metric D=0.6 for `DolPort` (retracted as ISP motivation; ISP grounds alone)
- rust-systems-r1:117-119 — background_teardown `'static` conflict (confirmed BLOCKER)
- ddd-r1:200 — `bool` → `EmitOutcome` (adopted as LSP correction)
- clean-arch-r1:26-30 — `validate_intake` port-purity gap (convergent with SOLID DIP finding)
