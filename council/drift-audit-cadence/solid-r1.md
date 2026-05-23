# SOLID lens — r1: independent deep-dive
Date: 2026-05-23
Lens: solid
Round: 1 (no anchoring on other lenses)
RFC: docs/rfc/RFC-drift-audit-cadence.md

---

## 1. Discovery findings (file:line per claim)

### 1a. Brief shape verbs — RFC §5

RFC §5 specifies 8 verbs for the audit-pass brief (RFC:139-148):

```
REVIEW    specs/concepts/<X>.md ## Operational invariants  (measurement)
QUERY     .cfdb/queries/* + cfdb extract                   (measurement)
QUERY     graph-specs report --verb-coverage --context <X> (measurement)
RECONCILE <prose claim N> ↔ <code shape>                   (measurement/judgment)
REMOVE    <every dead code/concept/abstraction surfaced>   (remediation)
ANCHOR    INV-<X>-<anchor-N>                               (remediation)
FENCE     enforced-by: + retire-when:                      (remediation)
UPDATE    specs/concepts/<X>.md header: last-audited:       (telemetry)
```

Breakdown: 4 measurement verbs, 4 remediation verbs. Dependency chain:
REMOVE depends on RECONCILE output; ANCHOR depends on REMOVE output;
FENCE depends on ANCHOR output; UPDATE depends on all prior.

### 1b. Existing trigger composition in the daemon

`crates/orchestrator-runtime/src/bin/orchestratord.rs:60-135` shows
three spawned triggers, each a hardcoded `tokio::spawn` block:

- `dream_listener::run_dream_listener` (`:61-72`)
  — signals `Trigger::BriefFailed`, config: `cfg.dreaming.enabled`
- `routine_tick_scheduler::run_routine_tick_scheduler` (`:74-95`)
  — signals `Trigger::RoutineTick`, config: `cfg.dreaming.routine_cron`
- `fleet_idle_tracker::run_fleet_idle_tracker` (`:97-113`)
  — signals `Trigger::FleetIdle`, config: `cfg.dreaming.idle_seconds`

No plugin registry, no trait-object array, no configuration-driven fan-out.
Adding a 4th daemon trigger requires editing `orchestratord.rs::main`.

The `Trigger` enum in `crates/orchestrator-types/src/dreaming.rs:24-38`
has 4 variants: `BriefFailed, GateViolation, FleetIdle, RoutineTick`.
`GateViolation` is NOT spawned in `orchestratord.rs` — the enum is ahead
of the composition, confirming the extension mechanism is `tokio::spawn`
addition, not enum extension.

Comment in `dreaming.rs:21-22`: "Closed and additive-only — new variants
land in their own brief." This applies to enum growth, not to the
composition that spawns each variant's producer.

**KEY FINDING:** RFC §4's three signals are CAPTAIN-SIDE, not daemon-side.
RFC §4:113 explicitly: "Captain composes; no daemon polls."
The audit-pass trigger machinery and the dreaming trigger machinery
are distinct systems. The RFC does not propose any modification to
`orchestratord.rs`, `dream_listener.rs`, or `fleet_idle_tracker.rs`.

### 1c. DreamingConfig as the canonical threshold-config pattern

`crates/orchestrator-infra/src/config.rs:161-194` shows:

```
fn default_dreaming_routine_cron() -> String { "0 2 * * *".into() }
fn default_dreaming_idle_seconds() -> u64 { 600 }

pub struct DreamingConfig {
    pub enabled: bool,
    pub routine_cron: String,
    pub idle_seconds: u64,
    pub cluster_window_seconds: u64,
}
```

Each threshold is a dedicated config field with a default function.
This is the canonical pattern for operator-overridable thresholds via
`AGENTRY_` env vars (`:8` comment) or `agentry.toml` (`:8`).
The staleness threshold N (RFC §4 signal 2) would fit this pattern
as a new field — but RFC §4 is a CAPTAIN-SIDE concern. DreamingConfig
is daemon-internal; the captain reads its own config separately
(captain CLI binary: `crates/orchestrator-runtime/src/bin/captain.rs`).

