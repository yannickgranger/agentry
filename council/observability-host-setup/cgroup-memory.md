# Cgroup-Memory Lens — Observability Host Setup

Lens: cgroup v2 + memory pressure + OOM attribution.
Host investigated directly (Fedora, kernel `7.0.10-201.fc44.x86_64`, 62Gi
RAM + 8Gi swap). All commands run as user `yg` (uid 1000) unless noted.

---

## 1. Host findings (commands + output)

### 1.1 cgroup version + controllers

```
$ stat -fc %T /sys/fs/cgroup
cgroup2fs                                  # pure cgroup v2 (unified)
$ cat /sys/fs/cgroup/cgroup.controllers
cpuset cpu io memory hugetlb pids rdma misc dmem
```

`memory` controller is delegated all the way down. PSI is compiled in:

```
$ cat /proc/pressure/memory
some avg10=0.00 avg60=0.04 avg300=0.01 total=739260
full avg10=0.00 avg60=0.04 avg300=0.01 total=727635
```

### 1.2 Where a rootless coder container's cgroup lives

A live coder container at investigation time:

```
$ podman ps  ... dcec730e9096 agentry-agt_019e8d18-... debian:trixie-slim  Up 7 minutes
$ podman inspect dcec730e9096 --format '{{.State.Pid}} {{.HostConfig.Memory}} {{.HostConfig.OomScoreAdj}}'
2606476 0 0                                 # Memory limit = 0 (NONE), oom_score_adj = 0
$ cat /proc/2606476/cgroup
0::/user.slice/user-1000.slice/user@1000.service/user.slice/libpod-<id>.scope/container
```

Two facts that anchor everything below:

- **Coder containers run with NO `--memory` limit** (`HostConfig.Memory=0`)
  and **default `oom_score_adj=0`** — identical OOM priority to
  `orchestratord`, the desktop, every other user process.
- Their cgroup is a **transient `libpod-<id>.scope`** under the user
  manager's *inner* `user.slice` (NOT `app.slice`). `podman run --rm`
  (confirmed at `spawner.rs:1045`) tears that scope down on exit.

### 1.3 Per-cgroup memory accounting IS readable (while the container lives)

```
$ cg=/sys/fs/cgroup/.../libpod-<id>.scope
$ cat $cg/memory.current   ->  624005120        # ~595 MiB
$ cat $cg/memory.peak      ->  637423616        # ~608 MiB high-water
$ cat $cg/memory.max       ->  max              # unbounded
$ cat $cg/memory.events
low 0 / high 0 / max 0 / oom 0 / oom_kill 0 / oom_group_kill 0
$ cat $cg/memory.pressure
some avg10=0.00 ... total=0
```

No sudo needed — rootless containers live in the user's own delegated
hierarchy, so `memory.peak`, `memory.current`, `memory.events.oom_kill`,
and per-cgroup `memory.pressure` are all readable by `yg`. **But only
while the scope exists.** On `--rm` teardown the scope and its
`memory.events` vanish — so a post-hoc reader finds nothing. This is the
core attribution gap.

### 1.4 systemd-oomd: active, and it DOES reach the coder slice

```
$ systemctl is-active systemd-oomd   -> active
$ systemctl is-enabled systemd-oomd  -> enabled
$ oomctl
Swap Used Limit: 90.00%
Default Memory Pressure Limit: 60.00%
Memory Pressure Monitored CGroups:
  /system.slice                                              (limit 80%, 20s)
  /user.slice/user-1000.slice/user@1000.service/app.slice    (limit 80%, 35.7G now)
  /user.slice/user-1000.slice/user@1000.service/session.slice
  /user.slice/user-1000.slice/user@1000.service/user.slice   <-- coders live here
```

Config is **all stock Fedora defaults** — there is no `/etc/systemd/oomd.conf`
and no drop-in dir; only `/usr/lib/systemd/oomd.conf.d/10-oomd-defaults.conf`
(`DefaultMemoryPressureDurationSec=20s`). The per-slice 80%/`kill` policy
comes from distro units:

