#!/usr/bin/env bash
# Checks every library crate with each of its features on its own, so a feature never depends
# on another one being turned on by accident. Needs cargo-hack (cargo install cargo-hack).
set -euo pipefail
cd "$(dirname "$0")/.."
packages=()
for crate in crates/*/; do
  packages+=(-p "$(basename "$crate")")
done
cargo hack check "${packages[@]}" --each-feature --no-dev-deps --quiet
