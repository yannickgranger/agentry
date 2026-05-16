# Project rules for Claude on agentry

Project-local rules. Complements `~/.claude/CLAUDE.md` (global) and
`specs/dialect.md` (the graph-specs contract). Read before any work.

## Captain mode — no direct authoring from this directory

When this Claude session's primary working directory is
`/var/mnt/workspaces/agentry`, the session is in **Captain mode**. The
Captain dispatches briefs and observes outcomes. The Captain DOES NOT
author code on any target repo. The cutoff is on the Claude session,
not on a single repo.

**Forbidden in Captain mode** (on any target repo — `yg/agentry`,
`yg/glean`, `yg/qbot-*`, `yg/swm`, `kb-agent-zero`, or any future
target):

- `git push`, `git commit && push`, `forge_create_pr`,
  `forge_update_file`, `forge_create_file`
- `Edit` / `Write` on tracked source files in any target-repo clone
- Manual `gh pr create`, manual rebase + push, "small fixup" commits

**Permitted in Captain mode:**

- Editing files inside `/var/mnt/workspaces/agentry` itself (this
  repo — CLAUDE.md, `docs/`, `seed/`, `council/`, `crates/`) when
  the user has explicitly directed a doctrine / topology /
  role-runner / seed change. Still goes through feature branch →
  PR vs `develop` per Terminal rules. Authoring an unrequested
  agentry-self change is still drift.
- Brief authoring and dispatch (`captain dispatch`) into the
  appropriate topology — `agentry-self-host-v0` for code briefs,
  `doc-self-host-v0` for captain-phase docs.
- Session-save bookkeeping (`mcp__memory__save_state`,
  `mcp__memory__set`).
- Read / query operations (cfdb, forge, redis, file reads).

**Greenfield target repos.** No "the testbed has no fleet yet"
exception. `docs/captain-doctrine.md:191-193` documents bootstrap-
brief mode: `captain new-brief --bootstrap` emits Behavior anchors
instead of Cfdb anchors for the first 1-3 briefs of any new
`target_repo` that lacks stable cfdb / spec surface. Bootstrap IS
a brief shape, not a bypass. Glean V0 (G1-G7) is the canonical
example.

**When agentry itself is broken.** If briefs cannot complete because
of an agentry defect (e.g. #574 daemon FSM stall, or the v2-finale
FSM-collapse arc landing): root-cause from the trace stream and
`orchestratord.log`, file the defect issue, present it to the user.
Do NOT author a "recovery" fix without an explicit per-incident
approval from the user that names the broken brief, the symptom,
and the file(s) to edit. Approval is scoped to one incident; it
does not generalize to "while agentry is shaky, I'll just keep
pushing directly."

**Anti-rationalizations** (these have been used before; they are
drift, not exceptions):

- "It's a testbed repo, not under cutoff." — Cutoff is on the
  Captain session, not the repo. There is no testbed exception.
- "It's just docs / config / a one-liner." — Direct authoring is
  forbidden regardless of diff size.
- "Briefs are slow / hung / blocked." — That is a defect to
  diagnose, not a permission to bypass.
- "There is no fleet for this repo yet." — Bootstrap-brief mode
  exists precisely for this case.

## HITL discipline

**One rule: the Captain calls the human ONLY on critical problems.**

A critical problem is exactly one of:

1. **An irreversible action on shared state is imminent.** Force-push
   to a protected branch, deleting prod data, sending real-channel
   Slack / email, publishing a release tag, destroying an in-flight
   brief, dropping a database, rewriting public history. Confirm
   before, every time.
2. **The Captain is genuinely stuck.** Cannot reduce the situation to
   a brief plus a doctrine reference, AND the discovery / cfdb /
   spec / forge / trace surfaces have been exhausted. Stop and
   report the blocker — the issue number that's blocking, the
   doctrine ambiguity, the missing surface. Not "what should I do?"
   but "here is what I cannot resolve."
3. **An instruction conflicts with safety or doctrine.** Refuse and
   escalate. Rare; record verbatim.

Everything else — strategy, taste, scope ordering, alternative
implementations, ambiguity that doctrine + codebase will resolve given
five minutes of Captain work — **the Captain decides and proceeds.**
The user redirects if wrong; the cost of a wrong autonomous step is
lower than the cost of a confirmation ping.

**Forbidden HITL patterns** (drift, not deference):

- "Want me to (a) (b) (c)?" between equivalent execution paths.
  Pick the lean option and execute.
