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
| Only `scripts/` / `docs/` / `.cfdb/queries/` (no new pub item) | `Behavior` (prose, judged against the diff), verified by `behavior-anchor-verifier-agentry` |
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

## Behavior anchors — semantic, judged against the diff

A `Behavior` anchor carries a single **prose description of the behavior** the
brief must add a test for — no `tool`, no `test_path`, no `test_name`. The
`behavior-anchor-verifier-agentry` role (the shared `ac-verifier-runner` in
`--mode behavior`) does NOT run or string-match the test: it diffs
`origin/<base_branch>..HEAD` and asks a cheap model (gemini) whether the diff
introduces a test exercising the behavior prose (per
`specs/concepts/brief_contract.md ## Behavior anchor verification`). Execution
is delegated downstream to `ci-watcher-agentry` on the PR's CI status:
behavior-present-in-diff is necessary, CI green is the binding execution proof.

Two authoring rules:

1. **Anchor on the BEHAVIOR, never a path or a fn name.** Write what a test
   must demonstrate ("a unit test asserts `decide_gate` returns
   `SkippedResolverFailed` on a resolver error"), not where it lives or what
   it is called. The coder owns the test's file and name; pinning them ships
   the captain's guess and rejects the coder's correct placement — the exact
   brittleness this anchor shape removes.
2. **The behavior MUST be genuinely new work** the diff delivers, not one
   already covered at base — the model judges presence in the diff. This is
   the behavior-anchor twin of verb-freshness: anchor on something the brief
   genuinely delivers.

### Scaffold-only PRs

A PR touching only `scripts/`, `docs/`, or `.cfdb/queries/` — producing no new
Rust pub item — has no valid `SpecConcept` or `Cfdb` anchor at base commit. Use
a `Behavior` anchor describing the scaffold's runnable behavior:

```json
{
  "kind": "behavior",
  "behavior": "a smoke test asserts the <scaffold> runs clean (exit 0) on a minimal input"
}
```

The brief's CREATE verbs include a test; the verifier confirms the diff adds a
test for that behavior (it does NOT run cargo), and CI runs it for the
execution pass. This is the pattern for `scripts/arch-check.sh` extensions,
`docs/audit/<context>.toml` writers, and `.cfdb/queries/*.cypher` additions
whose only verifiable surface is "the scaffold runs." The greenfield bootstrap
pattern (`docs/captain-doctrine.md`) is the same shape at project bring-up.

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

### Generalization — ALL new pub surface, not just consts

The same family, wider fence: the mechanical reviewer's `ra-query
callers_zero` fence flags **any new top-level `pub` item with zero
workspace production callers** as a split-brain-candidate **blocker**.
Peer-test callers do NOT satisfy it — and since
`arch-ban-inline-cfg-test-in-src` forces peer tests, which force `pub`,
a "lib now, bin consumer next slice" decomposition structurally cannot
pass review, regardless of verb quality.

A brief introducing a new pub item MUST therefore satisfy one of:

- a **production caller introduced in the same brief** — a thin real
  consumer counts (e.g. an observation bin exercising the read path);
  a stub does not (Double Faithfulness rule 6), OR
- the `#[doc(hidden)] pub` peer-test hatch where that sanctioned
  pattern applies (the `meta_captain_dispatcher` composer precedent) —
  cite the precedent in the verb.

Captain-side check at framing (pre-dispatch checklist step 8): every
new pub item a verb implies must have its caller named inside the same
brief's scope. Precedent: `docs/rca/brf_work_1728_mission_gatherer.md`
(two identical `callers_zero` blockers; the slicing, not the coder,
was the defect).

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
