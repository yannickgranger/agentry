# Brief 1b — security gates + collision-resistance + daemon migration

> Second half of the operator-requested brief 1 split. This brief lands
> the **behavior changes** on top of the structural scaffold from brief
> 1a: collision-resistant slug derivation, intake REJECT for missing
> target_repo, owner-allowlist intersection at intake, typed clone-URL
> builder migration at the daemon and shipper sites. **Closes security
> gaps G1 (slug collision), G2 (`_unknown` shared keyspace + remote
> fetch), and G3 (token-exfiltration via URL-fragment injection).**
>
> Dispatched only AFTER brief 1a has merged.

## Brief envelope

```json
{
  "id": "brf_council_target_repo_b1b",
  "project": null,
  "topology": { "name": "agentry-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": null,
    "issue_title": "feat(target_repo): security gates + collision-resistant slug + daemon migration (1b)",
    "issue_body": "<verb body — see below>",
    "acceptance": "cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh",
    "target_repo": "yg/agentry",
    "base_branch": "develop",
    "pr_title": "feat(target_repo): security gates + collision-resistant slug + daemon migration (1b)",
    "pr_body": "<see PR body section below>"
  },
  "budget": { "max_wall_seconds": 1500 },
  "escalation": "autonomous",
  "parent_brief": "brf_council_target_repo_b1a",
  "submitted_by": "council-target-repo-2026-05-09",
  "submitted_at": "<iso-8601 at dispatch>"
}
```

## Pre-dispatch checklist

- [ ] Brief 1a (`brf_council_target_repo_b1a`) PR has merged on `yg/agentry`.
- [ ] `cd /var/home/yg/workspaces/agentry && git pull --ff-only origin develop` confirms 1a is on develop tip.
- [ ] `bash scripts/arch-check.sh` passes on the 1a-merged tree (the 2 new cypher rules return 0).
- [ ] No daemon redeploy between 1a and 1b (1a touched no daemon binary code; 1b touches daemon.rs which DOES require redeploy on its own merge — this is a `redeploy_required: ["daemon"]` brief).

## Topology + acceptance + budget

Same as 1a: `agentry-self-host-v0`, workspace-wide acceptance with `--all-targets`, 1500s budget. **In addition, this brief sets `redeploy_required: ["daemon"]` because the intake REJECT logic and owner-allowlist gate change daemon admission behavior** — operator must redeploy daemon after merge per `docs/captain-doctrine.md`.

## Verb body (`issue_body`)

