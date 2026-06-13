#!/usr/bin/env python3
"""Failure ledger — WHY briefs fail, persisted, correlated with the shipped-rate.

`shipped_rate.py` answers *how often* briefs ship. This answers *why the failures
fail*, so a fix can be aimed at the dominant class and its effect read off the
rate trend. Two tiers of motive:

  tier 1  terminal reason   — from `agentry:brief:<id>:state.reason`. Durable;
                              available for EVERY terminal brief, forever.
  tier 2  deep blocker      — the reviewer ReworkNeeded Blocker finding (category /
                              rule / tool / message). PRIMARY source is the durable
                              `agentry:brief:<id>:motive` key the daemon upserts at
                              data-availability time (#1970, `brief_state_stream.md
                              ## StateProjector`); the daemon-log scrape is the
                              FALLBACK for pre-#1970 briefs. The durable key makes
                              `class=unknown` structurally impossible for
                              daemon-verdicted failures that processed any findings.

Each terminal FAILED work brief becomes one durable record in the Redis hash
`agentry:failure_ledger` (state redis, append-only), classified into a
root-cause CLASS. Idempotent: a brief already recorded with a tier-2 blocker is
never downgraded. Repo holds the TOOL (this script); the DATA lives in redis
(per the no-history-in-repo rule), beside the brief state it derives from.

Usage:
    scripts/failure_ledger.py harvest        # scan + persist new failure records
    scripts/failure_ledger.py report [WIN]   # class breakdown + RCA coverage
    scripts/failure_ledger.py rca <brief>    # create docs/rca/<brief>.md + link records
    scripts/failure_ledger.py show <brief>   # one record, full detail

Connection (env-injected; defaults to canonical local dev):
    AGENTRY_REDIS_PORT            default 6380
    AGENTRY_REDIS_PASSWORD_FILE   default ~/.config/agentry/redis.password
    AGENTRY_DAEMON_LOG            default $XDG_STATE_HOME/agentry/orchestratord.log
"""
import json
import os
import re
import subprocess
import sys
from datetime import datetime

PORT = os.environ.get("AGENTRY_REDIS_PORT", "6380")
PW_FILE = os.environ.get(
    "AGENTRY_REDIS_PASSWORD_FILE", os.path.expanduser("~/.config/agentry/redis.password")
)
LOG = os.environ.get(
    "AGENTRY_DAEMON_LOG",
    os.path.join(
        os.environ.get("XDG_STATE_HOME", os.path.expanduser("~/.local/state")),
        "agentry", "orchestratord.log",
    ),
)
LEDGER = "agentry:failure_ledger"
EXCLUDE_PREFIX = "agentry:brief:brf_idx_"


def redis(*args):
    pw = open(PW_FILE).read().strip()
    return subprocess.run(
        ["redis-cli", "-p", PORT, "-a", pw, "--no-auth-warning", *args],
        capture_output=True, text=True,
    ).stdout


def parse_ts(s):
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


REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RCA_DIR = os.path.join(REPO, "docs", "rca")
_VER_RE = re.compile(r"_v\d+$")


def base_brief(brief_id):
    """Strip a trailing `_vN` so retries of one failure share one RCA."""
    return _VER_RE.sub("", brief_id)


def default_rca_path(brief_id):
    """Repo-relative RCA path if it exists, else '' (link it via `rca`)."""
    rel = os.path.join("docs", "rca", base_brief(brief_id) + ".md")
    return rel if os.path.exists(os.path.join(REPO, rel)) else ""


def rca_h1(rel_path):
    """The first H1 of an RCA IS the root cause (one line). '' if absent."""
    if not rel_path:
        return ""
    try:
        for line in open(os.path.join(REPO, rel_path)):
            if line.startswith("# "):
                return line[2:].strip()
    except OSError:
        pass
    return ""


