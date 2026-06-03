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
