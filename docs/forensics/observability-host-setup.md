# Observability host setup — coder-container death forensics

> **Status:** ratified by a 5-lens Linux systems council, 2026-06-03.
> Deliberation record + host evidence: `council/observability-host-setup/`
> (`synthesis.md` + five lens files). The council ran **independent
> discovery against the live host before seeing this document** (an
> anti-anchoring measure); §3 below is the council's resolved design, not
> the original draft's guesses.
> **Distinct from** `council/runner-liveness-contract` (the runner
> *self-reporting* its terminal `DoneToken` over the trace stream) and from
> the daemon `watchdog`/`reaper` *logic*; this spec is the **OS/runtime
> forensics layer** that attributes an external death the runner never
> reported.

## §1 — Scar, and what the council found

On 2026-06-03, three `coder-claude-agentry` containers (rootless podman,
`debian:trixie-slim`, no `--memory` limit) exited **137 (SIGKILL)** within
hour 08 UTC; brief `brf_work_723_executor_cutover_c2a_*` failed v1/v3 this
way (v2 to an unrelated daemon Redis-read stall). The captain's first
diagnosis — "unattributable transient host disturbance, possibly OOM" — was
**wrong**, and the council proved it.

**The killer is the agentry reaper's `podman kill`** (`reaper_redis.rs:413-417`
— `podman kill <name>`, no `--signal` ⇒ SIGKILL ⇒ 137, targeting
`podman ps --filter label=agentry.brief=<id>`). The journal shows a
`container kill` event ~25 ms before each `container died`, from a separate
transient `podman` PID, at **~350 MB peak on a 62 GB host, 5–8 min into the
run** (mid-work, far under the 1200 s budget). OOM is positively excluded:
zero `journalctl -k` OOM events in the window; `systemd-oomd` active but no
kills; and **with no `--memory` limit a per-container cgroup OOM cannot fire
at all** — so "no OOM record" was consistent with the OOM paths being
*disarmed*, never proof of absence. (The earlier draft's ruled-out table
overstated this.)

**Why it was un-attributable** — five forensics gaps, all grounded:
`--rm` destroys exit state on teardown (`spawner.rs:1045`); exit 137 names the
signal not the sender and `AgentExitAttribution` (`spawner.rs:1440`) fuses the
candidates into one string; the daemon log lives on **tmpfs `/tmp`** (no
rotation, truncated on restart); **`auditd` is muzzled** (`-a never,task` —
a `kill(2)` rule is a proven no-op); and **`sysstat` is absent** (zero host
time-series).

## §2 — Requirements

- **R1 — Killer attribution.** Name the sender (pid/comm/exe) of any
  coder-container SIGKILL, OR positively establish a kernel-internal kill.
  Absence of a userspace sender must itself be a recorded, unambiguous signal.
- **R2 — Pressure history.** Host + per-cgroup memory/PSI over time, retained.
- **R3 — Exit forensics.** Capture `OOMKilled` / `memory.events` /
  `memory.peak` before `--rm` destroys the cgroup.
- **R4 — Crash capture.** Core + backtrace for the SIGSEGV/SIGABRT class
  (subject to §5).
- **R5 — Log retention + integrity.** Daemon log + coder stdout survive the
  window, un-truncated, un-fragmented.
- **R6 — Bounded cost, no secret leak, deliberate persistence.**

## §3 — Design (council-resolved; full rationale in `synthesis.md`)

### Layer A — host observability, ALWAYS-ON
- **A1 (R1, PRIMARY) — `ftrace` SIGKILL attributor.** Always-on ftrace on
  `signal:signal_generate` **filtered in-kernel to `sig==9`** + `oom:mark_victim`;
  a small systemd unit drains it to disk. Proven on this host to name the
  sender of a userspace SIGKILL **including `podman kill`/crun `cgroup.kill`**
  (it would have named the reaper) and to flag kernel OOM. In-kernel filter:
  ~21,800/s → **~1.5/s**. Zero install. *The single highest-value change.*
- **A2 (R2) — install + enable `sysstat`** (`sar` @2 min, 28-day). Silverblue
  install path is open item O1.
- **A3 (R5) — move the daemon log off tmpfs `/tmp`** → `/var/log/agentry/` +
  logrotate.
- **A4 (R5) — journald drop-in:** `SystemMaxUse=8G`, `MaxRetentionSec=2week`
  floor, `LineMax=1M` (un-fragment coder JSON), per-coder rate-limit waiver.

### Layer B — agentry code: make kills self-attributing
- **B1 (R1) — reaper write-before-kill marker** (`reaper_redis.rs`): record
  `who=reaper, why=<predicate>` before `podman kill` so finalize attributes the
  death.
- **B2 (R1) — typed `AgentExitAttribution::Signalled`**
  (`Reaper`/`OomKilled{Cgroup|HostGlobal|SystemdOomd}`/`OtherExternal`),
  `spawner.rs:1440` — consumes A1/B1 instead of a fused string.
- **B3 (R3) — drop `--rm` for FAILED coders** (`spawner.rs:1045`) so
  `.State.OOMKilled`/`ExitCode`/cgroup survive; add a sweep so they don't
  accumulate.
- **B4 (R2, SECONDARY) — `--memory` + `--memory-swap=memory` + `--oom-score-adj`,
  WIDE ceiling, per-role** (`seed/roles/*.json`). Telemetry, not the fix (see
  §4). Ceiling value blocked on a PSI/peak sampler (O3).

### Layer C — on-demand only (incident-armed; runbook in §8)
- **C1 — `auditd` kill-syscall rule** — needs un-muzzling + `backlog_limit`
  raised from 64; host-wide, blind to `cgroup.kill`. Fallback to A1.
