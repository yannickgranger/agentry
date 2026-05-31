# DDD lens — r2: adversarial
Date: 2026-05-23
Lens: ddd
Round: 2 (read all 3 other r1s)

---

## 1. Cross-attack dispositions

### A. rust-systems B1 (cfdb dead-rule feasibility) — CONFIRMED

rust-systems r1 §1.6 claims the RFC §5.5 acceptance command
`cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry` cannot be written
today because cfdb 0.5.0 lacks reverse-caller edges or sub-query negation.

**Independent verification performed.** Evidence in
`_evidence/ddd-cfdb-dead-rule-feasibility.txt`. Tests on the extracted keyspace:

1. `NOT (i)-[:INVOKES_AT]->()` — parse error at col 69: "found end of input"
2. `NOT EXISTS ((i)-[:INVOKES_AT]->())` — parse error at col 47
3. OPTIONAL MATCH with cross-node WHERE (`WHERE cs.callee_path = i.name`) — parse error
4. `CALLS` edge (fn-to-fn semantic) — `UnknownEdgeLabel` warning; not populated in 0.5.0
5. Multi-step WITH chaining for anti-join — parse error: "expected keyword 'where'"

All five anti-join patterns that could express "Items with zero callers" fail in
cfdb 0.5.0 (rev `70039de`). The INVOKES_AT edge direction is confirmed:
`(caller:Item)-[:INVOKES_AT]->(cs:CallSite)` — the Item is the CONTAINING function, the
CallSite is the call expression. The callee identity is `CallSite.callee_path` (a string
property), not a structural edge to the callee Item. Zero-caller detection requires:
"find Items whose `name` appears in no CallSite.callee_path" — an anti-join that cfdb
0.5.0 cannot express.

**DDD consequence:** This is not merely a rust-systems concern. The dead-concept
detection in §5.5 ("cfdb `:Item` with zero inbound `:CallSite` edges") is the
structural enforcement mechanism for the zero-dead invariant. Without it, the dead-concept
detection for the DDD-owned "spec H2/H3 with no matching `pub` item" category loses its
automated CI closure. The gap means the first N audit-pass PRs have an acceptance
criterion that is vacuously satisfied (no `dead-*.cypher` files exist → the glob
returns empty → the check exits 0).

**Verdict: CONFIRMED with DDD implication.** R1's scope correction (file-level, not
crate-level scoping) remains load-bearing, but its implementation is blocked by the
schema gap until cfdb adds populated CALLS edges or negation syntax. The interim path
(rust-systems Revision 1: `cargo clippy -- -D dead_code` + `cargo machete`) is the
correct fallback, but it cannot produce the per-context scope isolation that the DDD
lens requires. Clippy's dead-code lint is workspace-wide; it cannot distinguish
"dead in brief_lifecycle context" from "dead in registry context" sharing the same crate.

**Required RFC addition:** acknowledge this gap explicitly and provide the interim
acceptance criterion for the first audit-pass briefs. The cypher dead-rule becomes
mandatory when cfdb's schema supports it.

### B. rust-systems B2 (X-ray subcommand existence) — CONFIRMED

rust-systems r1 §1.1 claims `graph-specs report --verb-coverage` does not exist at
pinned rev `ecaedb9`.

**Independent verification:** Ran `graph-specs --help` against the installed binary.
Output (confirmed):
```
graph-specs 0.1.0
Commands:
  check  Run the concept-level equivalence check between specs and code
  help   Print this message or the help of the given subcommand(s)
```

No `report` subcommand exists. The pinned rev is `ecaedb9` (`.cfdb/graph-specs.rev:1`).

**Did I miss a deferred-signal acknowledgement in r1?** RFC §6 paragraph 2 says:
"without the X-ray's targeting precision, and serially because the metric is
hand-derived per pass." RFC §7 table: "the X-ray subcommand; `INV-*` id; bijection
meta-check" are listed under "New abstractions" for verb-coverage-harvest. RFC §3
lists `graph-specs report --verb-coverage` under "REUSE (hypothesized)" with citation
"when delivered by RFC-verb-coverage-harvest §4."

