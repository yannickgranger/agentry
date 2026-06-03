# Kernel-Tracing Lens — Signal/Kill Attribution

Independent assessment for the SIGKILL (exit 137) of three `coder-claude-agentry`
containers on 2026-06-03 ~08 UTC. Lens scope: how the kernel can name the sender
of the *next* such SIGKILL, or positively prove it was kernel-internal.

All findings below were produced by running commands on this host (Fedora 44
Silverblue, kernel 6.6.10-ish `7.0.10-201.fc44.x86_64`). Exact commands + output
are inline.

---

## 1. What I found on this host

### 1.1 Platform baseline

```
$ uname -r                  → 7.0.10-201.fc44.x86_64
$ cat /etc/os-release       → Fedora Linux 44 (Silverblue) — IMMUTABLE / rpm-ostree
$ stat -fc %T /sys/fs/cgroup → cgroup2fs   (unified cgroup v2)
$ podman version            → 5.8.2  | runtime crun 1.27.1 (+EBPF +SECCOMP) | conmon 2.2.1
$ podman info CgroupManager → systemd
```

Silverblue matters: `/usr` is read-only; installing tracing tools (`bpftrace`,
`bcc`, `perf`) requires `rpm-ostree install … && reboot` (layered package), not a
plain `dnf`. `/etc` and `/var` are real writable btrfs subvolumes (`mount` shows
`/dev/nvme0n1p3 … subvol=/root00` on `/etc`, `subvol=/var` on `/var`), so audit
rules under `/etc/audit/rules.d/` DO persist across ostree updates and reboots.

### 1.2 auditd: installed, running — and deliberately MUZZLED

```
$ rpm -q audit                 → audit-4.1.4-1.fc44
$ systemctl is-active auditd   → active   (enabled)
$ sudo auditctl -s             → enabled 1   failure 1   pid 1300   backlog_limit 64
$ sudo auditctl -l             → -a never,task          ← THE ENTIRE RULESET
```

The live ruleset is a single rule: `-a never,task`. The persisted source is the
stock Fedora performance-suppression file:

```
$ sudo cat /etc/audit/rules.d/audit.rules
## This set of rules is to negate the performance effects of the audit system
## by preventing syscall auditing to work. … you only get hardwired events.
-D
-a task,never
```

`enabled 1` (not `2`), so the ruleset is mutable at runtime. **Syscall auditing is
OFF by design and persists across reboot.** Today auditd captures only hardwired
events (logins, MAC, config changes) — it would NOT have recorded a `kill(2)`.

**Empirical proof that audit cannot attribute a kill in the current state:** I
appended a kill-syscall rule and fired a real SIGKILL:

```
$ sudo auditctl -a exit,always -F arch=b64 -S kill -F a1=9 -k sigkill_probe
$ sudo auditctl -l
   -a never,task                                         ← still FIRST
   -a always,exit -F arch=b64 -S kill -F a1=0x9 -F key=sigkill_probe
$ sleep 60 & kill -9 $!          # userspace SIGKILL
$ sudo ausearch -k sigkill_probe -ts recent
   type=CONFIG_CHANGE … op=add_rule key="sigkill_probe"  ← ONLY the rule-add
   (NO type=SYSCALL record for the actual kill)
```

The `-a never,task` rule sits first in `list=4` (exit) and short-circuits every
later exit-list rule. Appending kill auditing is a no-op until the `-D` /
`never,task` suppression is removed and a real base config installed. (Rule
removed again after the test; ruleset restored to `-a never,task`.)

### 1.3 eBPF / ftrace surface — fully capable, tools NOT installed

```
$ cat /sys/kernel/security/lockdown   → [none] integrity confidentiality   ← no lockdown
$ ls /sys/kernel/btf/vmlinux          → present, 6.6M                       ← CO-RE ready
$ sysctl kernel.perf_event_paranoid   → 2
$ sysctl kernel.kptr_restrict         → 0                                   ← ksyms readable
$ sysctl kernel.unprivileged_bpf_disabled → 2   ← eBPF requires root (sudo). OK, sudo works.
$ rpm -q bpftrace bcc perf            → none installed
$ which perf                          → not found
```

