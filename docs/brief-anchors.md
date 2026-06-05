# Brief anchors — intake-gate reference

Reference for the contract-anchor families and the design-constraint
patterns the daemon intake gate and the reviewer tier enforce. Extracted
from `CLAUDE.md ## Brief discipline` so the top-level rules stay lean; this
is lookup material consulted when authoring a specific anchor, not
session-priming. The doctrine that governs *when* to anchor lives in
CLAUDE.md; this file is the *how*.

## Anchor selection by surface

| Brief produces | Anchor kind |
|---|---|
| A new Rust pub item (fn, trait impl, const, binary) | `Cfdb`, on the existing parent/sibling it extends |
| A `specs/concepts/*.md` concept change | `SpecConcept` |
| Only `scripts/` / `docs/` / `.cfdb/queries/` (no new pub item) | `Behavior` (two-SHA), verified by `behavior-anchor-verifier-agentry` |
| Only MODIFY existing tests | a net-new assertion test, or no Behavior anchor + a static `payload.acceptance` command |

## Cfdb / contract anchors

Every contract assertion's `anchor.qname` MUST resolve to an EXISTING cfdb
`Item` at dispatch time. Anchoring on a qname the brief CREATEs is invalid
— intake rejects with `cfdb has no Item with qname X`. Anchor on the
existing parent or sibling the brief modifies or extends:

- Adding a trait impl → anchor on the trait.
- Adding a fn to a module → anchor on a sibling fn or the module
  `pub const`.
- Adding a const → anchor on the enclosing crate/module existing surface.
- Adding a binary → anchor on the bin crate existing surface.

