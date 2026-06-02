# RFC: State data-protection layer

Status: COUNCIL-REVIEWED (4-lens: ddd, clean-arch, solid, rust-systems, 2026-06-02; verdict 4× RATIFY-WITH-REVISIONS, zero REJECT) — pending operator ratification. Council revisions applied below.
Author: captain (Claude), 2026-06-02
Council record: `council/data-protection-layer/{ddd,clean-arch,solid,rust-systems}.md` + `synthesis.md`
Scope: the **state** Redis (`agentry-dev-redis`, host 6380) only. The sccache Redis
(host 6382, `allkeys-lru`, `appendonly no`) is out of scope — its loss is a cache miss.

## 0. The finding

On 2026-06-02 the team registration `agentry:team:agentry-self-host-v0:v1` disappeared
from the state Redis mid-session, deleted by an unidentified process holding the shared
Redis credential. It was **not** the daemon (clean log, no restart, no team-delete code
path), **not** `seed` (additive — first-writer-wins), **not** eviction (`noeviction`),
TTL (`-1`), or a flush (573 keys + 20 sibling teams intact). It was restored in one
`orchestrator seed`.

**No data was lost.** The key is a *projection* of the version-controlled
`seed/topologies/agentry-self-host-v0.json`, regenerable from git. For data integrity the
incident was a non-event. But it exposed two structural gaps:

1. **Derived state has no reconciliation or proactive detection.** The only thing that
   noticed was the dispatch-time `fetch_team` fence — ~30 min later, at submit.
2. **One shared full-access credential.** Every process (daemon, fleet agents, CLI, tests)
   can `DEL`/`FLUSHALL` any key. Nothing *prevented* the deletion. The same enabler against
   an *authoritative* key would be real, unrecoverable data loss.

## 1. Two orthogonal axes (council §solid)

The state layer is governed by **two independent axes**. Conflating them is the framing
error the original draft made; the council corrected it.

**Axis A — classification (determines RECOVERY strategy).** Every keyspace is either:

- **DERIVED** — regenerable from a source-of-truth. `agentry:team:*` / `agentry:role:*`
  (← `seed/topologies/`, `seed/roles/`); the per-brief `:state` / `:state_log` /
  `:state_projector_cursor` (← `:trace` + cursor, per `brief_state_stream.md`
  INV-brief_state_stream-derived-projection); the monitoring SQLite shadow +
  `agentry:delivery:*` (← trace). Recovery = **reconcile/replay from source** (L1).
- **AUTHORITATIVE** — only-source-of-truth, no regeneration path. `agentry:brief:{id}:trace`
  (`brief_state_stream.md`); `agentry:verdicts` (`outcome.md`); `agentry:lessons:*`
  (`lessons.md ## LessonStore` — cross-brief patterns, not derivable). Recovery =
  **backup/restore** (L3).

> Correction from draft (council §ddd R1/R2): the per-brief `:state` keys are **DERIVED**,
> not authoritative — only `:trace` is. `agentry:verdicts` and `agentry:lessons:*` are
> authoritative and were missing from the draft's scope.

**Axis B — trust (determines ACCESS rights).** Keyed on *process identity*, NOT on
classification: a fleet agent must be barred from deleting `agentry:team:*` (DERIVED) **and**
from writing another agent's `:state` (DERIVED) **and** from touching `:trace` it doesn't
own (AUTHORITATIVE). Access control protects **both** classes; it is orthogonal to Axis A.
L2 lives on this axis — it is **not** a "per-class" protection and must not be read as
deferrable "when only derived keys are at risk." The shared credential is dangerous against
*every* key class.

## 2. Decision — three layers

- **L1 — Reconcile derived registry (Axis A, derived).** A periodic reconcile of
  `agentry:team:*` (← `seed/topologies/`) + `agentry:role:*` (← `seed/roles/`) against the
  version-controlled source: re-register missing, alert on drift. **Semantics: heal-missing
  only** — reuse the existing additive `register_team_strict` (`seed.rs`, `SET NX`,
  first-writer-wins); this is sufficient for the incident (a *missing* key). Enforcing
  seed-canonical state against *mutated* keys would need a new overwrite path and is
  out of scope. **Placement: `routine_tick_scheduler` (`orchestratord.rs:195`)** — the
  cron-driven composition-root task, NOT inside the shared `seed.rs` library fn (which the
  `orchestrator seed` CLI also calls). No concurrency concern with `fetch_team` given
  `SET NX`. EXTEND `registry.md`.
