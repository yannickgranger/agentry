# Brief verbs index — target_repo migration

> Operator chose to **split** the original unified brief 1 into two
> sequential briefs (2026-05-09). This file is now an index pointing to
> the per-brief dispatch packages. The original unified envelope is
> preserved below for audit, but is NOT the dispatched form.

## Sequenced dispatch

| Order | File | Character | Wire-compat risk | Behavior changes |
|---|---|---|---|---|
| 1 | `brief_verbs_1a.md` | Structural scaffold | **Zero behavior change** for dispatched briefs | None visible |
| 2 | `brief_verbs_1b.md` | Security gates + behavior changes | Low (yg/agentry unaffected; only malformed briefs see new rejects) | Intake REJECT for missing target_repo, owner-allowlist gate, collision-resistant slug, typed clone-URL builder usage (closes G1+G2+G3) |
| 3 | (future) `brief_verbs_2.md` | Role-runner sweep | None | None |
| 4 | (future) `brief_verbs_3.md` | Broad payload-get cfdb ban | None | None |

Brief 1b dispatches **only after** brief 1a has merged + daemon redeployed if needed (1a does not require daemon redeploy; 1b does).

Brief 2 dispatches after brief 1b. Brief 3 dispatches after brief 2.

---

## Original unified brief 1 (preserved for audit; NOT dispatched)

> The text below is the pre-split brief envelope and verbs. The split
> distributes these verbs across `brief_verbs_1a.md` (CREATE/UPDATE
> covering type + accessor + sanitize/parse delegation + cfdb rules)
> and `brief_verbs_1b.md` (UPDATE covering intake REJECT, daemon
> migration, owner-allowlist gate, slug collision-resistance,
> shipper_runner clone-URL migration). Nothing is dropped; only the
> per-brief grouping changed.

The unified version is left below for diff-vs-current-state audit. If
the operator later decides to revert the split (e.g. because brief 1a
ships in <30 minutes and the dogfood team can absorb both back-to-back
without an intermediate merge), this section is the dispatch package.

### Original brief envelope

```json
{
  "id": "brf_council_target_repo_b1",
  "project": null,
  "topology": { "name": "agentry-self-host-v0", "version": 1 },
  "payload": {
    "issue_number": null,
    "issue_title": "feat(target_repo): canonicalize routing-key as TargetRepo type + cfdb fence + security gates",
    "issue_body": "<unified verb body — see brief_verbs_1a.md + brief_verbs_1b.md verb sections concatenated>",
    "acceptance": "cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && bash scripts/arch-check.sh",
    "target_repo": "yg/agentry",
    "base_branch": "develop",
    "pr_title": "feat(target_repo): canonicalize routing-key as TargetRepo type + cfdb fence + security gates",
    "pr_body": "<unified PR body — see synthesis.md for the original Why section>"
  },
  "budget": { "max_wall_seconds": 1500 },
  "escalation": "autonomous",
  "parent_brief": null,
  "submitted_by": "council-target-repo-2026-05-09",
  "submitted_at": "<iso-8601 at dispatch>"
}
```

The verb body would have been the union of `brief_verbs_1a.md`'s and
`brief_verbs_1b.md`'s verb sections. PR body would have combined both
PR bodies' Why + Verbs + Wire-compat sections.
