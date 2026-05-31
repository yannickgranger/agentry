# Clean Architecture lens — r1: independent deep-dive
Date: 2026-05-23
Lens: clean-arch
Round: 1 (no anchoring on other lenses)
RFC: docs/rfc/RFC-drift-audit-cadence.md

---

## 1. Discovery findings

### 1.1 The composition root is well-formed today

`scripts/arch-check.sh` (163 lines) is the single composition root for arch enforcement
(`_evidence/clean-arch-composition-root.txt`). Its structure:

1. `graph-specs check` — concept-level equivalence (l.15)
2. `cfdb extract` — code-fact extraction (l.21)
3. `cfdb violations` loop — 17 `.cfdb/queries/*.cypher` rules (l.26-46)
4-10. Seven named `grep -nE` fences for invariants cfdb cannot express (l.50-161)

CI wires through a single step: `.gitea/workflows/arch.yml` l.93-95 → `bash scripts/arch-check.sh`.
There is no second orchestrator script. This is the clean composition root the RFC proposes to REUSE.

Evidence: `_evidence/clean-arch-composition-root.txt`

### 1.2 The cypher rule naming convention is established

All 17 current rules follow `arch-ban-<thing>.cypher`. Their header discipline includes:
- `// <filename> — short description`
- `// Spec source: specs/concepts/<X>.md § <section>`
- `// Rationale: ...`
- `// History: ...` (where applicable)

No current rule carries `INV-*` back-links, `retire-when:` predicates, or `enforced-by:`
markers. These are RFC-proposed additions that do not yet exist in the codebase.

Evidence: `.cfdb/queries/arch-ban-inline-container-name.cypher:1-25`,
`.cfdb/queries/arch-ban-podman-outside-spawner.cypher:1-15`,
`.cfdb/queries/arch-ban-substrate-auth-key-literal.cypher:1-12`

### 1.3 The "Operational invariants" section exists but is UNANCHORED today

`specs/concepts/spawner.md:84` has `#### Operational invariants` with 7 prose bullets.
`specs/concepts/brief_lifecycle.md:111` has `#### Operational invariants` with multiple bullets.

Neither spec carries:
- `INV-*` anchors on any bullet
- `enforced-by:` markers on any bullet
- `retire-when:` predicates anywhere
- `last-audited:` in H1 metadata

The RFC-verb-coverage-harvest council converged on the `INV-<context>-<slug>` +
`enforced-by:` + `retire-when:` form (synthesis.md). The RFC-drift-audit-cadence §3 says this
form is REUSED unchanged. The form does not yet exist in the codebase — it is pre-committed
doctrine from the verb-coverage-harvest synthesis, landing in the first audit-pass brief.

Evidence: direct file reads confirming zero `INV-` occurrences across all specs/concepts/.

### 1.4 The captain CLI has N=7 subcommands today — zero trigger-composition logic

`crates/orchestrator-runtime/src/bin/captain.rs` (1060 lines):

Subcommands: `NewBrief`, `Ground`, `Dispatch`, `NewSpec`, `Freshness`, `Redeploy`, `Decide`

**Critical finding:** there is no trigger-composition logic anywhere in the captain. It is a
pure on-demand CLI: a human issues a command → it executes → it exits. There is no priority
queue, no staleness computation, no metric threshold evaluation, no scheduled dispatch loop.

The RFC §4 "captain composes" language describes how the HUMAN OPERATOR uses the captain — not
an autonomous composition the captain performs. This is a terminology ambiguity in the RFC that
the council must resolve (see contested point 2 below).

Evidence: `_evidence/clean-arch-captain-responsibilities.txt`, captain.rs:40-196 (Cmd enum)

### 1.5 The verb-coverage X-ray does not yet exist

The RFC depends on `graph-specs report --verb-coverage` (RFC §4 signal 1, verb-coverage-harvest
RFC §4). That subcommand is NOT YET IMPLEMENTED — it is what the verb-coverage-harvest EPIC
will deliver. The current `graph-specs check` only does concept-level equivalence. There is no
existing staleness signal in `arch-check.sh` other than the static fence pass/fail.