```
/usr/lib/systemd/system/system.slice.d/10-oomd-per-slice-defaults.conf
/usr/lib/systemd/user/slice.d/10-oomd-per-slice-defaults.conf
  [Slice]
  ManagedOOMMemoryPressure=kill
  ManagedOOMMemoryPressureLimit=80%
```

Confirmed inherited onto the coder slice:

```
$ systemctl --user show user.slice -p ManagedOOMMemoryPressure -p ManagedOOMMemoryPressureLimit
ManagedOOMMemoryPressure=kill
ManagedOOMMemoryPressureLimit=3435973836        # ~3.2 GiB resolved absolute
```

So the system `systemd-oomd` **can** PSI-kill the coder slice — but only
when that slice sustains **>80% memory PSI for 20s**, OR when system-wide
swap exceeds 90%. With 62Gi RAM + light swap use, the 20s-sustained-PSI
trigger essentially never fires for a single container; oomd is tuned for
"the whole slice is thrashing," not "one container ballooned."

### 1.5 The incident window shows NO OOM — and that is *consistent* with both kill paths being effectively disabled

Host TZ is **Europe/Paris (CEST, +0200)**, so the incident "~08 UTC Jun 03"
= **~10:00 CEST**. Searched 09:30–11:30 CEST:

```
$ journalctl -u systemd-oomd  --since 09:30 --until 11:30   -> No entries (no kills)
$ journalctl -k              ... | grep -i oom                -> (empty)
```

This is **not** evidence the deaths weren't memory-driven. It is exactly
what you'd expect when:

- **kernel cgroup OOM cannot fire** — there is no `memory.max` on the
  container, so the per-cgroup OOM killer (which would bump
  `memory.events.oom_kill` and log `Memory cgroup out of memory: Killed
  process` to the kernel ring) has nothing to enforce; and
- **oomd's 20s-PSI / 90%-swap thresholds weren't crossed** — or if a
  global kernel OOM *did* fire, it would have logged to dmesg; absence
  there is real, but a `podman stop`/reaper SIGKILL (also exit 137)
  leaves NO journal trace at all and is **indistinguishable** from an
  OOM today.

Proof that oomd kills DO leave a journal trail when they happen (so the
"no entries" above is meaningful, not a logging gap):

```
May 22 17:40:11  app-flatpak-...Steam-...scope: Failed with result 'oom-kill'.
```

### 1.6 Current headroom — why this is latent, not theoretical

```
$ free -g
              total   used   free  shared  buff/cache  available
Mem:             62     22      1       1          40          39
Swap:             7      0      7
$ cat /proc/sys/vm/swappiness  -> 60
```

39 GiB "available" but only **1 GiB truly free** — and **3 coder/agent
`libpod-*.scope` cgroups live concurrently** right now. agentry fans out
coder + 4 ac-verifiers + reviewer-mechanical (`rust:1.93`, compiles)
per brief. Each unbounded. A single long-context claude CLI session (the
coder role) plus a parallel `cargo`-compiling reviewer is exactly the
N-container concurrency that drove the **documented 2026-05-26 09:14Z
exit_code=137 host OOM** (cited verbatim in
`behavior_anchor_verifier_runner.rs` rustdoc) — the precedent the
`git show` redesign was meant to retire, but the *coder* container itself
is still unbounded.

### 1.7 What the codebase ALREADY does — and the exact gap

`spawner.rs:1440 AgentExitAttribution` classifies exit `137` as
`Signalled{signal:9}` and emits:

> "agent killed by signal 9 (exit 137) without done event — … external
> kill: **reaper, dev-down/redeploy sweep, OOM-killer, or manual podman
> stop/kill**"

That is the whole gap in one sentence: **the four causes are fused into
one un-disambiguated string.** SIGKILL exit 137 is correctly *detected*
as external, but the system cannot say *which* external killer fired.
`memory.events.oom_kill` would answer it — but the `--rm` scope is gone
by the time the verdict is computed, and no `--memory` limit means the
kernel never set that counter anyway.