So: kprobes + tracepoints + eBPF are all permitted for root, BTF is present
(bpftrace/bcc would "just work" once layered), but **none of the high-level tools
are installed**. What IS available with zero install is raw **ftrace via
`/sys/kernel/tracing`** — and that is enough.

Relevant attach points all confirmed present on this kernel:

```
$ ls /sys/kernel/tracing/events/signal/   → signal_generate  signal_deliver
$ ls /sys/kernel/tracing/events/oom/      → mark_victim  start_task_reaping  …
$ ls /sys/kernel/tracing/events/sched/sched_process_exit → present
$ grep -wE 'oom_kill_process|__send_signal_locked|group_send_sig_info' \
        /sys/kernel/tracing/available_filter_functions → all kprobe-able
```

### 1.4 THE CENTRAL QUESTION — userspace kill vs kernel-internal, proven on this host

I traced `signal:signal_generate` while delivering SIGKILL three different ways.

**(a) Userspace `kill -9` (models `podman kill`, a sweep, `pkill`):**

```
$ echo 1 > events/signal/signal_generate/enable
$ sleep 300 & kill -9 $!
   bash-2620803 [012] … signal_generate: sig=9 errno=0 code=0 comm=bash pid=2620804 grp=1 res=0
   └─ SENDER task = bash-2620803 (leftmost field = on-CPU/current task = the sender)
      TARGET = pid=2620804   grp=1 (group/process-wide kill)
```

**(b) `cgroup.kill` (the cgroup-v2 mass-kill primitive crun/systemd use):**

```
$ mkdir /sys/fs/cgroup/killtest; echo <vpid> > .../cgroup.procs
$ echo 1 > /sys/fs/cgroup/killtest/cgroup.kill
   bash-2621303 [004] … signal_generate: sig=9 errno=0 code=0 comm=sleep pid=2621307 grp=0
   └─ SENDER context = the task that WROTE cgroup.kill (still on-CPU, attributable)
      grp=0 (per-task delivery, fanned out by the cgroup walk, not a group signal)
```

**Conclusion — both userspace paths are attributable.** A rootless `podman kill`
internally becomes `crun kill` → which on cgroup v2 either iterates `kill(2)`
per-pid OR writes `cgroup.kill`; in BOTH cases the `signal_generate` record's
on-CPU task is the agentry process that initiated the teardown. agentry has FOUR
such userspace senders, all shelling to `podman kill`:

```
crates/orchestrator-runtime/src/reaper_redis.rs:431   (Redis reaper)
crates/orchestrator-runtime/src/watchdog.rs:1145      (wall-clock watchdog — LIVE: daemon
                                                       log shows "wall-clock reaper started
                                                       interval_secs=30 budget_secs=2400")
crates/orchestrator-runtime/src/cli_abort.rs:287      (manual abort)
crates/orchestrator-infra/src/runtime_registry.rs:98  (infra kill)
```

Any of these is named by `signal_generate`. The watchdog reaping at budget
(2400 s = 40 min) is the single most likely benign explanation for an exit-137 —
and it would be unambiguously fingerprinted.

**(c) Kernel OOM killer — the ONLY path `signal_generate` alone is weak for.**
The OOM killer runs `oom_kill_process` in the *allocating task's* or kswapd's
context, so the `signal_generate` "sender" is misleading (it's whoever was
allocating). The clean discriminator is the dedicated **`oom:mark_victim`**
tracepoint, which fires only on an OOM selection and carries the victim pid +
the triggering memcg. On THIS host the OOM path was NOT active during the
incident:

