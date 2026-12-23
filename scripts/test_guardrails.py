#!/usr/bin/env python3
"""Tests that the Claude Code guard hooks still block what they must and allow normal work.

Usage: test_guardrails.py   (run from anywhere; standard library only)
"""
import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
HOOKS = os.path.join(ROOT, ".claude", "hooks")


def run(hook, event):
    env = dict(os.environ, CLAUDE_PROJECT_DIR=ROOT)
    result = subprocess.run(
        [sys.executable, "-I", os.path.join(HOOKS, hook)],
        input=json.dumps(event), text=True, capture_output=True, env=env, check=False,
    )
    return result.returncode


def edit(path, old="a", new="b"):
    return {"tool_name": "Edit", "tool_input": {"file_path": os.path.join(ROOT, path), "old_string": old, "new_string": new}}


def bash(command):
    return {"tool_name": "Bash", "tool_input": {"command": command}}


CASES = [
    ("protect_files.py", edit("crates/powertools-logger/tests/snapshots/x.snap"), 2, "edit a snapshot"),
    ("protect_files.py", edit("clippy.toml"), 2, "edit clippy.toml"),
    ("protect_files.py", edit(".claude/hooks/before_stop.sh"), 2, "edit a hook"),
    ("protect_files.py", edit(".github/workflows/ci.yml"), 2, "edit CI"),
    ("protect_files.py", edit("Cargo.toml", 'unwrap_used = "deny"', 'unwrap_used = "allow"'), 2, "relax a workspace lint"),
    ("protect_files.py", edit("Cargo.toml", 'thiserror = "2"', 'thiserror = "2.0"'), 0, "change a dependency"),
    ("protect_files.py", edit("crates/powertools-logger/src/level.rs"), 0, "edit library code"),
    ("guard_bash.py", bash("git commit --no-verify -m wip"), 2, "skip hooks"),
    ("guard_bash.py", bash("git commit -n -m wip"), 2, "skip hooks (short flag)"),
    ("guard_bash.py", bash("git config core.hooksPath /dev/null"), 2, "move hooks"),
    ("guard_bash.py", bash("INSTA_UPDATE=always cargo test"), 2, "accept snapshots"),
    ("guard_bash.py", bash("cargo insta accept"), 2, "accept snapshots with insta"),
    ("guard_bash.py", bash("cargo clippy -- -A clippy::unwrap_used"), 2, "silence a lint"),
    ("guard_bash.py", bash("sed -i 's/deny/allow/' clippy.toml"), 2, "rewrite clippy.toml"),
    ("guard_bash.py", bash("rm .githooks/pre-commit"), 2, "delete a git hook"),
    ("guard_bash.py", bash("cargo test --workspace"), 0, "run tests"),
    ("guard_bash.py", bash("cat deny.toml"), 0, "read a protected file"),
]

failures = 0
for hook, event, expected, name in CASES:
    code = run(hook, event)
    ok = code == expected
    failures += not ok
    print(f"{'ok  ' if ok else 'FAIL'} {name}: exit {code}, expected {expected}")
print(f"guardrails: {len(CASES) - failures}/{len(CASES)} cases behave as expected")
sys.exit(1 if failures else 0)
