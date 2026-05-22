# Captain doctrine — operator protocols beyond brief dispatch

This document is the companion to `docs/dogfood-protocol.md`. That doc covers brief authoring, dispatch, and observation; this one covers what the captain (human or AI) does AFTER a brief merges, when the merged code requires action beyond the substrate's automatic reach. The first concrete protocol covered is redeploy.

## Redeploy protocol

Some briefs change code that the running substrate executes — the daemon binary, captain CLI, orchestrator CLI, or role-runner binaries. Merging the PR puts the new code on develop, but the running processes keep executing whatever they were compiled with. Until the operator runs the redeploy step, the new behavior is dormant.

### Canonical redeploy: `just redeploy`

`just redeploy` is the canonical atomic full-fleet redeploy. From one `git HEAD` it rebuilds the daemon and ALL role-runner binaries (`cargo install --path crates/agentry-role-runtime --bins`, so no runner is silently skipped), asserts every installed `~/.local/bin/*-runner`'s `--version` SHA equals `git HEAD` before going live, and starts the daemon last (via `just dev-up`, whose `build` dep compiles the daemon from the same tree). If any runner's SHA differs, it aborts without starting the daemon.

It supersedes the manual rebuild-then-swap steps below and the unreliable `scripts/captain-redeploy.sh` (which installed only 2 of the 14 runners). Because the fleet is proven uniform before the daemon goes live, `just redeploy` is what prevents the `ContainerSHAStaleness` brick after a daemon code change — the daemon's BuildProvenance marker can no longer advance ahead of stale runner binaries whose `--version` SHA would fail the freshness fence at spawn.

### When a brief MUST set redeploy_required

Set the `Brief.redeploy_required` field whenever the verbs touch one of three trees, mapped to the three RedeployTarget enum variants.

| Path | Target |
| --- | --- |
| `crates/orchestrator-runtime/src/daemon.rs` or any module the daemon depends on | `Daemon` |
| `crates/orchestrator-runtime/src/bin/orchestrator.rs` or any module it depends on | `OrchestratorCli` |
| `crates/orchestrator-runtime/src/bin/captain.rs` or any module it depends on | `CaptainCli` |

When set, the shipper appends a `## Redeploy required` block to the merged PR body listing the targets in kebab-case, with a one-line `captain redeploy` instruction. This was implemented by F8c-a / PR #452.

Role-runner binaries (shipper-runner, ci-watcher-runner, coder-claude-runner, reviewer-claude-runner, reviewer-mechanical-runner, ac-verifier-runner, pr-rebaser-runner, verifier-dol-runner) are NOT yet modeled by RedeployTarget; briefs touching `crates/agentry-role-runtime/**` need an out-of-band operator note in the PR body until F8d ships.

### How the operator redeploys

```bash
cd /var/mnt/workspaces/agentry
git -c http.sslVerify=false pull origin develop
captain redeploy --target <one of: daemon, orchestrator-cli, captain-cli, all>
```

The subcommand runs `cargo build --release` for the listed binaries into `target/release/`. For CLI targets the new binary is live the moment the build finishes; for the `daemon` target an additional swap step is required because the running orchestratord process must be replaced.

**Boot-time reattach.** When the new daemon starts, `daemon_resume::resume_orphans()` (`crates/orchestrator-runtime/src/daemon_resume.rs:62-197`) scans `agentry:brief:*:state` for non-terminal `Walking{...}` briefs and re-spawns the per-brief `projector_task` for each one. Containers that were alive through the swap reattach via `container_alive(agent_id)`; their trace events resume being consumed by the freshly-spawned projector. Containers that died during the swap (`container_alive` returns false) transition to `Failed { reason: DaemonRestartedDuringExecution }` per `daemon_resume.rs:138-146`. **The swap is not free of in-flight loss** — the role chain's outer loop (`handle_brief`'s spawn-the-next-role logic) is in-process state that does NOT reattach; reattached briefs complete their current role but require the post-#574 fix to advance to the next role without operator action.

```bash
PID=$(pgrep -f release/orchestratord)
cp /proc/$PID/environ /dev/shm/agentry.env
chmod 600 /dev/shm/agentry.env
kill $PID
until ! kill -0 $PID 2>/dev/null; do sleep 1; done
nohup bash -c '
    while IFS= read -r -d "" kv; do
        export "$kv"
    done < /dev/shm/agentry.env
    exec /var/mnt/workspaces/agentry/target/release/orchestratord
' >/tmp/agentry-orchestratord.log 2>&1 &
shred -u /dev/shm/agentry.env || rm -f /dev/shm/agentry.env
```