```
$ sudo dmesg -T | grep -iE 'oom|killed process'  → only the boot oomd.socket line; NO kills
$ systemctl is-active systemd-oomd               → active (enabled), oomd.conf = defaults
$ sudo journalctl -u systemd-oomd --since 07:00 --until 10:00  → "-- No entries --"
```

So systemd-oomd did NOT act in the window, and the kernel OOM killer left no
dmesg trace. Combined with "no `--memory` limit on the coder containers", a
memcg-OOM is unlikely but not yet excludable for the *next* event — hence the
recommendation includes the OOM tracepoint as a cheap positive-exclusion probe.

### 1.5 Overhead reality check — the noise floor on THIS host is extreme

This is the most important operational finding for any signal instrumentation here.
An unfiltered `signal_generate` capture for 8 seconds:

```
$ echo 1 > events/signal/signal_generate/enable; sleep 8
   174343 events in 8s  ≈ 21,800 signals/sec
   breakdown: 165293 sig=4 (SIGILL)   8326 sig=31 (SIGSYS)   …   4 sig=9 (SIGKILL)
```

SIGILL/SIGSYS at ~21k/s is almost certainly a JIT / seccomp-trap workload also
running on this host (Solana/qbot tooling is on the PATH). An always-on
*unfiltered* signal tracer would be ruinous. **But the in-kernel tracepoint
filter eliminates it before it reaches the ring buffer:**

```
$ echo 'sig==9' > events/signal/signal_generate/filter
$ echo 1 > events/signal/signal_generate/enable; sleep 8
   12 events in 8s   ≈ 1.5/sec   ← 99.993% dropped IN-KERNEL
```

`sig==9` filtering is the linchpin that makes always-on attribution affordable here.

---

## 2. Recommended instrumentation

Two layers. Layer A is the cheap always-on collector I can stand up with zero
package installs (pure ftrace). Layer B is the durable, attributed, persisted
record (auditd) that needs a config change + the muzzle removed.

### 2.1 Layer A — always-on ftrace SIGKILL+OOM collector (zero install, recommended primary)

A tiny systemd unit that arms a filtered ftrace instance and streams matches to
journald. No bpftrace/bcc/perf needed; survives because it only touches
`/sys/kernel/tracing` + `/etc`.

