# Council synthesis — observability host setup (coder-container death forensics)

> **5-lens Linux systems council, convened 2026-06-03.**
> Lenses: `kernel-tracing`, `cgroup-memory`, `container-runtime`,
> `journald-coredump`, `ops-security` (records in this directory).
> **Method (operator-directed):** each lens ran its **own independent
> discovery** against the live host *before* seeing the captain's draft
> (`docs/forensics/observability-host-setup.md`) — an anti-anchoring
> measure. §6 reconciles the council's independent findings against that
> draft.
> Host baseline (4/5 lenses, independently): Fedora 44 **Silverblue**
> (immutable / rpm-ostree — installs need a layered reboot; `/etc` + `/var`
> are writable btrfs so config persists), kernel `7.0.10-201.fc44`, cgroup
> **v2**, podman **5.8.2** / crun 1.27.1 / conmon 2.2.1, **journald** log+event
> backend, rootless, `lockdown=none`, BTF present, **`sudo` NOPASSWD root**.

## §1 — The killer, RESOLVED: the agentry reaper's `podman kill` (not OOM)

The 2026-06-03 triple coder death was **not** a host/OOM event. The
`container-runtime` lens proved it from the journal: each of the three
deaths (10:29:10 / 10:38:11 / 10:48:09 CEST = 08:29 / 08:38 / 08:48 UTC)
shows a **`container kill` podman event ~25 ms before `container died`**,
issued by a **separate transient `podman` PID** (the reaper), at a memory
peak of **~350 MB on a 62 GB host**, **5–8 min into the run** (mid-work,
not startup, and far under the 1200 s budget). Source:
`reaper_redis.rs:413-417` → `podman kill <name>` (no `--signal` ⇒ podman
default SIGKILL(9) ⇒ exit 137), targeting `podman ps --filter
label=agentry.brief=<id>`.

OOM is positively excluded, independently, by three lenses:
- `journalctl -k` has **zero** OOM events in the window (`container-runtime`,
  `journald-coredump`).
- `systemd-oomd` is active but shows **no kill actions** in the window; its
  stock 80%-PSI-for-20s / 90%-swap thresholds essentially never trip for one
  container (`cgroup-memory`, `journald-coredump`).
- Coder containers run with **`HostConfig.Memory=0` (no `--memory`)**
  (`spawner.rs:1043-1045`), so a per-container cgroup OOM-kill **cannot fire**
  and `memory.events.oom_kill` can never bump (`cgroup-memory`,
  `container-runtime`). "No OOM record" was therefore consistent with the OOM
  paths being *disarmed*, not proof of absence.

## §2 — Why it was un-attributable (the forensics gaps, all grounded)

| Gap | Evidence | Lens |
|---|---|---|
| `--rm` (AutoRemove) destroys `.State.OOMKilled`/`ExitCode`/cgroup on exit | `inspect` → "no such object" post-exit | container-runtime, cgroup-memory |
| exit 137 names the signal, not the sender; `AgentExitAttribution` fuses "reaper / OOM / sweep / manual" into one string | `spawner.rs:1440` | container-runtime, cgroup-memory |
| daemon log on **tmpfs `/tmp`** — RAM-backed, 10-day age-out, no rotation, truncated on restart → reaper attribution lines lost | `findmnt /tmp` = tmpfs | journald-coredump, container-runtime |
| **`auditd` is muzzled** (`-a never,task`) — a `kill(2)` rule is a no-op | proven empirically (rule added, real SIGKILL fired, **no SYSCALL record**) | kernel-tracing |
| no `sysstat` → **zero host CPU/mem/PSI time-series** for the window | `rpm -q sysstat` absent / not collecting | journald-coredump, kernel-tracing |

## §3 — Convergent recommendation (layered)

### Layer A — host observability, ALWAYS-ON (zero or low install)
- **A1 — `ftrace` SIGKILL attributor (PRIMARY).** An always-on ftrace
  instance on `signal:signal_generate` **filtered in-kernel to `sig==9`** plus
  `oom:mark_victim`. `kernel-tracing` proved it names the sender pid/comm of a
  userspace SIGKILL **including `podman kill` / crun `cgroup.kill`** (it would
  have named the reaper), and positively flags a kernel OOM. Overhead: the
  in-kernel `sig==9` filter drops ~21,800/s of JIT signal noise to **~1.5/s**.
  Zero install (built-in `/sys/kernel/tracing`); needs a small systemd unit +
  a drain-to-disk reader. **This is the single highest-value change** — it
  closes R1 for *every* future SIGKILL, internal or external.
- **A2 — install + enable `sysstat`** (`sar` @ 2 min, 28-day retention) — host
  CPU/mem/PSI history (closes R2). (Silverblue: `rpm-ostree install sysstat`
  + reboot, OR run the collector from a container/`/var` binary — see
  open item O1.)
