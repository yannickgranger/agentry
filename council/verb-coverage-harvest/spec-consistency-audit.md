# Spec-consistency audit — `specs/concepts/` vs code

Date: 2026-05-22. Method: 5 parallel read-only sub-agents against `develop`.
Four partitioned the 36-spec corpus by bounded context and diffed each spec
against the Rust code; one ran cross-cutting (homonym / duplication / same-symbol).
This is the empirical companion to `RFC-verb-coverage-harvest.md`.

## Headline

`graph-specs check` = **0 violations**, yet the agents found **~45 distinct
ambiguities/contradictions**, and **every one lives in the prose / invariant /
temporal layer graph-specs does not parse** (`dialect.md`: headings → `pub type`
by name only; prose, `module::fn` backticks, invariant bullets, variant lists all
ignored). Two homonym pairs even pass the gate *because* name-set matching cannot
see that one heading covers two divergent code types. This is the RFC's premise,
measured: the noun vaccine is green while the verb/contract layer carries ~45 bugs.

## Themes (the drift is structured, not random)

1. **Refactor-completion temporal drift (the dominant class).** Large landed
   refactors whose spec prose was never pruned from "future work" to "shipped":
   - The 11-variant phase-FSM → 4-variant walker collapse left phantom
     state/event/enum names across `brief_lifecycle.md`, `brief_state_stream.md`,
     `brief_retry_budget.md`, `briefing.md` (BL-01,02,04,06,07; XC-06).
   - Brief-1b security gates + S2 per-SHA materialization landed but
     `target_repo.md` / `repo_materialization.md` still read future-tense
     (MC-02,03,04,06,07).
   - The dreaming S1/S2a/S2b churn left `dreaming.md` framing implemented routing
     as future "#604" work (OD-01).
2. **Genuine homonym split-brains (graph-specs-blind).** Same-named `pub` types in
   different crates share one spec heading; the gate stays green by coincidence:
   - `validators::Finding` vs `coder_precommit::Finding` / `review::ReviewFinding`
     — `## Finding` (registry.md) covers a type it does not describe (XC-01 /
     AR-14 / OD-04, **3 agents**).
   - `validators::Severity {Blocker}` vs `review::Severity {Blocker,Warn}` — the
     two enums *disagree on their variant set* under one `## Severity` heading
     (XC-02 / OD-03, **2 agents**).
   - `agentry_role_runtime::DoneGuard {}` vs `coder_precommit::DoneGuard
     {emitted, brief_id}` — one concept doc, two divergent structs, neither
     acknowledged (XC-04).
3. **Stale operational-invariant citations.** `spawner.md`'s invariants still HOLD
   in code but their `file:line` anchors are systematically off post-refactor
   (AR-03,04,05,13) — exactly the silent prose-drift the harvest's `INV-*` +
   bijection check is designed to prevent.