The spawn command (`spawner.rs:1044`) sets **zero** memory/oom flags
(grep for `--memory|oom_score` across the runtime crate returns nothing).

---

## 2. Recommended instrumentation / policy (concrete)

Three layers, in priority order. (1) is the load-bearing fix; (2)+(3)
make the kill *attributable after the fact*.

### P1 — Give each coder/agent container a bounded `--memory` + a sampler that snapshots `memory.events` BEFORE teardown

Add to the `cmd.arg("run")` block at `spawner.rs:1044`:

```rust
.arg("--memory").arg(role.memory_limit_bytes())          // e.g. 6g coder, 12g rust-compiler
.arg("--memory-swap").arg(role.memory_swap_bytes())      // = limit (disable container swap) OR limit+2g
.arg("--oom-score-adj").arg("500")                        // coders die before orchestratord/desktop
```

Effects:
- The **kernel cgroup OOM killer** now enforces the bound. A runaway
  claude session OOMs **inside its own cgroup**, bounded, and bumps
  `memory.events.oom_kill` + logs `Memory cgroup out of memory: Killed
  process <pid> (claude)` to the kernel ring — fully attributable.
- `oom_score_adj=500` ensures that if a *global* (host-level) OOM ever
  fires, the coder is chosen first, never `orchestratord` (pid 967397)
  or the user's desktop.

Because `--rm` destroys the scope before the verdict reads it, **the
spawner must snapshot the counter at reap time**, not rely on it
surviving. On the wait/reap path that produces `AgentExitAttribution`,
before the container is removed read:

```
/sys/fs/cgroup/.../libpod-<id>.scope/memory.events   (oom_kill, oom_group_kill)
/sys/fs/cgroup/.../libpod-<id>.scope/memory.peak
```

…and thread an `oom_kill > 0` boolean into `AgentExitAttribution`. Note:
podman exposes this without a manual cgroup walk — `podman inspect
<id> --format '{{.State.OOMKilled}}'` is set true by conmon when the
kernel cgroup OOM fires, and is readable in the brief post-exit window
before `--rm` completes. Prefer that; fall back to the cgroup file.

### P2 — Split `AgentExitAttribution::Signalled` into OOM vs other-external

`spawner.rs:1440`. Today `Signalled{signal:9}` fuses four causes. Make
the kill legible:

```rust
pub enum AgentExitAttribution {
    OomKilled { scope: OomScope },   // OomScope::Cgroup | OomScope::HostGlobal | OomScope::SystemdOomd
    Signalled { signal: i32 },       // SIGKILL not attributable to OOM -> reaper/manual/redeploy
    SelfExit  { code: i32 },
    Unknown,
}
```

Decision inputs at reap: `State.OOMKilled` (→ `Cgroup`); a window-scoped
`journalctl -u systemd-oomd --since <spawn>` match on the brief's scope
id (→ `SystemdOomd`); a kernel-ring `Out of memory: Killed process`
match on the container pid (→ `HostGlobal`). This turns the existing
`oom_suspected:` greppable token (already designed in `spawner.rs` per
the trace) into a *proven* `oom_kill:cgroup` verdict instead of a
suspicion.

### P3 — A lightweight PSI/peak sampler (host-level observability, not enforcement)

The host already has everything to sample; nothing reads it. A
periodic sampler (the existing post-mortem-clusterer or a tiny sidecar)
should, per live `libpod-*.scope`, record `memory.peak`, `memory.current`,
and `memory.pressure.full.avg60`. Two payoffs: (a) right-sizes the P1
`--memory` limit empirically instead of guessing, and (b) gives a
pre-kill pressure trail when a death IS memory-driven — the one signal
that survives independent of which killer fired. PSI is the only
pre-kill signal; `memory.events` is post-kill and dies with the scope.

---

## 3. Overhead + risks (esp. the `--memory`-limit trade-off)

