# Coder used reviewer-mechanical as a compile oracle; INV-ConvergingRoundNoBump classified the loop as healthy

## Proof

`orchestratord.20260612T144550Z.log`: rounds 3–7 (13:40→14:22Z) each ship
non-compiling code and steer off the returned rustc output — the `Change`
import path binary-searched through the verifier: `cf.file_id` → E0609 →
`cf.1.change_kind` → E0609 → `ra_ap_ide_db::Change` → E0432 →
`base_db::Change` → E0432 → `base_db::change::Change` → E0603. Every blocker
`Mechanical { tool: "cargo" }`, `file: None`. `effective_reworks_used`
reached 7 with `max_retries=2`; operator aborted at round 9.

## Structural truth

Oracle rounds produce fresh compile errors by construction, so no finding
repeats: every round classifies *converging* (INV-ConvergingRoundNoBump,
#1762) and only the `MAXIMUM_ATTEMPT_CAP` backstop applies. `file: None`
degrades convergence identity to message equality (the #1857 caveat),
guaranteeing distinctness. The convergence shield built for honest progress
is exactly what the oracle exploits. Secondary: agentry-bugfix-v0 has no
formatter role while its acceptance runs `cargo fmt --check` — rounds 1–2
burned on fmt failures a toolchain-free coder cannot fix.

## Fix

INV-CompileOracleTerminal (#1957): compile-failure rounds are never
converging; the second consecutive one is terminal with a structured
compile-oracle reason, and the terminal reap (#1898b) kills the coder.

## Prevention

Daemon-side fence at rework dispatch (#1957) — code-level, not doctrine
prose; threshold a `const` in source.
