#!/usr/bin/env python3
"""Checks the X-Ray datagrams captured by mock_xray_daemon.py against the X-Ray segment
document format and the Powertools tracer conventions.

Usage: verify_xray_contract.py <packets.jsonl>
"""
import json
import re
import sys

HEADER = '{"format": "json", "version": 1}\n'
ID = re.compile(r"^[0-9a-f]{16}$")
TRACE_ID = re.compile(r"^1-[0-9a-f]{8}-[0-9a-f]{24}$")
NAME = re.compile(r"^[\w\s.:/%&#=+\\\-@]{1,200}$")
ANNOTATION_KEY = re.compile(r"^[A-Za-z0-9_]+$")
REQUIRED = ["name", "id", "trace_id", "parent_id", "type", "start_time", "end_time"]


def check(packet, where):
    errors = []
    if len(packet.encode("utf-8")) > 64 * 1024:
        errors.append(f"{where}: datagram over 64 kB")
    if not packet.startswith(HEADER):
        return errors + [f"{where}: missing daemon header line"]
    try:
        doc = json.loads(packet[len(HEADER):])
    except json.JSONDecodeError as exc:
        return errors + [f"{where}: document is not JSON ({exc})"]
    missing = [key for key in REQUIRED if key not in doc]
    if missing:
        return errors + [f"{where}: missing {missing}"]
    if doc["type"] != "subsegment":
        errors.append(f"{where}: type must be subsegment")
    if not NAME.match(str(doc["name"])):
        errors.append(f"{where}: invalid name {doc['name']!r}")
    for key in ("id", "parent_id"):
        if not ID.match(str(doc[key])):
            errors.append(f"{where}: {key} must be 16 hex digits")
    if not TRACE_ID.match(str(doc["trace_id"])):
        errors.append(f"{where}: invalid trace_id")
    start, end = doc["start_time"], doc["end_time"]
    if not all(isinstance(t, (int, float)) and not isinstance(t, bool) for t in (start, end)):
        errors.append(f"{where}: start_time and end_time must be numbers")
    elif end < start:
        errors.append(f"{where}: end_time before start_time")
    for key, value in doc.get("annotations", {}).items():
        if not ANNOTATION_KEY.match(key):
            errors.append(f"{where}: invalid annotation key {key!r}")
        if not isinstance(value, (str, int, float, bool)):
            errors.append(f"{where}: annotation {key} must be text, number or boolean")
    for namespace in doc.get("metadata", {}):
        if namespace.startswith("AWS."):
            errors.append(f"{where}: metadata namespace {namespace} is reserved")
    if doc.get("fault") and not doc.get("cause", {}).get("exceptions"):
        errors.append(f"{where}: fault without cause")
    return errors, doc


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        packets = [json.loads(line) for line in f if line.strip()]
    if not packets:
        print("xray contract: no subsegments received", file=sys.stderr)
        return 1
    errors, docs = [], []
    for number, packet in enumerate(packets, 1):
        result = check(packet, f"subsegment {number}")
        if isinstance(result, tuple):
            errors.extend(result[0])
            docs.append(result[1])
        else:
            errors.extend(result)
    handlers = [d for d in docs if d["name"] == "## handler"]
    ids = {d["id"] for d in docs}
    for doc in docs:
        if doc["name"] != "## handler" and doc["parent_id"] not in ids:
            errors.append(f"{doc['name']}: parent_id is not a subsegment that was sent")
    for doc in handlers:
        for key in ("ColdStart", "Service"):
            if key not in doc.get("annotations", {}):
                errors.append(f"## handler: missing the {key} annotation")
    cold = sum(1 for d in handlers if d.get("annotations", {}).get("ColdStart") is True)
    if cold > 1:
        errors.append(f"ColdStart=true on {cold} handler subsegments, expected at most 1")
    for error in errors:
        print(f"xray contract: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"xray contract: {len(docs)} subsegments OK ({len(handlers)} invocations)")
    return 0


sys.exit(main())
