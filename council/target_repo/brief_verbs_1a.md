# Brief 1a — type + accessor + cfdb fence (zero behavior change)

> Operator-requested split of the original brief 1. This brief is the
> **structural scaffold**: it lands the canonical `TargetRepo` type, the
> lazy `Brief::target_repo()` accessor, the two cfdb fence rules, and
> migrates the existing parse/sanitize call sites to delegate through the
> typed value. **No behavior visible to dispatched briefs changes.** The
> security gates (intake REJECT, owner-allowlist, collision-resistant
> slug, typed clone-URL builder) ship in brief 1b after this lands.

## Brief envelope

```json
{
  "id": "brf_council_target_repo_b1a",
  "project": null,
  "topology": { "name": "agentry-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": null,
    "issue_title": "feat(target_repo): canonical TargetRepo type + Brief accessor + cfdb fence (1a)",
    "issue_body": "<verb body — see below>",
    "acceptance": "cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh",
    "target_repo": "yg/agentry",
    "base_branch": "develop",
    "pr_title": "feat(target_repo): canonical TargetRepo type + Brief accessor + cfdb fence (1a)",
    "pr_body": "<see PR body section below>"
  },
  "budget": { "max_wall_seconds": 1500 },
  "escalation": "autonomous",
  "parent_brief": null,
  "submitted_by": "council-target-repo-2026-05-09",
  "submitted_at": "<iso-8601 at dispatch>"
}
```

## Topology + acceptance + budget

Same rationale as the unified brief 1 (see `brief_verbs.md` index): `agentry-self-host-v0` for foundational-type changes, `--all-targets` because new tests are added, `--workspace` because `orchestrator-types` is foundational, 1500s budget for workspace-wide rebuild on reviewer-mechanical.

## Verb body (`issue_body`)

```
CREATE specs/concepts/target_repo.md: full spec body per council/target_repo/spec_draft.md (canonical concept doc declaring TargetRepo and TargetRepoParseError as h2 concept nodes; Operational invariants and Context mapping as h4 prose; Aliases enumeration as h4 prose; migration plan as h4 prose). Operational invariants section notes that intake REJECT for missing target_repo, owner-allowlist intersection at intake, collision-resistant slug, and clone_url builder coverage are documented invariants whose enforcement code lands in brief 1b — the spec describes the end state, brief 1b lands the runtime gates.

CREATE crates/orchestrator-types/src/target_repo.rs: pub struct TargetRepo { forge: ForgeId, owner: String, repo: String } with private fields; pub enum TargetRepoParseError with variants Empty, MissingOwner, MissingRepo, OwnerInvalidChars, RepoInvalidChars, OwnerStartsWithDotOrDash, RepoStartsWithDotOrDash, TooLong, UnknownForgePrefix; impl FromStr accepting both bare owner/repo (binds forge from a default-forge accessor exposed by crate-internal API; if no default-forge plumbing exists yet in orchestrator-types, store forge as a String field with a placeholder constant value during brief 1a — the typed ForgeId can come later) and forge-qualified forge:owner/repo; impl Display emitting bare owner/repo for wire compatibility; pub fn forge, owner, repo, slug, clone_url, cfdb_keyspace, display_qualified; impl Serialize emitting the bare wire form; impl Deserialize delegating to FromStr; charset validation per spec Operational invariants section. IMPORTANT: the slug method body in brief 1a uses the IDENTICAL byte-map as the current sanitize_target_repo_slug function (replace non-alphanumeric and non-underscore with underscore) — do NOT introduce the underscore-pre-encoding collision-resistance change in this brief; that change lands in brief 1b alongside the security gates. The clone_url method body composes https://forge_host/owner/repo.git from the typed value — the method exists in brief 1a but no caller migrates to it in brief 1a; daemon and shipper_runner callers migrate in brief 1b.

UPDATE crates/orchestrator-types/src/lib.rs: add pub mod target_repo; pub use target_repo::{TargetRepo, TargetRepoParseError}; re-export at the end of the public items list

UPDATE crates/orchestrator-types/src/brief.rs at the impl Brief block (after the with_cohort_labels method): add pub fn target_repo(&self) -> Option<TargetRepo> that reads self.payload.get the literal target_repo string then and_then converts to str then and_then maps through TargetRepo::from_str ok variant — lazy parse, no cache, returns None on missing or malformed input. This accessor exists in brief 1a but has zero callers — the daemon and role-runner migration to use it ships in brief 1b and brief 2 respectively.

UPDATE crates/orchestrator-runtime/src/anchor_resolver.rs at the sanitize_target_repo_slug function body (around line 50): replace the inline byte-map body with a delegation that constructs a TargetRepo via from_str and calls slug on the result, BUT preserve the pub fn signature (still accepts &str, still returns String) so the existing caller in for_target_repo (around line 32) compiles unchanged. Behavior MUST be byte-identical: TargetRepo::slug uses the same byte-map as the current free fn. If from_str rejects the input (charset/length/structure), preserve current behavior by falling back to the inline byte-map for source-compat — log nothing, just preserve today's permissive sanitization. NOTE: this is a transitional bridge during brief 1a; brief 1b makes the validation strict and removes the fallback.

UPDATE crates/orchestrator-runtime/src/redis_io.rs at the parse_target_repo definition (around line 457): delete the parse_target_repo free function entirely. Route the one caller in fetch_profile (around line 404) through TargetRepo::from_str followed by accessing owner and repo via the typed value's owner and repo methods. The ProfileFetchError MalformedTargetRepo variant is preserved but constructed from the typed parse error context, string-formatted to preserve the exact operator-tooling-matched error message wire-shape: format the error as the existing string "malformed target_repo (expected `<owner>/<repo>`): <input>" so any operator tooling regex-matching this message keeps working.

CREATE .cfdb/queries/arch-ban-target-repo-slug-free-fn.cypher: full content per council/target_repo/cfdb_drafts/arch-ban-target-repo-slug-free-fn.cypher

CREATE .cfdb/queries/arch-ban-parse-target-repo-free-fn.cypher: full content per council/target_repo/cfdb_drafts/arch-ban-parse-target-repo-free-fn.cypher
```

