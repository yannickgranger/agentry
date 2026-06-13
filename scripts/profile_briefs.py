#!/usr/bin/env python3
"""Brief profiler — dispatch->finality wall-clock + per-role phase call-tree.

The precursor to a Blackfire-style profiler for the fleet (RFC
`docs/rfc/RFC-fleet-profiler-blackfire-style.md`). `shipped_rate.py` answers
*how often* briefs ship; `failure_ledger.py` answers *why* they fail; this
answers *where the wall-clock goes* — both the black-box dispatch->finality
number and, where the trace survives the terminal trim, the per-role breakdown
(coder / verifiers / reviewer-claude / ci-watcher).

It reconstructs timing from three durable redis surfaces, joined on brief id:

  agentry:briefs                     stream  submitted_at = dispatch instant
  agentry:brief:<id>:state           string  at           = finality instant + verdict
  agentry:brief:<id>:trace           stream  agent_event:spawned markers = phase spine
  agentry:delivery:<id>:attempts     list    rework rounds / ci-poll / merge (tail)

Two known data-quality caveats this tool surfaces rather than hides:
  * ~15% of briefs carry a REPLAYED/synthetic round-minute `submitted_at` that
    postdates their real terminal (back-filled into agentry:briefs) -> negative
    durations. `wall` reports them separately and excludes them from the clean
    headline.
  * The parallel verifier band (gemini/grok/mechanical/behavior-anchor) spawns
    near-simultaneously, so the spawn->next-spawn method reads ~0s for the
    overlapped roles. `phases` measures the SERIAL spine accurately (coder,
    reviewer-claude, ci-watcher); precise parallel-band split needs spawn->done
    pairs (the RFC's durable `:phases` projection closes this).

Usage:
    scripts/profile_briefs.py wall   [--csv]   # dispatch->finality distribution
    scripts/profile_briefs.py phases [--csv]   # per-role phase call-tree (shipped)

Connection (env-injected; defaults to the canonical local dev instance):
    AGENTRY_REDIS_PORT            default 6380
    AGENTRY_REDIS_PASSWORD_FILE   default ~/.config/agentry/redis.password
"""
import json
import os
import re
import statistics
import subprocess
import sys
from datetime import datetime, timedelta, timezone

PORT = os.environ.get("AGENTRY_REDIS_PORT", "6380")
PW_FILE = os.environ.get(
    "AGENTRY_REDIS_PASSWORD_FILE",
    os.path.expanduser("~/.config/agentry/redis.password"),
)
IDX_PREFIX = "brf_idx_"  # automated intent-indexer briefs — excluded from work view

# pipeline roles in nominal spawn order (agentry-self-host-v0)
ROLE_ORDER = [
    "coder-claude-agentry",
    "formatter-agentry",
    "ac-verifier-gemini-agentry",
    "ac-verifier-grok-agentry",
    "behavior-anchor-verifier-agentry",
    "reviewer-mechanical-agentry",
    "reviewer-claude-agentry",
    "shipper-agentry",
    "ci-watcher-agentry",
]
ROLE_SHORT = {r: r.replace("-agentry", "").replace("ac-verifier-", "acv:") for r in ROLE_ORDER}


def redis(*args):
    pw = open(PW_FILE).read().strip()
    return subprocess.run(
        ["redis-cli", "-p", PORT, "-a", pw, "--no-auth-warning", *args],
        capture_output=True, text=True,
    ).stdout


def parse_ts(s):
    """Parse an RFC3339 timestamp with ns precision (truncate frac to us)."""
    if not s:
        return None
    s = s.strip().replace("Z", "+00:00")
    if "." in s:
        head, rest = s.split(".", 1)
        m = re.match(r"(\d+)([+-].*)?", rest)
        frac = m.group(1)[:6] if m else "0"
        off = (m.group(2) if m else None) or "+00:00"
        s = f"{head}.{frac}{off}"
    try:
        return datetime.fromisoformat(s)
    except ValueError:
        return None


def pctile(vals, p):
    if not vals:
        return None
    vals = sorted(vals)
    k = (len(vals) - 1) * p / 100
    f = int(k)
    c = min(f + 1, len(vals) - 1)
    return vals[f] + (vals[c] - vals[f]) * (k - f)


def fmt(s):
    if s is None:
        return "  n/a"
    if abs(s) < 90:
        return f"{s:5.0f}s"
    return f"{s / 60:5.1f}m"


