# Clean Architecture lens — r2: adversarial
Date: 2026-05-23
Lens: clean-arch
Round: 2 (read all 3 other r1s)

---

## 1. Cross-attack dispositions

### A. rust-systems B1 — composition-root impact of the dead-rule schema gap

rust-systems §1.6 is correct and load-bearing. The cfdb 0.5.0 schema has
`(caller:Item)-[:INVOKES_AT]->(cs:CallSite)` (confirmed: `arch-ban-unwrap-in-prod.cypher:34`,
`arch-ban-parse-target-repo-free-fn.cypher:40`). There is no reverse `:CALLED_BY` edge. Finding
"Items with zero inbound callers" requires either (a) sub-query negation on `callee_path` or (b)
a reverse edge that does not exist.

The workaround pattern `MATCH (i:Item) WHERE NOT EXISTS { MATCH (:Item)-[:INVOKES_AT]->(cs:CallSite) WHERE cs.callee_path = i.name }` uses sub-query negation; rust-systems reports this untested at rev `70039de`. The schema gap is real.

**Clean-arch verdict on composition-root impact:**

The gap does NOT push the dead-rule into a new crate or a second composition root. It pushes it
into an INTERIM MECHANISM within the existing composition root. Three clean options, in order of
composition-root cleanliness:

1. **`clippy -D dead_code` in the acceptance command (preferred interim).** `cargo clippy
   --workspace --all-targets -- -D warnings -D dead_code` runs inside the existing acceptance
   command pattern. It catches zero-caller pub items via the compiler's own dead-code analysis.
   No new tool, no new binary, no new glob in `arch-check.sh`. The composition root is unchanged
   in structure. Limitation: compiler dead_code lint does not distinguish "dead in production but
   alive in tests" (rust-systems §Point 7 — test callers count).

2. **`cargo machete` step in acceptance command (complementary).** Catches dependency-level dead
   weight (`serde_yaml` at `orchestrator-runtime/Cargo.toml:55` — confirmed by rust-systems §1.5).
   Again, zero composition-root change. Limitation: dependency-level only, not item-level.

3. **cfdb sub-query negation (deferred to cfdb schema bump).** When cfdb adds either `:CALLED_BY`
   reverse edges or sub-query negation, the `dead-<context>.cypher` rule can be written as
   originally specified in RFC §5.5. This is the permanent path. The gap is a PRECONDITION on
   cfdb's upstream, not a composition-root redesign.

**The composition root is NOT violated by either the gap or the workaround.** The interim is a
one-line addition to the acceptance command (`-D dead_code`); the permanent path is a new `.cypher`
file dropped into the existing glob. Neither creates a second orchestrator.

**I disagree with any lens that would create a new local tool to work around this gap.** RFC §8
explicitly says "no second spec parser" and "no new tool." A local dead-item scanner script that
reimplements cfdb's caller-graph logic would violate both: it reparses code that cfdb already
indexes, manufacturing a split-brain between the dead-item tool and cfdb. The workaround must stay
inside existing mechanisms: clippy lint flags + cargo machete.

**Required RFC revision from this finding:** RFC §5 acceptance command must be revised per
rust-systems Revision 1. The clean-arch-specific formulation: the interim acceptance MUST run
inside `scripts/arch-check.sh` as a new step (not as a separate script), preserving the single
composition root. The revised arch-check.sh line reads:

```bash
echo "==> dead code interim check (cfdb schema pending :CALLED_BY support)"
cargo clippy --workspace --all-targets -- -D warnings -D dead_code
cargo machete --workspace 2>/dev/null || true  # best-effort; machete may not be in CI image
```

When cfdb adds the reverse edge, this step is DELETED and replaced by the dead-rule glob —
that deletion is itself the `retire-when:` predicate event. This is the clean-arch-consistent
path: the interim grep/lint lives in the composition root under a named precondition, converts to
a cypher rule when the capability arrives, and the conversion is auditable.

### B. rust-systems B2 — trigger composition under X-ray absence

rust-systems §1.1 confirms `graph-specs report --verb-coverage` does not exist at the pinned
rev `ecaedb9`. This is not contested — the RFC acknowledges the X-ray is deferred.

**Does this change my r1 stance on captain god-object risk?**

My r1 said: "trigger composition is operator-mediated judgment, no new code unit needed." That
position stands, and the X-ray absence makes it stronger, not weaker. Reason:

With the X-ray present, there is at least a METRIC the captain could read programmatically
(signal 1 = state-based). Without it, the only functional signals are:
- Signal 2 (staleness): pure date arithmetic on `last-audited` field — readable by the
  captain as a file parse, no new infrastructure