```
UPDATE crates/orchestrator-types/src/target_repo.rs at the slug method body: replace the today byte-map with a collision-resistant derivation — first encode every underscore character in the input as a doubled underscore (so the literal underscore byte sequence becomes two underscore bytes), then apply the existing byte map (replace non-alphanumeric and non-underscore with underscore). This makes the function injective over the allowed charset: distinct (owner, repo) tuples produce distinct slugs. Add a unit test in the same file demonstrating that the input yg/foo and the input yg_foo (which collided to yg_foo under the old derivation) now produce distinct slugs (yg_foo and yg__foo respectively). Also update the anchor_resolver.rs sanitize_target_repo_slug fallback path that brief 1a left in place: REMOVE the fallback (the typed accessor is now strict; if from_str rejects the input, sanitize_target_repo_slug returns the empty string sentinel and the caller treats it as a hard error). Note: this slug shape change invalidates any cfdb keyspace and cache marker for repos containing literal underscores in owner or repo segments. The only production target_repo is yg/agentry, which contains no underscores, so the cache invalidation is non-impactful in production. Test fixtures using underscored names will see one cache miss and re-extract on first post-1b dispatch.

UPDATE crates/orchestrator-runtime/src/intake_validation.rs at lines 47 through 58 (the validate_brief_contract_for_target body): REPLACE the unwrap_or _unknown fallback pattern with a hard reject — return early with a typed IntakeError MissingTargetRepo when the brief payload lacks target_repo or when TargetRepo::from_str rejects the value. NO fallback string anywhere in the new code path. Define IntakeError if it does not yet exist as a typed enum at the top of intake_validation.rs with at minimum two variants MissingTargetRepo and OwnerNotAllowed; if there is an existing intake error type elsewhere in the runtime (check daemon.rs and lib.rs for existing IntakeError or AdmissionError naming), extend that one instead — do not create a parallel error enum. Adjust the function return type accordingly.

UPDATE crates/orchestrator-runtime/src/daemon.rs at the four target_repo read sites (around lines 184, 956, 1360, 1403 — coder must locate the exact lines on the post-1a develop tip, since 1a may have shifted them slightly): replace each inline payload.get target_repo and_then as_str chain with brief.target_repo() call to the typed accessor exposed by orchestrator-types::Brief. Per-site fallback semantics: at the line 184 intake site, return early with IntakeError MissingTargetRepo on None (this is the call site where _unknown was previously substituted); at the line 1403 fetch_brief_profile skip-condition site, return early on None with a WARN log; at the line 956 meta-event-cohort branch, propagate None upstream to the caller; at the line 1360 resolve_repo_for_brief site, fall through to the existing project-resolution branch on None.

UPDATE crates/orchestrator-runtime/src/daemon.rs at the clone-URL builders around lines 196 and 1470 through 1475: replace the inline format pattern that interpolates target_repo into a https URL string with a call to the typed builder TargetRepo::clone_url passing the resolved forge_host. CLOSES the token-exfiltration vector G3 — a target_repo of yg/agentry@evil.example.com/foo is rejected at TargetRepo::from_str time (charset validation), so it never reaches the clone-URL builder; even if it did, the typed builder composes the URL from validated owner and repo fields rather than from the raw input string. The token bearing form at line 1470 (oauth2:token@host/path) is preserved — only the path interpolation moves to the typed builder.

UPDATE crates/orchestrator-runtime/src/daemon.rs at the brief intake handler (around the brief admission gate before ensure_target_extracted is called — coder locates the post-1a position): ADD an owner-allowlist intersection check. After Brief::target_repo returns Some(target_repo), check if target_repo.owner is present in cfg.forge.allowed_owners. If NOT present, return early with IntakeError OwnerNotAllowed and emit a BriefRejected event with reason indicating the owner failed the allowlist check. This gate runs BEFORE clone, slug derivation, or permit mint — it is the pre-mint gate, with permit-broker forge:write enforcement remaining as defense in depth. Add cohort_labels capture of the rejected target_repo to the BriefRejected event payload so dashboards can display the rejection.

UPDATE crates/agentry-role-runtime/src/shipper_runner.rs at the push_url_credential_free helper (around line 27 on the post-1a tree): replace the inline format pattern that builds the clone URL with a delegation to TargetRepo::clone_url. The pub fn signature stays — caller in shipper-runner binary is unchanged; only the body migrates.

UPDATE crates/orchestrator-types/src/brief.rs Brief struct: add field redeploy_required default to include the Daemon variant for THIS brief's runtime self-test only — actually NO, do not add Daemon to brief 1b's payload at the type level; instead the dispatch envelope sets redeploy_required: ["daemon"] in the brief payload (already supported by the existing Brief.redeploy_required field per specs/concepts/briefing.md RedeployTarget enum). No code change needed here — this verb is informational, captured in the brief envelope above.
```

## PR body

```
## Why

This is brief 1b of the target_repo canonicalization sequence — the
security-fix layer on top of brief 1a's structural scaffold. It closes
three vulnerabilities the council surfaced:

1. G1 — Slug collision (cross-target cache leak). yg/foo and yg_foo
   collapsed to the same slug under the old byte-map; the cache marker
   recorded only head_sha, so collided briefs served each other from
   cache. Fixed by underscore-pre-encoding in TargetRepo::slug.

2. G2 — _unknown shared keyspace + remote fetch. A brief with no
   target_repo silently routed to a shared cfdb keyspace AND attempted
   a real `git clone https://forge/_unknown.git`, leaking GITEA_TOKEN
   to anyone who created a literal _unknown repo on the forge. Fixed
   by intake REJECT (IntakeError::MissingTargetRepo).