# Root-cause CLASS. Priority: the DEEP blocker (tier-2, most precise) >
# the rejecting ROLE (a budget-exhausted loop is really "role X kept saying no",
# so the role is the signal, NOT the generic `budget_exhausted` kind) >
# the terminal reason kind. First match wins.
def classify(reason_kind, role, detail, blocker):
    h = f"{reason_kind} {detail} {blocker}".lower()
    # tier-2 blocker content (most precise — survives only if harvested in time)
    if "ssl certificate" in h or "class=ssl" in h or "git_ssl" in h:
        return "substrate-ssl"
    if "toolchain" in h or "glibc" in h or "cargo metadata" in h or "is not installed" in h:
        return "substrate-toolchain"
    if "ra_query_unavailable" in h or "ra-query unavailable" in h or "failed to load workspace" in h:
        return "substrate-raquery"
    if "complexity" in h and ("exceed" in h or "threshold" in h):
        return "complexity-fence"
    # rejecting role (recovers the real class from a budget-exhausted loop)
    if "reviewer-mechanical" in role:
        return "code-quality"          # compile / clippy / test — the mechanical gate
    if "reviewer-claude" in role:
        return "semantic-review"       # Claude-Max code review judgement
    if "ac-verifier" in role:
        return "ac-verification"
    if "behavior-anchor" in role:
        return "behavior-anchor"
    if "pr-rebaser" in role or "pr-rebaser" in h or "no upstream" in h:
        return "rebaser-noop"
    # terminal reason kind (coarsest)
    if reason_kind == "unexpected_exit":
        return "brief-too-big"
    if reason_kind == "precondition_unsatisfied" or "precondition" in h:
        return "malformed-brief"
    if reason_kind == "abort_requested" or "operator" in h:
        return "operator-abort"
    if reason_kind == "retry_exhausted":
        return "retry-exhausted"       # FSM retry counter exhausted (distinct from wall-clock)
    if reason_kind == "budget_exhausted" or "budget exhausted" in h:
        return "budget-wallclock"      # genuine wall-clock with no rejecting role
    return "unknown"


ROLE_RE = re.compile(r"([a-z0-9-]+-agentry) rework budget exhausted")
# Pull the FIRST blocker finding for this brief out of the (rotating) daemon log.
FINDING_RE = re.compile(
    r"role=(?P<role>[a-z-]+) verdict=ReworkNeeded \{ findings: \[ReviewFinding \{"
    r".*?severity: (?P<sev>\w+).*?(?:rule: (?P<rule>Some\(\"[^\"]+\"\)|None)).*?"
    r"category: \"(?P<cat>[^\"]*)\".*?message: \"(?P<msg>.*?)\", suggested_fix",
    re.DOTALL,
)


def motive_blocker(brief_id):
    """Tier-2 blocker from the durable `:motive` key (#1970) — the PRIMARY,
    race-free source, read before the daemon-log scrape. Returns the ledger
    blocker dict, or `{}` when the key is absent (a pre-#1970 brief, or a
    failure that processed no Blocker findings — attributable by its reason
    alone, not the `unknown` defect).

    The key holds `{findings: [ReviewFinding], cause, at}` (Blocker-only, per
    `redis_io::upsert_failure_motive`). Maps the deepest (last) finding's typed
    `origin` onto the same `{role, rule, category, message}` shape `classify`
    keys off for the log-scraped blocker."""
    raw = redis("GET", f"agentry:brief:{brief_id}:motive").strip()
    if not raw:
        return {}
    try:
        motive = json.loads(raw)
    except (ValueError, TypeError):
        return {}
    blockers = [f for f in motive.get("findings", []) if f.get("severity") == "blocker"]
    if not blockers:
        return {}
    f = blockers[-1]
    origin = f.get("origin") or {}
    if origin.get("kind") == "mechanical":
        role, rule = "reviewer-mechanical-agentry", origin.get("rule") or ""
    elif origin.get("kind") == "model":
        role, rule = origin.get("reviewer_agent_id") or "reviewer-claude-agentry", ""
    else:
        role, rule = "", ""
    return {
        "role": role,
        "rule": rule,
        "category": f.get("category", ""),
        "message": (f.get("message") or "")[:160].replace("\\n", " "),
        "cause": motive.get("cause") or "",
    }