Create a dedicated ftrace instance (isolated buffer, won't disturb other tracers):

```bash
# /usr/local/sbin/sigkill-trace.sh  (root)
set -euo pipefail
T=/sys/kernel/tracing/instances/sigkill
mkdir -p "$T"
# SIGKILL attribution, filtered in-kernel to sig 9 only:
echo 'sig==9' > "$T/events/signal/signal_generate/filter"
echo 1        > "$T/events/signal/signal_generate/enable"
# Positive OOM discriminator (fires only on real OOM victim selection):
echo 1        > "$T/events/oom/mark_victim/enable"
# Optional: exit codes of dying tasks for 137 cross-check (cheap):
echo 1        > "$T/events/sched/sched_process_exit/enable"
echo 1        > "$T/tracing_on"
# Stream to journald with identifier "sigkill-trace":
exec stdbuf -oL cat "$T/trace_pipe" | systemd-cat -t sigkill-trace -p warning
```

```ini
# /etc/systemd/system/sigkill-trace.service
[Unit]
Description=Always-on SIGKILL + OOM attribution (ftrace)
After=local-fs.target
[Service]
ExecStart=/usr/local/sbin/sigkill-trace.sh
Restart=always
Nice=10
[Install]
WantedBy=multi-user.target
```

`systemctl enable --now sigkill-trace`. Every SIGKILL then lands in the journal as:

```
sigkill-trace: <sender-comm>-<sender-pid> […] signal_generate: sig=9 … comm=<target> pid=<target-pid> grp=<0|1>
```

Read sender = leftmost `comm-pid`; target = `pid=`; `mark_victim` present in the
same window ⇒ kernel OOM, absent ⇒ userspace sender (and the sender pid/comm names
it: `podman`, `conmon`, `reaper`, a stray `pkill`, etc.).

> Caveat to flag for the team: the `trace_pipe` "sender" is the on-CPU task. For
> the OOM path that task is the allocator, not a "killer" — which is exactly why
> `oom:mark_victim` is enabled alongside, as the authoritative OOM signal. For
> userspace `podman kill` / `cgroup.kill`, the on-CPU task IS the initiator
> (proven in §1.4 a/b).

### 2.2 Layer B — auditd kill(2) attribution (durable, persisted, needs un-muzzling)

For a tamper-evident, on-disk, fully-attributed record (auid/ses/exe/ppid that
ftrace doesn't give), fix the audit config. This is a real change to the persisted
ruleset:

```bash
# 1. Remove the suppression file (the stock "performance" muzzle):
sudo rm /etc/audit/rules.d/audit.rules        # the -D / -a task,never file

# 2. Install a minimal base + kill attribution rule:
cat <<'EOF' | sudo tee /etc/audit/rules.d/10-base.rules
-D
-b 8192
--backlog_wait_time 60000
-f 1
EOF
cat <<'EOF' | sudo tee /etc/audit/rules.d/50-sigkill.rules
## attribute the sender of any SIGKILL (a1==9) and SIGTERM (a1==15) via kill/tgkill
-a always,exit -F arch=b64 -S kill,tgkill,tkill -F a1=9  -k sigkill
-a always,exit -F arch=b64 -S kill,tgkill,tkill -F a1=15 -k sigterm
EOF
sudo augenrules --load
sudo auditctl -l        # verify rules now present and NOT shadowed by never,task
```

Then `sudo ausearch -k sigkill` yields `a0=<target-pid> a1=9` plus
`auid/ses/uid/comm/exe/ppid` of the sender — strictly richer attribution than
ftrace, persisted to `/var/log/audit/audit.log` (rotates: `max_log_file=8`,
`num_logs=5` per `auditd.conf`).

**Important limitation, must be surfaced:** audit `-S kill` sees the **userspace
`kill(2)` family only**. It does NOT see `cgroup.kill` writes (that's a `write(2)`
to a cgroup fd, not a kill syscall) and does NOT see the in-kernel OOM killer.
So Layer B alone has a blind spot that Layer A (signal_generate + mark_victim)
covers. **Run both** — they are complementary, not redundant:

| Kill path | Layer A (ftrace) | Layer B (auditd kill rule) |
|---|---|---|
| userspace `kill(2)` (pkill, manual) | ✅ sender pid/comm | ✅ + auid/exe/ppid |
| `podman kill`→`crun kill` per-pid kill(2) | ✅ | ✅ |
| `podman kill`→`crun`→`cgroup.kill` write | ✅ (writer on-CPU) | ❌ (not a kill syscall) |
| kernel memcg/global OOM | ✅ via `mark_victim` | ❌ |

### 2.3 If the team wants bpftrace later (not required for the above)

`rpm-ostree install bpftrace && systemctl reboot`. BTF + lockdown=none + crun
`+EBPF` mean it works immediately. A 12-line `kprobe:oom_kill_process` +
`tracepoint:signal:signal_generate /args->sig==9/` script gives the same data as
Layer A with nicer formatting — but it costs a reboot and a layered package on an
immutable host, so I do NOT recommend it as the primary. ftrace is already here.

---

## 3. Steady-state overhead + risks

- **Layer A overhead: negligible.** The `sig==9` in-kernel filter drops the
  ~21,800 signals/sec (mostly SIGILL/SIGSYS JIT noise) BEFORE the ring buffer —
  measured 12 events / 8 s post-filter (§1.5). `mark_victim` and
  `sched_process_exit` add ~0 in normal operation (exit rate on this host is low;
  process exits do fire on every short-lived command but the record is one line
  and goes to a dedicated instance buffer). A dedicated `instances/sigkill`
  buffer means it can't perturb any other tracer.
  - **Risk — `sched_process_exit` is the one with real volume** (every `ls`,
    every git hook). If journald volume is a concern, drop it from the unit and
    rely on `signal_generate(sig==9)` + `mark_victim` alone (exit-137 correlation
    can be recovered from podman's own journald events). I included it as optional
    for that reason.
  - **Risk — `trace_pipe` is a single consumer.** If something else opens the
    global `trace_pipe`, they don't conflict (separate instance), but only one
    reader per instance. The systemd unit owns it; fine.

- **Layer B overhead: low, but it is a behavior change.** Removing
  `-a task,never` re-enables the audit framework's per-syscall hook path. With a
  *narrow* rule set (only `kill`/`tgkill`/`tkill` with `a1` filters) the matched
  volume is tiny. The cost is the audit subsystem evaluating its rule list on
  every syscall exit — measurable but small with so few rules. The `backlog_limit`
  is currently only 64 (`auditctl -s`); I bumped it to 8192 in the proposed base
  rules because `failure 1` + a small backlog risks dropped records under burst.
  - **Risk — un-muzzling audit is host-wide.** It affects every workload on this
    machine (qbot, Solana tooling), not just agentry. The operator must accept
    that. If host-wide audit is unacceptable, **skip Layer B and rely on Layer A**,
    which is agentry-agnostic and far cheaper.
  - **Risk — persisted change on a shared dev host.** `/etc/audit/rules.d/` edits
    survive reboot (good for durability, but it's a standing config change another
    operator might not expect). Document it.

- **Risk common to both — neither is retroactive.** They name the *next* killer,
  not the 2026-06-03 one. The original three kills are already gone; only podman's
  journald container events + the daemon log remain for that one (and those show
  the watchdog/reaper machinery is live).

---

## 4. Open questions / cross-lens dependencies

1. **Did crun on 1.27.1 use `cgroup.kill` or per-pid `kill(2)` for these
   containers?** This decides whether Layer B (audit kill rule) would have caught
   an agentry `podman kill` at all. I proved both signatures exist; I did not
   strace a live `podman kill` of an agt container to see which crun picked.
   → cross-check with the **container-runtime lens** (conmon/crun/podman behavior).
2. **What is the ~21k/s SIGILL/SIGSYS source?** Needs ownership confirmation
   (likely the **workload-isolation lens**). It dictates that ANY signal
   instrumentation MUST be `sig==9`-filtered. If a future need wants broader
   signal visibility, this noise floor is the blocker.
3. **Memcg limits.** The brief says "no `--memory` limit" — but the rootless
   containers still sit under `user@1000.service` slice limits. Whether
   `user.slice` or a parent memcg could OOM them is a **cgroup/memory lens**
   question. `mark_victim` (Layer A) is my hedge until that's answered.
4. **conmon as sender.** conmon (PID 1669 parent of all conmons here) can itself
   SIGKILL its child on its own timeout/OOM-score logic. The `--exit-command` is
   `podman container cleanup --rm`. Whether conmon ever originates the kill (vs
   relaying agentry's `podman kill`) overlaps the runtime lens — Layer A would
   name `conmon` as sender if so.
5. **Persistence policy on Silverblue.** Operator decision: do we want these as
   standing `/etc` + `/usr/local/sbin` changes (survive ostree), or as an
   ephemeral arm-on-demand script? I recommend standing (the whole point is to
   catch the *next* one unattended), but it's a host-policy call.

---

### One-line verdict

Stand up the zero-install **ftrace `signal_generate(sig==9)` + `oom:mark_victim`**
collector (Layer A) now — it names any userspace SIGKILL sender and positively
flags kernel OOM, at ~1.5 events/sec after the mandatory in-kernel `sig==9` filter;
optionally un-muzzle auditd (Layer B) for durable auid/exe/ppid attribution, with
the caveat that audit's kill rule is blind to `cgroup.kill` writes and OOM, so the
two layers are complementary, not interchangeable.