- **`--memory` set too low → self-inflicted OOM storms.** A long-context
  claude CLI session legitimately grows (model context, tool buffers,
  trace JSON). Pick the limit from observed `memory.peak`, not intuition.
  The live coder sampled at ~595 MiB `current` / ~608 MiB `peak` — but
  that was an *idle-ish* moment; a full-context coder and especially the
  `rust:1.93` reviewer (real `cargo` compile) run far higher. Defensible
  starting points, to be ratified against P3 sampling: **coder-claude ≈
  6 GiB**, **rust-compiling reviewer ≈ 12 GiB**, ac-verifiers ≈ 4 GiB.
  These are caps to make a runaway *attributable and bounded*, NOT tight
  quotas — set generously above observed peak.

- **`--memory` interaction with oomd is benign.** The kernel cgroup OOM
  (driven by `memory.max`) and oomd (driven by slice PSI) are
  independent; setting `--memory` makes the kernel path the first
  responder for a single runaway, *reducing* the chance the whole user
  slice ever reaches oomd's 80%-PSI/20s trigger that would kill siblings
  too. This is strictly better isolation.

- **`--memory-swap` choice matters.** If left default, the container can
  use host swap up to 2× the memory limit, which masks the OOM as slow
  thrash (high PSI, no kill) — exactly the silent-pressure failure mode.
  Setting `--memory-swap == --memory` disables container swap and forces
  a *prompt, attributable* kill. Trade-off: a container that would have
  survived via brief swap now dies. Acceptable for ephemeral coders;
  reconsider for the compiler role.

- **Reap-time cgroup read is racy against `--rm`.** Prefer
  `State.OOMKilled` from `podman inspect` (conmon-populated, stable in
  the post-exit window) over racing the kernel to read `memory.events`
  before scope teardown. If the cgroup-file fallback is used, it must
  tolerate ENOENT (scope already gone) and degrade to `Unknown`, not
  panic.

- **No `oomd.conf` change recommended.** Lowering oomd's
  `DefaultMemoryPressureLimit` to catch single containers would make it
  trigger-happy against the desktop/IDE in the same user slice. Keep
  oomd stock; do enforcement at the **container `--memory`** granularity
  where it belongs, not at the slice.

- **`oom_score_adj` overhead is zero**; it only reorders the global OOM
  victim list. Strongly recommended regardless of the rest.

---

## 4. Open questions / cross-lens deps

- **[cross: podman/conmon lens]** Does conmon reliably set
  `State.OOMKilled=true` for a *rootless* cgroup-v2 OOM on this kernel,
  and does the value survive in `podman inspect` during the `--rm`
  post-exit window? My read of the spawner suggests the verdict is
  computed from the child exit code, not an inspect — wiring an inspect
  call into that path is the integration point. Needs the podman lens to
  confirm timing.

- **[cross: journald/trace lens]** The cleanest OOM attribution is
  `journalctl -u systemd-oomd` + kernel-ring scan windowed to the
  brief's spawn..reap. Is the trace/journald lens already proposing a
  journal-cursor capture per brief? If so, P2's `OomScope::SystemdOomd`
  and `HostGlobal` discrimination should *consume* that cursor rather
  than re-querying journald independently (avoid a second split-brain
  journald reader).

- **[cross: spawn-policy / role-spec lens]** `--memory` per role belongs
  in the role spec (`seed/roles/*.json`) as a `memory_limit` field, not
  hardcoded in spawner.rs — so the coder and the `rust:1.93` reviewer
  can carry different caps. Confirm the role-spec lens is adding a field
  there; my P1 `role.memory_limit_bytes()` assumes it.

- **Empirical limit unknown.** The single live sample (595 MiB) is not a
  basis for the cap. P3 sampling must run across real coder + reviewer
  briefs before any `--memory` value is committed. Until then, set the
  caps generously (6/12 GiB) so the *attribution* lands without
  introducing self-OOM regressions.

- **Was the Jun 03 incident actually OOM?** Unresolved by this lens. No
  oomd/kernel-OOM journal entry in-window, no `memory.max` for a kernel
  cgroup OOM to fire, and a reaper/manual SIGKILL is exit-137-identical.
  The honest verdict: **today the system cannot tell**, and that
  inability IS the finding. P1+P2 make the *next* such death decidable.
