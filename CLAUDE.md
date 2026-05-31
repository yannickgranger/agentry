# Project rules for Claude on agentry

Project-local rules. Complements `~/.claude/CLAUDE.md` (global) and
`specs/dialect.md` (the graph-specs contract). Read before any work.

## Active roadmap — priority until drained

`docs/roadmap/current-the-agentry-way.md` is the active roadmap, ratified
2026-05-23, **rebaselined 2026-05-31 against the v1.0.0 release**.
Until every EPIC and slice cited in **P0 through P4** is closed (or
explicitly de-scoped via a follow-up roadmap), brief dispatch prioritises
issues from the roadmap's clusters over ad-hoc backlog grooming. Captain
does NOT start new direction-setting work outside the roadmap.

**Phase summary** (post-v1.0.0; see the roadmap for full citations + status):

- **P0 — Doctrine hardening — DONE.** Coder self-retry (`CoderSelfRetry` +
  `agent_contract.md ## CoderSelfRetry`) shipped; spec-cited verb rule
  binding in this file.
- **P1 — Foundation — mostly landed.** Executor-port foundation closed
  (#724/#725/#726/#727); memory substrate shipped (#474, minus M4 #922);
  drift-audit fences shipped (#897/#899); daemon decomposed (3,092→108 LOC).
  Remaining: multi-host #728/#740, #922, #908/#909, marker-promotion
  #1217/#1221.
- **P2 — Captain promotion — NOT STARTED (next frontier).** Composer role
  (#475), officer roster (#611), commandant promotion (#612), ops-dispatcher
  (#692 — Slice A dropped in reseed, needs rebuild; #948 fill).
- **P3 — Self-improvement loop — spine landed, crew pending.** Dreaming
  spine shipped (#599–#604/#631); diagnostic-crew members (#606-#610, #698,
  #702), triage UI (#927), rule bridge (#928) remain.
- **P4 — Spec-side maturation — partial.** Verb-coverage harvest #793 done;
  per-context audit-passes (#908/#909), homonym resolution remain.
- **P5 — Productization parity.** Ongoing, does NOT gate retirement.

**Exit condition:** P0-P4 fully drained. P5 is ongoing and does not
gate roadmap retirement. On exit, operator edits this section to point
at the next roadmap or marks it dormant.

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

**Greenfield target repos.** Use `captain new-brief --bootstrap`
(Behavior anchors instead of Cfdb) for a new `target_repo` lacking
stable cfdb / spec surface. Bootstrap is a brief shape, not a bypass.
See `docs/captain-doctrine.md:191-193`.

**When agentry itself is broken.** Root-cause from `orchestratord.log`
+ trace stream, file the defect issue, present to user. Recovery
edits require explicit per-incident approval naming the brief, the
symptom, and the file(s). Scoped to one incident; never generalised.

**Anti-rationalizations** (all drift):

- Testbed-repo exception — no such thing; cutoff is on the session.
- Small diff — direct authoring forbidden regardless of size.
- Briefs slow / hung — defect to diagnose, not a bypass.
- No fleet yet — that's what `--bootstrap` is for.

## HITL discipline

**One rule: the Captain calls the human ONLY on critical problems.**

A critical problem is exactly one of:

1. **Irreversible action on shared state is imminent** — force-push
   to a protected branch, delete prod data, send real-channel Slack /
   email, publish a release tag, destroy an in-flight brief, drop a
   database, rewrite public history. Confirm before, every time.
2. **Captain is genuinely stuck** — discovery / cfdb / spec / forge /
   trace surfaces exhausted AND the situation cannot reduce to a brief
   + doctrine ref. Report the blocker (issue number, doctrine
   ambiguity, missing surface), not "what should I do?".
3. **Instruction conflicts with safety or doctrine** — refuse and
   escalate. Rare; record verbatim.

Everything else — scope, taste, ambiguity resolvable by doctrine + 5
min of Captain work — **the Captain decides and proceeds.** Cost of a
wrong autonomous step is lower than the cost of a confirmation ping.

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
- **State redis and sccache redis are SEPARATE instances and stay
  separate.** State redis (`agentry-dev-redis`, host 6380, container
  `agentry-dev-redis:6379` on `agentry-net`) carries brief state and
  trace streams — `--appendonly yes`, `--maxmemory-policy noeviction`,
  durability matters. sccache redis (`agentry-sccache-redis`, host
  6382, container `agentry-sccache-redis:6379` on `agentry-net`) is
  a pure cache — `--appendonly no`, `--maxmemory-policy allkeys-lru`,
  durability does NOT matter. Sharing one instance is forbidden:
  sccache write volume would fill the state AOF and trip ENOSPC
  (the #1268 / #1270 failure mode); state durability writes would
  block under LRU pressure. The `container_redis_endpoint()` in
  spawner.rs (#1270) is the only injection point — change MUST
  keep the two endpoints distinct.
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

## Spec-first discipline (anti-split-brain)

**Before any "I think we need X" sentence** — whether in conversation,
in a brief, in an issue, in a council, or in an audit response — the
Captain MUST first complete spec-first discovery:

1. **Run `graph-specs check --specs specs/concepts/ --code .`** to
   confirm the spec ↔ code equivalence layer is clean (`0 violations`).
   A non-zero result means doctrine and code disagree; resolve before
   proposing anything.
2. **Grep `specs/concepts/`** for every keyword X names — type names,
   verb names, surface names. List every spec H1 and H2 that touches
   X's surface.
3. **Read each matching spec's H1 prose** to identify the **bounded
   context** that owns the concept. Two specs mentioning the same
   name does NOT mean split-brain — doctrine-correct bounded-context
   separation is invisible to code-only sweeps; the H1 + "Distinct
   from `<other>`" callouts make the boundary visible.
4. **Cite ownership in the proposal**: "X is owned by
   `<spec>.md ## <Concept>`; my proposal is REUSE / EXTEND / CREATE
   because [...]". No proposal without that line.

**CREATE is the rarest decision.** A new concept doc is justified only
when ALL of these hold:

- The spec-grep across 31+ files in `specs/concepts/` returned zero
  owners for the concept (cite the searches performed).
- The concept cannot be expressed by EXTENDING an existing spec
  without blurring its bounded context (cite the existing spec and
  why extension would blur).
- The PR body records the searches + the rationale verbatim.

**Spec-first is binding regardless of size.** A one-line proposal
needs the same evidence trail as a 100-line refactor — small additions
are how split-brains land.

**cfdb is the secondary index.** cfdb shows code shape (qnames,
types, fns); it cannot tell you whether two types are doctrine-distinct
or duplicated. Only `specs/concepts/` answers that. graph-specs + grep
first; cfdb verifies after.

**Audits are proposals.** A "zero split-brain" claim requires the same
evidence trail (graph-specs result, spec-grep listing, ownership
citations). Adversarial sub-agent verification encouraged; uncited
claims are provisional. For the verb-granularity extension of this
rule, see ## Brief discipline ### Spec-cited verbs.

## Brief discipline

### Intake fences — binding (2026-05-26)

Four invariants on every brief. A brief that violates any one MUST NOT
be dispatched. Until daemon-side fences land, the dispatching Captain
is the only barrier — comply unconditionally.

1. **`payload.acceptance_criteria` is mandatory.** Structured list of
   AC bullets (`Vec<String>`, non-empty). Free-form prose in
   `payload.acceptance` does NOT satisfy this; the precondition gate
   `requires_bundle_path: /acceptance_criteria` reads the structured
   field. A brief without it silently elides every `ac-verifier-*` role
   (issue #1000 path), routing what should be cheap-tier verification
   onto the only LLM reviewer that survives (`reviewer-claude-agentry`
   on Claude Max). That is wastage AND pillar regression.

2. **Verification fans out to the cheap-model tier.** Topology
   `agentry-self-host-v0` wires four ac-verifiers (claude / gemini /
   grok / mistral). The pillar is *delegate cheap work to cheap
   models* — verification by tier model is doctrine, not optional.
   Authoring a brief that bypasses or single-points this fan-out is
   forbidden.

3. **Silent elide is a bug, not a feature.** Today the daemon
   synthesizes `RoleDone(Shipped) — precondition unsatisfied, spawn
   elided` and verdicts the whole brief shipped. Captain learns
   nothing. The structural fix is daemon-side: a precondition failure
   caused by a malformed brief MUST verdict `rework_needed` with a
   structured Blocker, not Shipped. Filed as a forge issue — until it
   lands, Captain self-audits every brief's trace stream for
   `cause: precondition_unsatisfied` post-ship and treats any such
   event as a dispatch defect.

4. **Intake validates parameters or it is YOLO.** The daemon's intake
   does not today reject briefs that omit fields their topology's
   roles require. That permits malformed briefs to half-ship. Filed as
   a forge issue. Until it lands, Captain self-validates: every
   `requires_bundle_path X` precondition on any topology-declared role
   means `payload.X` MUST be present + non-null + non-empty at submit
   time.

Quote: *"i dont give a frak on technical details, complexity added,
or parameters that captain is too lazy to pass"* — 2026-05-26.

### Pre-dispatch checklist

Before dispatching any brief into `agentry-self-host-v0`:

1. Read the forge issue body.
2. Run Spec-first discipline (§above) end-to-end before drafting
   anchors.
3. Read the affected source files (not just the issue text).
4. Query cfdb for the affected symbols / call sites — **secondary
   index, after spec-grep**:
   ```bash
   cfdb extract --workspace <repo> --db /tmp/cfdb --keyspace agentry
   cfdb query --db /tmp/cfdb --keyspace agentry \
       'MATCH (i:Item) WHERE i.qname =~ ".*<symbol>.*" RETURN i.qname, i.kind'
   ```
5. If the spec from step 2 is missing or stale for what the brief
   would touch, the spec update goes in a precursor brief — or is
   folded into the brief scope.
6. Populate `payload.acceptance_criteria` (intake fence #1). Parse
   from the issue body's AC section if present; otherwise enumerate
   from the verbs. Empty list is not allowed.

Brief payload uses verbs:

```
CREATE | DELETE | REPLACE | UPDATE | MOVE  <crate>:<file>:<line>
```

Free-form "fix this issue" briefs are forbidden. Every transformation
is explicit and verifiable.

### Spec-cited verbs

Every verb in issue_body MUST cite the spec section that mandates it:
`(per <spec>.md ## <section>)`. A verb without a spec citation is
invented; invented verbs MUST NOT be dispatched.

**Homonym note:** this rule is about verb *authorization* (each verb
must trace to a spec mandate), not verb *completeness* (all declared
verbs must appear in the diff — that is enforced by the coder
pre-commit self-review and reviewer-claude's verb-completeness check).
Both rules apply; neither subsumes the other.

Cross-reference: ## Spec-first discipline is the concept-level rule;
this section is its verb-granularity extension.

#### Const introduction pattern

A `const` introduced into `bin/*.rs` whose only consumer is a
`#[cfg(test)] mod tests` block will be flagged dead by
`cargo clippy --all-targets -- -D dead_code` in the non-test
compilation pass. Brief verbs MUST specify one of:

- `#[allow(dead_code)]` on the const, with a doc-comment citing the
  future-consumer issue number, OR
- `#[cfg(test)] const ...` so the item only compiles for tests, OR
- an actual production caller introduced in the same brief.

A verb that introduces the const without one of these three resolutions
is a latent clippy blocker; the mechanical reviewer will reject it.
Cite RFC #897 §3 D2 as precedent. (per CLAUDE.md ## Brief discipline
### Spec-cited verbs)

#### Contract anchor pattern

Every brief contract assertion's `anchor.qname` MUST resolve to an
EXISTING cfdb Item at dispatch time. Anchoring on a qname the brief
CREATEs is invalid — the daemon intake rejects with
`cfdb has no Item with qname X`.

The correct pattern is to anchor on the existing parent or sibling the
brief modifies or extends:

- Adding a trait impl → anchor on the trait.
- Adding a fn to a module → anchor on a sibling fn or the module
  `pub const`.
- Adding a const → anchor on the enclosing crate/module existing
  surface.
- Adding a binary → anchor on the bin crate existing surface.

Cross-reference: anchor validation is the daemon intake gate; verbs
that create new qnames must anchor against existing items per
RFC #897 §3 D2. (per CLAUDE.md ## Brief discipline ### Spec-cited
verbs — sibling sub-section to #### Const introduction pattern)

**SpecConcept anchor — path is relative to `specs/concepts/`.** The
`path` field of a `SpecConcept` anchor is rooted at `specs/concepts/`,
not at the repo root. `path = "agent_contract.md"` is correct;
`path = "specs/agent_contract.md"` and `path = "specs/dialect.md"`
both fail at intake because the resolver joins `<workspace>/specs/concepts`
with the path and emits the malformed `<workspace>/specs/concepts/specs/...`.
Files outside `specs/concepts/` (e.g. `specs/dialect.md`) are not
anchorable as `SpecConcept` at all per `specs/dialect.md ## Registry
boundary`. See `specs/concepts/anchor_resolver.md ## ResolverContext`
for the resolver semantics.

**Anchor selection for scaffold-only PRs.** A PR that touches only
`scripts/`, `docs/`, or `.cfdb/queries/` — producing no new Rust pub
item — has no valid `SpecConcept` or `Cfdb` anchor at base commit. Use
a `Behavior` anchor verified by `behavior-anchor-verifier-agentry`:

```json
{
  "kind": "behavior",
  "tool": "cargo",
  "test_path": "crates/<adjacent-crate>/tests/<scaffold>_smoke.rs",
  "test_name": "<scaffold>_runs_clean"
}
```

The brief's CREATE verbs include the test file; the verifier runs
`cargo test --test <scaffold>_smoke` post-changes and asserts the
proof. This is the doctrine-correct pattern for `scripts/arch-check.sh`
extensions, `docs/audit/<context>.toml` writers, and `.cfdb/queries/*.cypher`
additions whose only verifiable surface is "the scaffold runs". The
greenfield bootstrap pattern (`docs/captain-doctrine.md:246`) is the
same shape applied at project bring-up; the scaffold-only PR pattern
applies it during steady-state. Cross-reference: the rejection of
brief `brf_019e589b-…` for issue #899 Slice A (intake-reject 2026-05-24
06:11Z; spec_concept anchored on `specs/dialect.md`) is the precedent.

#### Quality-sensitive brief verb-narrowing

For briefs targeting any file in the canonical quality-sensitive list,
verbs MUST pre-narrow the design surface across four dimensions:

1. **RETURN TYPES** — each new pub fn return type expresses ONLY the
   load-bearing semantics. No empty-default sentinel values; no
   `Option<T>` when a result enum is more honest; no compound types
   where a primitive carries the meaning.
2. **LOOP SEMANTICS** — every new loop declares its error-handling shape
   (`continue-on-error` vs `short-circuit` vs `partition-and-aggregate`).
   `?` inside a loop is forbidden unless the brief verb explicitly says
   "short-circuit on first probe failure is the intended behavior".
3. **REGEX ANCHORING** — every new regex includes its anchor verbatim in
   the brief. The brief author MUST consider what the regex would match in
   English prose, not just code identifiers.
4. **pub JUSTIFICATION** — every new `pub` item carries a one-line
   rationale (which downstream consumer needs the visibility).

**Canonical quality-sensitive list:**
- Captain CLI: `crates/orchestrator-runtime/src/bin/captain.rs`
- Daemon: `crates/orchestrator-runtime/src/daemon*.rs`
- Freshness: `crates/orchestrator-runtime/src/captain_freshness.rs`
- Reviewer composition:
  `crates/agentry-role-runtime/src/precommit_gate.rs` + `reviewer_*`
- Fence rules: `.cfdb/queries/`
- Infra adapters: `crates/orchestrator-infra/`,
  `crates/orchestrator-runtime/src/executor/`

Reviewer-claude will reject a verb in this list that lacks the above
narrowing per the three-strikes rule (## Brief failure-analysis
discipline). (per CLAUDE.md ## Brief discipline ### Spec-cited verbs —
sibling sub-section pattern established by #918 + #933.)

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
    "acceptance_criteria": [
      "<one AC bullet per line, taken from the issue body or distilled from the verbs>",
      "<second AC bullet>"
    ],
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

### Coders read code; they do not compile

STOP assuming the coder should compile. Briefs targeting agentry-
self MUST NOT include verbs that ask the coder to invoke cargo
(`cargo build`, `cargo test`, `cargo check`, `cargo clippy`). The
canonical discovery path is static: `rg` / `grep`, file reads,
cfdb queries via `ra-query`, spec lookup in `specs/concepts/`.

The coder leans on the compiler when it should be leaning on the
code. Asking the compiler means a fresh multi-GB `target/` tree
per brief, per role; that is what drove the 1.9T host workspace
leak (#1270). It also reinforces a feedback loop where the coder
treats `cargo check` as exploration instead of reading the source
or querying cfdb.

By doctrine the coder container is NOT provisioned with cargo or a
Rust toolchain. The role's `binaries` list omits them; the image
must not ship them either. Compilation belongs to the verifier tier
— `reviewer-mechanical-agentry` is the canonical case (rust:1.93
+ rustup) and runs cargo once per brief in its own ephemeral
container, against the proposed diff, and emits a verdict. The
coder writes code that verifier will accept.

A brief verb that asks the coder to "verify with cargo build", "run
cargo test to confirm", or "compile to check the type" is a
captain-authoring defect. Reviewer-mechanical will reject it.
Three such verbs in a single brief is a three-strikes failure per
## Brief failure-analysis discipline.

## Brief failure-analysis discipline

When a brief fails acceptance, the dispatching captain MUST perform
root-cause analysis (RC-B) before re-dispatch:

1. **Read the last finding entries in the brief's `state_log`:**
   ```bash
   redis-cli -p 6380 -a "$(cat ~/.config/agentry/redis.password)" \
       --no-auth-warning \
       XREVRANGE agentry:brief:<id>:state_log + - COUNT 6
   ```
2. **Compare to prior versions.** If v1 and v2 both failed on the
   same blocker file:line, the verb-tweak path is closed. The
   repeating blocker signals a structural truth — misread API,
   wrong target site, or a doctrine gap — not a wording problem.
   Diagnose the structural truth before touching the brief body.
3. **Re-dispatch is only valid when EITHER:**
   - The new verbs address a *different* failure surface than the
     prior version, OR
   - The brief author can cite the spec section that mandates the
     new approach (per ## Brief discipline ### Spec-cited verbs).
   A re-dispatch that targets the same file:line with rephrased
   verbs without satisfying one of these conditions is forbidden.
4. **Three consecutive failures on the same blocker → STOP.**
   Do NOT dispatch v4 without a doctrine update. Escalate to the
   operator with: the brief IDs, the shared blocker file:line, the
   `state_log` tail from each version, and the structural diagnosis.
   A doctrine update (CLAUDE.md or a spec file) is the required
   gate before any further attempt.

This rule closes the retry-side of the same failure family as the
const-dead_code pattern (see ### Const introduction pattern); three
v1/v2/v3 failures on an identical clippy error are a captain-authoring
discipline failure, not a coder failure.

## Redeploy after merge

Briefs touching the daemon binary, captain CLI, orchestrator CLI, or
any role-runner binary must set `redeploy_required` on the brief, and
the operator must run `just redeploy` after merge — the only sanctioned
redeploy path. `just redeploy` rebuilds the daemon and ALL role-runner
binaries atomically from one git HEAD, SHA-fences the fleet before going
live, and aborts without starting the daemon if any runner mismatches.
Do NOT invoke `captain redeploy` directly, per-runner
`just <name>-runner-binary` recipes, or any manual cargo install + daemon
kill+launch sequence — those bypass the SHA fence and produce the exact
split-brain `just redeploy` exists to prevent. See `docs/captain-doctrine.md`
for the source of truth on the protocol.

## Post-mortems go in the session save

If something goes wrong, the diagnosis + corrective measure goes in a
session save (`mcp__memory__save_state`), not a file in the repo. Repo
files describe how the system currently is and is used, not the
history of how it got here. `docs/PROPOSAL.md` is the one legacy
exception.
