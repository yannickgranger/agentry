# Rust-systems / feasibility lens — RFC-data-protection-layer

**Verdict: RATIFY-WITH-REVISIONS** (4 corrections; none block ratification, all block brief dispatch)

## BLOCKING — wrong injection point in draft §2/§5
Draft names `container_redis_endpoint()` (`spawner.rs:1691`) as the state-Redis credential injection point. **It is not** — that returns `redis://agentry-sccache-redis:6379` (sccache only). The state-Redis credential reaches fleet containers via **`apply_passthrough_env` (`spawner.rs:1118`)**, which reads `AGENTRY_REDIS__URL` and rewrites it via `rewrite_loopback_redis_url`. Only two roles use it: `intent-indexer-agentry-v1.json`, `post-mortem-clusterer-agentry-v1.json`. An L2 brief scoped from the draft would touch the wrong code.

## L2 cost understated
"config (ACLs)" → in reality medium plumbing: `config.rs` split `RedisConfig` into admin+fleet (`config.rs:355`); `redis_io` connect path; `orchestratord.rs` composition passes admin vs fleet connections; `apply_passthrough_env` fleet-URL passthru; the two role JSONs; `justfile` ACL provisioning in dev-redis-up; live-Redis tests split by privilege class. **~6–10 files, ~150–250 LOC — a multi-slice effort, not a brief.** Feasible: Redis 7 confirmed (`justfile:390`, `redis:7-alpine`) → ACLs available.

## L1 semantics gap
`register_team_strict` (`seed.rs:423`) is first-writer-wins (`SET NX`) → heals MISSING keys, cannot heal MUTATED-from-seed topologies without a new overwrite mode. RFC must declare which: **heal-missing (sufficient for the incident, current code covers it)** vs enforce-seed-canonical (new path). Draft was silent.

## L1 placement
`routine_tick_scheduler` (`orchestratord.rs:195`) is the clean insertion point — cron-driven, wired to composition root. No concurrency concern with `fetch_team` given `SET NX`.

## L3 BGSAVE footgun
State Redis `--maxmemory 4gb --maxmemory-policy noeviction`. BGSAVE forks; if host free RAM < working set, fork() fails / OOM-kill. Specify idle-window scheduling + BGSAVE-failure monitoring.

## Test isolation
`AGENTRY_TEST_REDIS_URL` exists but is soft-opt-in. "fail-fast if resolves to 6380" needs a named enforcement location — `redis_io::connect` check or a shared test helper — not just the env-var name.

## Revisions
1. §2 L2 / §5: injection point → `apply_passthrough_env` (not `container_redis_endpoint`); reframe cost config → medium plumbing.
2. §2 L1: declare reconcile semantics (heal-missing).
3. §2 L3: BGSAVE/fork memory note + idle-window scheduling.
4. §2 L2: name the test-isolation enforcement mechanism.

## Round 2 (2026-06-03) — corrected RFC re-validation

**Verdict: RATIFY. OQ-R2: (b) FOLD-IN (dissent; council resolved (a)). New revisions: none.**

ANCHOR CHECK — all OK against develop TIP:
- `register_team_strict` `redis_io.rs:450` — `SET ... NX`, atomic. `seed.rs:423` is caller only. OK.
- `save_role` `redis_io.rs:418` — plain `conn.set()` (overwriting). `register_role_strict` does
  NOT exist anywhere (full crate-tree grep, zero matches). OK.
- `spawn_routine_tick_scheduler` `orchestratord.rs:196`; `:195` is the `tracing::info!` log.
  Module `routine_tick_scheduler.rs` exists; `pub async fn run_routine_tick_scheduler` at :26. OK.
- `RedisConfig` `config.rs:62`, `pub url: String` at :64 (+ two timeout fields). Split target
  = the url field. OK.
- `apply_passthrough_env` `spawner.rs:1118` (sig); `container_redis_endpoint` `spawner.rs:1691`
  returns the sccache endpoint. OK.
- `redis:7-alpine` justfile :390 + :476 → ACLs available for L2. OK.

**OQ-R2 — dissent for (b):** `register_team_strict` (450–473) carries a `MAXIMUM_ATTEMPT_CAP`
guard for the team `max_retries` field that a role mirror does not need (roles have no such
field). Stripped, the NX-mirror is ~8 lines (format key, serialize, SET NX, match bool). No
concurrency concern: SET NX is atomic; running it in the `routine_tick_scheduler` cron loop
alongside `fetch_team` reads is safe by Redis command atomicity. "CREATE: none" is a ledger of
concept docs, not a prohibition on small extensions in existing modules; the asymmetry leaves
role keys self-heal-less for a trivially avoidable gap.

**Council resolution: (a) DEFER (3–1).** The dissent's framing point — "CREATE: none" governs
concept docs, not sibling functions — was accepted and folded into §3/§5b: the deferred
role-reconcile follow-up may add `register_role_strict` without reopening the EXTEND-not-CREATE
concept-doc decision. DEFER chosen on incident-minimalism grounds (team-key incident; role gap
detected by the `fetch_*` fence). No anchor defect remains.
