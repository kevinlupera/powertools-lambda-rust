#!/usr/bin/env bash
# Every deterministic check, in order from fastest to slowest. A change is done when this passes.
#
# Usage: scripts/check.sh          full run (what CI runs)
#        scripts/check.sh --fast   format, lints and tests only (used by hooks while editing)
set -euo pipefail
cd "$(dirname "$0")/.."

MODE="${1:-full}"
step() { printf '\n==> %s\n' "$1"; }

step "Format"
cargo fmt --all -- --check

step "Clippy (pedantic + restriction lints, warnings are errors)"
cargo clippy --workspace --all-targets --all-features --quiet -- -D warnings

step "Tests (unit, snapshots, properties, doctests)"
cargo test --workspace --all-features --quiet

if [ "$MODE" = "--fast" ]; then
  printf '\nFast checks passed.\n'
  exit 0
fi

step "Builds with no default features"
cargo check -p powertools-lambda --no-default-features --quiet

step "Docs (warnings are errors)"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --quiet

step "Guardrail hooks still block what they must"
python3 -I scripts/test_guardrails.py >/dev/null

step "Shop SAM template uses the same feature flags as config/features.json"
python3 -I scripts/check_shop_template.py >/dev/null

step "End to end: every example against a fake Lambda Runtime API, plus log and EMF contract"
for events in examples/*/events.json; do
  example="$(basename "$(dirname "$events")")"
  bash scripts/run-example.sh "$example" >/dev/null
done

if rustup toolchain list 2>/dev/null | grep -q '^1\.94'; then
  step "MSRV 1.94 (library and example)"
  cargo +1.94 check --workspace --quiet
else
  step "MSRV skipped: install with 'rustup toolchain install 1.94 --profile minimal'"
fi

if command -v cargo-deny >/dev/null; then
  step "Dependencies: licenses and advisories"
  cargo deny check --hide-inclusion-graph
else
  step "cargo-deny skipped: install with 'cargo install cargo-deny' (CI always runs it)"
fi

printf '\nAll checks passed.\n'
