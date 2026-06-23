# Greenfield bootstrap — the walls and the recipe

When the fleet bootstraps a **fresh or near-empty repo** — a new hexagon set
(Bosun), or a future rescue target (`next-next-legacy-rescue-track.md`) — a
recurring set of **tool and process walls** fire that a populated, indexed repo
never exposes. Each is a *"fix the tool, not the workaround"* moment
(`feedback_no_tech_debt_for_speed`). This doc is the catalog + the durable-fix
status + the clean-slice brief recipe, so the walls are cleared **once**, not
re-walked per repo.

Source of the knowledge: the Bosun Secret/Image hexagon bootstraps
(`docs/rescue/hermit-crab-rescue.md`). The session that hit them first proved a
single thesis — **every greenfield wall is a fleet tool or brief assumption that
a non-empty, freshly-indexed repo would never trip.**

## The walls

| # | Wall (terminal cause) | Fires when | Root cause | Fix | Durability |
|---|---|---|---|---|---|
| 1 | ra-query sidecar crash at coder boot | empty repo | eager project-load `?`-errors "no projects" and kills the coder | `server.rs` eager-load made non-fatal (serve empty) | ✅ **merged** `yg/ra-query` |
| 2 | cfdb `NoProducerDetected` blocks intake | empty repo | `extract` on a repo with no code | `extract.rs` empty arm emits an empty graph + exit 0 | ✅ **merged** `yg/cfdb` |
| 3 | `pre_commit_callers_gate_failed` | empty **base** (no root `Cargo.toml`) | the per-brief ra-query sidecar booted on a still-empty repo and cannot index a crate the coder then creates | `base_has_cargo_workspace` skip in the coder runner | ⚠️ **body-patch only** |
| 4 | `pre_commit_callers_gate_failed` | new **leaf crate** in a **populated** workspace | a fresh leaf hexagon's pub surface has no callers yet + a stale sidecar index → *all* new pub items resolve to zero callers | stale-index guard in `decide_gate`: `≥2` new pub items **all** zero-callers ⇒ degrade-open `SkippedStaleIndex` (mirrors `dead_pub_check`) | ⚠️ **body-patch only** |
| 5 | `dead-pub` warn / gate | same as #4 | same | same stale-index guard (already present in `dead_pub_check` binary) | ⚠️ **body-patch only** |
| 6 | `recon-gate citation-unresolved` | a spec-promotion slice | the coder cites `specs/drafts/<x>.md` by line, then promotes it by **rewriting the draft to a stub** — overrunning its own citations | brief recipe: create the concept as a **copy**, leave the draft **intact** (below) | 📋 **brief recipe** |
| 7 | `pre_commit_callers_gate_failed` (genuine) | any slice | a speculative caller-less `pub` helper (e.g. `pub fn as_str`) | brief recipe: **no caller-less pub**; use a std trait impl (`Display`) or `pub(crate)` | 📋 **brief recipe** |
| 8 | SHA-fence mismatch | after an engine edit | runner binaries built from a different commit than the daemon | rebuild **all** runners from the daemon's commit (`cargo install … --root ~/.local`) | operational |
| 9 | reviewer batch-callers / tool drift | building tools from source | tool built from local `HEAD`, not the pinned rev | build tools from `.cfdb/*.rev` pinned rev, never local `HEAD` | operational |

`base-SHA` note: walls 1–5 are **engine** false-positives (the index/gate is
blind to a tree it hasn't indexed); walls 6–7 are **brief** issues (the coder
breaks its own inputs or adds dead surface); walls 8–9 are **operational** deploy
steps. None is a code-correctness failure — the coder writes correct code.

## The clean leaf-hexagon brief recipe

A leaf hexagon (Secret, Image, Release — independent, port-abstracted, no deps on
another hexagon) is dispatched as one slice. Proven shape:

- **Dispatch** — `target_repo` = the new repo; `topology` `agentry-self-host-v0:1`
  (the cheap-model ac-verifier fan-out); `kind` `feature`; 3 `behavior` contract
  anchors (the hexagon's invariants in prose); `payload.acceptance_criteria` a
  non-empty `Vec<String>` (intake fence — its absence silently elides the
  verifiers); `payload.acceptance` = `cargo fmt --check && cargo clippy
  --all-targets -- -D warnings && cargo test`; `budget.max_wall_seconds` 2400
  (the floor; the verifier tier alone is ~800s).
- **Verbs** — `CREATE <concept> (per <spec>.md ## <heading>)`, prose only, no
  `file:line` / no code. The spec is the contract; the coder owns the signatures.
- **Spec promotion (wall 6) — copy, do NOT gut the draft.** The concept heading
  is hard-coupled to its `pub` type (graph-specs is zero-baseline **both** ways),
  so concept + types land in the same slice. Verb: *create*
  `specs/concepts/<x>.md` by copying the draft body verbatim (front-matter
  `status: active`, `code_landing_pr` set); **leave `specs/drafts/<x>.md` exactly
  as it is** — do not stub, truncate, or delete it. The coder's recon cites the
  draft by line; gutting it fails the recon-gate. The vestigial draft is harmless
  (graph-specs reads only `specs/concepts/`); a later Captain pass sweeps promoted
  drafts.
- **Boundaries** — the concept set is exhaustive (no extra top-level `pub`); **no
  caller-less pub** helper (wall 7 — use `Display`, not an inherent `pub fn
  as_str`); build the **pure hexagon** (types + port traits + invariant), defer
  the real backend adapter to a later composition-root wiring; *declare, don't
  express*.

## The durability gap — where to capitalize next

- **Tier 1 (merged):** walls 1–2 are durable in `yg/ra-query` / `yg/cfdb` — any
  repo using those tools gets the fix free.
- **Tier 2 (the gap):** walls 3–5 live **only** in the throwaway-body patch
  (`~/workspaces/bosun-body-greenfield-fix.patch`), not on agentry `develop`'s
  gate code (`crates/coder-precommit`, `crates/agentry-role-runtime`). A fresh
  engine build — a later throwaway body, or the post-cutover evicted
  brief-lifecycle control-plane — would **not** carry them, and the walls recur.
  **Capitalize:** a fleet brief that lands the greenfield-tolerance guards
  (`base_has_cargo_workspace` skip + the `decide_gate` / `dead_pub_check`
  stale-index guards) on agentry `develop`. (The body is frozen at an old commit,
  so this is a re-apply to current code, not a patch cherry-pick.)
- **Tier 3 (this doc):** walls 6–7 + the dispatch shape. Reusable for every
  remaining Bosun hexagon and every future bootstrap. A later structural step
  could bake the recipe into a `captain new-brief` bootstrap-leaf shape so it is
  applied, not retyped.
