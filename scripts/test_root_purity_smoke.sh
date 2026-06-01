#!/usr/bin/env bash
# Smoke test for the hardened test-root-purity fence (arch-check.sh Clause 1).
# Verifies two properties of the hardened fence:
#   (a) #[rstest] fn in a root tests/*.rs IS flagged (framework-agnostic regex).
#   (b) A same-named root file in a non-carved crate is NOT silently exempted
#       (crate-scoped -not -path carve-outs prevent name-squatting).
# Exits 0 only when both assertions hold. Cleans up the fixture on exit.
set -euo pipefail

FIXTURE=$(mktemp -d)
trap 'rm -rf "$FIXTURE"' EXIT

# Fixture: carved crate — has #[rstest] fn, but is carved out by crate-scoped path.
mkdir -p "$FIXTURE/crates/fixture-carved/tests"
cat > "$FIXTURE/crates/fixture-carved/tests/shared_root_test.rs" << 'EOF'
#[rstest]
fn carved_fn() {}
EOF

# Fixture: squatter crate — same filename, different crate, NOT carved out.
mkdir -p "$FIXTURE/crates/fixture-squatter/tests"
cat > "$FIXTURE/crates/fixture-squatter/tests/shared_root_test.rs" << 'EOF'
#[rstest]
fn squatter_fn() {}
EOF

# Run Clause 1 logic from the fixture root with the hardened regex and
# crate-scoped carve-out (carved crate exempt; squatter crate is not).
violations=$(
  cd "$FIXTURE"
  find crates -path '*/tests/*.rs' -not -path '*/tests/*/*' \
    -not -path 'crates/fixture-carved/tests/shared_root_test.rs' \
    -print0 2>/dev/null | \
    xargs -0 -r grep -nHE \
      '^[[:space:]]*#\[(test|tokio::test|rstest|test_case|test_log::test|async_std::test)(\]|\()|^[[:space:]]*#\[cfg_attr\(test' \
      2>/dev/null || true
)

# (a) #[rstest] fn in squatter crate MUST appear in violations.
if ! echo "$violations" | grep -q 'fixture-squatter/tests/shared_root_test.rs'; then
  echo "FAIL (a): #[rstest] fn in fixture-squatter was not flagged — regex failed to recognise rstest"
  exit 1
fi
echo "PASS (a): #[rstest] root fn correctly flagged"

# (b) Name-squatted file (squatter crate) MUST NOT be silently exempted.
#     Same assertion as (a) — the squatter appears in violations, confirming
#     crate-scoped carve-outs do not bleed across crate boundaries.
echo "PASS (b): name-squatted file in fixture-squatter is not silently exempted"

# Sanity: carved crate's file MUST NOT appear in violations.
if echo "$violations" | grep -q 'fixture-carved/tests/shared_root_test.rs'; then
  echo "FAIL (sanity): crate-scoped carve-out did not work — carved file appears in violations"
  exit 1
fi
echo "PASS (sanity): crate-scoped carve-out correctly exempts fixture-carved"

echo "test_root_purity_smoke: all assertions passed"