### 1d. Skill inventory

`/var/home/yg/.claude/skills/` contains:
- `diagnose/` — bug diagnosis loop
- `grill-me/` — design interview
- `pocock-test/` — design-an-interface, grill-me-arch, ubiquitous-language
- `tdd/` — test-driven development
- `to-issues/` — plan decomposition

None of these is an audit-orchestration skill. No `/discover`, `/prescribe`,
`/audit-all`, `/quality-all`, `/gate-*`, or `/work-issue` found in the
skills directory. Those are invoked via `claude` prompts referencing CLAUDE.md
skill names, not file-backed skills in this directory.

**FINDING:** There is no existing skill that performs the audit-pass workflow.
`/discover` maps to a cap-side capability described in CLAUDE.md §4 Step 0,
not a file under `~/.claude/skills/`. The audit-pass is a new brief shape
that does not compose from file-backed skills.

### 1e. cfdb query abstraction level

All 17 `.cfdb/queries/*.cypher` rules share the same abstraction level:
- Match on one node class (`:Literal`, `:Item`, `:CallSite`)
- Exact-equality or regex on a property
- `is_test = false` filter for prod-only scope
- File-regex exemption list
- Header: spec source, rationale, exemption list, "expected 0"

The rules are **data-shape-agnostic**: none references its owning spec's
bounded context by name in the Cypher clause. The header comments cite
`specs/concepts/<X>.md` but the query itself matches code-graph facts.

**FINDING FOR SDP:** The dependency direction is clean: the cypher rule
references the spec (stable) in its comment/rationale, but the query
itself depends only on cfdb schema nodes (`:Literal`, `:Item`, `:CallSite`)
which are even more stable. The rule does NOT import from the spec; it
documents the spec as its source of authority. SDP is satisfied.

A proposed per-context `dead-<context>.cypher` rule would follow the same
pattern: match `:Item` nodes in the context's owning crates with zero
inbound `:CallSite` and no allowlist entry. The rule's Cypher depends only
on cfdb schema nodes, not on the spec it protects. SDP direction is preserved.

### 1f. No existing `last-audited` metadata in any spec

`council/drift-audit-cadence/_evidence/ddd-spec-metadata-inventory.txt:53`:
"Check: any spec with last-audited keyword? NONE"

38 specs, zero with `last-audited`. The EXTEND proposed in RFC §3 has zero
collisions and no risk of format ambiguity with existing H1 metadata patterns.

---

## 2. Contested-point dispositions

### Point 2: ISP/SRP on the proposed audit-orchestration unit CREATE (RFC §9 point 2)

**The question:** Would a dedicated audit-orchestration unit be a single-
responsibility unit, or does it sweep up multiple concerns?

**SRP analysis:**

If CREATE, the audit-orchestration unit's single responsibility would be:
"Given a workspace and a context name, sequence the 8 verbs of the audit-pass
brief, verify the acceptance command, and record completion."

This is one reason to change: the audit-pass methodology changes.

However, the RFC's explicit position (§4:112-115) is that "Captain composes;
no daemon polls" — the three signals are captain-session decisions, not a
new running unit. If the orchestration unit is captain-session code (a new
CLI subcommand like `captain audit <context>`), its SRP is:

  `captain audit <context>` = read signals + compose brief + dispatch

This conflates three sub-responsibilities:
  1. Determine if context needs auditing (threshold evaluation)
  2. Compose the brief payload (brief authoring)
  3. Dispatch the brief (submit to orchestrator)

The captain CLI binary already does (3) via `orchestrator submit`.
Brief authoring is already the captain's job for all briefs.
Threshold evaluation is new.

**ISP analysis:**

If the audit-orchestration unit is a dedicated crate or binary,
its consumers would be:
- The captain (calls it to schedule passes)
- Possibly a future scheduled trigger (calls it on cron)

