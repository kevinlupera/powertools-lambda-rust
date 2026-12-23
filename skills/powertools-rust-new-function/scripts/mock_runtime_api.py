#!/usr/bin/env python3
"""Minimal fake of the AWS Lambda Runtime API, for running a function locally without AWS.

It serves each event from a JSON file once, prints each response to stderr and then idles.
Usage: mock_runtime_api.py <port> <events.json>
"""
import http.server
import json
import sys
import time

PORT = int(sys.argv[1])
with open(sys.argv[2], encoding="utf-8") as f:
    EVENTS = json.load(f)
STATE = {"next": 0}
ARN = "arn:aws:lambda:us-east-1:123456789012:function:local-function"
TRACE = "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1"


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if not self.path.endswith("/runtime/invocation/next"):
            self.send_error(404)
            return
        if STATE["next"] >= len(EVENTS):
            time.sleep(60)
            return
        event = EVENTS[STATE["next"]]
        STATE["next"] += 1
        body = json.dumps(event).encode()
        self.send_response(200)
        self.send_header("Lambda-Runtime-Aws-Request-Id", f"local-req-{STATE['next']}")
        self.send_header("Lambda-Runtime-Deadline-Ms", str(int(time.time() * 1000) + 30000))
        self.send_header("Lambda-Runtime-Invoked-Function-Arn", ARN)
        self.send_header("Lambda-Runtime-Trace-Id", TRACE)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(length).decode()
        kind = "ERROR" if self.path.endswith("/error") else "RESPONSE"
        print(f"{kind} {self.path.split('/')[-2]} {data}", file=sys.stderr, flush=True)
        self.send_response(202)
        self.send_header("Content-Length", "0")
        self.end_headers()


http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
