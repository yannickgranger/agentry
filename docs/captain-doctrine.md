# Captain doctrine — operator protocols beyond brief dispatch

This document is the companion to `docs/dogfood-protocol.md`. That doc covers brief authoring, dispatch, and observation; this one covers what the captain (human or AI) does AFTER a brief merges, when the merged code requires action beyond the substrate's automatic reach. The first concrete protocol covered is redeploy.

## Redeploy protocol

Some briefs change code that the running substrate executes — the daemon binary, captain CLI, orchestrator CLI, or role-runner binaries. Merging the PR puts the new code on develop, but the running processes keep executing whatever they were compiled with. Until the operator runs the redeploy step, the new behavior is dormant.

### Canonical redeploy: `just redeploy` — the only sanctioned path

`just redeploy` is the **only** sanctioned redeploy. From one `git HEAD` it:

1. Stops the running daemon + dashboard (`just dev-down`).
2. Rebuilds and installs ALL role-runner + coder-precommit binaries atomically (`cargo install --bins`) — every `[[bin]]` is picked up so none can be silently skipped.
3. Converges the durable substrate toward the committed `SubstrateSpec` (`provisioning up --spec provisioning/agentry.substrate.json`) — idempotent; an existing instance reports already-converged (RFC §6 step 6). Plumbing convergence is delegated/self-healed (RFC §3.4): `up` ensures existence, it does not reimplement a K3s reconcile loop — the verify gate below is what catches drift.
4. **HARD GATE** — `provisioning verify --basis $HEAD` (RFC §6 step 7, the §9 `ProvisionCheck` battery). Behavioral, not existence-based: redis **R1** (auth-aware round-trip — proves create/connect password agreement, §6.1), **R2** (`CONFIG GET` policy vs model — the #1268/#1270 ENOSPC class), **R3** (trio pairwise-distinct + cross-write isolation), **N1** (inter-container DNS), **M1** (meili `/health`), **I1/I2** (image digest + in-image smoke), plus the deploy-context checks folded in by `--basis`: **U1** (every installed `~/.local/bin/*-runner`'s `--version` SHA == `git HEAD`, with the #713 zero-runner-glob abort — this **replaces the prior inline shell runner-uniformity fence**) and **D1** (the instance lock is free — the #1866 double-daemon guard; `dev-down` released it). **Any `Fail` aborts the redeploy WITHOUT starting the daemon**; `Degraded` (the auth'd state redis NOAUTH on R2/R3, the DNS-only sccache) is non-fatal.
5. Starts the daemon + dashboard last via `just dev-up`, whose `build` dep compiles the daemon from the same tree and whose preflight sources `~/.config/agentry/api-keys.env`, hard-aborts on missing `AGENTRY_MEILI__URL` / `meilisearch` container, surfaces missing `GITEA_TOKEN` / `CLAUDE_CODE_OAUTH_TOKEN`, and runs `orchestrator seed` so newly-merged `seed/roles/*.json` reach Redis.
6. Post-boot, asserts the daemon's `BuildProvenance` marker SHA == `git HEAD` (RFC §6 step 9), then releases the pending-redeploy admission hold (RFC §6 step 10).

The fleet is proven uniform — and the substrate is proven healthy by the §9 battery — before the daemon goes live, so the daemon's `BuildProvenance` marker (Redis key `agentry:daemon:build_provenance`) can never advance ahead of stale runner binaries. This is what structurally prevents the `ContainerSHAStaleness` brick — the runtime fence in `spawner.rs::check_container_sha_freshness` becomes defence-in-depth, not the primary defender.

**In-flight preflight (before step 1).** Because step 1's `dev-down` hard-kills the daemon + agent containers — bypassing the `DaemonRestartedDuringExecution` reattach path — `just redeploy` first refuses to quiesce while any brief is in flight. It builds `orchestrator` from HEAD and runs `orchestrator inflight`, which counts a brief as in flight when its `:state` is non-terminal OR — the orphan-class window the old `KEYS agentry:brief:*:state` scan missed — it has a `:body` but no `:state` yet and that body is young (a brief accepted at intake whose first FSM projection has not landed; the `#1476`/`#1477`/`#1514` orphaning family, fixed by #1517). Exit `3` (in flight) aborts the redeploy unless `AGENTRY_REDEPLOY_FORCE=1`; `orchestrator abort --all` clears the fleet first. The classification is single-sourced with the wall-clock reaper's liveness predicates (`reaper_ports::is_non_terminal` / `is_no_state_inflight`) and the freshness boundary is the reaper's `NO_STATE_ORPHAN_THRESHOLD_SECONDS` — a no-state `:body` younger than that blocks the swap, older is debris the reaper GCs. See `specs/concepts/brief_lifecycle.md ## InflightBrief`.

**Manual rebuild-then-swap sequences are forbidden.** The old `scripts/captain-redeploy.sh` was removed because it created exactly the split-brain that `just redeploy` exists to prevent (it installed only 2 of 14 runners on each invocation, #713). If a redeploy is needed, run `just redeploy`. Nothing else — no partial cargo install, no manual daemon kill+launch, no per-runner `just <name>-runner-binary` (those recipes remain for development iteration but MUST NOT be used as a redeploy step).

### When a brief MUST set redeploy_required

Set the `Brief.redeploy_required` field whenever the verbs touch one of three trees, mapped to the three RedeployTarget enum variants.

| Path | Target |
| --- | --- |
| `crates/orchestrator-runtime/src/daemon.rs` or any module the daemon depends on | `Daemon` |
| `crates/orchestrator-runtime/src/bin/orchestrator.rs` or any module it depends on | `OrchestratorCli` |
| `crates/orchestrator-runtime/src/bin/captain.rs` or any module it depends on | `CaptainCli` |

When set, the shipper appends a `## Redeploy required` block to the merged PR body listing the targets in kebab-case, prompting the operator to run `just redeploy`. This was implemented by F8c-a / PR #452.

Role-runner binaries are NOT yet modeled by RedeployTarget; briefs touching `crates/agentry-role-runtime/**` need an out-of-band operator note in the PR body until F8d ships. `just redeploy` reinstalls every runner atomically regardless, so the annotation is purely informational.

### Boot-time reattach (informational)

When the new daemon starts inside `just redeploy`, `daemon_resume::resume_orphans()` (`crates/orchestrator-runtime/src/daemon_resume.rs:62-197`) scans `agentry:brief:*:state` for non-terminal `Walking{...}` briefs and re-spawns the per-brief `projector_task` for each one. Containers that were alive through the swap reattach via `container_alive(agent_id)`; their trace events resume being consumed by the freshly-spawned projector. Containers that died during the swap (`container_alive` returns false) transition to `Failed { reason: DaemonRestartedDuringExecution }` per `daemon_resume.rs:138-146`. **The swap is not free of in-flight loss** — the role chain's outer loop (`handle_brief`'s spawn-the-next-role logic) is in-process state that does NOT reattach; reattached briefs complete their current role but require the post-#574 fix to advance to the next role without operator action.

**Ordering constraint.** The new daemon must finish booting and complete its `resume_orphans` scan before any in-flight container's polling window elapses — typically 15 seconds (the `POLL_SLEEP_SECS` constant at `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:54`). If a longer outage is expected (slow rebuild, debugger attach, swap rollback), abort in-flight briefs first via `orchestrator abort --all` to avoid divergent reattach: a container that polls during the gap may emit trace events the new daemon's projector never consumed (the projector reads from `XRANGE - +` on start, so this is safe in theory, but live PR-merge actions taken in the gap cannot be rolled back).

### How to confirm the new daemon is live

```bash
tail -10 /tmp/agentry-orchestratord.log
```

- `orchestratord starting dashboard_port=7800`
- `connected to Redis`
- `boot: orphan auto/* branch sweep complete`
- `agent state store ready`
- `signing key loaded`

A subsequent dispatch will pick up the new daemon; watch for log lines that exercise the new code path (e.g. `ensure_target_extracted: cache_hit / extracted / failed` for any post-F1d behavior).

### Binary cache refresh (post-#589)

As of yg/agentry#589, the Rust role containers (coder-claude-agentry, coder-doc-claude-agentry, reviewer-mechanical-agentry) no longer `cargo install --git` cfdb-cli + graph-specs/application at spawn. Each role mounts the host-side cache directory `~/.local/share/agentry/cache/binaries/` read-only at `/host-binary-cache`, and the `extra_bootstrap` step copies the pre-built binaries to `/usr/local/bin/cfdb` and `/usr/local/bin/graph-specs` via `install -m 0755`. The mount is used only for the copy; the runtime binary in the container is a regular file, not a permanent bind-mount target.

Rev management moves out of the role JSONs and onto the operator's `~/.cargo/bin/` provisioning. When bumping cfdb or graph-specs, the operator workflow is:

```bash
cargo install --git https://github.com/yannickgranger/cfdb.git --rev <new-rev> --force --root ~/.local cfdb-cli
cargo install --git https://github.com/yannickgranger/graph-specs.git --rev <new-rev> --force --root ~/.local application
just refresh-binary-cache
```

`just refresh-binary-cache` copies `~/.cargo/bin/cfdb` and `~/.cargo/bin/graph-specs` into `~/.local/share/agentry/cache/binaries/`. The next container spawn picks up the refreshed binaries; no daemon restart, no role JSON edit. See yg/agentry#589 for the per-brief compile cost (~9-15 min) this avoids.

## Topology-only changes (no redeploy)

Some changes are pure topology JSON edits — adding a node, removing a node, changing fan-in policy, adding an operator-gate, renaming an edge, raising `max_retries`. These do NOT require `redeploy_required`. The runtime is a generic walker; topology data IS the methodology, and the daemon reads each brief's `(team, version)` topology at dispatch time.

### Operator workflow

1. Edit the topology JSON in `seed/topologies/<team>.json`. **Bump `version`** — topologies are `(name, version)`-keyed and the registry is strict (`orchestrator team register` rejects re-registration of an existing `(name, version)`).
2. Validate locally: `orchestrator team validate seed/topologies/<team>.json` — catches schema drift, unknown roles, malformed gate-config, and node-class typos without touching Redis.
3. Dispatch the change as a brief whose verbs include the JSON edit:
   ```
   UPDATE seed/topologies/<team>.json: bump version <N> → <N+1>
   UPDATE seed/topologies/<team>.json: <the topology change>
   ```
   `redeploy_required: []` — the daemon binary is unaffected.
4. After merge: `orchestrator team register seed/topologies/<team>.json` (NOT `captain redeploy`) — pushes the new `(name, version+1)` topology body to Redis atomically.
5. New briefs dispatched after the register step pin `topology.version: <N+1>` and execute against the new shape. Any in-flight brief pinned to `<N>` continues against the old shape — version pinning is the migration mechanism.

### Border case — binary change is needed

If the topology change requires a new `RunData` variant or a new `BriefEvent` variant (e.g. introducing a node-class whose runtime needs a new data carrier), that IS a binary change and MUST set `redeploy_required: ["daemon"]`. The cfdb fence `arch-ban-rundata-phase-names` prevents methodology-named additions; legitimate new `RunData` variants (data-shape-named, e.g. `WebhookGated { url, headers }`) are doctrinally rare but they do happen. When in doubt: if any verb in the brief edits a `.rs` file under `crates/orchestrator-runtime/` or `crates/orchestrator-types/`, set `redeploy_required: ["daemon"]`.

### Why this matters

The v2 finale (#397, council synthesis `council/v2-finale-fsm-collapse/synthesis.md`) collapsed the FSM's hardcoded phase enum into a generic topology walker precisely to make this no-redeploy path viable. Treating every topology shape change as a daemon-redeploy is the old (pre-#532) methodology-in-Rust pattern. Once a topology JSON edit lands and is registered, the dispatch path is the only thing left to update — no compile, no swap, no downtime.

## Spec authoring

Briefs that create or modify `specs/concepts/*.md` should start from a compliant skeleton emitted by `captain new-spec --concept <CamelCaseName> --target-repo <forge/repo>`. The skeleton enforces graph-specs equivalence: the H1 and the level-2 heading must be the same CamelCase token, matching a Rust type, function, or trait of that name in the target_repo's source tree. Level-4 headings (`####`) are local subsections and are not concepts; they are not subject to the equivalence check. Prose-style headings like `## Stage A — size catalog` will be rejected by graph-specs and by the coder self-review (this caused the G2 v1 wasted re-roll cited in #436).

## Captain phase briefs (doc-self-host-v0)

Captain phases — Study, Architecture, Tests-plan, QA report — are
document-producing briefs. They dispatch through the
`doc-self-host-v0` topology (added by #568) rather than
`agentry-self-host-v0`:

```
coder-doc-claude-agentry  →  reviewer-mechanical-doc-agentry  →  shipper-agentry  →  ci-watcher-agentry
```

Differences from the code-shipping `agentry-self-host-v0`:

- **No ac-verifier ensemble.** Captain artifacts are read by the
  downstream captain (and the human Commandant); the LLM verifier
  triad is not the right gate. Reading the merged artifact IS the
  gate.
- **No LLM reviewer (reviewer-claude-agentry).** Same reasoning.
- **One reviewer image.** `reviewer-mechanical-doc-agentry` was eliminated in favor of `reviewer-mechanical-agentry` (the fat reviewer used by `agentry-self-host-v0`). One reviewer image across all topologies means `bash scripts/arch-check.sh` is a doctrine invariant that runs uniformly for code and doc briefs. The coder side keeps the slim split: `coder-doc-claude-agentry` (debian:trixie-slim, no Rust toolchain) for doc work, `coder-claude-agentry` (rust:1.93) for code work. Coders author; they don't need the project's quality tooling.
- **`max_retries: 1`.** Doc briefs are intentional artifacts authored
  by a captain. Re-rolling a bad spec is a captain decision, not a
  daemon retry loop.

### Brief recipe — `kind: doc` against `doc-self-host-v0`

```json
{
  "id": "brf_captain_<phase>_<feature>",
  "project": null,
  "topology": { "name": "doc-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": <N or null>,
    "issue_title": "<captain phase title>",
    "issue_body": "CREATE <study|architecture|tests|qa>/<feature>.md:\n<deliverable description, verb-shaped per captain doctrine>",
    "acceptance": "bash scripts/arch-check.sh",
    "target_repo": "yg/<repo>",
    "base_branch": "develop",
    "pr_title": "<phase>: <feature> (Captain <Phase>)",
    "pr_body": "<full captain artifact description>"
  },
  "kind": "trivial-doc",
  "budget": { "max_wall_seconds": 600 },
  "escalation": "autonomous",
  "parent_brief": null,
  "submitted_by": "<captain-session-id>",
  "submitted_at": "<iso-8601>"
}
```

### Acceptance contract for doc briefs

The `doc-self-host-v0` reviewer runs on the fat `reviewer-mechanical-agentry` image (rust:1.93 with `cfdb` + `graph-specs` installed via `extra_bootstrap`), the same reviewer used by `agentry-self-host-v0`. The brief's `payload.acceptance` for captain phases is `bash scripts/arch-check.sh`, which exercises the cfdb + graph-specs gates uniformly across code and doc briefs. Practical patterns:

| Captain phase | Acceptance command |
|---|---|
| Study | `bash scripts/arch-check.sh` (often a no-op; doc lints) |
| Architecture | `bash scripts/arch-check.sh` (graph-specs + cfdb already pass; spec adds come WITH code in implementation slice PRs) |
| Tests-plan | `bash scripts/arch-check.sh` (the test code itself isn't in this PR; the plan is markdown) |
| QA | `bash scripts/arch-check.sh` |

The fat reviewer image (`reviewer-mechanical-agentry`) ships cargo, so the default fallback (`cargo test --workspace`) would technically run — but it adds no signal on a markdown-only PR. Captains MUST set `payload.acceptance` explicitly so `bash scripts/arch-check.sh` runs the cfdb + graph-specs invariants.

### Why kind:trivial-doc not kind:doc (yet)

`TaskShape::TrivialDoc` is the closest existing variant. A dedicated
`TaskShape::CaptainPhase` (or finer-grained `Study`, `Architecture`,
etc.) is a v0.3.0 concern — the type-level discrimination buys
intake validation that's not load-bearing for v0.2.0 captain
phases. Topology selection (`doc-self-host-v0`) already communicates
captain-phase intent to the daemon and operators.

### When NOT to use doc-self-host-v0

Implementation briefs (the slices Captain Implementation dispatches —
S1, S2, S3 in the glean v0.2.0 example) are CODE briefs. Use
`agentry-self-host-v0` for those. The captain pipeline alternates:
doc briefs for Study/Architecture/Tests-plan/QA via
`doc-self-host-v0`; code briefs for each implementation slice via
`agentry-self-host-v0`.

## Bootstrap briefs for greenfield projects

`captain new-brief --bootstrap` emits a Contract with three `Behavior` anchors instead of the default single `Cfdb { qname: "TODO::replace_with_real_qname" }` anchor. The daemon does NOT verify Behavior anchors at intake — they are pass-through, accepted as-authored without resolving against cfdb or graph-specs. This is the right choice for the first 1-3 briefs of any new `target_repo`, before the project has stable Rust types or `specs/concepts/*.md` files to anchor against: there is nothing for `Cfdb { qname }` or `SpecConcept { path, section }` to resolve to, so a Cfdb-TODO anchor would just be a placeholder waiting to be rewritten before dispatch. Three Behavior anchors give the captain a doctrine-aligned scaffold (test invariant, output invariant, structural invariant) that maps cleanly to the verifications a greenfield brief actually needs. As soon as the project has anchorable surface — concrete types, functions, or spec sections — replace `Behavior` with `Cfdb` or `SpecConcept` so the daemon can validate at intake. The canonical example of bootstrap-mode use is glean V0 (briefs G1-G7 dispatched against `yg/glean`), which used Behavior anchors throughout the bring-up phase before the project accumulated enough surface to switch to Cfdb anchors.