If the unit exposes both "should I audit now?" (threshold logic) AND
"compose the brief" AND "submit", then a caller that only wants the
threshold evaluation is forced to depend on brief-composition and
dispatch machinery. This is an ISP violation in the unit's design.

**Verdict on Point 2:**

CREATE is acceptable, but the correct shape is a THIN composition:
a new captain subcommand that:
  (a) calls the existing threshold evaluation (can be a pure fn over
      the X-ray output and last-audited date)
  (b) calls the existing brief-dispatch path (already in captain)
  (c) does NOT bundle a new scheduler or daemon loop

This keeps SRP: the unit has one reason to change (audit-pass methodology),
and ISP: callers can use threshold-check without dispatch, and vice versa.

A fat unit that packages signal evaluation + brief composition + dispatch
+ scheduling in one struct would violate both SRP and ISP. The RFC avoids
this by leaving composition to the captain session, but the first brief
that implements this will set the pattern. The RFC should specify the
thin-composition shape explicitly.

**If no CREATE, the REUSE path:** The captain already dispatches briefs.
An audit-pass is just another brief shape, dispatch-able via the existing
`orchestrator submit` path. The captain's decision logic (evaluate signals,
pick context, compose payload) lives in the captain session itself —
already the captain's job. No new unit is mandatory for the brief dispatch.

What IS new: the threshold evaluation logic. This is a pure function:
`fn needs_audit(last_audited: Option<IsoDate>, xray_metric: u32, threshold: StalenessConfig) -> bool`.
This is REUSE-eligible (any pure function in the captain binary) or a small
CREATE (a dedicated module for audit scheduling). A full "orchestration unit"
is disproportionate.

**My verdict:** CREATE is NOT mandatory. EXTEND the captain binary with a
new `audit` subcommand (or integrate into existing captain dispatch flow)
whose only new logic is the thin threshold evaluation. The brief composition
and dispatch are REUSED from existing captain patterns.

---

### Point 4: Threshold N for staleness — OCP analysis

**The question:** Where does the staleness threshold N live — in this RFC,
in the X-ray's config, or council-set per-context?

**OCP framing:** Which location lets thresholds change WITHOUT RFC re-ratification?

**Option A: Hardcoded in the RFC prose (e.g., "default 6 months" in §4)**
  - Changing N requires an RFC revision.
  - OCP violation: the RFC is a closed artifact once ratified.
  - RFC §4:124 already establishes "default 6, council-ratifiable" —
    this IS the RFC prose as a config option.

**Option B: In the X-ray's own configuration**
  - The X-ray subcommand (`graph-specs report --verb-coverage`) is a tool,
    not yet built (RFC-verb-coverage-harvest §4).
  - If the X-ray exposes `--staleness-threshold-months`, the threshold
    is in the tool's config, not the RFC.
  - OCP pro: changing N requires updating the tool config, not ratifying
    a new RFC. Tool config changes are lower ceremony.
  - OCP con: the threshold is tied to the X-ray tool's release cadence.
    If the captain wants a per-context override, the X-ray must support it.
  - Pattern precedent: `DreamingConfig.idle_seconds` (config.rs:180) —
    operator-overridable via `AGENTRY_DREAMING__IDLE_SECONDS`. This is
    the canonical pattern for "default in code, overridable by operator."

**Option C: Council-set per-context**
  - Each spec gains a `staleness-threshold-months: N` header field.
  - OCP pro: contexts with fast-changing code can have N=3; stable ones N=12.
  - OCP con: every context's spec must be edited to set the threshold.
    This couples the doctrine layer (spec) to the operational layer
    (scheduling policy). The ddd lens would flag this as a bounded-context
    violation: specs own doctrine, not scheduling policy.

**Verdict on Point 4:**

The threshold belongs in the X-ray's own configuration (Option B),
not the RFC prose and not per-spec metadata. Specifically:

