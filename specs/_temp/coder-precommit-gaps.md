# coder-precommit — spec-gap audit (v1, council input)

> **Status: COUNCIL INPUT.** This file lives under `specs/_temp/` and is
> NOT a spec. It is the audit artifact the methodology
> (`docs/spec-concept-extraction.md`, variant: SPEC-GAP EXTRACTION)
> produces as input to council deliberation. Council ratifies each row
> with a disposition; the drain executes the ratified version.
>
> Extracted 2026-05-23 from coder-precommit at develop tip 7a18e0c.
> Methodology variant: spec-gap (not H4 extraction) — input is "what
> code surfaces have no spec home" rather than "what H4 sections should
> migrate to docs".

## Method

1. Enumerate every `pub` item in `coder-precommit` (lib + modules +
   `[[bin]]` entrypoints).
2. Grep `specs/concepts/` for each name + the concept it embodies.
3. Cross-check against `agentry-role-runtime` for duplicated/parallel
   implementations of the same concept (the known split-brain class).
4. Cluster the gaps into bounded-context candidates.

Source of truth for the surface: `crates/coder-precommit/src/`. The
audit ignores `tests/` (those exercise the pub surface, they do not
extend it). Binaries are enumerated because the binary IPC contract
(stdin shape, stdout shape, exit-code convention) is part of the
substrate-facing surface — the role runner consumes it.

## Existing spec coverage (baseline)

Three specs touch coder-precommit today:

