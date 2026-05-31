# DDD lens — r1: independent deep-dive
Date: 2026-05-23
Lens: ddd
Round: 1 (no anchoring on other lenses)
RFC: docs/rfc/RFC-drift-audit-cadence.md

## 1. Discovery findings

### 1.1 H1 metadata convention inventory

Walked all 38 specs in `specs/concepts/`. Evidence captured in
`_evidence/ddd-spec-metadata-inventory.txt`.

**Result:** Zero specs carry `last-audited:` or any equivalent audit-date metadata
today. The only H1 metadata pattern in the corpus is the `> Status:` blockquote,
present in 12 of 38 specs:

Specs with `> Status:` (`specs/concepts/`):
`allowed_tools.md`, `brief_classification.md`, `brief_contract.md`,
`brief_lifecycle.md`, `brief_retry_budget.md`, `brief_state_stream.md`,
`preflight_criterion.md`, `profile.md`, `refusal.md`, `reviewer_fence.md`,
`target_repo.md`, `tool_pack.md`.

The `> Status:` blockquote is multi-line free prose (e.g.
`brief_lifecycle.md:3-8`: "ratified, post-#495-beta-b… The phase-enum FSM has
been collapsed…"). The remaining 26 specs carry no blockquote at all — their H1
is followed directly by bounded-context H1 prose.

**Dialect ruling:** `specs/dialect.md:32-36` lists what the markdown reader
ignores: "Prose, paragraphs, ordered lists, tables, bullets without a recognised
prefix, `#` and `####+` headings, links, images, HTML". Blockquotes are NOT in
the ignore list — they are neither H2/H3 headings nor recognised-prefix bullets.
However `dialect.md` has no explicit parse rule for blockquotes, which means
they are implicitly in the ignored category (not H2, not ` ```rust ` fence, not
relationship bullet). graph-specs neither parses nor validates H1 blockquote
content today.

**Conclusion:** `last-audited:` would be a third variant of an unspecified H1
metadata convention, joining `> Status:` (12 specs) and the absence pattern
(26 specs). The dialect does not govern it, graph-specs does not gate it.

### 1.2 The `> Status:` pattern analysis — what it is and is not

The existing `> Status:` blocks carry IMPLEMENTATION provenance ("Code landing PR:
L.2 (#246). The port traits and Redis adapters live in
`crates/orchestrator-runtime/src/lifecycle.rs`", `brief_state_stream.md:3-5`).
This is operational record-keeping about the spec's own delivery history — not a
boundary that graph-specs enforces. It is human-readable documentation of where
code landed and when the spec was ratified.

`last-audited:` would be a parallel convention: "this spec's invariants were last
reconciled against live code on ISO-date by brief-id." Like `> Status:`, it tells a
human reviewer the provenance of the spec's content, not a machine-checkable contract.

### 1.3 orchestrator-types is a 16-context mega-crate

The RFC's §5 audit-pass brief shape says:

> `QUERY .cfdb/queries/* + cfdb extract on owning crates`

and §5.5 says:

> "a cypher rule that fails CI when an item declared in the **context's owning crates**
> has zero inbound `:CallSite` edges" (RFC lines 208-210)

**Finding:** `crates/orchestrator-types/` is a single crate that contains types
owned by at least 16 bounded contexts. Evidence in
`_evidence/ddd-orchestrator-types-context-map.txt`. Concretely:

- `orchestrator-types/src/lifecycle.rs` → `brief_lifecycle.md`
- `orchestrator-types/src/team.rs` → `registry.md` (NodeClass, NodeId,
  TeamTopology, MessageEdge)
- `orchestrator-types/src/verdict.rs` → `outcome.md`
- `orchestrator-types/src/event.rs` → `agent_contract.md`
- `orchestrator-types/src/dreaming.rs` → `dreaming.md`
- `orchestrator-types/src/lessons.rs` → `lessons.md`
- (…12 more module-to-spec mappings)

A per-context dead-rule scoped to `orchestrator-types` as a crate would fire on
items from all 16 contexts — it cannot distinguish `NodeClass` (registry-owned) from
`BriefState` (brief_lifecycle-owned) from `Verdict` (outcome-owned). "Owning crates"
is the wrong scope unit when context ≠ crate.

**However:** cfdb DOES support file-path regex filtering. From
`.cfdb/queries/arch-ban-podman-outside-spawner.cypher:126-133`, cfdb's `:Literal`
and `:Item` nodes carry `l.file` and `i.file` properties matchable with regex:
`WHERE i.file =~ '.*orchestrator-types/src/lifecycle\\.rs$'`. A per-context
dead-rule for `brief_lifecycle` CAN be correctly scoped to
`lifecycle.rs` (and `lifecycle_ports.rs`, etc.) — but the RFC's "owning crates"
language is imprecise and would be misread at brief-authoring time as "all of
orchestrator-types".

### 1.4 Context-map coverage gaps and cross-context orphaning risk

`docs/context-map.md` has only 3 sections (confirmed by grep), covering:
- Repo Materialization relationships
- Target Repo as Published Language
- Brief Lifecycle → Dreaming

**Missing cross-context relationships that the per-context audit must navigate:**

`brief_lifecycle.md:494-495` carries:
```
- depends on: NodeClass
- depends on: NodeId
```
`NodeClass` and `NodeId` are owned by `registry.md:105-122` and physically reside in
`crates/orchestrator-types/src/team.rs:30,39`. Their usage in
`crates/orchestrator-types/src/lifecycle.rs:10` (import), `:172,173` (field types),
`:284,362,409,428` (call sites) is a **cross-context conformist relationship**
(brief_lifecycle is a conformist consumer of registry's Published Language for node
identity types) that `docs/context-map.md` does not document.

When the audit-pass on `brief_lifecycle` evaluates "dead code in owning scope," if it
incorrectly includes team.rs in scope (via crate-level scoping), it would see
`NodeClass` and `NodeId` as in-scope items. If it then runs a zero-caller check
against only the brief_lifecycle context's call sites, those types would appear dead
— they are not called from within lifecycle.rs itself, they are types used in struct
definitions. The operational definition ("compiles and tests pass post-removal") would
correctly catch this, but only after wasted cycles.

Evidence: `_evidence/ddd-cross-context-orphaning.txt`

### 1.5 Homonym routing: RFC §5 REMOVE verb does not inherit the §4 guard

The verb-coverage-harvest RFC established a **homonym guard** at `RFC-verb-coverage-
harvest.md:132-137`: "the X-ray *detects* cross-context name collisions and escalates
to council — it **never** auto-resolves them."

The spec-consistency-audit (`council/verb-coverage-harvest/spec-consistency-audit.md`)
confirmed three active homonym split-brains:
- **XC-01** (`Finding`): `registry.md:243` covers `validators::Finding` which it does
  not describe; `ac_verifier.rs:31 + validators/lib.rs:37` are different types
- **XC-02** (`Severity`): `review.md:15` covers `validators::Severity {Blocker}` but
  the two enums disagree on variant sets
- **XC-04** (`DoneGuard`): `agent_contract.md:48` covers two divergent structs

RFC-drift-audit-cadence.md §5 defines the REMOVE verb as:
```
REMOVE    <every dead code/concept/abstraction surfaced>   (step 0.5 — §5.5)
```

The §5 brief shape contains NO exception or routing clause for homonyms. The §5.5
dead-concept detection table lists "spec H2/H3 with no matching `pub` item" as a
dead-concept category. A spec H2 that matches two divergent `pub` items (XC-01/XC-02/
XC-04 pattern) is NOT dead — it is a homonym split-brain. The REMOVE verb would
incorrectly fire on it if the audit-pass does not replicate the verb-coverage-harvest's
homonym guard.

**Concrete risk:** if the `validation.md` context is audited, the pass would see that
`## Finding` (registry.md:243) partially covers two distinct types. The REMOVE step
could flag this as a "spec H2 with ambiguous code match" — which is correct — but then
treat it as dead-concept removal rather than escalation. Evidence:
`_evidence/ddd-homonym-routing.txt`.

### 1.6 The allowlist is currently empty

`docs/public_api_allowlist.toml` (read in full):
```toml
[allowed]
names = []
```
There are zero entries. The RFC §5.5 rule that "allowlist entries without current
external-consumer rationale are themselves dead concepts" has no current bite. The
spec ownership of the allowlist concept is `precommit_callers_gate.md:29-36`
(`## PublicApiAllowlist`): "The list of fully-qualified names exempt from the gate's
zero-caller rule. Loaded from `docs/public_api_allowlist.toml` at gate-run time."

### 1.7 Test-only traits: landscape in the current codebase

The arch ban rule `arch-ban-inline-cfg-test-in-src.cypher` prohibits `#[cfg(test)]`
in `crates/*/src/`, and `specs/dialect.md:46-47` states the Rust reader ignores
"items gated by `#[cfg(test)]` or `#[cfg(feature = "…test…")]`". So test-only traits
cannot exist in src/ by the existing fence.

Checked all production traits for test-vs-production impl ratios:
- `EventSource`: 1 prod impl, 7 test impls
- `StateProjector`: 1 prod impl, 7 test impls
- `Spawner`: 1 prod impl, 0 test impls
- `LessonStore`: 1 prod impl (orchestrator-infra), 2 test impls

All production traits have at least one production implementation. The "trait with
only test impls" category from §5.5 does not appear in the current codebase — but it
is a live risk for port traits added speculatively before their adapter is written.

---

## 2. Contested-point dispositions

### Point 1: `last-audited:` — leak or minimal-viable telemetry?

**Disposition: LEAK into the doctrine layer. Move to `.audit/` or Redis, with a
one-line cross-reference stub in the spec H1 — not inline in `specs/concepts/`.**

**Evidence path:**

1. `specs/dialect.md` defines the spec registry boundary at line 1-9: "Only
   `specs/concepts/*.md` is walked by the CI gate." The gate reads H2/H3 headings,
   ` ```rust ` fences, and relationship bullets. It ignores everything else.

2. The existing `> Status:` blockquote (12 specs) establishes the precedent for
   non-gate metadata in H1. It carries delivery provenance: PR numbers, crate paths,
   ratification history. This is valuable historical record BUT it is not consulted
   by any automated check — graph-specs ignores it, cfdb ignores it.

3. `last-audited:` would be in the same bucket: a human-readable timestamp consulted
   by the captain's priority computation (RFC §4 signal 2) but invisible to the gate.
   This is exactly "operational telemetry layered on top of a doctrine artifact."

4. **The bounded-context test (CLAUDE.md spec-first discipline):** "Which context
   OWNS this concept, not just which USES it?" The concept `last-audited: <iso-date>`
   is owned by the AUDIT ROUTINE, not by the spec's own bounded context. A spec that
   owns `brief_lifecycle` concepts should not carry state about when the audit routine
   last touched it — that is the audit routine's state, not the spec's.

5. **The existing pattern is already two-track:** `> Status: **ratified**` tells you
   the spec was ratified; adding `last-audited:` inside the same blockquote conflates
   "what is this spec's lifecycle?" (doctrine) with "when was this spec last
   reconciled?" (operational maintenance). They are different questions owned by
   different contexts.

**Proposed alternative:** A file `.audit/<context>.toml` (or a Redis key
`audit:last-run:<context>`) carries `last_run`, `brief_id`, `pass_outcome`. The spec
H1 carries a one-line cross-reference: `> Audit: see .audit/<context>.toml` — a
pointer, not the data. The captain reads `.audit/*.toml` for staleness computation.
This respects the bounded-context boundary: the audit-routine context owns its own
state, and the spec context owns its own doctrine.

**If the council overrides this (decides to keep it inline):** the RFC must document
that `last-audited:` is explicitly NOT parsed by graph-specs, NOT gated by any CI
check, and represents operational provenance identical in kind to `> Status:`. The
dialect.md should add a sentence acknowledging it. This is the minimal-viable path if
`.audit/` indirection is rejected as over-engineering.

### Point 7: test-only abstractions

**Disposition: test-only traits in `tests/` directories deserve a conditional exemption
with a mandatory production-caller deadline, not a blanket exemption.**

**Evidence path:**

1. `arch-ban-inline-cfg-test-in-src.cypher` already bans `#[cfg(test)]` in `src/`.
   Test-only items in `src/` cannot exist — they are CI failures already.

2. Port traits in `tests/` (e.g., test doubles for `EventSource`, `StateProjector`)
   exist because the ports are in production and their test doubles live in `tests/`
   peer crates. These are NOT the "trait with only test impls" pattern — the trait
   itself is in production, only the doubles are in tests. The §5.5 table reads "trait
   with only test impls" — in the current codebase, this describes a scenario that
   does not exist today (all checked traits have prod impls).

3. The operational definition ("compiles and tests pass post-removal") is the correct
   false-positive net here. If removing a trait causes test compilation failure, it was
   not dead — it was being used by tests. The tests ARE valid callers for this purpose.

4. **DDD principle:** a trait introduced as a port for a context that has not yet
   shipped its adapter is speculative dead abstraction (§5.5 "type created
   speculatively with no production caller"). The distinction:
   - Trait with prod impls + test doubles: ALIVE — the production impl is the caller
   - Trait with ONLY test doubles (no prod impl at all): DEAD by §5.5 — but only if
     the test doubles are in `tests/` and there is genuinely no production impl.

**Proposed rule:** The §5.5 dead-abstraction category "trait with only test impls"
should specify: a `pub trait` in `src/` whose only `impl` blocks live in `tests/`
directories (no `src/` production impl exists). The operational definition covers this:
removing such a trait would not cause `cargo test --workspace` to fail on any
production test path (only tests that import the trait directly would fail, and those
tests are themselves testing a dead abstraction). A blanket exemption for all
`#[cfg(test)]`-adjacent items is too broad; the line is "production trait with no
production adapter" = dead.

### Point 8: allowlist liveness

**Disposition: this IS scope-creep into a different doctrine layer. It requires either
a CREATE or an explicit bounded-context ownership claim in the RFC.**

**Evidence path:**

1. `docs/public_api_allowlist.toml` is currently empty (`names = []`). The rule has
   zero current instances to validate. The question is entirely forward-looking.

2. `precommit_callers_gate.md:29-36` owns `PublicApiAllowlist` as a concept. The spec
   defines it as "The list of fully-qualified names exempt from the gate's zero-caller
   rule." The owning context is **pre-commit callers gate**, not any context being
   audited.

3. The RFC's §5.5 claim: "Allowlist entries without current external-consumer
   rationale are themselves dead concepts (the allowlist counts under 'dead concept'
   detection above)." This asserts that the audit-pass has authority to declare
   allowlist entries dead. But:
   - The audit-pass is per-context (one spec at a time)
   - The allowlist spans ALL public-API items across ALL contexts
   - An audit-pass on `brief_lifecycle` would need to validate ALL allowlist entries
     that name brief_lifecycle-owned items — cross-context reach

4. **The bounded-context test applied:** the concept "stale allowlist entry" is owned
   by the pre-commit-callers-gate context, not by any context being audited. The
   audit-pass reaching into the allowlist to declare entries dead is a cross-context
   write that violates the per-context audit-pass boundary.

5. **However:** the RFC's intent is sound — an allowlist entry without a live
   external consumer IS dead by the zero-dead invariant. The mechanism is wrong,
   not the goal.

**Proposed resolution:** The allowlist-liveness check belongs to the
`precommit_callers_gate` context audit-pass (when that context is audited), not to
every per-context pass. Alternatively, if the allowlist is meant to be a
cross-context concern, it should be a SEPARATE periodic check (its own audit brief)
whose scope is exactly the allowlist, not embedded in per-context passes. Neither the
current RFC text nor the `precommit_callers_gate.md` spec assigns this responsibility
— it requires either an EXTEND of `precommit_callers_gate.md` to include
"allowlist-liveness audit" or a CREATE of a new brief shape for allowlist-only
validation.

---

## 3. REUSE/EXTEND/CREATE deltas

### 3.1 EXTEND: `specs/concepts/<X>.md` H1 metadata — CONDITIONAL

**RFC hypothesis:** EXTEND with `last-audited:` inline in H1.
**DDD verdict:** Conditional EXTEND with a scope change.

If `last-audited:` is kept inline (Point 1 override), the EXTEND requires:
- RFC line 94-98: replace `last-audited: <iso-date> (<brief-id>)` with a pointer stub
  `> Audit: see .audit/<context>.toml (last: <iso-date>)` — keeping the inline version
  as a human-readable summary while the authoritative record lives in `.audit/`
- `specs/dialect.md:32-36`: add one sentence: "Blockquote content in H1 (e.g.
  `> Status:`, `> Audit:`) is human-readable provenance metadata; it is ignored by
  the CI gate and carries no machine-checkable contract."

If the council accepts the `.audit/` alternative, this becomes a **CREATE** of
`.audit/<context>.toml` schema (trivial: `{last_run, brief_id, pass_outcome}`), not
an EXTEND of the spec file at all.

### 3.2 EXTEND: RFC §5 audit-pass brief shape — file-level scope correction

RFC line 141: `QUERY .cfdb/queries/* + cfdb extract on owning crates`

**Required revision:** replace "owning crates" with "owning files" (or "owning
modules"). The cfdb extraction is workspace-wide; the scoping is achieved at the
query layer via `i.file =~ '.*<module-path>\\.rs$'` regex filters, not at extraction
time.

RFC lines 207-213 (§5.5): replace:

> "a cypher rule that fails CI when an item declared in the context's **owning crates**
> has zero inbound `:CallSite` edges"

with:

> "a cypher rule that fails CI when an item declared in the context's **owning files**
> (matched by `i.file` regex against the spec's canonical source file paths) has zero
> inbound `:CallSite` edges and no allowlist entry"

This change is load-bearing: with orchestrator-types serving 16 contexts, "owning
crates" scoping would produce false dead-code violations against all 15 non-audited
contexts sharing the crate.

### 3.3 EXTEND: RFC §5 audit-pass brief shape — homonym guard required

The REMOVE verb in the brief shape must carry an explicit exception routing for
homonyms, replicating RFC-verb-coverage-harvest §4's guard. Required addition to
RFC lines 143-146:

```
REMOVE    <every dead code/concept/abstraction surfaced — SEE HOMONYM GUARD>
ESCALATE  <any H2/H3 whose pub-item match is ambiguous (multiple divergent types)>
          — never auto-resolve; always council-escalation (per RFC-verb-coverage-harvest §4)
```

Without this, an audit-pass on `registry.md` would encounter `## Finding` (which
covers three divergent Finding types: `ac_verifier`, `validators`, `review`) and
either incorrectly REMOVE the H2 or incorrectly REMOVE one of the code types. The
guard must be explicit in the brief shape, not assumed from a companion RFC.

### 3.4 CREATE: `.audit/<context>.toml` artifact schema (recommended)

If the council accepts the `.audit/` alternative for Point 1:

The spec-first bar for this CREATE:
- Spec-grep for "audit record", "audit artifact", "last audited": zero hits across
  38 specs in `specs/concepts/`.
- The concept "operational audit record for a spec" is not owned by any current spec.
- `secrets.md:1-3` is the closest precedent: "A hygiene ledger — not a bounded context
  — enumerating every secret the orchestrator reads." `.audit/*.toml` would be the
  equivalent: an operational ledger, not a bounded-context spec.
- Extension of any existing spec would blur its bounded context (a `brief_lifecycle.md`
  that carries operational maintenance records is no longer a pure doctrine doc).

Searches performed:
- `grep -rn "last.audited\|audit.record\|audit.artifact"` in `specs/concepts/`: zero hits
- `grep -rn "audit:" /var/mnt/workspaces/agentry/.claude/worktrees/rfc-audit-cadence/specs/`: zero hits

The CREATE is justified. The schema is trivial: `last_run: ISO-date`, `brief_id: str`,
`pass_outcome: enum{clean, violations_found, escalated}`. No new bounded context,
no new spec — this is an operational artifact (like `.cfdb/queries/`) not a concept doc.

---

## 4. Risks to zero-dead invariant — DDD-specific

### 4.1 Cross-context orphaning when per-context passes serialize

The RFC §6 states "the routine does not close" — passes are per-context, not
global. `docs/context-map.md` documents only 3 cross-context relationships. The
actual cross-context dependency graph is deeper:

- `brief_lifecycle` (audited first in §6 burn-down) depends on `registry`'s NodeClass
  and NodeId (`brief_lifecycle.md:494-495`). If the brief_lifecycle audit pass runs a
  zero-caller check at file level and includes `lifecycle.rs`'s imports of `team.rs`
  types, those imports could be misread as in-scope items.

- More critically: when `brief_lifecycle.md` is audited and its RECONCILE step maps
  spec invariants to code, it will encounter code in `daemon.rs` that implements
  brief_lifecycle invariants (the FSM walker verbs at `daemon.rs:947,1023,2417`).
  These are NOT owned by brief_lifecycle's owning files — they are in
  `orchestrator-runtime/src/daemon.rs`. The per-context audit pass must explicitly
  scope "code for this context" to mean "all code that implements this spec's contracts,
  regardless of which file it lives in" — which requires a cfdb MATCH traversal, not a
  file-path filter.

**Risk:** a per-context pass that uses file-path scoping will see only the spec-owning
files (lifecycle.rs) and miss the daemon.rs call sites. It might conclude that
invariants in lifecycle.rs are "unused" (no direct callers in lifecycle.rs) when they
are in fact called from daemon.rs. The zero-caller cfdb check must be scoped to
"zero callers ANYWHERE in workspace" for the target items — not "zero callers within
the context's files."

### 4.2 Homonym auto-delete hazard

As stated in §1.5: the REMOVE verb in the audit-pass brief shape has no homonym
exception. The three confirmed split-brains (XC-01, XC-02, XC-04) will surface in
the first three audit passes that touch `registry.md`, `review.md`, and
`agent_contract.md`. Without the explicit homonym guard, the coder agent running the
brief will see a H2 with ambiguous code coverage and follow the REMOVE instruction.

The guard must be **pre-wired into the brief shape**, not left to the coder agent's
inference. A coder agent that REMOVE-s `validators::Finding` thinking it is dead
because `registry.md ## Finding` covers it (it doesn't — it only covers `review::
ReviewFinding`) creates a regression. The rule from `RFC-verb-coverage-harvest §4`
is the exact precedent; it must be cited by reference in the audit-pass REMOVE verb.

### 4.3 Concept-ownership gap: "audit routine" is not a bounded context

The RFC hypothesizes the audit-pass brief shape as the only CREATE (RFC line 100).
That brief shape carries verbs that span multiple concerns:
- REVIEW (measurement) + RECONCILE (reconciliation) + REMOVE (cleanup) + ANCHOR +
  FENCE (structural enforcement) + UPDATE (metadata write)

These are not all operations of the same bounded context. REVIEW and RECONCILE belong
to "analysis." REMOVE and ANCHOR belong to "remediation." FENCE belongs to "enforcement."
UPDATE belongs to "telemetry."

From a DDD perspective, this is one brief serving four different concerns. The RFC §8
explicitly does NOT do SRP decomposition ("No speculative CREATE") — but the council
(specifically the SOLID lens) should weigh whether conflating measurement with
remediation in one brief shape creates a split-brain risk at the meta level: a brief
that partially completes (e.g., anchors invariants but the fence-rule is blocked by
CI) leaves the system in an inconsistent half-remediated state.

This risk is manageable if the brief's acceptance condition is atomic (all-or-nothing),
but the RFC's acceptance (`arch-check.sh && cargo clippy --workspace && cargo test
--workspace`) does not express the atomicity requirement for the spec-level changes
(ANCHOR + FENCE + UPDATE must all succeed or all revert).

### 4.4 The 16-context mega-crate undermines per-context isolation

The most structurally significant DDD finding: `orchestrator-types` is a single
compilation unit containing types owned by 16 bounded contexts. This means:

1. Any dead-code cfdb rule scoped to "items in orchestrator-types" would be a
   cross-context rule, not a per-context rule. The RFC's promise of per-context
   isolation is broken at the crate boundary.
2. A future audit pass that REMOVEs a type from `orchestrator-types` must verify that
   no other context in the crate uses it — cfdb can express this via caller traversal,
   but the per-context scoping in the RFC does not specify how to handle intra-crate
   cross-context references.
3. The "compiles and tests pass" operational definition IS the correct safety net here
   — removing a type actually used by another context in the same crate WILL cause
   compilation failure. The net works.

**Recommendation:** Add an explicit note to §5.5 that "owning crates" for the dead-rule
means "the file(s) within the crate that the spec's H1 citations identify as the
canonical source," not the whole crate. Cite the file-path regex pattern from existing
rules as the implementation model.

---

## 5. Verdict

**RATIFY WITH REVISIONS**

The RFC's core mechanism — per-context audit-pass as a routine captain dispatch,
consuming the existing invariant contract without modification, surfacing drift that
the current gate cannot see — is sound DDD doctrine. The per-context dispatch shape
DOES preserve the H1-owned bounded-context boundaries, provided three revisions land.

### Required revisions (load-bearing)

**R1 — Scope correction in §5 and §5.5 (lines 141, 208-213):**
Replace "owning crates" with "owning files" (file-path regex, as demonstrated by
existing cfdb rules). Without this, the dead-code rule for any context whose types
share a crate with other contexts (all types in `orchestrator-types`) will mismatch
its intended scope. The fix is two line-replacements in the RFC plus one note in §5.5
citing the regex pattern.

**R2 — Homonym guard in REMOVE verb (§5 brief shape, line 144):**
Add an explicit ESCALATE routing for H2/H3 with ambiguous pub-item matches, citing
RFC-verb-coverage-harvest §4 by reference. This prevents the three confirmed
split-brains (XC-01/02/04) from being auto-resolved by the first audit passes that
touch their owning specs. Without this revision, the brief shape is operationally
incomplete — a coder agent following the REMOVE instruction would have no doctrine
basis to escalate rather than delete.

**R3 — `last-audited:` placement decision (§3 EXTEND, lines 93-98):**
Either (a) adopt the `.audit/<context>.toml` CREATE (a trivial operational ledger
following the `secrets.md` hygiene-ledger precedent), with a spec H1 pointer stub;
or (b) keep inline and add a sentence to `specs/dialect.md:32-36` explicitly naming
H1 blockquote content as non-gate human provenance. Both paths are acceptable. The
current RFC text leaves the decision to council while still calling it an EXTEND of
specs/ — that is the revision needed: make the location decision explicit before the
RFC ratifies.

### Non-blocking observations

- The allowlist-liveness check (§5.5, contested point 8) should be assigned to the
  `precommit_callers_gate` context audit-pass, not to every per-context pass. This is
  a scope clarification, not a blocking defect — the allowlist is currently empty so
  the rule has no current bite.
- The test-only trait rule (§5.5 third row) should specify "pub trait in `src/` with
  no `impl` in `src/` (only in `tests/`)" to avoid ambiguity with normal port traits
  that have test doubles. This is a wording precision, not a blocking defect.
- `docs/context-map.md` is incomplete (3 sections, missing brief_lifecycle → registry
  and others). The audit pass for `brief_lifecycle` should update `context-map.md` as
  part of its RECONCILE step — this is not a revision to the RFC but a recommendation
  for the brief's acceptance criteria.