3. G3 — Token exfiltration via URL-fragment injection. daemon.rs
   interpolated raw target_repo into a token-bearing clone URL; a
   target_repo of yg/agentry@evil.example.com/foo redirected the
   GITEA_TOKEN-bearing clone to an attacker-controlled host. Fixed by
   routing all clone-URL construction through TargetRepo::clone_url,
   which composes from validated owner+repo fields.

Plus the owner-allowlist gate at intake, closing the
permit-scope-decoupled gap where out-of-allowlist owners reached
filesystem extraction and clone before the eventual forge:write was
blocked.

## Verbs

UPDATE crates/orchestrator-types/src/target_repo.rs (slug → collision-resistant)
UPDATE crates/orchestrator-runtime/src/intake_validation.rs (REJECT replaces _unknown)
UPDATE crates/orchestrator-runtime/src/daemon.rs (5 sites: 4 reads → typed accessor; 2 clone-URL builders → TargetRepo::clone_url; 1 owner-allowlist gate added at admission)
UPDATE crates/agentry-role-runtime/src/shipper_runner.rs (push_url_credential_free → TargetRepo::clone_url)

## Wire compatibility

- brief.payload JSON shape: UNCHANGED.
- yg/agentry briefs continue to work — yg/agentry contains no underscore
  in owner or repo segments, so the slug change is byte-identical for the
  only production target_repo. yg/agentry's owner "yg" must be in
  cfg.forge.allowed_owners (already true on the existing daemon config).
- Briefs without target_repo are now REJECTED at intake (previously
  silently routed to _unknown). The dogfood team's captain CLI always
  sets target_repo per dispatch, so no real brief is affected. Only
  hand-crafted malformed briefs see the new behavior.

## Slug change cache impact

Test fixtures using target_repo values containing literal underscores in
owner or repo segments will see a cache miss on first post-1b dispatch
and re-extract their cfdb keyspace under the new slug shape. The only
production target_repo (yg/agentry) is unaffected. Existing cache
directories under the old slug shape become orphaned — operator can
manually delete them under /var/lib/agentry/cfdb/ after this brief
merges.

## Redeploy required

This brief sets redeploy_required: ["daemon"] in the brief envelope
per docs/captain-doctrine.md. Operator must run captain redeploy +
daemon swap after merge before dispatching the next brief.

## Acceptance

cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh

## Council artifacts

See council/target_repo/ for the full council package and brief_verbs_1a.md
for the predecessor brief.
```

## Wire-compat verification points (for the coder + reviewers)

1. `TargetRepo::slug()` for `"yg/agentry"` still produces `"yg_agentry"` (no underscore in input → no pre-encoding effect).
2. `TargetRepo::slug()` for `"yg/foo"` produces `"yg_foo"` (no change for this case either — `/` → `_`, no underscores in input).
3. `TargetRepo::slug()` for `"yg/foo_bar"` produces `"yg_foo__bar"` (NEW behavior: `_` in input → `__` in output).
4. `TargetRepo::slug()` for `"yg_foo/bar"` produces `"yg__foo_bar"` (NEW behavior). Distinct from #3 above — collision resolved.
5. Probe: dispatch a brief with `payload.target_repo` absent → daemon emits `BriefRejected` with reason matching `MissingTargetRepo`. No `_unknown` keyspace created.
6. Probe: dispatch a brief with `payload.target_repo: "evil-org/payload"` → daemon emits `BriefRejected` with reason matching `OwnerNotAllowed`. No clone, no extract, no permit minted.
7. Probe: dispatch a brief with `payload.target_repo: "yg/agentry@evil.example.com/foo"` → `TargetRepo::from_str` rejects via charset validation (`@` not in `[A-Za-z0-9._-]`). Daemon emits `BriefRejected` with reason matching `MissingTargetRepo` (or a more specific malformed variant if the IntakeError enum gains one). Token never reaches a clone attempt against `evil.example.com`.
8. Normal dogfood brief with `payload.target_repo: "yg/agentry"` → end-to-end flow unchanged from pre-1b.
