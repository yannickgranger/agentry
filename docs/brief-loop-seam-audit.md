# Brief-loop seam audit — end-to-end spec clarity + integration-test campaign

**Purpose.** The fleet's success rate collapsed from ~73% to ~10-40% at
**2026-05-27 ~16:00–17:33 UTC** and never recovered. Root regime change:
the spawner rewrite **`-v` bind-mounts → `create + podman cp + start`**
(#1270/#1274, merged 2026-05-27 07:57Z), followed by a same-day cascade of
band-aid patches (#1327/#1328 cp-serialize, #1329 claude-missing-in-container,
#1330 bind-readonly, #1353 cp-retry). The band-aids never restored stability.

**Directive (operator, 2026-05-29).** Do NOT revert. Instead: make the specs
**crystal-clear end-to-end from dispatch → {Shipped | Failed | Parked}**, then
**severely integration-test every seam and parameter flow, part by part**.
Coders must NOT compile-to-guess (raw cargo in the coder container is the
disease: it guesses APIs via the compiler instead of reading code, burns
resources, fills disk, 2-3× wall-clock). The only sanctioned compile path in
the coder is `Bash(quality-fast:*)`.

**Method.** Spec-first. For each stage: (1) identify the code site, (2) confirm
the owning spec is crystal-clear about the seam's parameter-in / parameter-out /
failure-modes, (3) where the spec is silent or prose-only, harden it, (4) author
an integration test against real infra (podman + redis) that exercises the seam.

Legend — Spec clarity: **CLEAR** (seam contract fully specified) ·
**PARTIAL** (concept present, seam under-specified) · **GAP** (no spec / prose-only,
no declared seam) · **AUDIT** (not yet read in this pass).
Test: **HAS** · **THIN** · **NONE**. Priority: **P0** (caused the 2-day break) ·
P1 · P2.

---

## Stage map: dispatch → terminal

| # | Stage | Code site | Owning spec(s) | Clarity | Seam / parameter flow | Test | Pri |
|---|-------|-----------|----------------|---------|-----------------------|------|-----|
| 1 | Submit / dispatch | `captain dispatch` → `orchestrator submit` → XADD `agentry:briefs` + `:body` | captain_cli.md, brief_contract.md, briefing.md | AUDIT | brief JSON serialize/deserialize (backslash-mangling history); stream write + `:body` write | AUDIT | P1 |
| 2 | Intake read | `brief_sequencer::run` XREAD loop | brief_state_stream.md, dispatch_latency.md | AUDIT | stream cursor advance; crash-restart replay; dedup | AUDIT | P1 |
| 3a | **Intake — substrate-auth probe** | `auth_probe::check_substrate_auth` (`Command::new("claude")`) | **intake_validation.md** owns `## ProbeOutcome/ProbeError/ProbeRunner` (sig-enforced) | **PARTIAL** | spec maps `AuthFailed/CircuitBreakerOpen→SubstrateAuthDown`, `Persistence→SubstratePersistenceDown` (#1268 Slice A, landed #1387 — bounded retry + reason-code split now in code + spec), but **`ProbeFailed` (binary-not-found/spawn/timeout) is unassigned → code `_ => SubstrateAuthDown`**. `claude` PATH-resolution contract is prose-only. | THIN (stub runner only) | **P0** |
| 3b | Intake — anchor resolution | `intake_validation` → `anchor_resolver` | intake_validation.md (7 H2), anchor_resolver.md | AUDIT | cfdb cache freshness → `AnchorUnresolved`; SpecConcept path rooting | AUDIT | P1 |
| 3c | Intake — topology/verifier + param/precondition | `intake_validation` | intake_validation.md, preflight_criterion.md, validation.md | AUDIT | `requires_bundle_path` precondition; `TopologyMissingVerifier`; behavior-anchor-required (log-only today) | THIN | P1 |
| 4 | Materialization | `materialization::materialize` | repo_materialization.md (4 H2) | AUDIT | git clone/fetch target_repo@base (sslVerify); commit_sha pin | AUDIT | P1 |
| 5 | Profile resolution | `repo_resolution::fetch_brief_profile` | profile.md (6 H2) | AUDIT | `.agentry/profile.toml` fetch; `tool_packs` threading profile → spawner | THIN | P1 |
| 6 | Workspace allocation | `workspace::allocate` | brief_workspace.md (5 H2) | AUDIT | per-role ephemeral workspace (worktree vs copy); filesystem layout born at `origin/<base>` | AUDIT | P1 |
| 7a | **Spawn — container lifecycle** | `spawner::apply_base_args`, create+cp+start | spawner.md (20 H2) — `PodmanSpawner`, `ContainerHandle`, `LocalPodmanExecutor` | **PARTIAL** | **`podman create → cp (tar) → start`** (#1270); cp broken-pipe race (#1327/#1328/#1353 band-aids); daemon-wide cp lock | THIN | **P0** |
| 7b | **Spawn — binary provisioning** | spawner cp of `claude`, `quality-fast`, tools | spawner.md, tool_pack.md (1 H2) | **PARTIAL** | **how `claude`/`quality-fast` binaries get INTO the container** (was `-v` bind, now cp; #1329 symlink-deref "claude missing") — the bind-mount-binaries-to-skip-redeploy intent | NONE | **P0** |
| 7c | **Spawn — env-var injection** | `apply_sccache_env`, secret resolution | secrets.md (**0 H2**), secret_resolver.md (4 H2) | **GAP** | **`CLAUDE_CODE_OAUTH_TOKEN`, `GITEA_TOKEN`, `SCCACHE_REDIS_ENDPOINT`, model keys** injected per container; which roles get which | NONE | **P0** |
| 7d | **Spawn — allowed_tools fence (NO CARGO)** | `claude::build_claude_command` `--allowedTools` (#1195) | allowed_tools.md (CLEAR on grammar) | **PARTIAL** | **role `allowed_tools` value → `--allowedTools` argv → vs `~/.claude/settings.json` fallback**; the "decorative fence let coder run `cargo build --workspace`" regression | NONE | **P0** |
| 7e | Spawn — resource limits | `apply_base_args` (NO `--memory`/`--cpus`/`--pids-limit`) | spawner.md `ResourceClass` (H2 exists, unenforced) | **PARTIAL** | container memory/cpu ceiling — **absent**, host OOM (#1365 S1) | NONE | P1 |
| 8 | Role execution | `coder_claude_runner`, reviewer/verifier/shipper/ci_watcher runners | runner.md (7 H2), review.md, ac_verifier.md, agent_contract.md (23 H2) | AUDIT | claude auth IN container; git push/fetch handoff (force-with-lease, sslVerify); acceptance command exec | THIN | P1 |
| 9 | FSM walk / routing | `lifecycle_driver` projector, `rework_dispatch`, retry | brief_lifecycle.md (20 H2), orchestration.md (12 H2), fsm_merge_rail.md (**0 H2**), brief_retry_budget.md, outcome.md | PARTIAL | trace→`:state` projection; message_graph routing; rework route_kind; retry budget consume | AUDIT | P1 |
| 10 | Terminal disposition | `finalize_team_disposition`, verdict emit | brief_lifecycle.md, outcome.md (3 H2), must_decide_human.md, refusal.md (**0 H2**) | PARTIAL | Shipped / Failed{acceptance,abort,budget} / Parked{AwaitingCaptainDecision}; verdict-emitted idempotency | AUDIT | P1 |
| 11 | Reaper | `reaper_ports` wall-clock + trace-orphan | brief_lifecycle.md `## ReaperSink` | PARTIAL | orphan detection; PrTracking exempt (#1365 S2); 900s budget vs claude-session length | THIN | P1 |
| 12 | Chain-trigger / cleanup | `dispatch_on_landing`, workspace teardown | orchestration.md (`IntentIndexerChainTrigger`, `ChainTriggerEmission`) | CLEAR | intent-indexer emission; id-shape recursion guard (#1365 S5); teardown | THIN | P2 |

---

## P0 seams — the cancer (drive these first)

These five seams are where the 2-day breakage lives. All are at **intake (3a)**
and **spawn (7a–7d)** — the two stages the #1270 rewrite and the substrate-auth
probe touched.

1. **3a — substrate-auth probe: ProbeFailed mis-routes to SubstrateAuthDown.**
   The probe IS spec'd (intake_validation.md owns ProbeOutcome/ProbeError/ProbeRunner,
   signature-enforced). But `intake_validation.md` assigns `AuthFailed/CircuitBreakerOpen
   → SubstrateAuthDown` and `Persistence → SubstratePersistenceDown` (#1268 Slice A,
   landed #1387), while
   `ProbeFailed` (binary-not-found / spawn / timeout = MISCONFIGURATION) is unassigned
   and falls through `_ => SubstrateAuthDown`. Today's PATH-missing-`claude` outage
   thus mis-presented as an expired token (hours of misdiagnosis) — the exact #1268
   pattern, one ProbeError variant over. **Fix = EXTEND `intake_validation.md`** to
   route `ProbeFailed` → a distinct misconfiguration reason (e.g. `SubstrateProbeUnrunnable`),
   mirror in `intake_validation.rs`, + integration test that asserts a missing-`claude`
   PATH yields the misconfiguration reason, NOT `SubstrateAuthDown`. The existing
   `auth_probe_test.rs` stubs the runner, so the real binary-resolution path is untested.
   **Spec-first note:** an earlier attempt to CREATE `substrate_auth_probe.md` was a
   split-brain (the concept is owned by intake_validation.md); graph-specs blocked it.
   Always grep `specs/concepts/` for the type names before deciding CREATE vs EXTEND.
2. **7a — container cp lifecycle.** `create+cp+start` replaced bind-mounts;
   cp broken-pipe race is "fixed" only by serialize+retry band-aids that still
   fail under concurrency. Spec the cp contract (what is tar'd, ordering,
   atomicity, failure = terminal vs retryable) + integration test: spawn N
   concurrent coders, assert every workspace lands intact, zero broken-pipe.
3. **7b — binary provisioning.** The operator's intent: bind-mount the role
   binaries (`claude`, `quality-fast`, runners) so a binary code-change needs no
   container-image rebuild. The cp rewrite broke this (claude-missing #1329).
   Spec how binaries enter the container + integration test: assert `claude` and
   `quality-fast` are executable inside a freshly-spawned coder.
4. **7c — env-var injection (`secrets.md` has 0 H2).** Spec which env each role
   gets (`CLAUDE_CODE_OAUTH_TOKEN`, `GITEA_TOKEN`, sccache, model keys) + test:
   assert a spawned coder container has a working `CLAUDE_CODE_OAUTH_TOKEN` and
   `GITEA_TOKEN`, and that absence fails loudly at spawn, not mid-run.
5. **7d — allowed_tools "NO CARGO" fence.** The fence has regressed to decorative
   before (#1195). Spec is clear on grammar but there is no integration test that
   a spawned coder is **refused** when it attempts raw `cargo`. Build it: spawn a
   coder whose prompt tries `cargo check`; assert Claude refuses it and only
   `Bash(quality-fast:*)` passes.

## Spec gaps to close before testing (crystal-clear pass)

- **auth_probe — create `specs/concepts/substrate_auth_probe.md`** (3a). No spec today.
- **secrets.md — 0 H2** (7c). Env/secret injection is prose-only; declare the seam.
- **spawner.md — PARTIAL on cp lifecycle + binary provisioning** (7a/7b). The 20 H2s
  are structural types; the create+cp+start *behavior* and binary-entry contract
  need explicit seam sections.
- **fsm_merge_rail.md / refusal.md — 0 H2** (9/10). Parking + merge-rail under-specified.

## Open questions for the operator (do not block; proceeding on best read)

- 7b: confirm the **intended** binary-provisioning mechanism going forward —
  bind-mount the binaries (skip-redeploy benefit) while keeping the workspace as
  cp? i.e. hybrid: `-v` for binaries, `cp` for the per-brief workspace. The
  #1270 rewrite appears to have cp'd *everything*, losing the bind-mount-binaries
  benefit AND introducing the cp race.