**Ordering constraint.** The new daemon must finish booting and complete its `resume_orphans` scan before any in-flight container's polling window elapses — typically 15 seconds (the `POLL_SLEEP_SECS` constant at `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs:54`). If a longer outage is expected (slow rebuild, debugger attach, swap rollback), abort in-flight briefs first via `orchestrator abort --all` to avoid divergent reattach: a container that polls during the gap may emit trace events the new daemon's projector never consumed (the projector reads from `XRANGE - +` on start, so this is safe in theory, but live PR-merge actions taken in the gap cannot be rolled back).

Secrets must NEVER be put on the command line; the env-from-/proc + bash-subshell-export pattern is mandatory, not optional.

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

### Role-runner binaries (until F8d)

For briefs that touch `crates/agentry-role-runtime/**`, the operator additionally must rebuild and install the affected runner.

```bash
cargo build --release -p agentry-role-runtime --bin <runner-name>
install -m 0755 target/release/<runner-name> ~/.local/bin/<runner-name>
```

The bind-mount in the role's JSON config (source: `${HOME}/.local/bin/<runner-name>`) means the next container spawn picks up the new binary; no daemon restart needed. This step is operator-mediated outside the modeled redeploy_required field; F8d will extend RedeployTarget and captain redeploy to cover role runners.

### captain-redeploy.sh hardening (post-#822)

Three additions are in `scripts/captain-redeploy.sh` as of the #822 activation hardening pass:

#### (a) sccache bypass

`captain-redeploy.sh` sets `export RUSTC_WRAPPER=` (empty) immediately after the file/workspace pre-flight and before the first `cargo` invocation. This disables sccache for both the daemon build (`cargo build --release`) and the child `captain redeploy --target runners` invocation (env is inherited).

**Why:** The host `~/.cargo/config.toml` typically points `rustc-wrapper` at a cross-team `sccache` redis backend (`redis://127.0.0.1:6382`). Agentry's canonical sccache (`agentry-sccache-redis`) is container-network-scoped — it is brought up by `just agentry-net-up` and is not reachable from the host. A redeploy that runs during a cross-team backend outage (or before `agentry-net-up` was called) would stall or fail on the `rustc-wrapper` invocation. Unsetting the wrapper makes the redeploy resilient regardless of which sccache backend is healthy on the host at the time.

#### (b) CLAUDE_CODE_OAUTH_TOKEN pre-relaunch guard

After sourcing `~/.config/agentry/api-keys.env` via `set -a / set +a` and before the `nohup env` launch, `captain-redeploy.sh` checks whether `CLAUDE_CODE_OAUTH_TOKEN` is set in the environment. If it is unset or empty a loud multi-line WARNING is printed to stderr identifying the affected roles and pointing to the required file. The script does **not** hard-abort — some deployments run no Claude roles.

**Why:** The relaunched daemon inherits its env from the relaunch shell, which sources `api-keys.env`. If `CLAUDE_CODE_OAUTH_TOKEN` is absent from that file, every Claude-backed role (`coder`, `reviewer`, `ac-verifier-claude`, `archaeologist`, `planner`) will fail with "Not logged in" at spawn time — a silent, fleet-wide auth break. The guard turns this into a visible, operator-actionable pre-flight warning instead.

`~/.config/agentry/api-keys.env` is the canonical source of the daemon's provider and auth secrets. It **must** contain at minimum:

- `CLAUDE_CODE_OAUTH_TOKEN` — required for all Claude-backed roles
- `XAI_API_KEY` — required for Grok-backed roles
- `GEMINI_API_KEY` — required for Gemini-backed roles
- `MISTRAL_API_KEY` — required for Mistral-backed roles (e.g. `ac-verifier-mistral-agentry` added by #822)

`captain-redeploy.sh` sources this file via `set -a` so every key propagates into the daemon's env and through to spawned containers.

#### (c) orchestrator seed step after the swap

After `echo "==> daemon swapped: $OLDPID → $NEWPID"` and before the runner-install block, `captain-redeploy.sh` runs:

```bash
AGENTRY_REDIS__URL="redis://:${PW}@127.0.0.1:${REDIS_PORT}" \
    "$WORKSPACE/target/release/orchestrator" seed "$WORKSPACE"
```

**Why:** The role/topology catalog persists in Redis and is **not** re-seeded on daemon restart. A brief that adds a new `seed/roles/*.json` (e.g. `ac-verifier-mistral-agentry` in #822) is invisible to the running system until `orchestrator seed` is executed — the new role definition never reaches Redis, so dispatch attempts for that role silently fail. Running `orchestrator seed "$WORKSPACE"` immediately after the swap ensures any newly merged seed files are registered in the same ceremony. The operation is idempotent (first-writer-wins: existing entries are skipped), so it is safe to run unconditionally on every redeploy.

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
