# Brief contract

> Status: **draft**. Captain doctrine B1 lands the typed shape in
> `crates/orchestrator-types/src/contract.rs`. No daemon validation, no
> Brief schema integration, no captain CLI in this slice — those follow
> as B2-B6.

A validation contract is a typed artifact a captain authors per
non-trivial brief, declaring what must be true after the brief lands.
Each assertion is anchored either to a cfdb qname (verifiable
structurally), a graph-specs concept (verifiable as spec-conformance),
or a behavior target (verifiable against real infra). Assertions
without anchors are forbidden — that is the structural shift that
makes contracts more than prose.

This brief is purely the typed data model + tests + concept spec.
Subsequent slices: B2 introduces the `TaskShape` enum (later split from
the validator-pipeline enum into `TaskShape` + `ValidatorPipeline` by
B2.5 — see `brief_classification.md`) gating when contracts are
required; B3 plumbs `Option<Contract>` onto the Brief
payload and runs anchor validation at daemon intake (log-only
initially); B4 seeds the first topology shape; B5 adds a captain CLI;
B6 switches validation to reject-mode after evidence accrues.

## Contract

Top-level container. A signed brief carries an optional Contract
(introduced now as a type, made required for non-trivial brief kinds
in a later slice).

- depends on: BriefId
- depends on: Assertion

## Assertion

One claim about post-brief state. Carries an id, prose description,
and an anchor that grounds the claim in something verifiable.

- depends on: AssertionId
- depends on: AssertionAnchor

## AssertionAnchor

Discriminated union over three verifiable forms: Cfdb (a qname that
must resolve in the workspace's cfdb keyspace), SpecConcept (a section
in `specs/concepts/` that must resolve via graph-specs), Behavior (a
live-system target verifiable against real infra). An anchor is
mandatory; an Assertion without an anchor is rejected at parse time by
`deny_unknown_fields` plus the enum's structure.

#### Behavior anchor verification

The protocol for verifying an `AssertionAnchor::Behavior` against
real infra. A Behavior anchor names a test that pins the asserted
post-brief state. The daemon proves the anchor with a definition
check at two SHAs:

1. **Parent proof.** Read the named test file at `base_branch` HEAD
   via `git show <parent_sha>:<test_path>` and assert that the test
   fn is NOT defined within. If the test is already defined there,
   the asserted behavior already holds — the brief has no
   work-to-prove, and the Behavior anchor is rejected as *vacuous*.
2. **Result proof.** Read the named test file at the coder's
   resulting commit via `git show <head_sha>:<test_path>` and assert
   that the test fn IS defined within. If absent, the brief did not
   produce the anchored test and the Behavior anchor is rejected as
   *unmet*.

A Behavior anchor is verified only when both proofs hold:
not-defined-at-parent ∧ defined-at-HEAD. Either single proof in
isolation is insufficient — a test defined at HEAD without a parent
absence-proof could already have existed before the brief; a test
absent at parent without a HEAD presence-proof leaves the asserted
behavior unsourced.

**Execution-pass proof is delegated to CI.** The verifier does NOT
run `cargo test` — agent containers do not compile (per the role
fence in `specs/concepts/allowed_tools.md ## AllowedTools` and the
substrate-load incident filed as #1190 / 2026-05-26 09:14-09:44Z,
where four parallel `cargo test --test <stem>` invocations inside
the verifier container OOM-killed the host with exit_code=137).
The downstream `ci-watcher-agentry` role blocks the brief on the
PR's CI status; a behavior that fails to execute fails the PR check
the same way any other regression would. Definition-at-HEAD is
necessary but not sufficient — CI green is the binding execution
proof.

The anchor carries three fields supplied by the captain at brief
authoring:

- `tool` — verification tool identifier (initially `cargo`; future
  variants per target_repo language).
- `test_path` — path to the test file within target_repo.
- `test_name` — fully-qualified test identifier passed to the tool
  (e.g., `crate::module::regression_for_<bug>` for `cargo test`).

These are checked at intake (per the B6 anchor-existence pass) as
file-system path resolution for `test_path` plus tool-specific
test discovery for `test_name`.

Distinct from `reviewer_fence` — that context owns ra-query-
consulting static-analysis fences with `Threshold`-shaped
comparisons (numeric counts or severity ladders). Behavior anchor
verification reads the test file at two SHAs and compares the
results against the binary {not-defined-at-parent ∧ defined-at-
HEAD} predicate. The two contexts share the
`FindingOrigin::Mechanical` output shape but differ on three axes:
tool source (per-brief anchor vs. workspace-wide ra-query),
predicate shape (binary two-state vs. threshold comparison), and
parameter source (captain-supplied vs. fixed by the fence matrix).

Producer: a role in the BugFix topology that runs the two-SHA
proof after the coder's commit lands and before shipping. The
role emits `FindingOrigin::Mechanical { tool: <anchor.tool>,
rule: "behavior_anchor_red_green" }` findings on breach.
Specifying which role and where it sits in the topology is out of
scope for this concept — it is a `seed/topologies/` decision.

Consumer: the daemon's rework loop on Blocker findings; the
dashboard for visibility into per-brief Behavior anchor outcomes.

## AssertionId

Newtype wrapper for assertion identifiers (e.g., `"A1"`, `"A2"`).
String inside, hashable, used as a key.

#### Real-infra substrate for Behavior anchor verification

The post-#1190 verifier protocol is a pure git-blob read — `git show
<sha>:<test_path>` from `/workspace` (a read-only mount) — and a pure
string-match for the test fn definition. The verifier container does
not compile, does not network out, and does not require any backing
infrastructure beyond the git workspace itself. Substrate invariants
the prior protocol carried (passthru of `AGENTRY_REDIS__URL`,
`AGENTRY_MEILI__URL`, ignore-vs-early-return discipline, `--test
<stem>` argv shape) no longer apply to the verifier — they remain
binding for the **target test**, since CI is the binding execution
proof and CI runs the test against real infra. The realinfra-gate
council's synthesis (`council/realinfra-gate/synthesis.md`) still
governs CI-side execution; the verifier no longer participates in
that loop.

One operational invariant remains:

- **A brief whose `TaskShape::requires_behavior_anchor()` is true MUST be
  dispatched on a topology that includes at least one role with `Behavior`
  in its `verified_anchor_kinds` (see `registry.md ## AgentRole`).**
  Without such a verifier role, the Behavior anchor is never checked —
  a gate bypass equivalent to having no gate. **WHY:** the verifier is a
  topology role, not an intake validator; topology selection that omits it
  silently disables the Reality Gate (this is exactly why the cache arc and
  #748 shipped unverified). The gate detects coverage via
  `AgentRole.verified_anchor_kinds` resolved through
  `IntakePort::fetch_role` (see `intake_validation.md ## IntakePort`), not
  a hardcoded role name — retiring or swapping the verifier role is a pure
  data edit (`just reseed`; core never recompiles). RFC:
  `docs/rfc/RFC-role-classification-inversion.md § §5`.

#### Operational invariants (not enforced by graph-specs)

- Every Assertion has exactly one anchor.
- `precursor_artifacts` in a Contract are file paths that must exist
  in target_repo at base_branch; subsequent slices will validate this
  at intake.
- Contracts are immutable once dispatched; the typed shape is what
  makes them auditable across captain sessions.
- Brief.contract is observed but not validated against ground truth in
  B3. Anchor existence (cfdb qname resolution, graph-specs concept
  resolution, file-system path resolution for precursor_artifacts) is
  checked at intake in B6.
