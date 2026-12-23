#!/usr/bin/env bash
# Points git at the versioned hooks in .githooks/ (pre-commit: fast checks, pre-push: all checks).
set -euo pipefail
cd "$(dirname "$0")/.."
git config core.hooksPath .githooks
chmod +x .githooks/*
echo "Git hooks installed from .githooks/"