Implication: the RFC's primary trigger (signal 1) depends on an undelivered external tool
capability. The staleness signal (signal 2 — `last-audited:`) depends on a field that does not
yet exist in any spec. The only functional trigger today is signal 3: on-demand operator
invocation. The RFC is shipping the trigger MODEL before 2 of its 3 signals exist.

### 1.6 The `public_api_allowlist.toml` exists but is empty

`docs/public_api_allowlist.toml` (14 lines) exists with `names = []`. The RFC §5.5's
"allowlist liveness" rule (a zero-caller item is dead unless allowlisted, and allowlist
entries require current rationale) operates against this file. Currently it has zero entries,
so the audit-pass will not need to consult it for any item. The RFC's allowlist-liveness rule
is formally correct but operationally zero-impact today.

Evidence: direct read of `docs/public_api_allowlist.toml:13-14`

### 1.7 No `.audit/` directory, no Redis-based staleness tracking exists today

There is no `.audit/` directory, no `audit:last-audited:*` Redis key namespace, no separate
operational telemetry artifact for per-context audit tracking. If the RFC lands, `last-audited:`
field placement becomes a fresh decision with no pre-existing precedent to follow.

---

## 2. Contested-point dispositions

### Point 2: mandatory CREATE for dedicated audit-orchestration unit?

**Verdict: NOT mandatory CREATE. The RFC's trigger composition belongs to the human operator,
not to a new code unit.**

Evidence from discovery:

The captain CLI today executes seven distinct commands at human direction. The RFC §4 "captain
composes" language is describing the OPERATOR workflow, not an autonomous runtime. The three
trigger signals are:

- Signal 1 (state-based X-ray): operator runs `graph-specs report --verb-coverage`, reads the
  output, decides which contexts exceed threshold
- Signal 2 (staleness): operator reads `last-audited:` metadata from specs, computes age
- Signal 3 (on-demand): operator names a context directly

None of these require a new code unit to COMPOSE them. They are operator judgment calls that
the captain EXECUTES once decided. The RFC explicitly states "Captain composes; no daemon polls"
(§4 last line) — this is a doctrine statement about who makes the decision (human/captain),
not a code-structure requirement.

**The "trigger composition" the RFC describes is a human decision loop, not a code loop.** The
composition happens in the operator's mind, informed by the X-ray and staleness data. The
captain's `Dispatch` subcommand (captain.rs:641) already handles the execution side.

A dedicated audit-orchestration unit would be warranted only if the trigger signals needed to
be EVALUATED PROGRAMMATICALLY WITHOUT HUMAN DECISION — i.e., if the system needs to
autonomously decide "this context has exceeded threshold and should be queued." The RFC
explicitly forbids this: "No `last-audited` CI gate" (§8), "No automatic trigger on rule
changes" (§8). The gate is mediated by the human operator.

Therefore: no mandatory CREATE for audit-orchestration. The current `captain dispatch` is
sufficient. The trigger composition lives in the operator protocol (docs/captain-doctrine.md)
as an EXTEND on existing dispatch procedures. This is REUSE of the existing captain CLI, not
a new unit.

**Caveat: if a future RFC proposes autonomous triggering, that creates a new bounded context
("audit scheduler") that has no current home. But this RFC explicitly prohibits it.**

### Point 3: ship order vs RFC-verb-coverage-harvest

**Verdict: this RFC MUST ship AFTER verb-coverage-harvest delivers its first slice
(`brief_lifecycle.md`), but CAN ratify in parallel.**

Evidence:

