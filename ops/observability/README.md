# sigkill-trace — always-on ftrace SIGKILL/OOM attributor

Layer A1 of the coder-death observability EPIC.  Drains an in-kernel
`ftrace` instance filtered to `sig==9` signal_generate events and
`oom:mark_victim` events into a root-readable-only log on disk.

## Install

Must be run as root:

```
just observability-install
```

This installs the drain script, the systemd unit, and the logrotate drop-in,
then enables and starts the service.

## Steady-state event rate

Approximately **1.5 ev/s**.  The in-kernel `sig==9` filter on
`signal_generate` drops ~21,800 ev/s of host JIT noise before any data
leaves the kernel ring buffer.  `sched_process_exit` is deliberately NOT
enabled — it is unfiltered and high-volume and would shatter this guarantee.
The resulting stream is `signal_generate` (only when `sig==9`) plus the rare
`oom:mark_victim`.

## Security: root-readable-only log

The log directory (`/var/log/agentry`, mode `0750 root:root`) and file
(`/var/log/agentry/sigkill-trace.log`, mode `0640 root:root`) are
root-readable only.  The creation incantation uses `install -d -m 0750` and
`install -m 0640` rather than `mkdir -p` / `touch` so that the process umask
cannot widen permissions.  The log file is pre-created once and then only
appended to; an existence check (`[ -e "$LOG" ]`) guards the `install` so
that `Restart=always` crash-restarts do not truncate accumulated forensic
history.

## Reading an event

```
          comm-pid          pid  sig
   <task_name>-1234  sig==9 pid=5678 ...
```

- **Leftmost `comm-pid`** — the sender (the process that called `kill()`).
  e.g. `podman`, `conmon`, `reaper`, or a kernel thread.
- **`pid=`** — the target process that received SIGKILL.
- **`oom:mark_victim` present in the same window** — the kernel OOM killer
  chose the target; the sender is the kernel.
- **`oom:mark_victim` absent** — a userspace process named in `comm-pid` is
  the killer (e.g. the agentry reaper, podman, or conmon).

## On-host root-only note

The log is on-host and root-only.  Do not copy it off-host or share it
without redacting process names and PIDs, as it may contain sensitive
information about running workloads.

---

# Host retention — Layers A2 / A3 / A4

Layers A2, A3, and A4 of the coder-death observability EPIC ensure that
the **next incident's evidence survives** past a restart, an OOM flood, or
a rate-limit burst.  Background: `docs/forensics/observability-host-setup.md`
and `council/observability-host-setup/journald-coredump.md`.

## A4 — journald hardening (`journald-agentry.conf`)

Drop-in at `/etc/systemd/journald.conf.d/20-agentry.conf`
(installed by `just observability-install`).

Key values (all ratified by the 5-lens council):

| Setting | Value | Reason |
|---|---|---|
| `SystemMaxUse` | `8G` | Hard cap; replaces the implicit 10%-of-fs default |
| `SystemKeepFree` | `2G` | Guard rail so journal never crowds `/var` |
| `SystemMaxFileSize` | `512M` | Rotate files before they grow unwieldy |
| `MaxRetentionSec` | `2week` | Retention **floor** — size cap still wins on conflict |
| `LineMax` | `1M` | Store whole coder tool-output JSON intact; reduces `CONTAINER_PARTIAL_MESSAGE` fracture |
| `RateLimitBurst` | `100000` | Explicit waiver — do not rely on disk-scaled burst multiplier that collapses silently |

Activate with `systemctl restart systemd-journald` (no reboot).

## A3 — daemon log off tmpfs

`/tmp` is RAM-backed tmpfs (10-day age-out, no rotation, lost on reboot —
`council/observability-host-setup/journald-coredump.md §1.8`).  The
daemon log now redirects to:

```
${XDG_STATE_HOME:-$HOME/.local/state}/agentry/orchestratord.log
```

This path is user-owned (no `chown` needed, no `sudo`), persists across
reboots, and is on the same durable btrfs `/var` volume that journald
uses.  It MUST NOT be `/var/log/agentry/` — that directory is
`root:root 0750`, created by the A1 installer for the ftrace SIGKILL log
(`sigkill-trace.logrotate`); a rootless daemon cannot write there and
weakening that guardrail is forbidden.

The `just dev-up`, `just redeploy`, and `just logs` recipes all use the
XDG path automatically.

### logrotate (`agentry-orchestratord.logrotate`)

Drop-in at `/etc/logrotate.d/agentry-orchestratord` (installed by
`just observability-install`, which substitutes the actual daemon user).

- `daily`, `rotate 14`, `compress` — 14 days of compressed history
- `copytruncate` — truncates the live file in place; the running daemon
  needs no restart or SIGHUP on rotation
- `su AGENTRY_USER AGENTRY_GROUP` — root logrotate can rotate the
  user-owned file

## A2 — sysstat (`sysstat-agentry.md`)

Full install + config runbook: `ops/observability/sysstat-agentry.md`.

Summary:
1. `sudo rpm-ostree install sysstat` — **LAYERED** (Silverblue immutable OS;
   `dnf install` is wiped on the next OSTree deploy).
2. **Reboot** — the only reboot step in the A2/A3/A4 cluster.
3. Set `HISTORY=28` in `/etc/sysconfig/sysstat` (28-day sar rings).
4. Drop-in `/etc/systemd/system/sysstat-collect.timer.d/10-agentry-cadence.conf`
   with `OnCalendar=*:00/2` (2-minute cadence, not the stock 10-minute).
5. `systemctl enable --now sysstat-collect.timer sysstat-summary.timer`.

`sysstat` is host-global (CPU / mem / swap / IO / PSI in `/var/log/sa`).
It does NOT see per-container cgroup memory — that is issue #1564's job.
