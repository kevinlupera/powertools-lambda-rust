"""Shared list of guardrail files that agents may not change on their own."""
import fnmatch
import os

# Paths relative to the repository root. Changing them weakens the checks, so a human does it.
PROTECTED = [
    ".claude/settings.json",
    ".claude/hooks/*",
    ".githooks/*",
    ".github/workflows/*",
    "clippy.toml",
    "deny.toml",
    "rust-toolchain.toml",
    "LICENSE",
    "scripts/check.sh",
    "scripts/verify_log_contract.py",
    "scripts/install-hooks.sh",
    "scripts/test_guardrails.py",
    "*.snap",
]

HELP = (
    "This file is a guardrail (lints, hooks, CI or a reviewed snapshot). "
    "Agents may not change it on their own. Stop and ask the human to make or approve this "
    "change. If a check fails, fix the code instead of the check."
)


def relative(path, root):
    path = os.path.abspath(path)
    root = os.path.abspath(root)
    return os.path.relpath(path, root).replace(os.sep, "/")


def is_protected(rel_path):
    name = rel_path.rsplit("/", 1)[-1]
    for pattern in PROTECTED:
        if fnmatch.fnmatch(rel_path, pattern) or (pattern.startswith("*") and fnmatch.fnmatch(name, pattern)):
            return True
    return False


def lints_section(cargo_toml_text):
    """Returns the [workspace.lints.*] tables of the root Cargo.toml as one string."""
    out, inside = [], False
    for line in cargo_toml_text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            inside = stripped.startswith("[workspace.lints")
        if inside:
            out.append(line.rstrip())
    return "\n".join(out).strip()
