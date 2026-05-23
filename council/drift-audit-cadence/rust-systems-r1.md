# Rust Systems lens — r1: independent deep-dive
Date: 2026-05-23
Lens: rust-systems
Round: 1 (no anchoring on other lenses)
RFC: docs/rfc/RFC-drift-audit-cadence.md

---

## 1. Discovery findings

### 1.1 Tool availability and the `graph-specs report --verb-coverage` gap

The RFC §4 names `graph-specs report --verb-coverage` as "the primary staleness signal."

**This subcommand does not exist.**

Evidence: `graph-specs --help` at rev `ecaedb9` (`.cfdb/graph-specs.rev:1`) lists exactly one
subcommand: `check`. No `report`, no `--verb-coverage`, no variant thereof.

```
graph-specs 0.1.0
Commands:
  check  Run the concept-level equivalence check between specs and code
  help   Print this message or the help of the given subcommand(s)
```

Timing of the existing `check` subcommand (timed directly):
`graph-specs check --specs specs/concepts/ --code crates/` → **0 violations**, **0.097s real**.
At 35-spec / 9-crate scale this is negligible. Steady-state scaling concern is nil for this tool.

**The X-ray is deferred to RFC-verb-coverage-harvest delivery.** The RFC says this; the tool
confirms it. Any council member who treats `graph-specs report --verb-coverage` as currently
available is working from the RFC's future-state prose, not the present binary.

### 1.2 cfdb extract timing at current scale

`cfdb extract --workspace . --db /tmp/agentry-rfc-cfdb-r1 --keyspace agentry`:
- Nodes: **21,119** | Edges: **19,384**
- Timing: **0.344s real** (evidence: `_evidence/rust-systems-tooling-timing.txt`)

At ~1–2 audit-passes per month (RFC §6 steady-state), the extraction cost is **0.344s × 24 = 8.3s
of aggregate extraction time per year**. This is not a cost consideration — it is noise.

cfdb version: **0.5.0** (rev `70039deca9fb45821be70dcfae4464207a8cebe3`,
`.cfdb/cfdb.rev:1`). The pinned rev is ahead of the `0d97e1b` used in verb-coverage-harvest
council, so fact model advances (schema 0.4.0) are in.

### 1.3 Feature flag survey — zero feature flags

Every `crates/*/Cargo.toml` was checked for `[features]` sections. **Zero crates define any
feature flags.** The workspace has no `#[cfg(feature = "...")]` gated paths. The `--all-targets`
flag in the RFC's acceptance command covers the entire compilation surface — there are no
feature-gated dead-paths that `--all-targets` would miss.

This eliminates the primary concern about false-dead items caused by feature gates. In agentry
today, `--all-targets` is complete.

### 1.4 `docs/public_api_allowlist.toml` — empty

`docs/public_api_allowlist.toml:14`: `names = []`. The allowlist is empty. Every zero-caller
pub item is a dead candidate with no exemption path currently documented. The RFC §5.5 "consult
the allowlist" step has nothing to consult — this is not a problem, it is a clean state. But it
means the first audit-pass that surfaces a genuinely externally-consumed pub item must update
this file in the same PR, or the dead-rule will incorrectly cite it as a violation.

### 1.5 Live dead-dependency found: `serde_yaml` in orchestrator-runtime

`cargo-machete` (v0.9.1, timing: **0.103s real**) reports one finding:
`crates/orchestrator-runtime/Cargo.toml:55`: `serde_yaml = "0.9"` is declared but has **zero
usage** in `src/` or `tests/` (grep confirms: 0 hits anywhere under `crates/orchestrator-runtime/`
for `serde_yaml`, `::yaml`, `extern crate serde_yaml`).

This is a live dead-dependency — pre-existing, within the `orchestrator-runtime` context, and
demonstrably removable. It is the exact class §5.5 "dead abstraction" is meant to catch. The
first audit-pass touching `orchestrator-runtime` removes it under the zero-dead invariant.

### 1.6 cfdb Cypher dialect — dead-item query feasibility

The cfdb 0.5.0 schema has `visibility` on `:Item` with values `"pub"`, `"private"`,
`"pub(crate)"`, `"pub(super)"`, `null`. Confirmed from a live query on the extracted keyspace.

