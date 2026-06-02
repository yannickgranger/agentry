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
