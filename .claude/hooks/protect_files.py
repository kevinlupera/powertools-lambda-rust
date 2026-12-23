#!/usr/bin/env python3
"""PreToolUse hook: blocks edits to guardrail files and to the workspace lint tables."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from guardrails import HELP, is_protected, lints_section, relative  # noqa: E402


def new_content(tool, tool_input, current):
    if tool == "Write":
        return tool_input.get("content", "")
    edits = tool_input.get("edits") or [tool_input]
    text = current
    for edit in edits:
        old, new = edit.get("old_string", ""), edit.get("new_string", "")
        text = text.replace(old, new) if edit.get("replace_all") else text.replace(old, new, 1)
    return text


def main():
    event = json.load(sys.stdin)
    root = os.environ.get("CLAUDE_PROJECT_DIR") or event.get("cwd") or os.getcwd()
    tool = event.get("tool_name", "")
    tool_input = event.get("tool_input", {})
    path = tool_input.get("file_path", "")
    if not path:
        return 0
    rel = relative(path, root)

    if is_protected(rel):
        print(f"Blocked: {rel}. {HELP}", file=sys.stderr)
        return 2

    if rel == "Cargo.toml":
        try:
            with open(os.path.join(root, rel), encoding="utf-8") as f:
                current = f.read()
        except FileNotFoundError:
            current = ""
        if lints_section(current) != lints_section(new_content(tool, tool_input, current)):
            print(f"Blocked: the [workspace.lints] tables in Cargo.toml. {HELP}", file=sys.stderr)
            return 2
    return 0


sys.exit(main())
