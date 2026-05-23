# SOLID lens — r1 council record for RFC-runner-liveness-contract

## Baseline
- arch-check: PASS — all 18 ban rules + 7 dedicated fences green. Exact tail:
  `==> arch check passed`
- cfdb extract: success — 21123 nodes, 19387 edges, keyspace `agentry` saved.

## SOLID findings

### 1. SRP test on DoneGuard

`DoneGuard` (lib.rs:168-195) has exactly ONE responsibility: guarantee that
`emit_done` is called on every exit path, including panic. It does this via a
static `DONE_EMITTED` flag read in `Drop`. The struct carries no state, no
domain knowledge, no business logic. Its only "reason to change" is if the
wire protocol for terminal events changes — same change axis as `emit_done`
itself.

The RFC author correctly rejected extending `DoneGuard` to also enforce the
liveness invariant. That would fold a second axis ("was at least one trace
event emitted?") into a struct whose current axis is "was done emitted?".
These are independent: a panic before any `emit_event` call produces DONE but
no trace; a runner that calls `emit_event` once and exits cleanly satisfies
both. They are not the same question and do not change for the same reason.

**Verdict: `DoneGuard`'s current responsibility IS single. Extending it WOULD
violate SRP. The RFC author's framing is correct.**

### 2. ISP test on Tier-0a's `emit_done(verdict, token, evidence)` signature

Tier-0a proposes: `emit_event` returns a `DoneToken`, and `emit_done` requires
that token as its second parameter. Every caller of `emit_done` must pay for
this parameter.

Evidence from the runner binaries: of the 15 runners, every runner that calls
`emit_done` also calls `emit_event` before doing so (the happy path). The fast
"skip" paths in `ac_verifier_runner.rs` (lines 54, 66, 101, 110) go directly
to `emit_done` WITHOUT calling `emit_event` — these are precisely the silent
exits the RFC fences. Under Tier-0a, these paths would be forced to either (a)
call `emit_event` first (satisfying the invariant structurally), or (b) not
compile.

ISP asks: should every runner bear the `DoneToken` parameter? Yes — because
the token is not an ancillary concern. It IS the invariant. Requiring a caller
to produce a token is the interface expressing "you MUST emit at least one
event." This is not a fat-interface smell; it is a contract on the callers.
ISP violations occur when an interface forces callers to depend on methods they
do not USE. A parameter is not a method — requiring it does not force any extra
compilation linkage; it forces a behavioral pre-condition.

**Verdict: Tier-0a's signature is NOT an ISP violation. The token is the
invariant made concrete.**

### 3. OCP test — new runner inheritance

Each tier's composability when a new runner is added:

- **Tier-0a:** new runner inherits the invariant by compiler enforcement. It
  cannot call `emit_done` without a `DoneToken`. No modification to existing
  harness code. OCP satisfied.
- **Tier-1 (lifecycle wrapper):** new runner inherits by placing its body
  inside the closure. No modification to the wrapper. OCP satisfied.
- **Tier-2 (daemon-side):** new runner inherits by the daemon always checking
  XLEN. No code at all in the runner. OCP maximally satisfied — but the
  enforcement is post-hoc.

All three tiers satisfy OCP for new runner addition. Tier-0a and Tier-1
additionally satisfy it at compile time, which is the stronger form.

### 4. CRP / CCP / SDP / SAP on agentry-role-runtime

**Dependencies (Ce):** `agentry-role-runtime` depends on:
- `orchestrator-types` (path dep)
- `orchestrator-infra` (path dep)
- `serde`, `serde_json`, `chrono`, `redis`, `tokio`, `anyhow`

No crate in the workspace depends on `agentry-role-runtime` as a library (the
grep of workspace Cargo.toml files returns zero hits for it as a dependency
outside the crate itself). All 15 runner binaries are bundled INSIDE
`agentry-role-runtime` as `[[bin]]` targets, not external consumers.

**Ca (afferent couplings):** 0 external crates depend on this library.
**Ce (efferent couplings):** 2 internal path crates + 6 workspace deps = 8.
**I (Instability) = Ce / (Ca + Ce) = 8 / (0 + 8) = 1.0** — maximally unstable.
**Abstract types:** 0 traits, 0 abstract types in the public surface (all
concrete structs and free functions). **A = 0 / 86 pub items = 0.0**
**D (Main Sequence distance) = |A + I - 1| = |0 + 1 - 1| = 0.0**

D=0 with I=1 and A=0 places `agentry-role-runtime` squarely at the "Zone of
Pain" corner of the main sequence (maximally unstable, maximally concrete). This
is architecturally EXPECTED for a leaf-node utility crate whose sole consumers
are its own binaries. It is not a violation but it means the crate is brittle
to API changes — precisely what Tier-0a exploits.

**SDP check:** `agentry-role-runtime` depends on `orchestrator-types` (which
is more stable, with Ca > 0 since multiple crates use it). Dependency arrow
runs from unstable (I≈1) toward stable (I<1). SDP satisfied.

**CRP concern:** the crate bundles 15 distinct binary entry points plus a large
lib (86 pub items). Runners that run `stream_claude` don't need fence policy
types (`FenceKind`, `FENCE_MATRIX`). Runners that parse findings don't need
`commit_disagreement_work`. The CRP is violated — users of the lib depend on
items they don't use. However, because all binaries are in-crate `[[bin]]`
targets, there is no cross-crate CRP cost at the Rust linker level (each binary
links exactly what it needs). This is a code-smell, not a linkage cost.

**CCP alignment:** all items in the lib share one domain dependency signature
(orchestrator-types + serde + redis). They would all change if the wire
protocol changes. CCP is satisfied at this coarse level.

### 5. Main Sequence placement — does the RFC move it?

Current: I=1.0, A=0.0, D=0.0 (Zone of Pain boundary).

Tier-0a adds `DoneToken` struct + changes `emit_event` return type + changes
`emit_done` signature. All concrete items. A stays 0. I stays 1 (no new
external dependents). D stays 0. The RFC does NOT move `agentry-role-runtime`
on the main sequence plot.

Tier-0a's cost is NOT metric-theoretic — it is migration cost (15 binary entry
points rewrite one call site each). This is a refactoring cost, not an
architecture cost. The zone placement is unchanged.

