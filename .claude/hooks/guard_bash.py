#!/usr/bin/env python3
"""PreToolUse hook for shell commands: blocks ways around the checks."""
import json
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from guardrails import HELP, PROTECTED  # noqa: E402

RULES = [
    (r"--no-verify\b|\bgit\s+commit\b[^|;&]*\s-n\b", "Skipping git hooks is not allowed. Fix what the hook reports."),
    (r"core\.hooksPath", "Changing where git hooks live is not allowed."),
    (r"INSTA_FORCE_PASS|INSTA_UPDATE=always|cargo\s+insta\s+accept|--accept\b",
     "Accepting snapshot changes changes the public log contract. Leave the .snap.new files, "
     "show the diff to the human and ask them to run `cargo insta review`."),
    (r"cargo\s+(clippy|test|check)\b[^|;&]*(-A\s|--cap-lints|allow\()",
     "Silencing lints on the command line is not allowed. Fix the code."),
]

WRITE_VERBS = re.compile(r"(\bsed\s+-i|\btee\b|>\s*\S|\brm\b|\bmv\b|\bcp\b|\bchmod\b|\btruncate\b|\bperl\s+-[a-z]*i)")


def touches_protected(command):
    for pattern in PROTECTED:
        needle = pattern.replace("*", "")
        if needle and needle in command:
            return pattern
    return None


def main():
    event = json.load(sys.stdin)
    command = event.get("tool_input", {}).get("command", "")
    for pattern, message in RULES:
        if re.search(pattern, command):
            print(f"Blocked: {message}", file=sys.stderr)
            return 2
    hit = touches_protected(command)
    if hit and WRITE_VERBS.search(command):
        print(f"Blocked: this command may change {hit}. {HELP}", file=sys.stderr)
        return 2
    return 0


sys.exit(main())
