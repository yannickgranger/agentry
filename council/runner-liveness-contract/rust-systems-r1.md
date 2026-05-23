# Rust Systems lens — r1 council record for RFC-runner-liveness-contract

## Baseline
- arch-check: PASS — all 12 rules clean, all 7 inline fences passed. Output tail: `==> arch check passed`
- cfdb extract: SUCCESS — 21123 nodes, 19387 edges, keyspace `agentry` saved.

## Rust-systems findings

1. **`emit_done` signature is plain today.** Current sig: `pub fn emit_done(verdict: EventVerdict, reason: Option<DoneReason>)` (`crates/agentry-role-runtime/src/lib.rs:137`). No token, no typestate. Tier-0a adds a third parameter.

2. **15 runner binaries confirmed.** The `src/bin/` directory contains exactly 15 `.rs` files: `ac_verifier_runner`, `archaeologist_runner`, `auditor_claude_runner`, `behavior_anchor_verifier_runner`, `ci_watcher_runner`, `coder_claude_runner`, `null_agent`, `planner_runner`, `post_mortem_clusterer_runner`, `preflight_criterion_runner`, `pr_rebaser_runner`, `reviewer_claude_runner`, `reviewer_mechanical_runner`, `shipper_runner`, `verifier_dol_runner`. RFC count is accurate.

3. **emit_done call density is high.** `ac_verifier_runner` alone has 10 direct `emit_done` calls. `ci_watcher_runner` has ~12. The Tier-0a migration is a mechanical but widespread sig change — every `emit_done(verdict, reason)` becomes `emit_done(verdict, token, reason)`, and every call site must hold a `DoneToken`. This is NOT just a signature-at-one-point change; it imposes token-threading discipline through the call chain of each runner.

4. **All 15 runners use `DoneGuard::new()` at the top of `main`.** Pattern is uniform: `let _guard = DoneGuard::new();` appears first after the version-flag check. The guard covers the panic path structurally — this is the critical observation for the bypass claim.

5. **Sealed `DoneToken` is achievable.** Rust's private-field tuple struct (`pub struct DoneToken(());`) with no `pub` constructor is a valid sealed token. `emit_event` returning `DoneToken` (RFC proposal) is type-safe and `#[must_use]` is enforceable. No orphan-rule issue — `DoneToken` would be in `agentry-role-runtime`, owned by the same crate that defines `emit_event` and `emit_done`. Clean.

6. **Token threading ergonomic cost.** The ergonomic regression is measurable, not theoretical. Runners like `ac_verifier_runner` have branching call trees where `emit_done` is called from 10 different arms. Each arm must hold a `DoneToken`. In deep call chains, the token must be threaded through intermediate functions or made process-global (defeating its purpose). Runners with 10+ `emit_done` sites face either function signature churn or an `Option<DoneToken>` anti-pattern.

7. **`emit_event` is a free fn, not a method.** It does not thread through a context object. Returning `DoneToken` from `emit_event` requires callers to capture the return value. With `#[must_use]`, discarding it is a compiler warning. However, callers that call `emit_event` for side-effect (logging, not for the liveness guarantee) would accumulate tokens they don't use — noisy warning site count.

8. **Single crate dependency footprint.** `agentry-role-runtime` is a leaf library — it does NOT appear as a `[dependencies]` entry in `orchestrator-runtime/Cargo.toml`, `orchestrator-infra/Cargo.toml`, or `coder-precommit/Cargo.toml`. All 15 runner binaries are `[[bin]]` targets INSIDE the `agentry-role-runtime` crate. There is only ONE crate to change for Tier-0a. The blast radius is the crate's own bin targets — no transitive dependent crates need `Cargo.toml` changes.

9. **Compilation cost of Tier-0a is low.** Since all 15 binaries are in the same crate, a sig change in `lib.rs` triggers recompilation of all 15 bin targets in one `cargo build -p agentry-role-runtime`. No transitive workspace crates are affected. Incremental build: one crate, ~15 codegen units.

10. **No trait object safety issue.** `emit_done` and `emit_event` are free functions, not trait methods. `DoneToken` is a struct with no generic parameters. No `dyn Trait` usage is impacted by Tier-0a or Tier-0b. Object safety is a non-issue for this RFC.

11. **No orphan rule violation.** The `DoneToken` would be defined in `agentry-role-runtime`. All `impl` for it would be in the same crate. No foreign-type impls involved.

12. **Feature-flag gating is possible but pointless.** A `#[cfg(feature = "liveness-token")]` flag could gate the sig change for incremental migration, but since all call sites are in the same crate, there's no external consumer to protect. The migration is all-or-nothing within one crate. Feature flags add complexity without benefit here.