Queries using `i.visibility = "pub" AND i.is_test = false` work. The concern is the
**absence-of-edge** pattern: can the dialect express "`:Item` with zero inbound `:CallSite`
edges"? The RFC §5.5 dead-rule cypher proposal is:

```cypher
// cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry
```

This requires a negation-of-relationship pattern, i.e. something like:
```cypher
MATCH (i:Item) WHERE i.visibility = "pub" AND i.is_test = false
AND NOT (i)-[:INVOKES_AT]->()
RETURN i.qname, i.crate, i.file, i.line
```

**However**: the INVOKES_AT edge goes `Item -[:INVOKES_AT]-> CallSite` (caller to call-site),
not `CallSite -> Item` (callee back-reference). There is no `:CALLED_BY` edge in the schema
(confirmed by `schema-describe`). So the negation pattern would need to find "no CallSite
whose `callee_path` matches `i.name`" — which requires a cross-node attribute join, not a
structural edge traversal.

The dialect does NOT support `IS NOT NULL` (parse error confirmed when tested). Full sub-query
negation syntax is also untested in this rev. The `NOT (i)-[:INVOKES_AT]->()` pattern would
find Items that never invoke anything — that is the wrong direction. The correct query is:
"find pub Items that are never the callee of any CallSite" — which requires either a
`CALLED_BY` edge or a sub-query matching `NOT (cs:CallSite WHERE cs.callee_path = i.name)`.

**Verdict:** The RFC §5.5 cypher dead-rule cannot be expressed with the CURRENT cfdb schema
without a schema addition. Specifically: either (a) cfdb needs a `:CALLED_BY` or
`:DEFINES_AS_CALLEE` reverse edge from CallSite to Item, or (b) cfdb needs sub-query
negation syntax. Neither exists at rev `70039de`. The dead-rule in the acceptance command
(`cfdb violations --rule .cfdb/queries/dead-*`) cannot be written today.

This is a **concrete gap the RFC underspecifies**. §5.5 reads as if the cypher expression is
straightforward; it is not, because the edge direction makes "zero inbound callers" a non-structural
query in the current schema.

### 1.7 Object safety: all pub traits use #[async_trait], none are threatened by the RFC

The workspace has 10 pub traits (all in a single crate, `orchestrator-runtime`, except
`LessonStore` in `orchestrator-types` and `Validator` in `validators`). All async traits use
`#[async_trait]` (confirmed: `lifecycle_ports.rs:12,61,74`, `reaper_ports.rs:22,115,173`,
`spawner.rs:14,91,117`, `executor.rs:20`). Traits used as `dyn` in production:

- `EventSource`, `StateProjector`: `daemon.rs:92-93`, `orchestratord.rs:51,55` — wrapped as
  `Arc<dyn Fn(BriefId) -> Box<dyn Trait + Send>>`. Object safety is maintained by `async_trait`.
- `LessonStore`: `captain_ground.rs:147`, `post_mortem_clusterer.rs:230` — passed as `&dyn`.

No RFC-proposed CREATE touches any of these traits. Object safety is not threatened.

### 1.8 No RedisHandoffStore in workspace

`grep -rn "RedisHandoffStore" crates/ --include="*.rs"` returns 0 hits. The type referenced
in the RFC-verb-coverage-harvest §3.0 caveat does not exist in the current workspace codebase.
No orphan-rule concern for this specific type.

---

## 2. Contested-point dispositions

### Point 2: Orphan-rule / dep-graph impact of audit-orchestration CREATE

The RFC §3 leaves open whether a "dedicated audit-orchestration unit" is a mandatory CREATE or
whether trigger composition (RFC §4) can be hosted in existing captain machinery.

**Current captain machinery:**
`crates/orchestrator-runtime/src/bin/captain.rs` is the entry point. It handles `new-brief`,
`dispatch`, `ground`, `list-briefs`, and related subcommands. The trigger composition described
in RFC §4 (check X-ray threshold → check staleness → assemble queue → dispatch brief) is a
read-from-state + decision + dispatch operation.

**Dep-graph assessment:** `captain.rs` already imports `orchestrator_runtime::Config`, Redis
connectivity, and cfdb-related types. Adding the three-signal check to a new captain subcommand
(e.g. `captain audit-queue`) requires no new crate, no new dependency, and no orphan-rule concern.
The audit trigger reads:
1. X-ray output (graph-specs stdout, parsed in-process or piped to captain) — no new type
2. Spec `last-audited:` fields (file read + YAML/TOML parse, or Redis if relocated) — no foreign type
3. Operator directive (CLI argument) — already supported by clap