So: the RFC does acknowledge the X-ray is deferred, but it lists it under REUSE, not
under a "MISSING TODAY" flag. The deferred acknowledgement is passive (embedded in
parenthetical qualifiers), not active (a named precondition). This is a documentation
gap in the RFC, not a design flaw — clean-arch r1 §1.5 and rust-systems both confirm
the design can operate on signals 2 and 3 until signal 1 exists.

**DDD consequence:** The primary staleness signal being absent does not affect bounded-
context integrity directly. It affects the staleness trigger ordering. The DDD lens
confirms signal 2 (`last-audited:` staleness, wherever it lives) and signal 3
(on-demand) are sufficient to operate the routine during the burn-down phase. Signal 1's
absence is a tool-delivery dependency, not a doctrine defect.

**Verdict: CONFIRMED, but the RFC needs an explicit precondition callout** (not buried
in table qualifiers) stating signal 1 requires graph-specs feature delivery. This is
consistent with clean-arch's "the RFC can ratify before tooling exists" position.

### C. clean-arch R1 (`.audit/` vs spec H1 placement — DDD angle)

Clean-arch r1 §4 (Risk A) and my r1 §2 Point 1 independently converged on moving
`last-audited:` out of `specs/concepts/`. Clean-arch proposes `.audit/<context>.toml`
(preferred) or Redis. I proposed the same with a pointer stub in H1.

**Does `.audit/` constitute a new bounded context requiring its own `specs/concepts/` entry?**

No, and here is the DDD basis. `secrets.md:1-3` is the direct precedent:
```
# Secrets
A hygiene ledger — not a bounded context — enumerating every secret the orchestrator reads...
```

A `secrets.md` H1 that explicitly says "not a bounded context" is already the pattern
for operational ledgers that live in `specs/concepts/` without being doctrine. But the
key difference is that `secrets.md` is a STATIC record — its content does not change
as a result of fleet execution. `.audit/` content DOES change as a result of fleet
execution (each audit-pass brief writes to it). That is what makes it operational
telemetry, not doctrine.

**Does `.audit/` need a spec?** Only if there are `pub` Rust types that implement it
(per `dialect.md:38-42`: the Rust reader parses `pub struct`, `pub enum`, `pub trait`,
`pub type` at crate root). If `.audit/<context>.toml` is a plain TOML file with no
corresponding Rust type in `crates/`, the graph-specs gate ignores it entirely — no
spec required, no CI obligation. This is the same status as `docs/captain-doctrine.md`
or `docs/dogfood-protocol.md`: operational documents in `docs/`, not in `specs/`.

**Revised recommendation (r2):** `.audit/` should live in `docs/` or at root, NOT in
`specs/`. The `specs/` directory is gated — `dialect.md:1-9`: "Only `specs/concepts/*.md`
is walked by the CI gate." Putting `.audit/` outside `specs/` means no gate obligation,
no concept equivalence requirement, no spec needed. The spec H1 pointer stub (e.g.,
`> Audit: see docs/audit/<context>.toml`) keeps the human discoverability without
making the file gate-visible.

**DDD verdict on clean-arch R1:** `.audit/<context>.toml` at `docs/audit/` is the
correct path. It avoids: (a) leaking operational telemetry into the doctrine layer,
(b) accidentally creating a new gated spec concept, (c) the SDP inversion clean-arch
correctly identified. No new bounded context, no spec needed, no gate impact.

### D. SOLID B1 (vacuous verb protocol — DDD angle)

SOLID r1 §4 Risk 2 raises: "if RECONCILE finds nothing actionable, the brief's reviewer-
claude will flag unapplied verbs (REMOVE/ANCHOR/FENCE) as blockers." SOLID's blocker:
the brief cannot dispatch when RECONCILE finds no drift.

