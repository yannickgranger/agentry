# Rust-systems r2 — orchestrator-runtime cleavage RFC (adversarial peer review)

## Verdict: RATIFY WITH REVISIONS (unchanged)

The peer r1s converge on the same structural concerns I named. One peer claim
(SOLID LSP on `RedisTraceWriter`) requires a rust-systems rebuttal. My r1
blocker on `background_teardown` is resolved by code evidence the r1 didn't
fully trace. Two peer findings are confirmed with additional Rust-specific
detail.

---

## 1. Peer agreements

### 1a. Clean-arch `validate_intake` pub signature + my `pub_in_private_type` warning — same violation, two faces

Clean-arch r1 flags `validate_intake` at `intake_validation.rs:229` as exposing
`&mut ConnectionManager` in a `pub(crate)` signature that the RFC widens to
`pub` (clean-arch r1, "Miss 1"). My r1 flags `dispatch_brief` being widened to
`pub` while `DispatchContext` remains `pub(crate)`, producing a
`pub_in_private_type` lint error under `-D warnings` (rust-systems r1, step 8
"revision required").

These are the same category of error: the RFC widens a function to `pub` for
graph-specs equivalence without auditing whether all parameter types in the
function signature are also `pub`. In `validate_intake`'s case, the infra type
(`ConnectionManager`) is `pub` from the `redis` crate — so there is no
`pub_in_private_type` error. But the port-purity violation is worse: a spec-
anchored `pub` function has an infra type in its signature permanently. Clean-
arch r1 is correct to demand this be resolved in step 8's brief verbs, not
deferred. I confirm from the Rust-systems lens: any `pub` function with an
infra type parameter anchors that infra type as part of the crate's public API
surface. When the repo goes OSS (per `feedback_internal_hygiene_equals_oss.md`),
this is a semver-visible infra dependency that can never be removed without a
breaking change. Rust-systems and clean-arch agree: step 8 must either (a)
introduce an `IntakePort` that gates 1-5 go through, or (b) keep
`validate_intake` at `pub(crate)` and make only `validate_intake_full` `pub`
with a port-typed signature.

### 1b. SOLID ISP split for `DolPort` → borrow-shape improvement for `background_teardown` path

