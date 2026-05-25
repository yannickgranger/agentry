# Lessons

The bounded context that owns *patterns extracted across multiple
briefs*. Where `outcome::Verdict` records the terminal kind of one
brief and `review::ReviewFinding` records one actionable issue within
one role run, a `Lesson` records a recurring root-cause pattern
observed across N briefs and classified by a closed kind. Lessons are
queryable evidence the captain consults at planning time so the fleet
stops re-walking the same rake.

Distinct from `outcome::Verdict` (one per brief, terminal record),
`review::ReviewFinding` (zero-or-many per role run, transient per
gate), `trace_metric::TraceMetric` (one per brief, folded evidence),
and the operator-scope `feedback_*.md` memory under
`~/.claude/projects/.../memory/` (human-authored, single-operator).
Lessons are fleet-authored, cross-brief, and consumed by the
operational planning surface.

Produced by the `dreaming` bounded context's diagnostic crew. Consumed
by `captain ground` during brief authoring.

## LessonKind

The closed set of recurring failure pattern classes the diagnostic
crew emits. Variants name the structural shape of the failure, not
the domain:

- `RepeatedFailure` — the same root cause observed in N≥k briefs
  (default k=3, configurable per crew member).
- `DoctrineGap` — a brief failed because no spec section covered the
  case the crew encountered. Lesson body cites the missing
  `specs/concepts/` H1 the doctrine would have addressed.
- `FenceGap` — a brief introduced a structurally preventable defect
  that no cfdb ban / lint / validator catches. Lesson body proposes
  the fence shape (rule type + target qname pattern).
- `SplitBrain` — two bounded contexts redefined the same concept.
  Lesson body cites the colliding `specs/concepts/` files and the
  proposed merge / delegation.
- `DriftFromSpec` — code diverged from `specs/concepts/` H1 prose
  without a corresponding spec update. Lesson body cites the qname
  and the spec section it drifted from.
- `BoyScoutDebt` — latent debt hotspot identified by audit but not
  yet remediated. Lesson body cites the audit finding and the
  proposed remediation scope.
- `CrystallizingDrift` — fence-emission attenuation at the structural
  layer: a fence rule emitted at Severity Warn instead of Severity
  Blocker, a baseline / allowlist / ceiling file (populated or empty),
  or deferral language in code comments or PR bodies such as 'ratchet
  later', 'Slice N tightens', or 'demoted until'. Lesson body cites
  the attenuated fence and the doctrinal-correct alternative (Blocker
  from day 1 plus same-PR cleanup, or sequenced cleanup briefs first).

Closed and additive-only — new variants land in their own brief with
a fence update.

## LessonStatus

The closed set of promotion states for a `Lesson`. A Lesson is born
`Provisional`; the dreaming arc's `LessonCouncil` (Slice B of #601)
promotes it to `Accepted` on unanimous Accept verdicts and to
`Rejected { rationale }` on any dissent. `captain ground` renders
status-aware tags so a planning-time reader weighs evidence accordingly.

- `Provisional` — diagnostic crew wrote the Lesson but the council has
  not yet ruled. Default for newly-emitted lessons.
- `Accepted` — council ruled unanimously Accept. Fleet-truth.
- `Rejected { rationale }` — council ruled Reject. The `rationale` carries
  the dissenting lens's reason. Lessons are not deleted; rejection is
  part of the audit trail.

Closed and additive-only.

## LessonId

Opaque identifier for a single lesson. Prefixed (`lsn_…`) so it is
distinguishable at a glance from `brf_…`, `agt_…`, `prm_…`. Unique
across the lifetime of the lessons index.

## Lesson

One classified pattern. Fields:

- `id: LessonId` — see above.
- `kind: LessonKind`.
- `summary: String` — one-line human-readable headline; MUST fit on a
  single grounding-sheet line (≤120 chars enforced at construction).
- `status: LessonStatus` — see ## LessonStatus.
- `evidence: Vec<BriefId>` — the briefs the diagnostic crew folded to
  derive the pattern. Brief-origin lessons (post_mortem_clusterer and
  any future brief-folding crew) reject empty evidence at the
  producer's constructor — a brief-folding lesson without a triggering
  brief is opinion, not learning. Sweep-origin lessons (the
  routine-tick scan crew: crystallizing-drift-hunter,
  split-brain-hunter, graph-specs-checker, cfdb-sweeper,
  clean-arch-auditor) permit empty evidence because the pattern is
  derived from workspace state rather than from prior briefs; the
  summary and proposed_fence fields carry the evidentiary load. The
  Lesson struct itself imposes no construction-time evidence check —
  the invariant is per-producer.
