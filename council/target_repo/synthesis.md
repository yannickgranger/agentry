# Council synthesis — `target_repo`

> 7-lens pre-council convened 2026-05-09 (clean-arch, ddd-specialist,
> cfdb-expert, graph-specs-expert, agentry-expert, security/multi-tenant-permit,
> anti-drift/naming). Total CONTESTED markers across §3 verdicts: 28. Genuine
> cross-lens contention (≥3 lenses on opposing sides of one decision) is
> isolated to Decision 2; other contested items resolve via target.md §6
> priority order. No re-framing round triggered.

## Convergences (unanimous or 6-of-7)

| Question | Resolution | Lens consensus |
|---|---|---|
| Decision 1 — canonical shape | **Option C**: typed `TargetRepo` newtype is the routing key; `Project` is the policy envelope. Both. | 7/7 |
| Decision 3 — type location | **`crates/orchestrator-types/src/target_repo.rs`** as a top-level module. Co-locating with `Brief` or `Project` is forbidden (graph-specs hard constraint: nested `pub mod` items are parser-invisible, dialect.md:42). | 7/7 |
| Decision 4 — migration policy | **Parallel typed accessor**, three-brief sweep. Big-bang ruled out by CLAUDE.md no-break-glass; deprecate-and-sweep loses the structural fence. | 7/7 |
| Decision 6 — naming | **`target_repo` / `TargetRepo`**. ~250 attested call sites + every operator-facing surface (CLI flag, brief skeleton, dogfood-protocol, captain-doctrine). All "fresher" candidates (`routing_target`, `repo_slug`, `workspace_repo`, etc.) have zero attestations — picking one would be a top-down rename against zero adoption. | 7/7 |
| `_unknown` fallback | **REMOVED in source.** A brief without a parseable `target_repo` is rejected at intake. No silent shared keyspace. | 7/7 |
| JSON wire format | **UNCHANGED.** `brief.payload.target_repo` stays a string at the same JSON path. Accessor parses lazily. Existing in-flight briefs continue to work. | 7/7 |

## Genuine contested items + resolution

### C1 — Decision 2: internal type form (4 lenses on opposing sides)

