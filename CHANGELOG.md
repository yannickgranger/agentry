# Changelog

All notable changes to agentry. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versioning is [SemVer](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Extracted the brief-lifecycle FSM engine (`handle`, `decide`, walker/rework
  helpers) from `orchestrator-types` into the new `orchestrator-fsm` crate
  (audit cluster 2). The shared kernel now carries data types only; an engine
  change recompiles the daemon instead of every crate. The FSM property tests
  moved with the engine.

## [1.0.0] — 2026-05-31

The 1.0 release. agentry recovered from the `develop` reseed (#1396) and
hardened the topology-driven lifecycle introduced in v0.2.0 into a daemon
that decomposes its own run loop, runs a self-improvement loop, indexes its
own lessons, and enforces its architecture with code-level fences rather than
process. The brief lifecycle, daemon, role-runner fleet, and spec↔code
equivalence layer are the stable surface this version commits to.

### Added

- **Self-improvement loop — the dreaming crew** (#599–#604, #631, #698).
  `MarkdownLessonsIndex` substring scan over `lessons/*.md`, a real
  post-mortem-clusterer, `LessonCouncil` heuristic lenses with
  `LessonStatus`, an inline fence-proposer + anti-bias gate, a `routine.tick`
  cron-driven emitter, the `fleet.idle` tracker + MetaCaptain dispatcher, and
  the `CrystallizingDrift` lesson kind. Wired through the `agentry-self-dream-v0`
  topology.
- **Memory substrate** (#790, #920, #945, #946, #1061). `LessonStore` port
  with both a Redis and a Meilisearch adapter (contract-tested), durable
  post-mortem and captain-ground reads through the store, the `IntentIndexer`
  + `intent-indexer-runner` on the `agentry-sleeptime-v0` topology, and a
  `captain memory` CLI (init + top-K intent/lesson query).
- **Executor port — in-sandbox scope enforcement** (RFC #722; #724, #727).
  `check_permit_scope` with a glob `fs:write` matcher, `init_permit` in every
  runner main (universal in-sandbox scope enforcement), in-sandbox `fs:write`
  enforcement on the coder's claude `tool_use`, and `push_disagreement_branch`
  (push `auto/<brief_id>` to origin).
- **Repo materialization** (#735, #737, #738). A `Materialization` module and
  SHA-keyed `materialize()` cache root, shared by the daemon intake and
  captain-ground (deduped onto one `(slug, commit_sha)` identity).
- **Build provenance + SHA-fenced redeploy** (#635, #638, #641). A
  `build_provenance` marker, a runner `--version` flag that prints embedded
  provenance JSON, and `just redeploy` rebuilding the daemon + all role
  runners atomically from one HEAD with a fleet SHA fence.
- **Fourth cheap-model verifier — `ac-verifier-mistral`** (#822), completing
  the claude/gemini/grok/mistral verification fan-out on
  `agentry-self-host-v0`.
- **Behavior-anchor verification** (#701; redesigned in #1190). A
  `behavior-anchor-verifier` role + runner that proves anchored tests via a
  git-show definition check at the parent and result SHAs (no in-container
  compilation).
- **Architecture fences** (#848, #899, #1036, #1037, #1141). New `arch-check`
  cypher bans (`arch-ban-raw-redis-cmd-outside-adapter`,
  `arch-ban-redis-streams-in-application`), `clippy::clone_on_ref_ptr` deny,
  dead-detection scaffold, and a bidirectional INV↔fence bijection meta-check.
- **ra-query integration** (#925, #1104, #1105). A canonical `RaQueryClient`
  helper + spec, a `quality-fast --ra-query-coverage` metric, and the
  ra-query MCP server wired into the coder tool pack (#1241).
- **Active roadmap + doctrine** — `docs/roadmap/current-the-agentry-way.md`
  (ratified 2026-05-23), the documentation & memory doctrine, captain-doctrine
  (spec-cited verbs #916, brief failure-analysis #918, contract anchors #933,
  quality-sensitive verbs #938), and INV-* operational-invariant anchors across
  the `specs/concepts/` corpus (#902–#906, #1140).

### Changed

- **Daemon decomposed** (#968, #1395). The monolithic `run` and `handle_brief`
  are split into named units — `boot`/`DaemonContext`, `materialize_for_brief`,
  `acquire_project_permit`, `dispatch_brief`, `fan_out_runs`, `prepare_runs`,
  `compute_ready`, `dispatch_reworks` — and the `BriefSequencer` intake/projector
  loop moved to `brief_sequencer`. Role-runtime helpers extracted into prompt /
  bundle / sandbox / trace / git_diff / parse_util clusters (#1094).
- **Test suite clustered** (#1438). 214 test binaries collapsed to 39 clustered
  binaries; process-global-state tests carved back out to preserve isolation
  (documented as `TestProcessGlobalCarveOut`).
- **Performance** (#1083, #1000, #1002, #1170–#1173). FSM-status publish detached
  from the FSM hot path, dedicated Redis connections for the agent-state
  projector, `spawn_blocking` around SQLite reads, typed `RolePrecondition` with
  daemon-side ac-verifier skip, and ci-watcher poll-interval tuning.

### Fixed

- **Watchdog force-kill** (#1424). The watchdog built `podman kill --ignore`,
  but `--ignore` is a `stop`/`rm` flag — every force-kill exited 125
  `unknown flag` and reaped nothing. Dropped the flag; already-exited
  containers are tolerated by classifying stderr instead.
- **Verb-freshness probe** (#1427). `captain dispatch` no longer false-flags
  an "add `<new>` after the existing `<anchor>`" verb as pre-applied — the
  probe now checks the introduced symbol, not the positional anchor.
- **`orchestrator abort` reaches body-without-state orphans** (#1425). A brief
  with a `:body` but no `:state` (an intake the daemon restarted past) is now
  GC'd by `abort` instead of returning "no such brief"; the manual counterpart
  to the no-state-orphan reaper sweep.
- 100+ further fixes across the daemon, reaper/orphan-guard, lifecycle,
  dispatch, and fleet runners — notably the no-state-orphan reaper sweep
  (#748), the container-alive orphan probe (#520 part 1), daemon resume races,
  and the post-#1396 end-to-end ship validation.

### Removed

- Methodology phase-enum residue and in-process role-chain shadow state that
  the topology-driven lifecycle superseded; dead `ResolverContext::from_env` and
  the legacy `<slug>-<rev>` rev-keyed cfdb cache layout.

## [0.2.0] — 2026-05-15

The v2 release. Closes the FSM phase-enum split-brain by making the brief
lifecycle topology-driven end-to-end.

### Changed — breaking

- **Topology-driven lifecycle (epic #397).** `BriefState` is now
  `Walking { node_id, evidence, retry, run_data } | Shipped | Failed { reason }`.
  Methodology phase enums (`Verifying`, `Reviewing`, `Shipping`, `Watching`,
  `Reworking`, `AwaitingCaptainDecision`) are gone from the type surface; the
  team topology JSON is the single source of truth for fan-out / fan-in /
  gate policy / rework targets. Adding a new role-class no longer requires a
  Rust code change.
- **`RunData` rewritten** to carry only data the topology declares it needs
  (`pr_number`, `head_sha`, etc.) rather than per-phase variants.
- **Daemon `handle_brief` mini-FSM collapsed** (#539). The in-process role-
  chain shadow (`all_messages`, `overrides_for`, `reworks_used`,
  `shipped_roles`) is deleted; every read goes through `BriefState::Walking`
  and the per-brief trace stream. The trace + topology + `BriefState` triple
  is now the only state the daemon consults at brief-walking time.
- **`Cargo.toml` `repository`** now points at the github mirror
  (`https://github.com/yannickgranger/agentry`) rather than the maintainer's
  private forge.
- **Default `forge_host`** in production fallbacks is `forge.example.com:3000`
  rather than the maintainer's private forge. Operators must set
  `[forge] default_host` in `agentry.toml` (see `agentry.example.toml`).

### Added

- **CFDB ban rules** enforcing the topology-driven lifecycle:
  `arch-ban-briefstate-variants` (#540), `arch-ban-rundata-phase-names`
  (#541), `arch-ban-phase-name-strings` (#542). Eight ban rules total run
  on every PR via `scripts/arch-check.sh`.
- **FSM-settled barrier** (#539 phase 7a/7b). The daemon awaits a stable
  `BriefState` projection before issuing terminal verdicts, removing the
  shipped-roles/reworks-used in-process counters.
- **Dashboard Recent-briefs panel** (#539 phase 5b). Persistent clickable
  history of recent briefs with terminal verdicts.
- **README operator docs** for `orchestrator agents list`, `agents query`,
  `recent status`, and `abort`.
- **Captain freshness gate v1** (#502) — file:line-level freshness check
  on brief acceptance.
- **`scripts/captain-redeploy.sh`** tracked in the tree (#7aa54db).
- **CI watcher enriched failing-checks** payload (#508) — full list of
  failing CI contexts surfaced to reviewers.

### Fixed

- **Daemon resume race after #559** (#562). `read_walking_view`
  discriminates terminal vs `Submitted` so the 5s resume barrier doesn't
  silently swallow trivial-doc briefs.
- **`await_fsm_settled` timeout budget** (#559). Higher budget + fail-on-
  timeout so the resume barrier surfaces stalls instead of timing out
  silently.
- **Captain dispatch canonical config** (#501) — captain reads the operator's
  `agentry.toml`, not its own.
- **Captain `new` acceptance cross-repo guard** (#500) — refuses dispatch
  when the captain's CWD repo doesn't match the brief's `target_repo`.
- **Daemon orphan detector** (#503) — stale-trace probe for orphaned briefs.
- **Mutex/RwLock poison recovery** (#brf_debt_002) — daemon survives a
  panicked-thread poisoned lock instead of cascading to terminal.
- **HTTP timeouts on forge calls** (#brf_debt_003) — bounded request
  duration so a stuck forge can't hang a brief indefinitely.
- **Translator routing** (#529) — daemon yields routing to the FSM rather
  than disagreeing with it; lifecycle owns the decision.

### Removed

- All methodology-phase string literals from `crates/orchestrator-runtime`
  and `crates/orchestrator-types` (enforced by `arch-ban-phase-name-strings`).
- `PhaseGates` struct (subsumed by per-edge `GateConfig` in topology JSON).
- The pre-#330 hardcoded `agency.lab` / `agentry-sccache-redis` literals
  in `seed.rs` (now derived from `Config`).

### Infrastructure

- **Tech-debt sweep** (briefs #001-009): per-brief `#[tracing::instrument]`,
  Cargo workspace inheritance, dedup of `redis::Value::as_str` helpers,
  workspace-allocate-at-extract fix, captain-freshness extraction.

## [0.1.0] — 2026-05-04

First OSS-ready release. Minimal orchestrator for ephemeral agent
containers; NDJSON stdin/stdout protocol; daemon reads `Brief`s off
`agentry:briefs`, resolves a `TeamTopology` + `AgentRole`s, mints signed
`WorkPermit`s, spawns one container per role, enforces the permit on
every `tool_call`, routes inter-role `Message` events, records a verdict.

[Unreleased]: https://github.com/yannickgranger/agentry/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/yannickgranger/agentry/compare/v0.2.0...v1.0.0
[0.2.0]: https://github.com/yannickgranger/agentry/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/yannickgranger/agentry/releases/tag/v0.1.0
