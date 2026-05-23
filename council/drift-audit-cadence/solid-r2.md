# SOLID lens — r2: adversarial
Date: 2026-05-23
Lens: solid
Round: 2 (read all 3 other r1s)

---

## 1. Cross-attack dispositions

### A. rust-systems B1 — SDP failure or solvable?

rust-systems §1.6 and Risk R1 establish the concrete blocker:

> "The absence-of-edge query direction is wrong in the current schema
> (`:INVOKES_AT` is caller→callsite, not callee←callsite; finding
> zero-caller items requires the callee side). The Cypher subset at
> cfdb 0.5.0 does not support IS NOT NULL or confirmed sub-query
> negation patterns." (`rust-systems-r1.md:109-113`)

And:

> "`cfdb violations --rule .cfdb/queries/dead-*` cannot produce correct
> results today" (`rust-systems-r1.md:112`)

**Does this make RFC §5.5 an OCP violation?**

The §5.5 zero-dead invariant is a DOCTRINE RULE. It says: audit-passes
must remove dead items. The ENFORCEMENT mechanism (the cfdb dead-rule) is
a TOOL CAPABILITY question. OCP asks: if the mechanism must change, does
the contract change? No — the contract ("remove dead items") is unchanged
regardless of whether the fence uses cfdb cypher, clippy lint flags, or a
grep. The invariant is open to different enforcement mechanisms without
the invariant itself changing. This is the correct OCP application: the
RFC defines the contract, not the implementation of the enforcement fence.

**Does it make this an SDP failure?**

SDP: depend in the direction of stability. The RFC's §5 acceptance command
CURRENTLY reads:
```
cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry   # §5.5
```
This is the RFC depending on a cfdb capability that does not exist. In
strict SDP terms: the RFC (a doctrine document, stable) depends on cfdb
schema (volatile, still evolving). If cfdb 0.5.0 cannot express the query,
the acceptance criterion is unexecutable today.

However: the SDP framing here conflates a SPECIFICATION DOCUMENT with a
DEPLOYABLE COMPONENT. The RFC is not a Rust crate with a `Cargo.toml`;
it has no compile-time dependency. The SDP violation is at the FIRST
AUDIT-PASS BRIEF level, not the RFC level. The brief's acceptance command
references a cfdb capability that is currently vapor. That brief — not
the RFC — is the unit with the SDP exposure.

**The correct disposition:** rust-systems identifies a GENUINE BLOCKER
on the first brief that tries to land a dead-rule, not on the RFC's
ratification. The RFC must acknowledge this explicitly (as rust-systems
Revision 1 requires), but the RFC itself does not become SDP-invalid.

**My revision to my r1:** my r1 assumed the dead-rule was writeable today
and analyzed risks around it. rust-systems proves the rule is unwriteable
at cfdb 0.5.0. I upgrade rust-systems Revision 1 to BLOCKING on the RFC
itself — not just on the first brief — because RFC §5.5 acceptance command
cites `cfdb violations --rule .cfdb/queries/dead-*` as the normative
acceptance criterion. An RFC whose normative acceptance criterion is
unexecutable is a specification defect. The RFC must include an explicit
"until cfdb supports reverse-caller queries, the dead-item check is
performed via `cargo clippy --workspace --all-targets -- -D dead_code -D
unused && cargo machete`" with a named cfdb schema precondition for the
cypher rule upgrade.

**Concrete text the RFC needs at §5.5:185-190:**
> "Until cfdb adds reverse-caller edges (`:CALLED_BY`) or sub-query
> negation, the dead-item detection relies on: `cargo clippy --workspace
> --all-targets -- -D dead_code -D unused && cargo machete`. The cfdb
> dead-rule format (`dead-<context>.cypher`) is the target state; the
> acceptace command upgrades to the cypher rule when cfdb's schema supports
> absence-of-edge queries in the callee direction."

This is not a rejection of the dead-rule concept — it is honest sequencing
of a two-phase implementation.

---

### B. rust-systems B2 — RFC should split?

rust-systems Revision 2 states:

