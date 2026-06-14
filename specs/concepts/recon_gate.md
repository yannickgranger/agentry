# Recon gate

The bounded context that owns *the coder recon decision artifact* —
read-and-reuse-before-scaffolding. When the coder runs under the two-pass
recon lifecycle, the first (read-only) pass must PROVE it read the workspace
before the second (write) pass is allowed to scaffold anything. The proof is
a decision artifact emitted to `/recon/decision.json` (host path
`brief_workspace.md ## BriefWorkspace`'s `scratch_path`); between the two
passes `LocalPodmanExecutor::dispatch` runs a presence / non-empty gate over
it, and unlocks the write pass ONLY when the artifact exists, parses, and
carries at least one citation. No citation → recon incomplete → write pass
blocked, surfaced as a terminal rework outcome (a Blocker), never a silent
ship.

This doc owns the DECISION ARTIFACT — the typed proof, the write-pass gate's
presence / non-empty contract, AND the verifier-tier citation-resolution
check. Distinct from `brief_lifecycle.md` and `spawner.md`, which OWN the
lifecycle mechanics: `spawner.md ## PodmanSpawner` owns the per-pass `:ro` /
`:rw` mount + `suppress_fsm_events` wiring, and `brief_lifecycle.md` owns the
FSM that records the coder's `CoderStarted` + terminal `RoleDone`. The recon
gate does not own when the passes run or how the FSM transitions — it owns
only the artifact those passes exchange and the read-before-write claim that
artifact substantiates.

#### The two-gate split

The recon gate is enforced in TWO places, at two tiers:

1. **Write-pass gate (presence / non-empty).** Between the recon and write
   passes, `LocalPodmanExecutor::dispatch` checks the decision EXISTS,
   parses, and carries at least one citation. This proves a decision was
   produced; it cannot prove the citations are honest.

2. **Verifier-tier resolution check (machine-checkable honesty).** The
   mechanical reviewer reads the decision back from `/recon/decision.json`
   and checks that EVERY citation's span RESOLVES to real source in the
   read-only `/workspace` mount — the file is present and readable, the
   span is well-formed, and the span does not run past the end of the
   file. A citation whose file is missing, whose span is inverted / zero,
   or whose `line_end` exceeds the file length is an UNRESOLVED claim. The
   recon pass cannot fabricate a citation: the span must exist in the code
   it claims to have read. Any unresolved citation reworks the brief — it
   is never shipped. The reviewer reports the FULL set of unresolved
   citations (partition-and-aggregate) so the coder fixes them in one
   rework cycle.

A two-pass brief boots twice per attempt — the cheap, toolchain-free
read-only recon boot plus the write boot — and reworks always re-enter
recon, so every attempt is again two boots. The wall-clock reaper's
daemon-level fallback budget is sized for that: the interim raise-default
ceiling (`DEFAULT_WALL_CLOCK_SECONDS`, 2400s = the single-boot 1800s plus
headroom for the extra cheap recon boot) absorbs the second boot so a
healthy two-pass lifecycle is not reaped for it. The ceiling is
per-attempt, not cumulative, because the FSM re-stamps each attempt's
clock. The production target is a phase-tagged per-pass permit minted in
`mint_permit` (`permits.md ## WorkPermit`'s `max wall seconds`), each
pass sized independently from a dogfood recon-boot measurement; the
raise-default is the interim until that lands.

#### The rework papertrail (#1737)

A rework attempt re-enters recon (above) — and on a rework attempt the
recon pass carries TWO extra inputs and emits ONE extra artifact. Inputs:
the `PriorFinding` set (`runner.md ## PriorFinding`) and the prior round's
`ReworkDecision` artifact content (absent on the first rework round). Output: a
`ReworkDecision` (see `## ReworkDecision` below) — one entry per finding, each carrying
either a span-cited **root cause + divergence declaration** (what this
round changes versus the prior path; a symptom restatement is not a root
cause) or a typed **conflict** (the finding cannot be resolved without
violating a brief boundary or a governing spec clause, both cited).

Enforcement REUSEs the two-gate split verbatim:

1. **Write-pass gate:** on a rework attempt the write pass additionally
   requires the `ReworkDecision` to exist, parse, and address every
   `PriorFinding`. Missing or incomplete → write pass blocked, the same
   surface as the citation gate.
2. **Verifier-tier honesty check:** root-cause citations must resolve like
   any `Citation`; a **divergence equivalent to the prior round's** is a
   Blocker — the mechanical identity backstop: the same finding (rule +
   symbol) surviving a full round with an unchanged declared approach
   parks the brief rather than spawning round N+1.

A **conflict** entry never re-attempts: it routes through the existing
`CoderDisagreed → operator_decision` park (`brief_lifecycle.md`),
budget-neutral, with the papertrail as the park payload — extending that
park's source set from the pre-commit self-review to the rework phase.

The load-bearing premise is the fresh-session fact: a rework coder is a
newborn with no memory of the prior round, so recurrence detection must be
an in-context diff of two artifacts on the wire, never a recollection.
Evidence: `docs/rca/brf_work_1728_mission_gatherer.md` — two rounds burned
on an identical fence blocker whose fix the brief's own boundary forbade;
with the papertrail, round 1 diagnoses the conflict and parks.

**Round freshness mechanism:** the runner reads the prior-round
`ReworkDecision` content from `REWORK_DECISION_FILENAME` BEFORE calling the
recon LLM, then DELETES the file. The LLM (prompted with the prior content)
writes a fresh artifact. The gate reads the freshly written file; if the
LLM failed to write one, the file is absent and the gate blocks. A stale
prior-round artifact cannot unlock the gate because the runner's deletion
removes it before the LLM runs.

#### Engagement rules — use the provided tools or escalate; never guess (#1954)

The coder's discovery contract, stated as engagement rules the coder prompt
carries CRYSTAL CLEAR and the daemon enforces:

- **Every API / type / signature question is answered by the provided query
  surfaces** — the ra-query MCP tools (hover, pub_surface, traits, callers),
  cfdb, graph-specs, and workspace reads. These surfaces resolve the full
  crate graph including third-party dependency types; "the source is not in
  the tree" is never a reason to guess.
- **A question the provided surfaces cannot answer is an `infra_blocker`
  escalation** (`agent_contract.md ## EventKind`, budget-neutral per
  `brief_retry_budget.md INV-InfraBlockerNoBump`) — the impediment is
  environmental (tool down, surface missing for the repo), not a licence
  to improvise.
- **Submitting API guesses for the verifier tier to compile is a TERMINAL
  FAILURE** — the compile-oracle footprint. The toolchain was removed from
  the coder container precisely to starve compile-driven discovery; routing
  the same behavior through reviewer-mechanical's compiler re-creates it at
  ~10 minutes per type error (scar: brf_raquery_48_http_reload_v1 — 7
  consecutive compile-blocker rounds, 593 Read/Bash calls, ZERO ra-query
  invocations, #1954).
- **The footprint is machine-detected and KILLS the coder:** when a rework
  round's blocker is compile/type-class AND the attempt's FULL transcript —
  recon pass included — shows zero engagement, the daemon verdicts the
  brief terminal with a structured cause naming the skipped discovery
  surface; it does not re-spawn round N+1. Engagement is either a
  query-surface invocation anywhere in the attempt or the recon pass
  having run at all (the recon-verify gate already required its written
  decision before the write pass began, so a recon-compliant coder is by
  construction not the zero-discovery gamer). The write pass of a
  recon-compliant coder legitimately holds zero queries — discovery moved
  into the recon boot — so a write-window-only reading of this rule is a
  false-positive machine (#1977: the first two briefs through the combined
  recon + footprint pipeline were killed on their first honest compile
  slip). An ENGAGED coder's first compile-failure round is a normal
  budget-consuming rework round; the second consecutive compile-failure
  round is terminal regardless of engagement
  (`brief_retry_budget.md INV-CompileOracleTerminal`). Detection is a
  fence, not advice; the rework budget
  (`brief_retry_budget.md INV-ReworkHardCap`, hard cap 3, round
  communicated to the coder) is the outer rail behind it.

## CitationFailure

One citation that failed the verifier-tier resolution check. Carries the
`claim` the unresolved citation made, the workspace-relative `file` it
cited, and a human-readable `reason` for the failure: `file not found` (no
readable file at `workspace_root.join(file)`), `invalid span` (`line_start`
below 1, or `line_start` after `line_end`), or `span exceeds file length`
(`line_end` past the file's line count).

`CitationFailure` is the unit the resolution check aggregates (see the
two-gate split above): the verifier
walks every citation in order and collects one `CitationFailure` per
unresolved citation — it never short-circuits on the first failure, because
the coder needs the complete list to fix all citations at once. An empty
result means every citation resolved. The mechanical reviewer turns each
`CitationFailure` into one Blocker finding (tool `recon-gate`, rule
`citation-unresolved`) and verdicts the brief `rework_needed`, fired before
the cargo acceptance run — a coder who can't cite real spans hasn't done
recon.

## ReconDecision

The read-and-reuse proof the recon pass emits to `/recon/decision.json`. A
`ReconDecision` carries the set of citations the coder produced while reading
the workspace in the read-only recon pass. The write-pass gate unlocks the
write pass ONLY when this artifact exists, parses as a `ReconDecision`, and
carries at least one citation; an empty citation set means recon is
incomplete and the write pass is blocked.

The artifact round-trips through serde so the executor can read it back off
the shared scratch dir between the two passes. The gate reads it file-private
in `LocalPodmanExecutor::dispatch`; it is NOT a `RolePrecondition` — a
precondition evaluates `Brief.payload` pre-spawn and cannot observe a
post-spawn artifact. The artifact's filename on the scratch dir is a single
shared constant (`RECON_DECISION_FILENAME`), so the gate, the verifier, and the
warm-start read below all name the same file without hardcoding it independently.

#### Write-boot warm-start — the third consumer (#2065)

The `ReconDecision` has THREE consumers, not two. Beyond the write-pass gate
(presence / non-empty) and the verifier-tier resolution check (span honesty),
the WRITE BOOT itself reads the decision back and starts from it. The recon
boot already resolved every API signature and ownership / borrow rule the write
pass will use and pinned each to a source span; before #2065 the write boot
discarded that and re-discovered cold, paying for discovery twice per attempt.
The warm-start carries the citations forward into the write-pass coder prompt as
the coder's OWN read-before-write proof, so the write boot reads only the deltas
the recon pass did not anticipate. This realises the design the gate already
states ("the write pass legitimately holds zero queries — discovery moved into
the recon boot"): the citations are the thing that moves.

The carry is ADVISORY and PROVENANCE-GUARDED. The findings are framed as the
coder's own pass output, never as the task author's claims, and `/workspace`
remains ground truth — a write-pass edit that reveals a citation is stale
follows the code (the same two-way equilibrium the coder prompt already carries).
A missing, unreadable, or unparseable decision reads as absent and the write
boot runs byte-identical to the pre-#2065 prompt, so the warm-start is inert on
any role that does not run the recon pass — never a hard dependency on it.

Honest ceiling: this carry inherits the gate's limit — the citations are proven
to RESOLVE (span / re-run-and-compare), not to be the RIGHT facts to have read.
A wrong-but-valid citation seeds the write boot with a wrong fact; the fence
against that is the downstream reviewer tier, exactly as for the recon gate
itself — the warm-start seeds discovery, it does not bound it.

## ReworkDecision

The root-cause proof the recon pass of a REWORK attempt emits alongside its
`ReconDecision` — the rework twin of the read-and-reuse proof. Where
`ReconDecision` proves the coder read the workspace, `ReworkDecision` proves
the rework coder diagnosed the failure before re-attempting: a fresh coder
session has no memory of the prior round, so the diagnosis must be an
artifact, not a recollection. Carries one `ReworkEntry` per `PriorFinding`
(`runner.md ## PriorFinding`). Round-trips through serde to a sibling path of
the recon decision on the shared scratch dir; the write-pass gate reads it
back on rework attempts (`#### The rework papertrail`), and the prior
round's artifact is the next round's recon input (absent on the first rework
round) — recurrence is an in-context diff of artifacts on the wire, never a memory.

Maps to `pub struct ReworkDecision`.

## ReworkEntry

One per-`PriorFinding` entry of a `ReworkDecision` — exactly one of:

- a diagnosed **root cause**, span-cited with the same `Citation` discipline
  as recon (a symptom restatement is not a root cause), plus a **divergence**
  declaring what this round changes versus the prior round's approach (a
  divergence equivalent to the prior round's is invalid by construction);
- a typed **conflict** — the finding cannot be resolved without violating a
  brief boundary or a governing spec clause, both cited. Conflict entries
  route to the disagreement park (R2 scope), never a re-attempt.

Maps to `pub enum ReworkEntry`.

## Citation

One citation: a claim the coder leans on, pinned to the source span it was
read from. `file` is workspace-relative; the span is the inclusive line range
`line_start..=line_end`. `claim` states the obligation the cited span
substantiates. A claim is most often a concrete API signature the coder will
call or an ownership / borrow rule it relies on, but it may equally pin an
INVARIANT or guardrail the cited specs/docs impose that the change must honor
(security, permission, secret-handling, error-handling), or a code-vs-spec
CONFLICT — a verb target whose `file:line` or mechanism the real code
contradicts, cited so the write pass reconciles to the code rather than
transcribing a wrong detail. Reading the specs/docs the brief cites is part of
recon, not only the source it imports.

A citation is the unit of the read-before-write proof: every API the write
pass will call, every ownership / borrow obligation it leans on, and every
invariant or conflict it must reconcile must be pinned to the source span the
recon pass actually read. The mechanical verifier checks that each citation's
span resolves to real source (see the `## CitationFailure` H2 and the two-gate
split above); an unresolved span is a `CitationFailure`.

#### Re-run-and-compare (the coder-side accountability upgrade)

A `Citation` is the **coder-side instance** of the accountability kernel
(`brief_contract.md ## Assertion`, `#### Grounded-fact accountability`): a claim
the coder leans on, carried with the re-runnable check that falsifies it. The
present span-resolution check is **necessary but not sufficient** — it proves
only that the cited file exists and the span is in range, NOT that the cited
content *substantiates the claim*. Under that check a fabricated citation and a
real one are indistinguishable: precisely the disease the spine names (an agent
performing the grounding step without it being true). So the realizing slice
upgrades the citation to carry a re-runnable **query + captured_result** (the
same position-free, allowlisted-tool query kind as `AssertionAnchor`; the span
remains as human-readable read-provenance but is NOT the falsification
mechanism — a span decays, a structural query does not), and the verifier-tier
check is upgraded from span-range to **re-run-and-compare**: re-execute the
citation's query against the read-only `/workspace` snapshot and confirm the
captured result still holds (structurally), exactly as `anchor_resolver.md
#### Grounded-fact re-execution` does for assertions. This is an **in-place
capability upgrade of the check this context already owns** — the
verifier-tier resolution check (`#### The two-gate split` item 2) — not a new
owner; an unreproduced citation becomes a `CitationFailure` the same way an
unresolved span does today.

**Reconciliation table + self-adjudication.** The recon pass emits one row per
brief premise-fact it depends on: *(the brief's claim, the coder's OWN query
against `/workspace`, the result, CONFIRM | DISAGREE)*. A recon that merely
echoes the brief with no independent query is un-grounded — the diff is not
accepted. On **DISAGREE**, the daemon re-runs both the brief's query and the
coder's query; the code-side query (against `/workspace`) is ground truth and
**wins** (the two-way rule), the coder proceeds, and the daemon emits a
structured **spec-correction obligation** so the spec the code outgrew is
corrected, never silently dropped. Only a *semantic* conflict — both queries
reproduce but the intents contradict — escalates to the operator
(`brief_lifecycle.md`, the `CoderDisagreed → OperatorDecision` transition; one
of the three standing critical-problem classes). The factual rows
self-adjudicate with no human in the loop.

Distinct from `brief_contract.md ## Assertion`: the assertion is the *Captain's*
fact, re-executed at daemon intake; the citation is the *coder's* recon proof,
re-executed at the verifier tier. Same kernel, two bounded contexts in a
customer-supplier relationship — the Captain supplies premises, the coder
re-grounds against `/workspace` and wins on a factual conflict.