The RFC's burn-down phase (§6) states: "first audit-passes consume the verb-coverage-harvest
§7 priority list verbatim." The RFC's primary trigger (signal 1) requires `graph-specs report
--verb-coverage` which verb-coverage-harvest §4 delivers. The RFC's INV-anchor contract
(§3 REUSE) requires the `INV-<context>-<slug>` + `enforced-by:` form that
verb-coverage-harvest's synthesis defines.

Dependency chain:
1. verb-coverage-harvest council ratification (DONE — synthesis.md exists)
2. verb-coverage-harvest first slice `brief_lifecycle.md` brief — delivers INV-anchor form
   applied to one context
3. RFC-drift-audit-cadence ratification — CAN happen before step 2; it defines the ROUTINE
   that governs ongoing execution of what step 2 starts
4. X-ray subcommand delivery — required for signal 1 to function
5. `last-audited:` field to exist — required for signal 2 to function

The RATIFICATION of this RFC does not depend on X-ray delivery. The RFC defines a SHAPE and
CADENCE. The shape can be ratified before the tooling exists, just as CLAUDE.md §5 gates can
be described before every tool is built. The RFC explicitly handles the pre-X-ray case in §6:
"without the X-ray's targeting precision, and serially because the metric is hand-derived per
pass."

**Clean-arch stability risk of concurrent delivery:** if verb-coverage-harvest changes
`arch-check.sh` (to add the X-ray step), and this RFC's first audit-pass brief ALSO touches
`arch-check.sh` (to add the dead-rule step), the two PRs must NOT merge simultaneously. They
must serialize on `arch-check.sh` (consistent with the RFC §5 parallelism rule). This is a
merge-order constraint, not a composition-root stability issue.

**The composition root does not become unstable** because both changes are ADDITIVE steps
inside the single orchestrator — `graph-specs report --verb-coverage` as a new step, and
`cfdb violations --rule .cfdb/queries/dead-*` as a new glob in the existing loop. Neither
introduces a second orchestrator.

### Point 5: X-ray fallback metric if verb-coverage-harvest is delayed

**Verdict: the fallback is NOT a new CREATE. The fallback is the operator manually running
`graph-specs check` + reading prose sections + computing coverage by hand.**

Evidence:

`arch-check.sh` today runs `graph-specs check --specs specs/concepts/ --code crates/`. This
command already reports concept-level violations. It does NOT report verb coverage gaps. There
is no current staleness signal in the composition root for audit dispatch.

If the X-ray (verb-coverage-harvest §4) is delayed, the signal 1 fallback is:
- Operator reads the spec's `#### Operational invariants` section
- Operator greps the owning crate for `pub fn` items not cited in the spec
- Operator computes the gap manually

This is the current state. It is already working — the Phase F fence-pass (commit `4dcab57`,
RFC §0) was done this way. The RFC §6 explicitly documents this: "without the X-ray's
targeting precision, and serially because the metric is hand-derived per pass."

**Is this fallback CREATE-eligible?** NO — because:
1. It requires no new code. The existing `arch-check.sh` + `cfdb extract` + `cfdb violations`
   already surfaces what can be surfaced.
2. A "manual verb coverage report" script would duplicate what `graph-specs report
   --verb-coverage` is being built to do — creating exactly the split-brain the
   verb-coverage-harvest RFC forbids ("no standalone X-ray tool," RFC-verb-coverage-harvest §4).
3. The RFC-drift-audit-cadence §8 explicitly states "No second spec parser" — a fallback
   bash script that re-parses specs to compute coverage would violate this.

The fallback is: operate at slower cadence with manual signal derivation. This is operational
degradation, not a code gap requiring a CREATE.

---

## 3. REUSE/EXTEND/CREATE deltas

### Confirmed REUSE (no modification needed)

1. **`scripts/arch-check.sh` + `.gitea/workflows/arch.yml` as composition root** (RFC §3) —
   CONFIRMED. Both are functional today. The RFC adds steps inside the existing script (dead-rule
   glob for §5.5). No second orchestrator.

2. **`.cfdb/queries/*.cypher` as the zero-tolerance fence surface** (RFC §3) —
   CONFIRMED. The glob at `arch-check.sh:23-26` already handles any new rule dropped into
   the directory. The `dead-<context>.cypher` rules (RFC §5.5) use this exact mechanism.

3. **`INV-<context>-<slug>` + `enforced-by:` + `retire-when:` contract** (RFC §3) —
   CONFIRMED as REUSE from verb-coverage-harvest synthesis. Does not yet exist in code;
   its FORM is defined in the prior council's synthesis.md and needs no new invention here.

4. **`doc-self-host-v0` / `agentry-self-host-v0` dispatch topologies** (RFC §3) —
   CONFIRMED. These exist and are operational.

5. **`captain dispatch` as the execution mechanism** — CONFIRMED. `cmd_dispatch` at
   captain.rs:641 already handles validated brief dispatch via `orchestrator submit`.

### Confirmed EXTEND (additive, bounded)