- **A3 — move the daemon log off tmpfs `/tmp`** to `/var/log/agentry/` with
  logrotate (closes R5; preserves the reaper's own attribution lines).
- **A4 — journald drop-in:** `SystemMaxUse=8G`, **`MaxRetentionSec=2week`
  floor**, `LineMax=1M` (so the coder's tool-output JSON stops fragmenting into
  49+ `CONTAINER_PARTIAL_MESSAGE` pieces), and a per-coder `RateLimitBurst`
  waiver. Today journald runs on bare defaults with no retention floor.

### Layer B — agentry code: make kills self-attributing (spawner/reaper)
- **B1 — reaper write-before-kill marker.** Before `podman kill`, the reaper
  writes a Redis marker (`who=reaper`, `why=<predicate>`) so finalize
  attributes the death instead of guessing. `reaper_redis.rs`.
- **B2 — split `AgentExitAttribution::Signalled`** into typed variants
  (`Reaper` / `OomKilled{Cgroup|HostGlobal|SystemdOomd}` / `OtherExternal`).
  `spawner.rs:1440`. Consumes A1/the marker rather than re-emitting a fused
  string.
- **B3 — drop `--rm` for FAILED coders** so `.State.OOMKilled`/`ExitCode` and
  the cgroup survive inspection (verified reliable here: a real `--memory` OOM
  → `ExitCode=137 OOMKilled=true`). `spawner.rs:1045`. (Add a sweep so
  preserved-on-failure containers don't accumulate.)
- **B4 — `--memory` + `--memory-swap=memory` + `--oom-score-adj` as SECONDARY
  telemetry, WIDE ceiling, per-role.** See §4 — contested, resolved.

### Layer C — on-demand only (incident-armed, not steady-state)
- **C1 — `auditd` kill-syscall rule** — requires un-muzzling (`-D` the
  `never,task` base) **and raising `backlog_limit` from 64** (ops-security:
  too small — it will stall syscalls under the very pressure being probed).
  Host-wide, blind to `cgroup.kill`. Fallback to A1, not a replacement.
- **C2 — eBPF/bpftrace** — richer, but needs `rpm-ostree install` + reboot.
  Defer; A1 covers the need without it.

## §4 — Contested point, RESOLVED: the `--memory` limit (B4)

`cgroup-memory` + `ops-security` recommended a `--memory` limit so a memory
death becomes self-attributing (cgroup OOM → recorded event).
`container-runtime` cautioned this **arms a kill path that is currently
disarmed** and must not be sold as the primary fix.

**Resolution:** add `--memory` (+ `--memory-swap=memory`, `--oom-score-adj`)
as **secondary telemetry with a generous ceiling**, per-role
(`seed/roles/*.json` — coder ≠ rust-reviewer), justified because this is a
*shared desktop* (a 3.8 GB game + Steam + Brave; 46/62 GB in the user slice)
where a **future** death genuinely could be a global OOM. **The value is not
yet knowable** — all lenses agree a single ~350–600 MB idle sample is no basis.
**Prerequisite:** a PSI/`memory.peak` sampler across real briefs (pairs with
A1) to choose a ceiling that bounds-and-attributes without killing healthy
long-context sessions. Until then: a wide ceiling, not a tight quota.

## §5 — Secret guardrails (load-bearing — ops-security)

Coder containers carry **live `GITEA_TOKEN` + `CLAUDE_CODE_OAUTH_TOKEN` in
env** (`coder-claude-agentry-v1.json:58`, `spawner.rs:1123`) and run under
SELinux `label=disable`; the runner already streams full file contents to
journald stdout. Therefore, **rejected outright:**
- **No coredump for the coder class** (would capture envp with the tokens) —
  SIGKILL never dumps anyway, so this costs nothing. The coredump stanza
  (Layer A, optional) is for **non-token-bearing** crash classes only.
- **No `execve`/envp audit rule.**
- **No preserved-container or off-host journal export without token scrub.**
  B3's preserve-on-failure stays **on-host, root-readable only**.

## §6 — Reconciliation with the captain's draft (anti-anchoring payoff)

The council, discovering independently, **corrected the draft** on the points
that mattered:
- Draft **ruled out OOM with unsupported certainty**; council showed the OOM
  paths were *disarmed* (so absence-of-record proved nothing) **and** found the
  actual killer (reaper).
- Draft's **lean first step "auditd `kill(2)` audit" was refuted** — auditd is
  muzzled here (proven); the correct primary is A1 (`ftrace sig==9`).
- Draft **did not name the killer**; council proved it (reaper `podman kill`).
- Draft's `--memory` (M9) is **demoted** to secondary telemetry, not the fix.
- Council **added** what the draft missed: daemon-log-on-tmpfs (A3), the reaper
  write-before-kill marker (B1), typed attribution (B2), the concrete secret
  constraints (§5), and the orchestration bug (§7).

## §7 — Out-of-council-scope follow-up (→ captain/daemon domain)

The council answered "how to make the death attributable." It also surfaced
the **real defect underneath**: *why does the reaper `podman kill` a live,
under-budget coder 5–8 min into its run?* The reaper targets
`label=agentry.brief=<id>`; the c2a brief was re-dispatched v1→v2→v3. Whether
re-dispatch / a premature terminal verdict causes the reaper to reap the
running coder is an **orchestration** question (`reaper_redis.rs` trigger +
the FSM/projector terminal-state interaction), not a Linux-host one. This is
the next thread to pull — the observability above (A1 + B1/B2) is precisely
what makes it diagnosable.

## §8 — Open items

- **O1.** Silverblue `sysstat` install path: layered `rpm-ostree` (+reboot) vs
  a `/var`-resident collector vs a sidecar container. (ops-security /
  journald-coredump to advise.)
- **O2.** A1 drain-to-disk reader: systemd unit shape + log rotation + bounded
  on-disk footprint.
- **O3.** B4 ceiling value: blocked on the PSI/peak sampler across real briefs.
