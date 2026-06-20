# Reviewer fence

> Status: **draft**. Type-table landing PR: brief Y.2. The
> `agentry-role-runtime` lib now carries `FenceKind`, `UnwrapSeverity`,
> `Threshold`, and the `FENCE_MATRIX` const that drives deterministic
> reviewer fences. Y.3 wires `run_fence` to consume the matrix; Y.6
> integrates the fence pass into the reviewer container and graduates
> this spec to ratified.

The bounded context that owns *deterministic gating fences* run by the
reviewer before any model-driven review. Each fence consults `ra-query`
(rust-analyzer-on-disk), compares the result against a `Threshold`,
and emits a Blocker `FindingOrigin::Mechanical { rule }` finding when
the threshold is breached. The matrix-as-data shape keeps adding a
sixth fence to a one-row policy edit, no logic change.

Not every fence in `run_fence` is a `FenceKind` matrix row. The
**specs/concepts promotion fence** is a git-diff-based check (not an
`ra-query` metric): a concept heading ADDED to `specs/concepts/` must be
promoted verbatim from a Captain-authored `specs/drafts/` entry — a novel,
coder-authored concept heading is a Blocker (`rule =
concept_heading_not_promoted`), routing the coder to raise the new-type gap
for the Captain to author rather than self-authoring the contract layer it is
checked against. Prose under an existing heading stays legal; only added
heading lines are inspected. It rides in `run_fence` so it fires in both the
coder self-gate and the read-only `reviewer-claude` container (it only reads
the diff and the draft files). It fails open on a `git diff` infra error
(Warn, `rule = specs_promotion_fence_skipped`); a detected novel heading is
always a Blocker.

## FenceKind

The fence variant. Each kind names one ra-query subcommand call and
one `rule` string for the emitted mechanical finding:

- `Complexity` — `ra-query complexity`, per-function cognitive
  complexity exceeds the threshold.
- `Unwraps` — `ra-query unwraps`, severity at threshold or above.
- `CallersZero` — `ra-query callers <file:line:col>` reports zero
  callers on a newly added pub item. "Newly added" is relocation-aware: a
  pub declaration whose (kind, name) also appears on the diff's deletion
  side — or in the pre-diff surface of another changed file — is a MOVE,
  not a new item, and is excluded before the callers query. A relocated
  item's caller graph is pre-existing reality; flagging it dead-on-arrival
  makes any Portage moving a spec-anchored zero-caller placeholder
  structurally unpassable (the brf_work_1906_memory_crate_v1 scar).

Per-variant ra-query subcommand invocations are now routed through the
canonical `agentry_role_runtime::ra_query::RaQueryClient` (new spec:
`ra_query.md ## RaQueryClient`). No behavioral change to `FenceKind` itself.

## UnwrapSeverity

The severity ladder for `ra-query unwraps` output. Ordered
`Low < Medium < High < Critical`; threshold comparisons use `>=`.
Independent of `review::Severity` because `ra-query unwraps`
classifies on its own axis (call-site context, panic surface) before
the fence translates a breach into a Blocker review finding.

## Threshold

The shape of a fence comparison. Three forms cover all current
fences:

- `GreaterThan(u32)` — numeric count strictly above N (clones,
  complexity).
- `SeverityAtLeast(UnwrapSeverity)` — unwrap severity at or above
  the named rung.
- `EqualTo(u32)` — numeric count equal to N, used by `CallersZero`
  to gate dead-on-arrival pub items.

## FenceScope

The file-scope policy column of `FENCE_MATRIX`: which changed `*.rs`
files a fence row scans. Two variants:

- `SrcOnly` — changed files outside `tests/` (the historical scope;
  complexity and callers-zero keep it — their enforcement surfaces do
  not lint test code).