13. **`DoneGuard` integration complexity is understated by the RFC.** The RFC says "DoneGuard::new() returns a token-producing primitive too, OR DoneGuard's drop path requires the runner to have emitted at least one event by the time of drop." But `DoneGuard::drop` calls `emit_done` internally at `lib.rs:185`. If `emit_done` requires a `DoneToken`, then `DoneGuard::drop` must either (a) produce its own token by calling `emit_event` first (forbidden by the synthetic-event prohibition in §2), or (b) use a bypass path that calls the internal `emit_line` directly without a token. Either option creates an architectural seam: Tier-0a and the synthetic-event prohibition cannot be simultaneously satisfied by `DoneGuard::drop` in the panic path.

14. **`null_agent.rs` is the reference implementation.** It correctly calls `emit_event` before `emit_done` (`lib.rs:17, 21`). It demonstrates the expected happy-path pattern. It is also the ONLY runner where the liveness property is trivially satisfied at compile time today — there's only one `emit_event` call and one `emit_done` call, in order.

15. **Some runners have structural early exits where emit_done precedes any emit_event.** Examined `ac_verifier_runner`: the `parse_provider_arg()` failure arm at line 48-54 calls `emit_event` then `emit_done` — so that specific arm is safe. All examined arms follow the `emit_event` + `emit_done` pattern. However, if `read_bundle_value()` panics (not a normal error return), the `DoneGuard::drop` would fire `emit_done` WITHOUT any prior `emit_event` — this is the exact failure mode the RFC describes, and it is only catchable post-hoc (Tier-2), not at compile time.

## DoneGuard panic-bypass verdict

**The RFC's claim is CORRECT.**

The actual `DoneGuard::drop` implementation (`crates/agentry-role-runtime/src/lib.rs:182-195`):

```rust
impl Drop for DoneGuard {
    fn drop(&mut self) {
        if !DONE_EMITTED.load(Ordering::SeqCst) {
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "unexpected_exit".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
        }
    }
}
```