## PR body

```
## Why

This is brief 1a of the target_repo canonicalization sequence — the
structural scaffold. It lands the canonical TargetRepo type, the lazy
Brief::target_repo() accessor, the two cfdb fence rules, and migrates
the existing parse/sanitize call sites to delegate through the typed
value. NO behavior visible to dispatched briefs changes.

The security gates (intake REJECT for missing target_repo,
owner-allowlist intersection at intake, collision-resistant slug
derivation, typed clone-URL builder usage at the clone sites) ship in
brief 1b on top of this scaffold. Splitting the original brief 1
reduces self-review failure risk on the upper-edge file count and
keeps the dogfood team safe — if 1a fails review, no production
behavior is at stake.

## Wire compatibility

- brief.payload JSON shape: UNCHANGED.
- sanitize_target_repo_slug pub fn: signature UNCHANGED, byte-identical
  output for valid inputs (delegates to TargetRepo::slug which uses the
  identical byte-map).
- parse_target_repo: DELETED, but only one production caller existed
  (fetch_profile) and it is rerouted through TargetRepo::from_str with
  identical validation rules. Error message wire-shape preserved.
- yg/agentry briefs in flight, replayed from Redis, or dispatched by
  older captain CLI binaries continue to work bit-identically.

## Verbs

CREATE specs/concepts/target_repo.md
CREATE crates/orchestrator-types/src/target_repo.rs
UPDATE crates/orchestrator-types/src/lib.rs
UPDATE crates/orchestrator-types/src/brief.rs
UPDATE crates/orchestrator-runtime/src/anchor_resolver.rs
UPDATE crates/orchestrator-runtime/src/redis_io.rs
CREATE .cfdb/queries/arch-ban-target-repo-slug-free-fn.cypher
CREATE .cfdb/queries/arch-ban-parse-target-repo-free-fn.cypher

## What's NOT in this brief (deferred to 1b)

- intake_validation.rs _unknown fallback removal → brief 1b
- daemon.rs target_repo read sites migration → brief 1b
- daemon.rs clone-URL builder migration to TargetRepo::clone_url → brief 1b (closes token-exfil G3)
- daemon.rs owner-allowlist intersection at intake → brief 1b
- shipper_runner.rs push_url_credential_free migration → brief 1b
- TargetRepo::slug collision-resistance via _ → __ pre-encoding → brief 1b

## Acceptance

cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh

The arch-check.sh run loads the 2 new cypher rules from .cfdb/queries/
automatically. 0 violations expected on the post-migration tree.

## Council artifacts

See council/target_repo/ for the full council package: framing, 7 lens
verdicts, synthesis (including the 1a/1b split rationale), spec draft,
cypher drafts, and brief_verbs_1a.md / brief_verbs_1b.md.
```

## Wire-compat verification points (for the coder + reviewers)

1. `TargetRepo::from_str("yg/agentry")` returns `Ok(TargetRepo)` with `owner = "yg"`, `repo = "agentry"`.
2. `TargetRepo::slug()` for `"yg/agentry"` produces `"yg_agentry"` (byte-identical to today's sanitize output).
3. `sanitize_target_repo_slug("yg/agentry")` produces `"yg_agentry"` (delegating, but identical bytes).
4. `fetch_profile("yg/agentry", ...)` produces an identical HTTP request to today (URL, headers, body).
5. `Brief::target_repo()` on a brief with `payload.target_repo = "yg/agentry"` returns `Some(TargetRepo)`. On a brief with no payload field, returns `None`. **Important: returning None is NOT yet a daemon error in brief 1a — the daemon doesn't call this accessor yet. The intake REJECT logic ships in brief 1b.**
6. The 2 cfdb rules return 0 rows after migration.