**DDD analysis of "nothing actionable" as an outcome:**

From the bounded-context perspective, "nothing actionable" is a legitimate audit result
— a context can be clean. The zero-dead invariant after a clean pass still holds: the
pass found zero dead items, and the cfdb dead-rule (once writable) confirms zero
violations. But the UPDATE verb always runs: `last-audited:` (or `.audit/<context>.toml`)
is bumped regardless of whether REMOVE/ANCHOR/FENCE produced work. At minimum one verb
always executes.

**Is this sufficient to dissolve SOLID's blocker?** Conditionally yes. The UPDATE verb
always runs, so the brief is never fully vacuous. The question is whether reviewer-
claude's verb-completeness check fires on unapplied REMOVE/ANCHOR/FENCE when they
produce empty results.

This is an operational-protocol question, not a DDD question. The RFC should specify:
vacuous-verb outputs ("REMOVE: (none — zero dead items found)") are valid brief
completions. The DDD lens supports this: a context audit that finds zero drift is a
CLEAN PASS, not a FAILED BRIEF. Forcing remediation verbs to produce work when there
is none to do is an anti-pattern — it would create spurious FENCE rules for already-
clean invariants, manufacturing dead abstractions of the type §5.5 prohibits.

**Verdict: SOLID's blocker dissolves IF the RFC explicitly specifies vacuous-verb
acceptability.** The DDD lens agrees with SOLID that the RFC must add this protocol.
This is a revision to the brief-shape spec (§5), not to the DDD analysis of bounded-
context integrity.

### E. SOLID B2 (predicate-list location — DDD angle)

SOLID r1 §4 Risk 3 proposes that captain-side signal composition should be a predicate
list (`fn(&str, &AuditConfig) -> bool`) to satisfy OCP. SOLID frames this as a code-
structure prescription. The question from the DDD lens: is signal composition a doctrine
concern (belongs in the RFC) or an implementation concern (belongs in the captain code)?

**DDD answer:** Signal composition is an IMPLEMENTATION concern, not doctrine.

The doctrine layer owns concepts and invariants. `specs/concepts/` defines the bounded-
context boundaries. The signal composition is how the CAPTAIN OPERATOR evaluates
whether to dispatch an audit-pass brief — this is application logic, not a concept with
a bounded-context owner. There is no spec for "audit trigger composition"; signal
composition does not need to be in `specs/concepts/`.

The RFC's role is to specify WHAT the three signals are and the ordering rules (any
signal fires → brief dispatches). HOW the captain evaluates them is an implementation
detail. Prescribing a predicate-list Rust pattern in the RFC would couple the RFC to a
specific Rust idiom, making the RFC a design document rather than a doctrine document.

**However:** SOLID's underlying concern (OCP violation in the flat if/else chain) is
valid from a code-quality perspective. The RFC SHOULD acknowledge that signal
composition is open for extension, but should describe the extension MODEL (any
composable signal can fire the brief) rather than a specific Rust pattern.

**Revised DDD position:** The RFC should add one sentence to §4: "The trigger model is
open for extension — any future signal that can be expressed as a predicate (context
× threshold → bool) composes into the existing dispatch without modifying prior
predicates." This states the doctrine; the Rust implementation follows the captain's
existing patterns. The predicate-list pattern SOLID proposes is the correct
implementation of this doctrine — but the RFC owns the doctrine, not the pattern.

---

## 2. Defense of own r1 deltas

### R1 (file scoping) — confirmed with cfdb B1 nuance

My r1 R1 claimed that "owning crates" in §5 and §5.5 is the wrong scope unit because
`orchestrator-types` serves 16 bounded contexts in one crate. The file-path regex
pattern (`i.file =~ '.*lifecycle\\.rs$'`) from `arch-ban-podman-outside-spawner.cypher:
126-133` was cited as the correct implementation.