`DoneGuard::drop` calls `emit_done` directly via the free function, which sets `DONE_EMITTED` and writes stdout. It does NOT call `emit_event` first. Under Tier-0a's sealed-token design, this `emit_done` call in `drop` must either accept a token (which `drop` cannot produce legitimately without calling `emit_event`) or must bypass the token check via an internal path. There is no way for `DoneGuard::drop` to produce a `DoneToken` without either:
- Calling `emit_event` (synthetic event — forbidden by §2)
- Using a private bypass that circumvents the type guard (defeating Tier-0a's purpose)

Therefore: **Tier-0a cannot enforce the liveness contract on the panic path without contradicting the synthetic-event prohibition declared in §2.** The RFC's "Tier-0a doesn't catch panic-before-emit" claim is verified correct.

## cfdb evidence

**Query 1 — DoneGuard items:**
```
MATCH (i:Item) WHERE i.qname =~ ".*DoneGuard.*" RETURN i.qname, i.kind
```
Result: 12 rows. Key: `agentry_role_runtime::DoneGuard` (struct), `agentry_role_runtime::DoneGuard::drop` (method), `agentry_role_runtime::DoneGuard::new` (method). Also `coder_precommit::git_operator::GitOpDoneGuard` (a separate variant per `agent_contract.md:63`).

**Query 2 — emit_done items:**
```
MATCH (i:Item) WHERE i.qname =~ ".*emit_done.*" RETURN i.qname, i.kind
```
Result: 1 row. `agentry_role_runtime::emit_done` (fn). Confirms: single definition point, no splits or duplicates.

**Query 3 — emit_event items:**
```
MATCH (i:Item) WHERE i.qname =~ ".*emit_event.*" RETURN i.qname, i.kind
```
Result: 3 rows: `agentry_role_runtime::emit_event` (fn), `coder_precommit::git_operator::emit_event` (fn), `coder_precommit::git_operator::emit_event_to` (fn). Note: `coder_precommit` has its own `emit_event` — independent, not affected by Tier-0a.

**Query 4 — DoneToken (pre-check):**
```
MATCH (i:Item) WHERE i.qname =~ ".*DoneToken.*" RETURN i.qname, i.kind
```
Result: 0 rows (empty). `DoneToken` does not exist in the codebase today. Confirms it is a CREATE decision for Tier-0a.

**Dependent crate count:** 0 external dependents. All 15 runner binaries are `[[bin]]` targets within `agentry-role-runtime` itself. Tier-0a scope = 1 crate.

## Spec-conflict cross-check

Commands run:
```bash
grep -rn "DoneGuard\|sealed\|token\|emit_done\|type discipline\|typestate" specs/concepts/
grep -rn "emit_done\|emit_event\|liveness\|observability.*contract\|trace.*event\|XLEN" specs/concepts/runner.md
grep -rn "no sealed\|sealed types\|emit_done must\|callable with\|type.*discipline\|sealed.*forbidden\|typestate" specs/concepts/
```

**Findings:**

- `specs/concepts/agent_contract.md:48-57` defines `DoneGuard` and its behavior. It states: "On normal exit the role calls `emit_done(verdict, ...)`, the guard sees a flag and no-ops on drop." This describes the CURRENT behavior. Nothing in this H2 says `emit_done` must remain callable with just `(verdict, reason)` — it describes the wire behavior, not the function signature. **No conflict with Tier-0a's sig change.**

- `specs/concepts/agent_contract.md` has no H2 saying "no sealed types in role-runtime" or "emit_done must be callable with just verdict." The spec describes the WIRE PROTOCOL (the stdout NDJSON), not the Rust API surface. Tier-0a changes the Rust call convention, not the wire format.

- `specs/concepts/runner.md` has no liveness contract H2 today (the RFC proposes adding one). No existing H2 conflicts with the proposed addition.

- `specs/concepts/ac_verifier.md:67` mentions "divergent verdict tokens (`fail`, `block`, `met`)" — these are AC-verifier protocol tokens, unrelated to `DoneToken`.

- No spec file contains "type discipline", "typestate", "sealed", or any constraint on `emit_done`'s Rust signature.

**VERDICT: NO CONFLICTS.** No existing spec H2 blocks Tier-0a or Tier-0b. The spec surface describes wire behavior; Tier-0a modifies the Rust call API without touching wire semantics.

## Verdict on the RFC

**ACCEPT WITH AMENDMENTS**

**Tier preference: Tier-2 first, Tier-0a as a follow-on RFC.**

The RFC's recommendation (Tier-2 first) is correct on the Rust-systems axis for three reasons:

1. **The panic-bypass claim is verified true.** `DoneGuard::drop` calls `emit_done` directly without a prior `emit_event`. Tier-0a cannot satisfy the liveness invariant for the panic path without either (a) violating the synthetic-event prohibition, or (b) adding a private bypass that defeats the type guard. Tier-0a's compile-time guarantee is structurally partial; Tier-2 covers the whole invariant.

2. **Compilation blast radius is low.** Tier-0a would only touch `agentry-role-runtime` (1 crate, 0 external dependents). However, the token-threading ergonomics across 15 binaries with 50+ `emit_done` call sites is significant implementation cost for a partial guarantee. That cost buys less than the RFC implies.

3. **Tier-0a's `DoneGuard` integration has no clean solution.** The RFC says "DoneGuard::new() returns a token-producing primitive too, OR DoneGuard's drop path requires..." but neither option is clean: option A (DoneGuard produces a token) requires `emit_event` from inside `drop` (synthetic event, forbidden). Option B (DoneGuard bypasses the check) creates a private back-door that `emit_done` callers could also use to bypass. The architecture has a genuine tension between "sealed token prevents empty-trace exit" and "DoneGuard::drop is not an emit_event caller."

**Amendments:**

1. **The RFC should explicitly name the `DoneGuard::drop` architectural tension as a known design constraint on Tier-0a.** Currently §3 says Tier-0a "does not enforce" the panic path but doesn't fully explain WHY — it frames it as a logical gap, not a structural impossibility given the synthetic-event prohibition. A future Tier-0a RFC must resolve this tension before proceeding: either (a) relax the synthetic-event prohibition for `DoneGuard` specifically (with a spec carve-out), or (b) change `DoneGuard` to call `emit_event` with a clearly-labeled `unexpected_exit` event (which IS substantive information, not a false trace).

2. **Open Question 3 (Severity calibration) should be resolved before Tier-2 lands.** `Severity::Blocker` triggering rework on an observability-only violation is architecturally wrong — it sends the runner back to reproduce the same silent failure. `Severity::Warn` is correct (per the 698a doctrine carve-out cited in §5). The RFC flags this correctly; the council should resolve it to `Warn` now rather than leaving it open.

## Open questions for r2

1. **For the Ops lens:** Does the `RoleStarted` signal (Tier-2 dependency) have its own failure mode? If `BriefEvent::RoleStarted` was never emitted (a sibling bug), Tier-2 is blind. Should absence of `RoleStarted` itself be a violation? How common is this case in practice?

2. **For the Architecture lens:** Does `DoneGuard::drop` calling `emit_event` (with a labeled `unexpected_exit` event) violate the synthetic-event prohibition at §2? The §2 language says "injecting a synthetic event from a harness layer the runner does not author." `DoneGuard` IS authored by the runner-harness crate. Is an `unexpected_exit` trace event "synthetic" (falsifies what the runner did) or "factual" (accurately reports the panic happened)?

3. **For all lenses:** If Tier-0a is eventually pursued, should `DoneGuard::new()` return a `DoneTokenGuard` that produces a `DoneToken` only when a prior `emit_event` has been called (checked at drop time rather than compile time)? This would be Tier-1.5 — runtime check inside the guard rather than compile-time type discipline, but without the synthetic-event issue.
