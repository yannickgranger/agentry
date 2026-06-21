# Test separation

> Status: convention. Structurally enforced by the cfdb ban rule
> `.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher` (shipped via
> X.0, commit `d2fb577`). Located under `docs/conventions/` per #294 —
> graph-specs only walks `specs/concepts/*.md` (see `specs/dialect.md`),
> and the convention's heading vocabulary (TestSeparation,
> TestsDirectory, PublicSurfaceTesting) is doc-level naming, not
> Rust pub types.
>
> Cross-references:
> - [`split_brain_caller_check`](split_brain_caller_check.md) — sister
>   convention, also relocated under #294.
> - [`specs/concepts/reviewer_fence`](../../specs/concepts/reviewer_fence.md)
>   — the `FenceKind` / `Threshold` / `FENCE_MATRIX` types whose
>   reviewer pass depends on the `tests/`-only convention for its path
>   filter (`**/tests/*.rs`) to be exact.

agentry's workspace-wide convention for *the physical and conceptual
layout of test code in agentry crates*. agentry adopts a **stricter**
convention than qbot-core: where qbot-core uses BOTH `tests/`
directories and inline `#[cfg(test)]` blocks (609 src files with
inline `cfg(test)` across qbot-core), agentry permits only the
`tests/` form.

The convention has two prongs:

1. **Physical.** All tests live in `tests/<file>.rs` at the crate
   root. No `#[cfg(test)] mod tests {}` blocks in `src/*.rs`. Existing
   inline tests migrated into `tests/` directories per the EPIC #256
   migration stream.
2. **Conceptual.** Tests cover only the **public API** of the crate.
   Private helpers are covered transitively through the public surface
   they support; if a private helper is complex enough to need direct
   testing, that is a design signal — refactor to make the behavior
   testable through the public API, OR extract the helper into its own
   `pub` module/function with a clear external contract.