1. **`specs/concepts/<X>.md` H1 gains `last-audited:` line** (RFC §3) — this is the SDP
   inversion risk the council must resolve (see §4 below). If the council APPROVES placement
   in specs, this is EXTEND. If rejected, it moves to a separate artifact (a new CREATE or
   REUSE of Redis). The EXTEND is conditionally valid pending contested-point-1 resolution.

2. **`scripts/arch-check.sh` gains the `cfdb violations --rule .cfdb/queries/dead-*` step** —
   EXTEND. This widens the existing violations loop with a new glob. Per RFC §5.5 acceptance
   criterion: `cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry`. This is the
   only modification to the composition root required by the RFC itself (exclusive of the
   X-ray step from verb-coverage-harvest).

3. **Per-context `.cfdb/queries/dead-<context>.cypher` rules** (RFC §5.5) — EXTEND of the
   existing cypher rule surface. Each such rule follows the established `arch-ban-*` header
   convention EXCEPT it should be named `arch-dead-<context>.cypher` or
   `dead-<context>.cypher` to distinguish "zero-caller dead code detection" from "ban pattern"
   rules. **The RFC proposes `dead-<context>.cypher` at §5.5; this is a NAME PATTERN DELTA
   from the current `arch-ban-*` convention.** See §4 for the composition-root naming risk.

### Confirmed CREATE (audit-pass brief shape)

1. **The audit-pass brief shape** (RFC §3 CREATE) — CONFIRMED as the only mandatory CREATE.
   A brief template with REVIEW/QUERY/QUERY/RECONCILE/REMOVE/ANCHOR/FENCE/UPDATE verbs does
   not exist in any current brief form. The existing `captain new-brief` template (captain.rs:244-292)
   emits a generic stub contract; the audit-pass shape is a specialized form with prescribed
   verb structure. This is a new brief-authoring convention, not a new crate.

2. **The `last-audited:` artifact placement** (conditional) — if contested-point-1 resolves
   to move the field OUT of specs, then either:
   - `.audit/<context>.toml` (new artifact type — CREATE, cheap, no code)
   - Redis key space (REUSE of Redis — no new code, requires protocol doc)
   The decision belongs to the council, not to this lens alone. Both alternatives are
   CREATE-eligible at the artifact level; neither requires a new Rust crate.

### NOT needed (explicit NON-CREATE findings)

- No new crate for trigger composition (see contested-point-2 above)
- No fallback metric tool (see contested-point-5 above)
- No audit-orchestration daemon (RFC §8 "No automatic trigger on rule changes")
- No second spec parser (RFC §8 explicit prohibition)

---

## 4. Risks to zero-dead invariant — clean-arch specific

### Risk A: SDP inversion from `last-audited:` in doctrine layer

**Severity: HIGH. This is a dependency-rule violation.**

The Dependency Rule: dependencies point inward. In agentry's layer cake:
- Doctrine layer: `specs/concepts/*.md` — the innermost layer (concepts, invariants)
- Operational layer: Redis state, brief envelopes, `orchestratord` — outer layer
- Captain layer: `bin/captain.rs` — outermost, depends on inner

If `last-audited: 2026-05-23 (brf_work_42_audit-brieflifecycle)` lands in
`specs/concepts/brief_lifecycle.md:H1`, then:
- The FLEET (orchestrator-runtime code, an outer layer) WRITES to the spec file
- The CAPTAIN (reading the spec to compute priority) READS from the spec file

This makes `specs/concepts/*.md` a **read-write artifact where the outer layer writes**.
That is an SDP inversion: the doctrine layer now depends on (is modified by) the operational
layer's actions. Today, specs are WRITE-ONCE by the captain/council and READ-ONLY for the fleet.

The RFC acknowledges this at §9 contested point 1 but defers to council. The clean-arch
verdict is unambiguous: **`last-audited:` must NOT live in `specs/concepts/`.**

The correct placement preserving the Dependency Rule:
- `.audit/<context>.toml` — a new artifact class in the agentry repo, written by the fleet
  brief, read by the captain's priority computation. Trivially small (one-field TOML).
- Redis key `audit:last-audited:<context>` — written by the brief completion hook, read
  via `captain ground` or a new `captain audit-queue` query. Requires no file change to
  any spec. Consistent with how the lessons store (captain.rs:396) already uses Redis for
  operational telemetry.