- **C2 — eBPF/bpftrace** — needs `rpm-ostree install` + reboot. Deferred.

## §4 — Resolved contention: the `--memory` limit (B4)

A `--memory` limit would make a memory death self-attributing, but **arms a
kill path that is currently disarmed** — so it is **secondary telemetry with a
generous ceiling**, not the primary fix. Justified because this is a shared
desktop (game + Steam + Brave; 46/62 GB in the user slice) where a *future*
death could be a global OOM. The ceiling is **not yet knowable** (idle
samples are no basis); it is blocked on a PSI/`memory.peak` sampler across
real briefs (O3). Until then, a wide ceiling, never a tight quota.

## §5 — Secret guardrails (load-bearing)

Coder containers carry **live `GITEA_TOKEN` + `CLAUDE_CODE_OAUTH_TOKEN` in
env** (`coder-claude-agentry-v1.json:58`, `spawner.rs:1123`), SELinux
`label=disable`. **Rejected:** coredump of the coder class (envp leak; SIGKILL
never dumps anyway — A1's coredump stanza is for non-token crash classes only),
`execve`/envp audit, preserved-container or journal export off-host without
token scrub. B3 preserve-on-failure stays on-host, root-readable only.

## §6 — Acceptance & open items

**Acceptance:** the next coder SIGKILL is **attributable within a single
incident** — sender named (A1) or kernel-internal positively established —
from already-running instrumentation, at bounded steady-state cost, with no
secret leakage.

**Open items:** O1 Silverblue `sysstat` install path (layered rpm-ostree vs
`/var` collector vs sidecar). O2 A1 drain-to-disk unit + rotation + bounded
footprint. O3 B4 ceiling value (PSI/peak sampler).

## §7 — Follow-up beyond observability (→ captain/daemon)

The council also surfaced the **defect underneath**: *why does the reaper
`podman kill` a live, under-budget coder 5–8 min into its run?* The reaper
targets `label=agentry.brief=<id>`; c2a was re-dispatched v1→v2→v3. Whether
re-dispatch or a premature terminal verdict drives the reaper to reap the
running coder is an **orchestration** question (`reaper_redis.rs` trigger ×
FSM/projector terminal-state) — the next thread. A1 + B1/B2 are exactly what
make it diagnosable.

## §8 — Layer C incident runbook (on-demand fallbacks)

Layer C is **disarmed by default.** Arm by hand during an active incident
when A1 (the always-on `ftrace` SIGKILL attributor, §3) leaves a gap, then
disarm again — neither is steady-state. Both are **host-wide and cgroup-
unaware** (blind to the `cgroup.kill` path `podman kill`/crun take), so they
**supplement, never replace, A1.**

### C1 — `auditd` kill-syscall rule (un-muzzle)

Stock Fedora/Silverblue ships `auditd` muzzled (`-a never,task` /
`-a never,exit` under `/etc/audit/rules.d/`) with `backlog_limit=64`. Arm:

```bash
# 1. drop the stock muzzle + raise the (tiny) backlog
sudo auditctl -D                                  # clear all rules incl. never,task
sudo auditctl -b 8192                              # from the stock 64
# 2. catch kill(2) with sig==9 (a1 = the 2nd syscall arg = signo), both arches
sudo auditctl -a exit,always -F arch=b64 -S kill -F a1=9 -k sigkill9
sudo auditctl -a exit,always -F arch=b32 -S kill -F a1=9 -k sigkill9
# 3. read attributions during the incident
sudo ausearch -k sigkill9 -ts recent | grep -E 'comm=|pid=|a1='
```

**Blind spots (why it is a fallback, not A1):** it records the `kill(2)`
*syscall* (sender `pid`/`comm`, target `a0`), but is **host-wide and
cgroup-unaware** — a crun `cgroup.kill` (the `podman kill` path) delivers
SIGKILL via the cgroup, not always a per-target `kill(2)`, so `auditd` can
miss exactly the reaper-vs-OOM distinction A1 resolves in-kernel on
`signal:signal_generate`. It also floods under load (hence the backlog
raise) and audits the whole host, not just `agentry.brief=*`. Disarm after:
`sudo auditctl -D`.

### C2 — `bpftrace` signal tracer (layered install)

Richer than C1 (it can read the cgroup of sender and target), but needs a
package + reboot on an ostree host:

```bash
# Silverblue / rpm-ostree — layered package, needs a reboot
sudo rpm-ostree install bpftrace && sudo systemctl reboot
```

Ready-to-run probe — name the sender of every SIGKILL and the target, so
reaper-vs-OOM-vs-`podman` is visible:

```bash
sudo bpftrace -e '
tracepoint:signal:signal_generate /args->sig == 9/ {
  printf("%s SIGKILL by pid=%d (%s) -> tgt_pid=%d\n",
         strftime("%H:%M:%S", nsecs), pid, comm, args->pid);
}
kprobe:oom_kill_process { printf("%s kernel OOM kill\n", strftime("%H:%M:%S", nsecs)); }'
```

This duplicates A1's signal source but adds ad-hoc fields (cgroup, stack)
A1's fixed drain does not capture. Disarm with `Ctrl-C`; remove the package
with `rpm-ostree uninstall bpftrace` + reboot, or leave it dormant (zero
steady-state cost when the probe is not running).

---

Both are **deferred fallbacks to A1** (§3, Layer A): arm only when A1's
drain has a gap an incident needs closed. The steady-state attributor stays
A1's always-on, in-kernel `sig==9` filter (`~1.5/s`, zero install).
