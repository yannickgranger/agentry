# Council target — real-infra verification gate for the dogfood loop

**Scar:** agentry's brief-acceptance gate ships briefs that are *green-but-wrong*
because acceptance exercises **fakes/unit tests, not real infrastructure**. The
recurring failure class — observed three times in recent sessions:

- **#748 reaper** — passed `clippy + cargo test --workspace + arch-check` and
  fakes-based unit tests, then was a **runtime no-op** against real redis
  (reaps 0 of 14 real orphans). Found only after redeploy, by hours of
  black-box diagnosis.
- **F2 (repo_materialization audit)** — the intake refresh wrote a directory
  the resolver never read. A writer/reader **path disagreement** is invisible
  to unit tests; only real redis exposes it. Festered for weeks behind a
  manual runbook (#620/#709).
- **#680 watchdog projection** — synthetic fixtures passed; the production
  payload shape differed.

Every one shipped a green brief that was wrong in production. The dogfood
loop's "green" is not a trustworthy signal for anything that touches the
real infrastructure seams (redis key layouts, writer==reader agreement, the
FSM on real redis, podman spawn).

## §1 — Archaeology already on the table (verify, do NOT re-derive)

**The real-infra verification concept ALREADY EXISTS.** This is the pivotal
fact for the bounded-context call:

- `specs/concepts/brief_contract.md ## AssertionAnchor` (lines 40-47):
  `Behavior` = "a live-system target **verifiable against real infra**".
- `specs/concepts/brief_contract.md #### Behavior anchor verification`
  (lines 64-120): a full **two-SHA red-green protocol** — the named test
  MUST fail at `base_branch` parent (red) and MUST pass at the coder's HEAD
  (green); either alone is insufficient. Producer: a role in the BugFix
  topology (the `behavior-anchor-verifier` runner, shipped recently).
- `specs/concepts/validation.md` owns the `Validator` pipeline; its trait is
  explicitly "**agnostic of run mechanism — implementations may shell out to
  cargo, hit a container, walk the diff in-process, or call a remote
  service**" (lines 18-23). Concrete gates: `FmtCheck`, `ClippyWorkspace`,
  `ClippyScoped`, `TestWorkspace` (`cargo test --workspace`), `ArchCheck`,
  `DeadPubCheck`.
- `specs/concepts/brief_classification.md` owns `BriefKind` +
  `requires_contract()` (which kinds must carry a Contract).

So the gate is **declared**. The gaps the scar exposes:

**G1 — the substrate does not honor "real infra".** Verification runs the
named test via the project's test runner inside a role container, but the
container has **no real infrastructure**: `seed/roles/coder-claude-agentry-v1.json`
carries `permit_scope = [net:allow:api.anthropic.com]` and binaries
`[git, curl, ca-certificates]` — no redis, no podman, no agentry-net. A
Behavior-anchor test that needs real redis (e.g. the #748 reaper, the F2
writer/reader path) **cannot actually run against real infra**. The protocol
says "real infra"; the substrate provides none.

**G2 — no BriefKind requires a Behavior anchor.** `requires_contract()`
gates *contract presence*, but a contract is satisfied by a `Cfdb` or
`SpecConcept` anchor (static resolution) — neither runs a test against real
infra. Nothing requires that a brief touching the daemon/adapter (redis,
podman, forge, FSM) carry a `Behavior` anchor with the red-green real-infra
proof. Every cache-arc brief this session used `Cfdb` anchors or was
contractless; none carried a real-redis red-green test. The gate exists and
is not exercised on the exact paths that produce the false-greens.

**G3 — default acceptance is `cargo test --workspace` (fakes).** The
`reviewer-mechanical` runner runs `payload.acceptance` (default
`cargo test --workspace`, `reviewer_mechanical_runner.rs:52`) — unit/fakes
only. agentry has **no `integration-live` feature gate** (grep: zero
`required-features`/`integration-live` in any Cargo.toml) — so there isn't
even a real-infra test tier to opt into yet.

## §2 — The two questions the council must settle

1. **Bounded context: EXTEND `brief_contract.md` (Behavior anchor
   verification) + `validation.md`, or CREATE a new concept?** The strong
   prior is EXTEND — the real-infra verification concept already exists
   (Behavior anchor) and the gate pipeline already exists (Validator). The
   *new* surface is (a) the **substrate contract** — what real infra is
   provisioned into the verification environment and how — and (b) the
   **discipline** — which scopes/BriefKinds MUST carry a Behavior anchor.
   Decide whether (a)/(b) EXTEND the existing concepts or constitute a
   distinct bounded context, and justify against the spec-first split-brain
   test. CREATE is the rarest decision; cite the spec-grep.

2. **The two gaps' shape.** (G1) How does real infra (redis at minimum,
   podman where a spawn path is under test) get provisioned into the
   Behavior-anchor verification environment, expressed as a port/contract
   (not a hardcoded container hack)? (G2) Which BriefKinds / which scope
   classification (daemon/adapter/FSM-touching) MUST carry a Behavior anchor
   red-green proof — i.e. how does `requires_contract` extend to
   `requires_behavior_anchor` for real-infra scope? (G3) Is the real-infra
   test tier a new Validator variant, a feature-gated suite, or driven
   entirely through the Behavior-anchor producer role?