The convention's rationale connects to ISP at the test boundary: tests
test the unit's *boundary*, not its internals. Forcing tests to live
in `tests/` (which compiles as a separate integration-test crate,
seeing only the lib's `pub` surface) makes private-helper testing
mechanically impossible — the design pressure forces tests to align
with the unit's actual public contract.

## TestsDirectory — physical location requirement

Each crate's tests live under `crates/<name>/tests/*.rs`. Files in
`src/*.rs` MUST NOT contain `#[cfg(test)]` blocks.

Enforcement: the cfdb ban rule
`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher` (X.0) refuses
new inline `#[cfg(test)]` in `src/*.rs`. The rule landed with zero
existing violations, per the project's "no baseline, no ratchet"
policy.

## PublicSurfaceTesting — conceptual rule

Test bodies invoke only items reachable through the crate's `pub`
surface. `pub(crate)` widening solely to expose private helpers to
tests is forbidden — promotion-without-movement is rejected.

If a helper genuinely belongs on the public surface (because external
consumers need it), promote AND move into a stable module location in
the same step. If a helper is a private implementation detail, leave
it private and trust that the public-surface tests cover its behavior
transitively.

## Operational invariants

### No `#[cfg(test)]` in `src/`

Every `src/*.rs` file is free of `#[cfg(test)]` blocks. The migration
moved existing blocks to `tests/`; the cfdb ban rule prevents new
ones.

**Why:** the path-filter for the reviewer fence (`**/tests/*.rs`)
becomes exact and stable. Inline blocks would force `syn`-based
block-range parsing in the reviewer, which the rust-systems lens
hard-rejects. The convention is its own enforcement mechanism; the
fence depends on it.

### Tests test the public API only

Test files in `crates/<name>/tests/` import via `use <crate_name>::*`
and exercise the lib's `pub` surface. They DO NOT use `pub(crate)`
items (which are unreachable from `tests/` for a binary target
anyway, and from a lib target are an architectural smell when
reached for tests).

**Why:** ISP at the test boundary. If private helpers need direct
testing, the design needs reshaping — extract the helper as a pub
item with a real contract, or fold it into a wider pub surface that
already tests its behavior. Promote-for-test-only is an anti-pattern.

### `pub(crate)` widening to satisfy tests is forbidden

Migrations MUST NOT take inline tests of private functions and
promote those functions to `pub(crate)` mechanically to make them
reachable.

**Why:** promotion-without-movement is a widened internal contract
with no corresponding value. The function's privacy was the symptom;
the test design is the disease. Either:

- (a) the function belongs on the lib's public surface and gets
  moved + promoted in one step,
- (b) the function stays private and is covered transitively through
  the public surface tests, or
- (c) the test gets deleted as redundant with public-surface coverage.

### `[[bin]]` crate test mechanics

For binary targets, `tests/` files cannot `use` ANY items from the
binary's modules (`pub(crate)` does not span the boundary). Two
legitimate test shapes:

- **Lib-level integration tests.** Move fence-pure / domain-pure
  logic from `src/bin/*.rs` into `src/lib.rs` as `pub fn`, then
  `tests/` files import from the lib normally.
- **Subprocess integration tests.** `tests/<binary>_test.rs` spawns
  the binary via `std::process::Command`, pipes crafted JSON to
  stdin, asserts on stdout.

**Why:** binary `tests/` visibility is a Rust compilation rule, not a
convention question. The migration brief for `agentry-role-runtime`
used both shapes — domain-pure functions (`parse_findings`,
`run_fence`) moved to lib for direct integration testing; binary
end-to-end behavior (stdin/stdout contract, fail-closed under missing
ra-query) got subprocess tests.

### Lib extraction is the migration first step for binary crates

For crates with binary targets containing testable logic (currently
`agentry-role-runtime` is the canonical case), the migration brief
sequenced as: (1) extract domain-pure logic into `src/lib.rs` as
`pub`, (2) write `tests/` files against the lib's pub surface, (3)
delete inline test blocks. Steps 2 and 3 cannot precede step 1.

**Why:** binary `tests/` files compile as separate crates; without
the lib extraction first, the migration would fail compilation. This
was flagged as `rust-systems N3` and `clean-arch N5` in the council's
r1, convergent in r2 across all three lenses.

### No `syn` runtime dependency in the reviewer

Path-filter (`**/tests/*.rs`) is sufficient under tests/-only. If a
future proposal suggests adding `syn` for inline-block detection, the
answer is to enforce the convention, not parse around it.

**Why:** `syn` is a heavyweight proc-macro library; adding it to a
runtime container binary duplicates rust-analyzer's parse work for no
gain. Hard non-negotiable from rust-systems N1.

## Example: lib + tests/ shape

```rust
// crates/foo/src/lib.rs
pub fn parse_findings(input: &str) -> Result<Findings, ParseError> { ... }

fn normalize_whitespace(s: &str) -> String { ... } // private helper
```

```rust
// crates/foo/tests/parse_findings.rs
use foo::parse_findings;

#[test]
fn rejects_malformed_json() {
    let err = parse_findings("{bad").unwrap_err();
    assert!(matches!(err, ParseError::Json(_)));
}
```

`normalize_whitespace` is exercised transitively through
`parse_findings` callers. No `pub(crate)` widening; no inline test
module in `src/lib.rs`.

## ClusteredRootLayout — clustered test-binary layout

A second, orthogonal prong of test organization (the first being
TestsDirectory above): *how the files inside `tests/` are arranged so
that `cargo test --workspace` links a small, bounded number of test
binaries instead of one per file.* Mandated by EPIC #1438 §3; this
section is the convention every migration brief cites. Distinct from
`TestsDirectory` (which only governs `tests/` vs inline `#[cfg(test)]`):
ClusteredRootLayout governs the *internal* shape of `tests/`.

The motivation is mechanical, not stylistic. Every `.rs` file directly
under a crate's `tests/` directory is compiled **and linked as its own
binary**. The workspace had 211 such files (211 link steps against each
crate's full dependency graph); `cargo test --workspace` took 10+
minutes. Clustering collapses the link-step count without losing test
clarity by making only one aggregator file per cluster a
cargo-discovered binary, with the actual test code pulled in as
non-discovered leaf modules.

### TestCluster — the layout

Per cluster, a crate's `tests/` directory has **exactly one** aggregator
file `tests/<cluster>.rs` plus leaf files under
`tests/groups/<cluster>/<feature>.rs`. Only the aggregator is a
cargo-discovered test binary; leaves under `groups/**` are invisible to
auto-discovery (cargo only links `.rs` files at depth 1 of `tests/`) and
are pulled into the aggregator's binary via `#[path]`. **Cluster
boundaries mirror `src/` module names — no invented cluster names.**

Directory-tree skeleton:

```
crates/<crate>/tests/
  <cluster>.rs                       # thin aggregator — ONLY #[path] mod lines
  groups/<cluster>/<feature>.rs      # leaf: one behavior, ~100–150 LOC, the editable unit
  groups/<cluster>/support.rs        # per-cluster helper (only if a cluster needs one)
  integration/<behavior>.rs          # Zone B leaf (see two-zone rule below)
```

Each `tests/<cluster>.rs` is the only file cargo sees as a binary for
that cluster. Files under `tests/groups/<cluster>/` have no `main`, so
only the aggregator links. The shared helper, when a cluster genuinely
needs one, uses the single canonical name `support` (never `common`,
`helpers`, or a per-cluster invented name).

### TestAggregator — the aggregator is thin

A `tests/<cluster>.rs` aggregator contains **only declarations**:
`#[path = "groups/<cluster>/<feature>.rs"]` + `mod <feature>;` pairs,
plus optional `use` / attribute lines. It MUST contain **no `#[test]` or
`#[tokio::test]` function directly** — this is exactly what the
test-root-purity fence (EPIC #1438 §7, added in #1440) enforces:
a top-level `tests/*.rs` root file may carry only `#[path] mod` / `mod`
/ `use` / attribute declarations; a `#[test]` or `#[tokio::test]` at
depth 1 of `tests/` is a fence violation.

Example aggregator:

```rust
// crates/orchestrator-runtime/tests/captain.rs
#[path = "groups/captain/freshness.rs"]
mod freshness;
#[path = "groups/captain/redeploy.rs"]
mod redeploy;
#[path = "groups/captain/dispatch.rs"]
mod dispatch;
```

All three leaf modules link into the single `captain` test binary; cargo
sees one binary, not three.

### SharedTestDouble — a double needed by more than one cluster

A test double — a fake/stub implementation of a `pub` port (an `Executor`,
`ReaperSink`, … double) — that more than one cluster needs is a leaf of the
**`support` cluster**: it lives at `groups/support/<double>.rs`, owned by the
`tests/support.rs` aggregator. A consuming cluster does NOT copy it; it
re-includes the **same file** via an **identical**
`#[path = "groups/support/<double>.rs"] mod <double>;` line in its own
aggregator. The `#[path]` target and the module name MUST be byte-identical
across every consumer — one file, one name, many includers.

This is the only sanctioned cross-cluster sharing mechanism. The
type-incompatible-copy hazard the duplicate-`mod` fence exists to catch is two
clusters each defining their **own** `<double>.rs` under the **same** module
name — two files that drift. The hazard is DIFFERENT files under one name,
never the SAME file under one name.

Accordingly the test-root-purity duplicate-`mod` fence keys on the
`(module name, #[path] target)` pair, not the module name alone: a name may
recur across aggregators when every occurrence resolves to the identical
`#[path]` file (sanctioned sharing), and is flagged only when one name resolves
to two DIFFERENT files (or a mix of `#[path]` and a plain `mod` whose file
differs). A `mod` with no `#[path]` is treated as resolving to a per-root file,
so a bare `mod <name>;` recurring across roots is still a violation.

A shared double whose surface is used unevenly across consumers (a constructor
live in one cluster, dead in another) carries `#[allow(dead_code)]` as an OUTER
attribute on each consumer's `#[path] mod` line per ### TestInnerAttribute below
— dead_code is per-binary, and the attribute belongs on the include site, never
as an inner `#![allow(...)]` in the shared leaf.

### TestLeafNaming — deterministic naming rule

The leaf feature filename is derived mechanically from the source file's
stem, so two coders reach the same name independently:

- Take the moved source file's stem.
- Remove a **single** trailing `_test` if present — the cluster
  directory already encodes test-ness, so the inconsistent `_test`
  suffix is dropped (the workspace had 88 files with it, 28 without;
  uniformity is the non-negotiable).
- The result is the leaf filename; the `mod` name equals that leaf
  filename stem.

Examples:

- `metrics_test.rs` → `tests/groups/<cluster>/metrics.rs`, `mod metrics;`
- `lifecycle.rs` → `tests/groups/<cluster>/lifecycle.rs` (unchanged),
  `mod lifecycle;`

**Collision rule (deterministic):** if two source files would collide on
the same leaf stem *within one cluster* (e.g. `freshness.rs` and
`freshness_test.rs` both landing in `groups/captain/`), keep enough of
the original stem to disambiguate — e.g. retain `freshness_check` vs
`freshness` rather than stripping both to `freshness`. The disambiguated
stem is chosen by keeping the source distinction visible; never produce
two leaves with the same `mod` name in one cluster.

### TwoZonePlacement — import-count placement rule

The rule that closes *"where does this test live?"* mechanically, with
**no judgment** — there must never be two valid locations for one test.
To decide WHERE a test lives, count the **distinct in-workspace
(in-repo) modules/crates** the test's `use` statements import (count
`use` prefixes that resolve into the workspace; ignore `std`, third-party
crates, and the crate's own test-support imports):

- **Exactly ONE in-workspace module ⇒ Zone A (unit).** The test lives at
  `tests/groups/<module>/<feature>.rs`; the cluster **is** that module.
  Its path mirrors `src/<module>.rs`.
- **TWO OR MORE in-workspace modules, or it crosses crates ⇒ Zone B
  (integration).** The test lives at `tests/integration/<behavior>.rs`,
  named for the **invariant stated in its doc-comment**, not for any one
  module.

Decision function: count workspace `use` prefixes. One → Zone A. Two+ →
Zone B. **Two coders applying this independently MUST reach the same
location.**

**Tie-breakers (each removes one residual ambiguity):**

- A **spanning** test (Zone B) is owned by the **entry-point / caller**
  module for naming purposes, but it still lives under
  `tests/integration/` — the owning module names the behavior, it does
  not pull the file into a Zone A cluster.
- A **new concept with no existing cluster** is a **spec gap**, not a
  free choice of cluster name. File the `specs/concepts/` heading first
  (spec-first discipline); the heading names the cluster. A test MUST
  NOT invent a cluster name to give itself a home.
- **Unit-vs-integration is a ZONE decision, never a same-directory
  split.** A cluster directory never holds both a Zone A leaf and a Zone
  B leaf for the same behavior; Zone B always routes to
  `tests/integration/`.

### TestInnerAttribute — inner-attribute handling

A leaf that carried a **file-level inner attribute** `#![allow(...)]`
while it was a root binary must have that line **stripped from the leaf**
and **re-applied as an OUTER `#[allow(...)]`** on the leaf's
`#[path] mod <feature>;` line in the aggregator. Inner crate-attributes
(`#![...]`) do not belong on a `#[path]`-included module and are illegal
once the file is included rather than compiled as a crate root.

Before — root binary `tests/captain_redeploy_test.rs`:

```rust
#![allow(clippy::too_many_lines)]

use orchestrator_runtime::captain;

#[test]
fn redeploy_sha_fences_the_fleet() { /* ... */ }
```

After — leaf `tests/groups/captain/redeploy.rs` (inner attr stripped):

```rust
use orchestrator_runtime::captain;

#[test]
fn redeploy_sha_fences_the_fleet() { /* ... */ }
```

After — aggregator `tests/captain.rs` (attr re-applied as outer on the
mod line):

```rust
#[allow(clippy::too_many_lines)]
#[path = "groups/captain/redeploy.rs"]
mod redeploy;
```

### TestFixturePathCarveOut — relative-path carve-out

A leaf whose code reads a path **relative to its own source location**
breaks when moved deeper into `groups/<cluster>/`, because the relative
base changes. The canonical case is `include_str!("../../../seed/...")`
or `include_str!("../fixtures/...")`: the `..` count is computed from the
file's current depth, and moving the file two directories down silently
points the macro at the wrong path.

Such a file is **EXCLUDED from clustering** — it stays a top-level
`tests/*.rs` root binary, and the test-root-purity fence **carves it out
explicitly** (an enumerated exception in the fence's enforced scope, not
a baseline). The canonical excluded file is
`orchestrator-runtime/tests/team_validator_test.rs`.

**Safe counter-case:** a file that reads paths via
`env!("CARGO_MANIFEST_DIR")` is **crate-root-anchored**, not
source-relative — the base is the crate manifest directory regardless of
the file's depth under `tests/`. Such files are **SAFE to move** and are
clustered normally. The carve-out applies only to source-relative
(`..`-counted) paths.

### TestProcessGlobalCarveOut — process-global-state carve-out

Each top-level `tests/*.rs` file is its own cargo-linked binary, hence its
own **process**. Clustering merges several formerly-separate binaries into
one, and the tests inside a single binary run on **parallel threads sharing
one process**. A test that mutates **process-global state** — the current
working directory (`std::env::set_current_dir`, e.g. via a production
`assert_workspace_cwd` guard) or an environment variable
(`std::env::set_var` / `remove_var`) — was isolated by the process boundary
when it was its own binary. After clustering it races any co-resident test
that reads the same global, producing non-deterministic failures (a
CWD-relative `git push` landing in the wrong directory; a subprocess spawned
while `PATH` is transiently empty).

Such a file is **EXCLUDED from clustering** — it stays a top-level root
binary, fence-carved-out, exactly like the relative-path case above. The
canonical excluded files are `coder_runner_cwd_guard_test.rs` (CWD),
`ra_query_prepass_test.rs` (`PATH`), `fsm_hot_path_detached_smoke.rs`
(`GITEA_TOKEN`) and `spawner_test.rs` (`AGENTRY_REDIS__URL`). When in doubt,
grep a candidate cluster's leaves for `set_current_dir` / `set_var` /
`remove_var` before merging; any writer of a process global is carved out.
(A test that only *reads* a global is safe — the race needs a writer.)

### TestReconciliation — conservation ledger (transition proof)

A clustering migration is a **pure rearrangement**, so it must balance a
**double-entry ledger** computed at the merge-base and at HEAD. This
ledger is the EPIC's accountability mandate: the process SHOWS itself it
removed dead test binaries (computed proofs, not assertion). It is a
**TRANSITION proof** — valid for pure-move PRs **only** — recomputed at
merge-base vs HEAD, and **never committed**. Permanence is the fence, not
the ledger (a standing ledger would false-positive on every legitimate
test *addition*).

The four computed quantities:

- **test FUNCTIONS** — total `#[test]` / `#[tokio::test]` functions.
- **test BINARIES** — distinct cargo test-binary targets.
- **`tests/` ROOT files** — `.rs` files at depth 1 of `tests/`.
- **git RENAMES** — rename-detected moves under `crates/<crate>/tests/`.

A balanced pure-move migration satisfies **three equalities**:

1. **functions Δ0** — `FN_head == FN_base` (no coverage dropped).
2. **ROOT Δ == BINARY Δ** — `ROOT_base - ROOT_head == BIN_base - BIN_head`
   (every removed root binary is a removed link step; no orphan root left
   behind).
3. **renames == moved count** — `REN == moved` (moves, not copies).

Ledger summary format (reproduce in the PR body, never committed):

```
RECONCILIATION  <crate>   (merge-base <A> → HEAD <B>)

  test FUNCTIONS     1287 → 1287    Δ    0   ✓ CONSERVED   (no coverage dropped)
  test BINARIES       114 →   12    Δ -102   ✓ REMOVED     (link steps eliminated)
  tests/ ROOT files   114 →   12    Δ -102   = binary Δ    ✓ no orphan root left
  files → groups/                   102      git renames: 102   ✓ moves, not copies

  VERDICT: BALANCED — 102 dead test binaries removed, 0 functions lost.
```

The exact shell snippet that computes the four numbers (run by the
toolchain tier at the merge-base and at HEAD — never written by a coder,
never committed):

```bash
# run by reviewer-mechanical (toolchain tier) at <merge-base> and at <HEAD>:
FN=$(cargo test -p <crate> -- --list 2>/dev/null | grep -c ': test$')          # functions
BIN=$(cargo test -p <crate> --no-run --message-format=json 2>/dev/null \
      | jq -r 'select(.profile.test==true and .target.kind[0]=="test")|.target.name' \
      | sort -u | wc -l)                                                        # binaries
ROOT=$(find crates/<crate>/tests -maxdepth 1 -name '*.rs' | wc -l)             # root files
REN=$(git diff --find-renames --summary develop...HEAD \
      -- "crates/<crate>/tests/" | grep -c '^ rename ')                         # renames
# assert: FN_head == FN_base ; ROOT_base-ROOT_head == BIN_base-BIN_head ; REN == moved
```

That is the whole instrument: four existing commands and three
equalities — no new crate, subcommand, or tool. The ledger lives in the
PR body + brief trace stream and is re-derivable on demand; **the
permanent invariant is the test-root-purity fence, not this ledger.**