Anchor validation is the daemon intake gate; new qnames must anchor
against existing items (RFC #897 §3 D2).

## SpecConcept anchors — path is relative to `specs/concepts/`

The `path` field of a `SpecConcept` anchor is rooted at `specs/concepts/`,
not at the repo root. `path = "agent_contract.md"` is correct;
`path = "specs/agent_contract.md"` and `path = "specs/dialect.md"` both
fail at intake — the resolver joins `<workspace>/specs/concepts` with the
path and emits the malformed `<workspace>/specs/concepts/specs/…`. Files
outside `specs/concepts/` (e.g. `specs/dialect.md`) are not anchorable as
`SpecConcept` at all, per `specs/dialect.md ## Registry boundary`. See
`specs/concepts/anchor_resolver.md ## ResolverContext` for resolver
semantics.

## Behavior anchors — two-SHA definition proof

`behavior-anchor-verifier-agentry` does NOT run the test. It reads the
named test file at two SHAs via `git show <sha>:<test_path>` and applies
the binary predicate `{not-defined-at-parent ∧ defined-at-HEAD}`
(`crates/agentry-role-runtime/src/bin/behavior_anchor_verifier_runner.rs`,
per `specs/concepts/brief_contract.md ## Behavior anchor verification`).
Execution is delegated downstream to `ci-watcher-agentry` on the PR's CI
status: definition-at-HEAD is necessary, CI green is the binding execution
proof. Two authoring invariants:

1. **The anchored test MUST be net-new** — absent at
   `git merge-base HEAD origin/<base_branch>`, produced by the brief's
   CREATE verbs. Never anchor a `Behavior` assertion on a test the brief
   MODIFIES or one that already exists at base: the parent proof finds it
   defined and rejects as `behavior_anchor_vacuous`. The coder cannot
   repair this — presence at the merge-base is immutable history, so every
   rework re-fails identically until the rework budget exhausts. This is
   the behavior-anchor twin of verb-freshness: anchor on something
   genuinely new.
2. **`test_path` MUST be the leaf file that DEFINES the fn, never a
   `#[path]` aggregator stem.** Clustered tests use a thin
   `tests/<cluster>.rs` aggregator holding only `mod` declarations (per
   `docs/conventions/test_separation.md ## ClusteredRootLayout`); the fn
   lives in `tests/groups/<cluster>/<leaf>.rs`. `git show
   <sha>:tests/<cluster>.rs` reads only the `mod` lines, so the fn is found
   at neither SHA → `behavior_anchor_unmet`. Anchor on the leaf
   (`crates/<crate>/tests/groups/<cluster>/<leaf>.rs`), not the stem.

### Scaffold-only PRs

A PR touching only `scripts/`, `docs/`, or `.cfdb/queries/` — producing no
new Rust pub item — has no valid `SpecConcept` or `Cfdb` anchor at base
commit. Use a `Behavior` anchor:

```json
{
  "kind": "behavior",
  "tool": "cargo",
  "test_path": "crates/<adjacent-crate>/tests/<scaffold>_smoke.rs",
  "test_name": "<scaffold>_runs_clean"
}
```

The brief's CREATE verbs include the test file; the verifier confirms the
new fn is absent at the merge-base and present at HEAD (it does NOT run
cargo), and CI runs the test for the execution pass. This is the pattern
for `scripts/arch-check.sh` extensions, `docs/audit/<context>.toml`
writers, and `.cfdb/queries/*.cypher` additions whose only verifiable
surface is "the scaffold runs." The greenfield bootstrap pattern
(`docs/captain-doctrine.md:246`) is the same shape at project bring-up;
this applies it during steady-state.

### Briefs that only MODIFY existing tests

Flaky-test hygiene, test-isolation, assertion-tightening on pre-existing
`#[ignore]` or live-infra tests have NO valid `Behavior` anchor on the
modified test. Choose one:

- **Preferred:** introduce a NET-NEW, infra-free, deterministic assertion
  test that encodes the invariant the modification protects (e.g. a pure
  unit test asserting the Redis-DB allocations are pairwise disjoint), and
  anchor on that new fn. It turns a one-time diff into a permanent
  regression guard.
- If the change genuinely has no runnable surface, omit `Behavior` anchors
  and pin the change with a static `payload.acceptance` command (a `grep` /
  `! grep` over the changed bytes that the ac-verifier tier runs). With no
  `Behavior` anchors, `collect_behavior_anchors` returns empty and the
  verifier ships without a proof — acceptable ONLY when the static command
  fully pins the change.

## Const-introduction pattern

A `const` introduced into `bin/*.rs` whose only consumer is a
`#[cfg(test)] mod tests` block is flagged dead by
`cargo clippy --all-targets -- -D dead_code` in the non-test compilation
pass. A brief introducing such a const MUST specify one of:

- `#[allow(dead_code)]` on the const, with a doc-comment citing the
  future-consumer issue number, OR
- `#[cfg(test)] const …` so the item only compiles for tests, OR
- an actual production caller introduced in the same brief.

Without one of these three resolutions the const is a latent clippy
blocker and the mechanical reviewer rejects it. Precedent: RFC #897 §3 D2.

## Quality-sensitive verb-narrowing

Briefs targeting any file in the canonical quality-sensitive list MUST
pre-narrow the design surface across four dimensions — reviewer-claude
rejects a verb in this list that omits them (three-strikes rule,
`CLAUDE.md ## Brief failure-analysis discipline`):

1. **RETURN TYPES** — each new pub fn return type expresses ONLY the
   load-bearing semantics. No empty-default sentinels; no `Option<T>` when
   a result enum is more honest; no compound types where a primitive
   carries the meaning.
2. **LOOP SEMANTICS** — every new loop declares its error-handling shape
   (`continue-on-error` / `short-circuit` / `partition-and-aggregate`).
   `?` inside a loop is forbidden unless the verb explicitly says
   "short-circuit on first probe failure is the intended behavior."
3. **REGEX ANCHORING** — every new regex includes its anchor verbatim in
   the brief. Consider what it would match in English prose, not just code
   identifiers.
4. **pub JUSTIFICATION** — every new `pub` item carries a one-line
   rationale (which downstream consumer needs the visibility).

**Canonical quality-sensitive list:**
- Captain CLI: `crates/orchestrator-runtime/src/bin/captain.rs`
- Daemon: `crates/orchestrator-runtime/src/daemon*.rs`
- Freshness: `crates/orchestrator-runtime/src/captain_freshness.rs`
- Reviewer composition:
  `crates/agentry-role-runtime/src/precommit_gate.rs` + `reviewer_*`
- Fence rules: `.cfdb/queries/`
- Infra adapters: `crates/orchestrator-infra/`,
  `crates/orchestrator-runtime/src/executor/`
