# Captain CLI

The `captain` binary's command-dispatch surface. Owns the sub-command
parsing (`Cmd` enum), the per-sub-command handler routing, and the
exit-code translation between handler `Result<()>` and the process
`std::process::ExitCode` contract.

The captain CLI is an operator-facing entry point: an interactive
human (or a wrapper script) invokes one of its sub-commands, the
handler runs, the binary exits. There is no long-running loop, no
brief-stream consumer, no in-process scheduler. The captain CLI's
side-effects — publishing a brief to `agentry:briefs`, writing a
ground-truth sheet to stdout, initialising Meilisearch indexes, etc.
— are consumed by long-running components (`orchestratord`, the
Meilisearch substrate) that are spec'd separately.

Implemented in `crates/orchestrator-runtime/src/bin/captain.rs` plus
the captain-side handler module `cli_decide.rs`. The captain CLI's
`main` is a `fn` and is therefore not anchored by the graph-specs
pub-item equivalence rule (see `specs/dialect.md ## What the Rust
reader parses` — only `pub struct/enum/trait/type` are scanned); the
H1 prose plus the explicit sub-command roster below carries the
doctrine intent.

**Sub-command roster.** The captain CLI's `Cmd` enum is a private `enum` (per the
`pub justification` rule in `CLAUDE.md ## Quality-sensitive brief
verb-narrowing` — `Cmd` has no out-of-binary consumer that would
justify pub-widening). Each variant routes to a handler; the handlers
either live inline in `captain.rs` or in a `cli_*.rs` module.

| Sub-command | Handler module | Bounded context owning the underlying action |
|---|---|---|
| `new-brief` | inline in `captain.rs` | `briefing.md ## Brief` (emits a Brief skeleton) |
| `ground` | inline in `captain.rs` | `captain_ground.md` (cfdb + spec grounding) |
| `dispatch` | inline in `captain.rs` | `briefing.md ## Brief` + intake validation (submits via `orchestrator submit`); runs `## DispatchPreflight` first |
| `new-spec` | inline in `captain.rs` | `spec_concept_extraction.md` (skeleton emission) |
| `freshness` | inline in `captain.rs` | `captain_freshness.md` (cfdb + forge issue probing) |
| `redeploy` | inline in `captain.rs` | `briefing.md ## RedeployTarget` (cargo-rebuild fan-out) |
| `decide` | `cli_decide.rs` | `brief_lifecycle.md ## RunData` — the `OperatorDecision { disagreements }` variant of `Walking` is the FSM state the sub-command clears |
| `memory` | inline in `captain.rs` | `## MemoryAction` (this spec — see below) |

This table is **descriptive doctrine, not graph-specs anchors**: per
the dialect, only `pub struct/enum/trait/type` are scanned, and the
`Cmd` enum variants are private. The table catalogues the dispatch
surface so future extractions (per `#1034` borderline-decompose work)
can be reviewed against the same boundary.

## DispatchPreflight

Result type of the captain-side team-registry probe run by the `dispatch`
sub-command before submitting a brief to `agentry:briefs`. Defined in
`crates/orchestrator-runtime/src/dispatch_preflight.rs`. Closes the
silent-skip class documented in issue #1188: the daemon's `handle_brief
→ fetch_team` `tracing::error!` + `return` path drops a brief without
state_log emission when the brief's `topology.name:version` is not
present in the `agentry:team:<name>:v<version>` registry. The dispatch
sub-command runs the preflight before submit (and also under `--dry-run`)
so the dispatching operator gets a structured error naming the
registered versions instead of an empty `agentry:brief:<id>:state_log`.

Variants:

- `Ok` — the exact `(name, version)` is present.
- `MissingTopology { name, version, available }` — the team key was
  absent. `available` is the SCAN-enumerated set of registered version
  suffixes (e.g. `["v1"]`) for the same name, sorted and deduplicated;
  empty when no team is registered under that name. The dispatch
  sub-command surfaces this as `dispatch: REFUSING — topology
  <name>:v<version> is not registered…` on stderr and exits with code 1.
- `Inconclusive(detail)` — the probe failed with a non-NotFound error
  (Redis returned an error or the team JSON failed to deserialize). The
  dispatch sub-command logs a warning and proceeds with submit — failure
  mode parity with `orchestrator submit`, which hits the same Redis and
  will surface the underlying failure there.

**Distinct from:**

- `## MemoryAction` — that owns the `memory` sub-command dispatch
  surface. `DispatchPreflight` owns only the `dispatch` sub-command's
  team-registry probe outcome.
- `orchestration.md ## BriefSequencer` — the daemon's brief-intake
  loop, which runs `fetch_team` after the brief is already on the
  stream. The captain-side preflight is upstream of the daemon and
  prevents the silent-skip; the daemon-side path is the gate of last
  resort.

## MemoryAction

The discriminated union of subcommands under `captain memory`. Each variant
maps to one operator-facing operation on the memory substrate. Extending the
memory CLI adds a variant here; it never adds to `Cmd` directly.

Current variants:

- `Init { target_repo, meili_url }` — create and configure the
  `intents-<slug>` and `lessons-<slug>` Meilisearch indexes for the given
  target repo. `meili_url` defaults to `AGENTRY_MEILI__URL` or
  `http://127.0.0.1:7700`. Idempotent: a second invocation for the same slug
  is a no-op.

