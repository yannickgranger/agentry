# Brief workspace

The bounded context that owns *the per-brief host filesystem
lifecycle* — allocation, bind-mount declaration, retention policy,
teardown disposition, and operator GC. Consumed by `spawner` (as a
bind-mount source for the container substrate, threaded through
`RunAgentCtx.workspace`) and by the operator-facing
`agentry-workspace` triage CLI binary.

Distinct from `spawner`, which owns the container substrate that
*uses* the workspace as a bind-mount source; from `registry`, which
owns the role-side declaration of *whether* a role needs a workspace
mount (via `WorkspaceMount`); and from `outcome`, whose verdict
drives the workspace's `TerminationDisposition` at brief termination.

## BriefWorkspace

The per-brief host scratch directory. Allocated by the daemon on the first
role in the team that declares a `WorkspaceMount`, shared across all
subsequent roles in the same brief, torn down on `shipped` /
`review-blocked*` verdicts and retained on every other terminal state for
audit. Gives roles a place to clone, edit, and commit that survives across
role boundaries.

Alongside the workspace dir (`host_path`), the daemon allocates a per-brief
recon scratch dir (`scratch_path`) as a deterministic sibling
(`<brief_id>.recon`), bound `:rw` into BOTH coder passes at the container
path `/recon`. The recon pass emits its `ReconDecision` there; the write
pass reads it. Being the same host dir across the two passes, the scratch
survives between recon and write. It shares the workspace's
`TerminationDisposition`: torn down only at brief terminal on `TearDown`,
preserved on non-ship for forensics. The `<brief_id>.recon` sibling is not a
standalone workspace — `scan_workspaces` skips it so the operator-facing
list/gc surface never treats it as an independent brief.

For a repo-backed brief the allocator also captures the clone's **git
identity** — its `GitWorkspace` (the `target_repo`, the tracked `branch`, and
the checked-out `sha`) — at clone time. `declared_source` maps that identity to
the workspace's **declared** source: a portable `VolumeSource::GitClone` for a
repo-backed clone, a podman-local `VolumeSource::HostBind` for a scratch
(probe-role) workspace that names no repo. The declared source is what the
daemon composition root hands across the executor port (carried on
`RoleSpec.workspace_source`) so a backend places it into the rendered workload
without re-resolving the repo; the *realised* host bind is re-derived
deterministically from the brief id by the backend. The path-only
reconstruction (`for_brief_in`) the backend uses for that re-derivation carries
no git identity — the declaration travels as dispatch intent, never read back
off disk.

#### Cross-references

- `spawner.md` consumes `BriefWorkspace` as the optional
  `RunAgentCtx.workspace` field — the bind-mount source threaded into
  the container at spawn time.
- `registry.md` owns `WorkspaceMount` — the role-side declaration of
  whether a role needs a workspace mount. `BriefWorkspace` is the
  per-brief allocation; `WorkspaceMount` is the role-side request.
- `outcome.md` owns the verdict that `disposition_for(verdict_str)`
  consumes to derive `TerminationDisposition` at brief termination.

## GitWorkspace