SOLID r1 prescribes splitting `DolPort` into `DolEmitPort` (one method:
`try_emit_meta_verdict`) and `DolRecordPort` (one method: `record_child_landed`)
because the two methods are consumed by disjoint callers (`compose_meta_verdict`
and `dol_on_brief_terminal` respectively). I confirm the ISP finding from a
borrow-shape perspective: the split also resolves the lifetime ambiguity in
`dol_on_brief_terminal`'s caller. `dol_on_brief_terminal` holds `conn: &mut
ConnectionManager` while also needing to drive `record_child_landed`. If
`DolPort` is a single trait, the adapter must be `&mut dyn DolPort` through the
entire call, including while `compose_meta_verdict` is in progress. With the
split, `&mut impl DolRecordPort` can be held independently of `&mut impl
DolEmitPort` — the two borrows can be separate stack locals with non-overlapping
lifetimes. This is not merely aesthetic; in async code, holding a single
`&mut dyn DolPort` across an `.await` requires the trait to be `Send`, which
in turn requires the backing `RedisDolAdapter` to be `Send`. With the split,
each half can independently satisfy `Send`. Rust-systems confirms: ISP split
is a compile-shape improvement, not just a design preference.

---

## 2. Peer disagreements

### 2a. SOLID's LSP claim on `RedisTraceWriter` — not an LSP violation, a documentation gap

SOLID r1 argues that `RedisTraceWriter::append` fires both
`redis_io::append_trace` AND `delivery::record` internally, making it an LSP
contract ambiguity: a test double that stubs only `append_trace` will diverge
from production behavior (SOLID r1, LSP section). SOLID calls this a merge
blocker (minor).

Rust-systems dissent: Rust trait contracts are documentation, not runtime
enforcement. The Rust compiler does not verify side-effect contracts; it only
verifies the type-level interface. A `TraceWriter` impl that omits the
`delivery::record` side-effect is not a compile-time LSP violation — it is an
unfaithful test double per §6 of the project's double-faithfulness rules. The
distinction matters for severity: LSP violation would mean the trait contract
is contradicted at the type level (e.g., a method that panics where the contract
promises `Ok(())`). The delivery side-effect is invisible to the type system.

SOLID's prescription (add a compound contract to the trait doc-comment) is
correct as a documentation discipline. It prevents unfaithful doubles. But
classifying it as "LSP violation" overstates the Rust type system's role. From
rust-systems lens: this is a §6 double-faithfulness concern — the trait's doc-
comment must state "implementations MUST record the delivery ledger in the same
call" to make an unfaithful double detectable by reading the contract. The §6
"No silent returns" and "No bare TODO" rules already mandate this. The fix is
one doc-comment line in step 5. It is a revision, not a merge blocker.

### 2b. DDD/SOLID proposing `DolPort` moves to `orchestration_ports.rs` — orphan-rule impact

DDD r1 (contested point 2) and SOLID r1 (Dissent 2) both propose `DolPort`
move from `lifecycle_ports.rs` to a new `orchestration_ports.rs`. The bounded-
context argument is sound (DDD) and the CCP argument is sound (SOLID). However,
from a rust-systems orphan-rule perspective, the move creates a dependency
topology risk that neither peer addresses.

Current state: `DolPort` (proposed) in `lifecycle_ports.rs`. `RedisDolAdapter`
(proposed) in `lifecycle_redis.rs`. Both files are in `orchestrator-runtime`.
Within a single crate, trait and adapter can live in any file — orphan rule
does not apply within a crate.

If `DolPort` moves to `orchestration_ports.rs` (still in `orchestrator-runtime`):
still same crate, orphan rule still does not apply. The move is safe from a
Rust perspective. The rust-systems concern is different: the move adds a new
file (`orchestration_ports.rs`) to the crate's module tree, requiring a `pub
mod orchestration_ports;` line in `lib.rs`. This is one line. The compile cost
of an additional module file within the same crate is negligible (no additional
codegen unit; Rust codegen units are at the crate level, not the module level).

Rust-systems verdict: I support the `orchestration_ports.rs` move for the DDD/
SOLID reasons. No orphan-rule risk exists. The only mechanical cost is one
`lib.rs` module declaration. This should be a revision requirement in step 7's
brief verbs.

The more important orphan-rule scenario would arise IF `DolPort` were moved to
a SEPARATE crate (e.g., `orchestrator-ports`). In that hypothetical,
`RedisDolAdapter` in `lifecycle_redis.rs` (inside `orchestrator-infra`) would
need to `impl DolPort for RedisDolAdapter`, where `DolPort` is a foreign trait
(from `orchestrator-ports`) and `RedisDolAdapter` is a foreign type (from
`orchestrator-infra`). This would be an orphan violation. But this RFC
explicitly defers crate splits — so as long as both trait and adapter remain
in `orchestrator-runtime`, the move to `orchestration_ports.rs` is an
intra-crate refactor with zero orphan risk.

---

## 3. Self-refinement — background_teardown blocker resolution

My r1 called the `background_teardown` case at `spawner.rs:717` a BLOCKER:
`background_teardown` is `tokio::spawn`'d and therefore needs its captured
values to be `'static`. A `&mut dyn TraceWriter` cannot be `'static`.

Code inspection resolves this. At `spawner.rs:650`, the existing code already
does:
```rust
let mut bg_conn = conn.clone();
tokio::spawn(async move {
    background_teardown(child, bg_brief_id, bg_agent_id, name, bg_verdict_label, &mut bg_conn).await;
});
```

`ConnectionManager` is `Clone` (it wraps an `Arc<Pool>` internally — redis
crate's pooled manager). The clone is cheap. The pattern for `TraceWriter` is
therefore: `RedisTraceWriter` must also implement `Clone` (or provide a
`clone_for_background(&self) -> RedisTraceWriter` constructor that takes a
fresh `conn.clone()`). The `tokio::spawn` block then does:

```rust
let bg_writer = writer.clone();
tokio::spawn(async move {
    background_teardown(..., bg_writer).await;
});
```

Where `background_teardown` takes `mut writer: impl TraceWriter + Send + 'static`
(owned, not borrowed). This satisfies `'static` because the owned `RedisTraceWriter`
holds an owned `ConnectionManager` clone.

