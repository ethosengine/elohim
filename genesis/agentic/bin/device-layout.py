#!/usr/bin/env python3
"""One field of this device's layout, from `epr device layout show --json`; nothing guessed.

  device-layout.py <field>      prints the absolute path (configDir, binStore, stateDir, cargoPool,
                                projectRoot) and exits 0; exits 1 with nothing printed when epr is
                                absent, too old, slow (LAYOUT_TIMEOUT_S) or does not name it.

Python callers load this file by path and call `field(name)` (None when unknown). It replaces the
Che workspace's `/projects/...` defaults: a script asks the layout instead of naming a host path.
genesis/agentic/bin/berth carries its own copy of this read (resolve_locations).
"""
import json
import os
import shutil
import subprocess
import sys

LAYOUT_TIMEOUT_S = 3


def layout(env=None, run=subprocess.run):
    env = os.environ if env is None else env
    epr = env.get("EPR_BIN") or shutil.which("epr", path=env.get("PATH"))
    if not epr:
        return {}
    try:
        result = run([epr, "device", "layout", "show", "--json"], capture_output=True, text=True,
                     stdin=subprocess.DEVNULL, timeout=LAYOUT_TIMEOUT_S)
        value = json.loads(result.stdout) if result.returncode == 0 else None
    except (OSError, ValueError, subprocess.SubprocessError):
        return {}
    return value if isinstance(value, dict) else {}


def field(name, env=None, run=subprocess.run):
    location = layout(env, run).get(name)
    path = location.get("path") if isinstance(location, dict) else None
    return path if isinstance(path, str) and os.path.isabs(path) else None


def main_checkout(root):
    """A linked worktree's main checkout; any other root is returned unchanged."""
    try:
        with open(os.path.join(root, ".git")) as f:
            marker = f.read().strip()
        if not marker.startswith("gitdir: "):
            return root
        git_dir = os.path.realpath(os.path.join(root, marker[8:]))
        with open(os.path.join(git_dir, "commondir")) as f:
            common = os.path.realpath(os.path.join(git_dir, f.read().strip()))
        if os.path.basename(common) == ".git" and os.path.isdir(common):
            return os.path.dirname(common)
    except OSError:
        pass
    return root


if __name__ == "__main__":
    found = field(sys.argv[1]) if len(sys.argv) == 2 else None
    if found:
        print(found)
    sys.exit(0 if found else 1)
