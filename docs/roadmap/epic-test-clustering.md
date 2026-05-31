# EPIC — Test organization: clustered binaries with conservation-accounted migration

> **Status:** plan-of-record, awaiting dispatch.
> **Authored:** 2026-05-31 (Captain, post 5-lens council).
> **Filing note:** forge MCP was unreachable at authoring time; this document
> is the source `/to-issues` consumes to create the tracker EPIC + child
> issues once forge is reachable. Issue IDs below are placeholders `E-NN`.
> **Base commit for all counts:** `develop` HEAD `2685160`.

> **Code budget (binding):** this is a MIGRATION. It writes **almost no code**.
> The only non-test-move artifacts the entire EPIC produces are:
> 1. one convention doc section (`docs/conventions/test_separation.md`), and
> 2. one ~20-line grep fence in `scripts/arch-check.sh`.
>
> Everything else is `git mv` of existing test files + thin `#[path]`
> aggregators. **No new crate, no new binary, no new tool, no new
> subcommand.** All verification reuses tools already in the workspace
> (`cargo test --list`, `cargo test --no-run`, `git`, `cargo clippy`,
> `cargo machete`, `graph-specs`, `rg`). If a child issue proposes building
> new tooling, it has drifted from this budget and must be reframed.

---

## 1. Problem (the WHAT)

`cargo test --workspace` (`.gitea/workflows/ci.yml:124`, mirrored `justfile:328`)
takes **10+ minutes**. The cause is mechanical, not test-runtime: every `.rs`
file directly under a crate's `tests/` directory is compiled **and linked as
its own binary**. The workspace currently has:

| Crate | top-level `tests/*.rs` (= link steps) |
| :--- | ---: |
| orchestrator-runtime | 114 |
| agentry-role-runtime | 42 |
| orchestrator-types | 25 |
| coder-precommit | 10 |
| orchestrator-dashboard | 9 |
| orchestrator-infra | 4 |
| validators | 3 |
| quality-fast | 3 |
| trace-query | 1 |
| **TOTAL** | **211** |

211 separate link steps against each crate's full dependency graph. The CI
profile **already** captures the per-link cost levers — mold linker,
`line-tables-only` debuginfo, sccache(6382), `CARGO_INCREMENTAL=0` — so the
only remaining lever is the **link-step count**. The fix reduces the number of
test binaries without losing test clarity, and **without leaving any dead code,
dead artifact, stale spec, or stale doc behind** — proven by **computed
evidence from existing tools**, not assertion.

**Invariant baseline (indicative, recomputed at dispatch — never trusted from
this doc):** `grep -rhcE '^\s*#\[(tokio::)?test\]' crates/*/tests/*.rs` reports
**1287** attribute sites today. The *authoritative* per-crate count is whatever
`cargo test -p <crate> -- --list | grep -c ': test$'` yields at the brief's
merge-base; that number — not this one — is what each issue's ledger conserves.

---

## 2. Goal & exit condition (the success state)

- Test binaries reduced **211 → ~30** workspace-wide (the diminishing-returns
  elbow at 16 CI cores; below it, further consolidation is noise and harms the
  warm incremental relink loop). Expected CI: **10 min → ~4–5 min**.
- Test **functions conserved** — proven per issue by a tool-computed balance
  sheet (Δ functions == 0), not by "CI is green".
- Every consolidated binary's disappearance is **accounted** (debited as a
  removed root binary, credited as a present group module) — double-entry, so
  removal cannot be faked by deletion.
- A **structural fence** (`scripts/arch-check.sh`) makes re-fragmentation
  impossible: no new per-file test binary can land.
- Zero dead code, zero orphan artifact, zero stale spec, zero stale doc — each
  guarded by a **computed proof** (existing tool) re-run per issue.

**Exit condition:** all child issues closed; the fence is unconditional
workspace-wide and re-derived by CI every push; `cargo test --workspace --tests`
is the CI command.

### Non-goals (anti-scope)

- **No new tooling.** The conservation ledger is a shell snippet over existing
  commands, not a new `quality-fast` subcommand or any other built artifact.
  (Cut from an earlier draft as out-of-budget per the code-budget note above.)
