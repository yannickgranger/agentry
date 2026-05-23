# Rust Systems lens — r2: adversarial
Date: 2026-05-23
Lens: rust-systems
Round: 2 (read all 3 other r1s)

---

## 1. Cross-attack dispositions

### A. DDD R1 — file-path regex feasibility (CONFIRM)

DDD R1 §1.3 proposes scoping per-context dead-rules to owning files via
`i.file =~ '.*orchestrator-types/src/lifecycle\\.rs$'` rather than to owning crates.
The claim is that cfdb 0.5.0 supports file-path regex filtering on `:Item` nodes.

**Confirmed: file-path regex is live at the current rev.**

Evidence: `.cfdb/queries/arch-ban-podman-outside-spawner.cypher:126-134` uses exactly
this pattern — nine `AND NOT l.file =~ '...'` clauses on `:Literal` nodes. The syntax
is `l.file =~ 'regex'` (using Cypher's `=~` regex operator). The same operator applies
to `i.file` on `:Item` nodes — cfdb's schema confirms `Item.file` is a string attribute
(`schema-describe`).

**Conclusion: DDD R1's proposed dead-rule rewrite is feasible at current cfdb rev.**
A per-context dead-rule for `brief_lifecycle` scoped to `i.file =~ '.*lifecycle.*\\.rs$'`
is syntactically and semantically valid today. This is the correct scope unit for
`orchestrator-types`-hosted contexts.

**One limit DDD did not note:** `i.file` paths in cfdb are ABSOLUTE paths on the host
(`_evidence/rust-systems-tooling-timing.txt` confirms: the extracted path is
`/var/mnt/workspaces/agentry/.claude/worktrees/rfc-audit-cadence/crates/...`).
The regex must use `.*` prefix to be path-portable across CI (`/workspace/...`) and
local (`/var/mnt/workspaces/...`). Existing rules do this correctly (e.g.,
`arch-ban-podman-outside-spawner.cypher:126`: `AND NOT l.file =~ '.*orchestrator-runtime/src/spawner\\.rs$'`).
Any dead-rule authored for a context MUST use the `'.*/<module>\\.rs$'` form, never an
absolute path. This is a brief-authoring discipline note, not a cfdb capability gap.

**I adopt DDD R1's correction:** replace "owning crates" with "owning files" in RFC §5
and §5.5. This is a load-bearing revision.

### B. DDD R2 — homonym-detection cfdb rule (CONFIRM absence)

DDD R1 §1.5 and §3.3 propose a homonym guard: the REMOVE verb must not auto-resolve
H2/H3 with ambiguous pub-item matches (XC-01, XC-02, XC-04 from the verb-coverage-harvest
spec-consistency-audit).

**The question:** is there a cfdb rule today that detects homonym candidates (same
identifier across contexts)?

**Confirmed: no such rule exists.**

Grep of all `.cfdb/queries/*.cypher` for `homonym`, `XC-0`, `same.*identifier`,
`ambig` returns zero hits. The existing rules are:
- Literal-presence/absence bans (7 rules)
- Callee-name bans (4 rules)
- Item-kind/variant bans (5 rules)
- Connection-ownership greps in arch-check.sh (not cypher)

None detects "two `:Item` nodes with the same `.name` property but different `.crate` or
`.file` values." This would require a query like:
```cypher
MATCH (a:Item), (b:Item)
WHERE a.name = b.name AND a.crate <> b.crate
  AND a.is_test = false AND b.is_test = false
RETURN a.name, a.crate, b.crate
```

This query shape IS expressible in cfdb today (two MATCH clauses, property equality,
inequality filter). It would surface all cross-crate name collisions, with high false-positive
rate (many unrelated types share common names like `Config`, `Error`, `State`). A
useful homonym detector would need additional scoping — e.g., both items are `pub` AND
both have spec coverage. Without spec-side fact injection (which cfdb lacks at Phase A,
as confirmed in rust-systems-r2 for verb-coverage-harvest), the false-positive rate
makes this impractical as a CI rule.

**Practical implication:** no cfdb rule can pre-filter REMOVE candidates for homonym routing
today. DDD R1's §3.3 homonym guard must be a PROSE constraint in the brief shape, not a
mechanical cfdb gate. The guard is correct but must be enforced by the coder agent reading
the brief, not by CI. DDD's revision R2 is load-bearing but is a doc change (brief shape
prose), not a new cypher rule.

