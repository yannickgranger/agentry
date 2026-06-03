# Container-Runtime Lens — coder-death forensics

Lens scope: podman / conmon / crun exit semantics + forensics on THIS host.
Investigation date 2026-06-03. All findings below are from live host commands +
the agentry source, not from any other lens's writeup.

---

## 0. Headline (read this first)

**The 2026-06-03 ~08 UTC triple coder-death was NOT an OOM kill. It was the
agentry reaper issuing `podman kill` (default SIGKILL → 137).** The journal
proves it: each of the three incident containers shows a `container kill`
podman event immediately before `container died`, issued by a *separate*
transient `podman` PID (the reaper), at a memory peak of ~350 MB on a 62 GB
host. The "exit 137 looks like OOM" reading is a misattribution baked in by
three runtime-layer forensics gaps (`--rm` metadata destruction, ephemeral
`/tmp` daemon log, and an exit code that names the signal but not the sender).

The instrumentation recommendation therefore is NOT "add a `--memory` limit so
OOM is runtime-reported" as the primary fix — that would arm a kill mechanism
that is currently disarmed. The primary fix is **disambiguate the SIGKILL
sender** and **preserve exit metadata past `--rm`**.

---

## 1. Host findings (commands + output)

### 1.1 Runtime stack

```
$ podman version          → 5.8.2
$ podman info (excerpts):
  cgroupManager: systemd        cgroupVersion: v2
  ociRuntime: crun 1.27.1       conmon: 2.2.1
  eventLogger: journald         logDriver: journald
  security.rootless: true       (uid/gid map: host 1000 → container 0)
  distribution: fedora silverblue 44   kernel 7.0.10
  memTotal: 67 GB
```

Rootless, cgroup v2, systemd cgroup manager, crun OCI runtime, **journald**
event + log backend. This combination matters for every claim below.

### 1.2 The spawner sets NO memory limit — confirmed at source

`crates/orchestrator-runtime/src/spawner.rs:1043` `apply_base_args` builds the
entire `podman run` argv:

```
run --rm -i --pull=missing --network=agentry-net --name <name>
    --label agentry.brief=<id> --label agentry.role=<role> --label agentry.agent=<id>
```

The full builder (`apply_base_args` + `apply_*_env` + mounts, lines 1026–1260)
contains **no `--memory`, no `--memory-swap`, no `--oom-score-adj`, no
`--cgroup-conf`**. A live `agentry-agt_*` container confirmed it at runtime:

```
$ podman inspect <live agt> --format '... Memory={{.HostConfig.Memory}} ...'
  Memory=0  MemorySwap=0  OomKillDisable=false  AutoRemove=true  PidsLimit=2048
$ cat .../libpod-<id>.scope/memory.max   → max     (no per-container ceiling)
$ cat .../memory.events                  → oom 0  oom_kill 0
```

Consequence: **a per-container cgroup OOM-kill cannot fire** — there is no
limit for `memory.max` to be breached against. The only OOM that *could* kill a
coder is a host/global one, which routes to the kernel OOM-killer and is logged
to `journalctl -k` (readable as user `yg` — verified).

### 1.3 No kernel OOM at the incident

```
$ journalctl -k | grep -iE 'out of memory|oom-kill|killed process'   → 3 hits
```

All three hits are from MY OWN controlled experiment at 12:56 local
(`oom_memcg=/...libpod-f3e65b17.../container`, killing `sh`, oom_score_adj:100).
**Zero kernel OOM events exist for the 08-UTC incident window** (journal retains
back to the Jun 01 22:44 reboot, well before the incident). The kernel did not
OOM-kill the coders.

`systemd-oomd` is **active** (a second, PSI/swap-driven SIGKILL source whose
kills do NOT set `.State.OOMKilled` and log to its own unit). Its journal shows
only start/stop lines around the incident — **no kill actions**. Ruled out.

### 1.4 What actually killed the three coders — journal proof

The three incident containers (briefs
`…c2a_retire_recon_two_pass` v1/v2/v3, died 10:29:10 / 10:38:11 / 10:48:09
local = 08:29 / 08:38 / 08:48 UTC) each show an identical sequence:

```
10:29:10.592  podman[2493304]: container kill  bcfdd323…  (agentry.role=coder-claude-agentry)
10:29:10.617  podman[2493304]: container died  bcfdd323…
10:29:10      systemd: libpod-bcfdd323….scope: Consumed … 361.6M memory peak …
```

- A **`container kill` podman event** precedes `died` by ~25 ms.
- It is issued by a **separate transient `podman` PID** (2493304 / 2507972 /
  2527158), distinct from the spawning `podman` that created the container.
  That is a `podman kill` *command*, not conmon/crun reacting to a limit.
- **Memory peak 361.6 M / 346.9 M / 351.1 M** — ~0.5 % of host RAM. Not remotely
  OOM territory.
- Wall clock before kill: 5m13s / 7m52s / 5m39s — killed mid-work, not at
  startup.

### 1.5 Source of the SIGKILL — the reaper