- `registry.md` — fences `AcVerifierProvider` (signature gate landed PR
  #878). One pub trait of the four-provider family.
- `precommit_callers_gate.md` — owns the *gate decision* concept
  (`NewPubItem`, `PublicApiAllowlist`, `GateDecision`). Per the spec,
  the runtime lives in `agentry_role_runtime::precommit_gate`. The
  spec does NOT mention `coder-precommit` directly.
- `configuration.md` line 42 — one-liner exempting `coder-precommit`
  from the canonical AGENTRY_-env bucket as "separate workspace
  member with its own env". No further detail.

**Nothing else.** Eight binaries, two domain modules (ac_verifier,
git_operator), and one diff-parser primitive are unspec'd.

## Surface inventory

### Layer A — diff-parser primitives (`lib.rs` root)

| pub item | shape | spec coverage |
|---|---|---|
| `struct AddedPubItem` | `{ file, line, kind, name }` (4 fields) | ⚠️ `precommit_callers_gate.md` specs the same concept as `NewPubItem` (5 fields incl. `fqn`, `bare_name`) — SPLIT-BRAIN |
| `fn parse_added_pub_items(diff: &str) -> Vec<AddedPubItem>` | unified-diff parser | UNSPECIFIED; ⚠️ parallel parser exists in `agentry-role-runtime::precommit_gate` producing `NewPubItem` |
| `fn version() -> &'static str` | env! crate version | trivial, not concept-grade |

### Layer B — AC-verifier domain (`ac_verifier.rs`)

| pub item | shape | spec coverage |
|---|---|---|
| `struct Input` | `{ acceptance_criteria, diff, verb_body }` | UNSPECIFIED (binary IPC stdin contract) |
| `enum Outcome` | `Shipped \| Rework { findings }` | UNSPECIFIED (verdict model) |
| `struct Finding` | `{ severity, category, message }` | UNSPECIFIED; ⚠️ name collision with `orchestrator_types::ReviewFinding` used by `reviewer_fence.md` + `precommit_gate` |
| `fn run<P: AcVerifierProvider>(input, &P) -> Outcome` | pure verifier with degrade-open policy | UNSPECIFIED (the degrade-to-`Shipped`-on-any-provider-error semantics are the load-bearing policy; reviewer-claude is the backstop) |
| `const SYSTEM_PROMPT` | LLM contract text + output schema | UNSPECIFIED |

### Layer C — Provider strategy (`providers/*.rs`)

| pub item | shape | spec coverage |
|---|---|---|
| `trait AcVerifierProvider` | `fn verify(&self, system: &str, user: &str) -> io::Result<String>` | ✅ `registry.md` (signature-fenced PR #878) |
| `struct ClaudeProvider` | claude-cli shell-out | UNSPECIFIED |
| `struct GeminiProvider` | gemini API | UNSPECIFIED |
| `struct GrokProvider` | grok openai-compat | UNSPECIFIED |
| `struct MistralProvider` | mistral openai-compat | UNSPECIFIED |
| `mod openai_compat` | shared backbone for openai-shaped APIs | UNSPECIFIED |

Open question for council: is the four-provider family concept-grade
("agentry's AC-verifier strategy is plural by design, one provider per
backstop role") or intentional internals (each provider is just
plumbing behind the trait fence)?

### Layer D — Git operator (`git_operator.rs` + 3 bin counterparts)

| pub item | shape | spec coverage |
|---|---|---|
| `struct Bundle` | `{ brief }` deserialization stub | UNSPECIFIED |
| `struct Brief` | `{ id, payload }` — partial mirror of `orchestrator_types::Brief` | UNSPECIFIED; ⚠️ NAME COLLISION with `brief_contract.md` canonical Brief |
| `struct Payload` | partial mirror of full payload (target_repo, base_branch, pr_title, pr_body, commit_message, forge_host) | UNSPECIFIED; ⚠️ silently desyncs if orchestrator-types renames a field |
| `fn default_commit_message() -> String` | `"agentry: automated commit"` | UNSPECIFIED (default-fleet-commit-message convention) |
| `struct GitOpDoneGuard` | Drop-guard enforcing every-exit-emits-done invariant (EPIC #160) | UNSPECIFIED; ⚠️ this is a coder-runtime EVENT CONTRACT — could belong in `agent_contract.md` or its own concept doc |
| `fn emit_event(payload: serde_json::Value)` | stdout NDJSON emit | UNSPECIFIED |
| `fn emit_event_to<W>(writer, payload)` | writer-seam variant for tests | UNSPECIFIED |
| `fn run_git`, `fn capture_git` | git subprocess plumbing | likely intentional-internal |
| `fn read_bundle_from_stdin` | bundle ingestion | UNSPECIFIED (substrate-facing IPC) |
| `fn workspace_path` | reads `GIT_OPERATOR_WORKSPACE` env, default `/workspace`, requires `.git` | UNSPECIFIED env contract — NOT listed in `configuration.md` (covered only by the coder-precommit-bucket exemption) |
| `fn auto_branch(brief_id) -> String` | `format!("auto/{brief_id}")` | UNSPECIFIED branch-naming convention — every coder-runtime PR lives under this namespace; high-value substrate contract |
| `fn git_config_idempotent` | `user.email=git-operator@agentry.lab`, `user.name=git-operator`, `http.sslVerify=false` | UNSPECIFIED identity convention |
| `fn stage_and_commit` | add-all → fail-if-clean → commit → return SHA | UNSPECIFIED |
| `fn push_branch` | `push -u origin <branch>` | UNSPECIFIED |
| `fn rebase_onto` | fetch + rebase + abort-on-conflict-with-structured-error | UNSPECIFIED |
| `struct PrOpened` | `{ pr_number, pr_url }` PR-open outcome | UNSPECIFIED |
| `fn open_pull_request` | gitea REST `POST /api/v1/repos/{repo}/pulls`, `danger_accept_invalid_certs(true)`, 30s timeout | UNSPECIFIED — both the gitea-only API and the cert-skip are doctrine choices |

### Layer E — Binaries (9)

| binary | role | spec coverage |
|---|---|---|
| `dead-pub-check` | stdin: `{diff, workspace_root}`; stdout: JSONL findings + summary; degrades open on missing ra-query | partial — `precommit_callers_gate.md` covers the gate concept but reads as if the runtime lives in `agentry-role-runtime`. The standalone bin path is invisible to the spec. |
| `ac-verifier` (+ `_gemini`, `_grok`, `_mistral`) | stdin: `Input`; stdout: single outcome JSON; degrade-to-Shipped on any error | UNSPECIFIED IPC contract for all 4 |
| `ship` | reads `AGENTRY_BRIEF_ID`, `AGENTRY_BRIEF_KIND`, `AGENTRY_BASE_BRANCH`; spawns validators in parallel JoinSet; emits sorted JSON report | partial — `validation.md` + `registry.md` cover the validator pipeline; the `ship` binary's orchestration shape + env-var contract are UNSPECIFIED |
| `git-op-commit` | stdin: brief bundle; runs config + add + commit; emits `done shipped {committed, sha, branch}` | UNSPECIFIED (phase pipeline) |
| `git-op-push` | stdin: brief bundle; pushes auto-branch; opens PR; emits `done shipped {pushed, pr_number, pr_url}` | UNSPECIFIED |
| `git-op-rebase` | stdin: brief bundle; fetch+rebase, abort on conflict; emits `done shipped {rebased, base_branch}` | UNSPECIFIED |

## Gap clusters (council-food)

### G1 — `NewPubItem` ↔ `AddedPubItem` split-brain
**Severity: HIGH.** Same concept, two type names, two parsers, one spec.

- Spec `precommit_callers_gate.md` names it `NewPubItem` (5 fields:
  kind, bare_name, fqn, file, line).
- `agentry-role-runtime::precommit_gate::NewPubItem` matches the spec.
- `coder-precommit::lib::AddedPubItem` is a thin 4-field variant (no
  fqn, no bare_name distinction) used only by the standalone
  `dead-pub-check` binary.
- The thin parser and the rich parser will silently diverge on the
  next change to either side.

**Disposition candidates (council):**
- RENAME_AND_DEDUP — drop coder-precommit's parser, route
  `dead-pub-check` through `agentry-role-runtime::precommit_gate`'s
  parser. Single canonical type.
- KEEP_SEPARATE_AND_DOCUMENT — both stay, spec gets a "the standalone
  binary uses a degraded shape" callout. Rejected on sight (this is
  the split-brain pattern).
- KEEP_AS_THIN_VIEW — coder-precommit::lib defines a typed view that
  forwards into the rich struct via newtype or trait. Adds a layer
  but preserves both call sites.

### G2 — Git-operator bounded context (~17 pub items, 3 binaries, ZERO spec)
**Severity: HIGH** (largest gap by surface area).

The entire ship-pipeline mechanism (Bundle → rebase → commit → push →
open PR, with the done-event Drop-guard invariant binding every exit
path) has no concept doc. Three binaries (`git-op-commit`,
`git-op-push`, `git-op-rebase`) are unspec'd; the env-var contract
(`GIT_OPERATOR_WORKSPACE`) is invisible to doctrine.

**Disposition candidates (council):**
- CREATE_NEW_SPEC `specs/concepts/git_operator.md` — owns Bundle,
  Brief-stub (with explicit "conformist to brief_contract.md"
  callout), Payload, GitOpDoneGuard contract, auto-branch convention,
  PR-open contract, env-var contract.
- EXTEND_AGENT_CONTRACT — fold the done-event guard into
  `agent_contract.md` and the rest into a new spec.
- SPLIT — own concept doc for `done_event_invariant`, another for
  ship-pipeline mechanics.

### G3 — AC-verifier outcome model (Input / Outcome / Finding / degrade-open)
**Severity: MEDIUM.**

`AcVerifierProvider` trait is fenced in `registry.md`, but the model
the trait FEEDS (`Input` IPC shape, `Outcome::Shipped|Rework`,
`Finding` typology, the "degrade to Shipped on any provider/JSON
error" backstop policy) has no spec home.

`Finding` name-collides with `orchestrator_types::ReviewFinding` used
by `reviewer_fence.md` and `precommit_gate.rs` — different concept
(AC-violation vs review-finding) but identical name. Worth a
distinct-from callout regardless of disposition.

**Disposition candidates (council):**
- EXTEND `registry.md` — same context as the trait fence; add Input,
  Outcome, Finding under the AcVerifierProvider H2.
- CREATE_NEW_SPEC `specs/concepts/ac_verifier.md` — promote to its
  own bounded context; registry.md already names the trait surface,
  the verdict semantics + degrade policy is heavy enough for its own
  doc.

### G4 — `git_operator::Brief` ↔ `orchestrator_types::Brief` deserialization split-brain
**Severity: MEDIUM.**

`git_operator::Brief`/`Payload`/`Bundle` are partial-mirror serde
stubs. If `orchestrator_types::Brief` adds a field, this silently
ignores it; if it renames a field, this silently fails to populate.
This is the second-class split-brain pattern (the canonical type
exists, a partial mirror is maintained by hand).

**Disposition candidates (council):**
- DEPEND_ON_ORCHESTRATOR_TYPES — bring `orchestrator-types` (or its
  Brief subset) into coder-precommit's dep graph, drop the mirror.
- EXPLICIT_CONFORMIST_MARKER — doc-comment + cypher rule asserting
  this is a deliberate conformist relationship, with a contract test
  that fails when the canonical type adds a field the mirror lacks.
- ACCEPT_AS_PARTIAL_VIEW — declare in spec that coder-precommit only
  consumes a fixed subset; codify the subset as a concept.

### G5 — Provider family (Claude/Gemini/Grok/Mistral) as strategy
**Severity: LOW (open question).**

Council to decide whether the 4-provider fan-out is doctrine
("agentry's AC-verifier is plural by design") or intentional internal
("the trait fence is enough, individual providers don't need spec
homes"). Default lean: INTENTIONAL_INTERNAL — fence the trait,
implementations stay private.

### G6 — `auto/<brief_id>` branch namespace + git identity convention
**Severity: LOW.**

`fn auto_branch(brief_id) -> String` and `git_config_idempotent`
encode substrate-facing conventions (every fleet PR lives under
`auto/`, fleet commits identify as `git-operator@agentry.lab`). Worth
a one-paragraph mention in the (new or extended) git_operator spec.
Cypher-fence candidate: ban literal `"auto/"` outside `auto_branch`.

### G7 — `GIT_OPERATOR_WORKSPACE` env contract
**Severity: LOW.**

This env var is read by `git_operator::workspace_path` (default
`/workspace`), and coder-precommit is exempted from the
`AGENTRY_*`-bucket cypher fence as "out-of-bucket". The exemption
sweeps the var under the rug. Council to decide whether to:
- Document the env var in the (new) git_operator spec and add a
  cypher fence over `GIT_OPERATOR_WORKSPACE` literal outside its
  one legitimate reader.
- Rename to `AGENTRY_GIT_OPERATOR_WORKSPACE` and fold into the
  canonical bucket.

### G8 — `dead-pub-check` binary contract alignment
**Severity: LOW (downstream of G1).**

If G1 is dispositioned RENAME_AND_DEDUP, this collapses to "the
binary becomes a thin wrapper around `agentry-role-runtime`'s gate
runtime"; spec coverage in `precommit_callers_gate.md` then naturally
covers the binary too. If G1 is dispositioned KEEP_AS_THIN_VIEW, the
binary IPC contract (stdin JSON, JSONL stdout with the "ra-query
unavailable" / "dead-pub" / "dead-pub-summary" categories) deserves
its own H2 in `precommit_callers_gate.md`.

### G9 — `ship` binary orchestration shape
**Severity: LOW.**

`validators::registry_for` + `ValidatorPipeline` + `ValidatorReport`
are spec'd in `validation.md`/`registry.md`. The `ship` binary's
orchestration shape (parallel JoinSet, sort-reports-by-name, JSON
output envelope `{ok, brief_id, kind, pipeline, validators}`, and
the env-var triple `AGENTRY_BRIEF_ID` / `AGENTRY_BRIEF_KIND` /
`AGENTRY_BASE_BRANCH`) is UNSPECIFIED. Council to decide whether
the binary contract belongs in `validation.md` or in a new spec.

## Cross-cutting observations

- **No trinity is complete.** `AcVerifierProvider` has signature
  fence (PR #878). No type-name fence, no cypher-fence for either
  AC-verifier or git-operator literals (forge URLs, auto/-branch,
  done-event JSON shape).
- **Two split-brains in one crate.** G1 (NewPubItem) and G4 (Brief
  stub). The methodology was designed for exactly this class.
- **Binary IPC contracts are doctrine but invisible.** Five
  binaries (4 ac-verifier variants + ship) read structured JSON on
  stdin and emit structured JSON on stdout. Role runner relies on
  the shape. Nothing in `specs/concepts/` describes any of the
  five IPC contracts.
- **Done-event Drop-guard is a load-bearing runtime invariant.**
  EPIC #160 codified "every exit emits a `done` event". The
  enforcer (`GitOpDoneGuard`) is in coder-precommit; the consumer
  (orchestrator daemon) reads the events. No concept doc binds
  the two ends. Cross-context contract with no published_language.

## Dispositions vocabulary (for council)

| disposition | meaning |
|---|---|
| `EXTEND_EXISTING_SPEC <file>` | add H2(s) to the named existing spec |
| `CREATE_NEW_SPEC <file>` | new concept doc; specify name |
| `RENAME_AND_DEDUP` | code change — collapse two parallel implementations |
| `INTENTIONAL_INTERNAL` | not concept-grade; do nothing |
| `CONFORMIST_MARKER` | document a deliberate partial-mirror relationship + add contract test or cypher fence |
| `CYPHER_FENCE_ONLY` | no spec change needed; trinity-3rd-leg only (literal ban) |
| `SPLIT_INTO_MULTIPLE_SPECS` | one cluster → multiple new specs |

## Worklist (council fills in disposition column)

| # | Cluster | Default lean | Disposition | Rationale |
|---|---|---|---|---|
| 1 | G1 — NewPubItem/AddedPubItem split-brain | RENAME_AND_DEDUP | _(council)_ | _(council)_ |
| 2 | G2 — git-operator bounded context | CREATE_NEW_SPEC `git_operator.md` | _(council)_ | _(council)_ |
| 3 | G3 — AC-verifier outcome model | EXTEND_EXISTING_SPEC `registry.md` | _(council)_ | _(council)_ |
| 4 | G4 — Brief stub split-brain | CONFORMIST_MARKER | _(council)_ | _(council)_ |
| 5 | G5 — provider family | INTENTIONAL_INTERNAL | _(council)_ | _(council)_ |
| 6 | G6 — auto/-branch + git identity | EXTEND (within G2 spec) | _(council)_ | _(council)_ |
| 7 | G7 — GIT_OPERATOR_WORKSPACE env | EXTEND (within G2 spec) + CYPHER_FENCE_ONLY | _(council)_ | _(council)_ |
| 8 | G8 — dead-pub-check binary contract | EXTEND `precommit_callers_gate.md` (downstream of G1) | _(council)_ | _(council)_ |
| 9 | G9 — ship binary orchestration | EXTEND `validation.md` OR new spec | _(council)_ | _(council)_ |

## Author-of-record discipline (per methodology v3 deltas)

The captain MUST designate one author-of-record at council kickoff
for the ratified version. The other lenses propose deltas via
SendMessage; only the author commits. This blocks the file-stomp
class that bit PR #861.