4. **Config-key contradictions.** `configuration.md` documents an `SccacheConfig.endpoint`
   field that no longer exists (struct is empty; permit hardcoded since #590) —
   a captain would author a key the loader ignores (MC-01).

## Corroborated findings (multiple independent agents → highest confidence)

- The `Finding` / `Severity` homonym split-brain: AR-14 + OD-03 + OD-04 + XC-01 +
  XC-02. Resolution: give `validators` its own `## Finding`/`## Severity` headings
  in `validation.md` with "Distinct from …" callouts, OR rename to
  `ValidatorFinding`/`ValidatorSeverity`. (Reconcile whether validators ever emit
  `Warn`.)
- The FSM-collapse phantom-name trail across 4 specs: BL cluster + XC-06.

## Highest severity

| rank | id | the contradiction |
|---|---|---|
| 1 | BL-01 | `brief_lifecycle.md:648` F6 contract written against `EscalationMode::Pause`/`Escalate` — variants that never existed (`brief.rs:34`: `Autonomous`/`Supervised`/`Manual`). The whole "non-autonomous briefs park" guarantee documents a phantom enum. |
| 2 | MC-01 | `configuration.md:72` `SccacheConfig.endpoint` + seed-permit derivation — code struct empty, permit hardcoded `net:allow:agentry-sccache-redis` (`seed.rs:60`, `_cfg` unused) since #590. |
| 3 | MC-02/03/04 | `target_repo.md` documents brief-1b security gates (owner allowlist, `_`→`__` slug, intake reject, `_unknown` removal) as *future* — all landed (`intake_validation.rs:27`, `target_repo.rs:78`, `daemon.rs:276`). |
| 4 | BL-02 | `brief_state_stream.md:51` `EventSourceError`/`StateProjectorError` documented with a `Redis` variant; code names it `Backend` (`lifecycle_ports.rs:36`). |
| 5 | AR-01/02 | `spawner.md:165` exitpoint chaining shown as `… && exec bash -c $AGENTRY_EXITPOINT`; real bootstrap is an `_rc=$?` conditional that runs the exitpoint only on zero exit (`spawner.rs:1196`). "runs regardless" is false. |

## Full findings — by cluster

### A — Brief lifecycle & intake (BL)

| ID | TYPE | spec | code | finding | sev |
|---|---|---|---|---|---|
| BL-01 | CONTRADICTS-CODE | brief_lifecycle.md:648 | brief.rs:34 | F6 references `EscalationMode::Pause`/`Escalate`; enum is `Autonomous`/`Supervised`/`Manual`. | H |
| BL-02 | CONTRADICTS-CODE | brief_state_stream.md:51,82 | lifecycle_ports.rs:36,48 | `EventSourceError`/`StateProjectorError` `Redis` variant ≠ code `Backend`. | H |
| BL-03 | CONTRADICTS-CODE | brief_state_stream.md:22,92 | lifecycle_driver.rs:78,157 | `state_projector_cursor` specced as a trace-stream id for `XREAD` resume; projector writes a synthetic `step-{n}`. brief_lifecycle.md:765 documents it honestly → the two specs disagree. | H |
| BL-04 | CONTRADICTS-CODE | brief_state_stream.md:97 | lifecycle.rs:188 | `RedisEventSource` routes to `CoderDone`/`AcVerifierDone`/`ReviewerDone` — deleted in the collapse; now `RoleDone`. | M |
| BL-05 | CONTRADICTS-CODE | intake_validation.md:18,81 | intake_validation.rs:28; daemon.rs:1974 | `SubstrateAuthDown` described as an `IntakeError` variant; it's a free-form string bypassing the enum. | M |
| BL-06 | CONTRADICTS-CODE | briefing.md:17 | brief.rs:82; kind.rs:19; pipeline.rs:22 | Names `BriefKind` / `kind.rs::BriefKind`; neither exists — now `Option<TaskShape>` + `ValidatorPipeline`. | M |
| BL-07 | CONTRADICTS-CODE | brief_retry_budget.md:41 | lifecycle.rs:152,554 | Rework bumps named by legacy states/events (`Reworking+CoderStarted`, …); real = `Walking+RoleDone/CiResult`. | M |
| BL-08 | INTERNAL | brief_lifecycle.md:198 | lifecycle.rs:90 | `## Reason` list omits `ContainerSHAStaleness` (exists in code, undocumented). | M |
| BL-09 | AMBIGUOUS | brief_retry_budget.md:38; brief_lifecycle.md:69 | lifecycle.rs:658 | Two divergent short-circuit predicates ("would breach max" vs "attempt > max") vs real post-increment `attempt+1 > max`. | L |
| BL-10 | AMBIGUOUS | brief_lifecycle.md:509 | lifecycle.rs:718,827 | `GateConfig.expected_roles` doc-comment says role-KIND strings; walker populates full `NodeId.0` role names. | M |
| BL-11 | AMBIGUOUS | brief_workspace.md:62 | workspace.rs | Two byte-duplicated paragraphs; empty invariants block → retention/branch contract unpinned. | L |

### B — Agents / registry / execution / tools (AR)

| ID | TYPE | spec | code | finding | sev |
|---|---|---|---|---|---|
| AR-01 | CONTRADICTS-CODE | spawner.md:165 | spawner.rs:1196 | Exitpoint chaining `&&` literal wrong; real is `_rc=$?` conditional. | H |
| AR-02 | CONTRADICTS-CODE | spawner.md:166 | spawner.rs:1196 | "exitpoint runs regardless" — false; runs only on `_rc -eq 0`. | M |
| AR-03 | AMBIGUOUS(stale-ref) | spawner.md:205,211 | spawner.rs:301; reaper_redis.rs:316 | Label invariant cites :314-319 / reaper_redis:229; actual :301-305 / :316. | M |
| AR-04 | AMBIGUOUS(stale-ref) | spawner.md:194,262 | spawner.rs:108,297 | Container-name cites :122 (actual 108); network cites :311 (actual 297). | M |
| AR-05 | CONTRADICTS-CODE | spawner.md:278 | spawner.rs:107 | Roadmap says make `container_name` pub "first"; already `pub`. | L |
| AR-06 | CONTRADICTS-CODE | registry.md:198 | project.rs | `Project` "creation timestamp" + "display name" wrong; no timestamp, field is `name`; undocumented `forges`/`default_topology`/`steward_topology`. | M |
| AR-07 | CONTRADICTS-SPEC | runner.md:37 + validation.md:102 vs registry.md:173 | team_validator.rs:46 | "six checks" vs "five checks" for the same validator (5 runtime + 1 parse-time). | M |
| AR-08 | AMBIGUOUS | agent_contract.md:25 | event.rs:66 | EventKind enumerated as 5; code has 9 (`ToolRefused`/`Finding`/`RetryRequested` undocumented). | M |
| AR-09 | CONTRADICTS-CODE | agent_contract.md:4 | event.rs:92 | H1 "every line an agent emits"; `Status`/`RetryRequested` are watchdog/operator-emitted. | M |
| AR-10 | INTERNAL | agent_contract.md:39 vs runner.md:111 | event.rs DoneReason | `## DoneReason` owner omits `disagreements: Vec<DisagreementSummary>` (documented in runner.md). | L |
| AR-11 | AMBIGUOUS(location) | spawner.md:64 | runtime_registry.rs:21 (infra) | `ContainerHandle` "registry inside the spawner" — actually in orchestrator-infra. | L |
| AR-12 | AMBIGUOUS | spawner.md:218 | runtime_registry.rs:94 vs cli_abort.rs:197 | "stop-then-kill … via runtime_registry::kill" conflates SIGTERM (reaper) with stop-then-kill (cli_abort). | L |
| AR-13 | AMBIGUOUS(off-by-one) | spawner.md:230 | daemon_resume.rs:363 | Cite :362; `container_alive` at 363 (invariant holds). | L |
| AR-14 | CONTRADICTS-SPEC | registry.md:243 | validators/lib.rs:37; ac_verifier.rs:31 | `## Finding` documents ac-verifier `Finding`, silently name-covers `validators::Finding` (distinct). | M |

### C — Outcome / review / dreaming / monitoring (OD)

| ID | TYPE | spec | code | finding | sev |
|---|---|---|---|---|---|
| OD-01 | INTERNAL+CODE | dreaming.md:58,67 | meta_captain_dispatcher.rs:159 | Frames RoutineTick/FleetIdle consumer as future "#604"; dispatcher already routes all four (empty-crew). | M |
| OD-02 | CONTRADICTS-CODE | validation.md:38 | ship.rs:1; validators/lib.rs:103 | "daemon treats failing pipeline as `VerdictKind::ReworkNeeded` and routes via message_graph"; validators run in the ship tool, no such daemon path. | M |
| OD-03 | AMBIGUOUS(homonym) | review.md:15 | review.rs:15 vs validators/lib.rs:31 | One `## Severity` (Blocker/Warn) covers `validators::Severity` (Blocker-only) — disagree on variants. | M |
| OD-04 | AMBIGUOUS(homonym) | registry.md:243; validation.md:33 | ac_verifier.rs:31; validators/lib.rs:37 | One `## Finding` covers two divergent `Finding` structs. | M |
| OD-05 | CONTRADICTS-CODE | outcome.md:31 | delivery.rs:16 | Delivery hash specced to carry `terminal_kind`; never written (zero refs). | L |
| OD-06 | AMBIGUOUS | validation.md:82 | validators/lib.rs:103 | `DeadPubCheck` real pub type but not wired into any `registry_for` arm — dormant, spec implies active. | L |
| OD-07 | CODE-COMMENT (not spec) | — | meta_captain_dispatcher.rs:7 | Module doc still says `BriefFailed` arm dormant; post-S2b-2 it's live. dreaming.md correct, comment lags. | L |
| OD-08 | AMBIGUOUS | dreaming.md:160 | dreaming.rs:54 | `## DiagnosticCrew` lists 6 "v1 ships with" roles; type is empty-by-construction, none registered. | L |

### D — Materialization / config / captain / security (MC)

| ID | TYPE | spec | code | finding | sev |
|---|---|---|---|---|---|
| MC-01 | CONTRADICTS-CODE | configuration.md:72 | config.rs:148; seed.rs:60 | `SccacheConfig.endpoint` + permit derivation; struct empty, permit hardcoded (#590). | H |
| MC-02 | CONTRADICTS-CODE | target_repo.md:67 | target_repo.rs:120 | `TargetRepoParseError` 9 variants specced; code 11 (adds `OwnerBoundaryUnderscore`/`RepoBoundaryUnderscore`). | H |
| MC-03 | CONTRADICTS-CODE | target_repo.md:136 | target_repo.rs:78,225 | Slug `_`→`__` framed as future brief-1b; already doubles `_` + rejects boundary `_`. | H |
| MC-04 | CONTRADICTS-CODE | target_repo.md:117 | intake_validation.rs:27; daemon.rs:276 | Intake reject / allowlist / `_unknown` removal framed as unshipped; all landed. | H |
| MC-05 | INTERNAL | target_repo.md:30 vs :47 | target_repo.rs:36 | Line 47 documents `forge(&self) -> &ForgeId`; line 30 says string-shaped; code returns `&str`, no `ForgeId`. | M |
| MC-06 | CONTRADICTS-CODE | repo_materialization.md:142 | materialization.rs:78 | #736/S2 (per-SHA `materialize()`) framed as deferred; landed; `ensure_target_extracted` gone. | H |
| MC-07 | CONTRADICTS-CODE | repo_materialization.md:184 | materialization.rs:23 | Forward types `EnsureExtracted*` "awaiting S2 migration"; gone, now `Materialization`/`MaterializeOutcome`. | M |
| MC-08 | AMBIGUOUS | repo_materialization.md:88 | anchor_resolver.rs; daemon.rs:41 | WHY-prose line refs are pre-fix coordinates (cfdb cache-path ban landed); reads as current. | M |
| MC-09 | CONTRADICTS-CODE | target_repo.md:122 | brief.rs:170 | `Option<TargetRepo>` rationale ("`_unknown` fallback still exists") false post-1b. | L |
| MC-10 | CONTRADICTS-CODE | secrets.md:14 | dashboard/lib.rs:60 | Webhook-secret Reader attributed to daemon; resolved in the dashboard binary. | L |
| MC-11 | AMBIGUOUS | configuration.md:9 | config.rs:33 | `## Config` prose omits `materialization` + `max_concurrent_briefs`. | L |

### E — Cross-cutting (XC)

| ID | TYPE | specs / code | finding | sev |
|---|---|---|---|---|
| XC-01 | DUPLICATION | registry.md:243; ac_verifier.rs:31 + validators/lib.rs:37 | 3rd `Finding` (`validators`) has no heading; `## Finding` name-covers it. | M |
| XC-02 | DUPLICATION | review.md:15; review.rs:15 + validators/lib.rs:31 | `validators::Severity` (Blocker-only) vs `review::Severity` (Blocker/Warn) under one heading; disagree on variants. | M |
| XC-03 | DUPLICATION | briefing.md:47; brief.rs:69 + git_operator.rs:25 | `coder_precommit::{Brief,Payload}` mirror shares canonical headings; mirror `Payload` is a concrete struct, canonical is `serde_json::Value`. | L |
| XC-04 | DUPLICATION | agent_contract.md:48; role-runtime/lib.rs:168 + git_operator.rs:48 | Two divergent `DoneGuard` (`{}` vs `{emitted,brief_id}`), one concept doc, neither acknowledged. | M |
| XC-05 | ORPHAN | briefing.md:26 → brief_kind.md (missing) | Dangling ref to renamed `brief_classification.md`. | L |
| XC-06 | CROSS-INVARIANT | briefing.md:17, validation.md:7, brief_contract.md:17 | Multiple specs name dead `BriefKind`; split into `TaskShape`/`ValidatorPipeline`. | L |

## Homonym register (confirmed-distinct = NOT findings)

CONFIRMED documented-distinct (6 families, homonym guard intact):
`Verdict`/`VerdictKind`/`EventVerdict` (bidirectional "Distinct from" callouts);
`Outcome`/`RunOutcome`/`AgentOutcome` (composition wrappers); `AllowedTools` ↔
`ToolAllowlist` ("two grammars, NOT auto-synchronised"); `TaskShape::Mechanical` ↔
`ValidatorPipeline::Mechanical` (council doc); `Reason` ↔ `DoneReason`;
`BriefCtx` ↔ `BriefContext`. Genuine collisions = XC-01/02/04 only.

## Tie to the RFC

This audit is the evidence for `RFC-verb-coverage-harvest.md` §0: graph-specs is
green, the prose/invariant layer carries ~45 contradictions, and the worst are the
three name-set-blind homonyms the RFC's homonym guard (§4) targets and the
temporal drift the `INV-<context>-<anchor>` + `retire-when:` bijection (§3/§5)
would surface. The dominant class — "future work" prose never flipped to "landed"
— is exactly what verb-anchoring (B2) would catch by binding spec prose to live
fns. Recommended routing: the HIGH-severity contradictions (BL-01, MC-01,
MC-02/03/04, BL-02) are standalone fixes (boy-scout / per-context harvest-slice
byproducts); the homonym split-brains (XC-01/02/04) are council-escalation items
per the §4 guard (do not auto-resolve).