def deep_blocker(brief_id):
    """Best-effort tier-2 blocker from the daemon log; '' if rotated away."""
    if not os.path.exists(LOG):
        return {}
    try:
        raw = subprocess.run(
            ["grep", "-a", f"brief={brief_id}}}", LOG],
            capture_output=True, text=True,
        ).stdout
    except Exception:
        return {}
    raw = re.sub(r"\x1b\[[0-9;]*m", "", raw)
    blockers = []
    for m in FINDING_RE.finditer(raw):
        if m.group("sev") != "Blocker":
            continue
        blockers.append({
            "role": m.group("role"),
            "rule": (m.group("rule") or "").replace('Some("', "").rstrip('")'),
            "category": m.group("cat"),
            "message": m.group("msg")[:160].replace("\\n", " "),
        })
    return blockers[-1] if blockers else {}


def collect_terminal():
    keys = [k for k in redis("KEYS", "agentry:brief:*:state").splitlines() if k.strip()]
    out = []
    for k in keys:
        if k.startswith(EXCLUDE_PREFIX):
            continue
        try:
            d = json.loads(redis("GET", k))
        except Exception:
            continue
        kind = d.get("state", {}).get("kind")
        if kind not in ("shipped", "failed"):
            continue
        out.append((short(k), kind, d))
    return out


def harvest():
    existing = {}
    raw = redis("HGETALL", LEDGER).splitlines()
    for i in range(0, len(raw) - 1, 2):
        try:
            existing[raw[i]] = json.loads(raw[i + 1])
        except Exception:
            pass
    new, enriched = 0, 0
    for brief_id, kind, d in collect_terminal():
        if kind != "failed":
            continue
        reason = d.get("state", {}).get("reason", {}) or {}
        rkind = reason.get("kind", "")
        detail = reason.get("message") or reason.get("detail") or ""
        prior = existing.get(brief_id)
        # idempotent: skip if already recorded WITH a tier-2 blocker
        if prior and prior.get("blocker"):
            continue
        blocker = motive_blocker(brief_id) or deep_blocker(brief_id)
        role = blocker.get("role") or (ROLE_RE.search(detail).group(1) if ROLE_RE.search(detail) else "")
        rca = (prior or {}).get("rca", "") or default_rca_path(brief_id)
        rec = {
            "brief": brief_id,
            "at": d.get("at", ""),
            "reason_kind": rkind,
            "role": role,
            "detail": detail[:200],
            "blocker": blocker,
            "klass": classify(rkind, role, detail, json.dumps(blocker)),
            # Pointer to a ≤200-word markdown RCA whose first H1 IS the root
            # cause. Written by the RC-B / 3-strikes discipline (CLAUDE.md
            # ## Brief failure-analysis discipline) via `failure_ledger.py rca`.
            "rca": rca,
        }
        redis("HSET", LEDGER, brief_id, json.dumps(rec))
        if prior:
            enriched += 1
        else:
            new += 1
    print(f"harvest: {new} new, {enriched} enriched; ledger now "
          f"{len(redis('HKEYS', LEDGER).splitlines())} failure records.")


def load_ledger():
    raw = redis("HGETALL", LEDGER).splitlines()
    recs = []
    for i in range(0, len(raw) - 1, 2):
        try:
            recs.append(json.loads(raw[i + 1]))
        except Exception:
            pass
    recs.sort(key=lambda r: parse_ts(r.get("at", "")) or datetime.min)
    return recs


