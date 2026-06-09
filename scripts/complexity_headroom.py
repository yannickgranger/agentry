#!/usr/bin/env python3
"""Pre-dispatch complexity-headroom gate — the structural prevention for the
"function already at the cognitive-complexity ceiling" failure class
(docs/rca/brf_work_raqsidecar_c_sidecar_spawn.md).

A brief that ADDS to a function already at/near the ra-query complexity ceiling
overflows the fence the moment the coder touches it — and no brief framing
fixes a *pre-existing* function's size. That cost two failed sidecar briefs
before anyone measured `dispatch` (14 of 15). This gate makes the ceiling
VISIBLE at FRAMING time: run it on the files a brief will touch; any function
in the decompose-first band must be decomposed (Captain-direct) BEFORE the
feature brief is dispatched.

Usage:
    scripts/complexity_headroom.py <file.rs> [<file.rs> ...]
    scripts/complexity_headroom.py --band N <file.rs>     # band = ceiling-N (default 2)

Exit 0 when every function has headroom; exit 1 when any function is within
`band` of the ceiling (so it can gate a pre-dispatch script or a frame-review).

CEILING and the `ra-query` binary mirror the reviewer's complexity fence.
"""
import json
import subprocess
import sys

CEILING = 15  # ra-query complexity fence: cognitive must be < CEILING


def complexity(path):
    out = subprocess.run(
        ["ra-query", "complexity", path], capture_output=True, text=True
    ).stdout
    try:
        return json.loads(out).get("functions", [])
    except Exception:
        return []


def main():
    args = sys.argv[1:]
    band = 2
    if args and args[0] == "--band":
        band, args = int(args[1]), args[2:]
    if not args:
        print(__doc__)
        sys.exit(2)
    floor = CEILING - band
    hot = []
    for path in args:
        for f in complexity(path):
            cog = f.get("cognitive", 0)
            if cog >= floor:
                hot.append((path, f["name"], f.get("line", 0), cog))
    if not hot:
        print(f"headroom OK — no function within {band} of the ceiling ({CEILING}) "
              f"in {len(args)} file(s).")
        return
    print(f"⛔ DECOMPOSE-FIRST: {len(hot)} function(s) within {band} of the "
          f"complexity ceiling ({CEILING}). A brief that adds to these WILL "
          f"overflow the fence — decompose them (Captain-direct) before dispatch:")
    for path, name, line, cog in sorted(hot, key=lambda h: -h[3]):
        gap = CEILING - cog
        print(f"  {cog:>2}/{CEILING}  (+{gap} headroom)  {name}  {path}:{line}")
    sys.exit(1)


if __name__ == "__main__":
    main()
