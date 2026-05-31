# Council synthesis — real-infra verification gate

Lenses: ddd, clean-arch, rust-systems, solid. Source: `council/realinfra-gate/target.md`.
Outcome: **converged, no second round.** rust-systems' technical findings collapsed
the implementation-altitude contests rather than adding new ones; doctrine precedent
(the `requires_contract` B3→B6 pattern) settled the timing question.

## The reframe (decisive)

The real-infra gate is **not missing** — it is **declared but bypassed at three layers**:

1. **Topology bypass (root cause, solid; verified).** `seed/topologies/agentry-self-host-v0.json`
   — the topology EVERY brief this session used (cache arc, #748, the 724 chain) — does
   **not include `behavior-anchor-verifier-agentry`** at all. Only `agentry-bugfix-v0`
   does. So even a perfectly-authored Behavior anchor would never run. This is why the
   dogfood loop's green has been untrustworthy: the verifier role is structurally absent
   from the production self-host topology.
2. **Substrate bypass (G1).** The verifier + reviewer-mechanical role seeds carry
   `passthru_env: ["GITEA_TOKEN"]` only — no `AGENTRY_REDIS__URL`. A redis-touching test
   in the verifier ECONNREFUSEs, which the two-SHA protocol cannot distinguish from
   "behavior absent." `post-mortem-clusterer-agentry` already proves the fix pattern
   (`AGENTRY_REDIS__URL` passthru + the spawner's `rewrite_loopback_redis_url`,
   `spawner.rs:360`) — **zero new spawner code**.
3. **Discipline bypass (G2).** `brief_classification.md:17` already says
   `BugFix ... must include a Behavior anchor` — but the only predicate is
   `requires_contract()`; there is **no `requires_behavior_anchor()`** to enforce it. A
   BugFix with only a `Cfdb` anchor passes contract-presence and never proves behavior.

## Convergence (all 4 lenses)

- **EXTEND, not CREATE.** The concept is owned by `brief_contract.md ## AssertionAnchor`
  + `#### Behavior anchor verification`. A new spec file would split-brain that bounded
  context. Spec-grep across 35+ files: zero owner for a separate "reality gate."
- **`requires_behavior_anchor(self) -> bool`** — a new predicate on `TaskShape`, strictly
  stronger than `requires_contract`. It is a `pub fn` on the already-headed `TaskShape`,
  so **no new graph-specs heading**.
- **G1 fix = role-seed `passthru_env`**, not a new abstraction.
- **"Reality Gate" stays an alias** (operator doctrine term) for `AssertionAnchor::Behavior`
  + the two-SHA protocol; not a type or heading.

## rust-systems' decisive findings (collapse the contests)

- **The real-infra test tier already exists**: `#[ignore]` + `AGENTRY_TEST_REDIS_URL`
  env-var opt-in, in ~15 test files (`autonomous_resolver_test.rs:83`, `cli_abort.rs`,
  `daemon_resume.rs`, `redis_io_test.rs`, …). **Not** feature flags. Adding
  `[features] integration-live` would double the test-compile surface for zero benefit
  and contradict the convention — rejected (rust-systems N2).
- **The `#[ignore]` trap (new, critical).** The verifier runs `cargo test <name>`
  **without** `-- --ignored`. An `#[ignore]`d test is skipped → EXIT 0 → parent-proof
  "passes" → the anchor is rejected as **vacuous**. So Behavior-anchor target tests MUST
  use the **env-var early-return** pattern (`test_redis_url() -> Option<String>` +
  early-return when redis absent), NOT `#[ignore]`.
- **Zero new `##` headings** (rust-systems N1): every forward type proposed
  (`SubstrateKind`, `InfraSeam`) goes in prose until its implementation PR creates the
  `pub` type — else `graph-specs check` breaks immediately.

## Contest resolutions

| # | Contest | Resolution |
|---|---|---|
| C1 | Where the infra-scope/substrate field lives — anchor (clean-arch) vs `InfraSeam` on payload (solid) vs prose/manual (ddd) | **Deferred to the implementation PR.** Per rust-systems N1 these are forward types → prose now, no heading. The spec states the *invariant* (infra-scope briefs require a Behavior anchor; the verifier needs real infra); the field's exact home is an impl decision. |
| C2 | Permit mechanism — static `net:allow` (ddd) vs dynamic-from-anchor (clean-arch) vs abstract `infra:allow:` token (solid) | **Resolved: existing `AGENTRY_REDIS__URL` passthru** (rust-systems; `post-mortem-clusterer` precedent). The token-class and dynamic-substrate proposals are over-engineering — the mechanism already exists. |
| C3 | Enforcement timing — reject-now (clean-arch NN-4) vs log-first (ddd, solid) | **Resolved: WARN then REJECT**, following the established `requires_contract` B3→B6 doctrine. clean-arch's "certain ground → reject now" is recorded; the operator's own B6 pattern wins absent an override. |
| C4 | Real-infra verification = a `Validator` (clean-arch) vs a post-commit role (ddd N3, solid, rust-systems) | **Resolved 3-1: the `behavior-anchor-verifier` ROLE**, NOT `validation.md`. `validation.md`'s H1 is "gates run *before* the daemon accepts a brief"; Behavior verification runs *post-commit at two SHAs via a role*. So the substrate flows through the **role seed**, not `BriefCtx`. clean-arch's `RealInfraValidator`/`BriefCtx.substrate_requirements` is not adopted. |

No contest survived as unresolvable; the ≥3-contested second-round threshold is not met.

## Per-lens unique contributions

- **solid** — the topology bypass (agentry-self-host-v0 lacks the verifier role) — the
  root cause; and the SST framing ("green" means different things per topology).
- **rust-systems** — the existing `#[ignore]`+env-var tier, the `#[ignore]` vacuous-trap,
  the zero-spawner-code G1 fix via the post-mortem-clusterer precedent.
- **ddd** — EXTEND-not-CREATE rigor + the "substrate" / "acceptance" homonym inventory
  (flagged: the brief payload's free-text `acceptance` field is a homonym with the
  methodology's BDD "acceptance"; a typed `AcceptanceCommand` newtype is a follow-on, out
  of scope here).
- **clean-arch** — the Dependency-Rule framing (the gate depends on fakes, the low-fidelity
  double) and the captain-declares-intent principle.

## Spec extensions authored (prose-only, graph-specs stays 0)

- `brief_classification.md` — `requires_behavior_anchor` predicate invariant + the topology
  invariant (a `requires_behavior_anchor` brief must dispatch on a verifier-bearing
  topology).
- `brief_contract.md` — a `#### Real-infra substrate for Behavior anchor verification`
  subsection: `AGENTRY_REDIS__URL` passthru, the env-var-early-return (not `#[ignore]`)
  rule, and the verifier-role-presence requirement.

## Implementation slices (decompose via /to-issues, dogfood through the fleet)

- **R-1** Add `AGENTRY_REDIS__URL` to `passthru_env` in `behavior-anchor-verifier-agentry`
  + `reviewer-mechanical-agentry` seeds (G1; zero spawner code). `redeploy_required`.
- **R-2** Add `behavior-anchor-verifier-agentry` to `agentry-self-host-v0` topology +
  wire it into the message_graph after the coder/reviewer stage (the topology bypass).
  `redeploy_required`.
- **R-3** `requires_behavior_anchor(self) -> bool` on `TaskShape` (exhaustive match, no
  wildcard; true for BugFix/Feature/Migration) + intake check (WARN first, B6 reject
  later) when `changed_files` touch `crates/orchestrator-infra/`,
  `crates/orchestrator-runtime/`, or redis-wiring `seed/roles/`.
- **R-4** Convert the existing `#[ignore]` real-infra tests that are (or will be) Behavior
  anchor targets to the env-var-early-return pattern, so the verifier's `cargo test <name>`
  does not read a skip as vacuous-pass.
- **Follow-on (not this council):** typed `AcceptanceCommand` newtype (ddd's homonym).

The first dogfood proof of the whole gate: re-run a #748-shaped brief WITH a Behavior
anchor on a real-redis test, on the verifier-bearing topology — it must fail at parent
(reaper no-op) and pass at HEAD (reaper works). That is the Reality Gate doing its job on
the exact bug class that motivated this council.
