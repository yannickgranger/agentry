# RFC: State data-protection layer

Status: COUNCIL-REVIEWED (round 2, 2026-06-03). Round-1 (4-lens: ddd, clean-arch, solid, rust-systems, 2026-06-02): 4× RATIFY-WITH-REVISIONS, zero REJECT — revisions applied. Round-2 re-validation, after the captain re-verified every code anchor against develop TIP: 4× RATIFY, zero REJECT, zero new revisions; OQ-R2 resolved (a) DEFER 3–1 (rust-systems dissent recorded, §5b). Pending operator ratification — captain does not self-ratify.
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
  `agentry:delivery:*` (← trace). Recovery splits by source: the **registry** keyspaces
  re-register from `seed/` (L1); the per-brief `:state`/`:cursor`, `agentry:delivery:*`, and
  the monitoring SQLite shadow rebuild from `:trace` via the **existing projector's
  trace-replay** — no new layer, they are not L1/L3 scope.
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
  `agentry:team:*` (← `seed/topologies/`) against the version-controlled source:
  re-register missing, alert on drift. **Semantics: heal-missing only** — reuse the existing
  additive `register_team_strict` (`crates/orchestrator-infra/src/redis_io.rs:450`, atomic
  `SET … NX`, first-writer-wins; `seed.rs:423` is the *caller*, not the owner). This is
  sufficient for the incident (a *missing* team key). Enforcing seed-canonical state against
  *mutated* keys would use the overwriting `save_team` path and is out of scope.
  **Role reconcile is NOT in L1's reuse scope** (round-2 correction): `agentry:role:*` has only
  `save_role` (`redis_io.rs:418`, plain `SET`, overwriting) — there is **no**
  `register_role_strict`. Heal-missing for roles would require CREATEing a `register_role_strict`
  (an NX mirror), which §3 (CREATE: none) defers; see **OQ-R2** below for the council scope
  decision. **L1 ships team-reconcile only.** **Placement: the `routine_tick_scheduler` module**
  (`orchestrator_runtime::routine_tick_scheduler::run_routine_tick_scheduler`), spawned from the
  composition root at `orchestratord.rs:196` (`spawn_routine_tick_scheduler`; line 195 is the
  spawn-site log) — NOT inside the shared `seed.rs` library fn (which the `orchestrator seed`
  CLI also calls). No concurrency concern with `fetch_team` given `SET … NX`. EXTEND
  `registry.md`.
- **L2 — Least-privilege access (Axis B; the structural fence).** Per-role-class Redis
  ACLs (Redis 7 — `redis:7-alpine`, ACLs available): daemon = admin; fleet agents =
  write-own-brief-trace + read-own-permit only. **Injection point: `apply_passthrough_env`
  (`spawner.rs:1118`) which rewrites `AGENTRY_REDIS__URL` into the two roles that touch
  state-Redis (`intent-indexer-agentry`, `post-mortem-clusterer-agentry`)** — NOT
  `container_redis_endpoint()` (that returns the *sccache* endpoint only). **Cost: medium
  plumbing, ~6–10 files / ~150–250 LOC** (split `RedisConfig` admin/fleet in `config.rs`;
  `redis_io` connect path; composition root passes the right connection per subsystem;
  `apply_passthrough_env`; the two role JSONs; `justfile` ACL provisioning in dev-redis-up;
  privilege-split live-Redis tests) — **not "config."** The split target is the `RedisConfig`
  struct (`config.rs:62`, today carrying `url: String` + two timeout fields). Test isolation:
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

- **REUSE** — `register_team_strict` (`orchestrator-infra::redis_io`, additive `SET … NX` — the
  team regeneration path; `seed.rs` is the caller, not the owner); the `fetch_team` dispatch
  fence; AOF durability (`CLAUDE.md` state-redis rules); `AGENTRY_TEST_REDIS_URL` (existing
  test-isolation seam).
- **EXTEND** — `registry.md` with a reconcile invariant (L1), specifying
  `seed/topologies/ → agentry:team:*` and `seed/roles/ → agentry:role:*`; optionally a
  `## RegistryStore` port H2 formalizing the unowned read/write seam so the reconciler calls
  through a port rather than direct-to-Redis (council §clean-arch). `brief_state_stream.md`
  with a durability/backup invariant naming `:trace` (+ `agentry:verdicts`) as
  backup-worthy and the `:state`/`:cursor` keys as derived. `lessons.md` with an INV marking
  `agentry:lessons:*` AUTHORITATIVE with no regeneration path.
- **CREATE** — no new concept doc. (Scope note, round-2: this ledger entry governs concept
  *docs*, not functions. The deferred role-reconcile follow-up may add a sibling
  `register_role_strict` fn in `redis_io.rs` without reopening this decision — see §5b.)

## 4. Non-goals

- Not the sccache Redis (loss is a cache miss).
- No new orchestration unit, topology, daemon, or **persistence concept doc** (§3).
- No baseline file, ratchet, or `last-audited`-style CI gate.
- L1 does NOT enforce seed-canonical state (heal-missing only); mutated-key enforcement is
  a separate future decision.
- L1 does NOT reconcile `agentry:role:*` — no additive `register_role_strict` exists today
  (`save_role` is overwriting). Role heal-missing requires a small NX-mirror CREATE and is
  deferred alongside mutated-key enforcement; see **OQ-R2**.

## 5. Sequencing + residual risk

