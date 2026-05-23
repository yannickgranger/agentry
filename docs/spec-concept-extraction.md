# Spec concept extraction — methodology

How we surface latent spec content (sub-type headings, behavioral
prose) from `specs/concepts/*.md` into a council worklist, deliberate
ownership and duplication, restructure code in place, then widen the
graph-specs gate to the new granularity.

This is the inverse of authoring forward. Information already exists
in the corpus — buried in H4 subsections, often tagged "(not enforced
by graph-specs)" — but is invisible to the type-level concept gate.
Extraction → council → drain promotes it to canonical without
rewriting from scratch.

## When to run this

- The graph-specs gate is shallow and you want to widen it (e.g. gate
  trait method signatures, gate pub fn surface, gate pub const
  values). The widening is the **consequence** of canonical specs at
  the new grain; you cannot widen without that grain.
- An audit finds spec scars — H4s parented under adapter structs that
  describe abstract behavior, doctrine prose scattered across many
  specs, recurring section titles that suggest a missing canonical
  doc.
- Periodic hygiene (quarterly?) — H4s accumulate as authors fold new
  behavior into existing specs under whichever H2 was closest.

This is **not** for fixing one spec at a time — `/pre-council` already
covers single-scar deliberation. This is for batch extraction across
the corpus.

## Workflow

```
extract H4 inventory
        │
        ▼
cluster + score (heuristic)
        │
        ▼
materialize specs/_temp/concept-extraction.md
        │
        ▼
council ratifies dispositions (one pass over the full file)
        │
        ▼
drain row-by-row: code refactor + spec edit per disposition
        │   (each merge removes a row)
        ▼
file empty → canonical specs are at the new grain
        │
        ▼
widen graph-specs gate (add the new equivalence rule)
```

The temp spec is **transitional**. Empty file = drain complete = gate
can widen. The leading underscore in `specs/_temp/` keeps it outside
`specs/concepts/`, which is the only path graph-specs walks
(`specs/dialect.md` §"Registry boundary"). So the worklist is
invisible to the gate by construction.

## The heuristic pipeline

Three signals per H4, picked in priority order:

1. **Title-derived crate.** Tokenize the H4 title, lowercase, strip
   parens, split on word boundaries. Look up each token (and adjacent
   pairs) against a token→crate index built from cfdb (`:Item.name`
   lowered, plus file basenames without `.rs`). Distinctive tokens
   like `auth_probe`, `daemon`, `reaper`, `materialization` resolve to
   their owning crate with high confidence. Generic tokens like
   `invariants`, `mapping`, `flow` don't resolve.

2. **Parent H2 crate.** Each H2 in `specs/concepts/` is itself a pub
   type name (217 of 217 H2s match a pub type — that's the gate's
   current rule). Look up the parent H2 → cfdb → crate. This is the
   strong signal for generic-title H4s where the parent H2 *is* the
   concept and the H4 is invariants/notes about it (`## ProfileFetchError
   #### Operational invariants`).

3. **Body identifier counts.** Backticked identifiers in the H4 body
   resolved to their crates, picked by mode. Noisy because the typed
   surface (`orchestrator-types`) is cited everywhere; use as a
   fallback signal only.

Priority: title (high-confidence) > parent (high for generic
headings, medium otherwise) > body (low) > `?` (none).

Each row carries `signal: title:<tok>|parent:<H2>|body|none` and
`confidence: high|medium|low|none` so council can skim
high-confidence rows and focus deliberation on low/none.

## Tags

Pre-applied to flag rows that fit a known disposition without
deliberation:

- `UNGATED_BY_DESIGN` — title contains `(not enforced by graph-specs)`
  or `(out of scope ...)`. Council confirms: do we widen the gate to
  cover this, or accept ungated and document why?
- `DOCTRINE_CANDIDATE` — title matches a cross-cutting policy pattern
  (`Trust boundaries`, `Forbidden patterns`, `Intentional non-goals`,
  `Ubiquitous language`, `Cross-references`, `Enforcement`, `Public
  items`, `Aliases`). Likely disposition: `EXTRACT_DOCTRINE_DOC`.