`crates/orchestrator-runtime/src/reaper_redis.rs:413-417`:

```rust
for name in names.split_whitespace() {          // names = podman ps --filter label=agentry.brief=<id>
    tokio::process::Command::new("podman")
        .args(["kill", name])                    // NO --signal → podman default = SIGKILL(9) → exit 137
```

Contrast `crates/orchestrator-infra/src/runtime_registry.rs:95` which is
graceful (`kill --signal SIGTERM`). The reaper path is hard SIGKILL. The brief
`c2a_retire_recon_two_pass` was re-dispatched v1→v2→v3; each re-dispatch reaped
the prior version's coder by `agentry.brief` label. **Three re-dispatches → three
reaper SIGKILLs → three "exit 137"s.** Not OOM — lifecycle.

### 1.6 Why it read as a mysterious OOM — the three runtime forensics gaps

1. **`AutoRemove=true` (`--rm`) destroys exit metadata instantly.** Verified:
   ```
   $ podman run --rm --name t … (exits); podman inspect t
     → Error: no such object: "t"
   ```
   `.State.OOMKilled`, `.State.ExitCode`, the cgroup, and `memory.events` are
   all gone before any teardown hook can read them. (Confirmed the flag itself
   IS reliable here when readable: a real `--memory=32m` alloc → `ExitCode=137
   OOMKilled=true` under this crun+cgroupv2 rootless stack — Experiment D.)