- **L1 first** — independent, low-risk EXTEND, no new concept; makes the incident (a missing
  *team* key) a structural non-event. Ship as one brief (team-reconcile; role-reconcile
  deferred per §2/§4, OQ-R2).
- **L2 next** — the real prevention, but medium plumbing; ships as a multi-slice effort
  (config split → connect path → composition → spawner/roles → ACL provisioning → tests).
- **L3 anytime** — independent; mostly ops + the BGSAVE caveat.

**Documented residual risk (council §solid):** during any period L2 is deferred, the shared
full-access credential remains an unmitigated write/delete vector against **all**
AUTHORITATIVE keyspaces. L1 does not address this — it only self-heals the derived registry.
Deferring L2 is a recorded risk acceptance, not an architectural claim that L1 makes L2
unnecessary.

## 5b. Round-2 open question (OQ-R2)

**Role-reconcile scope.** L1 as written reconciles `agentry:team:*` only, because the
additive `register_team_strict` (SET-NX) has no role-side twin — `save_role` is overwriting.
Two dispositions; the round-2 council adjudicates:

- **(a) DEFER — recommended, draft position.** Ship L1 team-reconcile only. Role heal-missing
  waits for a follow-up that CREATEs `register_role_strict`. Preserves the "CREATE: none"
  minimalism; matches the actual incident (a team key); smallest L1 brief. Residual: a `DEL`
  on an `agentry:role:*` key stays self-heal-less until the follow-up lands (the `fetch_*`
  dispatch fence still detects it at submit, as it did for the team key).
- **(b) FOLD IN.** Add `register_role_strict` (a ~8-line NX mirror of `register_team_strict`
  in `redis_io.rs`, minus the team-only `MAXIMUM_ATTEMPT_CAP` guard) within L1 so the registry
  is protected symmetrically. One small sibling-function CREATE (not a concept doc), scoped
  strictly to closing the team/role asymmetry.

**Resolution (round-2 council, 2026-06-03): (a) DEFER, 3–1.** ddd, clean-arch, solid for
DEFER (incident was a *team* key; team/role are separable derived sub-contexts; shipping
team-only is an honest incremental slice, not a half-done unit; the `fetch_*` dispatch fence
still *detects* a missing role key at submit). rust-systems dissented for (b) FOLD-IN on
feasibility grounds — the NX-mirror is ~8 lines once the team-only `MAXIMUM_ATTEMPT_CAP`
guard is dropped (roles carry no `max_retries`), and "CREATE: none" governs *concept docs*,
not sibling functions. The dissent's framing point is **accepted and folded**: §3 "CREATE:
none" refers to the `persistence.md` concept-doc decision, NOT to functions. The deferred
role-reconcile follow-up may therefore add `register_role_strict` (a sibling fn in
`redis_io.rs`) **without** reopening the EXTEND-not-CREATE concept-doc decision — it is a
tracked next slice, filed when L1 ships, not a new concept. DEFER is chosen because the
incident does not motivate the role half today and operator doctrine favours minimal
incident-driven slices; the asymmetry is detected (not silent) and bounded.

This was the only round-2 architectural decision; the remaining round-2 deltas are citation
corrections (function ownership in `redis_io.rs` not `seed.rs`; reconcile placement in the
`routine_tick_scheduler` module not the `orchestratord.rs:195` spawn-log; `RedisConfig` struct
at `config.rs:62`) and one clarification (delivery/SQLite recover via trace-replay, §1).

## 6. Council provenance

Records: `council/data-protection-layer/{ddd,clean-arch,solid,rust-systems}.md` (each with a
Round-1 + Round-2 section) + `synthesis.md`.

**Round 1 (4-lens, 2026-06-02) — 4× RATIFY-WITH-REVISIONS, zero REJECT.** Applied revisions:
keyspace re-classification (`:state` → derived; add `verdicts` + `lessons` → authoritative);
the two-axis framing (L2 is trust-axis, not per-class); EXTEND-not-CREATE with per-spec
invariant mapping; L1 placement (`routine_tick_scheduler`) + heal-missing semantics; L2
injection-point correction (`apply_passthrough_env`, not `container_redis_endpoint`) + cost
reframe; L3 BGSAVE/fork footgun + scoping to authoritative keys; test-isolation enforcement
location.

**Round 2 (4-lens, 2026-06-03) — 4× RATIFY, zero REJECT, zero new revisions.** Re-submitted
after the captain re-verified every code anchor against develop TIP and found three citation
errors + one scope contradiction in the round-1 text (L1 role-half had no additive path).
All four lenses independently re-verified the corrected anchors (`register_team_strict`
`redis_io.rs:450` SET-NX; `save_role` `redis_io.rs:418` plain SET, no `register_role_strict`
anywhere; reconcile host = `routine_tick_scheduler` module spawned `orchestratord.rs:196`,
log at :195; `RedisConfig` `config.rs:62`; `apply_passthrough_env` `spawner.rs:1118`;
`container_redis_endpoint` `spawner.rs:1691` sccache; `redis:7-alpine` justfile). **OQ-R2
(role-reconcile scope) was the sole contested point: 3× (a) DEFER (ddd, clean-arch, solid)
vs 1× (b) FOLD-IN (rust-systems); resolved (a) DEFER — see §5b for the rationale + the
folded-in framing point from the dissent.**

**Pending operator ratification** — per project doctrine the captain does not self-ratify.
