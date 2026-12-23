#!/usr/bin/env bash
# Stop hook: the agent cannot finish while the fast checks fail (format, lints, tests).
# After 3 blocked attempts in one session it may stop, but must report the failure to the human.
set -uo pipefail
ROOT="${CLAUDE_PROJECT_DIR:-$(pwd)}"
cd "$ROOT"
SESSION="$(python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("session_id","default"))' 2>/dev/null || echo default)"
COUNTER="${TMPDIR:-/tmp}/powertools-stop-${SESSION//[^A-Za-z0-9_-]/_}"

# Nothing changed: nothing to verify.
if git rev-parse --is-inside-work-tree >/dev/null 2>&1 && [ -z "$(git status --porcelain)" ]; then
  exit 0
fi

if OUT="$(bash scripts/check.sh --fast 2>&1)"; then
  rm -f "$COUNTER"
  exit 0
fi

TRIES=$(( $(cat "$COUNTER" 2>/dev/null || echo 0) + 1 ))
echo "$TRIES" >"$COUNTER"
if [ "$TRIES" -gt 3 ]; then
  rm -f "$COUNTER"
  echo "Checks still fail after 3 attempts. Tell the human exactly which check fails and why; do not claim the work is done." >&2
  exit 0
fi
echo "You can't finish yet: scripts/check.sh --fast fails (attempt $TRIES of 3). Fix the code, not the checks:" >&2
echo "$OUT" | tail -40 >&2
exit 2