- `Query { target_repo, intent, meili_url, limit_intents, limit_lessons }` —
  full-text search against the intents and lessons indexes for the given
  target repo (M5 #923). Fields:
  - `target_repo` (`--target-repo`): forge shorthand, e.g. `yg/agentry`.
  - `intent` (`--intent`): the search payload string.
  - `meili_url` (`--meili-url`): Meilisearch base URL; defaults to
    `AGENTRY_MEILI__URL` or `http://127.0.0.1:7700`.
  - `limit_intents` (`--limit-intents`): maximum intent hits to return;
    defaults to 10.
  - `limit_lessons` (`--limit-lessons`): maximum lesson hits to return;
    defaults to 10.

  Behavior: performs two sequential Meilisearch searches — `intents-<slug>`
  first, then `lessons-<slug>` — where slug is
  `target_repo.replace('/', "-")`. Short-circuits on the first failure
  (both index failures share the same root cause). Output is JSON to stdout
  matching the `QueryResults` shape: `{ "intents": [...], "lessons": [...] }`;
  each element is an `IntentHit` or `LessonHit` (resp.) containing
  `"document"` (the raw meili document) and `"score"` (f64 ranking score
  from Meilisearch). Both arrays may be empty if no data is indexed — that
  is the correct contract when the write-path (M2/M3/M4) has not yet
  populated the indexes.

  Output types: see `### QueryResults`, `### IntentHit`, and `### LessonHit`
  below.

### QueryResults

Top-level output struct returned by `captain memory query` and serialised to
stdout as JSON. Contains two arrays: `intents: Vec<IntentHit>` and
`lessons: Vec<LessonHit>`. Both may be empty when no data is indexed.
Defined in `crates/orchestrator-runtime/src/memory_query.rs`.

### IntentHit

One search result from the `intents-<slug>` Meilisearch index. Fields:
`document` (the raw meili document as JSON) and `score` (f64 ranking score
returned by Meilisearch when `showRankingScore` is enabled; defaults to 0.0
if not present). Serialised inside `QueryResults.intents`.

### LessonHit

One search result from the `lessons-<slug>` Meilisearch index. Fields:
`document` (the raw meili document as JSON) and `score` (f64 ranking score
returned by Meilisearch when `showRankingScore` is enabled; defaults to 0.0
if not present). Serialised inside `QueryResults.lessons`.

Distinct from `lessons.md ## LessonStore` (the async read/write port),
`lessons.md ### MeilisearchLessonStore` (the concrete backend), and
`init_meilisearch_indexes` (the function invoked by `Init`).
`MemoryAction` is the captain CLI dispatch surface; it owns the URL
resolution and client construction before delegating to the underlying
init function.

**Distinct from:**

- `orchestration.md ## BriefSequencer` — the daemon's brief-intake
  loop. The captain CLI publishes a brief to `agentry:briefs` and
  exits; the `BriefSequencer` in the daemon picks it up. The captain
  CLI does NOT mint brief ids, does NOT run the intake validation
  gate chain, and does NOT spawn dispatch tasks.
- `orchestration.md ## DispatchOnLanding` — the post-terminal
  composition hook. The captain CLI does NOT compose meta-verdicts.
- `briefing.md ## Brief` — the brief data structure. The captain CLI
  consumes `briefing.md`'s types to serialise sub-command output but
  does NOT own the type definitions.
- `captain_ground.md` / `captain_freshness.md` — the underlying
  ground-truth and freshness-probing logic that the `ground` and
  `freshness` sub-commands invoke. Those specs own the algorithms;
  this spec owns only the CLI dispatch surface.
- `lessons.md` — the lessons substrate (LessonStore, IntentIndexer,
  etc.). The captain CLI's `memory` sub-command initialises the
  substrate; the substrate itself is spec'd in `lessons.md`.
- `must_decide_human.md ## MustDecideHumanKind` — the closed set of
  critical-problem CLASSES that warrant operator escalation
  (irreversible action, captain stuck, instruction conflicts
  doctrine). The captain CLI's `decide` sub-command does NOT
  classify; it dispatches operator decisions on briefs already
  parked in `BriefState::Walking { run_data: RunData::OperatorDecision }`.
  The classification (which `MustDecideHumanKind` applies) happens
  upstream in the captain's reasoning before a brief gets parked;
  the sub-command only clears the park state. captain_cli.md owns
  the CLI dispatch surface; must_decide_human.md owns the
  classification taxonomy.
- The operator daemon CLI (`bin/orchestrator.rs` + `cli_abort.rs`,
  `cli_agents.rs`, `cli_roles.rs`, `cli_teams.rs`). Those are a
  separate CLI surface (the `orchestrator` binary, not `captain`)
  consumed by daemon operators, not by the captain workflow. Those
  modules are currently spec-dark (no owning H2 in any
  `specs/concepts/*.md`); a future `orchestrator_cli.md` spec
  covers that surface. Until then, the `orchestrator` binary's
  pub surface is exempt from this spec by virtue of having no
  pub anchorable items in the captain context — the operator-CLI
  spec-dark gap is acknowledged here so it is visible, not framed
  as a solved distinction.