- **L2 — Least-privilege access (Axis B; the structural fence).** Per-role-class Redis
  ACLs (Redis 7 — `redis:7-alpine`, ACLs available): daemon = admin; fleet agents =
  write-own-brief-trace + read-own-permit only. **Injection point: `apply_passthrough_env`
  (`spawner.rs:1118`) which rewrites `AGENTRY_REDIS__URL` into the two roles that touch
  state-Redis (`intent-indexer-agentry`, `post-mortem-clusterer-agentry`)** — NOT
  `container_redis_endpoint()` (that returns the *sccache* endpoint only). **Cost: medium
  plumbing, ~6–10 files / ~150–250 LOC** (split `RedisConfig` admin/fleet in `config.rs`;
  `redis_io` connect path; composition root passes the right connection per subsystem;
  `apply_passthrough_env`; the two role JSONs; `justfile` ACL provisioning in dev-redis-up;
  privilege-split live-Redis tests) — **not "config."** Test isolation:
  `AGENTRY_TEST_REDIS_URL` must fail-fast if it resolves to 6380, enforced **in
  `redis_io::connect` (or a shared test helper)** — naming the env var is not enough.
- **L3 — Authoritative-state recovery (Axis A, authoritative).** Periodic snapshot /
  off-box backup of `agentry:brief:{id}:trace`, `agentry:verdicts`, `agentry:lessons:*`
  (NOT the derived `:state` keys, which L1/replay covers). **Footgun (council §rust-systems):
  BGSAVE forks; state Redis is `--maxmemory 4gb --maxmemory-policy noeviction`** — if host
  free RAM < working set, fork() fails or OOM-kills. Specify idle-window scheduling +
  BGSAVE-failure monitoring; do not co-locate with the sccache instance (separate-instances
  rule, #1268/#1270). EXTEND `brief_state_stream.md` + `lessons.md`.

L0 (detection): the `fetch_team` dispatch fence stays as defense-in-depth; L1 makes
detection proactive.

## 3. REUSE / EXTEND / CREATE ledger — resolved: EXTEND, not CREATE

The council was unanimous (ddd, solid, clean-arch): **no standalone `persistence.md`.** A
new doc would own no H1 of its own, would reference `registry.md` + `brief_state_stream.md`
throughout, and would force L1 and L3 consumers (whose use is non-overlapping) onto one
concept — a CRP violation and the exact split-brain spec-first forbids. The "persistence
adapter" named in `registry.md:7` is a forward reference, not a missing bounded context.

- **REUSE** — `register_team_strict`/`seed` (additive, the regeneration path); the
  `fetch_team` dispatch fence; AOF durability (`CLAUDE.md` state-redis rules);
  `AGENTRY_TEST_REDIS_URL` (existing test-isolation seam).
- **EXTEND** — `registry.md` with a reconcile invariant (L1), specifying
  `seed/topologies/ → agentry:team:*` and `seed/roles/ → agentry:role:*`; optionally a
  `## RegistryStore` port H2 formalizing the unowned read/write seam so the reconciler calls
  through a port rather than direct-to-Redis (council §clean-arch). `brief_state_stream.md`
  with a durability/backup invariant naming `:trace` (+ `agentry:verdicts`) as
  backup-worthy and the `:state`/`:cursor` keys as derived. `lessons.md` with an INV marking
  `agentry:lessons:*` AUTHORITATIVE with no regeneration path.
- **CREATE** — none.

## 4. Non-goals

- Not the sccache Redis (loss is a cache miss).
- No new orchestration unit, topology, daemon, or **persistence concept doc** (§3).
- No baseline file, ratchet, or `last-audited`-style CI gate.
- L1 does NOT enforce seed-canonical state (heal-missing only); mutated-key enforcement is
  a separate future decision.

## 5. Sequencing + residual risk

- **L1 first** — independent, low-risk EXTEND, no new concept; makes the incident a
  structural non-event for the derived class. Ship as one brief.
- **L2 next** — the real prevention, but medium plumbing; ships as a multi-slice effort
  (config split → connect path → composition → spawner/roles → ACL provisioning → tests).
- **L3 anytime** — independent; mostly ops + the BGSAVE caveat.

**Documented residual risk (council §solid):** during any period L2 is deferred, the shared
full-access credential remains an unmitigated write/delete vector against **all**
AUTHORITATIVE keyspaces. L1 does not address this — it only self-heals the derived registry.
Deferring L2 is a recorded risk acceptance, not an architectural claim that L1 makes L2
unnecessary.

## 6. Council provenance

4-lens council, 2026-06-02, single-round validation (proportionate to a minimalist RFC; no
contested point arose, so no adversarial second round). Records:
`council/data-protection-layer/{ddd,clean-arch,solid,rust-systems}.md` + `synthesis.md`.

**Verdict: 4× RATIFY-WITH-REVISIONS, zero REJECT.** Applied revisions: keyspace
re-classification (`:state` → derived; add `verdicts` + `lessons` → authoritative); the
two-axis framing (L2 is trust-axis, not per-class); EXTEND-not-CREATE with per-spec invariant
mapping; L1 placement (`routine_tick_scheduler`) + heal-missing semantics; L2 injection-point
correction (`apply_passthrough_env`, not `container_redis_endpoint`) + cost reframe; L3
BGSAVE/fork footgun + scoping to authoritative keys; test-isolation enforcement location.

**Pending operator ratification** — per project doctrine the captain does not self-ratify.
