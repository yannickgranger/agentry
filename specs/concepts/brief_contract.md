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
post-brief state. The daemon proves the anchor by running that test
at two SHAs:

1. **Parent proof.** Run the named test at `base_branch` HEAD
   before the coder's commit. The test MUST fail. A passing test at
   parent means the asserted behavior already holds — the brief has
   no work-to-prove, and the Behavior anchor is rejected as
   *vacuous*.
2. **Result proof.** Run the named test at the coder's resulting
   commit (HEAD after the brief). The test MUST pass. A failing
   test at HEAD means the brief did not move the asserted behavior
   to green, and the Behavior anchor is rejected as *unmet*.

A Behavior anchor is verified only when both proofs hold:
red-at-parent ∧ green-at-HEAD. Either single proof in isolation is
insufficient — a test that passes at HEAD without a parent-red
proof could be tautological (asserts something already true); a
test that fails at parent without an HEAD-green proof could pin a
different class of bug than the one the brief addresses.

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
verification consults the project's test runner at two SHAs and
compares results against the binary {red-at-parent ∧ green-at-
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

The protocol's "verifiable against real infra" claim is only honored when
the verifier container can actually reach the infra the named test
exercises. Three substrate invariants close that gap (authored by the
realinfra-gate council; see `council/realinfra-gate/synthesis.md`):

- **The verifier role declares `AGENTRY_REDIS__URL` passthru.** A role that
  runs the two-SHA proof against a redis-touching test MUST list
  `"AGENTRY_REDIS__URL"` in its seed `passthru_env` (the
  `post-mortem-clusterer-agentry` role is the precedent). The spawner
  rewrites a loopback host (`127.0.0.1` / `localhost`) to the
  `agentry-dev-redis:6379` endpoint on `agentry-net`
  (`orchestrator-runtime/src/spawner.rs` `rewrite_loopback_redis_url`), so a
  container on `agentry-net` reaches the state redis by name — **no new
  spawner code**. **WHY:** without it the test ECONNREFUSEs, and the two-SHA
  protocol cannot distinguish "redis unreachable" from "behavior absent" —
  every Behavior anchor on an infra path is then silently vacuous (the failure
  class behind the #748 / F2 / #680 false-greens).

- **The role declares `AGENTRY_MEILI__URL` passthru when it touches the
  memory substrate.** Mirror of the redis rule above for the Meilisearch
  substrate (#474). The `intent-indexer-agentry` role is the precedent. The
  spawner rewrites a loopback host to the `agentry-meilisearch:7700`
  endpoint on `agentry-net`
  (`orchestrator-runtime/src/spawner.rs` `rewrite_loopback_meili_url`), so
  a container on `agentry-net` reaches the meili by name. Without the
  rewrite the runner inside the container resolves `127.0.0.1:7700` to its
  own loopback (where nothing listens) and every index_brief call fails
  with ECONNREFUSED — the failure mode behind the live cascade observed
  2026-05-25.

- **A Behavior-anchor target test uses env-var early-return, NOT `#[ignore]`.**
  The verifier runs `cargo test --test <stem(test_path)> <test_name>` WITHOUT
  `-- --ignored`; an `#[ignore]`d test is skipped, reports EXIT 0, and the
  parent-proof reads it as *passing* → the anchor is rejected as **vacuous**.
  The workspace's real-infra convention (`#[ignore]` + `AGENTRY_TEST_REDIS_URL`,
  ~15 test files) is correct for ad-hoc runs but breaks the verifier. A
  Behavior-anchor target must instead early-return a *failure* signal when its
  infra is absent (the `test_redis_url() -> Option<String>` early-return pattern
  in `autonomous_resolver_test.rs`), so a missing substrate cannot masquerade as
  a vacuous pass. **WHY:** the verifier's `parent_exit == 0 → vacuous` check
  cannot tell "passed" from "skipped"; the early-return pattern preserves the
  red-at-parent proof.

  The `--test <stem(test_path)>` flag selects the compiled test *target* by
  name (i.e. the file stem of `test_path`, e.g. `foo` for `tests/foo.rs`).
  Without it, `cargo test <test_name>` treats the positional argument as a
  substring filter across all test targets and exits 0 when zero tests match —
  so any new test name at the parent SHA (where the file does not yet exist)
  would silently pass the parent-proof, causing a false **vacuous** rejection.
  With `--test <target>`, cargo emits `no test target named <target>` and exits
  non-zero when the file is absent — correctly marking the anchor as
  non-vacuous and allowing the HEAD-SHA check to proceed.

- **A brief whose `TaskShape::requires_behavior_anchor()` is true MUST be
  dispatched on a topology that includes `behavior-anchor-verifier`.**
  `agentry-self-host-v0` does not include the verifier role today, so a
  Behavior anchor dispatched there is never run — a gate bypass equivalent to
  having no gate. **WHY:** the verifier is a topology role, not an intake
  validator; topology selection that omits it silently disables the Reality
  Gate (this is exactly why the cache arc and #748 shipped unverified).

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
