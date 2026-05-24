# Per-context audit-pass records

Each `<context>.toml` file in this directory records the last drift-audit-cadence pass for that context. A pass is written by the auditor role after completing a full audit cycle; the presence and freshness of the record are the machine-verifiable proof that the context is not stale.

## Schema

- `last-audited` (ISO date YYYY-MM-DD) — the date the audit pass completed
- `brief-id` (string) — the brief that produced this audit record
- `findings-summary` (multiline string) — human-readable summary of findings or "no findings"

## Example

```toml
last-audited = "2026-05-24"
brief-id = "brf_019e5920-478b-7521-a749-2a59a28fb809"
findings-summary = """
No drift findings. Dead deps (serde_yaml, reqwest) removed by boy-scout.
Phase 1a/1b/2 stanzas added to scripts/arch-check.sh.
"""
```

The staleness threshold (`AUDIT_STALENESS_MONTHS`) is defined in the captain Rust source (Slice B of #899).