The git identity of a repo-backed brief workspace — the `target_repo` it was
cloned from, the `branch` it tracks (the brief's base branch), and the `sha` the
clone was checked out at (the worktree HEAD). A value object: immutable,
equality-by-value. Captured once by the allocator at clone time (on both the
fresh-clone and the worktree-reuse resume paths) and carried on `BriefWorkspace`
so the composition root can declare the workspace's source without re-running
repo resolution. Absent for a scratch (probe-role) workspace that names no repo.

It is the **declared** form of the workspace — what a cluster backend (Nomad /
k3s) would clone natively from the tuple, with no host path leaked.
`BriefWorkspace::declared_source` maps a present identity to a
`VolumeSource::GitClone`; an absent one to a podman-local `VolumeSource::HostBind`.

Distinct from `provisioning.md ## VolumeSource`'s `GitClone` variant:
`GitWorkspace` is *this* context's record of what a real `git clone` produced;
`VolumeSource::GitClone` is provisioning's declared volume source a backend
realises. `declared_source` is the one-way bridge from the former to the latter,
so the two are never a homonym split-brain. Distinct too from `target_repo.md`'s
resolution, which yields the `(repo_url, base_branch)` pair the allocator clones;
`GitWorkspace` records that pair alongside the resolved HEAD `sha`.

## TerminationDisposition

Two-state verdict-driven disposition for a brief workspace at termination:
`TearDown` (the brief shipped, or its diff lives in a forge PR via a
`review-blocked*` verdict) or `Preserve` (every other failure or unknown
verdict — workspace is kept on disk for forensics until an operator GCs it).
The pure `disposition_for(verdict_str)` function maps the verdict string to
a disposition; the daemon routes through `destroy_with_disposition` so the
two paths share one source of truth.

## WorkspaceEntry

One filesystem record produced by the `agentry-workspace` triage CLI when
walking the briefs root: brief id, host path, age, disk-usage byte count,
and an optional worktree branch hint. Operator-facing data only — the
runtime daemon does not consume it.

## GcTarget

One entry returned by a `gc_run` pass: a `WorkspaceEntry` plus a `removed`
flag indicating whether the dir was actually deleted (always false in
`--dry-run` mode). Lets the CLI report what was reclaimed in a single
structured pass.

When the brief's project (or payload) names a `repo_url` + `base_branch`,
the daemon allocates the workspace as a **git worktree** off a shared
bare clone at `<root>/.clones/<org>/<repo>/`, checked out on branch
`auto/<brief_id>`. Subsequent briefs against the same repo reuse the bare
clone, fetching only what is new. The worktree is removed on team-level
`Shipped`; the bare clone survives.

When no repo is named (probe roles: echo, naughty, speaker, etc.), the
workspace falls back to a plain empty scratch dir — preserving the legacy
semantics for teams that don't need git.

#### Operational invariants (not enforced by graph-specs)

> **Note (post-#666 council synthesis §7.2):** filesystem operational
> invariants need a separate archaeology pass before they can be
> codified here. Candidates surfaced by the council that warrant
> verification at file:line precision before landing as prose
> contracts:
>
> - Worktree allocation contract — bare-clone path shape, branch
>   naming (`auto/<brief_id>`), per-repo clone reuse semantics.
> - Retention TTL semantics — Shipped → TearDown, all other terminal
>   states → Preserve.
> - GC predicates — `gc_run` pass logic, `--dry-run` semantics,
>   age threshold (if any).
> - Teardown disposition rules — the full `disposition_for(verdict_str)`
>   verdict-to-disposition map.

- INV-brief_workspace-orphan-sweep-remote: **`sweep_orphan_branches`
  deletes orphan `auto/<brief_id>` branches BOTH from the local bare
  clone AND from the remote origin.** A branch is eligible for deletion
  iff its corresponding `<root>/briefs/<brief_id>` directory is absent
  on disk (workspace torn down = brief is terminal). The remote delete
  is best-effort via `git push origin --delete <branch>`; a failed
  remote delete is logged as `warn` and does NOT block the local sweep
  or panic the daemon. Protected base branches (`develop`, `main`,
  `master`) and non-`auto/*` branches are never remote-delete targets,
  enforced by the pure `remote_delete_target(branch)` predicate
  (`workspace.rs`). In-flight briefs whose workspace dir is still
  present on disk are left untouched.
  [enforced-by: `remote_delete_target` pure fn + `push_remote_delete`
  best-effort caller in `sweep_one_bare` (workspace.rs #1358);
  pinned by `sweep_deletes_remote_branch_for_terminal_brief_not_for_in_flight`
  in `tests/groups/substrate_role/workspace.rs`; retire-when: never]

- INV-brief_workspace-orphan-sweep-open-pr-guard: **A branch that
  heads an OPEN pull request is never an orphan, whatever the brief
  state.** Deleting such a branch closes the PR as a side effect —
  the sweep destroyed a shipped brief's reviewed, CI-green, mergeable
  work this way (PR #1953, 2026-06-12; #1956 D1). Before any remote
  delete, the sweep checks the forge for an open PR heading the
  candidate branch and skips the branch (local AND remote) when one
  exists. The guard is **fail-safe-on-unknown**: a failed, timed-out,
  or unparseable forge query means the open-PR status is UNKNOWN, and
  an unknown branch is NOT deleted — deferring a delete to a later
  boot costs nothing (the sweep re-runs every boot); a wrong delete
  destroys unrecoverable review state. The terminal-workspace-absent
  predicate above remains necessary but is no longer sufficient.
  [#1956 D1; the shipped-with-open-green-PR merge pass is D2, a
  separate concern this guard must not absorb; retire-when: never —
  "a branch heading an open PR is not garbage" is definitional]

- INV-brief_workspace-prior-attempt-reuse-is-local-read: **The prepared
  workspace clone carries every `refs/heads/*` of origin at allocation
  time as `origin/*` remote-tracking refs** (bare mirror refspec
  `+refs/heads/*:refs/heads/*`, refreshed on each allocation —
  `workspace.rs` `ensure_bare_clone`/`git_fetch_bare`). A brief that
  grants reuse of a prior-attempt `auto/` branch therefore grounds it as
  a **local read**: it names the sanctioned verbs (`rtk git show` /
  `rtk git diff` against `origin/auto/<prior_brief_id>`, per
  `allowed_tools.md` INV-allowed_tools-coder-allowlist-rtk-aligned) and
  MUST NOT instruct `git fetch` — network git is in no coder surface,
  and the fetch instruction sends the session down the
  self-grant → scope-violation → kill path (the B3b2 v2 death,
  `docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md` v2 section).
  Captain-side preflight (#1760): a brief citing a reusable ref is
  dispatch-valid only if that ref exists on origin at submit time; it is
  then guaranteed present in the prepared workspace.
  [enforced-by: prose-only today; preflight candidate — `orchestrator
  submit` ref-existence check (#1760); retire-when: the preflight lands]

> **Operator note:** the 90 existing orphan `auto/*` branches on the
> Gitea remote pre-dating this fix (#1358) are NOT cleaned up by this
> sweep (the sweep only runs on branches present in local bare clones,
> and those bare-clone refs were already absent). A one-time operator
> GC pass (`git ls-remote origin 'refs/heads/auto/*'` cross-checked
> against brief state in Redis, delete terminal ones) is required to
> drain the backlog. This is an operator-gated action; it is out of
> scope for the daemon sweep.

## WorkspaceRef

The reference handle for where a brief's workspace materializes. Discriminates Local (host bind-mount at PathBuf — the today path) from Remote (clone-on-demand against repo_url at branch_ref — the to-be path for #740 / #728 multi-host execution). Distinct from BriefWorkspace which is the runtime lifecycle state of a materialized workspace; WorkspaceRef is the address, BriefWorkspace is the residence.

_post-#666 split from `execution.md`_
