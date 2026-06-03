# Ops / Security / Overhead lens — observability host setup

Independent discovery, run live on `fedora-desktop` (Fedora 44, kernel
7.0.10, cgroup v2) on 2026-06-03 ~13:00 CEST. I did **not** read the
shared design doc before forming this view.

---

## 1. Host findings (commands + output)

### 1.1 Privilege model — passwordless root is available

```
$ sudo -n true ; echo $?
0
$ id
uid=1000(yg) gid=1000(yg) groups=1000(yg),10(wheel) ... unconfined_t
$ sudo -n -l
User yg may run the following commands on fedora-desktop:
    (ALL) ALL
    (ALL) NOPASSWD: ALL
```

The agentry session (uid 1000, `wheel`, SELinux `unconfined_t`) has
**full non-interactive root**. Every host-instrumentation class on the
table (auditd rules, eBPF/bpftrace, coredump policy, oomd tuning) is
installable *without* a human-in-the-loop sudo prompt. This is a
double-edged finding: it removes the "we can't, no root" objection but
means any instrumentation we add runs with no privilege fence — it must
self-limit.

The agentry processes and the host desktop are the **same uid (1000)**.
There is no separate service account. Coder containers are rootless
podman owned by uid 1000.

### 1.2 The kill mechanism — `systemd-oomd`, not the kernel OOM killer

This is the load-bearing finding and it reframes the whole instrumentation
question.

```
$ journalctl -k -b | grep -iE 'oom|out of memory'      # kernel OOM kills this boot
(none — only Bluetooth "killing stalled connection" noise)

$ systemctl is-active systemd-oomd ; systemctl is-enabled systemd-oomd
active
enabled

$ systemctl --user show user.slice app.slice -p ManagedOOMMemoryPressure
ManagedOOMMemoryPressure=kill          # on BOTH user.slice and app.slice
ManagedOOMMemoryPressureLimit=3435973836   # 3.2 GiB override present

$ systemd-analyze cat-config systemd/oomd.conf | grep Duration
DefaultMemoryPressureDurationSec=20s

$ cat /proc/pressure/memory
some avg10=0.00 ... total=764252     # PSI is enabled (oomd prerequisite)
```

`systemd-oomd` kills cgroups on **sustained PSI memory pressure**
(>limit for 20 s), and it does so **before** the kernel OOM killer ever
fires. An oomd kill delivers SIGKILL → container exit 137 → **no
`Killed process` line in `dmesg`/`journalctl -k`**. That exactly matches
the reported incident: three exit-137s with "no attribution." The
default forensic instinct — grep the kernel ring buffer for OOM — finds
nothing *by design*, which is why the kills looked unattributable.

oomd **does** log its own kills (`systemd-oomd: Killed <cgroup> due to
memory pressure`), but only at the moment of the kill. There is no such
line this boot (oomd has not killed since boot at 22:44), so the 08:00
UTC incident either predates this boot's journal window or its oomd log
line was rotated/missed. Either way: **the cheapest, highest-value
always-on instrument already exists — it is `systemd-oomd`'s own
journal**, and we are not yet capturing/persisting it deliberately.

### 1.3 The root cause is unbounded containers — confirmed live

```
$ # spawner podman run flags
crates/orchestrator-runtime/src/spawner.rs:1044  cmd.arg("run").arg("--rm").arg("-i")...
  # NO --memory, NO --memory-swap, NO --oom-score-adj, NO --pids-limit

$ find /sys/fs/cgroup -name memory.max -path '*libpod*'
libpod-...scope: max     # every container: memory.max = "max" (unbounded)
```

Coder containers run with **no memory ceiling** inside an oomd-managed
slice. They compete for the full 62 GiB pool against every co-tenant.
When pressure builds, oomd picks the cgroup with the highest
pressure×swap score and kills it — frequently the coder, because Rust
toolchains and Claude sessions are memory-heavy and bursty.

### 1.4 Co-tenants (honest overhead sizing)

```
$ podman ps -a
agentry-dev-redis        Up 38h     (state: appendonly, noeviction)
agentry-sccache-redis    Up 37h     (cache: LRU)
agentry-meilisearch      Up 38h
qbot-timescaledb         Up 38h (healthy)   # healthcheck every ~6s -> journal noise
agentry-agt_019e8d18...  Up 7m              # a live coder container
work-41-2fa-* x3         Created            # dormant qbot 2FA stack

$ free -h
Mem:  62Gi total, 22Gi used, 39Gi avail ; Swap 8Gi (447Mi used)

$ pgrep -af steam | head        # ACTIVE desktop gaming workload
1117603 steam ... gameID 813780   (+ steamwebhelper, pressure-vessel, bwrap)
```