### 6. Key asymmetry the RFC acknowledges correctly

Tier-0a's guarantee is PARTIAL: it covers the direct `emit_done` call path but
not `DoneGuard::drop`. The panic path (`DoneGuard::drop` calls `emit_done`
internally with no token) bypasses Tier-0a's compile-time check entirely. The
RFC is honest about this: "panic-via-DoneGuard remains a legal-at-compile-time
but contract-violating path." From an SRP lens this is not a design error in
`DoneGuard` — it is a fundamental limitation of the Tier-0a approach.

Tier-2 catches this case. Tier-0a does not.

## cfdb evidence

**Query 1: DoneGuard items**
```
MATCH (i:Item) WHERE i.qname =~ ".*DoneGuard.*" RETURN i.qname, i.kind
```
Result: 12 rows.
- `agentry_role_runtime::DoneGuard` — struct
- `agentry_role_runtime::DoneGuard::impl` — impl_block (containing `new()`)
- `agentry_role_runtime::DoneGuard::impl_Default` — impl_block
- `agentry_role_runtime::DoneGuard::impl_Drop` — impl_block (the invariant)
- `agentry_role_runtime::DoneGuard::new/default/drop` — methods
- `coder_precommit::git_operator::GitOpDoneGuard` — separate impl (pending #808 collapse)

Two `DoneGuard` variants in the codebase: the canonical `agentry_role_runtime::DoneGuard`
and the per-brief `GitOpDoneGuard` in `coder_precommit`. The RFC's analysis applies only
to the canonical one; `GitOpDoneGuard` is out of scope.

**Query 2: emit_event functions**
```
MATCH (i:Item) WHERE i.qname =~ ".*emit_event.*" RETURN i.qname, i.kind
```
Result: 3 rows.
- `agentry_role_runtime::emit_event` — fn (the one the RFC would change to return DoneToken)
- `coder_precommit::git_operator::emit_event` — fn (separate, not affected by Tier-0a)
- `coder_precommit::git_operator::emit_event_to` — fn (separate)

`agentry_role_runtime::emit_event` has exactly ONE definition. All 15 runner
binaries import from `agentry_role_runtime`. The Tier-0a change to this
function's return type propagates to all 15 binaries.

**Query 3: lifecycle_driver items (for Tier-2 placement)**
```
MATCH (i:Item) WHERE i.qname =~ ".*lifecycle_driver.*" RETURN i.qname, i.kind
```
Result: 19 rows, all in `orchestrator_runtime::lifecycle_driver`.
Key function: `orchestrator_runtime::lifecycle_driver::emit_terminal_verdict` — this
is where Tier-2's XLEN check would land.

## Spec-conflict cross-check

Grep commands run:
```
grep -rn "SRP\|single.responsibility\|DoneGuard\|RAII\|emit_event\|emit_done\|role.runner" \
  specs/concepts/
```

Results (relevant hits):

1. `specs/concepts/agent_contract.md:48` — `## DoneGuard` (H2). Verbatim:
   "Drop guard owned by every Rust role binary. Constructed at the top of main.
   On normal exit the role calls `emit_done(verdict, ...)`, the guard sees a flag
   and no-ops on drop. On panic / ?-bubbled error / abrupt return, the flag is
   unset and Drop synthesises done failed..."
   This H2 defines DoneGuard's responsibility as: "guarantee exactly one terminal
   Done event per runner exit." NO mention of trace events, no liveness contract.
   This confirms DoneGuard's current SRP scope.

2. `specs/concepts/dreaming.md:197` — SRP cited inline: "WHY: SRP — 'whether to
   dream' and 'what to dispatch' are separate change axes." Supports the RFC's
   SRP analysis methodology.

3. `specs/concepts/preflight_criterion.md:35` — "runner's DoneGuard enforces that
   exactly one done record is emitted." Matches the agent_contract definition.

4. `specs/concepts/runner.md` — NO H2 mentioning DoneGuard, emit_event, emit_done,
   or any liveness invariant. The RFC's proposed H2 ("Runner liveness contract")
   does not exist yet. **The RFC's EXTEND decision for runner.md is correct.**

5. `specs/concepts/ac_verifier.md:10` — mentions DoneGuard in context as a
   "contract primitive" (consumed by ac-verifier role). No SRP constraint declared.

**VERDICT: NO CONFLICTS found.** No existing spec H2 declares an SRP or ISP
constraint on the runner-runtime surface that the RFC would contradict. The
proposed H2 addition to `runner.md` is additive. The `agent_contract.md ## DoneGuard`
H2 implicitly scopes DoneGuard to "terminal Done emission only" — the RFC correctly
reads this as the basis for NOT extending DoneGuard to cover the liveness invariant.

## Verdict on the RFC

**ACCEPT WITH AMENDMENTS**

The RFC's core analysis is correct:
- DoneGuard SRP is single; extending it would violate SRP.
- Tier-0a is a valid type-level enforcement mechanism for the direct call path.
- Tier-2 catches what Tier-0a cannot (the panic-via-DoneGuard path).

**Tier preference from the SOLID axis: Tier-0a + Tier-2 in combination.**

The SOLID argument for Tier-2-only is pragmatic but incomplete. A post-hoc
runtime check at the daemon is detection, not prevention. The Zone of Pain
placement (I=1, A=0) already tells us: this crate changes frequently and
concretely. The cost of adding a new runner that forgets `emit_event` is
exactly zero until Tier-2 fires — after the fact. Tier-0a makes it zero AT
COMPILE TIME for the direct call path.

The migration cost (15 call sites, one new parameter) is mechanical. The
risk-adjusted cost of NOT having compile-time prevention is paid across the
lifetime of the codebase, not once.

**Amendment 1:** The council record should recommend Tier-0a + Tier-2 as the
target state, with Tier-2 implemented first (zero migration cost, catches panic
path immediately) and Tier-0a as a sequenced follow-up brief. This is
composable and the RFC already acknowledges it.

**Amendment 2:** The `agent_contract.md ## DoneGuard` H2 should be updated in
the same PR as the Tier-0a migration to declare the CHANGED signature of
`emit_done`. A spec ↔ code drift on the terminal-event protocol is a
split-brain by the spec-first doctrine.

## Open questions for r2

1. The `GitOpDoneGuard` in `coder_precommit::git_operator` is a separate impl
   pending collapse onto the canonical guard (#808). Does the RFC apply to that
   guard too? If so, Tier-0a needs two migration briefs, not one.

2. For Tier-2: `emit_terminal_verdict` in `lifecycle_driver` is the natural
   insertion point. Does that function have Redis client access at call time to
   issue the XLEN check? Or does XLEN need to be passed in from the projector?
   The rust-systems lens should confirm the plumbing.

3. Severity calibration (RFC open question 3): the SOLID lens has no
   objection to `Severity::Warn` here. The SRP argument is that a Blocker
   causes re-dispatch, which is a behavioral change driven by observability
   infrastructure, not by coder correctness. The Warn framing is more
   consistent with SRP — the runner's contract with operators is violated,
   but the brief's contract with the codebase may not be.