def report(window):
    recs = load_ledger()
    if not recs:
        print("ledger empty — run `failure_ledger.py harvest` first.", file=sys.stderr)
        sys.exit(1)
    # class breakdown
    by_class = {}
    for r in recs:
        by_class.setdefault(r["klass"], []).append(r)
    total = len(recs)
    print(f"\n  agentry failure ledger — {total} failed work briefs, by root-cause class")
    print(f"  {'─'*68}")
    for klass, rs in sorted(by_class.items(), key=lambda kv: -len(kv[1])):
        bar = "█" * round(28 * len(rs) / total)
        last = parse_ts(rs[-1]["at"])
        print(f"  {klass:<20} {len(rs):>3} {len(rs)/total*100:>4.0f}%  {bar:<28} "
              f"last {last.strftime('%m-%d %H:%M') if last else '?'}")
    print(f"  {'─'*68}")
    # how many failures have a written RCA (the RC-B discipline coverage)
    with_rca = sum(1 for r in recs if rca_h1(r.get("rca", "")))
    print(f"  RCA coverage: {with_rca}/{total} failures have a root-cause doc "
          f"(docs/rca/). Missing ones owe an RC-B.")
    # recent failures: prefer the RCA's H1 (the root cause) over the raw motive
    print(f"\n  last {min(window, total)} failures (newest first):")
    for r in reversed(recs[-window:]):
        ts = parse_ts(r["at"])
        h1 = rca_h1(r.get("rca", ""))
        if h1:
            motive = f"root cause: {h1}"
        else:
            b = r.get("blocker") or {}
            raw = (f"{b.get('category','')}/{b.get('rule','')}: {b.get('message','')}"
                   if b else r.get("detail", "")[:90])
            motive = f"⚠ no RCA — {raw}" if raw.strip(" /:") else "⚠ no RCA (motive lost)"
        print(f"  {ts.strftime('%m-%d %H:%M') if ts else '?':<12} "
              f"{r['klass']:<18} {r['brief'][:38]:<38}")
        print(f"               └─ {motive[:110]}")
    print()


RCA_STUB = """\
# {root_cause_one_line}

<!-- RC-B root-cause analysis. ≤200 words. The H1 above IS the root cause.
     Linked from the failure ledger (`agentry:failure_ledger`). Written per
     CLAUDE.md ## Brief failure-analysis discipline. -->

**Briefs:** {briefs}
**Class:** {klass}

## Proof

## Structural truth

## Fix

## Prevention
"""


def cmd_rca(brief_prefix):
    """Ensure docs/rca/<base>.md exists and link every matching ledger record."""
    base = base_brief(brief_prefix)
    rel = os.path.join("docs", "rca", base + ".md")
    abs = os.path.join(REPO, rel)
    recs = load_ledger()
    matches = [r for r in recs if r["brief"].startswith(base)]
    if not matches:
        print(f"no ledger records match '{base}' — run harvest first.", file=sys.stderr)
        sys.exit(1)
    if not os.path.exists(abs):
        os.makedirs(RCA_DIR, exist_ok=True)
        klass = matches[-1].get("klass", "unknown")
        briefs = ", ".join(sorted({r["brief"] for r in matches}))
        open(abs, "w").write(RCA_STUB.format(
            root_cause_one_line="ROOT CAUSE — replace this H1 with the one-line cause",
            briefs=briefs, klass=klass))
        print(f"created stub {rel} — write the ≤200-word RCA (H1 = root cause).")
    for r in matches:
        r["rca"] = rel
        redis("HSET", LEDGER, r["brief"], json.dumps(r))
    print(f"linked {len(matches)} ledger record(s) → {rel}")


def show(brief):
    rec = redis("HGET", LEDGER, brief).strip()
    if not rec:
        print(f"no ledger record for {brief}", file=sys.stderr)
        sys.exit(1)
    print(json.dumps(json.loads(rec), indent=2))


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "report"
    if cmd == "harvest":
        harvest()
    elif cmd == "report":
        report(int(sys.argv[2]) if len(sys.argv) > 2 else 15)
    elif cmd == "rca":
        cmd_rca(sys.argv[2])
    elif cmd == "show":
        show(sys.argv[2])
    else:
        print(__doc__)
        sys.exit(2)


if __name__ == "__main__":
    main()