The host is **not** a dedicated CI box. It is the operator's interactive
Fedora desktop running GNOME, Evolution, Firefox, **Steam with a live
game (appID 813780)**, plus the agentry + qbot container fleets. Any
"always-on" instrument has to coexist with a desktop where a game can
claim 10–20 GiB at any moment. That is almost certainly a *contributor*
to the pressure spikes that trip oomd. Memory budgeting for the
instrument must assume a hostile, bursty co-tenant set.

### 1.5 Secret-leak surface — coder containers carry live tokens

```
seed/roles/coder-claude-agentry-v1.json:58
  "passthru_env": [ "GITEA_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN" ]
spawner.rs:1123  for var_name in &role.passthru_env { cmd.arg("--env")... }
spawner.rs:1202  cmd.arg("--security-opt").arg("label=disable")   # SELinux off on container
```

Each coder container has **`GITEA_TOKEN` and `CLAUDE_CODE_OAUTH_TOKEN`
in its environment** — i.e. in `/proc/<pid>/environ` and in process
memory. Any artifact that captures container env or memory leaks these:
- a **coredump** of the container's main process,
- a **preserved (non-`--rm`) container** (env inspectable via
  `podman inspect`),
- **process-memory capture** (`gcore`, `/proc/<pid>/environ` reads),
- an **audit `execve` rule that logs argv/envp**.

The runner stdout is *also* a leak vector in a subtler way: coder
containers stream **full Claude trace JSON to journald stdout**,
including entire file contents and diffs (I captured a 4 KB
`refactor_envelope.rs` payload in one journal line during discovery).
Tokens are not in that stream today, but it means "just capture the
container's journal" is not free — it is already a high-volume,
sensitive stream.

### 1.6 Reboot-persistence paths (what survives, what evaporates)

```
$ systemctl is-enabled auditd ; systemctl is-active auditd
enabled / active                         # auditd survives reboot
$ ls /etc/audit/rules.d/
audit.rules    (root:root 0640)          # -D ; -a task,never  (syscall auditing OFF)
$ auditctl -s
enabled 1  failure 1  backlog_limit 64  backlog_wait_time 60000
$ ls -la /var/log/audit/   ;  grep -E 'max_log_file|num_logs' auditd.conf
audit.log ~3.4M + 4 rotated @8M          # max_log_file=8, num_logs=5 -> 40 MB cap, ROTATE
$ df -h /var/log ; journalctl --disk-usage
/var 1.9T, 1.1T avail (41% used)  ;  journals 715 MB
$ cat /proc/sys/kernel/core_pattern
|/usr/lib/systemd/systemd-coredump ...   # systemd-coredump active, ulimit -c unlimited
```

- **auditd**: enabled + active, so rules in `/etc/audit/rules.d/*.rules`
  persist across reboot via `augenrules`. **But** the shipped policy is
  `-a task,never` — syscall auditing is deliberately disabled "for
  performance." A new rule file coexists with it; I **live-tested** that a
  `kill`-syscall rule installs and removes cleanly despite `task,never`
  (the `never,task` filter only suppresses per-task auditing, not
  `exit,always` syscall rules):
  ```
  $ sudo auditctl -a exit,always -F arch=b64 -S kill -F a1=9 -k testsigkill ; echo $?
  0     # rule installed: -a always,exit -F arch=b64 -S kill -F a1=0x9 -F key=testsigkill
  $ sudo auditctl -d exit,always -F arch=b64 -S kill -F a1=9 -k testsigkill ; echo $?
  0
  ```
- **`backlog_limit 64` is dangerously small** and `backlog_wait_time
  60000` means under-load syscall auditing can **stall the syscall**
  waiting for backlog drain. Any audit rule we add MUST also raise
  `backlog_limit` (e.g. 8192) and consider `--backlog_wait_time 0`, or we
  trade an attribution gap for a latency/stall regression on a
  memory-pressured host. This is the single biggest cost trap in the
  audit option.
- **systemd units/timers**: persist across reboot. Existing relevant
  timers: `audit-weekly`, `cargo-sweep` (hourly), `local-cleanup`,
  several backups. Adding a `.service`+`.timer` or a transient `oomd`
  capture unit is the natural reboot-persistent home for any always-on
  capture.