**Recommended: `.audit/<context>.toml`.** Rationale: Redis is ephemeral (can be lost on
restart); a toml file is in-repo and git-trackable, giving audit trail without embedding
operational data in doctrine files. The toml is not a spec, not a doctrine document — it is
operational telemetry that happens to be persisted in the repo for durability.

This does NOT require a new Rust crate. The fleet brief writes it as a plaintext file. The
captain reads it with `std::fs::read_to_string` (same as any config file). The `.audit/`
directory can be created in the same PR as the first audit-pass brief.

### Risk B: Dead-rule naming breaks the `arch-ban-*` glob convention

**Severity: MEDIUM.**

All 17 current cypher rules follow `arch-ban-*.cypher`. The `arch-check.sh` violations loop
at l.23 globs `".cfdb/queries/*.cypher"` — it catches ALL files, regardless of name prefix.
So a `dead-brief_lifecycle.cypher` WOULD be picked up by the loop.

However, the RFC §5 acceptance criterion explicitly uses:
```
cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry
```
This implies a SEPARATE invocation for dead-rules, distinct from the ban-rules loop.
Architecturally, this is CORRECT — a dead-code check is a different rule class from a ban.
A dead-code rule says "nothing in this context has zero callers"; a ban rule says "this pattern
must not appear." Mixing them in one glob conflates measurement with prohibition.

**But this creates a COMPOSITION ROOT naming-convention gap:** the current loop at l.26-46
will ALSO run dead-rules (because the glob is `*.cypher`). A `dead-<context>.cypher` rule
would be run TWICE if both the generic loop and the explicit `dead-*` invocation are both in
`arch-check.sh`. The RFC needs to either:
1. Rename dead-rules to `arch-dead-*.cypher` and add a SECOND dedicated loop (or a
   pre-screening condition) in `arch-check.sh`
2. Keep dead-rules in the same glob and remove the separate invocation from the acceptance
   criterion
3. Separate dead-rules into a subdirectory `.cfdb/queries/dead/` outside the `*.cypher` glob

Option 1 is cleanest: `arch-dead-<context>.cypher` naming preserves discoverability (all arch
rules share `arch-` prefix) while enabling a separate loop `for rule in .cfdb/queries/arch-dead-*.cypher`.

**This is a concrete delta the RFC must specify before the first audit-pass brief is authored.**
Leaving it ambiguous produces either double-invocation or a dead-rule that is silently picked
up by the wrong loop with wrong semantics.

### Risk C: God-object growth in the captain CLI

**Severity: LOW for this RFC, worth monitoring.**

The captain CLI at 1060 lines with 7 subcommands is already sizable but not a god-object — each
subcommand has a distinct, well-named purpose. The RFC does not require adding a new captain
subcommand: trigger composition is operator judgment, brief dispatch uses the existing
`captain dispatch`, and the X-ray is a `graph-specs report` invocation the operator runs
directly.

**However,** if the RFC's "captain composes three signals" language is later interpreted as
"add a `captain audit-queue` subcommand that reads X-ray output + staleness + on-demand list
and produces a prioritized context list," that would be N+1 = 8 subcommands. This is still
manageable. God-object threshold is typically N>15 for a CLI with distinct, non-overlapping
commands.

The risk materializes only if the operator protocol section in `docs/captain-doctrine.md` is
treated as justification for adding PROGRAMMATIC trigger evaluation to the binary. Per point-2
verdict above, it should not be.

### Risk D: Dead-concept accumulation in the `INV-*` anchor space

**Severity: LOW but structural.**

The RFC introduces `INV-<context>-<slug>` anchors. These are inline in spec files. The
verb-coverage-harvest synthesis established a bidirectional referential-integrity meta-check:
"every fence back-cites an anchor, every anchor has a live fence." This meta-check is itself
a proposed cfdb rule.

If the meta-check (a cypher rule) is NOT landed in the same PR as the first `INV-*` anchors,
then the anchor space has no structural enforcement — dead anchors (spec bullets with
`INV-X-Y` tags but no corresponding fence) accumulate silently. Per the RFC's own zero-dead
invariant (§5.5), this is a violation on the spec-doctrine layer.