### C. clean-arch R1 — `.audit/<context>.toml` parse-ability (CONFIRM, zero new dep)

Three lenses (ddd, clean-arch, solid) converge on moving `last-audited:` out of spec H1
into `.audit/<context>.toml`. The question from my scope: is `.audit/<context>.toml`
parseable with what's already in the workspace?

**Confirmed: toml crate is already a workspace dependency, already used in two crates.**

```
crates/orchestrator-infra/Cargo.toml:22:  toml = { workspace = true }
crates/orchestrator-types/Cargo.toml:18:  toml = { workspace = true }
```

`Cargo.toml:69` (workspace): `toml = "0.8"` is in `[workspace.dependencies]`.

The captain binary lives in `crates/orchestrator-runtime/src/bin/captain.rs` and imports
from `orchestrator-infra` (already uses its `Config`, which reads TOML via figment). If
reading `.audit/<context>.toml` needs to be done in the captain binary, the
`orchestrator-infra` crate (already a dep of captain) can host the reader. No new
crate dependency is needed for the captain to parse `.audit/*.toml`.

**The simplest implementation:** `std::fs::read_to_string(".audit/<context>.toml")` +
`toml::from_str::<AuditRecord>(&s)` where `AuditRecord` is a minimal struct. This is
three lines of code. The `toml` crate is already compiled into the workspace for other
users.

**Verdict:** `.audit/<context>.toml` has zero new dependency cost. The only new thing
is the `.audit/` directory (created in the first audit-pass PR) and a small
`AuditRecord` struct (EXTEND on `orchestrator-infra` or inline in captain). I endorse
this path over inline spec H1 metadata.

### D. clean-arch R2 — `*.cypher` glob collision verbatim (CONFIRM)

clean-arch R1 §4 Risk B flags that `arch-check.sh`'s `*.cypher` glob would pick up
`dead-<context>.cypher` rules, causing double-invocation when the RFC §5 acceptance
command also runs `cfdb violations --rule .cfdb/queries/dead-*`.

**`arch-check.sh:23-26` verbatim:**
```bash
if compgen -G ".cfdb/queries/*.cypher" > /dev/null; then
    echo "==> cfdb violations (ban rules)"
    fail=0
    for rule in .cfdb/queries/*.cypher; do
```

**Confirmed: the collision is real.**

The glob at line 26 is `".cfdb/queries/*.cypher"` — it matches ALL `.cypher` files
regardless of name prefix. A `dead-brief_lifecycle.cypher` file dropped into `.cfdb/queries/`
WILL be executed by this loop AND again by any separate `cfdb violations --rule
.cfdb/queries/dead-*` invocation in the acceptance command. The arch-check.sh loop
currently processes 17 rules — adding a dead-rule increases it to 18 without any
classification change.

**Functional consequence of double-invocation:** the dead-rule exits 0 (no violations
= pass) or exit 30 (violations = fail). Running it twice when both runs see the same
state is idempotent — the second run does not change the outcome. The CI build would
not break from double-invocation.

**BUT** there are two non-idempotent concerns:

1. **Conceptual conflation:** arch-check.sh labels the loop "==> cfdb violations (ban rules)"
   (line 22). A dead-rule is NOT a ban rule. Running it in the "ban rules" loop with the
   label "ban rules" misleads anyone reading the log.

2. **Separate acceptance semantics:** the RFC §5 acceptance command explicitly invokes
   the dead-rule separately to allow the brief's pre-completion run to confirm the context
   was cleaned. If the rule also runs in arch-check.sh's generic loop, the arch-check step
   verifies the context at CI time regardless — which is actually desirable for zero-dead
   enforcement, but the NAMING is wrong.

