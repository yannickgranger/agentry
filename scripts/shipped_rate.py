#!/usr/bin/env python3
"""Rolling shipped-rate of REAL work briefs — agentry's "is this a future?" gauge.

Excludes the `brf_idx_*` intent-indexer briefs (automated bookkeeping that ships
~99% and inflates the headline). Walks every `agentry:brief:*:state` record,
keeps the terminal work briefs (shipped / failed), orders them chronologically
by their terminal timestamp, and reports a TRAILING-WINDOW rolling success rate
so the short-term trend is visible — the cumulative all-time rate hides whether
recent changes are working.

Target: the rolling rate sustained above 50%.

Usage:
    scripts/shipped_rate.py [WINDOW] [--csv]

    WINDOW   trailing window size (default 10)
    --csv    emit the series as CSV (idx,timestamp,brief,verdict,rolling_pct)

Connection (env-injected, defaults to the canonical local dev instance):
    AGENTRY_REDIS_PORT            default 6380
    AGENTRY_REDIS_PASSWORD_FILE   default ~/.config/agentry/redis.password
"""
import json
import os
import subprocess
import sys
from datetime import datetime

PORT = os.environ.get("AGENTRY_REDIS_PORT", "6380")
PW_FILE = os.environ.get(
    "AGENTRY_REDIS_PASSWORD_FILE",
    os.path.expanduser("~/.config/agentry/redis.password"),
)
EXCLUDE_PREFIX = "agentry:brief:brf_idx_"  # automated indexer briefs
SPARK = "▁▂▃▄▅▆▇█"


def redis(*args):
    pw = open(PW_FILE).read().strip()
    return subprocess.run(
        ["redis-cli", "-p", PORT, "-a", pw, "--no-auth-warning", *args],
        capture_output=True, text=True,
    ).stdout


def parse_ts(s):
    # "2026-06-08T22:48:33.882697804Z" -> datetime (truncate ns to us)
    s = s.rstrip("Z")
    if "." in s:
        head, frac = s.split(".", 1)
        s = head + "." + frac[:6]
    try:
        return datetime.fromisoformat(s)
    except ValueError:
        return None


def short(key):
    return key.replace("agentry:brief:", "").replace(":state", "")


def collect():
    keys = [k for k in redis("KEYS", "agentry:brief:*:state").splitlines() if k.strip()]
    rows = []
    for k in keys:
        if k.startswith(EXCLUDE_PREFIX):
            continue
        try:
            d = json.loads(redis("GET", k))
            kind = d["state"]["kind"]
        except Exception:
            continue
        if kind not in ("shipped", "failed"):
            continue
        ts = parse_ts(d.get("at", ""))
        if ts is None:
            continue
        rows.append((ts, short(k), kind == "shipped"))
    rows.sort(key=lambda r: r[0])
    return rows


def main():
    args = [a for a in sys.argv[1:] if a != "--csv"]
    csv = "--csv" in sys.argv
    window = int(args[0]) if args else 10

    rows = collect()
    if not rows:
        print("no terminal work briefs found (is the daemon's redis at "
              f"127.0.0.1:{PORT}?)", file=sys.stderr)
        sys.exit(1)

    # trailing-window rolling rate at each point
    series = []  # (ts, brief, shipped, rolling_pct over trailing `window`)
    for i, (ts, brief, ok) in enumerate(rows):
        lo = max(0, i - window + 1)
        win = rows[lo : i + 1]
        pct = 100.0 * sum(1 for _, _, s in win if s) / len(win)
        series.append((ts, brief, ok, pct))

    if csv:
        print("idx,timestamp,brief,verdict,rolling_pct")
        for i, (ts, brief, ok, pct) in enumerate(series):
            print(f"{i},{ts.isoformat()},{brief},{'ship' if ok else 'fail'},{pct:.1f}")
        return

    cur = series[-1][3]
    total = len(rows)
    shipped = sum(1 for _, _, s in rows if s)

    print(f"\n  agentry rolling shipped-rate  (work briefs only — brf_idx_* excluded)")
    print(f"  {'─'*66}")
    print(f"  terminal work briefs: {total}   shipped: {shipped}   failed: {total-shipped}")
    print(f"  cumulative all-time : {100.0*shipped/total:.0f}%   (context only)")
    bar = ">= 50% TARGET MET ✓" if cur >= 50 else "below 50% target"
    print(f"  rolling (last {window:<2d})     : {cur:.0f}%   <-- short-term trend   [{bar}]")
    print(f"  {'─'*66}")

    # sparkline of the rolling series (downsample to <=64 cols)
    pts = [p for _, _, _, p in series]
    width = min(64, len(pts))
    step = len(pts) / width
    sampled = [pts[min(len(pts) - 1, int(j * step))] for j in range(width)]
    spark = "".join(SPARK[min(7, int(p / 100 * 8))] for p in sampled)
    print(f"  trend  {spark}")
    print(f"         {'^ oldest':<{max(8,width-7)}}newest ^")
    # 50% guide row: caret under points >=50
    guide = "".join("‾" if p >= 50 else " " for p in sampled)
    print(f"   >=50% {guide}")

    # recent points table
    print(f"\n  last {min(20,len(series))} briefs (chronological):")
    print(f"  {'date':<17} {'v':<2} {'roll%':>5}  brief")
    for ts, brief, ok, pct in series[-20:]:
        v = "✓" if ok else "✗"
        print(f"  {ts.strftime('%m-%d %H:%M:%S'):<17} {v:<2} {pct:>4.0f}%  {brief[:46]}")
    print()


if __name__ == "__main__":
    main()