**Orphan-rule check:** No foreign-type wrapper is proposed by the audit-orchestration logic
itself. ConnectionManager is already agentry-owned wrapper territory (not at issue for this
CREATE path). The trigger logic's data types would all be agentry-owned (`AuditSignal`,
`AuditQueue`, `ContextPriority` if named) — no orphan constraint.

**Verdict:** A new `captain audit-queue` subcommand within the existing `captain.rs` binary is
sufficient. No dedicated crate is mandatory. The trigger composition does NOT distort captain's
bounded context because captain.rs is already the orchestration entry point for all captain-phase
operations. A new crate would manufacture dependency overhead (another workspace member = another
link step) for logic that is, by the RFC's own definition, a captain decision composed from
existing signals.

**Cargo.toml impact if done as a new crate:** +1 workspace member, +N dependency lines in
its Cargo.toml (orchestrator-runtime, orchestrator-infra, orchestrator-types at minimum), +3
`[workspace.members]` lines. Unnecessary. Host it in captain.rs.

**If council decides a separate crate is mandatory:** the safe home is a new
`crates/orchestrator-audit/` crate that depends on `orchestrator-types` and
`orchestrator-infra` only — NOT on `orchestrator-runtime` (avoid circular dep risk, since
`orchestrator-runtime` is the heaviest crate). The audit crate would import types, not
runtime logic. No orphan violations possible for agentry-owned type wrappers.

### Point 4: Threshold N for staleness — physical location

The RFC §4 sets "default 6 [months], council-ratifiable." This needs a concrete physical home
in the repo to avoid it being a captains-mental-model-only constant that no code enforces.

**Options, assessed by Rust-systems cost:**

1. **A `const` in captain.rs or a new `audit_config.rs` module:** Zero compile-time friction.
   Changing it requires a code PR, which is appropriate (threshold change is a doctrine decision).
   Discoverable via `grep`. **Cheapest; recommended.**