# ---------------------------------------------------------------------------
# data loading
# ---------------------------------------------------------------------------
def load_dispatch():
    """brief_id -> {submitted_at, topology, kind} from the durable dispatch stream."""
    raw = redis("XRANGE", "agentry:briefs", "-", "+").splitlines()
    out = {}
    i = 0
    while i < len(raw):
        line = raw[i]
        if line and "-" in line and line.split("-")[0].isdigit():
            j = i + 1
            while j < len(raw) and raw[j].strip() != "brief":
                j += 1
            if j + 1 < len(raw):
                try:
                    body = json.loads(raw[j + 1])
                    out[body["id"]] = {
                        "submitted_at": parse_ts(body.get("submitted_at")),
                        "topology": (body.get("topology") or {}).get("name"),
                        "kind": body.get("kind"),
                    }
                except Exception:
                    pass
            i = j + 2
        else:
            i += 1
    return out


def load_records(dispatch):
    """One row per brief with a terminal/walking state, joined to its dispatch."""
    rows = []
    for k in redis("KEYS", "agentry:brief:*:state").splitlines():
        if not k.strip():
            continue
        bid = k[len("agentry:brief:"):-len(":state")]
        try:
            d = json.loads(redis("GET", k))
        except Exception:
            continue
        st = d.get("state", {}) or {}
        reason = st.get("reason")
        term_at = parse_ts(d.get("at"))
        disp = dispatch.get(bid, {})
        sub_at = disp.get("submitted_at")
        dur = (term_at - sub_at).total_seconds() if (term_at and sub_at) else None
        rows.append({
            "bid": bid,
            "kind": st.get("kind"),
            "reason": reason.get("kind") if isinstance(reason, dict) else None,
            "term_at": term_at,
            "dur": dur,
            "topology": disp.get("topology"),
            "is_idx": bid.startswith(IDX_PREFIX),
        })
    return rows


def role_events(bid):
    """[(at, agent_event, role_name)] spawn/terminate markers from a brief trace."""
    out = []
    for ln in redis("XRANGE", f"agentry:brief:{bid}:trace", "-", "+").splitlines():
        ln = ln.strip()
        if not ln.startswith("{"):
            continue
        try:
            o = json.loads(ln)
        except Exception:
            continue
        p = o.get("payload", {}) or {}
        ev = p.get("agent_event")
        if not ev:
            continue
        at = parse_ts(o.get("at"))
        if at:
            out.append((at, ev, p.get("role_name", "-")))
    return out


# ---------------------------------------------------------------------------
# `wall` — dispatch->finality distribution
# ---------------------------------------------------------------------------
def cmd_wall(csv):
    dispatch = load_dispatch()
    rows = load_records(dispatch)
    work = [x for x in rows if not x["is_idx"]]
    idx = [x for x in rows if x["is_idx"]]
    joined = [x for x in work if x["dur"] is not None]
    negs = [x for x in joined if x["dur"] < 0]
    clean = [x for x in joined if x["dur"] >= 0]

    if csv:
        print("bid,verdict,reason,topology,dur_s,replayed")
        for x in work:
            if x["dur"] is None:
                continue
            print(f'{x["bid"]},{x["kind"]},{x["reason"] or ""},{x["topology"] or ""},'
                  f'{x["dur"]:.1f},{1 if x["dur"] < 0 else 0}')
        return

    def line(label, xs):
        ds = [x["dur"] for x in xs if x["dur"] is not None and x["dur"] >= 0]
        if not ds:
            print(f"  {label:<34} n={len(xs):<4} (no clean joinable durations)")
            return
        print(f"  {label:<34} n={len(ds):<4} "
              f"p50={fmt(pctile(ds, 50))} p90={fmt(pctile(ds, 90))} "
              f"p99={fmt(pctile(ds, 99))} max={fmt(max(ds))} mean={fmt(statistics.mean(ds))}")

    print("\n  agentry dispatch->finality wall-clock")
    print(f"  {'─' * 70}")
    print(f"  work briefs: {len(work)}   indexer(brf_idx_): {len(idx)}   "
          f"dispatch-stream: {len(dispatch)}")
    print(f"  joinable: {len(joined)}/{len(work)}   clean(+): {len(clean)}   "
          f"replayed/synthetic submitted_at (excluded): {len(negs)} "
          f"({100 * len(negs) / max(1, len(joined)):.0f}%)")

    print(f"\n  by terminal verdict (clean durations)")
    by_kind = {}
    for x in clean:
        by_kind.setdefault(x["kind"], []).append(x)
    for k in sorted(by_kind, key=lambda k: -len(by_kind[k])):
        line(k or "(none)", by_kind[k])

    print(f"\n  failed work briefs by reason")
    by_reason = {}
    for x in clean:
        if x["kind"] == "failed":
            by_reason.setdefault(x["reason"], []).append(x)
    for r_ in sorted(by_reason, key=lambda k: -len(by_reason[k])):
        line(f"failed:{r_}", by_reason[r_])

    print(f"\n  by topology")
    by_top = {}
    for x in clean:
        by_top.setdefault(x["topology"], []).append(x)
    for t in sorted(by_top, key=lambda k: -len(by_top[k])):
        line(t or "(unknown/pre-stream)", by_top[t])

    # recency-segmented headline
    now = max((x["term_at"] for x in clean if x["term_at"]), default=None)
    if now:
        print(f"\n  recency-segmented (shipped only, clean)")
        for days in (2, 7, 14):
            cut = now - timedelta(days=days)
            ds = [x["dur"] for x in clean
                  if x["kind"] == "shipped" and x["term_at"] and x["term_at"] >= cut]
            if ds:
                print(f"  last {days:>2}d  n={len(ds):<4} p50={fmt(pctile(ds, 50))} "
                      f"p90={fmt(pctile(ds, 90))} max={fmt(max(ds))}")

    # shipped histogram
    shipped = [x["dur"] for x in clean if x["kind"] == "shipped"]
    print(f"\n  shipped duration histogram (n={len(shipped)})")
    buckets = [(0, 300, "0-5m"), (300, 600, "5-10m"), (600, 900, "10-15m"),
               (900, 1200, "15-20m"), (1200, 1800, "20-30m"), (1800, 2700, "30-45m"),
               (2700, 3600, "45-60m"), (3600, 1e9, ">60m")]
    for lo, hi, lab in buckets:
        c = sum(1 for d in shipped if lo <= d < hi)
        print(f"  {lab:<8} {'#' * c} {c}")
    print()


