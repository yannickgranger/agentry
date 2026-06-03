# Lens: journald / coredump / metrics-retention

Independent discovery, run directly against the host on 2026-06-03.
Scope: log + metric **retention, integrity, and crash capture** — i.e.
"will the next incident's evidence survive and be complete?"

Host: `fedora-desktop`, Fedora 44, systemd, 62 GiB RAM + 8 GiB zram swap,
rootless podman (uid 1000), podman 5.8.2, log driver `journald`.

---

## 0. Headline verdict

**The popular OOM theory is unsupported by the host record.** Both the
kernel OOM-killer and `systemd-oomd` have **clean logs across the
incident window** — zero kills of any `agentry-agt_*` cgroup. The
exit-137 SIGKILLs were therefore **not** host-memory-pressure driven;
they came from the podman/daemon side (`podman kill`, a per-container
cgroup limit, or a `max_wall_seconds` budget timeout). The reason this
couldn't be settled at the time is the real retention gap: **no host
CPU/memory time-series exists** (sysstat absent) and the daemon log
lives on **tmpfs** (`/tmp`, RAM-backed, 10-day age-out, no rotation).

Three fixes guarantee the next incident is decidable: install + enable
**sysstat** (host time-series), **move the daemon log off tmpfs** with
rotation, and **harden journald** (explicit caps + a `MaxRetentionSec`
floor + a per-coder rate-limit waiver). Coredump is largely irrelevant
to *this* class (SIGKILL never dumps) but is one stanza away from being
correct for the SIGSEGV/SIGABRT class.

---

## 1. Host findings (commands + output)

### 1.1 journald is running entirely on compile-time defaults

`/etc/systemd/journald.conf` **does not exist**. The only active
override is a vendor drop-in:

```
$ cat /usr/lib/systemd/journald.conf.d/10-persistent.conf
[Journal]
Storage=persistent

$ systemd-analyze cat-config systemd/journald.conf | grep -v '^#' | grep .
[Journal]
Storage=persistent
```

Everything else is the upstream default: `RateLimitIntervalSec=30s`,
`RateLimitBurst=10000`, `SystemMaxUse=` (empty → 10 % of fs),
`MaxRetentionSec=0` (no floor), `LineMax=48K`, `Compress=yes`.

### 1.2 Disk / retention horizon — comfortable today, no floor

```
$ journalctl --disk-usage
Archived and active journals take up 714.9M in the file system.

# journald's own accounting (this boot):
System Journal (/var/log/journal/...) is 657.9M, max 4G, 3.3G free.
Runtime Journal (/run/log/journal/...) is 8M, max 1.2G, 1.2G free.

$ findmnt /var   →  /dev/nvme0n1p3 1.9T, 41% used, 1.1T avail
```

`SystemMaxUse` resolved to **4 G** (10 % of the 1.9 T `/var`). Current
span is **24 days** (oldest entry 2026-05-10, newest 2026-06-03) at
715 M — so ~3-4 months of headroom at the current rate. **But** there
is **no `MaxRetentionSec` floor**: under a sustained coder JSON flood
the cap is reached by *size*, and the oldest data — possibly the
window you need — is rotated out with no minimum-age guarantee.

### 1.3 Integrity — clean, no corruption

```
$ journalctl --verify
PASS: .../system.journal
PASS: .../user-1000@...  (×14 files, all PASS)
```

### 1.4 Rate-limiting — NOT firing, but fragile and undocumented

Exhaustive search for journald's own suppression metadata across **all
boots**:

```
$ journalctl --no-pager | grep -aoE "Suppressed [0-9]+ messages from"
(zero matches)
$ journalctl -b _COMM=systemd-journal -o cat | sort | uniq -c
   (only: "Journal started", flush timings, size accounting —
    NO "Suppressed N messages")
```

(Earlier naive greps for "suppress"/"rate_limit" returned hundreds of
hits — **false positives**: the coder's own JSON review-output contains
the *words* "suppress" and "rate_limit" as domain text. The precise
journald format `Suppressed N messages from <unit>` is **zero
all-time**.)