**Cfdb B1 adds a nuance but does not invalidate R1.** The file-path regex is confirmed
working in cfdb 0.5.0 — `l.file =~ '...'` and `i.file =~ '...'` patterns are used in
all existing rules. The file-level scoping IS expressible today. What cfdb 0.5.0 cannot
express is the ABSENCE of callers — a different problem than scoping.

So R1 remains load-bearing: the RFC must specify file-level scoping rather than crate-
level scoping. When cfdb gains negation syntax (future schema), the dead-rule will be
written with `i.file =~ '.*lifecycle\\.rs$'`, not `i.crate = 'orchestrator-types'`.
The revision is: change "owning crates" to "owning files" in §5 and §5.5, and note
that the file-path regex pattern is the same one used in `arch-ban-podman-outside-spawner.cypher`
(a well-established precedent).

Additionally: cfdb B1 requires adding a second revision alongside R1. The dead-rule
cannot be written TODAY, so the §5.5 acceptance criterion must fall back to:
`cargo clippy --workspace --all-targets -- -D warnings -D dead_code && cargo machete`
until cfdb's schema supports negation. The file-level scoping revision (R1) and the
schema-gap acknowledgement (from cfdb B1) together constitute the complete §5.5 fix.

**Attack anticipated from other lenses:** rust-systems may argue that clippy's
`-D dead_code` is workspace-wide, not per-context, so the interim acceptance criterion
cannot deliver per-context isolation. This is correct — it is the inherent limitation
of the interim path. The per-context isolation property of the dead-rule is a property
the cfdb cypher rule can deliver (via `i.file =~ ...` scoping) that the interim clippy
path cannot. The RFC should acknowledge this explicitly rather than treating the
interim as equivalent to the final.

### R2 (homonym ESCALATE pre-wiring) — defends against SOLID SRP

A likely SOLID critique: adding ESCALATE routing to the REMOVE verb expands the brief's
SRP. The brief already conflates measurement with remediation (SOLID r1 §4 Risk 2);
adding a routing decision (ESCALATE vs REMOVE) adds a third concern.

**DDD counter-argument:** ESCALATE is NOT a third concern — it is a GUARD on the REMOVE
verb, not a separate responsibility. The reasoning:

1. The REMOVE verb in the brief shape is "remove every dead code/concept/abstraction
   surfaced." The homonym guard is a pre-condition check: "IS this item actually dead,
   or does it appear dead because it is a deliberate cross-context homonym?" The check
   is part of the REMOVE verb's definition, not a new verb.

2. The verb-coverage-harvest RFC §4 already established the homonym guard as part of
   the X-ray's MEASUREMENT step ("the X-ray DETECTS and ESCALATES"). In the audit-pass
   brief, the RECONCILE step (measurement) performs the same detection. ESCALATE is the
   output of RECONCILE for the homonym case, not a separate remediation step.

3. From a bounded-context perspective: the decision "is this item dead or is it a
   deliberate homonym" is owned by the SPEC's bounded-context doctrine. The audit-pass
   is a conformist consumer of the spec's "Distinct from..." callouts. When the spec
   says "Distinct from `validators::Finding`" under `## Finding`, the RECONCILE step
   reads this and classifies the item as a homonym, not as dead. The ESCALATE output is
   the correct DDD response: "this requires council deliberation on context ownership."

4. The three confirmed homonyms (XC-01/02/04) are live risks for the first three audit
   passes. Without pre-wiring, the coder agent has no doctrine basis to route them
   differently from dead items. The ESCALATE clause is the doctrine basis.

**Bottom line for SOLID:** ESCALATE belongs in the brief shape's REMOVE verb definition
because it NARROWS the REMOVE verb's scope (items that are ambiguously dead are NOT
removed unilaterally). It is a SRP-preserving constraint, not a SRP violation.

### R3 (`last-audited:` placement) — now aligned with clean-arch

My r1 R3 proposed the `.audit/<context>.toml` path as the preferred option. Clean-arch
r1 §4 Risk A independently arrived at the same recommendation for different reasons
(SDP inversion vs bounded-context ownership). The two lenses are now aligned.