- **No permanent reconciliation CI phase.** The ledger is a *transition* proof —
  it only holds for pure-move PRs. As a standing check it would false-positive
  on every legitimate test *addition*. Permanence is the **fence**, not the
  ledger.
- **Not** collapsing to one binary per crate (kills warm-relink and
  brief-editability; saves only ~2–4s past the elbow).
- **Not** adopting cargo-nextest (parallelizes *execution*, not *link*).
- **Not** migrating the four trivial crates (infra=4, validators=3,
  quality-fast=3, trace-query=1) — below the elbow; left flat, fence does not
  enforce them.

---

## 3. Architecture decision (the HOW — council synthesis)

Five lenses (performance, LLM-friendliness, placement-determinism, anti-drift
fence, migration-pragmatics) deliberated. The ratified layout:

### 3.1 Clustered binaries, boundary = `src/` module

```
crates/<crate>/tests/
  <cluster>.rs                       # thin aggregator — ONLY #[path] mod lines
  groups/<cluster>/<feature>.rs      # leaf: one behavior, ~100–150 LOC, the editable unit
  groups/<cluster>/support.rs        # per-cluster helper (only if a cluster needs one)
```

`tests/<cluster>.rs` is the only file cargo sees as a binary. Files under
`tests/groups/<cluster>/` are invisible to auto-discovery (no `main.rs` there),
so only the aggregator links. Cluster boundaries mirror `src/` module names —
no invented cluster names.

### 3.2 Two zones split by import-count (the placement determinism)

The rule that closes *"where do I put this test / where is it?"* — mechanical,
no judgment:

- **Zone A (unit)** — test imports **exactly one** workspace module →
  `tests/groups/<module>/<feature>.rs`. Path mirrors `src/<module>.rs`.
- **Zone B (integration)** — test spans **2+ modules or crosses crates** →
  `tests/integration/<behavior>.rs`, named for the invariant in its doc-comment.

Decision function: count `use` prefixes into the workspace. One → A. Two+ → B.
Two coders reach the same location independently.

**Tie-breakers:** spanning test → owned by the **entry-point/caller** module.
New concept with no cluster → that is a **spec gap**, file the
`specs/concepts/` heading first (spec-first discipline); the heading names the
cluster. Unit-vs-integration is a *zone* decision, never a same-directory split.

### 3.3 Naming — uniform, suffix dropped

Path already encodes test-ness; drop the inconsistent `_test` suffix
(today 88 with / 28 without). `tests/groups/captain/freshness.rs`, not
`captain_freshness_test.rs`. Uniformity is the non-negotiable; the fence
enforces it. (Renames only — no content change.)

### 3.4 No helper-module collapse needed

**Verified on develop HEAD:** zero shared test-helper modules — no
`tests/common`, no `tests/support`, no `mod X;`, no `#[path]`, anywhere. The
"three-way support/common/helpers split" raised in council was a substring
artifact and **does not exist**. The migration therefore *introduces* the first
shared helper (only where a cluster genuinely needs one) under the single
canonical name `support` from day one. **No legacy split to unwind.**

### 3.5 Verified per-crate hazards (handled, not discovered late)

- **4 inner-attribute files** carry `#![allow(clippy::…)]` (illegal once
  `#[path]`-included): `orchestrator-runtime/tests/{captain_redeploy_test,
  per_target_resolver_test,materialization_test}.rs`,
  `orchestrator-types/tests/redeploy_required_test.rs`. The attr moves to an
  **outer** `#[allow(…)]` on the aggregator's `#[path] mod` line.
- **1 fixture-path file**: `orchestrator-runtime/tests/team_validator_test.rs`
  uses `include_str!`/`../fixtures`. Relative paths break when moved down a
  level → **excluded from clustering, stays a root binary**. Re-grep at dispatch.
- **2 `tests/fixtures/` dirs** (agentry-role-runtime, quality-fast) are data,
  not modules — untouched.
- **Zero** `#![cfg(feature)]` gates and **zero** `required-features` — the
  cfg-relocation hazard is moot here.

---

## 4. The accountability technique — differential conservation accounting

> This is the heart of the user mandate: *the process must SHOW itself it
> removed the dead code — computed proofs, not prompt or hand-waved
> verification.* It is achieved by **composing existing tools**, not by
> building one.