So nothing has been dropped **yet**. Why: `RateLimitBurst` (10000 / 30 s)
is **scaled up by free disk space** by journald, and with 3.3 G free the
effective burst is far above the nominal 10000. This is **implicit and
brittle** — the moment the journal approaches its cap (or the coder
fan-out widens), the multiplier collapses toward 1× and the 0.5 MB/min
flood starts getting silently suppressed. We are one busy day away from
losing exactly the evidence we need, with no alert.

### 1.5 Coder stdout flood — splitting, not dropping (integrity caveat)

Containers log via podman `journald` driver to the **user** journal
(rootless, uid 1000 — confirmed by `libpod-*.scope` under
`user@1000.service`/`systemd[1669]`). Per-coder volume sample (one
`agentry-agt_*` over the window):

```
entries=933  max_MESSAGE_len=3898  total_bytes≈374K  lines_exactly_8192=0
CONTAINER_PARTIAL_MESSAGE=true : 49 entries
```

The big tool-output JSON lines are **chunked by conmon at its ~8 KB
buffer** into `CONTAINER_PARTIAL_MESSAGE=true` fragments (49 for this
one container). journald stores all of it (no loss) but does **not**
reassemble partials on read — so a single 0.5 MB tool-output JSON
comes back **fractured across many entries** and is not valid JSON
without manual reassembly. This is a forensic-integrity gap (can't
`jq` the coder's actual tool output), distinct from a drop.

`LineMax=48K` is the journald per-line cap; conmon's ~8 KB split keeps
us under it, so LineMax isn't the active limiter today — but it would
truncate any single >48 K line that conmon ever passed through whole.

### 1.6 Why there was no host history — sysstat is absent

```
$ rpm -q sysstat        → package sysstat is not installed
$ which sar iostat      → not found
$ ls /var/log/sa/       → No such file or directory
$ systemctl status sysstat-collect.timer → (no such unit)
```

**This is the single biggest gap.** No `sar`, no collector timer, no
`/var/log/sa/` ring. There is **no host CPU/memory/IO/PSI time-series
for any window, ever.** The only post-hoc memory datum that exists is
the per-cgroup terminal line systemd emits at scope teardown, e.g.:

```
libpod-794c...scope: Consumed 10min 33s CPU over 1min 56s wall,
                     8.4G memory peak, 6.5G written to disk.
libpod-5924...scope: ... 3.1G memory peak ...
```

That's a single terminal number per cgroup with **no ramp, no
timeline** — useless for catching the approach to a limit.

### 1.7 The killer was NOT host memory pressure (decisive)

```
# kernel OOM, incident window 08:00–12:00 UTC-equiv:
$ journalctl _TRANSPORT=kernel --since 08:00 --until 12:00 | grep -i oom
(zero)
# only kernel OOM all-time: one tiny `sh` (31 MB) at 12:56 in a
# DIFFERENT container cgroup — unrelated.

# systemd-oomd:
$ systemctl status systemd-oomd → active (running)
$ journalctl _COMM=systemd-oomd | grep -i Killed → 0 kills all-time

# podman saw the deaths but as plain `died` (not `oom`):
$ podman events --filter event=died (window) → dozens of
  agentry-agt_* "container died" — and ZERO event=oom.
```

Infra containers carry **no** memory limit (`podman inspect` →
`Memory=0`). So the SIGKILLs were daemon/podman-initiated
(budget/timeout/`podman kill`) or a per-coder cgroup limit the spawner
sets — **the host was not out of memory** (free at probe time: 39 GiB
available of 62 GiB). The daemon log is where that answer lives, and…

### 1.8 Daemon log is on tmpfs — evaporates, ages out, no rotation

```
$ ls -la /tmp/agentry-orchestratord.log → 29.8K  (plain file)
$ systemctl status tmp.mount            → What: tmpfs, Where: /tmp
$ findmnt /tmp                          → tmpfs 31.4G (RAM-backed)
$ grep /tmp /usr/lib/tmpfiles.d/tmp.conf → q /tmp 1777 root root 10d
```

`/tmp` is **tmpfs (RAM)**. The daemon log therefore: (a) is **lost on
reboot**, (b) is **deleted by systemd-tmpfiles after 10 idle days**,
(c) has **no rotation** (unbounded single file), and (d) consumes the
very RAM whose exhaustion the incident was blamed on. CLAUDE.md already
flags tmpfs-on-/tmp as the #1270 hazard; the daemon log sitting there
is the same trap pointed at our primary forensic artifact.

### 1.9 Coredump — functional but irrelevant to THIS incident class

```
$ rpm -q systemd-coredump → not installed (as a package)
$ cat /proc/sys/kernel/core_pattern
  |/usr/lib/systemd/systemd-coredump %P %u %g %s %t %c %h %d %F
$ coredumpctl list  → works; captured rtk SIGABRTs, brave SIGILLs
  (one brave SIGILL 339M = "truncated" → hit a size cap)
$ cat /usr/lib/systemd/coredump.conf → all defaults
  (Storage=external, ProcessSizeMax=32G, ExternalSizeMax=32G,
   JournalSizeMax=767M)  ; /etc/systemd/coredump.conf absent
```

systemd-coredump **is wired and working** (binary ships in base
systemd; the standalone package just adds nothing here). **But exit 137
= SIGKILL, and SIGKILL never produces a core dump** — so coredump could
not have helped this incident regardless. It *would* matter if a coder
ever **SIGSEGV/SIGABRT**s (Rust panic→abort, double-free, etc.). One
existing dump is already `truncated` at a size cap, so the config needs
a deliberate cap before we rely on it.

---

## 2. Recommended config changes (exact stanzas)

### 2.1 journald — create `/etc/systemd/journald.conf.d/20-agentry.conf`

```ini
[Journal]
Storage=persistent
Compress=yes
# Hard, explicit caps (stop relying on the 10%-of-fs default):
SystemMaxUse=8G
SystemKeepFree=2G
SystemMaxFileSize=512M
# Guarantee a MINIMUM retention floor so an incident window can't be
# rotated out by a flood before we read it:
MaxRetentionSec=2week
# Coder JSON lines can legitimately exceed 48K — raise the per-line cap
# so a whole tool-output line is stored intact when conmon passes it
# through (reduces partial-message fracture on the read side):
LineMax=1M
```

### 2.2 Per-coder rate-limit waiver (so the flood is NEVER suppressed)

Rate-limiting is per-unit; the brittle global multiplier must not be
the only thing protecting coder logs. Pin it off for the agentry
container scopes. Cleanest is a podman log-driver option at spawn so it
lands in the conmon/systemd unit metadata —
`--log-opt max-size` is wrong driver; for journald use a drop-in on the
user manager scope template, or set globally with a generous floor:

```ini
# Same 20-agentry.conf — make the global limit generous AND explicit
# rather than depending on the disk-scaled multiplier:
RateLimitIntervalSec=30s
RateLimitBurst=100000
```

> Cross-lens (spawner): the *correct* fix is the daemon **not streaming
> 0.5 MB tool-output JSON to stdout at all** — emit a digest + write the
> full payload to a sidecar file under the brief workspace. That removes
> both the flood and the partial-message fracture at the source.
> Config-side hardening above is the safety net, not the cure.

### 2.3 Daemon log — off tmpfs, with rotation

Move it to persistent storage and add logrotate. Either redirect the
daemon to `/var/log/agentry/orchestratord.log`, or (preferred, no code
change) run the daemon under a systemd unit and drop the file entirely:

```ini
# /etc/systemd/system/agentry-orchestratord.service (or --user equiv)
[Service]
StandardOutput=journal
StandardError=journal
SyslogIdentifier=agentry-orchestratord
```

…then the daemon log inherits journald's persistence + caps + verify,
and `/tmp` stops being a forensic single point of failure. If a plain
file is kept for tooling reasons, put it on `/var/log/agentry/` and add:

```
# /etc/logrotate.d/agentry-orchestratord
/var/log/agentry/orchestratord.log {
    daily
    rotate 14
    compress
    missingok
    notifempty
    copytruncate
}
```

### 2.4 sysstat — install + enable (closes the no-host-history gap)

```bash
sudo dnf install -y sysstat
sudo systemctl enable --now sysstat-collect.timer sysstat-summary.timer
# tighten collection interval + retention:
#   /etc/sysconfig/sysstat → HISTORY=28   (28 days of sar rings)
#   /usr/lib/systemd/system/sysstat-collect.timer drop-in →
#     OnCalendar=*:00/2  (every 2 min instead of 10 — catch fast ramps)
```

This yields per-2-min CPU / mem / swap / IO / load / PSI history in
`/var/log/sa/`, retained 28 days — exactly the time-series whose
absence blocked this forensic.

> Cross-lens (cgroup/metrics lens): sysstat is host-global and does NOT
> see per-container cgroup memory. For per-coder ramp you also want
> `cadvisor`/`cgroup` PSI sampling or `systemd-cgtop --batch` logged on
> a timer. sysstat answers "was the host starved"; it does not answer
> "which coder cgroup ballooned" — that's the metrics/cgroup lens.

### 2.5 coredump — cap it for the SIGSEGV/SIGABRT class

Create `/etc/systemd/coredump.conf.d/20-agentry.conf`:

```ini
[Coredump]
Storage=external
Compress=yes
ProcessSizeMax=4G
ExternalSizeMax=4G
MaxUse=4G
KeepFree=4G
```

Bounds dump size (the existing `brave` dump was truncated unbounded)
and caps total spool so a crash-loop can't fill `/var`. Won't help
SIGKILL, but makes a coder Rust-panic/abort fully capturable.

---

## 3. Overhead + risks

| Change | Overhead | Risk |
|---|---|---|
| journald caps + `MaxRetentionSec=2week` | none (caps existing) | `MaxRetentionSec` can rotate *faster* if 2 weeks > 8 G; size cap wins, so floor is best-effort — acceptable |
| `LineMax=1M` | tiny RAM per long line | a single pathological multi-MB line could bloat one file; bounded by `SystemMaxFileSize=512M` |
| `RateLimitBurst=100000` | none until flood | removes back-pressure — a runaway emitter could fill 8 G faster; mitigated by `SystemKeepFree=2G` |
| daemon log → journal/logrotate | negligible | needs a one-time daemon unit or path change (code/ops, not config-only) |
| sysstat @ 2-min | ~1–2 % of one core on the collect tick, <100 MB/28 d in `/var/log/sa` | none material; 2-min cadence may still miss a sub-2-min spike |
| coredump caps | spool ≤4 G | a true crash-loop could still churn dumps; `MaxUse=4G` bounds it |

All changes are **idempotent drop-ins under `/etc/`** (vendor files
untouched) except the daemon-log relocation, which is the one item
needing a unit/path change rather than pure config. Apply with
`systemctl restart systemd-journald` (journald) — no reboot required.

---

## 4. Open questions / cross-lens dependencies

1. **Who actually sent SIGKILL?** (→ spawner/daemon lens.) Host record
   exonerates kernel-OOM and oomd. Need the daemon's own log for the
   incident — which today is on tmpfs and may already be gone. Confirm
   whether the spawner sets a per-coder cgroup `MemoryMax` and whether
   `max_wall_seconds`/`podman kill` fired. **This is THE question; my
   lens proves the host wasn't the cause.**
2. **Per-coder cgroup memory time-series** (→ cgroup/metrics lens.)
   sysstat is host-global; it won't show a single coder ballooning to
   8.4 G (we only have the terminal `Consumed … memory peak` line). Need
   `systemd-cgtop --batch` on a timer or cadvisor for per-cgroup ramp.
3. **Coder stdout digest-vs-stream** (→ spawner lens.) The real cure for
   the flood + partial-message fracture is the daemon emitting a digest
   and side-filing the full tool-output JSON, not config hardening.
   Decide where that artifact lives (brief workspace? `/var/lib/agentry`?).
4. **Is `/var/log/agentry/` provisioned?** The daemon-log relocation and
   logrotate assume a persistent dir with correct ownership for uid 1000
   (rootless). Needs a `tmpfiles.d` entry or unit `StateDirectory=`.
5. **zram-only swap (8 G) under 62 G RAM** — if a future incident IS
   memory-driven, zram compresses but can't prevent oomd action; worth a
   note to the capacity/cgroup lens on whether coder cgroups should get
   an explicit `MemoryMax` + `MemorySwapMax` so kills are *deterministic
   and logged* rather than ambient.
