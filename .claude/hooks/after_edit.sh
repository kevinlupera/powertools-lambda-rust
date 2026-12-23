#!/usr/bin/env bash
# PostToolUse hook: after an agent edits a Rust file, format it and type-check the workspace.
# Compile errors are sent back to the agent right away (exit code 2).
set -uo pipefail
ROOT="${CLAUDE_PROJECT_DIR:-$(pwd)}"
FILE="$(python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("tool_input",{}).get("file_path",""))')"
case "$FILE" in
  *.rs) ;;
  *) exit 0 ;;
esac
cd "$ROOT"
rustfmt --edition 2024 "$FILE" 2>/dev/null || true
if ! OUT="$(cargo check --workspace --all-targets --all-features --message-format short --quiet 2>&1)"; then
  echo "cargo check failed after editing $FILE:" >&2
  echo "$OUT" | tail -40 >&2
  exit 2
fi
exit 0