A test migration is a **pure rearrangement**, so two quantities have known
invariants that form a **double-entry ledger**:

```
RECONCILIATION  <crate>   (merge-base <A> → HEAD <B>)

  test FUNCTIONS     1287 → 1287    Δ    0   ✓ CONSERVED   (no coverage dropped)
  test BINARIES       114 →   12    Δ -102   ✓ REMOVED     (link steps eliminated)
  tests/ ROOT files   114 →   12    Δ -102   = binary Δ    ✓ no orphan root left
  files → groups/                   102      git renames: 102   ✓ moves, not copies

  VERDICT: BALANCED — 102 dead test binaries removed, 0 functions lost.
```

Every consolidated file is **one transaction that must appear on both sides** —
debited as a removed root binary **and** credited as a present group module.
The failure modes map exactly to an unbalanced ledger:

| Failure mode | Ledger symptom |
| :--- | :--- |
| File moved-but-never-declared in an aggregator (silent coverage amputation, CI still green) | debit with no credit → **functions Δ < 0** → UNBALANCED |
| Old root left in place (orphan binary, link win evaporates) | credit with no debit → **binary Δ ≠ −moved** → UNBALANCED |
| Tests deleted to make a binary "vanish" | books lose value → **functions Δ < 0** → UNBALANCED |
| Copy instead of move | git renames < moved → **rename clause fails** |

The process **shows** it removed dead binaries because the −Δ binary debit only
validates against the conserved-function credit. Removal cannot be faked.

### 4.1 The instrument — composed existing tools (NO new code)

Per global doctrine §6.7 ("no hand-forged tool artifacts") and the agentry
precedent of `arch-check.sh:27` (which `rm -rf`s and re-extracts cfdb every run
rather than trusting a committed artifact), the ledger is **computed at HEAD and
at the merge-base from the live tree** — never written by a coder, never
committed. The four numbers come from tools already present:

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

That is the whole "instrument": four existing commands and three equalities. No
crate, no subcommand, no product.

### 4.2 Where evidence lives

Per project doctrine *"repo files describe current state, not history"*:

- **End state** → in the repo: clustered tests + the test-root-purity fence
  (the standing invariant, "it is clean now").