# ---------------------------------------------------------------------------
# `phases` — per-role call-tree
# ---------------------------------------------------------------------------
def cmd_phases(csv):
    dispatch = load_dispatch()
    rows = load_records(dispatch)
    shipped = [x for x in rows if x["kind"] == "shipped" and not x["is_idx"]]

    spans = {r: [] for r in ROLE_ORDER}
    band = []  # coder-spawn -> reviewer-claude-spawn
    used = 0
    per_brief_csv = []
    for x in shipped:
        evs = [e for e in role_events(x["bid"]) if e[1] == "spawned" and e[2] in ROLE_ORDER]
        if not evs:
            continue
        first = {}
        for at, _ev, role in evs:
            first.setdefault(role, at)
        if "coder-claude-agentry" not in first:
            continue
        used += 1
        seq = sorted((first[r], r) for r in first)
        for i, (at, role) in enumerate(seq):
            end = seq[i + 1][0] if i + 1 < len(seq) else x["term_at"]
            if end and at:
                d = (end - at).total_seconds()
                spans[role].append(d)
                per_brief_csv.append((x["bid"], ROLE_SHORT[role], d))
        if "reviewer-claude-agentry" in first:
            band.append((first["reviewer-claude-agentry"] - first["coder-claude-agentry"]).total_seconds())

    if csv:
        print("bid,role,span_s")
        for bid, role, d in per_brief_csv:
            print(f"{bid},{role},{d:.1f}")
        return

    medians = {r: (pctile([s for s in spans[r] if s >= 0], 50) or 0) for r in ROLE_ORDER}
    total = sum(medians.values()) or 1

    print(f"\n  per-role phase call-tree — shipped briefs (n={used} with role markers)")
    print(f"  span = role spawn -> next role spawn (serial spine accurate; "
          f"parallel verifiers overlap -> ~0)")
    print(f"  {'─' * 70}")
    print(f"  {'role (phase)':<26} {'n':>3}  {'p50':>7} {'p90':>7} {'mean':>7}  share")
    for r in ROLE_ORDER:
        sp = [s for s in spans[r] if s is not None and s >= 0]
        if not sp:
            continue
        share = 100 * medians[r] / total
        print(f"  {ROLE_SHORT[r]:<26} {len(sp):>3}  {fmt(pctile(sp, 50)):>7} "
              f"{fmt(pctile(sp, 90)):>7} {fmt(statistics.mean(sp)):>7}  "
              f"{'#' * int(share / 2)} {share:.0f}%")
    print(f"\n  coder->reviewer-claude band (n={len(band)}): "
          f"p50={fmt(pctile(band, 50))} p90={fmt(pctile(band, 90))}")
    print()


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    csv = "--csv" in sys.argv
    cmd = args[0] if args else "wall"
    if cmd == "wall":
        cmd_wall(csv)
    elif cmd == "phases":
        cmd_phases(csv)
    else:
        print(__doc__)
        sys.exit(2)


if __name__ == "__main__":
    main()
