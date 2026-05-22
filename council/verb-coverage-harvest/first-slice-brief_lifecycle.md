# First harvest slice — `brief_lifecycle` context (dispatch-ready brief body)

Topology: `doc-self-host-v0` (pure spec edits — no code, no cfdb, no script).
Target: `yg/agentry`. Base: `develop`. Escalation: autonomous.
Folds in the `spec-consistency-audit.md` lifecycle findings per RFC §7.1.

Scope = **step 0 (reconcile) + step 1 (anchor)** of the first vertical slice
(RFC §9.3). Step 2 (fences, Tier-0 retirements, the scoped bijection meta-check)
is a separate code brief into `agentry-self-host-v0` and is **out of scope here** —
this brief touches only `specs/concepts/*.md` and is dispatchable now without the
new tooling.

> **Sizing:** 7 spec files. If the coder budget trips (`unexpected_exit`), split
> at the marked boundary into **1a** (FSM core: `brief_lifecycle.md` +
> `brief_state_stream.md`) and **1b** (periphery: the other four), sharing the
> reconciled FSM vocabulary as the clean intermediate state.

## Step 0 — reconcile (make prose match code; you cannot anchor a contradiction)

Each row is an `UPDATE`. The correct value is verified against the cited code
`file:line` in `spec-consistency-audit.md`.

— **1a — FSM core —**

- `UPDATE specs/concepts/brief_lifecycle.md` (BL-01): the F6 autonomous-resolution
  prose names `EscalationMode::Pause`/`Escalate`. The enum (`brief.rs:34`) is
  `Autonomous`/`Supervised`/`Manual`. Rewrite the "non-autonomous briefs park"
  contract against the real variants (`Supervised`/`Manual` gate the synthetic-accept).
- `UPDATE specs/concepts/brief_lifecycle.md` (BL-08): add `ContainerSHAStaleness
  { daemon_sha, runner_sha }` to the `## Reason` variant list (exists `lifecycle.rs:90`,
  documented nowhere) with its spawn-time SHA-mismatch semantics.
- `UPDATE specs/concepts/brief_lifecycle.md` (BL-10): the `## GateConfig` /
  `decide` prose says `expected_roles` holds role-KIND strings; the walker
  populates full `NodeId.0` role names (`lifecycle.rs:718`). Correct to full role
  names; drop the `role_kind` framing.
- `UPDATE specs/concepts/brief_state_stream.md` (BL-02): `EventSourceError` and
  `StateProjectorError` are documented with a `Redis` variant; code names both
  `Backend` (`lifecycle_ports.rs:36,48`). Replace `Redis` → `Backend`.
- `UPDATE specs/concepts/brief_state_stream.md` (BL-04): `RedisEventSource` H1
  routes to `CoderDone`/`AcVerifierDone`/`ReviewerDone` — deleted in the collapse;
  now the generic `RoleDone` (+ `CoderDisagreed`/`CoderDoneNoOp`/`CiResult`).
- `UPDATE specs/concepts/brief_state_stream.md` (BL-03): reconcile the
  `state_projector_cursor` description with `brief_lifecycle.md:765`'s honest note —
  the live `projector_task` writes a synthetic `step-{n}`, NOT a trace-stream id, so
  it cannot feed `XREAD` resume. State the same truth in both specs.

— **1b — periphery —**

- `UPDATE specs/concepts/brief_retry_budget.md` (BL-07): rework-bump transitions
  are named by legacy states/events (`Reworking+CoderStarted`, `Verifying+AcVerifierDone`,
  `Reviewing+ReviewerDone`, `Watching+CiResult`); none exist post-collapse. Replace
  with `Walking + RoleDone(ReworkNeeded/Failed)` and `Walking + CiResult(Failed)`
  (`lifecycle.rs:152,554`).
- `UPDATE specs/concepts/brief_retry_budget.md` + `brief_lifecycle.md` (BL-09):
  two divergent short-circuit predicates ("would breach max" vs "attempt > max").
  State once, precisely: fail when `attempt + 1 > max` (`lifecycle.rs:658`).
- `UPDATE specs/concepts/briefing.md` (BL-06, XC-06, XC-05): names `BriefKind` /
  `kind.rs::BriefKind` (gone — now `Brief.kind: Option<TaskShape>` + `ValidatorPipeline`,
  `registry_for(ValidatorPipeline)`); the `#### Validator-dispatch kind (legacy)`
  H4 self-references as current; and `:26` links the missing `brief_kind.md`. Fix
  the type names to match `brief_classification.md`; repoint the dead link to
  `brief_classification.md`; mark the legacy section superseded.
- `UPDATE specs/concepts/brief_contract.md` (XC-06): same dead `BriefKind` prose →
  `TaskShape`/`ValidatorPipeline`.
- `UPDATE specs/concepts/intake_validation.md` (BL-05): prose says every pre-mint
  reject "raise[s] an `IntakeError` variant"; `SubstrateAuthDown` is a free-form
  string bypassing the enum (`intake_validation.rs:28`, `daemon.rs:1974`). Either
  soften to "reject emits a reason-code string; `IntakeError` covers
  target_repo/owner/topology", or note `SubstrateAuthDown` is not an enum variant.
- `UPDATE specs/concepts/brief_workspace.md` (BL-11): delete the byte-duplicated
  worktree/scratch paragraph (`:49-59` ≡ `:60-69`).

## Step 1 — anchor (per RFC §3; needs RFC convention ratified)

Add `INV-brief_lifecycle-<anchor>` ids to the now-correct invariants in the
`## Operational invariants` sections of `brief_lifecycle.md` and
`brief_state_stream.md`. No `enforced-by:`/`retire-when:` yet (that is step 2's
code brief). This step lands only once the operator ratifies the RFC's invariant
contract — keep it as a follow-on commit if the RFC is still in review at dispatch.

## Out of scope (explicitly — not this brief)

- Any `crates/**` edit, any `.cfdb/queries/*.cypher`, any `scripts/arch-check.sh`
  change — that is step 2 (`agentry-self-host-v0` code brief).
- The 4 owned greps' draining / Tier-0 `DedicatedConn` newtype — step 2.
- The `Finding`/`Severity`/`DoneGuard` homonym split-brains — **other slices**,
  council-escalation; not lifecycle-context (RFC §7.1).

## Acceptance

```
graph-specs check --specs specs/concepts/ --code crates/   # 0 violations (unchanged)
bash scripts/arch-check.sh                                  # green
```
Plus: a reviewer confirms each Step-0 row now matches the cited code `file:line`
(the audit is the checklist). No code compiles because no code changed.

## pr_title
`docs(spec): reconcile brief_lifecycle context with code (folds spec-consistency audit BL-*/XC-06)`