> "The `graph-specs report --verb-coverage` X-ray (RFC §4 signal 1) does
> not exist (§1.1). Until RFC-verb-coverage-harvest ships, §4 operates on
> signals 2 and 3 only." (`rust-systems-r1.md:515-520`)

clean-arch §1.5 confirms: "The only functional trigger today is signal 3:
on-demand operator invocation."

**ISP analysis of the trigger model with only one signal working:**

If signal 1 (X-ray) is vapor and signal 2 (staleness) requires `last-audited:`
which does not yet exist in any spec, then for the first N audit-pass PRs
(before any `last-audited:` field exists), BOTH signals 1 and 2 are non-functional.
Only signal 3 (on-demand) works today.

Does this make the trigger model SRP-violating? My r1 identified the OCP risk
in the captain's composition code. The deeper question is: is the trigger
model coupling the RFC to deferred tooling in a way that makes the trigger
MODEL itself incomplete?

**The answer is: no, but the RFC must be clearer about the degraded-mode contract.**

The RFC §6 already says: "If only this RFC ratifies, the burn-down still
happens — at slower cadence, without the X-ray's targeting precision, and
serially because the metric is hand-derived per pass." This is the RFC's own
acknowledgement of degraded mode. The trigger model's SRP is not violated by
signal-count reduction: signals 1 and 2 are extensions of signal 3 (they
automate what the operator would do manually). The SRP of "dispatch an
audit-pass brief when a context needs auditing" is preserved even when the
decision is made manually.

**Should the RFC split into mechanism-RFC and trigger-RFC?**

This is the cleaner OCP argument: the MECHANISM (§2, §5, §5.5, §6 burn-down)
works today with zero deferred tooling. The TRIGGER MODEL (§4, the staleness
signal, the X-ray signal) is deferred to companion RFCs.

My verdict: a FORMAL SPLIT into two RFCs is not mandatory but would be
cleaner. What IS mandatory is that the RFC's §4 explicitly demarcates:
- "What works today" (on-demand signal 3)
- "What requires RFC-verb-coverage-harvest" (signal 1, the X-ray)
- "What requires first audit-pass completion" (signal 2, staleness — bootstraps
  itself: the first pass writes the `last-audited:` field that signal 2 reads)

The current RFC prose implies all three signals are operational. They are
not. This is the ISP angle: the RFC's trigger model exposes three signals
to the operator but only one is usable on day one. The operator who reads
only §4 believes the full trigger model works. This is misleading.

**Required RFC text addition to §4 (non-optional):**
> "Day-1 operational state: only signal 3 (on-demand) is functional.
> Signal 2 (staleness) becomes functional after the first audit-pass for
> each context lands (bootstrapping `last-audited:`). Signal 1 (X-ray)
> becomes functional when RFC-verb-coverage-harvest delivers
> `graph-specs report --verb-coverage`. The RFC ratifies the mechanism;
> the trigger model activates progressively."

This is a DOCUMENTATION fix, not a structural split. The mechanism-vs-
trigger split would be architecturally cleaner but adds ceremony without
changing the code or brief shape. I support rust-systems Revision 2 as
a required documentation revision, not a structural RFC split.

---

### C. DDD R1 — file-scoping vs SRP envelope

DDD §1.3 identifies a critical finding:

> "`orchestrator-types` is a single crate containing types owned by at
> least 16 bounded contexts." (`ddd-r1.md:67-69`)
>
> "A per-context dead-rule scoped to `orchestrator-types` as a crate would
> fire on items from all 16 contexts." (`ddd-r1.md:79-81`)

DDD §3.2 proposes replacing "owning crates" with "owning files" throughout
§5 and §5.5.

**Does file-scoping change the SRP envelope of the audit-pass brief?**

The 8-verb brief shape's SRP is defined by "one reason to change: a context's
drift." File-scoping tightens this: instead of "all items in crates that
contain some of this context's types," the scope becomes "items in files
that the spec's H1 identifies as canonical source." This is a narrower,
more precise SRP — it does NOT fragment SRP, it SHARPENS it.

**Is "one brief per file" the right granularity?**