2. **The exit code names the signal, not the sender.** `spawner.rs:1454`
   `AgentExitAttribution::classify` already decodes `137 → Signalled{signal:9}`
   and its reason string lists candidate senders ("reaper, dev-down/redeploy
   sweep, OOM-killer, or manual podman stop/kill") — but cannot prove which. The
   operator sees "external kill" and pattern-matches to OOM.

3. **`/tmp/agentry-orchestratord.log` is ephemeral.** The current log starts
   10:47Z (a post-incident daemon restart) and holds zero record of the 10:29/
   10:38/10:48 kills. `reaper killed orphan container` info-logs from the
   incident are gone. `/tmp` truncation on restart erased the one place
   attribution was written.

---

## 2. Recommended instrumentation (concrete: where / when / exact fields)

Goal: make a coder SIGKILL self-explanatory at the runtime layer — *who* sent
the signal and *why* — without arming a new kill mechanism.

### R1 — Reaper kills must be self-labelling (cheapest, highest value)

The reaper already knows it is killing. Make the kill carry that fact:

- **Where:** `reaper_redis.rs:385 kill_containers` (and
  `runtime_registry.rs:79 kill`).
- **Before** the `podman kill`, write a Redis marker on the brief's trace
  stream: `agentry:brief:<id>:state_log` XADD
  `{event: "container_reaped", agent_id, container, signal: "SIGKILL",
  reason: "<reaper trigger: redispatch|orphan-gc|dev-down>", reaped_at: <iso>}`.
- **Why before, not after:** the kill races `--rm`; the marker must exist
  independent of the container. The spawner's `finalize` then reads this marker
  when it observes 137 and attributes the death to the reaper instead of
  emitting the ambiguous `AgentExitAttribution::Signalled` reason.
- **Exact fields the spawner correlates on:** `agent_id` (1:1 with brief), since
  `compute_verdict` already has `agent_id` in scope.

This converts every reaper death from "mysterious 137" to
`verdict: Failed, reason: "reaped by <trigger> (SIGKILL)"` with zero new
container-runtime config.

### R2 — Capture-before-remove teardown probe (for the genuinely-external kills)

For 137s with **no** reaper marker (true external: kernel OOM, systemd-oomd,
manual `podman kill`, redeploy sweep), capture runtime state in the narrow
window between `child.wait()` returning and `--rm` completing — OR move capture
off the `--rm` race entirely:

- **Preferred — drop `--rm` for FAILED coders (R3 below) and inspect post-hoc.**
- **If `--rm` is kept — a journald-driven probe is the only race-free option,**
  because the cgroup is already gone by the time `child.wait()` returns. Capture
  from the **journal**, not from `inspect`/cgroupfs:
  - `libpod-<cid>.scope: Consumed … <N>M memory peak` (systemd writes this on
    scope teardown — survives `--rm`; gives the real memory peak, e.g. the
    361.6 M that disproves OOM).
  - the `container kill` event presence + the killing `podman` PID.
  - **Fields to record on the verdict:** `memory_peak_bytes`,
    `preceded_by_podman_kill: bool`, `killer_pid`. These three alone
    distinguish reaper-kill / oomd / kernel-OOM / clean-exit.

### R3 — Don't `--rm` a coder that exited 137 without a `done` event

- **Where:** `apply_base_args` (`spawner.rs:1045`). Keep `--rm` for the happy
  path, but for the coder role specifically, drop `--rm` and have `finalize`
  do an **explicit `podman rm` only after** reading `.State.OOMKilled` +
  `.State.ExitCode` on the no-`done`-event branch. Removes the metadata race at
  the cost of brief container-table residue (cleaned by the existing reaper GC).
- Net: `.State.OOMKilled` becomes readable, which (per Experiment D) is reliable
  here and is the single authoritative bit separating kernel-OOM from
  reaper/oomd/manual kill.

### R4 — A `--memory` limit is a SECONDARY, opt-in diagnostic — not the headline fix

A `--memory=<N>` + `--memory-swap=<N>` limit makes per-container OOM
**runtime-reported** (`OOMKilled=true`, deterministic 137) instead of relying on
a host-wide event. BUT on this host it is currently disarmed, and arming it
**adds a kill path** (a coder that legitimately needs >N is now SIGKILLed). Only
adopt with a generous ceiling derived from observed peaks (~350 M seen; a 2–4 GB
limit would be safe headroom and turn real OOMs into clean, attributable
events). Pair with `--oom-score-adj` so on a *shared desktop* the coder is a
preferred global-OOM victim over the user's foreground apps — see §3.

### R5 — Persist the daemon log off `/tmp`

`/tmp/agentry-orchestratord.log` is truncated on restart and is tmpfs-adjacent.
Move to `~/.local/state/agentry/` (or journald via a systemd unit) so reaper
attribution survives a daemon restart. This is the gap that erased the only
in-band record of the incident.

---

## 3. Overhead + risks

- **R1 (reaper marker):** ~1 Redis XADD per kill. Negligible. No container
  config change. Lowest risk, do first.
- **R2 (journal probe):** one `journalctl` read per failed coder in `finalize`.
  Journald already has the data; cost is a subprocess. Risk: journal field
  format drift across podman versions — pin to the `container kill` event type +
  the `.scope: Consumed` line, both stable in 5.x.
- **R3 (no `--rm` on failure):** leaves stopped containers until explicit `rm`.
  Risk: container-table growth if the rm-after-inspect path is skipped on a
  crash. Mitigated by the existing reaper orphan-GC (it already `podman ps
  --filter label=…`). Small.
- **R4 (`--memory`):** **highest risk** — arms a new SIGKILL path. A coder that
  spikes past the limit dies mid-work and the operator re-learns the exact
  lesson this incident teaches. Only safe with a wide ceiling + the realization
  that the headline incident was NOT memory-driven. Treat as opt-in telemetry,
  not a default.
- **R5 (log relocation):** trivial; one path change + a systemd unit. No runtime
  risk.

**Shared-desktop caveat (load-bearing for this host):** `podman info` and
`ps -eo rss` show this is a workstation — `AoE2DE_s.exe` (a game) at 3.8 GB,
Brave, Steam, multiple `claude` processes, JetBrains; `user-1000.slice` holds
46 GB of 62 GB with `memory.max=max`. The transient `memFree: 2 GB` snapshot at
the start of this investigation shows real global pressure does occur here. A
*future* coder death MAY genuinely be a global OOM caused by a game asset load —
and with no `--memory` limit and no user-slice ceiling, the kernel OOM-killer
would pick a victim by `oom_score`. R4 + `--oom-score-adj` is the only thing
that biases that victim selection away from the user's foreground apps and
toward the disposable coder (correct) — or, inverted, protects the coder.
Decide the policy explicitly.

---

## 4. Open questions / cross-lens deps

- **Q1 (→ daemon/FSM lens):** R1 needs the spawner's `finalize` /
  `compute_verdict` to read the reaper marker before emitting the verdict. Who
  owns the ordering guarantee that the reaper's XADD lands before the spawner's
  `child.wait()` returns? They race; the marker must be write-before-kill (it
  is, if we place it correctly) AND the spawner must tolerate its absence
  (fall back to current `AgentExitAttribution`).
- **Q2 (→ orchestration lens):** the *real* root cause is that brief
  `c2a_retire_recon_two_pass` was re-dispatched 3× and each re-dispatch reaped
  the prior coder. Is reaping-on-redispatch intended, or should a re-dispatch
  wait for the prior coder to drain? That is an orchestration-policy question,
  not a runtime one — but it is the actual fix for "why did 3 coders die".
- **Q3 (→ host/infra lens):** should agentry coders run in a *dedicated*
  memory-bounded slice (`systemd-run --slice=agentry.slice -p MemoryMax=…`)
  rather than the user's general `user-1000.slice`? That would give a real
  cgroup ceiling (so OOM is attributable) without per-container `--memory`, and
  isolate coders from the game/browser memory contention. Cross-cuts R3/R4.
- **Q4 (self):** does `podman kill` default truly resolve to SIGKILL in 5.8.2?
  Source-confirmed the reaper passes no `--signal`; podman's documented default
  is SIGKILL. Worth a one-line empirical confirm if any lens disputes the 137
  attribution.
- **Q5 (→ observability lens):** journald is the richest forensic source here
  (it retained full lifecycle + memory peaks back to May 21) yet the daemon
  doesn't consume it. Should runtime forensics standardize on querying journald
  `container kill`/`died`/`.scope Consumed` events rather than the racy
  `inspect`/cgroupfs path?
