#!/usr/bin/env bash
# Packages every library crate as crates.io would receive it and builds each package from those
# files, so a missing file or a path-only dependency shows up before a release. Uploads nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
packages=()
for crate in crates/*/; do
  packages+=(-p "$(basename "$crate")")
done
cargo package "${packages[@]}" --quiet "$@"