No. The correct granularity is ONE BRIEF PER CONTEXT (as RFC §5 specifies),
where the context's scope is defined by FILES, not CRATES. A context that
has three canonical source files (e.g., `brief_lifecycle` spanning
`lifecycle.rs`, `lifecycle_ports.rs`, `lifecycle_redis.rs`) gets one brief
that scopes its dead-rule to those three files via file-path regex. This is:
- SRP-correct: one brief = one context = one reason to change
- DDD-correct: file-level scoping doesn't require re-extracting cfdb per
  file; the workspace extract is already global, scoping is at query time

DDD §4.1 raises the correct cross-context concern:

> "RECONCILE step will encounter code in `daemon.rs` that implements
> brief_lifecycle invariants. These are NOT owned by brief_lifecycle's
> owning files." (`ddd-r1.md:415-420`)

This is a genuine SRP complication: the brief's RECONCILE step must look
beyond the context's owning files to find all implementations of the
context's contracts. But the DEAD-RULE's scope is correctly file-bounded:
items DECLARED in the context's files with zero callers anywhere in the
workspace. "Declared in" and "implements" are orthogonal. A dead-rule for
`brief_lifecycle` asks "are there pub items declared in lifecycle.rs that
nobody calls?" — it does NOT ask "are there implementations of lifecycle
contracts in daemon.rs?" Those are separate queries.

**My endorsement of DDD R1 correction:** DDD's required revision "replace
'owning crates' with 'owning files'" (ddd-r1.md R1) is correct and I adopt
it. This does not change the SRP of the brief; it corrects the scope of the
dead-rule, which is PART of the brief's FENCE verb. SRP is unaffected.

---

### D. DDD R2 — REMOVE-vs-ESCALATE SRP

DDD §3.3 identifies that the REMOVE verb has no homonym exception and
proposes adding an explicit ESCALATE verb for ambiguous H2/H3 matches.

**Does ESCALATE+REMOVE conflate two responsibilities?**

DDD frames it as:
```
REMOVE    <dead code/concept/abstraction>
ESCALATE  <H2/H3 with ambiguous pub-item match (homonym)>
```

The question: is "ESCALATE a homonym to council" the same responsibility as
"REMOVE dead surface," or a different responsibility?

**SOLID analysis (SRP):**

"Remove dead surface" and "flag a split-brain for council resolution" are
different actions with different outputs:
- REMOVE: deletes code or spec content. The PR diff is the deliverable.
- ESCALATE: creates a new issue or files a council request. No deletion happens.

A verb that can produce either a deletion or an escalation depending on what
it finds is NOT SRP-clean if those two outcomes require different downstream
processes. The coder agent executing REMOVE must know: "did I find a dead
item, or a homonym?" and choose between deletion and escalation. That is two
responsibilities in one verb.

**However:** the DDD lens and I both agree that the distinction matters, but
we arrive at different prescriptions. DDD says ADD an ESCALATE verb to the
brief shape. I say that ESCALATE is a guard condition on REMOVE — not a
separate verb in the brief template:

```
REMOVE    <every dead code/concept/abstraction surfaced>
          GUARD: if the surfaced item is a homonym (H2/H3 with >1 divergent
          pub-item match), ESCALATE instead of removing — per RFC-verb-coverage-
          harvest §4. Escalation creates a tracking issue; removal does not fire.
```

This keeps REMOVE as the single verb with a named guard clause. The coder agent
gets explicit doctrine: "check for homonyms first; if found, the brief's REMOVE
fires its ESCALATE branch." Downstream, the PR contains either a deletion or
an issue-creation, not both.

**SRP verdict:** adding ESCALATE as a SEPARATE verb to the brief template
does NOT fragment SRP further — it makes the two outputs explicit. But it
creates a brief template that has 9 verbs instead of 8, where the 9th verb
fires contingently. This is more honest about what the pass can produce.

I endorse DDD's homonym guard requirement (ddd-r1.md R2) as BLOCKING.
The specific mechanism — separate verb vs. guard clause on REMOVE — is
a synthesis-level formatting decision. Either works; the key invariant is:
the brief template must make homonym escalation explicit so the coder agent
cannot REMOVE a split-brain by following REMOVE without reading the guard.

---

