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
  derive the pattern. Empty list is rejected at construction; a
  lesson without evidence is opinion, not learning.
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

## LessonsIndex

The legacy **read-only** port the captain consults during brief
authoring — the synchronous, infallible precursor to `LessonStore`
that a later slice folds into the write+query port (see `## LessonStore`).
Exposes one operation: `relevant_for(payload: &str) -> Vec<Lesson>`
— returns lessons whose `summary`, `evidence`, or `proposed_fence`
matches keywords / anchors in the candidate brief. v1 implementation
is a substring scan of the markdown corpus; the contract is the
function signature, not the algorithm.

Consumed by `captain ground` to fold relevant lessons into the
grounding sheet under a `## Prior lessons` heading, alongside the
existing `## Candidate cfdb qnames` and `## Candidate spec sections`
surfaces. A captain authoring a brief sees prior failures whose
pattern would predict this brief's failure mode, before the brief is
dispatched.

### MarkdownLessonsIndex

The v1 storage implementation of `LessonsIndex`. Backed by a directory
of `*.md` files; each file is one lesson with YAML frontmatter
delimited by `---` lines describing the `Lesson` fields, optionally
followed by body prose. `relevant_for` is a substring scan: payload
tokens are whitespace-split, lowercased, and kept only when longer
than three characters (drops common short words like `the`, `and`,
`for`); a lesson matches when any kept token appears as a substring
in the lowercased `summary`, any `evidence` `BriefId`, the
`proposed_fence`, or the body text. Results sort by `discovered_at`
descending. A missing directory is treated as an empty corpus, not an
error; unparseable files are skipped with a `tracing::warn!` log.

## LessonStore

The write+query **persistence port** for lessons — the abstraction the
dreaming post-mortem writes through and the captain reads through. It is
sibling to the read-only `LessonsIndex`: where `LessonsIndex` only
queries, `LessonStore` adds durable writes, and both query operations
share one match algorithm (the tokenizer + field predicate extracted to
`orchestrator-types`, so the markdown scan and the redis scan can never
drift into two algorithms). Two async operations (async because the
durable adapter is async):

- `persist(lesson: &Lesson) -> Result<(), String>` — durably store one
  lesson, idempotent on `lesson.id`: persisting the same id twice
  overwrites the record and does not duplicate it.
- `relevant_for(payload: &str) -> Result<Vec<Lesson>, String>` — the same
  query contract as `LessonsIndex::relevant_for`, but fallible and async:
  return lessons matching keywords in `payload` (summary / evidence
  `BriefId` / `proposed_fence`), sorted by `discovered_at` descending.

**The backend is an implementation detail behind the port.** Storage may
be the markdown corpus, redis, or meilisearch; producers and consumers
never name a concrete backend. **Invariant: there is ONE LessonStore per
environment.** All producers (the dreaming post-mortem on `Failed`, the
future sleeptime writer on `Shipped` per #474) and all consumers (captain
ground) go through the same store, so the fleet has a single lessons
corpus, not competing stores. `captain ground` reads its `## Prior lessons`
grounding section through this same `LessonStore` (the redis-backed
`RedisLessonStore` in the live path), so the captain consults exactly the
lessons the dreaming post-mortem persists — closing the dream->lesson loop with
one corpus behind one store. `LessonsIndex` is the legacy read-only port
a later slice folds into `LessonStore`.

### RedisLessonStore

The durable storage variant of `LessonStore`, backed by a redis
`ConnectionManager`. Stores the full typed `Lesson` as serde_json keyed
`agentry:lessons:<lesson_id>` (the typed record is serialized, not
hand-mapped field strings) and maintains a membership SET
`agentry:lessons:ids` so `relevant_for` enumerates candidates without a
`SCAN`. `persist` upserts both idempotently (SET overwrites, SADD is a
no-op for an existing member); `relevant_for` enumerates the index,
deserializes each record, applies the SAME shared token-match predicate
as `MarkdownLessonsIndex`, and returns matches sorted by `discovered_at`
descending. A membership-index id without a backing record, or an
undeserializable record, is skipped rather than failing the query.