- Signal 3 (on-demand): CLI argument — already supported

The trigger composition WITHOUT the X-ray is simpler than with it: the captain reads staleness
dates, sorts contexts by "never audited first, then oldest-first," and dispatches. This is
two stdlib calls (`fs::read_to_string` + `str::parse::<NaiveDate>()`). It does NOT warrant a new
subcommand or a new crate.

**The god-object risk increases only when signal 1 arrives.** At that point, the captain must
parse X-ray output (a structured report from graph-specs) and compose it with staleness. THAT
composition could grow into a fat `Cmd::AuditQueue` subcommand if not carefully scoped. But that
is a future concern — when signal 1 ships, the first PR that adds it must be scoped to thin
threshold evaluation only (per SOLID's predicate-list pattern recommendation, which I endorse
below in §E).

**Captain god-object risk assessment today:** N=7 subcommands, one of which (Decide) has 3 sub-
subcommands. Adding an `AuditQueue` subcommand = N=8. Still well below god-object threshold.
The risk is NOT the subcommand count; it is whether threshold evaluation creeps into a long
blocking operation (parsing X-ray output + reading Redis + dispatching + monitoring). That
creep must be prevented at the design level: signal evaluation is a PURE FUNCTION (input:
metric values and dates → output: bool), dispatch is a separate step. The RFC §4 architecture
is correct; the implementation contract must state the pure-function requirement.

### C. DDD R1 — file-scoping registry concerns

DDD §1.3 correctly identifies `orchestrator-types` as a 16-context mega-crate. A dead-rule
scoped to "all of orchestrator-types" would fire across all 16 contexts — a cross-context
rule masquerading as a per-context rule.

DDD's proposed fix: file-path regex filtering via `i.file =~ '.*orchestrator-types/src/lifecycle\\.rs$'`.
This is the correct mechanism — all existing cfdb rules use `i.file` regex for scoping
(e.g., `arch-ban-podman-outside-spawner.cypher:126-133`).

**Clean-arch concern: does file-scoping require a "context → owning files" registry?**

No. The registry already exists implicitly in the spec files themselves. Every spec's H1 cites
its owning implementation files in the bounded-context prose (e.g., `brief_lifecycle.md:3-5`
cites `crates/orchestrator-types/src/lifecycle.rs`). The audit-pass brief's QUERY step reads
the spec H1 to identify owning files before authoring the dead-rule. There is no new registry
artifact; the spec is the registry.

**BUT this creates a composition-root coupling the RFC does not acknowledge.** The per-context
dead-rule's `i.file` regex is DERIVED FROM the spec's H1 file citations. If the spec H1 is
wrong (stale file path after a rename), the dead-rule silently scopes to a nonexistent path and
produces no violations — it becomes vacuously passing, not failing. This is a false-negative,
not a false-positive (the zero-dead invariant is weaker than believed, not noisier).

**Proposed mitigation at the composition root:** add an assertion in `arch-check.sh` that
verifies each dead-rule's file regex matches at least one file in the workspace. This is a
`find . -name '*.rs' | grep -P <regex>` check per dead-rule, run after cfdb extract. It does
NOT reparse specs; it only validates that the regex in the dead-rule is live. This is a new
step in arch-check.sh (inside the existing composition root) and costs a single `find` per
dead-rule — negligible at 38-spec scale.

**The RFC needs to add this to the dead-rule file header convention:** each `arch-dead-*.cypher`
must carry a `// Owning files: <path1>, <path2>` header field (alongside the existing `// Spec
source:` field). arch-check.sh validates that the `Owning files:` paths exist. This extends the
existing header convention without creating a new registry artifact.

### D. DDD R2 — escalation path duplication

DDD's contested point: the REMOVE verb in RFC §5 has no homonym exception, and the three
confirmed split-brains (XC-01/02/04 from the spec-consistency-audit) would be incorrectly
auto-resolved by a REMOVE instruction.

DDD proposes adding an explicit ESCALATE routing in the REMOVE verb, citing the verb-coverage-
harvest §4 homonym guard.

**Clean-arch assessment: this is NOT a second escalation path; it routes to the existing one.**