- **Transient state that evaporates on reboot**: `auditctl -a` rules
  added without a rules.d file, `bpftrace`/`perf` sessions, anything in
  `/proc/sys` not written to `/etc/sysctl.d/`, podman `--rm` containers,
  and (mostly) the running journal beyond its 715 MB retention.

### 1.7 Coredump reality for exit-137

**SIGKILL produces no coredump.** The kernel only dumps on catchable
fatal signals (SEGV/ABRT/ILL/QUIT/FPE/BUS). exit-137 = SIGKILL =
uncatchable = **no dump, ever**. `coredumpctl list` confirms the host
only holds SIGILL/SIGABRT dumps (brave, rtk), never a coder container.
So "enable coredumps to catch the kill" is a **non-solution for the
reported failure mode** — it cannot fire on the signal we care about,
and if armed for *other* signals it becomes a token-leak liability
(§1.5). Recommend explicitly ruling it out.

---

## 2. Recommended guardrails + always-on / on-demand split

### Always-on (MUST already be running when the next kill lands)

| Instrument | Why always-on is safe | Cost |
|---|---|---|
| **Persist `systemd-oomd` kill lines** (journal namespace or a tiny `journalctl -fu systemd-oomd` capture unit writing to `/var/log/agentry/oomd-kills.log`) | oomd already runs; we only durably retain its existing output. Zero added kill-path overhead. Names the killed cgroup → direct attribution. | ~nil CPU, log file bounded by rotation |
| **Bound the journal correlation window** — ensure `journalctl` retains ≥24 h so the oomd line and the container's last trace coexist | pure retention config | disk only (already 1.1 TB free) |
| **Per-container `--memory` + `--oom-score-adj` in spawner** (the actual *fix*, not just instrumentation) | makes kills *attributable by construction* — an oomd kill of a bounded cgroup logs that cgroup; and a `--memory` cap turns silent pressure-kills into a deterministic, logged container-local OOM you control | code change, no host root needed |
| **Lightweight memory/PSI sampler** (e.g. a 10 s-interval reader of `/proc/pressure/memory` + per-`app.slice` `memory.current`, written to a ring file) | read-only `/proc` + cgroupfs, no kill-path hook | trivial; sized below |

### On-demand / armed-during-incident only

| Instrument | Why NOT always-on | Arm-trigger |
|---|---|---|
| **auditd `kill`-syscall rule** (who sent SIGKILL to the container PID) | adds syscall-audit overhead on a hot path **and** requires raising `backlog_limit`; risk of syscall stall under the very pressure we're investigating | arm when reproducing; remove after |
| **eBPF/bpftrace `signal_deliver` / `oom`-tracepoint probe** | best signal-attribution data, but a running bpftrace holds a verifier-loaded program + maps in kernel mem and a userspace daemon — not something to leave running unattended on a desktop | arm during an active repro / soak |
| **Preserve container (drop `--rm`)** | preserved container retains env with **live tokens** (§1.5) and disk footprint | only with explicit operator nod, token-scrubbed |
| **Coredump capture** | impossible for SIGKILL (§1.7) + token leak | do not use |

### Guardrails any host instrument MUST carry

1. **No secret capture.** Forbid any mechanism that records container
   `envp`/process memory/`environ` unless tokens are scrubbed first.
   Concretely: no `execve` audit rule with `argv`+`envp` logging on the
   coder cgroup; no `gcore`; no preserved-container without
   `podman inspect`-env redaction; no shipping runner-stdout journal
   off-host.
2. **Bounded cost, declared up-front.** Every instrument states its
   steady-state CPU, RSS, and disk-growth budget (numbers in §3) and has
   rotation. No unbounded log.
3. **Kill-path neutrality.** Nothing added may *increase* the chance of
   the next oomd kill (don't add a memory-hungry agent to a
   memory-pressured host) or stall syscalls (the `backlog_limit` trap).
   The sampler must be a few-MB reader, not a collector stack.
4. **Reboot story explicit.** Always-on instruments live in
   `/etc/audit/rules.d/`, a systemd `.service`+`.timer`, or
   `/etc/sysctl.d/` — never a transient `auditctl -a` / bare bpftrace
   that dies on reboot and silently stops attributing.
5. **Fix > forensics.** The `--memory` cap in the spawner makes future
   kills self-attributing; ship it alongside (or before) any forensic
   instrument so we're not perpetually arming probes to explain a
   preventable kill.

---

## 3. Cost / risk per candidate mechanism class