- **Transition evidence** (the balance-sheet numbers + adversarial verdict, "we
  got clean by removal, not deletion") → **PR body + brief trace stream**,
  re-derivable on demand by re-running §4.1. No committed migration-ledger file
  accumulating history.

The **fence** is a *state* invariant (a greenfield crate also passes it); the
**ledger** is the *transition* proof that the removal actually happened and
balanced. Only the fence is permanent infra.

---

## 5. Universal Definition of Done (inherited by EVERY child issue)

> No issue is closeable on prose. Each AC below has a **single existing-tool
> command whose output IS the proof**. Each issue's verification spawns an
> **adversarial read-only sub-agent** charged to *refute* the no-dead-X claims by
> independent recomputation. All artifacts are tool-emitted, posted to the PR
> body + brief trace. The coder never compiles (doctrine: coders read; the
> toolchain tier — `reviewer-mechanical`, rust:1.93 — computes proofs).

### 5.1 The seven computed proofs (each AC → one artifact, all from existing tools)

| # | AC (claim) | Computed proof (existing-tool command) | Artifact |
| :- | :--- | :--- | :--- |
| P1 | No test function lost; binaries reduced by exactly the move count | §4.1 snippet at merge-base vs HEAD → three equalities hold | `reconcile.txt` |
| P2 | No orphan binary; moves are renames not copies | `git diff --find-renames --summary develop...HEAD -- 'crates/<c>/tests/' \| grep -c '^ rename '` == moved-count; only adds under `tests/` are aggregators | `rename-shape.log` |
| P3 | No dead code introduced | `cargo clippy -p <c> --all-targets -- -D dead_code -D unused_imports` → exit 0 | `clippy-deadcode.log` |
| P4 | No unused dependency introduced | `cargo machete` (arch-check Phase 1b) → exit 0 | `machete.log` |
| P5 | No stale spec | `graph-specs check --specs specs/concepts/ --code .` → `0 violations` | `graph-specs.log` |
| P6 | No stale doc/reference to a moved path | `rg -n '<moved-old-stem>' docs/ specs/ *.md justfile .gitea/ scripts/` → empty | `doc-refs.log` |
| P7 | Fence active for this crate's scope + full arch gate green | `scripts/arch-check.sh` → exit 0 (incl. test-root-purity) | `arch-check.log` |

P1 + P2 together are the **dead-artifact proof** (neither foolable alone). P3 +
P4 are the **dead-code proof**. P5 + P6 are the **stale-spec/doc proof**.

### 5.2 Adversarial sub-agent review (per issue, mandatory)

Verification fans out to the cheap-model verifier tier (topology
`agentry-self-host-v0`: ac-verifier claude/gemini/grok/mistral) **plus** a
dedicated adversarial pass:

- A `read-only-verifier` sub-agent receives the diff + the seven artifacts and
  is charged: *"Refute that this migration left no dead code/artifact/stale
  spec/doc. Independently re-run the §4.1 snippet from the raw diff; find a
  dropped test, an orphan binary, a stale reference, or a hand-edited artifact.
  Default to `refuted` if any check is uncertain."*
- The sub-agent **recomputes** P1/P2 itself (not from the coder's `reconcile.txt`)
  and compares — catching a forged artifact (§6.7).
- Verdict `refutation_failed` (claims hold) is required to close. Verdict + what
  it tried = `adversarial-verdict.md`, posted to the PR.

### 5.3 Permanence = the fence (not the ledger)

The fence (the only standing infra this EPIC adds) is re-derived by
`scripts/arch-check.sh` on **every push** — so re-fragmentation is structurally
impossible after migration. The conservation ledger is **not** made a standing
CI phase: it is a transition proof, valid only for pure-move PRs, and would
false-positive on legitimate test additions. Migration-time accountability lives
in each cluster PR's body (§4.2); permanence lives in the fence.

---

## 6. Delivery model — brief-per-cluster through the live fleet

**`/sweep-epic` is rejected for this EPIC.** Its shortcut is "fan out text-only
agents, *compile once* at integration" — and that single deferred batch compile
is exactly where dead code hides (an orphaned helper from cluster A and an
undeclared moved file from cluster B both survive one lenient end-of-run
compile, with no per-unit attribution). For a migration whose purpose is *zero
dead artifacts with per-unit accountability*, deferring verification is
self-defeating.

**Model:** one **mechanical brief per cluster**, dispatched into
`agentry-self-host-v0`. Each brief is independently verified by
`reviewer-mechanical` (its own ephemeral compile + the seven proofs) and
produces its own PR. No batch compile; dead code fails the brief that
introduced it.

**Why brief-per-cluster fans out cleanly:** cluster file-sets are **disjoint**
(partitioned by first-token name = the histogram), `Cargo.toml` is never touched
(pure auto-discovery, zero `[[test]]`), and each consolidation is a valid
mid-state (114→104 still compiles, all tests run). ⟹ cluster briefs dispatch in
parallel, produce independent PRs against develop, merge in any order without
conflict.

**Skill classification:** each cluster issue is a `/fix-mechanical` unit (no
behavior change, skips the 4 gates) — with the **augmented DoD of §5** (standard
fix-mechanical AC-verify + regression + lint, *plus* the seven computed proofs +
adversarial pass). Captain partitions file-sets upfront so no two briefs claim
the same source file.

---

## 7. Fence design & the per-crate landing rule

**Fence (one `scripts/arch-check.sh` block, the existing idiom):** a top-level
`tests/*.rs` root file may contain **only** `#[path] mod` / `mod` / `use` /
attribute declarations — **no `#[test]` or `#[tokio::test]` function** directly
(must catch `#[tokio::test]`, the majority form). `find ... -not -path
'*/tests/*/*'` restricts to depth-1 root files; `groups/**` is the permitted
home for test functions. A second clause bans **duplicate `mod <name>;`** across
a crate's root files (the type-incompatible-copy hazard). cfdb **cannot** host
this rule — cfdb extracts `src/` only, never `tests/` (verified). It is a grep
fence, like the existing `park-sleep`/`bare-sleep` blocks. This ~20-line block
is the **only code** the EPIC adds.

**Per-crate landing (resolves "one ban rule per PR, zero violations" against a
multi-crate migration):** the fence is **parameterized by an enforced-crate
set**. Crate N's fence-enable PR (i) confirms crate N is fully clustered and
(ii) adds crate N to the enforced set — at which point crate N has **zero
violations** in the newly-enforced scope. Un-migrated crates are not yet in the
set → out of scope, not violations. The enforced-set is an allowlist of *what is
enforced* (grows toward full coverage) — the **opposite** of a violation-
baseline. The final close-out PR flips the fence unconditional for all of
`crates/` (the four trivial crates' roots are already compliant or explicitly
carved out) and removes the parameterization.

**Fence-enable briefs are decoupled from cluster briefs** (they touch only
`arch-check.sh`) so the cluster fan-out stays parallel. They are scaffold-only
PRs → verified by a **Behavior anchor** (`behavior-anchor-verifier-agentry`)
per the scaffold-only pattern, since they add no Rust pub item.

---

## 8. Issue list & dependency graph

```
Phase 0 — Convention & fence (precursors; no test moves; the EPIC's only new artifacts)
  E-01  Convention spec: docs/conventions/test_separation.md            [no deps]
        ## ClusteredRootLayout + two-zone placement + reconcile fmt
  E-02  Add parameterized test-root-purity fence (empty enforced set)   [dep: E-01]

Phase 1 — Canary (proves the full recipe end-to-end at low cost)
  E-03  Cluster orchestrator-dashboard (9→1) + fence-enable             [dep: E-01,E-02]

Phase 2 — Mid crates (parallel after canary validated)
  E-04  Cluster coder-precommit (10→~2) + fence-enable                  [dep: E-03]
  E-05  Cluster orchestrator-types (25→~3) + fence-enable               [dep: E-03]
  E-06  Cluster agentry-role-runtime (42→~5) + fence-enable             [dep: E-03]

Phase 3 — orchestrator-runtime (114→~12; cluster issues fan out in parallel)
  E-07 … E-18  one issue per cluster (table in §9)                      [dep: E-03]
  E-19  orchestrator-runtime fence-enable (after E-07…E-18 merged)      [dep: E-07..E-18]

Phase 4 — Close-out (permanence)
  E-20  Flip fence unconditional; CI `--workspace --tests`;             [dep: E-19]
        workspace-wide stale-reference sweep.
```

Crates left flat (no issue): orchestrator-infra, validators, quality-fast,
trace-query.

---

## 9. Issue specifications

> Every issue inherits **§5 (the seven computed proofs + adversarial review)**
> and **§4.2 (evidence in PR body + trace, not committed)**. The per-issue text
> states only scope, expected ledger deltas, and issue-specific hazards. Every
> verb cites the convention spec (§3 / E-01) per spec-cited-verb discipline.
> **No issue writes Rust except the test-file moves themselves.**

### E-01 — Convention spec (so all briefs can cite it)

- **What:** extend `docs/conventions/test_separation.md` with
  `## ClusteredRootLayout` — the §3 layout, the §3.2 two-zone import-count
  placement rule + tie-breakers, the §3.3 naming rule, and the §4 reconciliation
  format (the §4.1 shell snippet verbatim, so every brief cites the exact
  commands).
- **How:** doc-only edit; cite the council synthesis. Define the placement
  decision function precisely enough that a coder applies it without judgment.
- **Why:** spec-cited-verb discipline requires every migration verb to cite a
  mandating section; this is that section. `docs/conventions/` (not
  `specs/concepts/`) is correct — the convention has no Rust pub type for
  graph-specs to pin.
- **Scope:** `docs/conventions/test_separation.md` only. **No code.**
- **Issue-specific proof:** P5 (graph-specs unaffected) + P6 (no dangling links).
  Behavior anchor: markdown link-check smoke.
- **Adversarial charge:** refute that the placement rule is deterministic —
  attempt to construct two valid locations for one test; if found, the rule is
  underspecified and the issue fails.

### E-02 — Parameterized test-root-purity fence (empty enforced set)

- **What:** add the §7 fence to `scripts/arch-check.sh` with an **empty**
  enforced-crate set (trivially zero violations today). **This is the EPIC's
  only new code (~20 lines of shell).**
- **How:** grep block in the existing idiom; `find crates -path '*/tests/*.rs'
  -not -path '*/tests/*/*'` filtered to the enforced set; flag any
  `#[test]`/`#[tokio::test]`; second clause for duplicate `mod`.
- **Why:** the fence must exist (empty) before crates start landing in it, so
  each later enable PR is a one-line set addition with zero violations.
- **Scope:** `scripts/arch-check.sh` only.
- **Issue-specific proof:** P7 passes with empty set; a negative self-test in the
  PR body — a temp file with a `#[test]` in an enforced root makes the fence exit
  non-zero (proving it bites), reverted before commit. Behavior anchor:
  arch-check smoke.
- **Adversarial charge:** refute that the fence catches `#[tokio::test]` (not
  just `#[test]`) and that `groups/**` files are correctly exempt.

### E-03 — Canary: cluster orchestrator-dashboard (9 → 1)

- **What:** `git mv` 9 root files into `tests/groups/<cluster>/` (split per §3.2
  if import-count warrants) + create the thin aggregator(s); add
  `orchestrator-dashboard` to the fence enforced set.
- **Why:** smallest non-trivial crate — proves the full recipe (aggregator
  compiles, binary count drops, all seven proofs, adversarial pass, fence
  enable) end-to-end at 9-file cost before the monster.
- **Expected ledger:** functions Δ0; binaries 9→1 (Δ−8); renames 8; adds =
  aggregator only.
- **Gate:** dispatch **alone**; do **not** start Phase 2/3 until E-03's proofs
  and adversarial verdict are green. This is the recipe-validation gate.

### E-04 — coder-precommit (10 → ~2)

- **What:** `git mv` + aggregators per §3.2; fence-enable.
- **Hazard:** none expected (no fixtures interaction here — verify at dispatch).
- **Expected ledger:** functions Δ0; binaries 10→~2.

### E-05 — orchestrator-types (25 → ~3)

- **What:** `git mv` + aggregators (cluster by type family: brief/role/team,
  permit/policy, lifecycle/event); fence-enable.
- **Hazard:** holds **1 inner-attr file** (`redeploy_required_test.rs`) — the
  `#![allow]` moves to an outer `#[allow]` on its `#[path] mod` line (§3.5).
- **Expected ledger:** functions Δ0; binaries 25→~3.

### E-06 — agentry-role-runtime (42 → ~5)

- **What:** `git mv` + aggregators (coder, reviewer, ci_watcher, runners-misc,
  lib); fence-enable.
- **Hazard:** `tests/fixtures/` dir present — data, untouched; verify no leaf
  uses `../fixtures` relative paths (exclude any that do, keep as root binary).
- **Expected ledger:** functions Δ0; binaries 42→~5.

### E-07 … E-18 — orchestrator-runtime (114 → ~12)

Canonical partition (first-token histogram, verified on HEAD, is the partition
basis; Captain finalizes exact membership + zone at dispatch). **Each row is one
issue**, fanned out in parallel after E-03:

| Issue | Cluster | Members (prefix) | ~files |
| :- | :--- | :--- | ---: |
| E-07 | captain | `captain_*` | 11 |
| E-08 | lifecycle+fsm | `lifecycle_*`, `fsm_*` | 11 |
| E-09 | reaper | `reaper_*`, `fleet_idle_*` | 6 |
| E-10 | cli | `cli_*` | 5 |
| E-11 | dispatch | `dispatch_*`, `dispatcher_*`, `delivery_*`, `submit_*` | ~8 |
| E-12 | daemon+intake | `daemon_*`, `intake_*`, `initial_intake_*`, `brief_sequencer_*` | ~9 |
| E-13 | projector+watchdog | `projector_*`, `watchdog_*`, `trace_writer_*` | 7 |
| E-14 | substrate+role | `substrate_*`, `role_*`, `seed_*`, `tool_pack_*`, `workspace_*`, `redis_*` | ~13 |
| E-15 | permit+precondition | `permit_*`, `precondition_*`, `per_target_*` | ~7 |
| E-16 | transcript+state | `transcript_*`, `state_*`, `messages_*`, `integration_*` | ~9 |
| E-17 | specs+topology | `specs_*`, `topology_*`, `team_*`, `meta_captain_*`, `arch_check_*` | ~7 |
| E-18 | misc-domain | `materialization_*`, `config_*`, `coder_*`, `anchor_*`, `dream_*`, `default_*`, `autonomous_*`, residual singletons | ~12 |

- **Hazards:** **3 inner-attr files** (`captain_redeploy_test.rs` → E-07,
  `per_target_resolver_test.rs` → E-15, `materialization_test.rs` → E-18):
  `#![allow]` → outer `#[allow]` on the mod line. **`team_validator_test.rs` →
  E-17 is EXCLUDED** (`include_str!`/`../fixtures`); stays a root binary, fence
  carves it out explicitly.
- **Expected ledger (per issue):** functions Δ0; binaries = members→1.
- **Disjointness:** the Captain publishes the exact file→cluster map before
  dispatch; two briefs must never claim the same file (P2 catches a stray).

### E-19 — orchestrator-runtime fence-enable

- After E-07…E-18 all merged. Add `orchestrator-runtime` to the enforced set,
  carving out the excluded `team_validator_test.rs`. Scaffold-only,
  behavior-anchor verified. **No code beyond the one-line set addition.**

### E-20 — Close-out & permanence

- **What:** (i) flip the fence unconditional for all of `crates/` (carve-outs
  explicit); remove the parameterization. (ii) Change CI + justfile
  `cargo test --workspace` → `cargo test --workspace --tests` (skips ~32
  `[[bin]]` link steps — the free uncaptured win). (iii) Workspace-wide P6 sweep:
  `rg` for any residual reference to an old test path in `docs/`, `specs/`,
  `justfile`, `.gitea/`, `scripts/`.
- **Why:** banks the final link-step reduction and makes the fence permanent.
  **Note:** explicitly does *not* add a standing reconciliation CI phase — see
  §2 non-goals and §5.3.
- **Scope:** `scripts/arch-check.sh`, `.gitea/workflows/ci.yml`, `justfile`, +
  any stale-reference fixes the sweep surfaces. No Rust.
- **Issue-specific proof:** full-workspace recompute (§4.1 summed) shows total
  binaries ≈30 and functions == the pre-EPIC baseline; `arch-check.sh` green;
  P6 workspace-wide empty.
- **Adversarial charge:** refute the EPIC exit claim — independently recount test
  functions across the migrated tree and assert == baseline; independently count
  test binaries and assert ≈30.

---

## 10. Risk register

| Risk | Mitigation |
| :--- | :--- |
| Silent test-drop (CI green, coverage gone) | P1 function-conservation ledger; adversarial recompute from raw diff |
| Orphan binary (copy-not-move) | P2 rename-shape + binary-Δ; both required |
| Forged proof artifact (§6.7) | Adversarial sub-agent recomputes from diff, not from coder output |
| Scope creep into building tooling | Code-budget note (top) + §2 non-goals; any "let's build a checker" reframed to composed existing tools |
| Re-fragmentation drift post-migration | Test-root-purity fence (structural, no numeric cap — link cost self-corrects) |
| `mod common` type-incompatible copies | Fence clause #2 (duplicate `mod`); single canonical `support` name |
| Inner-attr compile break | §3.5 enumerated per-file; `--no-default-features --no-run` in DoD |
| Fixture relative-path break | `team_validator_test.rs` excluded; re-grep at dispatch |
| Stale spec/doc | P5 graph-specs + P6 reference sweep, per issue and workspace-wide at close |
| Brief too big (orchestrator-runtime) | One cluster per brief (~8–13 files, no type cascade); never whole-crate |

---

## 11. What "done" looks like (single assertion, existing tools only)

```bash
# summed over migrated crates, recomputed (never trusted):
#   Σ test binaries ≈ 30   (from 211)
#   Σ test functions == pre-EPIC baseline   (conserved)
scripts/arch-check.sh   # green; fence unconditional + re-derived every push
# CI: cargo test --workspace --tests   ~4–5 min   (from 10+)
```

Every reduction from 211 to ~30 is a balanced, independently re-computable
ledger entry — the accountability mandate satisfied **by composing tools the
workspace already ships**, not by building new ones.