**The blocker is resolved by requiring `RedisTraceWriter: Clone` in the RFC's
step 5 brief verbs.** The trait `TraceWriter` does NOT need `Clone` as a
supertrait — only the concrete `RedisTraceWriter` adapter needs to implement
`Clone`, and `background_teardown`'s new signature takes the owned concrete
type (or `Arc<dyn TraceWriter>` if type erasure is needed). The RFC's step 5
must specify this in the brief verb for `background_teardown`. The `Arc<Mutex<>>`
fallback (option b in my r1) is not needed.

Revised step 5 brief verbs must include:
- `RedisTraceWriter: Clone` (derives or manual impl wrapping `ConnectionManager`
  clone)
- `background_teardown` signature changes from `conn: &mut ConnectionManager`
  to `writer: RedisTraceWriter` (owned, moved in from `bg_writer = writer.clone()`)
- The `tokio::spawn` site at `spawner.rs:651` becomes:
  ```rust
  let bg_writer = writer.clone();
  tokio::spawn(async move { background_teardown(..., bg_writer).await; });
  ```

This is a clean resolution with no `Arc<Mutex<>>` overhead and no `'static`
borrow conflict.

---

## 4. Cross-lens proposal: SOLID's unnamed violation at daemon.rs:1943 is a compile-correctness risk

SOLID r1 (unnamed violation 1) identifies `setup_brief` at `daemon.rs:1907`
containing a direct `redis_io::append_trace` call at `daemon.rs:1943` that is
NOT in the RFC's 10-caller enumeration. After step 5 merges and installs the
cfdb fence `arch-ban-connectionmanager-in-ports`, this site will NOT be caught
because `setup_brief` is in `daemon.rs`, not a `*_ports.rs` file. The raw
`append_trace` call will survive the fence.

From rust-systems lens, this creates an invariant 8 violation at the PR boundary:
step 5 touches `daemon.rs` (to remove the 4 named `append_trace` sites from
`daemon.rs:616`, `:1682`, `:1819`, `:2394`), and invariant 8 says "no alive-
but-deferred violators in touched files". `daemon.rs:1943` is a live violator
in a touched file. The RFC's 10-caller list must become an 11-caller list before
step 5 is dispatched as a brief.

All four peer lenses agree on some form of this finding. Rust-systems makes it
concrete: invariant 8 is the compile-gate enforcement, and the RFC's claimed
10-caller list is factually wrong. The brief verbs for step 5 must enumerate
`daemon.rs:1943` explicitly.

---

## 5. Cross-lens proposal: `orchestration_ports.rs` for `DolPort` — Rust-systems blessing with one constraint

DDD, SOLID, and clean-arch all recommend `orchestration_ports.rs` as the home
for `DolPort` (and, post-ISP-split, `DolEmitPort` + `DolRecordPort`). I
confirm: safe from orphan rule, trivial module cost, correct CCP shape.

One Rust-specific constraint: `orchestration_ports.rs` must be declared in
`lib.rs` with `pub mod orchestration_ports;` before the cfdb rule
`arch-ban-dol-callers.cypher` (step 9c) lands. The cfdb rule anchors on the
qnames of `DolPort`'s methods as they appear in the cfdb graph. If the module
path changes between extraction (step 7) and rule landing (step 9), the cypher
`WHERE i.qname STARTS WITH` pattern will reference the old path. Brief verbs
for step 9c must re-run `cfdb extract` after step 7 merges to get the correct
qnames before writing the rule.

---

## Citations — files opened in r2

- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs:640-667, 717-767` — `background_teardown` and spawn site
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_redis.rs:129-185` — `RedisStateProjector` (no `Clone` derive today; `RedisTraceWriter` will need one)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_driver.rs:483-535` — `cleanup_failed_brief_at`, `cleanup_shipped_no_op_brief_at` with `Option<&mut ConnectionManager>` confirmed
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs:1943` — `setup_brief` direct `append_trace` call (11th caller not in RFC list)
- `council/orchestrator-runtime-cleavage/rust-systems-r1.md` (own r1)
- `council/orchestrator-runtime-cleavage/ddd-r1.md` (peer)
- `council/orchestrator-runtime-cleavage/clean-arch-r1.md` (peer)
- `council/orchestrator-runtime-cleavage/solid-r1.md` (peer)