- `AllChanged` — every changed `*.rs` file including `tests/` (the
  unwraps fence's scope, per
  `reviewer_fence.md INV-reviewer_fence-scope-parity`: the mechanical
  reviewer compiles `clippy --workspace --all-targets`, which lints
  test code, so a fence that skips `tests/` is a structural
  false-green — #1823).

A `FenceScope` is policy DATA on the matrix row (the
INV-reviewer_fence-matrix-driven shape: adding or changing a fence's
scope is a one-row policy edit, no logic change); the diff-enumeration
consumer applies the row's scope when selecting files for that fence's
ra-query pass. `Copy` policy enum, no behaviour of its own.

## RaQueryPrePass

The outcome of the informational ra-query pre-pass run by the
reviewer-claude container before the LLM review (Phase 2.2 #87).
Distinct from the fail-closed `run_fence` Blocker pipeline: the
pre-pass calls `ra-query unwraps`, `ra-query complexity`, and
`ra-query callers` against the diff, folds the responses into
Warn-severity Mechanical findings, and lets the LLM see the
resulting `severity:category:file:line:message` summary as part of
its prompt so architectural review does not re-flag mechanical
issues by hand.

Fields:

- `findings` — Warn-severity `ReviewFinding`s emitted as informational
  context (categories `unwraps`, `complexity`, `callers`).
- `skipped_reason` — `Some(<short>)` when the binary is missing or
  any ra-query call fails. The reviewer emits a structured
  `ra-query pre-pass skipped` event and continues with LLM-only
  review. `None` on a successful pass.

The pre-pass is non-blocking by design: blockers belong to
`run_fence` (deterministic gating). The pre-pass shapes LLM
attention, not the verdict.

The ra-query binary version is pinned in `.cfdb/ra-query.rev` (single
source of truth, mirroring siblings `.cfdb/cfdb.rev` and
`.cfdb/graph-specs.rev`). The operator runs `just ra-query-binary` to
install the pinned revision into `~/.local/bin/ra-query` for the
reviewer-claude container bind-mount. Introduced by #925 R3 / #1103.

#### Operational invariants

- INV-reviewer_fence-matrix-driven: **Every reviewer fence is one row in `FENCE_MATRIX`; adding a sixth fence is a one-row policy edit, no logic change.** Per H1: the matrix-as-data shape keeps the fence pass deterministic and policy-edit-friendly. `run_fence` consumes the matrix; no fence is hardcoded outside it.
  [enforced-by: prose-only — `FENCE_MATRIX` is a `pub const` in `crates/agentry-role-runtime/src/precommit_gate.rs`; `run_fence` iterates it; behavioural coverage in fence-pass integration tests; retire-when: arch-ban-fence-logic-outside-matrix — when a cypher rule can detect fence-decision logic outside the matrix consumer, promote]

- INV-reviewer_fence-threshold-comparison: **Each fence emits a Blocker `FindingOrigin::Mechanical { rule }` finding when the `ra-query` result exceeds the row's `Threshold`.** Per H1: the fence consults ra-query (rust-analyzer-on-disk), compares the result against a `Threshold`, and emits the finding when breached. No fence emits a Warn-severity finding (all are Blocker by construction); the `rule` string is derived from `FenceKind`.
  [enforced-by: prose-only — fence emission logic at the match-on-Threshold call site; behavioural coverage in fence-emission tests for each FenceKind variant; retire-when: never — Blocker-only is doctrine (a deterministic mechanical fence has no informational mode)]

- INV-reviewer_fence-scope-parity: **The unwraps fence's file scope equals the mechanical reviewer's lint scope.** The reviewer compiles with `clippy --workspace --all-targets -- -D warnings`, which lints test code; a fence that skips `tests/` files is a structural false-green — the coder commits believing the diff is clean, and the same unwrap surfaces one full review round later as the reviewer's blocker (#1823: three briefs in one day burned five review rounds on statically-visible findings the fence had skipped). Every changed `*.rs` file in the diff, `tests/` included, is in the unwraps fence's scope. Scope parity is per fence kind: complexity and callers-zero scoping follow their own enforcement surfaces; only a fence whose downstream enforcer lints a surface may not skip that surface.

  Parity has a **class dimension** with the same rationale inverted: the fence may not BLOCK a call class its downstream enforcer never lints. Clippy's unwrap-class surface is `unwrap_used` only — `expect_used` is intentionally absent from the workspace lint policy (`.expect("context")` is idiomatic in tests and in panic-with-context code; Cargo.toml `[workspace.lints.clippy]`). A fence that blocks `expect` sites manufactures Blockers no reviewer confirms and wedges any brief whose diff touches an existing test file (brf_work_1905_observe_crate_v2: 66 false-red Blockers on pre-existing test expects while reviewer-mechanical shipped the same diff — `docs/rca/brf_work_1905_observe_crate_v2.md`). The fence counts `unwrap` sites only; `expect` sites are skipped at the finding translation.
  [enforced-by: prose-only — file-selection at the fence's diff enumeration; behavioural coverage: a changed tests/ file carrying an unwrap must yield a Blocker from the fence pass; retire-when: never — parity with the enforcing reviewer is the fence's reason to exist]