**Pro forge-qualified struct `{forge, owner, repo}`:**
clean-arch (#2 non-negotiable), ddd-lens (#3), security (G5 + #8). Reasoning: forge identity must be self-contained; implicit-default-forge binding is a change-default attack surface and prevents permit-scope coupling.

**Pro bare `owner/repo` newtype:**
cfdb-lens (Decision 2 recommendation), agentry-expert (#1, #3), anti-drift (#4 contested). Reasoning: every existing brief uses bare form; renaming the JSON wire shape breaks dispatched briefs; cost of forge-prefix migration is too high for ban-rule landability.

**Resolution: hybrid that satisfies both sides.**

- Internal `TargetRepo` is a struct with `{ forge: ForgeId, owner: String, repo: String }` (clean-arch + ddd + security non-negotiables).
- `TargetRepo::from_str` accepts BOTH bare `owner/repo` (binding `forge` from `ForgeConfig.default_host` at parse time and capturing the resolved value) AND forge-qualified `forge:owner/repo` (forward-compatible).
- `TargetRepo::Display` emits **bare `owner/repo`** for wire compatibility (agentry + anti-drift non-negotiables). A separate `TargetRepo::display_qualified()` method emits `forge:owner/repo` for new internal call sites that want the self-contained form.
- The JSON shape of `brief.payload.target_repo` stays bare `owner/repo`. No wire change.

This honors:
- security's eager-forge-binding requirement (forge captured into the typed value at parse time, not re-resolved per use site)
- agentry's wire-compatibility non-negotiable (Display emits the form existing readers expect)
- clean-arch's structured-value position (struct shape, parsed once)
- ddd's identity-shape priority (single canonical type with explicit forge)
- anti-drift's "no rename" position (concept name + wire field unchanged)
- cfdb's landability constraint (no test fixture churn — `"yg/agentry"` literals continue to parse)

### C2 — When does the broad `payload.get` ban land? (security vs cfdb+agentry)

**security position (#6 contested):** ban must land in same brief as accessor to close loophole window.

**cfdb + agentry position:** ban must return zero on land day per CLAUDE.md; with 7+ role-runner reads remaining after brief 1, broad ban can't land until brief 3.

**Resolution: cfdb-expert wins on ban-rule shape (target.md §6 priority 7 — always non-negotiable).** The CLAUDE.md no-baseline rule is hard. Mitigation: brief 1 already migrates the 4 daemon read sites (the most security-load-bearing path), so the residual loophole is role-runner reads — these run inside per-brief containers with permit-scope enforcement, narrowing security's blast radius concern. Broad R1 ban lands in brief 3.

### C3 — `## Context Mapping` heading (graph-specs vetoes; ddd + security want it)

**graph-specs position (#4 contested):** No agentry spec uses it; parser has no exemption list; would create a concept node demanding a `ContextMapping` pub type → CI fail.

**ddd + security position:** Need to express Briefing-as-publisher relationship and Briefing→Permits shared kernel.

**Resolution: graph-specs wins on dialect compliance (target.md §6 priority 6).** Downgrade Context Mapping to `#### Context mapping` (h4 prose, dialect-ignored per dialect.md:27-29). Both ddd's published-language declaration and security's shared-kernel content go in prose without creating a phantom concept node.

### C4 — `<!-- aliases: ... -->` HTML block (anti-drift wants; graph-specs flags as misleading)

**graph-specs position (#7 contested):** Parser ignores HTML; including the block creates false expectation that agentry honors RFC-034 v3.3 aliases.

**anti-drift position (#6 not contested):** Exhaustive aliases block is documentation value; graph-specs and cfdb downstream invariants depend on it being explicit.

**Resolution: replace HTML comment with a `#### Aliases` h4 prose subsection.** Same dialect-ignored status as HTML; visible markdown that reads as documentation, not as parser metadata. Both lenses satisfied.

### C5 — `Project.repo_url` deprecation in this council (ddd insists; some may resist)

**ddd position (#6 contested):** spec must declare `repo_url` deprecated.

**anti-drift position (#2 contested):** Rename to `Project.repo_clone_url` in follow-up brief.

**agentry position:** The `Project` shape change is a separate concern; brief 1 should not rename Project fields.

**Resolution:** Spec declares `Project.repo_url` as a derived field that should eventually be removed (operational invariant). The actual rename ships in a follow-up topology/project council, not in brief 1. anti-drift's `repo_clone_url` rename is a candidate for that follow-up.

### C6 — Slug collision (`yg/foo` and `yg_foo` collapse to `yg_foo`)

**security position (#7 not contested for security; #3 contested vs anti-drift):** Slug derivation must be injective OR have runtime collision detection.

**anti-drift position (#5 implicit):** Don't ban `_` in repo names — would break legitimate names.

**agentry position (#7):** Out of scope for brief 1; file follow-up.

**Resolution:** Spec mandates collision-resistance via OPERATIONAL invariant (cfdb cannot enforce this — extractor doesn't see format-string args). Implementation in `TargetRepo::slug()`: prefix-encode `_` characters in the raw input (e.g. `_` → `__`) before applying the byte map, making derivation injective without banning `_`. This satisfies security's correctness invariant and anti-drift's no-charset-restriction position, with zero existing-brief breakage (the change is internal to slug; no wire shape impact). agentry's "out of scope" position is overridden — security G1 is a real cross-target data leak vector that's cheap to fix in the same brief.

## Per-lens unique contributions

- **clean-arch** — established the dependency-direction argument for `orchestrator-types` placement (placing in `orchestrator-runtime` would force every consumer crate to depend on the full adapter layer with reqwest/redis/rusqlite/tokio).
- **ddd-specialist** — established Briefing as the owning bounded context and identified `Project.forges[]` (Shape C) as a DIFFERENT concept (1:N project-presence enumeration), not a parallel notation of the same routing key.
- **cfdb-expert** — established that ~13 production payload-get sites exist today; broader-than-stated R1 ban is the only realisable form (extractor doesn't see call-arg literals); pre-rejected 6 invariants other lenses would have proposed.
- **graph-specs-expert** — verified empirically that agentry's parser does NOT support `status: draft` frontmatter, `## Context Mapping` reservation, or HTML alias blocks; spec MUST land with all pub types on the same merge commit.
- **agentry-expert** — composed the brief 1 verb list with topology/acceptance/budget; established the 4-fallback drift today (`<unset>` / `_unknown` / `"yg/agentry"` / `""`); flagged `arch-check.sh` already iterates `.cfdb/queries/*.cypher` generically — no script edit needed.
- **security/multi-tenant-permit** — surfaced **G3 (token exfiltration via URL-fragment injection in `daemon.rs:1470-1475`)** which elevates this brief from cleanup to security fix; identified slug non-injectivity (G1) as a cross-target data-leak vector; identified `_unknown` as an active remote-fetch-of-attacker-named-repo vector.
- **anti-drift/naming** — exhaustive 14-alias enumeration; established `target_repo` as ubiquitous-language winner against 6 unattested candidates; flagged `tenant`/`tenant_id` as forbidden (only in narrative aspiration docs, never in code).

## Pub types that must land alongside the spec

Per graph-specs non-negotiable #1, every `##` heading must match a `pub struct/enum/trait/type` at the root of an `.rs` file in `crates/orchestrator-types/src/` on the same merge commit.

| Spec heading | Rust pub type | File |
|---|---|---|
| `## TargetRepo` | `pub struct TargetRepo { forge, owner, repo }` | `crates/orchestrator-types/src/target_repo.rs` (new) |
| `## TargetRepoParseError` | `pub enum TargetRepoParseError` | `crates/orchestrator-types/src/target_repo.rs` (new) |

Two headings, two pub types. `Brief::target_repo()` is a `pub fn` — does NOT create a concept node, no heading needed.

## Brief plan summary (4 briefs after split)

> **Split decision (operator, 2026-05-09):** Original brief 1 sat at the upper
> edge of `feedback_brief_sizing` (8 files + cascading sites). Split into
> **brief 1a** (zero-behavior-change scaffold) and **brief 1b** (security gates
> + behavior changes). Rationale: 1a is structurally safe — if it fails
> self-review the dogfood team is never at risk; 1b carries the security fixes
> on top of a known-good substrate.

| Brief | Scope | New surface | Touches | Ban rules added | Why this size |
|---|---|---|---|---|---|
| **Brief 1a** | Spec + type + accessor + cfdb fence — **zero behavior change** | `TargetRepo`, `TargetRepoParseError`, `Brief::target_repo()`, `TargetRepo::slug()` (today's byte-map, identical output), `TargetRepo::clone_url()` (defined but no migration of callers in this brief) | 6 files: spec + target_repo.rs + lib.rs + brief.rs + anchor_resolver.rs (sanitize delegates to `TargetRepo::slug`) + redis_io.rs (parse_target_repo deleted, one caller routes through `TargetRepo::from_str`) | R-A (slug-free-fn ban), R-C (parse-target-repo-free-fn ban) | Strict zero-behavior-change. Slug is byte-identical for `yg/agentry`; parse validation preserved. Type and ban rules land safely. |
| **Brief 1b** | Security gates + collision-resistance + daemon migration | Collision-resistant slug (`_` → `__` pre-encoding), `IntakeError::MissingTargetRepo`, `IntakeError::OwnerNotAllowed` | 4 files: target_repo.rs (slug update) + intake_validation.rs (REJECT replaces `_unknown`) + daemon.rs (4 read sites → typed accessor; clone-URL → `TargetRepo::clone_url` closing G3; owner-allowlist gate added) + shipper_runner.rs (push_url_credential_free → `TargetRepo::clone_url`) | none | Behavior changes layered on the brief 1a substrate. Smaller surface; security character; built on a known-good type. |
| **Brief 2** | Sweep role-runner direct reads | `agentry-role-runtime::ParsedBundle::target_repo()` typed bundle helper | 7+ runners (planner, pr_rebaser, shipper, ci_watcher, preflight_criterion, auditor, coder-precommit) | none | Mechanical sweep, single-context. |
| **Brief 3** | Land broad payload-get ban | none — only cfdb rule | `.cfdb/queries/` (one cypher) | R-E (broad `payload.get` outside accessor) | Single-file; lands at zero violations once brief 2 completes the sweep. |

**Sequencing risk note:** between brief 1a merging and brief 1b merging, the security vectors (G1 slug collision, G2 `_unknown` fallback, G3 token-exfil) remain open. Mitigations: (a) `yg/agentry` is the only production target_repo today and contains no `_` (G1 inactive); (b) captain CLI always emits `target_repo` in payload (G2 inactive in normal dispatch); (c) G3 requires a malformed `target_repo` to reach daemon — captain CLI is the only writer, no inbound path exists yet. Brief 1a → 1b should be back-to-back to minimize the window.

## Operational invariants for the spec (synthesized)

These prose invariants land in `#### Operational invariants (not enforced by graph-specs)`:

1. **Construction is monopolistic.** Every `TargetRepo` is constructed by `TargetRepo::from_str` or its serde `Deserialize` impl (which delegates to `from_str`). No alternative parse paths in production code.

2. **Wire shape is bare `owner/repo`.** `brief.payload.target_repo` is a JSON string in `<owner>/<repo>` form. The forge identity is bound at parse time from `ForgeConfig.default_host` and captured into the typed value; it is not re-resolved per use site.

3. **Charset and shape (parse-time validation).** Owner and repo each match `^[A-Za-z0-9._-]{1,64}$`; neither starts with `.` or `-`. Total length ≤ 200 bytes. Inputs failing this rule are rejected at intake, never reach slug derivation, clone-URL construction, or permit-mint.

4. **No `_unknown` fallback.** A brief whose payload lacks `target_repo` is rejected at intake with `IntakeError::MissingTargetRepo`. No shared keyspace, no fallback slug, no `_unknown` literal anywhere in source.

5. **Owner-allowlist intersection at intake.** The brief's `target_repo.owner()` MUST be present in `cfg.forge.allowed_owners` before intake admits the brief. Out-of-allowlist owners are rejected before clone, extract, or spawn. Permit-broker `forge:write` enforcement is defense-in-depth, not the primary check.

6. **Slug derivation is collision-resistant.** `TargetRepo::slug()` first encodes `_` → `__` in the input, then applies the byte map (replace non-alphanumeric/`_` with `_`). This makes derivation injective over `[A-Za-z0-9._-]/[A-Za-z0-9._-]`: distinct `(owner, repo)` tuples produce distinct slugs. The cache marker (`<slug>.head_sha`) and cfdb keyspace are now collision-free.

7. **No raw `target_repo` interpolation into URLs.** Clone-URL construction goes through `TargetRepo::clone_url(&forge_host)`. The pattern `format!("https://...{target_repo}.git")` is forbidden in production code.

8. **`Brief::target_repo()` is the sole accessor.** Direct `brief.payload.get("target_repo")` outside `orchestrator-types::brief` is a cfdb ban-rule violation after brief 3 lands. Until then it's an operational invariant flagged for the role-runner sweep brief.

9. **`Project.repo_url` is a derived field.** Computed from the primary `TargetRepo` + forge host at workspace-allocation time. Not stored independently. Slated for removal in a follow-up Project council.

10. **`Project.forges[]` is a different concept.** A 1:N enumeration of forge identities the project participates in, NOT a list of routing keys. NOT a synonym for `target_repo`.

## cfdb rules summary

| Rule | Lands in | Status | Estimated zero-on-clean? |
|---|---|---|---|
| R-A `arch-ban-target-repo-slug-free-fn.cypher` | Brief 1 | Landable; brief 1 routes the one current caller through `TargetRepo::slug()` | YES after brief 1 migration |
| R-C `arch-ban-parse-target-repo-free-fn.cypher` | Brief 1 | Landable; brief 1 deletes the free fn and routes one caller through `TargetRepo::from_str` | YES (function deleted) |
| R-E `arch-ban-target-repo-payload-get-outside-accessor.cypher` | Brief 3 | Defers until brief 2 completes role-runner sweep | YES after brief 2 |
| R-B `arch-ban-format-clone-url-outside-builder.cypher` | NOT landable today | Operational invariant; cfdb extractor doesn't see format! macro args (cfdb-lens honest disclosure) | N/A |
| R-D `arch-ban-unknown-target-repo-fallback.cypher` | NOT landable today | Operational invariant; cypher can't pattern-match on `unwrap_or` arg literals | N/A |
| Slug collision detection | NOT cfdb-enforceable | Operational invariant; enforced structurally by `TargetRepo::slug()` injectivity | N/A |
| Owner-allowlist intersection at intake | NOT cfdb-enforceable | Operational invariant; enforced in daemon intake handler | N/A |

## Council deliverables (this directory)

- `target.md` — original framing
- `clean-arch.md`, `ddd.md`, `cfdb.md`, `graph-specs.md`, `agentry.md`, `security.md`, `anti-drift.md` — lens verdicts
- `synthesis.md` — this file
- `spec_draft.md` — the spec text the brief will land at `specs/concepts/target_repo.md`
- `brief_verbs.md` — composed brief 1 dispatch package
- `cfdb_drafts/*.cypher` — cypher rule drafts the brief will land at `.cfdb/queries/`

## Why these are drafts

Per CLAUDE.md §1 (cutoff), `specs/concepts/target_repo.md` and `.cfdb/queries/*.cypher` cannot be Claude-authored direct commits to `yg/agentry`. They land via brief dispatch into `agentry-self-host-v0`. The council artifacts in `council/target_repo/` are the **dispatch package** the captain (this session) submits; the dogfood team writes the actual files in its coder phase, runs the reviewers, opens the PR. Human merges per #8.