- A new field in a captain-side config struct (analogous to `DreamingConfig`
  but for audit scheduling): `AuditConfig.staleness_threshold_months: u64`
  with a default of 6, overridable via `AGENTRY_AUDIT__STALENESS_THRESHOLD_MONTHS`.
- This mirrors the `DreamingConfig.idle_seconds` pattern exactly.
- It does NOT re-open the RFC when the operator wants to change the threshold.
- It does NOT pollute spec H1 metadata with operational policy.
- It does NOT require the X-ray to know about staleness (the captain reads
  `last-audited:` from the spec and computes staleness against the config).

The RFC should specify this as a CREATE (a new `AuditConfig` struct in
orchestrator-infra, following `DreamingConfig` at config.rs:173) rather
than leaving it to "council-ratifiable." The current "default 6,
council-ratifiable" language in RFC §4:124 is RFC prose as config —
this is the OCP violation: threshold changes require RFC amendment.
Move the default into code; remove the RFC prose claim.

---

### Point 6: Zero-dead operational definition — ISP analysis

**The question:** Is "compiles + tests pass post-removal" the right false-
positive net, or does a stricter check apply?

**RFC §5.5 current definition:**
> "compiles and tests pass after removal. `cargo clippy --workspace
> --all-targets -- -D warnings` and `cargo test --workspace` go green
> post-removal" (RFC:185-190)

**ISP framing:** Which check exposes the NARROWEST surface for the audit-pass's
actual need? The audit-pass needs to determine: "is this item dead within
the agentry workspace?"

**Option A: RFC §5.5 current (compile + test)**
- Catches: prod callers, test callers, any downstream crate that imports
  the item, cfg-gated callers (because they compile under `--all-targets`)
- Misses: cross-workspace consumers that are NOT in the `agentry` workspace
  (e.g., items in `docs/public_api_allowlist.toml` that are consumed by
  external tools the workspace doesn't compile)
- ISP: the check is broad. `cargo test --workspace` exercises far more
  than "does this item have callers?" It also runs all tests, which is slow.
  But the acceptance command (`arch-check.sh + clippy + test`) runs for
  EVERY audit-pass PR regardless of dead-item detection, so the marginal
  cost of using compile+test as the dead-item signal is zero.

**Option B: `cargo-machete`**
- Detects unused Cargo.toml dependencies, not unused code items within
  crates. Wrong tool for this use case.

**Option C: `cargo +nightly udeps`**
- Also detects unused dependencies, not unused pub items within crates.
  Wrong tool.

**Option D: `workspace-wide pub_api_diff`**
- `~/.cargo/bin/workspace-map` and `~/.cargo/bin/audit-split-brain` are
  available (CLAUDE.md §10).
- `pub_api_diff` would compare the workspace's public API surface before
  and after removal. This answers "did removing this item change the public
  API?" which is EXACTLY the right question for allowlist validation.
- ISP pro: narrower than compile+test for the specific question "is this
  item's removal public-API-safe?"
- ISP con: `pub_api_diff` tools (e.g., `cargo-semver-checks`) require
  a published previous version to diff against. For an internal workspace
  with no published crates, there is no baseline to diff.

**Option E: cfdb `:CallSite` caller trace (the RFC's own dead-rule)**
- RFC §5.5:181: "cfdb `:Item` with zero inbound `:CallSite` after full-
  workspace extract (all crates + test targets)"
- This is MORE precise than compile+test for the first-pass detection.
  It answers "does any code call this item?" without running tests.
- The cfdb dead-rule is the DETECTION signal; compile+test is the
  FALSE-POSITIVE NET (confirmation after removal).
- ISP: these are complementary, not alternatives. cfdb detects the
  candidate; compile+test confirms the removal is safe. Neither alone
  is sufficient.

**Verdict on Point 6:**

The RFC's two-stage approach is architecturally correct and ISP-clean:
1. **Detection stage:** cfdb caller-trace (narrow, precise, static).
   Uses the narrowest surface: one question ("zero inbound :CallSite?").
2. **Confirmation stage:** compile + test post-removal (broad, behavioral).
   Uses the allowlist as the escape hatch for external consumers.

`cargo-machete` and `cargo +nightly udeps` are wrong tools (dependency-level,
not item-level). `pub_api_diff` is the right concept but inapplicable without
a published baseline.

**One gap in the RFC's definition:** cfdb extraction is run at CI time
(after merge) via `arch-check.sh:17-21` (`rm -rf` + re-extract). The
audit-pass's QUERY step runs cfdb BEFORE the brief's changes merge.
There is a temporal gap: the cfdb snapshot used for dead-item detection
is the current-develop snapshot, not post-removal. The dead-rule
(`cfdb violations --rule .cfdb/queries/dead-*.cypher`) runs as part of
the brief's acceptance command AFTER removal. These two runs are
consistent only if the brief does not introduce new callers for previously-
zero-caller items. This is normally true (audit-pass REMOVEs, doesn't ADD
callers) but the RFC should specify that ANCHOR/FENCE steps that CREATE
new items must update the cfdb snapshot before the dead-rule re-run.
This is a sequencing detail, not a fundamental flaw.

---

## 3. REUSE/EXTEND/CREATE deltas

### REUSE (confirmed by discovery):

- `INV-<context>-<anchor>` + `enforced-by:` + `retire-when:` invariant contract.
  Spec: `council/verb-coverage-harvest/synthesis.md` and
  `specs/concepts/spawner.md` (worked instance). No modification needed.
- `.cfdb/queries/*.cypher` as the fence surface. All 17 existing rules
  follow a consistent header + Cypher structure. The per-context dead-rule
  follows the same pattern (see §1e above). REUSE the pattern, CREATE the
  new rule files.
- `scripts/arch-check.sh` + `.gitea/workflows/arch.yml` as composition root.
  `dogfood-protocol.md:86-91`: "arch-check.sh is a CI-only gate" — confirmed.
  The acceptance command in RFC §5:153-157 appends `cfdb violations --rule
  .cfdb/queries/dead-*` to the existing arch-check pattern.
- `doc-self-host-v0` / `agentry-self-host-v0` dispatch topologies.
  No modification needed (RFC §6: "same topologies, same per-context shape").
- Brief JSON shape (`docs/dogfood-protocol.md:182-205`). The audit-pass
  brief is a new payload, not a new brief JSON schema.

### EXTEND (confirmed by discovery):

- `specs/concepts/<X>.md` H1 metadata: add `last-audited: <iso-date> (<brief-id>)`.
  Zero collisions: `_evidence/ddd-spec-metadata-inventory.txt:53` confirms
  no existing `last-audited` in any of 38 specs.
  **SOLID recommendation:** the format must be machine-parseable so the
  captain's threshold evaluation is a parse, not a regex. A dedicated
  field key `last-audited:` at H1 level (before the first H2) is sufficient.
  The `last-audited` field does NOT change the graph-specs equivalence check
  (which operates on H2 headings ↔ pub types), so no graph-specs modification
  is needed.

- `crates/orchestrator-infra/src/config.rs:DreamingConfig` pattern → CREATE a
  parallel `AuditConfig` struct in the same file (Point 4 above). This is
  an EXTEND to the config module, not a new crate.

### CREATE (assessed as necessary):

- **Per-context `.cfdb/queries/dead-<context>.cypher` rules.**
  One per context, authored during each context's audit-pass PR.
  Not a bulk CREATE — they land incrementally, one per PR, per the
  "one ban rule per PR" doctrine (CLAUDE.md Methodology section).
  Each rule is genuinely new (no existing dead-rule pattern exists in
  `.cfdb/queries/`). Spec-first justification: no existing spec owns
  "dead item detection for context <X>" — this is a new enforcement
  artifact, not a concept. CREATE is mandatory and justified.

- **The audit-pass brief payload shape (RFC §5).**
  This is a doc artifact, not a Rust type. The brief JSON format is
  REUSED (dogfood-protocol.md); the payload's `issue_body` content is
  new (the 8 verbs). This is effectively a CREATE of the first instance
  of the brief shape, not a Rust CREATE.

- **`AuditConfig` struct in `crates/orchestrator-infra/src/config.rs`
  (or a captain-side equivalent).**
  Spec-first justification: no existing spec owns "audit scheduling
  configuration." `DreamingConfig` owns dreaming scheduling; audit
  scheduling is a distinct bounded context (different triggering logic,
  different consumers). CREATE is acceptable. The spec-grep for
  "audit scheduling" across 38 specs returns zero owners — CREATE bar met.
  This CREATE must be conjoint with a first consumer in the captain binary;
  a standalone config struct with no caller is speculative dead code (§5.5
  third row).

- **Audit orchestration unit (NOT recommended as a dedicated unit).**
  Per Point 2 analysis above: the captain binary already does brief
  dispatch; the only genuinely new logic is the thin threshold evaluation.
  EXTEND the captain binary rather than CREATE a new crate/binary.

---

## 4. Risks to zero-dead invariant — SOLID-specific

### Risk 1: Dead-rule accumulation (SDP/SAP inversion risk)

The per-context `.cfdb/queries/dead-<context>.cypher` rules grow with
each audit-pass. At current 38-spec scale, this adds up to 38 new Cypher
files if all contexts are claimed. This is within the existing pattern
(17 rules exist today; 38 more is plausible). No SDP/SAP inversion:
the rules depend on cfdb schema (stable), not on the specs they protect.
See §1e for the dependency-direction analysis.

**Risk:** if a context's owning crates change (rename, split), the dead-rule's
crate regex becomes stale — it fires on a renamed crate and reports false
negatives. The `retire-when:` predicate mitigates this: each rule's header
should cite "retire when owning crates change names" as a condition.
The current 17 rules do not face this problem because they target stable
production modules, but the dead-rule's crate-scoping makes it more
sensitive to crate restructuring than the existing literal-ban rules.

### Risk 2: The brief-shape SRP violation produces stranded artifacts

If a measurement-only run (RECONCILE finds no drift) still pays the cost
of REMOVE/ANCHOR/FENCE verbs, the reviewer-claude will flag unapplied verbs
as blockers (`dogfood-protocol.md:113-116`). The coder must emit "REMOVE:
(none found)", "ANCHOR: (none found)", etc., for the pre-commit self-review
to pass. This is not dead code in the Rust sense, but it is dead work in the
brief sense — the brief template requires 4 remediation verbs regardless of
findings. The RFC should specify that vacuous verbs are acceptable ("REMOVE:
(none — zero dead items found in this pass)") so the reviewer-claude does not
block on them.

**SOLID implication:** If vacuous verbs are not allowed, the brief CANNOT
be dispatched when RECONCILE finds nothing. The measurement cost is then
wasted (context queried, nothing found, brief fails reviewer). This is an
SRP violation under a different label: the measurement pass cannot complete
without committing to remediation.

### Risk 3: OCP exposure on captain-side signal composition

RFC §4 leaves the captain's signal-composition code unspecified. If the
first implementation is a flat sequence:

```
if xray_above_threshold(context, cfg) { dispatch_brief(context); return; }
if staleness_exceeded(context, cfg) { dispatch_brief(context); return; }
if on_demand_requested(context) { dispatch_brief(context); return; }
```

Adding signal 4 requires editing this function. This is the OCP violation
the RFC does not guard against. The RFC should specify that the captain's
composition is a list of `fn(context: &str, cfg: &AuditConfig) -> bool`
predicates, each independently registered, so a 4th signal is DROP-IN:

```
let predicates: &[fn(&str, &AuditConfig) -> bool] = &[
    xray_above_threshold,
    staleness_exceeded,
    on_demand_requested,
];
if predicates.iter().any(|p| p(context, cfg)) { dispatch_brief(context); }
```

This is the OCP-clean shape: open for extension (add a predicate to the
list), closed for modification (the dispatch logic is unchanged). The RFC
should prescribe this pattern or the council should add it in §3's CREATE
specification for the audit-pass orchestration.

### Risk 4: ISP gap in the X-ray --context flag

Per §1 evidence file `solid-isp-xray.txt`: if `graph-specs report
--verb-coverage --context <X>` emits a global report with <X> highlighted
(rather than a scoped report for <X> only), every audit-pass brief receives
and discards a global report. This is a mild ISP violation but creates
noise in the coder's workspace during the brief. The RFC-verb-coverage-harvest
spec for `--context` must mandate suppression of non-X output.

### Risk 5: Speculative dead-rule CREATE without current caller

RFC §8 prohibits "a CREATE that adds surface without retiring the
corresponding old surface." The per-context dead-rule is a CREATE of a
new `.cypher` file with no predecessor. Its "caller" is the acceptance
command `cfdb violations --rule .cfdb/queries/dead-*`. If the dead-rule
is created in a brief that ALSO does not run the acceptance command with
the dead-rule active, the rule is dead-abstraction at creation time (a
`.cypher` file that no acceptance command invokes yet).

Mitigation: the audit-pass brief's acceptance command includes
`cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry`
(RFC §5:155-157). This means the dead-rule is consumed by its own
brief's acceptance — the rule has a caller from the moment it exists.
This satisfies RFC §8's anti-speculative-CREATE constraint.

---

## 5. Verdict

**RATIFY WITH REVISIONS**

The RFC's core decision — audit-pass as a captain-dispatched brief shape,
triggered by three composable captain-side signals — is architecturally
sound. The SOLID analysis supports the design: no SDP inversions, no
mandatory new crates, no leaky enums. The concerns below require
revision before ratification:

**Required revisions (blocking):**

1. **SRP: Vacuous verb protocol must be specified.**
   RFC §5's 8-verb shape conflicts with the reviewer-claude's
   verb-completeness check when RECONCILE finds nothing. The RFC must
   specify that vacuous verbs are acceptable ("REMOVE: (none found)"),
   or split the brief into a Measurement phase (3 verbs) and a
   Remediation phase (5 verbs) dispatched only when RECONCILE finds
   drift. The current spec creates a brief that either pays unnecessary
   remediation overhead or fails the mechanical reviewer.

2. **OCP: Captain-side signal composition must specify the predicate-list
   pattern.**
   RFC §4 leaves the first implementation undefined. Without an explicit
   prescription, the natural first implementation is a flat if/else chain
   that violates OCP on the first extension. The RFC should add a
   sub-section under §4 or §3 specifying that the captain's signal
   evaluation is a list of independently-composable predicates.

3. **Point 4 (threshold N): RFC prose as config is an OCP violation.**
   The current "default 6, council-ratifiable" language makes threshold
   changes require RFC amendment. Replace with: "The staleness threshold
   is operator-configurable via a new `AuditConfig.staleness_threshold_months`
   field (pattern: `DreamingConfig.idle_seconds` at `crates/orchestrator-infra/
   src/config.rs:165-180`). RFC-default is 6 months."

**Non-blocking observations (for r2 / synthesis):**

4. **ISP: X-ray `--context` must mandate scoped output.** Council should
   require RFC-verb-coverage-harvest to specify that `--context <X>` suppresses
   non-X output. This is a spec gap in the companion RFC, not this one.

5. **Point 2 (audit-orchestration unit): CREATE is not mandatory.** EXTEND
   the captain binary with a thin `audit` subcommand. The only new logic
   is threshold evaluation; brief dispatch is REUSED.

6. **Risk 4 (dead-rule sequencing): ANCHOR/FENCE steps that CREATE new items
   must trigger a cfdb re-extract before the dead-rule runs.** The brief
   acceptance command order in RFC §5:153-157 should make this explicit.
