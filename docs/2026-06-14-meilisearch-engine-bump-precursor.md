# Precursor: Meilisearch engine bump for the retrieval cluster

**Type:** precursor note — no code change. Captures the engine-version
prerequisite for the roadmap retrieval cluster so it can be picked up when
that cluster is unlocked.

**Date:** 2026-06-14. The upstream-Meilisearch facts below carry a
knowledge cutoff — re-verify the exact version numbers against
meilisearch.com before acting on them.

## Why this note exists

The fleet's memory substrate (intents + lessons) runs on Meilisearch as a
**keyword** engine today. The roadmap plans semantic recall (embeddings) as
a later cluster, gated behind cost attribution. Meilisearch's vector/hybrid
capability — which would host that semantic layer with **no in-process
embedding library in the daemon** — has matured upstream, but the engine
agentry pins is too old to use it. The bump is the one prerequisite that can
land independently of the gating, so recording it now de-risks the cluster
later.

## Current state in agentry (ground truth, verified against develop)

- **Pinned engine:** `getmeili/meilisearch:v1.10` (`justfile`, the dev-up
  Meilisearch container line).
- **Usage is keyword-only — no embedders, no vectors.**
  `query_intents_and_lessons` issues a plain full-text `.with_query(intent)`
  with ranking score
  (`crates/orchestrator-memory/src/memory_query.rs`, fn
  `query_intents_and_lessons`). The port contract is spec'd as a keyword
  read: `relevant_for` (`specs/concepts/lessons.md ## LessonStore`).
  A grep for `embedder` / `vector` / `semanticRatio` / `hybrid` across the
  memory crate and the intent indexer returns nothing.
- **Two-index-per-repo architecture:** `intents-<slug>` and `lessons-<slug>`
  (`specs/concepts/lessons.md ### MeilisearchLessonStore`). The write side is
  still partly scaffold (`MeilisearchLessonStore` real impl is #946;
  `IntentIndexer` real client is #920); the **live** `LessonStore` is the
  Redis adapter (`RedisLessonStore`), not Meilisearch
  (`specs/concepts/lessons.md ## LessonStore`, `### RedisLessonStore`).

## Upstream Meilisearch state (as of 2026-06 — re-verify)

- **Hybrid search is GA** — keyword + semantic run in parallel and merge,
  controlled by a `semanticRatio` dial (0 = pure keyword, 1 = pure semantic).
- **Vector store stabilized** — HNSW-backed (codename "Hannoy"), the default
  for newly created indexes.
- **Embedders are first-class index settings** — local `huggingFace` (the
  model runs inside Meilisearch, no external service), plus `ollama` /
  `openAi` / `rest` / `userProvided`. Recent releases (≈v1.38, March 2026)
  optimized embedding-indexing performance.
- **v1.10 predates this stabilization.** In that release vector search was an
  experimental feature flag, not the GA store — so the pinned engine cannot
  serve the semantic layer as-is.

Sources:
- https://www.meilisearch.com/blog/March-2026-updates
- https://www.meilisearch.com/docs/capabilities/hybrid_search/overview
- https://www.meilisearch.com/blog/meilisearch-1-6
- https://github.com/orgs/meilisearch/discussions/677

## The prerequisite

Bump the pinned engine from **v1.10 → current GA** (re-verify the exact
target version). This is independent of the embedding work: it is a
substrate upgrade that unblocks Meilisearch-native embedders whenever the
retrieval cluster is picked up.

Scope of the bump for whoever lands it:

- The `justfile` Meilisearch container pin (and any prod/compose pin if one
  is introduced later).
- Re-run the dev-up path; confirm index creation and the existing keyword
  `captain memory query` path are unaffected. No behavioural change is
  expected — keyword full-text semantics are stable across the bump.
- No spec / pub-surface change — keyword usage is untouched, so the bump is a
  Mechanical-shape change (engine pin only).

## The EXTEND path when the retrieval cluster is reached

Gated behind **#2046** (cost & usage attribution unlocks the retrieval
cluster) → **#2048** (retrieval-layering) plus the ranked-borrow embeddings
in `docs/roadmap/next-next-admiral-captain-hierarchy.md`; the gating is set
out in `docs/roadmap/current-the-agentry-way.md` (retrieval-cluster
paragraph). When reached, the semantic layer is an **EXTEND of the existing
two-index architecture**, not a new subsystem:

1. Engine already bumped (this note).
2. Configure an embedder in the `intents-<slug>` / `lessons-<slug>` index
   settings — local `huggingFace`, or `ollama` / `rest` if embedding runs as
   a separate sidecar service.
3. Switch `query_intents_and_lessons` / `relevant_for` from a plain query to
   hybrid with a `semanticRatio`.

This keeps the daemon thin: Meilisearch owns the embedding math, the daemon
makes async search calls — **no in-process embedding library** (fastembed-rs
/ Candle) and no Python sidecar required. The lightweight + async target
shape is met by the search engine, not by new daemon dependencies. Compute
for an embedding is CPU-bound math, not I/O — async only helps the *call*, so
putting embedding behind the engine (or a sidecar) is what makes "lightweight
+ async" actually hold.

**Sequencing is the roadmap's call.** The embedding work stays gated behind
#2046 by design — the retrieval lift must be measurable via per-brief token
accounting before it can be evaluated. Only the engine bump is
precursor-eligible; do not jump the gate to wire embedders early.
