#!/usr/bin/env python3
"""Minimal fake of the AWS X-Ray daemon: receives UDP datagrams and appends each one, as a
JSON-encoded string, to a file. Usage: mock_xray_daemon.py <port> <packets.jsonl>
"""
import json
import socket
import sys

PORT = int(sys.argv[1])
OUT = sys.argv[2]

sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
sock.bind(("127.0.0.1", PORT))
while True:
    data, _ = sock.recvfrom(65535)
    with open(OUT, "a", encoding="utf-8") as f:
        f.write(json.dumps(data.decode("utf-8", errors="replace")) + "\n")