- `proposed_fence: Option<String>` — structural remediation the
  diagnostic crew prescribes (cypher rule path, lint rule name,
  validator name, or spec section to add). Absent when the pattern
  is identified but the fence is not yet designed.
- `discovered_at: shared_kernel::Ts`.
- `superseded_by: Option<LessonId>` — points at a more specific
  lesson that subsumes this one. Lessons are not deleted; they are
  superseded so the grounding sheet can still resolve historical
  references in older briefs.

Round-trips through serde. Storage v1 is one markdown file per
lesson under `lessons/` in the agentry repo — human-readable,
git-tracked, easy to audit. Migrates to a redis-queryable index when
planning-time read latency justifies it; the migration is a separate
brief with its own fence.

## LessonStore

The write+query **persistence port** for lessons — the **sole** lessons
port, the abstraction the dreaming post-mortem writes through and the
captain reads through. `LessonStore::relevant_for` is the read contract:
it queries, `persist` adds durable writes, and both query operations
share one match algorithm (the tokenizer + field predicate extracted to
`orchestrator-types`, so every backend scan agrees on relevance and can
never drift into two algorithms). Two async operations (async because the
durable adapter is async):

- `persist` — durably store one lesson, idempotent on `lesson.id`:
  persisting the same id twice overwrites the record and does not
  duplicate it.
- `relevant_for` — the read contract, fallible and async: return
  lessons matching keywords in `payload` (summary / evidence
  `BriefId` / `proposed_fence`), sorted by `discovered_at` descending.

