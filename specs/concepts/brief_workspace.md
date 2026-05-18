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

When the brief's project (or payload) names a `repo_url` + `base_branch`,
the daemon allocates the workspace as a **git worktree** off a shared
bare clone at `<root>/.clones/<org>/<repo>/`, checked out on branch
`auto/<brief_id>`. Subsequent briefs against the same repo reuse the bare
clone, fetching only what is new. The worktree is removed on team-level
`Shipped`; the bare clone survives.

When no repo is named (probe roles: echo, naughty, speaker, etc.), the
workspace falls back to a plain empty scratch dir — preserving the legacy
semantics for teams that don't need git.

#### Cross-references

- `spawner.md` consumes `BriefWorkspace` as the optional
  `RunAgentCtx.workspace` field — the bind-mount source threaded into
  the container at spawn time.
- `registry.md` owns `WorkspaceMount` — the role-side declaration of
  whether a role needs a workspace mount. `BriefWorkspace` is the
  per-brief allocation; `WorkspaceMount` is the role-side request.
- `outcome.md` owns the verdict that `disposition_for(verdict_str)`
  consumes to derive `TerminationDisposition` at brief termination.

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
> - Orphan-branch sweep invariant — does the daemon clean up branches
>   left by failed briefs? Not yet confirmed in any spec.
>
> Deliberately empty in this PR. A follow-up archaeology + codification
> PR fills this section once the file:line cites exist.

_post-#666 split from `execution.md`_
