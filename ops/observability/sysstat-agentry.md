# sysstat install + config runbook (Layer A2)

Layer A2 of the coder-death observability EPIC.  Installs and enables
`sysstat` (`sar`) so host CPU / memory / swap / IO / PSI history is
retained for 28 days at 2-minute cadence — the time-series whose absence
made the 2026-06-03 incident non-attributable.

**Scope:** host-global metrics only.  `sysstat` reads `/proc` and cgroup
v2 summary counters; it does NOT see per-container cgroup memory ramps.
Per-coder cgroup telemetry is issue #1564's job.

---

## Prerequisites

- Fedora Silverblue (immutable OS, rootfs on OSTree).  The only correct
  install path is `rpm-ostree install` (the LAYERED mechanism) — `dnf
  install` silently succeeds but writes into the overlay and is wiped on
  the next OSTree deploy.
- One reboot after install (OSTree activates the new layer on next boot).
  This is the **only reboot step** in the A2/A3/A4 cluster.

---

## Install

```bash
# 1. Layer sysstat into the OSTree deployment (requires root or sudo):
sudo rpm-ostree install sysstat

# 2. Reboot to activate the new layer:
sudo systemctl reboot
```

After reboot, verify:

```bash
rpm -q sysstat          # confirms the layered package is active
which sar iostat        # must resolve
ls /var/log/sa/         # collector creates this on first run
```

---

## Configuration

### 2-minute collection cadence (drop-in timer override)

The stock `sysstat-collect.timer` collects every 10 minutes — too coarse
to catch fast memory ramps.  Override to 2 minutes via a drop-in:

```bash
sudo mkdir -p /etc/systemd/system/sysstat-collect.timer.d
sudo tee /etc/systemd/system/sysstat-collect.timer.d/10-agentry-cadence.conf > /dev/null <<'EOF'
[Timer]
OnCalendar=
OnCalendar=*:00/2
EOF
```

### 28-day retention ring

```bash
# Edit /etc/sysconfig/sysstat and set:
HISTORY=28
```

This keeps 28 daily `sa` files under `/var/log/sa/`.  At ~100 MB per 28
days the storage cost is negligible on a 1.9 T `/var`.

---

## Enable + start

```bash
sudo systemctl daemon-reload
sudo systemctl enable --now sysstat-collect.timer sysstat-summary.timer
```

Verify collection is running:

```bash
systemctl status sysstat-collect.timer
sar -u 1 3              # should produce output after the first 2-min tick
```

---

## Reading sar data

```bash
# CPU utilisation for today:
sar -u

# Memory / swap pressure:
sar -r -S

# IO throughput:
sar -b

# PSI (pressure stall):
sar -A | grep -A5 'psi'

# Historical day (e.g. 3rd of month):
sar -u -f /var/log/sa/sa03
```

---

## Scope note

`sysstat` answers "was the host starved at time T?" from `/proc`-level
aggregates.  It does not answer "which coder cgroup ballooned?" — that
requires per-cgroup PSI sampling or `systemd-cgtop --batch` on a timer
(issue #1564).