**The backend is an implementation detail behind the port.** Storage may
be redis or meilisearch; producers and consumers never name a concrete
backend. **Invariant: there is ONE LessonStore per environment.** All
producers (the dreaming post-mortem on `Failed`, the future sleeptime
writer on `Shipped` per #474) and all consumers (captain ground) go
through the same store, so the fleet has a single lessons corpus, not
competing stores. `captain ground` reads its `## Prior lessons` grounding
section through this same `LessonStore` (the redis-backed `RedisLessonStore`
in the live path), so the captain consults exactly the lessons the dreaming
post-mortem persists — closing the dream->lesson loop with one corpus behind
one store.

**Implementing modules.** The Redis adapter
(`RedisLessonStore`) is implemented at
`orchestrator_infra::lesson_store_redis`; the Meilisearch init
scaffold (`MeilisearchLessonStore` unit struct plus
`init_meilisearch_indexes`) lives at
`orchestrator_runtime::memory_init`. Both go through the same trait
contract; selection between them is a startup wiring choice in
`bin/orchestratord.rs`.

```rust
#[async_trait]
pub trait LessonStore: Send + Sync {
    async fn persist(&mut self, lesson: &Lesson) -> Result<(), String>;
    async fn relevant_for(&self, payload: &str) -> Result<Vec<Lesson>, String>;
}
```

### RedisLessonStore

The durable storage variant of `LessonStore`, backed by a redis
`ConnectionManager`. Stores the full typed `Lesson` as serde_json keyed
`agentry:lessons:<lesson_id>` (the typed record is serialized, not
hand-mapped field strings) and maintains a membership SET
`agentry:lessons:ids` so `relevant_for` enumerates candidates without a
`SCAN`. `persist` upserts both idempotently (SET overwrites, SADD is a
no-op for an existing member); `relevant_for` enumerates the index,
deserializes each record, applies the SAME shared token-match predicate
(the `orchestrator-types` tokenizer + field predicate), and returns
matches sorted by `discovered_at` descending. A membership-index id
without a backing record, or an
undeserializable record, is skipped rather than failing the query.

### MeilisearchLessonStore

The full-text-search variant of `LessonStore`, backed by a Meilisearch
instance. Uses a **two-index-per-target_repo** architecture: one index
for intents and one for lessons, both scoped to a single target repo.

**Slug convention.** The target_repo string with every `/` replaced by
`-` is the slug. For example, `yg/agentry` → `yg-agentry`. The two
index names for that repo are `intents-yg-agentry` and
`lessons-yg-agentry`.

**Intents index schema** (`intents-<slug>`):

- `primaryKey`: `brief_id`
- Searchable fields: `pr_title`, `pr_body`, `verb_summary`, `lesson_ids`
- Filterable attributes: `topology`, `outcome`, `rework_count`,
  `finding_categories`, `topic_tags`
- Sortable attributes: `submitted_at`, `wall_seconds`

**Lessons index schema** (`lessons-<slug>`):

- `primaryKey`: `lesson_id`
- Searchable fields: `title`, `body`, `context`
- Filterable attributes: `topic_tags`, `severity`, `category`
- Sortable attributes: `created_at`, `recurrence_count`

**Idempotent index creation contract.** Re-running `init_meilisearch_indexes`
for the same slug must be a no-op: if the index already exists with the
correct schema, the call returns `Ok(())` without modifying it. This
allows safe re-invocation at startup without schema drift.

**Implementation status.** `MeilisearchLessonStore` is a unit struct in
Slice A (`crates/orchestrator-runtime/src/memory_init.rs`). Slice B
(#946) fills in the `LessonStore` trait impl with a real
`meilisearch_sdk::Client` field and live index creation calls.

## LessonsFileSchema

The human-canonical markdown form of lesson documents stored in a
target repo. A single file at `<target_repo_root>/.agentry/lessons.md`
accumulates all per-target-repo lessons over time. The file is
fleet-authored (written by `LessonsWriterClaude`) and human-readable —
operators can audit the full lesson history with a plain git log.

**Per-lesson structure.** One lesson = one H2 block:

```markdown
## <lesson title — one line, ≤120 chars>

<context paragraph: what pattern was observed, which briefs triggered it,
why it is generalizable>

<recommendation paragraph: the structural change, fence, or doctrine
update the fleet should apply to prevent recurrence>

​```json
{
  "brief_id": "<brf_…>",
  "outcome": "Shipped | Failed",
  "topology": "<topology-name>",
  "submitted_at": "<ISO-8601>"
}
​```
```

The H2 title is the lesson's human headline. The body carries two prose
paragraphs (context + recommendation). The trailing fenced JSON block is
the brief evidence footer — `brief_id` identifies the source brief,
`outcome` is its terminal verdict, `topology` is the pipeline it ran on,
and `submitted_at` is when it was dispatched. The JSON keys are fixed;
`LessonsIndexer` (#922) parses them to populate the filterable
attributes of the `lessons-<slug>` Meilisearch index.

**Append-only semantics.** Lessons are never edited or deleted in-place.
A correction takes the form of a new H2 lesson that supersedes the prior
one. Supersession is expressed via `LessonStatus` (see `## LessonStatus`
above): the newer lesson's structured `Lesson` record sets
`superseded_by` on the older record. The markdown file retains both H2
blocks; the structured index reflects the supersession state so
`captain ground` weighs evidence correctly.

**Schema is the contract for M4.** The H2-titled lessons in this file
are exactly what `LessonsIndexer` (M4 #922) parses into the
`lessons-<slug>` Meilisearch index. The markdown structure defined here
IS the schema that M4 implements against; changes to this H2 layout
require a coordinated update to the `LessonsIndexer` parser.

## IntentIndexer

The write-side indexer for the memory substrate's **intents** corpus (#474 M2 of
#919). After a brief reaches a terminal verdict (`Shipped` or `Failed`), the
daemon emits a `chain_trigger` that drives the intent-indexer role; the role
writes one document per brief to the `intents-<slug>` Meilisearch index so the
captain can do semantic retrieval over past intent patterns at planning time.

**Trigger.** Terminal Shipped/Failed verdict → daemon `chain_trigger` emission
→ intent-indexer role run. Slice C of #920 wires the daemon emission and the
role JSON + topology JSON.

**Index and schema.** One index per target repo, named `intents-<slug>` where
`<slug>` is the target_repo string with every `/` replaced by `-` (e.g.
`yg/agentry` → `intents-yg-agentry`):

- `primaryKey`: `brief_id`
- Searchable fields: `pr_title`, `pr_body`, `verb_summary`, `lesson_ids`
- Filterable attributes: `topology`, `outcome`, `rework_count`,
  `finding_categories`, `topic_tags`
- Sortable attributes: `submitted_at`, `wall_seconds`

**Idempotency.** Re-indexing the same `brief_id` overwrites the document
(last-writer-wins on `primaryKey`). Safe to re-run on retry or on daemon
restart without producing duplicate records.

**Implementation status.**
- Slice A1 (#920): `pub struct IntentIndexer` (unit struct) +
  scaffold `index_brief` fn in
  `crates/agentry-role-runtime/src/intent_indexer.rs`. Satisfies
  graph-specs concept-equivalence.
- Slice B (#920): fills in `index_brief` with a real
  `meilisearch_sdk::Client` field and live index write call.
- Slice C (#920): wires the daemon `chain_trigger` emission on terminal
  verdict, adds the role JSON
  (`seed/roles/intent-indexer-agentry-v1.json`) and topology JSON
  (`seed/topologies/agentry-sleeptime-v0.json`).

Distinct from `LessonStore` (the read/write port for *lessons*, not
intents), `MeilisearchLessonStore` (the full-text backend for the lessons
corpus), and `MemoryAction` (the captain CLI surface for substrate
administration). `IntentIndexer` is the role-side write path for the
intents corpus only.

## LessonsWriterClaude

The LLM-driven role (claude provider) that decides whether a completed
brief contains a generalizable lesson and, when it does, writes that
lesson to `.agentry/lessons.md` in the target repo. Part of M3 (#921).

**Role kind.** LLM-driven (claude provider). Distinct from the
pure-Rust `IntentIndexer` sibling, which writes deterministically with
no LLM decision boundary. `LessonsWriterClaude` introduces a judgment
call — "is this brief's outcome a generalizable pattern?" — that
requires language-model reasoning over the brief's full intent document.

**Input contract.**

- `source_brief_id` — the `brf_…` identifier of the SOURCE brief whose
  terminal verdict triggered this writer. This is NOT the writer's own
  run id; it mirrors the `source_brief_id` pattern established by
  `IntentIndexer`. The daemon passes `source_brief_id` in the
  `chain_trigger` payload.
- Intent document — fetched from the `intents-<target_repo_slug>` index
  (see `## MeilisearchLessonStore` for slug convention) using
  `source_brief_id` as the primary key. The document carries `pr_title`,
  `pr_body`, `verb_summary`, `outcome`, `topology`, `submitted_at`, and
  `rework_count` — the full context the writer reasons over.

**Decision.** The writer's LLM invocation produces one of two verdicts:

- `EmitLesson { lesson, markdown_snippet }` — a generalizable pattern is
  present. The writer returns a structured `Lesson` (see `## Lesson`) and
  the ready-to-append markdown snippet conforming to
  `## LessonsFileSchema`.
- `SkipWithRationale { rationale }` — no generalizable pattern detected.
  The rationale is a one-sentence explanation logged to the brief's
  `state_log` for auditability; no file is modified.

The LLM judgment criteria: the lesson must be actionable (there is a
fence, spec, or doctrine change that would prevent recurrence), fleet-
relevant (likely to recur across briefs, not unique to one target repo's
incidental state), and non-redundant (not already captured by an
`Accepted` lesson in the `lessons-<slug>` index).

**Output contract when emitting.**

- A structured `Lesson` record matching `## Lesson` fields: `id`
  (`lsn_…` prefixed), `kind` (one of `## LessonKind`), `summary`
  (≤120 chars), `status: LessonStatus::Provisional`,
  `evidence: vec![source_brief_id]`, `proposed_fence` (Some or None),
  `discovered_at`, `superseded_by: None`.
- A markdown snippet ready to append to `.agentry/lessons.md` per
  `## LessonsFileSchema`: H2 title from `summary`, context
  paragraph, recommendation paragraph, and the fenced JSON evidence
  footer populated with the source brief's `brief_id`, `outcome`,
  `topology`, and `submitted_at`.
- The downstream `shipper-agentry` role (position-3 in the pipeline)
  opens a PR against the target repo appending the markdown snippet.

**Topology slot.** `agentry-sleeptime-v0` (established by M2 #920),
position-2 in the linear pipeline:

1. `intent-indexer-agentry` — indexes the brief's intent document.
2. `lessons-writer-claude-agentry` ← this role.
3. `shipper-agentry` — opens the PR that appends the markdown snippet
   to `.agentry/lessons.md` in the target repo.

Trigger: same terminal `Shipped`/`Failed` verdict `chain_trigger` that
drives `IntentIndexer`; the sleeptime topology sequences them so
`IntentIndexer` completes before `LessonsWriterClaude` reads from the
intents index.

Distinct from `IntentIndexer` (pure-Rust, no LLM decision boundary,
writes to the intents index rather than the lessons file), `LessonStore`
(the read/write port for the structured lessons corpus, not a role), and
the dreaming-arc diagnostic crew (which clusters patterns across N briefs
rather than evaluating one brief at a time).