**SOLID's position** (r1 §3): SOLID accepts `last-audited:` inline in H1 with a
machine-parseable format. SOLID frames this as an EXTEND with zero collision (confirmed:
no existing `last-audited` in any spec). This is the minority position.

**DDD defends `.audit/` against SOLID:** SOLID's acceptance of inline metadata rests on
the observation that it does not affect graph-specs equivalence checking (SOLID r1
§3 EXTEND). This is correct — graph-specs ignores H1 blockquotes. But "graph-specs
ignores it" does not resolve the bounded-context ownership question: WHO owns the
`last-audited` field? The captain reads it; the fleet writes it. The spec's bounded-
context owns its doctrine; it should not own operational state written by the fleet.

The DDD counterargument to inline placement stands: a spec for `brief_lifecycle` that
has `last-audited: 2026-05-23 (brf_work_42)` in its H1 is carrying operational state
about the audit routine, not about the brief lifecycle bounded context. Future coder
agents reading `brief_lifecycle.md` would see this field as part of the spec's
authoritative content — which it is NOT. Moving it to `docs/audit/brief_lifecycle.toml`
makes the separation clear: the spec file describes the concept; the audit file records
maintenance state.

---

## 3. Final r2 verdict

**RATIFY WITH REVISIONS** — same verdict as r1, but the revision list expands to 5
required and 2 non-blocking, incorporating B1 and B2 findings.

### Required revisions (load-bearing — unchanged from r1, with cfdb B1 additions)

**R1 — §5 and §5.5 scope: "owning files" not "owning crates"**
(unchanged from r1; cfdb B1 confirms file-path regex works today at
`arch-ban-podman-outside-spawner.cypher:126-133`)

**R2 — Homonym ESCALATE in REMOVE verb**
(unchanged from r1; defended above against SOLID SRP critique)

**R3 — `last-audited:` placement decision**
Specific resolution: `docs/audit/<context>.toml` (NOT in `specs/`). This is the
clean-arch and DDD consensus position. SOLID's inline option is noted as the minority
path; if the council adopts it, `specs/dialect.md:32-36` must gain an acknowledgement
sentence.

**R4 (NEW — from cfdb B1) — §5.5 acceptance criterion must acknowledge cfdb schema gap**
The line `cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry` cannot
produce correct results today. The interim acceptance criterion is:
```
bash scripts/arch-check.sh
&& cargo clippy --workspace --all-targets -- -D warnings -D dead_code
&& cargo test --workspace
&& cargo machete
```
The cfdb dead-rule (`dead-<context>.cypher`) becomes MANDATORY when cfdb schema supports
negation or adds populated CALLS edges. The RFC should add a "precondition" callout
in §5.5: "The cypher dead-rule form requires cfdb schema version N.x with negation
support or populated CALLS edges. Until then, the clippy+machete interim applies."

**R5 (NEW — from B2) — Signal 1 (X-ray) must be named as an explicit precondition**
The RFC should add a named precondition box in §4: "PRECONDITION: Signal 1 requires
`graph-specs report --verb-coverage` (RFC-verb-coverage-harvest §4 delivery). Until
delivered, the burn-down operates on signals 2 and 3 only." This makes the dependency
visible at the section level, not buried in a table qualifier.

### Non-blocking (address in synthesis)

**N1 — Vacuous verb protocol (SOLID B1)**
RFC §5 should specify: "REMOVE/ANCHOR/FENCE may produce empty outputs ('(none found)')
when RECONCILE finds no drift; the brief completes on the UPDATE step minimum." This
removes the reviewer-claude blocker without changing the brief shape.

**N2 — Signal composition extension model (SOLID B2)**
RFC §4 should add: "The trigger model is extensible — any predicate (context, config →
bool) composes into the dispatch without modifying prior predicates." This states the
OCP doctrine without prescribing a specific Rust pattern.