- **A. Persist oomd journal (RECOMMEND always-on).** Cost: ~nil — one
  `journalctl -fu` follower or a journal-namespace, log bounded by
  rotation. Risk: ~nil; oomd output names cgroups, not secrets. **This
  is the cheapest path to attribution and it directly addresses "no
  attribution."** Highest value/cost ratio on the table.

- **B. Spawner `--memory` / `--oom-score-adj` (RECOMMEND — the fix).**
  Cost: a code change in `spawner.rs:1044`; no host root, no runtime
  overhead — arguably *reduces* overhead by preventing runaway RSS.
  Risk: a too-low cap turns pressure-kills into deterministic
  container-local OOMs (acceptable — those are logged and attributable;
  that's the point). Needs a sensible ceiling chosen against the 62 GiB
  pool and the bursty Steam co-tenant.

- **C. PSI/memory sampler (RECOMMEND always-on, cheap tier).** Cost: a
  10 s loop reading `/proc/pressure/memory` + per-slice `memory.current`,
  append to a rotated ring file. Steady-state: single-digit MB RSS,
  negligible CPU, <10 MB/day with rotation. Risk: low; reads no secrets.
  Gives the pressure-trend context oomd's single kill line lacks.

- **D. auditd kill-syscall rule (ON-DEMAND).** Cost: syscall-audit
  overhead proportional to `kill(2)` volume **and** mandatory
  `backlog_limit` raise (current 64 is unsafe) to avoid syscall stalls
  under pressure. Risk: medium — the stall risk is real on *this*
  memory-pressured host; also the rule must scope tightly (by `a1=9`
  and/or `auid`/cgroup) or it floods. Value: tells you *who* sent the
  signal — but if the answer is "oomd," option A already told you for
  free. Arm only if A/E show a *non-oomd* killer.

- **E. eBPF / bpftrace (ON-DEMAND, highest fidelity).** Cost: a loaded
  BPF program + maps (kernel mem) + a userspace daemon while running;
  not a steady-state desktop resident. Risk: low-medium; needs root
  (available), can attribute signal sender + oom-tracepoint precisely
  without touching the syscall slow path the way auditd does. Best tool
  for an *active* repro/soak; wrong tool to leave running 24/7.

- **F. Preserve container (ON-DEMAND, gated).** Cost: disk + a stopped
  container lingering. Risk: **HIGH — live token leak** (§1.5).
  Only with operator nod + env redaction. Mostly redundant once A+B
  exist.

- **G. Coredump (REJECT).** Cannot fire on SIGKILL (§1.7); token-leak
  liability if armed for other signals. Rule out explicitly.

**Net recommendation:** ship **A + B + C** as the always-on baseline
(cheap, secret-safe, reboot-persistent, and B is the actual fix). Hold
**D and E** as armed-during-incident tools, with D gated behind raising
`backlog_limit` first. Reject **F** unless redacted-and-nodded, reject
**G** outright.

---

## 4. Open questions / cross-lens dependencies

1. **(→ kernel/cgroup lens)** Confirm the exact oomd kill domain for a
   coder container: it's under `user@1000.service` → `app.slice` →
   `libpod-*.scope`, all `ManagedOOMMemoryPressure=kill`. Does oomd kill
   at the `app.slice` level or descend to the `libpod` scope? That
   determines whether B's per-container `--memory` cap actually changes
   oomd's victim selection or just adds a second (kernel-local) kill
   path.

2. **(→ mechanism/eBPF lens)** Can a `signal_deliver` / `oom/mark_victim`
   tracepoint (eBPF) be left armed cheaply enough to be *always-on*
   instead of on-demand? If yes it could replace A's reliance on oomd's
   own logging. I've sized it as on-demand; challenge me if the BPF
   footprint is genuinely negligible on this desktop.

3. **(→ spawner/infra lens)** What `--memory` ceiling is safe given the
   62 GiB pool shared with Steam (10–20 GiB bursts), qbot-timescaledb,
   3× redis/meili, and N concurrent coders? Need the max-concurrent-coder
   count from the topology to divide the pool. Without a number, B can
   set a cap that's too low and *cause* the kills it's meant to attribute.

4. **(all lenses)** The runner already streams full file contents to
   journald stdout. Any "capture the container journal" proposal must
   confirm it never ships off-host and that tokens never enter that
   stream — re-verify if a lens proposes journal export.

5. **(→ operator)** oomd has `ManagedOOMMemoryPressureLimit=3435973836`
   (3.2 GiB) set as a non-default override on user/app slices. Who set
   it and why? It may itself be making the kills more aggressive than
   stock Fedora. Worth confirming before we tune around it.