**The first audit-pass brief MUST include the bidirectional meta-check rule** (a cypher that
fires if any `INV-*` in a claimed context has no corresponding fence back-link). The verb-
coverage-harvest synthesis documents this but the RFC-drift-audit-cadence §5 brief verbs
do not explicitly list it. The ANCHOR verb creates anchors; there must be a parallel fence
for the anchor itself.

Concrete: `arch-ban-dangling-inv-anchor.cypher` or equivalent, scoped to claimed contexts,
landing in the same PR as the first `INV-*` anchors. Without this, the zero-dead invariant
is not enforced on the anchor layer itself.

### Risk E: The public_api_allowlist.toml allowlist-liveness rule touches a DIFFERENT boundary

**Severity: LOW operational, worth noting.**

The RFC §5.5 states: "Allowlist entries without current rationale are themselves dead concepts
(the allowlist counts under 'dead concept' detection above)." The current allowlist has
`names = []` — no entries, so this rule has zero operational impact today.

However, the allowlist is scoped to `docs/public_api_allowlist.toml` which is a
`coder-precommit` gate artifact, not a cfdb artifact. The pre-commit callers gate
(`crates/coder-precommit/`) uses this file. Treating allowlist entries as "dead concepts"
makes the audit-pass responsible for a file it does not otherwise touch. This is a minor
cross-context coupling: the audit-pass for a spec context would need to audit an
allowlist that is architecturally owned by the `coder-precommit` context.

The clean-arch recommendation: scope allowlist-liveness to the pre-commit gate's own
maintenance cycle, not to the per-context audit-pass. A zero-caller item appearing in
production code that is NOT in the allowlist is already caught by the dead-rule cypher
(§5.5). The allowlist itself is a separate maintenance concern.

---

## 5. Verdict

**RATIFY WITH REVISIONS**

### Load-bearing revisions required before ratification

**R1 (HIGH — SDP inversion):** `last-audited:` must NOT be written into `specs/concepts/`
H1 metadata. Move the field to `.audit/<context>.toml` (preferred) or Redis. The spec
files are doctrine — fleet-written operational telemetry does not belong in the innermost
layer. The revision requires changing RFC §3 EXTEND item from "H1 metadata gains one line"
to "`.audit/<context>.toml` gains/updates one field: `last-audited: <iso-date> (<brief-id>)`."
The §8 constraint "No `last-audited` CI gate" is unchanged regardless of placement.

**R2 (MEDIUM — naming gap):** The RFC must specify whether dead-code cypher rules follow
`arch-dead-<context>.cypher` or another convention that disambiguates them from `arch-ban-*`
ban rules. The current `*.cypher` glob in `arch-check.sh:26` picks up ALL rules; if dead-rules
and ban-rules are mixed in one glob but the acceptance criterion runs them separately, there
is a double-invocation risk. Recommended: `arch-dead-<context>.cypher` naming + a second
dedicated loop in `arch-check.sh` for `arch-dead-*.cypher` files, separate from the
`arch-ban-*.cypher` loop.

**R3 (MEDIUM — anchor coverage):** The §5 brief verbs list ANCHOR as a verb but do not
include landing the bidirectional meta-check rule (`arch-ban-dangling-inv-anchor.cypher` or
equivalent) as a required deliverable of the first audit-pass PR. This must be explicit in
the audit-pass brief shape or the anchors themselves become unprotected against dead-anchor
accumulation.

### Non-load-bearing observations (can be resolved in synthesis)

- The RFC's §4 "captain composes three signals" language is ambiguous between "operator
  judgment" and "code composition." The r2 phase should confirm: the composition is
  OPERATOR-MEDIATED (no new code), and this should be stated explicitly in the RFC to
  prevent a later lens or author from adding programmatic trigger evaluation to the captain.

- The RFC correctly inherits the verb-coverage-harvest synthesis's REUSE of the INV-anchor
  contract without modification. This is clean.

- The RFC's "audit-pass is not a new tool" framing (§2) is correct and consistent with the
  composition root analysis: brief shapes are data, not code. The only code change per
  audit-pass brief is in `.cfdb/queries/` and `specs/concepts/` (plus the conditional
  `arch-check.sh` grep, when cfdb cannot express the invariant). No new Rust crate is needed.

- RFC §8 "No force-fit" is correct doctrine. The clean-arch lens confirms: no existing crate
  needs to be distorted to host the audit-pass mechanism. The brief IS the mechanism.