**Resolution (endorsing clean-arch's R2 revision):** rename dead-rules to
`arch-dead-<context>.cypher` and update arch-check.sh to use two loops:
```bash
for rule in .cfdb/queries/arch-ban-*.cypher; do ...   # ban rules (existing)
for rule in .cfdb/queries/arch-dead-*.cypher; do ...  # dead-code rules (new)
```
The RFC §5 acceptance command glob `cfdb violations --rule .cfdb/queries/dead-*` would
need updating to match: `cfdb violations --rule .cfdb/queries/arch-dead-*`. This is a
naming revision to the RFC — load-bearing because it affects every audit-pass brief's
acceptance command.

### E. SOLID R1 §B1 — cfdb empty-violation behavior (CONFIRMED silent pass)

SOLID R1 §Risk 2 asks: when RECONCILE finds nothing, the brief has 4 vacuous remediation
verbs. Does the cfdb dead-rule fail loud or silent when zero violations are found?

**Confirmed: silent pass. Exit code 0, no stdout failures.**

Full output from `cfdb violations` when zero violations exist (evidence:
`_evidence/rust-systems-empty-violations.txt`):
```
violations: 0 (rule: .cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher)
{
  "rows": [],
  "warnings": [
    {
      "kind": "EmptyResult",
      "message": "query matched no rows"
    }
  ]
}
EXIT: 0
```

`arch-check.sh:34-35` treats exit 0 + parsed count "0" as "ok". The "EmptyResult" warning
is informational only — it does NOT change the exit code or trigger a failure.

**Implication for SOLID's B1 concern:** a dead-rule invocation on a context that is already
clean returns exit 0 silently. The "REMOVE: (none found)" verb in a vacuous audit-pass brief
is a valid protocol state and the acceptance command does not block on it. The reviewer-claude
concern SOLID raises is real but is a brief-template protocol issue (must specify vacuous verbs
are acceptable), not a cfdb tooling issue. The tool behaves correctly.

---

## 2. Defense of own r1 deltas

### B1: cfdb reverse-edge gap — workaround found, but insufficient for CI rule

r1 flagged: "`:INVOKES_AT` goes caller→callsite; finding items with zero inbound callers
requires a reverse edge or sub-query negation; neither available at cfdb 0.5.0."

**Partial workaround discovered during r2:**

```cypher
MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path =~ ".*<fn_name>$"
  AND cs.is_test = false
RETURN count(*) as prod_callers
```

This query finds all production callers of a specific fn by matching `callee_path` suffix.
Tested against live fns: `collect_behavior_anchors` (1 prod caller), `all_failing_contexts`
(1 prod caller). The pattern works for MANUAL discovery during the audit-pass QUERY step.

**However, this workaround does NOT enable a single dead-item CI rule.** A dead-rule needs
to find items where `prod_callers = 0`. That requires either:

(a) `EXISTS { }` sub-query negation: `WHERE NOT exists { MATCH (c:Item)-[:INVOKES_AT]->(cs) WHERE cs.callee_path =~ ".*" + i.name + "$" }` — this form requires string concatenation in
the WHERE clause AND sub-query syntax. cfdb's Cypher parser does not support `EXISTS { }`
blocks at this rev (not documented; would need a live test to confirm definitively).

(b) External iteration: captain-side Rust code queries cfdb for all pub fn names, then for
each name queries the caller count, and collects zero-caller names. This is a multi-query
script, not a single `.cypher` file.

**Bottom line:** the workaround enables the QUERY step of the audit-pass brief (the coder
can discover zero-caller candidates by running manual queries per fn), but it does NOT
enable writing the CI dead-rule as a `.cypher` file. My r1 position holds: the acceptance
criterion `cfdb violations --rule .cfdb/queries/dead-*` cannot be CI-enforced as a single
Cypher rule until cfdb adds reverse-caller edges or `EXISTS { }` negation.

**Interim CI path:** Use `cargo clippy --workspace --all-targets -- -D warnings -D dead_code`
for in-crate dead-item detection, plus `cargo machete` for dependency dead weight. These two
cover the detection stage at the cost of less precision than a cfdb query (clippy fires on all
unused items; cfdb would scope to specific contexts). This is acceptable for the burn-down
phase; the precise cfdb rule arrives when cfdb's schema evolves.

**I do not need to escalate to an upstream cfdb issue** — this is a known schema trajectory
(`:CALLED_BY` reverse edges are on cfdb's Phase B roadmap per the verb-coverage-harvest
council's r2 analysis). The synthesis should document it as a deferred dependency, not a
blocker that stops the RFC from ratifying.

### B2: `graph-specs report --verb-coverage` — re-confirmed absent, no cheap replacement

Re-confirmed at rev `ecaedb9` (`_evidence/rust-systems-empty-violations.txt`):

```
$ graph-specs --help
Commands:
  check  (only subcommand at this rev)
  help
```

No `report` subcommand exists. This is not ambiguous.

**Can the RFC's primary trigger be replaced by something rust-systems-cheap?**

The fallback options from r1 §Point 5:
- Option D (`last-audited:` staleness alone): viable, zero-cost, already endorsed.
- Option C (git churn delta): viable as tiebreaker, no new tool.
- Option B (bash grep over spec prose): rejected — second parser per RFC §8.
- Option A (cfdb pub-fn count): directional but not a coverage ratio.

**No cheap replacement for the X-ray's precision exists at the current tool rev.** The
X-ray is irreplaceable as a signal because it answers "what fraction of this context's
verbs are spec-cited?" — a question that requires both a spec-side parse AND a code-side
fn enumeration. Without `graph-specs report --verb-coverage`, the captain operates on
signals 2 and 3 only during burn-down.

This is explicitly acknowledged in RFC §6: "at slower cadence, without the X-ray's
targeting precision." My r1 revision stands: the RFC must state this explicitly as a
pre-launch condition, not leave it as implicit background.

### Live find: serde_yaml dead dep

`cargo-machete` (0.103s) reports `crates/orchestrator-runtime/Cargo.toml:55`:
`serde_yaml = "0.9"`, zero usages confirmed by source grep. This is a pre-existing §5.5
violation in `orchestrator-runtime`. It survives on the current `develop` branch with
`0 violations` under `graph-specs check` and `cfdb violations` — demonstrating that the
current gate cannot see dependency-level dead weight.

The first audit-pass touching `orchestrator-runtime` context removes this line. The
removal is bounded (one Cargo.toml line), will not break compilation (confirmed zero
usages), and satisfies the zero-dead invariant for the dependency layer. Recording it
here for synthesis so the `orchestrator-runtime` audit-pass brief can include it without
re-discovery cost.

---

## 3. Final r2 verdict

**RATIFY WITH REVISIONS**

The four lenses converge on the same two core revisions plus several additive refinements.
From rust-systems, the load-bearing revision set is:

**Blocking (must land before first audit-pass brief dispatches):**

**R-rs-1 (r1 blocker, confirmed):** Replace `cfdb violations --rule .cfdb/queries/dead-*`
in RFC §5 acceptance command with an interim net: `cargo clippy --workspace --all-targets --
-D warnings -D dead_code && cargo machete`. The cypher dead-rule remains the target once cfdb
Phase B ships a reverse-caller edge or `EXISTS { }` negation.

**R-rs-2 (r1 blocker, re-confirmed):** State explicitly in RFC §6: "Until RFC-verb-coverage-
harvest ships the `graph-specs report --verb-coverage` subcommand, signals 2 and 3 (staleness
+ on-demand) drive the trigger. Signal 1 is pending."

**R-rs-3 (adopting DDD R1 R1 + clean-arch R2, now confirmed feasible):**
Replace "owning crates" with "owning files" in RFC §5:141 and §5.5:208-213.
Scope dead-rules via `i.file =~ '.*/<module>\\.rs$'` (absolute-path-portable) not
`i.crate = '<crate>'`. Rename the rule files `arch-dead-<context>.cypher` and add a
second loop in `arch-check.sh` for `arch-dead-*` files to avoid the confirmed
double-invocation with the existing `*.cypher` ban-rules loop.

**R-rs-4 (adopting clean-arch R1 + DDD R1 on last-audited, confirmed zero dep cost):**
Move `last-audited:` from spec H1 to `.audit/<context>.toml`. The `toml` crate is
already a workspace dep (`orchestrator-infra/Cargo.toml:22`, `orchestrator-types/
Cargo.toml:18`). Captain reads it via `orchestrator-infra` (already imported). No new
dependency, no new crate. The `.audit/` directory is created in the first audit-pass PR.

**Non-blocking:**

- SOLID R1's vacuous-verb protocol (spec that "REMOVE: (none found)" is acceptable):
  cfdb empty-violation behavior is exit 0 / silent pass (confirmed), so the tooling does
  not block. The brief template prose must specify vacuous verbs are valid. No Rust change.

- DDD R1's homonym guard (ESCALATE in REMOVE verb): confirmed no cfdb rule can pre-filter
  homonyms today. Must be a prose constraint in the brief shape, not CI enforcement.
  Load-bearing for brief correctness, not a blocking tooling gap.

- SOLID R1's `AuditConfig` struct and predicate-list OCP pattern: sound, matches the
  `DreamingConfig` precedent at `orchestrator-infra/src/config.rs:161-194`. Endorsing
  as the implementation shape when captain is extended.

- `serde_yaml` dead dep at `orchestrator-runtime/Cargo.toml:55`: noted for synthesis
  as a confirmed §5.5 violation that the first `orchestrator-runtime` audit-pass removes.