The existing escalation mechanism is `/pre-council` (RFC §5 last paragraph: "a `/pre-council`
step inside the brief, lens count derived from the context's complexity, before any
`enforced-by:` lands"). The REMOVE verb's homonym exception should route to THIS mechanism, not
create a parallel one.

**The clean architectural wiring:**

```
REMOVE    <dead items> — SEE HOMONYM GUARD
ESCALATE  <H2/H3 with ambiguous pub-item match>
          → /pre-council <context> <homonym-id>
          → council/audit-pass-<context>-<date>/ (per RFC §5 council-fan-out pattern)
```

This reuses the existing `/pre-council` and the `council/` directory structure the RFC already
prescribes for fence ratification. No second escalation path. The council fan-out IS the
escalation path — the ESCALATE verb in the brief shape is a pointer to it, not a new mechanism.

**DDD R1's concern is valid; the fix is a one-sentence addition to RFC §5:**

```
REMOVE    <every dead code/concept/abstraction surfaced>   (step 0.5 — §5.5)
          Exception: items with ambiguous cross-context pub-item matches (homonyms)
          route to ESCALATE → /pre-council, not REMOVE.
```

This closes the gap without a new escalation path and without violating the composition-root
single-orchestrator invariant. The council fan-out is already defined in §5; the ESCALATE verb
is a routing decision inside the brief, not a new system capability.

### E. SOLID B2 — predicate-list pattern: doctrine vs implementation

SOLID §Risk 3 proposes that RFC §4 prescribe a predicate-list composition pattern for the
captain's signal evaluation:

```rust
let predicates: &[fn(&str, &AuditConfig) -> bool] = &[
    xray_above_threshold,
    staleness_exceeded,
    on_demand_requested,
];
if predicates.iter().any(|p| p(context, cfg)) { dispatch_brief(context); }
```

**Clean-arch verdict: this is correct in principle, but the prescription belongs in DOCTRINE,
not in the RFC.**

The RFC is a doctrine document describing the MECHANISM and SHAPE of the audit-pass. Prescribing
a specific Rust function pointer array pattern is an IMPLEMENTATION decision that belongs in the
captain crate's implementation brief, not in the ratified RFC. The RFC's composition-root
principle says: "one orchestrator, no second entry point." The predicate-list pattern is one
correct implementation of that principle. A flat if/else chain is another. Both satisfy the RFC's
architectural constraint.

**However, SOLID is right that if the RFC is silent on OCP, the first implementation will be an
if/else chain.** The appropriate RFC addition is a CONSTRAINT, not an implementation prescription:

> "The captain's signal evaluation MUST be additive: adding a fourth signal must not require
> modifying the evaluation loop that dispatches briefs. The implementation MAY be a predicate
> list, a strategy table, or any other OCP-compatible pattern. An if/else chain that must be
> edited per new signal is forbidden."

This is doctrine (an architectural constraint on the evaluation loop) not implementation. It
goes in §4 as a sub-constraint on "Captain composes." The SOLID predicate-list pattern is one
VALID implementation of this constraint — it should be cited in the RFC as the recommended
pattern but not mandated at the code level.

**Where does the prescription land?** In the first brief that implements `captain audit-queue`
(or equivalent), the brief's issue_body should include:

```
CREATE crates/orchestrator-runtime/src/audit_policy.rs:
  - const AUDIT_STALENESS_MONTHS: u32 = 6
  - fn evaluate_signals(context: &str, cfg: &AuditPolicy) -> bool
    (predicate-list impl, documented to be additive)
```

The RFC names the constraint; the brief names the implementation. This is the correct separation.

---

## 2. Defense of own r1 deltas

### R1 — `.audit/<context>.toml` vs Redis (defending against spec-first CREATE objection)

**Anticipated objection:** "`.audit/<context>.toml` is a CREATE without spec-first justification.
DDD's own §3.4 acknowledges it needs spec-first evidence. The evidence is thin: DDD says 'zero
hits for `last.audited` across specs' — but that absence proves no owner exists, not that the
CREATE is justified."

**Defense:**

The spec-first CREATE bar has three conditions (CLAUDE.md spec-first discipline):
1. Spec-grep returns zero owners for the concept — **SATISFIED**: zero hits for "audit record",
   "audit artifact", "last audited" across all 38 specs (DDD §3.4 confirms the searches).
2. Extension of any existing spec would blur its bounded context — **SATISFIED**: embedding
   operational maintenance records in `brief_lifecycle.md` makes a doctrine document carry fleet-
   written state. The bounded context of `brief_lifecycle.md` is "the position of a brief in the
   shipping pipeline" — not "when was this spec last reconciled by the audit routine."
3. The PR body records searches + rationale — **SATISFIED by the audit-pass brief itself**: the
   brief that creates `.audit/<context>.toml` carries its own QUERY verbs that establish the
   rationale.

**The `.audit/<context>.toml` CREATE is not analogous to creating a new spec.** DDD §3.4 correctly
notes the `secrets.md` precedent: "A hygiene ledger — not a bounded context — enumerating every
secret." `.audit/*.toml` follows the same pattern: operational ledger, not a concept doc. The file
does not require a spec (it IS not a spec); it requires a schema definition (trivially: three
fields). The schema definition lives in the RFC text, not in `specs/concepts/`.

**The DDD lens AGREES with this conclusion** (DDD §3.4: "The CREATE is justified. The schema is
trivial."). I am defending R1 against a hypothetical objection from a lens that has not been
raised. Confirmed: no lens disputes `.audit/` as the correct placement. The SDP inversion finding
stands.

### R2 — cypher naming collision (defending against "it's a one-line fix" objection)

**Anticipated objection:** rust-systems or SOLID might argue: "The `*.cypher` glob double-
invocation is a trivial fix in arch-check.sh. Just change `for rule in .cfdb/queries/*.cypher`
to `for rule in .cfdb/queries/arch-ban-*.cypher`. The naming concern is minor; don't elevate it
to a doctrine requirement."

**Defense:**

The objection is partially correct: the double-invocation is fixed by narrowing the ban-rule
loop's glob from `*.cypher` to `arch-ban-*.cypher`. This IS a one-line fix. But the naming
convention is NOT purely aesthetic — it is the DISCOVERABILITY mechanism for the composition
root's two distinct rule classes:

1. **Ban rules** (`arch-ban-*.cypher`): "this pattern MUST NOT appear in production code."
   These are zero-tolerance structural prohibitions. Violations fail CI unconditionally.
2. **Dead rules** (`arch-dead-*.cypher`): "items in this context MUST have at least one caller."
   These are zero-tolerance usage prohibitions. A violation means a dead item exists.

The distinction matters for the composition-root consumer: a reviewer who sees `arch-ban-foo`
failing knows a structural invariant was violated. A reviewer who sees `arch-dead-brieflifecycle`
failing knows a dead item was introduced. Mixing them under one glob conflates structural
prohibition with usage prohibition — exactly the "screaming architecture" problem this lens flags.

**The naming convention is also a precondition for the arch-check.sh loop separation** (two
loops, each with its own fail message), which is the mechanism that gives reviewers actionable
diagnostics. A rule named `dead-brief_lifecycle.cypher` inside the `arch-ban-*.cypher` loop
would produce a confusing failure message ("ban rule FAIL" when the actual issue is "dead code
detected"). The naming is load-bearing for the diagnostics.

**R2 stands as a medium-severity revision.** The fix is one arch-check.sh line narrowing the
ban-rule loop glob + a new dead-rule loop. This is the appropriate scope — not a blocking issue,
but a concrete arch-check.sh delta the RFC must specify.

### R3 — dangling-INV-anchor meta-check (defending against "it can land in a follow-up" objection)

**Anticipated objection:** "The bidirectional meta-check rule can land in a follow-up PR. The
zero-dead invariant for anchors is aspirational; the first audit-pass can create anchors and
add the meta-check in a subsequent brief."

**Defense:**

This objection violates RFC §8's own "No carry-over" rule: "No 'we'll clean it up next pass.'
No 'out of scope for this brief.' No `// TODO(#NNN): remove later` paper trail." The meta-check
IS the fence that prevents dead-anchor accumulation — it is as mandatory as the cypher rules
that fence other invariants. An anchor created without its meta-check fence is itself dead
abstraction by §5.5's third row ("type created speculatively with no production caller" — here:
"anchor created with no fence that back-links to it").

**The stronger argument:** the verb-coverage-harvest synthesis §3 (which this RFC REUSEs) defines
the bidirectional contract as a SINGLE CANONICAL FORM:

> "Each behavioral invariant is a single canonical record: a bullet in its owning context's spec
> under `#### Operational invariants`, carrying a stable anchor `INV-<context>-<slug>` and a
> `tier:` field. Every fence back-links to exactly one `INV-<context>-*` anchor in its header.
> CI runs ONE referential-integrity meta-check: every `fenced`-tier anchor resolves to a fence
> that back-cites it, and every fence back-cites an anchor that exists."

The contract is bidirectional from the moment of FIRST USE. An anchor without a back-linking
fence is an incomplete application of the contract — equivalent to defining `pub trait Foo` with
no `impl`. The anchor IS the production caller of the meta-check rule. The meta-check IS the
fence for the anchor. They are a conjoint deliverable, not a sequenced one.

**Operational consequence of deferring:** If the first audit-pass creates 9 `INV-brief_lifecycle-*`
anchors without a meta-check rule, there is nothing stopping the SECOND audit-pass from creating
anchors with incorrect back-link syntax. The meta-check would catch this — but only if it exists.
Deferring the meta-check to a follow-up brief makes the intermediate state unprotected for the
duration of the inter-brief gap. This is exactly the "compiling clean but drifting" scenario the
RFC exists to prevent.

**R3 stands as a medium-severity revision.** It is NOT blocking the RFC's ratification, but it
IS blocking the first audit-pass brief from dispatching without the meta-check as a co-deliverable.
The RFC §5 brief-verbs list must be explicit: the FENCE verb for the FIRST audit-pass includes
`arch-ban-dangling-inv-anchor.cypher` (scoped to the first context's anchor space).

---

## 3. Final r2 verdict

**RATIFY WITH REVISIONS** — unchanged from r1, with one revision upgraded and one refinement added.

### Revision status after r2 analysis

**R1 (HIGH — SDP inversion, `last-audited:` placement):**
STRENGTHENED. DDD convergence (DDD §3.4 agrees, SOLID §1f implicitly accepts inline but notes
machine-parseability requirement). SOLID even proposes `AuditConfig.staleness_threshold_months`
as a parallel CREATE — which only makes sense if the staleness date is NOT embedded in the spec
(otherwise the captain reads the spec directly, no AuditConfig field needed). The `.audit/` path
is the clean separation. **Still required before ratification.**

**R2 (MEDIUM — dead-rule naming convention and glob separation):**
MAINTAINED. No lens disputes this; SOLID §3 lists `dead-<context>.cypher` as CREATE without
addressing the glob collision. The fix is load-bearing for arch-check.sh diagnostics. **Still
required before ratification.**

**R3 (MEDIUM — dangling-INV-anchor meta-check conjoint delivery):**
STRENGTHENED by the verb-coverage-harvest synthesis's bidirectionality contract (§2 above). The
meta-check is NOT a follow-up; it is the fence for the anchor itself. **Still required as a
first-audit-pass constraint in RFC §5.**

**Additional revision from cross-attack analysis:**

**R4 (HIGH — cfdb dead-rule schema gap, NEW from rust-systems B1):**
The RFC §5 acceptance command `cfdb violations --rule .cfdb/queries/dead-*` cannot produce
correct results at cfdb 0.5.0 (no reverse `:CALLED_BY` edge, sub-query negation untested).
The acceptance command must be revised to use `cargo clippy -- -D dead_code` + `cargo machete`
as the interim dead-item detection mechanism. This interim runs INSIDE `arch-check.sh` as a new
step (preserving the single composition root), and converts to a cfdb dead-rule when cfdb's
schema supports it. The `retire-when:` predicate on the interim step is: "cfdb adds `:CALLED_BY`
reverse edges or confirmed sub-query negation syntax." **Required before the first audit-pass
brief dispatches.**

**R5 (LOW — OCP constraint on captain signal evaluation, NEW from SOLID B2):**
RFC §4 must add a sub-constraint: "Signal evaluation is additive — adding a fourth signal must
not require modifying the dispatch loop. Implementation MUST be OCP-compatible (e.g. predicate
list)." This is a doctrine constraint, not an implementation prescription. **Non-blocking for
ratification; required before the first captain implementation brief dispatches.**

### Summary of cross-lens convergence

All four lenses converge on:
- No new crate for trigger composition (clean-arch, SOLID, rust-systems all agree)
- `.audit/<context>.toml` over inline `last-audited:` (clean-arch, DDD agree; SOLID is silent
  but its `AuditConfig` proposal implies the same separation)
- File-path scoping not crate-scoping for dead-rules (DDD, confirmed by clean-arch)
- Homonym guard in REMOVE verb (DDD; clean-arch endorses routing to existing `/pre-council`)
- cfdb schema gap is real and the interim is clippy + machete (rust-systems; clean-arch
  endorses inline in arch-check.sh as the composition-root-clean path)

Sole area of potential divergence: SOLID wants `AuditConfig` as a CREATE in
`orchestrator-infra`. rust-systems wants a `const` in `audit_policy.rs`. Both are EXTEND-
within-existing-crates; neither is a new crate. The council can pick either — the clean-arch
lens has no preference between a config struct and a const for a single threshold value. A
const is cheaper (zero new type, zero figment integration); a config struct is more operator-
configurable. For a doctrine threshold that should change only via PR, a const is preferred.
