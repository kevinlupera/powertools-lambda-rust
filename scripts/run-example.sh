#!/usr/bin/env bash
# Runs an example function end to end against a fake Lambda Runtime API, with no AWS account.
# Prints the function's log lines (stdout), the responses it returned and, when the function
# uses the tracer, the X-Ray subsegments a fake X-Ray daemon received.
#
# Usage: scripts/run-example.sh [example] [events.json]
#   example      defaults to hello-logger
#   events.json  defaults to examples/<example>/events.json
set -euo pipefail
cd "$(dirname "$0")/.."

EXAMPLE="${1:-hello-logger}"
EVENTS="${2:-examples/$EXAMPLE/events.json}"
PORT="${PORT:-9009}"
XRAY_PORT="${XRAY_PORT:-2999}"
WORK="$(mktemp -d)"
trap 'kill "${SERVER_PID:-}" "${DAEMON_PID:-}" 2>/dev/null || true; rm -rf "$WORK"' EXIT

cargo build --quiet -p "$EXAMPLE"
python3 -I scripts/mock_runtime_api.py "$PORT" "$EVENTS" 2>"$WORK/responses.log" &
SERVER_PID=$!
python3 -I scripts/mock_xray_daemon.py "$XRAY_PORT" "$WORK/xray.jsonl" &
DAEMON_PID=$!
sleep 1

COUNT="$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))))' "$EVENTS")"
AWS_LAMBDA_RUNTIME_API="127.0.0.1:$PORT" \
AWS_LAMBDA_FUNCTION_NAME="$EXAMPLE" \
AWS_LAMBDA_FUNCTION_MEMORY_SIZE=128 \
AWS_LAMBDA_FUNCTION_VERSION='$LATEST' \
POWERTOOLS_SERVICE_NAME="${POWERTOOLS_SERVICE_NAME:-example}" \
POWERTOOLS_METRICS_NAMESPACE="${POWERTOOLS_METRICS_NAMESPACE:-Examples}" \
AWS_XRAY_DAEMON_ADDRESS="127.0.0.1:$XRAY_PORT" \
timeout "$((COUNT + 3))" "./target/debug/$EXAMPLE" >"$WORK/logs.jsonl" 2>"$WORK/stderr.log" || true

echo "== Logs (stdout)"
cat "$WORK/logs.jsonl"
echo "== Responses"
cat "$WORK/responses.log"
if [ -s "$WORK/stderr.log" ]; then
  echo "== Function stderr"
  cat "$WORK/stderr.log"
fi

RESPONSES="$(grep -c '' "$WORK/responses.log" || true)"
if [ "$RESPONSES" -ne "$COUNT" ]; then
  echo "Expected $COUNT responses, got $RESPONSES" >&2
  exit 1
fi
if grep -q '^ERROR' "$WORK/responses.log"; then
  echo "The function returned an error" >&2
  exit 1
fi
python3 -I scripts/verify_log_contract.py "$WORK/logs.jsonl"
sleep 0.2
if [ -s "$WORK/xray.jsonl" ]; then
  echo "== X-Ray subsegments"
  python3 -I -c 'import json,sys; [print(json.loads(l).split("\n",1)[1]) for l in open(sys.argv[1])]' "$WORK/xray.jsonl"
  python3 -I scripts/verify_xray_contract.py "$WORK/xray.jsonl"
fi
