#!/usr/bin/env python3
"""Checks that log lines follow the Powertools JSON contract. Standard library only.

Usage: verify_log_contract.py <logs.jsonl>
Exits 1 and prints every violation if any line breaks the contract.
"""
import json
import re
import sys

CORE = ["level", "location", "message", "timestamp", "service"]
INVOCATION = {
    "cold_start": bool,
    "function_name": str,
    "function_memory_size": int,
    "function_arn": str,
    "function_request_id": str,
}
LEVELS = {"TRACE", "DEBUG", "INFO", "WARN", "ERROR"}
TIMESTAMP = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")
LOCATION = re.compile(r"^[A-Za-z0-9_:]+:\d+$")


def check(lines):
    errors = []
    first_request = None
    for number, raw in enumerate(lines, start=1):
        where = f"line {number}"
        try:
            line = json.loads(raw)
        except json.JSONDecodeError as exc:
            errors.append(f"{where}: not valid JSON ({exc})")
            continue
        if not isinstance(line, dict):
            errors.append(f"{where}: not a JSON object")
            continue
        keys = list(line)
        if keys[: len(CORE)] != CORE:
            errors.append(f"{where}: must start with keys {CORE}, got {keys[:len(CORE)]}")
        if line.get("level") not in LEVELS:
            errors.append(f"{where}: level {line.get('level')!r} is not one of {sorted(LEVELS)}")
        if not TIMESTAMP.match(str(line.get("timestamp", ""))):
            errors.append(f"{where}: timestamp must be RFC 3339 UTC with milliseconds")
        if not LOCATION.match(str(line.get("location", ""))):
            errors.append(f"{where}: location must be module:line")
        if not isinstance(line.get("service"), str) or not line["service"]:
            errors.append(f"{where}: service must be a non-empty string")
        if "function_request_id" in line:
            for key, kind in INVOCATION.items():
                if not isinstance(line.get(key), kind) or (kind is int and isinstance(line.get(key), bool)):
                    errors.append(f"{where}: {key} must be {kind.__name__}")
            request = line.get("function_request_id")
            if first_request is None:
                first_request = request
            expected_cold = request == first_request
            if line.get("cold_start") is not expected_cold:
                errors.append(f"{where}: cold_start must be {expected_cold} for request {request}")
            xray = line.get("xray_trace_id")
            if xray is not None and (";" in xray or xray.startswith("Root=")):
                errors.append(f"{where}: xray_trace_id must be the bare root id, got {xray!r}")
    return errors


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        lines = [line for line in f.read().splitlines() if line.strip()]
    if not lines:
        print("log contract: no log lines found", file=sys.stderr)
        return 1
    errors = check(lines)
    for error in errors:
        print(f"log contract: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"log contract: {len(lines)} lines OK")
    return 0


sys.exit(main())