- `TRANSIENT_CANDIDATE` — title matches `Migration` / `Migration plan`
  / `Migration appendix`. Likely disposition: `DELETE_TRANSIENT` once
  the migration has landed.

Tags are hints, not commitments. Council can override.

## Disposition vocabulary

Council fills `proposed_disposition:` per row (or per cluster) from:

- `PROMOTE_TO_H2` — becomes a concept H2 in some
  `specs/concepts/<name>.md`. Use when the H4 describes a bounded
  context or abstract concept that deserves its own spec entry. The
  `code_refactor` slot names what code moves/renames to match.
- `MERGE_INTO <target>` — fold into another existing concept. Use
  when the H4 is a duplicate or sub-aspect of a concept already
  spec'd elsewhere.
- `EXTRACT_DOCTRINE_DOC` — promote to `docs/<topic>.md`. Use for
  cross-cutting policy that isn't a concept (security boundaries,
  operational doctrine, naming conventions).
- `KEEP_AS_H4_PROSE` — stay as narrative under the current parent;
  never gate. Use when the content is genuinely descriptive prose
  about an existing concept, not a separable concept itself.
- `DELETE_TRANSIENT` — was migration scaffolding for a prior PR,
  drop. Use when the H4 documented a since-completed transition.

## Clustering

H4s are grouped by `dup_class` (the title normalized — parens
stripped, backticks dropped, lowercased). When `cluster_size > 1` the
temp spec emits a cluster header above the group and council ratifies
**one disposition for the whole cluster.** Drain still happens
row-by-row but the decision was made once.

For the 2026-05-23 extraction, the only multi-row clusters were
`operational invariants` (×10) and `context mapping` (×2). The
remaining 38 rows are unique-titled.

## Sort key

Rows are sorted by `(-cluster_size, dup_class, owning_crate, file)`:
multi-row clusters first (so the council header lands before its
rows), then alphabetical within cluster, then grouped by inferred
crate, then by source file. The drain order is whatever council
chooses after dispositions are filled in — the sort is for review
ergonomics during ratification, not for execution.

## Generation

The extraction is mechanical. Reusable Python lives at
`/tmp/gen_temp_spec_v2.py` in the session that produces the file (it
isn't versioned because the inputs — cfdb keyspace + specs corpus —
evolve, and the script is regenerated when re-run). The script reads
two intermediate files: `/tmp/pubname_to_crate.tsv` (pub item name →
crate, from cfdb) and `/tmp/cfdb_tokens.tsv` (token → crate → weight,
from cfdb names + file basenames). Both are derived from a fresh
`cfdb extract --workspace . --keyspace agentry`.

Re-runs should always rebuild the cfdb keyspace before running the
script. The token index is the load-bearing input — a stale index
mis-attributes ownership.

## Deltas (track changes here)

### v1 — 2026-05-23 (initial)

- Heuristic: body-identifier counts only.
- Result: 14/50 rows had `owning_crate = ?`; 25/50 over-attributed to
  `orchestrator-types` (the central typed surface dominates body
  mentions). Substrate-auth specifically misattributed despite
  living in `orchestrator-runtime::auth_probe`.

### v2 — 2026-05-23 (refined, current)

- Added title-token lookup against cfdb name+basename index.
- Added parent-H2 crate lookup (parent H2 is a pub type → cfdb →
  crate).
- Added priority: title (high) > parent (high for generic titles,
  medium otherwise) > body (low) > `?` (none).
- Added `signal` + `confidence` fields per row.
- Added `UNGATED_BY_DESIGN`, `DOCTRINE_CANDIDATE`,
  `TRANSIENT_CANDIDATE` tags pre-applied.
- Result: `?` dropped from 14 → 2; high-confidence rows: 28; medium:
  19; low: 1; none: 2. Substrate-auth correctly attributed to
  `orchestrator-runtime` via `title:auth_probe`.

Future deltas:

- Method-level extraction (port trait methods) once the gate is
  widened to method signatures — H4 inventory is the type-grain
  worklist; method-grain extraction is a parallel pipeline.
- HIR-level resolution of identifiers (cfdb v0.5 surfaces `:Item.kind
  = "method"` with `parent_trait`) once stable, removes ambiguity in
  body-identifier counts.