### E. clean-arch R1 — `.audit/<context>.toml` vs layer cake

Three lenses converged on rejecting `last-audited:` in `specs/concepts/`:
- clean-arch (SDP inversion: doctrine layer written by fleet, an outer layer)
- DDD (bounded-context ownership: audit telemetry is the audit routine's
  state, not the spec's)
- My r1 (I endorsed `.audit/<context>.toml` in Point 4 / B3)

**Where does `.audit/<context>.toml` fit in agentry's layer cake?**

The layer cake from clean-arch §4 Risk A:
```
Innermost:  specs/concepts/*.md  (doctrine — WRITE-ONCE by captain/council)
Middle:     crates/*             (code — written by fleet briefs)
Outer:      Redis state, brief envelopes, orchestratord  (runtime)
Outermost:  bin/captain.rs       (operator entry point)
```

`.audit/<context>.toml` is NOT doctrine (it is operational telemetry).
It is NOT runtime state (it must survive Redis restarts — hence not Redis).
It is NOT code (it has no compiler involvement).

The closest existing precedent: `docs/public_api_allowlist.toml`. That file is:
- In `docs/`, not `specs/`
- Written by both fleet (future audit-pass) and operator (manual entries)
- Read by the pre-commit gate (`crates/coder-precommit/`)
- Plain TOML, not a spec doc, not a Rust crate

`.audit/<context>.toml` fits the same slot: an operational artifact in a
non-doctrine directory, written by fleet, read by captain. Location: `.audit/`
(new directory, parallel to `.cfdb/` which is also a non-code, non-spec,
operational artifact directory).

**SDP direction check:**
- `.audit/*.toml` is written by fleet briefs (outer layer) ✓
- `.audit/*.toml` is read by the captain CLI (outermost layer) ✓
- `specs/concepts/*.md` is NOT written by fleet ✓ (preserved)
- Dependency: captain reads `.audit/` (stable direction: outer → inner) ✓

This is SDP-clean. The `.audit/` directory is at the SAME stability level
as `.cfdb/` — both are tools-output-adjacent artifacts that the captain
reads for decision support. The Dependency Rule is satisfied.

**The layer-cake fit is:** `.audit/` is an OPERATIONAL ARTIFACT layer,
parallel to `.cfdb/`, sitting between the code layer and the operator layer.
Neither doctrine (specs/) nor runtime (Redis) nor code (crates/) — a
purpose-built operational ledger. clean-arch §4 Risk A's recommended
`.audit/<context>.toml` is the correct answer, and it fits the existing
layer cake without distorting any layer boundary.

---

## 2. Defense of own r1 deltas

### B1 (vacuous verb protocol)

The anticipated counter-argument: "Every pass always lands an UPDATE
(last-audited bump), so no verb is truly empty."

This is correct but misses the concern. UPDATE always fires — agreed. The
vacuous-verb problem is not with UPDATE. It is with REMOVE, ANCHOR, and FENCE.

Concretely: a context that has zero dead items, zero unanchored invariants,
and zero unfenced invariants produces:
- REMOVE: nothing to remove
- ANCHOR: nothing to anchor (all invariants already anchored from prior passes)
- FENCE: nothing to fence

The reviewer-claude's verb-completeness check (dogfood-protocol.md:113-116)
verifies that "every CREATE/UPDATE/REPLACE/DELETE/MOVE verb in the task body
landed in the diff." A coder pre-commit self-review that produces a diff with
only `UPDATE specs/concepts/X.md: last-audited: 2026-05-23` for an 8-verb
brief would be flagged as having unapplied REMOVE, ANCHOR, FENCE verbs.

The fix is not to remove those verbs from the template (the pass must
ATTEMPT them). The fix is a protocol: "If a measurement verb produces no
findings, the corresponding remediation verb is satisfied by a no-op
commit comment: `-- REMOVE: no dead items found in this context`." The
reviewer-claude prompt must be updated to recognize no-op completions as
valid satisfactions of the verb.

This is STILL a required revision. The UPDATE-always-fires argument does
not address it. My r1 finding stands.

---

### B2 (predicate-list pattern)

The anticipated counter-argument: "A predicate-list is an implementation
prescription — the RFC operates at doctrine level, not code level."

This is a legitimate pushback. Let me examine it carefully.

My r1 proposed: "the RFC should prescribe that the captain's signal
evaluation is a list of `fn(&str, &AuditConfig) -> bool` predicates."

clean-arch §2 contested-point-2 is more careful: "The 'trigger composition'
the RFC describes is a human decision loop, not a code loop." (clean-arch-r1.md:128)

If clean-arch is correct that signal composition is OPERATOR JUDGMENT, then
there is no captain code to make OCP-compliant. The operator reads the X-ray,
decides, issues `captain dispatch`. No predicate list. No OCP question.

I partially concede this. The OCP concern I raised in r1 was predicated on
"the captain evaluates signals programmatically." If the captain is purely
on-demand (clean-arch's finding from captain.rs:40-196), the OCP concern
evaporates.

However: the RFC §4 says the captain composes signals. If ANY future work
makes this composition programmatic (e.g., `captain audit-queue` subcommand
as rust-systems proposes), the OCP violation materializes at that point.
The RFC should preemptively specify: "if a programmatic audit queue is
added in a future RFC, it must implement signal composition as a
pluggable-predicate list, not a hardcoded if/else chain."

**Revised position:** my r1 B2 revision is DOWNGRADED from blocking to
advisory. The correct framing is: document the OCP constraint as a design
rule for any future `captain audit-queue` implementation. Remove from the
RFC's required revisions; add as a note in §4's operator-protocol doc.

---

### B3 (threshold N location)

Both rust-systems (Point 4: `const AUDIT_STALENESS_MONTHS: u32 = 6` in
captain source) and my r1 (AuditConfig field pattern) converge on: threshold
N must leave RFC prose and live in code or config.

rust-systems argues AGAINST the config-field approach:

> "adds a runtime-config field for what is a doctrine constant, blurring
> the config/doctrine boundary. `configuration.md` describes Config as
> 'runtime configuration' — audit cadence is architectural policy, not
> deployment-specific runtime config." (`rust-systems-r1.md:196-200`)

This is a stronger argument than my r1 acknowledged. The `DreamingConfig.idle_seconds`
analogy I cited IS a runtime concern (how many seconds before the fleet is
considered idle changes per deployment). Audit staleness is an architectural
policy: "6 months of no audit is too long." This is doctrine, not deployment.

`rust-systems`'s proposed `const AUDIT_STALENESS_MONTHS: u32 = 6` in
`captain.rs` or `audit_policy.rs` is the correct home:
- A `const` change requires a code PR, which documents the policy decision
  in the commit history
- Not operator-overridable per deployment (correct: policy is doctrine, not tuning)
- Grep-discoverable: `grep -r AUDIT_STALENESS` finds it

I revise my B3: the correct host is a `const` in a named Rust source location,
NOT an environment-variable-overridable config field. I adopt rust-systems'
position. The `AuditConfig` struct I proposed in r1 is wrong (too configurable
for a doctrine constant).

**New formulation for the required revision:** RFC §4's "default 6,
council-ratifiable" becomes: "The staleness threshold is a named `const
AUDIT_STALENESS_MONTHS: u32 = 6` in `crates/orchestrator-runtime/src/bin/
captain.rs` (or a dedicated `audit_policy.rs`). Changing it requires a
code PR whose commit message records the council decision. No env-var
override — this is doctrine, not runtime tuning."

---

## 3. Final r2 verdict

**RATIFY WITH REVISIONS**

The r1 verdict stands. The r2 adversarial pass upgrades rust-systems Revision 1
to BLOCKING on the RFC itself (not just on the first brief), clarifies the
operator-vs-code composition question, and refines the threshold-N location.

### Blocking revisions (r2 additions/upgrades)

**R-A (upgraded from rust-systems R1):** RFC §5.5's acceptance command
`cfdb violations --rule .cfdb/queries/dead-*` is unexecutable at cfdb 0.5.0.
The RFC must specify the two-phase implementation:
- Phase 1 (today): `cargo clippy --workspace --all-targets -- -D dead_code
  -D unused && cargo machete` as the dead-item check
- Phase 2 (when cfdb adds `:CALLED_BY` reverse edges or sub-query negation):
  the named `dead-<context>.cypher` rule format becomes the normative gate
  The RFC must name this as an explicit cfdb precondition, not a footnote.

**R-B (confirmed from r1, sharpened by DDD):** Replace "owning crates" with
"owning files" in RFC §5:141 and §5.5:207-213. The file-level scope is correct
for the dead-rule given `orchestrator-types`'s 16-context structure. This is
a load-bearing correction; without it, every dead-rule for a context whose
types live in `orchestrator-types` would be a cross-context rule.

**R-C (DDD R2, endorsed):** Add an explicit homonym guard to the REMOVE verb
(RFC §5:144), referencing RFC-verb-coverage-harvest §4 by name. The three
confirmed split-brains (XC-01/02/04) WILL surface in audit passes touching
`registry.md`, `review.md`, `agent_contract.md`. Without the guard, a coder
agent following REMOVE without reading a companion RFC will delete rather
than escalate.

**R-D (from r1, upgraded by rust-systems B2):** RFC §4 must explicitly state
the day-1 operational state of the trigger model: only signal 3 (on-demand)
is functional; signal 2 bootstraps after the first pass; signal 1 requires
RFC-verb-coverage-harvest delivery. The current RFC implies all three signals
are operational. This is misleading documentation.

**R-E (threshold N, r1 revised):** RFC §4's "default 6, council-ratifiable"
must become a named `const` in Rust source, NOT an AuditConfig env-var field.
The threshold is architectural doctrine, not runtime tuning. A `const`
requires a PR to change, providing the audit trail the RFC's "council-ratifiable"
language implies.

### Non-blocking (advisory)

- **r1 B2 (predicate-list OCP) downgraded:** if captain composition is
  operator-mediated (clean-arch finding), no predicate-list is needed now.
  Document the OCP design constraint as a note for future `captain audit-queue`
  implementation.

- **clean-arch R3 (anchor meta-check):** the first audit-pass PR must include
  a bidirectional meta-check (`arch-ban-dangling-inv-anchor.cypher`) so that
  INV-* anchors without fence back-links fail CI. This should be ADDED to the
  RFC §5 brief verb list or §5's acceptance command explicitly, even if
  clean-arch called it non-blocking. The zero-dead invariant is not enforced
  on the anchor layer itself without it.

- **clean-arch R2 (dead-rule naming):** `arch-dead-<context>.cypher` naming
  convention + dedicated loop in `arch-check.sh` to avoid double-invocation
  of dead-rules under the existing `*.cypher` glob. This is a concrete
  delta the RFC must specify, as clean-arch notes — closer to blocking than
  the clean-arch r1 assessment suggests.

- **rust-systems Revision 4:** add `cargo machete` to the steady-state
  acceptance command. 0.103s cost, catches `serde_yaml`-class dead dependencies
  that cfdb item-level rules miss. Cheap; should be endorsed.

- **DDD R3 / r1 B3 convergence:** the `.audit/<context>.toml` artifact
  (DDD §3.4, clean-arch §4 Risk A) is the council-converged location for
  `last-audited:` metadata. Three lenses agree. Synthesis should ratify this
  as the decided location, removing the RFC's open "council must decide."

### Remaining open question for synthesis

**Can the zero-dead acceptance criterion be satisfied at first-pass time?**
If cfdb cannot express the dead-rule (R-A), and clippy's `dead_code` lint
fires on things that the first audit-pass legitimately creates as new
surface (ANCHOR + FENCE create new items in the same PR), then the interim
acceptance criterion must also allow new items to satisfy the "just created,
not yet called" exception in the same PR. This is an edge case — new cfdb
rule files are not Rust items and are not in the `dead_code` lint scope —
but new `INV-*` anchor text in spec files that is not yet cited in a fence
could trigger a false-positive in the zero-dead conceptual check if the
cfdb rule runs before the fence is written. The audit-pass brief must
guarantee that ANCHOR and FENCE land in the same commit, so the
anchor-without-fence state never exists in the final diff. This is a
brief-authoring discipline note, not a structural RFC change.