## §3 — What each lens must produce (3 sections, returned as your final message)

You are a council lens. Do your own archaeology (read the cited specs +
`reviewer_mechanical_runner.rs`, `behavior_anchor_verifier_runner.rs`, the
coder/reviewer role seeds, `validation.md`, `brief_contract.md`,
`brief_classification.md`). Then return — **as your final message to the lead,
NOT by writing files** — exactly three sections:

- **§1 Archaeology (your lens)** — what your lens sees, file:line.
- **§2 Proposed spec contribution** — concrete markdown: which file
  (EXTEND `brief_contract.md` / `validation.md`, or a new concept), proposed
  `##`/`###` headings (each MUST map to a real top-level `pub` type — see the
  dialect constraint below; forward types go in prose), `- depends on:` /
  `- implements:` edges, prose Operational-invariants each with a **WHY:**,
  Context Mapping pattern if cross-context, and any cfdb ban-rule you propose.
- **§3 Non-negotiables** — rules you insist on; mark CONTESTED if you suspect
  another lens disagrees.

**Do NOT read other lenses' output during your run** (parallel isolation).

## §4 — Hard dialect constraint (agentry graph-specs, `specs/dialect.md`)

Strict concept-equivalence, **zero tolerance, NO baseline, NO `status: draft`
suppression**. Every `##`/`###` heading MUST correspond to a real top-level
`pub struct/enum/trait/type` in `crates/`. A heading for a not-yet-built type
**breaks `graph-specs check`**. Restructure types that don't exist yet go in
**prose + Operational-invariants** (graph-specs ignores prose and
non-prefixed bullets), NOT as headings, until their implementation PR creates
them. The spec must pass `graph-specs check --specs specs/concepts/ --code
crates/` at commit (currently 0 violations). Dialect ref: `specs/dialect.md`.
Templates: `brief_contract.md`, `validation.md`, `repo_materialization.md`.

## §5 — Escalation signal

If the council surfaces ≥3 CONTESTED non-negotiables, the lead escalates to a
second round. Otherwise the lead synthesizes the canonical spec (EXTEND or
new) + any cfdb rule + `council/realinfra-gate/synthesis.md`, runs
`graph-specs check` to validate, and reports.

## §6 — Resonance check (not a constraint, a sanity anchor)

The operator's own methodology is built on "BDD against **REAL infrastructure**
(Podman), no InMemory in step defs, **Reality Gate**." agentry's self-host
acceptance has drifted off that doctrine. The council's output should bring the
dogfood loop up to the Reality-Gate standard the methodology already mandates —
not invent a novel mechanism.
