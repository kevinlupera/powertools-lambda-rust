#!/usr/bin/env python3
"""Checks that log lines follow the Powertools JSON contract, and that Embedded Metric Format
(EMF) documents follow the CloudWatch EMF specification. Standard library only.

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
UNITS = {
    "Seconds", "Microseconds", "Milliseconds", "Bytes", "Kilobytes", "Megabytes", "Gigabytes",
    "Terabytes", "Bits", "Kilobits", "Megabits", "Gigabits", "Terabits", "Percent", "Count",
    "Bytes/Second", "Kilobytes/Second", "Megabytes/Second", "Gigabytes/Second",
    "Terabytes/Second", "Bits/Second", "Kilobits/Second", "Megabits/Second",
    "Gigabits/Second", "Terabits/Second", "Count/Second", "None",
}


def is_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def check_emf(line, where):
    """Validates one EMF document against the CloudWatch EMF specification."""
    errors = []
    aws = line.get("_aws")
    if not isinstance(aws, dict):
        return [f"{where}: _aws must be an object"]
    if not isinstance(aws.get("Timestamp"), int) or isinstance(aws.get("Timestamp"), bool):
        errors.append(f"{where}: _aws.Timestamp must be integer milliseconds")
    directives = aws.get("CloudWatchMetrics")
    if not isinstance(directives, list) or not directives:
        return errors + [f"{where}: _aws.CloudWatchMetrics must be a non-empty array"]
    total = 0
    for directive in directives:
        namespace = directive.get("Namespace")
        if not isinstance(namespace, str) or not namespace.strip() or len(namespace) > 255:
            errors.append(f"{where}: Namespace must be 1 to 255 characters")
        for dimension_set in directive.get("Dimensions", []):
            if len(dimension_set) > 30:
                errors.append(f"{where}: a dimension set has more than 30 dimensions")
            for key in dimension_set:
                if not isinstance(line.get(key), str) or not line[key]:
                    errors.append(f"{where}: dimension {key!r} needs a non-empty string value")
        for metric in directive.get("Metrics", []):
            total += 1
            name = metric.get("Name")
            if metric.get("Unit", "None") not in UNITS:
                errors.append(f"{where}: metric {name!r} has unknown unit {metric.get('Unit')!r}")
            if metric.get("StorageResolution", 60) not in (1, 60):
                errors.append(f"{where}: metric {name!r} StorageResolution must be 1 or 60")
            value = line.get(name)
            values = value if isinstance(value, list) else [value]
            if not values or len(values) > 100 or not all(is_number(v) for v in values):
                errors.append(f"{where}: metric {name!r} needs 1 to 100 numeric values")
    if total > 100:
        errors.append(f"{where}: more than 100 metrics in one document")
    return errors


def check(lines):
    errors = []
    first_request = None
    cold_start_documents = 0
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
        if "_aws" in line:
            errors.extend(check_emf(line, where))
            if "ColdStart" in line:
                cold_start_documents += 1
                if cold_start_documents > 1:
                    errors.append(f"{where}: ColdStart metric emitted more than once")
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
    emf = sum('"_aws"' in line for line in lines)
    print(f"log contract: {len(lines) - emf} log lines and {emf} EMF documents OK")
    return 0


sys.exit(main())