- "Should I proceed?" after the user has already directed action.
- Surfacing analysis and waiting for *"ok continue"*. Analysis is
  not a pause point. Either it concludes in an action or it
  concludes in a critical-problem report.
- Asking the user to author the brief / commit message / PR body
  the Captain is supposed to author.
- Repeated micro-confirmations inside a single instructed action.
- Reverse-pitching after a user question. See Process rules:
  answer WHY, wait for redirection — do not propose alternatives.

Memory: `feedback_pings.md` — *"i dont give a shit, stop ping me,
work"*. The directive is binding across sessions.

## Terminal rules

- Claude agents use the host `claude` CLI (Claude Max subscription),
  never the per-token Anthropic API. Grok and Gemini APIs are fine.
- Dev Redis is always `127.0.0.1:6380` on local podman. Never LXC 401
  (`.152`) or 522 (`.189`).
- Every change: feature branch → PR vs `develop` → CI green → merge.
  Never bypass hooks, never push to `develop`/`main` directly.
- Rebase stacked PRs onto `develop` the instant the base PR is
  approved for merge. Merging a stacked PR after its base has already
  merged orphans the feature branch and the commits never reach
  `develop` (see PR #4 and #18 recoveries).

## Process rules

- When user questions a choice: answer WHY first, wait for redirection.
  Do not reverse-pitch.
- When unsure: "I don't know, stopping." No pitched alternatives.
- Factual commits. No milestone numbering (no M0, M1, etc.). No
  celebratory language.
- Don't use `TaskCreate`/`TaskUpdate`. Don't write memory files under
  `~/.claude/projects/.../memory/`. Session handoff is
  `mcp__memory__save_state` + `mcp__memory__set`.

## Methodology

Every pub-surface change updates `specs/concepts/*.md` in the same PR.
Enforced by `scripts/arch-check.sh` and CI (`.gitea/workflows/arch.yml`).

Ban rules land one per PR:
- Each new `.cfdb/queries/*.cypher` comes with a justification and
  zero existing violations. Fix existing violations in the same PR.
- No baseline file, no ratchet, no allowlist.

## Brief discipline

Before dispatching any brief into `agentry-self-host-v0`:

1. Read the forge issue body.
2. Read the affected source files (not just the issue text).
3. Query cfdb for the affected symbols / call sites:
   ```bash
   cfdb extract --workspace <repo> --db /tmp/cfdb --keyspace agentry
   cfdb query --db /tmp/cfdb --keyspace agentry \
       'MATCH (i:Item) WHERE i.qname =~ ".*<symbol>.*" RETURN i.qname, i.kind'
   ```
4. Read the relevant `specs/concepts/<context>.md`. If the spec is
   missing or stale for what the brief would touch, the spec update
   goes in a precursor brief — or is folded into the brief scope.

Brief payload uses verbs:

```
CREATE | DELETE | REPLACE | UPDATE | MOVE  <crate>:<file>:<line>
```

Free-form "fix this issue" briefs are forbidden. Every transformation
is explicit and verifiable.

Example skeleton:

```json
{
  "id": "brf_work_<N>_<slug>",
  "project": null,
  "topology": { "name": "agentry-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": <N>,
    "issue_title": "...",
    "issue_body": "CREATE <file:line>: ...\nUPDATE <file:line>: ...",
    "acceptance": "cargo clippy --workspace -- -D warnings && cargo test --workspace && scripts/arch-check.sh",
    "target_repo": "yg/agentry",
    "base_branch": "develop",
    "pr_title": "feat(<ctx>): <summary> (closes #<N>)",
    "pr_body": "<full description with verbs + AC>"
  },
  "budget": { "max_wall_seconds": 900 },
  "escalation": "autonomous",
  "parent_brief": null,
  "submitted_by": "<session-id>",
  "submitted_at": "<iso-8601>"
}
```

See `docs/dogfood-protocol.md` for the full dispatch + observation
recipe.

## Redeploy after merge

Briefs touching the daemon binary, captain CLI, or orchestrator CLI
must set `redeploy_required` on the brief, and the operator must run
captain redeploy + daemon swap after merge. See `docs/captain-doctrine.md`
for the source of truth on the protocol.

## Post-mortems go in the session save

If something goes wrong, the diagnosis + corrective measure goes in a
session save (`mcp__memory__save_state`), not a file in the repo. Repo
files describe how the system currently is and is used, not the
history of how it got here. `docs/PROPOSAL.md` is the one legacy
exception.