2. **A field in `orchestrator-infra/src/config.rs` loaded via figment:** This integrates with the
   existing typed `Config` struct. The env-var would be `AGENTRY_AUDIT__STALENESS_MONTHS` (using
   figment's `__` section delimiter). Pro: operator-configurable per deployment without recompile.
   Con: adds a runtime-config field for what is a doctrine constant, blurring the config/doctrine
   boundary. `configuration.md` describes Config as "runtime configuration" — audit cadence is
   architectural policy, not deployment-specific runtime config.

3. **A `.toml` field in `docs/` or `specs/`:** Fails the "no baseline file / no ratchet" rule
   (CLAUDE.md §6 "No baseline, ratchet, allowlist, ceiling file"). Although the staleness threshold
   is not a metric ceiling, the pattern is close enough to risk confusion. Reject.

4. **A `const` in a new `.cfdb/audit-config.toml`:** Requires a new parser to read it. Violates
   "no second spec parser" (RFC §8). Reject.

**Recommendation:** A `const AUDIT_STALENESS_MONTHS: u32 = 6` in a new
`crates/orchestrator-runtime/src/audit_policy.rs` (or in captain.rs directly). The captain reads
it. Changing it requires a PR that touches this one const — the PR diff is the audit trail that
RFC §9 wants (council-ratifiable). No `figment` config key, no TOML file.

The captain binary reads this const at runtime when computing the audit queue. No schema change,
no new dependency, no Cargo.toml change.

### Point 5: X-ray fallback metric — rust-systems-cheap options

Since `graph-specs report --verb-coverage` does not exist (§1.1), the state-based trigger (RFC
§4 signal 1) has no backend today. The fallback must be cheap to implement and must not introduce
a second spec parser.

**Cheapest options, ordered by implementation cost:**

**Option A: `cfdb` fn-count-per-crate as a coverage proxy (available today, 0.344s extract)**

The query `MATCH (i:Item) WHERE i.kind = "fn" AND i.visibility = "pub" AND i.is_test = false RETURN i.crate, count(*) as pub_fns ORDER BY pub_fns DESC` runs in ~0.1s and gives a per-crate
pub-fn count. High pub-fn count with no corresponding spec updates is a weak staleness signal.
This is not verb coverage (it does not check spec citations), but it is rust-systems-cheap (zero
new tool work) and gives captain a directional priority ordering.

Limit: it is monotonically increasing as code grows and never decreases, so it is not a coverage
ratio — it cannot fire on drift, only on growth. Not suitable as the primary staleness signal.
Suitable as a tiebreaker when `last-audited` ordering is ambiguous.

**Option B: `grep` over specs/concepts/*.md for fn-name mentions, diffed against cfdb fn list**

A shell join: `cfdb query` exports fn names; grep scans spec prose; diff produces uncited fns.
This IS a second spec parser (bash byte-grep over markdown). Rejected per RFC §8 and CLAUDE.md
spec-first discipline.

**Option C: Literal spec-word-count change as a staleness proxy**

`git log --since="6 months ago" -- specs/concepts/<X>.md | wc -l` gives a commit-churn count.
A spec that has had no commits in 6 months AND whose owning crates have had commits in that
window is stale. This uses git history only — no spec parse, no second parser. Fast (git command,
~10ms). Cheap to implement in captain as a fallback.

Limit: a spec could be semantically stale with no git changes (the code drifted without a spec
update — exactly the scenario the RFC is designed to catch). A spec unchanged for 6 months when
the owning crate has 30 commits is the signal. This is opt-in useful as a fallback, not a
replacement for the X-ray.

**Option D: `last-audited` date alone as the only signal until the X-ray ships**

If `last-audited:` is written by each audit-pass brief (RFC §5), the staleness signal is
`today - last_audited_date > N months`. This is pure date arithmetic, no parse, no new tool.
For contexts not yet audited, `last-audited` is absent → trigger immediately.

This is the minimal viable fallback: it degrades gracefully (contexts without the field go first),
it is zero-cost to implement (captain reads the spec YAML front-matter), and it imposes no tool
dependency. The only downside is it does not prioritize contexts by coverage density — it gives
first priority to "never audited" and then round-robins by staleness date.

**Rust-systems recommendation:** Option D as the fallback (pure staleness ordering), with
Option C (git churn delta) as a tiebreaker. No new parser. Both are readable in captain.rs with
standard library calls. Neither is CREATE-eligible — they are inline logic within the
`captain audit-queue` subcommand. Defer Option A to when the X-ray ships as a proper
graph-specs subcommand.

### Point 6: False-positive net — cargo-machete / udeps / etc.

The RFC §5.5 defines "dead" as: "workspace compiles and tests pass after removal." This uses
`cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.

**On the workspace with zero feature flags (confirmed §1.3):** `--all-targets` covers all
compilation units — src, tests, benches, examples, bin. There are no cfg-gated paths that
`--all-targets` misses. The false-positive net is complete for items gated behind
`#[cfg(feature)]` (there are none to gate).

**cargo-machete as an additional check:**

`cargo-machete` ran in **0.103s** and found one live violation:
`crates/orchestrator-runtime/Cargo.toml:55`: `serde_yaml = "0.9"` (zero usage confirmed).

Machete's false-negative rate is non-zero: it does static text scanning of Cargo.toml vs use
statements, not AST analysis. However, for this workspace at 9 crates, it is a cheap and fast
supplement. Adding it to the audit-pass acceptance command costs ~0.1s and catches dependency-level
dead weight that cfdb's cfdb-expressible dead-item rules do not (cfdb tracks items within crates,
not cross-crate dependency declarations).

**Recommendation:** Add `cargo machete` to the §5 acceptance command alongside the clippy/test
pair. It costs 0.1s, catches dependency-level dead weight, and requires no schema changes. It is
not a replacement for the cfdb dead-rule; it is a complementary check at a different level
(dependency declarations vs. item call graphs).

**cargo +nightly udeps:**

`cargo-udeps` is installed (`/var/home/yg/.cargo/bin/cargo-udeps`). Udeps requires nightly and
is more accurate than machete (it actually builds the crate and checks linker symbols). The
tradeoff: nightly dependency in the CI image and longer build time. For the periodic audit-pass
(not the hot CI path), this is acceptable. But the arch.yml CI job runs `rust:1.93` (stable,
`arch.yml:55`). Adding udeps to the acceptance command requires either a nightly toolchain in CI
or constraining udeps to local (pre-push) verification only.

**Recommendation:** cargo machete in CI acceptance; cargo-udeps as an optional local enrichment
step (not in the brief acceptance command).

**Strictest false-positive net (council vote item):**

The strictest possible check is: `cargo clippy --workspace --all-targets -- -D warnings && cargo
test --workspace && cargo machete`. This covers:
1. Compiler-visible dead code (clippy `#[allow(dead_code)]` would fire)
2. Test-visible dead code (test compilation under `--all-targets`)
3. Dependency-level dead deps (machete)

Missing from all three: cross-crate pub items consumed only by external consumers not in the
workspace. The allowlist (`docs/public_api_allowlist.toml`) is the control for that case — and
it is currently empty (§1.4), meaning the workspace makes no claim of external consumers.

### Point 7: Test-only abstractions under `--all-targets`

The RFC §5.5 third row: "trait with only test impls" as dead abstraction. The question is whether
`--all-targets` trivially keeps such a trait alive.

**Answer: yes, with a qualification.**

`--all-targets` includes test compilation (`cargo test` compiles test code). A trait that is only
`impl`ed in tests and only used in tests will compile under `--all-targets` because the test
compilation is included. Clippy will NOT emit `dead_code` for this trait because there IS a use —
in test code. So the trait survives the `--all-targets` false-positive net trivially.

**Probe:**

The ban rule `arch-ban-inline-cfg-test-in-src.cypher` forbids `#[cfg(test)]` items in `src/`
(`scripts/arch-check.sh:23`, cfdb violations confirmed 0). The agentry convention is that test
code lives in `tests/` directories as integration tests. Under cfdb's extractor, items in `tests/`
ARE extracted and tagged `is_test = true` (the extractor walks all `.rs` files in the workspace,
not just `src/`).

So a trait in `tests/` with `is_test = true` would be correctly identified by a cfdb dead-rule
scoped to `i.is_test = false`. A trait in `src/` with an `impl` only in `tests/` has:
- The trait itself: `is_test = false` (it is in src/)
- The impl: `is_test = true` (in tests/)
- Net: cfdb would flag the trait as a dead candidate because its only production callers are absent

**BUT** the `cargo clippy --workspace --all-targets -- -D warnings` check will NOT fail for this
trait, because the test compilation includes its use. The compilability safety net passes; the cfdb
dead-rule (if it could express "zero non-test callers") would catch it.

**Practical resolution:** The RFC's compilability check is a NECESSARY but not SUFFICIENT condition
for "not dead." For test-only traits, the compilability check passes while the cfdb intent check
(if expressible) would fail. The council must decide:
- If a trait with zero production callers but valid test impls is "dead by §5.5": the cfdb rule
  must additionally filter `i.is_test = false` on the calling items, not just on the trait itself.
- If test-only traits are exempted: the cfdb dead-rule adds an exemption for items with any
  `is_test = true` callers.

**Rust-systems recommendation:** A trait with zero PRODUCTION callers (all callers have
`is_test = true`) is speculative production surface — it was created anticipating a production
use that hasn't materialized. By §5.5's own "zero caller" definition, it is dead. The rule
should NOT exempt test-only callers; the exemption should be explicit in the allowlist
(`docs/public_api_allowlist.toml`) with a rationale entry explaining the anticipated production
use. This forces the author to articulate WHY the trait exists before production code is written,
rather than leaving it as silently-alive test scaffolding.

---

## 3. REUSE/EXTEND/CREATE deltas

### 3.1 The `graph-specs report --verb-coverage` X-ray: DEFERRED CREATE in graph-specs

The primary signal (RFC §4 signal 1) requires a CREATE in `yg/graph-specs-rust` at rev
`ecaedb9`. This is confirmed not-existent (§1.1). The RFC is correct to call it deferred; the
council should formally acknowledge that signal 1 is unavailable until RFC-verb-coverage-harvest
lands its graph-specs feature. Until then, §4 operates on signals 2 (staleness) and 3
(operator-driven) only.

The spec-first bar for this CREATE was previously satisfied by the verb-coverage-harvest council
(rust-systems-r2.md). I adopt that argument: the X-ray lives in graph-specs, it is an additive
`pub fn` collection to the existing Rust reader + a `--verb-coverage` report mode. No second
parser, no orphan-rule concern, no new Rust crate in the agentry workspace.

### 3.2 `last-audited:` in spec H1: EXTEND on each spec, no CREATE

`last-audited:` is a one-line YAML front-matter addition to each spec file in `specs/concepts/`.
No spec currently has this field (confirmed: 0 matches for `last-audited` across all `.md` files).

This is an EXTEND operation on each spec — additive, no bounded-context blur. The DDD lens will
assess whether this belongs in the spec's doctrine domain or in a separate operational artifact;
from a Rust-systems perspective there is no compilation consequence to a front-matter line.

### 3.3 `captain audit-queue` subcommand: EXTEND on `captain.rs`

The trigger composition (RFC §4) is an EXTEND on `crates/orchestrator-runtime/src/bin/captain.rs`
(a new `Cmd::AuditQueue` variant). No new crate, no new Cargo.toml dependency lines, no orphan
concern (§Point 2 above).

### 3.4 `const AUDIT_STALENESS_MONTHS: u32 = 6`: CREATE-within-EXTEND

A new const in `captain.rs` or a new `audit_policy.rs` module. This is a CREATE-within-EXTEND
(additive item in an existing crate). No orphan concern. No Cargo.toml change.

### 3.5 `cfdb dead-rule` cypher files per context: CREATE, but blocked by schema gap

Each audit-pass lands a new `.cfdb/queries/dead-<context>.cypher`. This is a CREATE that follows
the "one ban rule per PR" discipline (`CLAUDE.md:` Methodology section). No orphan concern.

**BUT**: the rule cannot be written today (§1.6) because cfdb's Cypher subset does not support
absence-of-edge queries in the direction needed (caller-of-item, not item-calls-something).

The RFC should flag this as a precondition: either (a) cfdb 0.6.x adds `:CALLED_BY` reverse
edges or sub-query negation, or (b) the dead-rule uses a different cfdb query pattern (e.g.,
`MATCH (cs:CallSite) WHERE cs.callee_path = i.name AND cs.is_test = false RETURN count(*)` joined
to find items with zero rows — but this requires a sub-query or aggregation join not confirmed
available in the dialect).

A grep-based fallback (as a `scripts/arch-check.sh` grep fence, like the 6 existing greps) is
the interim mechanism. The arch-check.sh pattern for this would be: use `cargo-machete` for
dependency dead items, and rely on `cargo clippy -- -D warnings` with `unused` lint flags for
in-crate dead items. Neither is as precise as a cfdb cypher rule, but both are executable today.

### 3.6 `docs/public_api_allowlist.toml` entries: EXTEND (first audit-pass PR)

The first audit-pass that surfaces a pub item it believes is not dead but has zero in-workspace
callers (because it is externally consumed) must add an allowlist entry with consumer rationale.
This is an EXTEND on `docs/public_api_allowlist.toml`. Currently empty; no callers to exempt.

---

## 4. Risks to zero-dead invariant — rust-systems-specific

### Risk R1: cfdb dead-rule schema gap (HIGH — blocks the defined acceptance criterion)

RFC §5 acceptance: `cfdb violations --rule .cfdb/queries/dead-* --keyspace agentry`

This command cannot produce correct results today because:
1. The absence-of-edge query direction is wrong in the current schema (`:INVOKES_AT` is
   caller→callsite, not callee←callsite; finding zero-caller items requires the callee side).
2. The Cypher subset at cfdb 0.5.0 does not support IS NOT NULL or confirmed sub-query
   negation patterns.

**Consequence:** the acceptance criterion as written is either (a) vacuously passing
(no `dead-*.cypher` files exist → `compgen -G ".cfdb/queries/dead-*"` returns empty,
`arch-check.sh:23` "cfdb queries directory empty" branch fires, exit 0) or (b) requires a cfdb
schema bump before the first audit-pass can land a meaningful dead-rule.

The RFC should acknowledge this as a precondition and specify the interim path: rely on
`cargo clippy -- -D unused_variables -D dead_code` and `cargo machete` until cfdb adds
reverse-caller edges or negation syntax.

### Risk R2: serde_yaml dead-dependency is a pre-existing violation (MEDIUM)

`crates/orchestrator-runtime/Cargo.toml:55`: `serde_yaml = "0.9"` is a pre-existing dead
dependency that `cargo-machete` catches today (§1.5). Under the §5.5 zero-dead mandate, the
first audit-pass touching `orchestrator-runtime` context MUST remove it in the same PR. This is
a known bounded removal (single line in Cargo.toml, confirmed zero usage). Noting it here so the
audit-pass brief includes it without discovery overhead.

### Risk R3: empty allowlist creates false positives for externally-consumed pub items (LOW)

`docs/public_api_allowlist.toml` is empty (§1.4). Items like `orchestrator_types::Brief` are
likely externally consumed (by coder agents and runner binaries outside this workspace). The
audit-pass would flag them as dead (zero in-keyspace callers) unless the allowlist is populated.
The RFC §5.5 defines the consultation step, but no mechanism ensures allowlist completeness
before the first audit-pass fires. First audit-pass must prime the allowlist in the same PR.

### Risk R4: feature-gated code could arrive post-audit (LOW — not a today concern)

Currently zero feature flags exist (§1.3), so `--all-targets` is complete. If a future brief
adds a `[features]` section to any crate, the §5.5 false-positive net becomes incomplete:
feature-gated items might compile under their feature but not under `--all-targets`, leading to
false dead declarations. The council should note this as a future maintenance obligation: whenever
a `[features]` section is introduced, the audit-pass acceptance command must add
`--all-features` or enumerate feature combos.

### Risk R5: test-only trait survives compilation but violates zero-dead (MEDIUM)

Described in §Point 7 above. A trait in `src/` with only test impls will:
- Pass `cargo clippy --all-targets` (test compilation counts)
- NOT be caught by a cfdb dead-rule scoped to `i.is_test = false` unless the rule also requires
  callers with `cs.is_test = false`

If the council rules test-only traits as dead (my recommendation), the cfdb dead-rule must
explicitly require non-test callers in its negation pattern. Document this in the rule's
justification comment when written.

### Risk R6: caller-cascade from removing a pub fn with test-only callers (MEDIUM)

The §5.5 compilability net catches caller-cascade automatically: removing a pub fn with any
caller (including test-only) will break `cargo test --workspace`. The net is correct. No
additional Rust-systems risk here — the compiler is the fence.

---

## 5. Verdict

**RATIFY WITH REVISIONS**

The RFC is sound in direction. The cadence model, the zero-dead invariant, and the brief-as-audit-pass
shape are all correct. Two concrete defects require revision before the first audit-pass brief
ships:

**Revision 1 (blocking):** RFC §5 acceptance command must acknowledge that
`cfdb violations --rule .cfdb/queries/dead-*` cannot produce correct results until cfdb adds
reverse-caller edges or negation syntax (§R1). The interim acceptance criterion is:
```
bash scripts/arch-check.sh
&& cargo clippy --workspace --all-targets -- -D warnings -D dead_code -D unused
&& cargo test --workspace
&& cargo machete
```
The cfdb dead-rule becomes mandatory when cfdb's schema supports it; until then, clippy's `dead_code`
lint + cargo-machete cover the same ground at lower precision.

**Revision 2 (blocking on first audit-pass):** The `graph-specs report --verb-coverage` X-ray
(RFC §4 signal 1) does not exist (§1.1). The trigger composition during the burn-down phase (RFC §6
phase 1) operates on signals 2 and 3 only (staleness + on-demand). RFC should state explicitly:
"Until RFC-verb-coverage-harvest ships, the state-based trigger uses `last-audited:` staleness
(signal 2) and operator-on-demand (signal 3). Signal 1 is pending and its absence does not block
the burn-down."

**Revision 3 (non-blocking, recommended):** Threshold N (RFC §4 signal 2, "default 6") should be
a named `const` in captain source (Point 4 above), not a mental-model default. This makes it
grep-discoverable and PR-auditable.

**Revision 4 (non-blocking, recommended):** Add `cargo machete` to the steady-state audit-pass
acceptance command (Point 6 above, §1.5). It costs 0.103s, catches the `serde_yaml`-class
dead-dependency, and is already installed.

The contested points (§9 #2, #4, #5, #6, #7) have concrete dispositions above. The RFC's
overall control inversion (audit as routine, not rule-change event) is correct and I endorse it.
The tooling reality does not block the design — it requires one acceptance-command revision and
one explicit acknowledgment of what is deferred.
