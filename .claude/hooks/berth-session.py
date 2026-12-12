#!/usr/bin/env python3
"""
Berth session hook — moors each Claude session on this device's berth and keeps the mooring fresh.

Every device runs it (registered in .claude/settings.json); it carries no workspace-specific guard.
  --event session   SessionStart: `berth moor` this session and land one BERTH line (plus the
                    inbox and --writes reminders) via the hookSpecificOutput JSON wrapper.
  --event prompt    UserPromptSubmit: heartbeat the mooring in-process and hand an overrun mesh
                    lease to `berth overrun-check`; prints nothing.

Berth finds its own store (BERTH_DIR, CLAUDE_CONFIG_DIR, then `epr device layout show`); this hook
never names a host path. It was split out of ram-guard.py, whose memory and I/O guards protect one
Che workspace and are installed there by genesis/agentic/bin/local-hooks.
"""

# Counted by _lib/intervenor_census.py. A condition, never a date.
RETIRE_WHEN = (
    "when the runtime's native session envelope (epr session open) writes and refreshes the berth "
    "mooring itself, so no hook has to moor a session or heartbeat it on every prompt."
)

import importlib.machinery
import importlib.util
import json
import os
import re
import subprocess
import sys
import threading
import time

PROJECT_DIR = os.environ.get("CLAUDE_PROJECT_DIR") or os.path.dirname(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
HOOK_DIR = os.path.dirname(os.path.abspath(__file__))
HOOK_TIMEOUT_S = 10  # the SessionStart hook timeout registered in .claude/settings.json; keep in step
SESSION_DEADLINE_S = 8.0  # whole SessionStart subprocess budget; must stay under HOOK_TIMEOUT_S
STEP_TIMEOUT_S = 6  # ceiling for any one subprocess; the remaining deadline caps it further
MIN_STEP_S = 0.2  # below this much remaining time a step is skipped, not started
BERTH = os.path.join(PROJECT_DIR, "genesis", "agentic", "bin", "berth")


def _load(path, name):
    loader = importlib.machinery.SourceFileLoader(name, path)
    spec = importlib.util.spec_from_file_location(name, path, loader=loader)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _emit(event_name, text, deny=None):
    out = {"hookEventName": event_name}
    if deny:
        out.update(deny)
    elif text:
        out["additionalContext"] = text
    else:
        return
    print(json.dumps({"hookSpecificOutput": out}))


class Budget:
    """One overall deadline handed down to every subprocess as the time that remains."""

    def __init__(self, total=SESSION_DEADLINE_S, clock=None):
        clock = clock or time.monotonic
        self.clock = clock
        self.total = total
        self.t0 = clock()

    def remaining(self):
        return max(0.0, self.total - (self.clock() - self.t0))

    def step_timeout(self, cap=STEP_TIMEOUT_S):
        """Seconds this step may take, or None when too little time is left to start it."""
        left = self.remaining()
        return None if left < MIN_STEP_S else min(cap, left)


class DeadlineSkipped(Exception):
    pass


def _run_step(budget, run, argv):
    t = budget.step_timeout()
    if t is None:
        raise DeadlineSkipped()
    return run(argv, capture_output=True, text=True, timeout=t)


def _reason(e):
    if isinstance(e, subprocess.TimeoutExpired):
        return f"timed out after {float(e.timeout):.1f}s"
    return f"{type(e).__name__}: {str(e)[:80]}"



_SESSION_MOD = None


def _session_identity():
    """Use the stdlib shim directly: the timer path must never spawn epr."""
    global _SESSION_MOD
    if _SESSION_MOD is None:
        _SESSION_MOD = _load(os.path.join(HOOK_DIR, "..", "scripts", "_lib", "session.py"), "berth_session_identity")
    return _SESSION_MOD.resolve_fallback()


def owner_pid():
    """The registered runtime owner, or the direct parent when it cannot be observed."""
    return _session_identity().get("ownerPid") or os.getppid()


def session_key(data):
    """The hook event's explicit session wins; otherwise use shared runtime attribution."""
    return _session_identity().get("session") or "default"


_BERTH_MOD = None


def _berth():
    """berth's own implementation, loaded in-process (no subprocess on the prompt path): the mooring
    heartbeat is one locked, atomically-published read-modify-write shared with every claimant."""
    global _BERTH_MOD
    if _BERTH_MOD is None:
        _BERTH_MOD = _load(BERTH, "berth_for_session_hook")
    return _BERTH_MOD


def berth_touch(session, wait_s=2.0):
    """Heartbeat through Berth's native owner/lifecycle guard and atomic berth writer.
    A replacement owner cannot refresh a reused session's mooring or its leases.
    Refusal is best-effort for the hook, but never bypasses the mutation guard.

    The touch takes Berth's store lock (a blocking flock), which another writer — a claim, a
    pre-push landing phase, an inbox poll — may hold; waiting on it delayed the prompt past this
    hook's 5 s budget (UserPromptSubmit timed out at 5017 ms during a landing, 2026-11-15). It
    stays in-process, because a detached child loses the session's process ancestry and Berth
    then refuses it, and waits at most `wait_s`: on a held lock this one heartbeat is skipped and
    the next prompt's touch refreshes the mooring. Berth publishes moorings atomically, so an
    abandoned attempt never leaves a half-written mooring.
    """
    def touch():
        try:
            _berth().Berth().touch(session or "default", pid=owner_pid())
        except Exception:
            pass

    worker = threading.Thread(target=touch, name="berth-touch", daemon=True)
    worker.start()
    worker.join(wait_s)


def berth_overrun_check():
    """Hand the mesh lease to `berth overrun-check` only when it is held past its ttl and its pain is
    not yet on the record (emitted/<holder>-<claimed_at>): nothing overrun costs one small file read
    and no subprocess. The check itself runs detached so an `epr` emit never delays the prompt."""
    try:
        bdir = _berth().store_dir()  # berth's own resolver: BERTH_DIR, CLAUDE_CONFIG_DIR, the device layout
        with open(os.path.join(bdir, "leases.json")) as f:
            lease = (json.load(f) or {}).get("mesh")
        if not isinstance(lease, dict) or lease.get("claimed_at") is None or not lease.get("ttl_s"):
            return
        if time.time() - lease["claimed_at"] <= lease["ttl_s"]:
            return
        safe = re.sub(r"[^A-Za-z0-9_.-]", "_", str(lease.get("holder")))
        if os.path.exists(os.path.join(bdir, "emitted", f"{safe}-{lease['claimed_at']}")):
            return
        subprocess.Popen([sys.executable, BERTH, "overrun-check", "mesh"], stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    except Exception:
        pass



def berth_lines(session, budget=None, run=None):
    """SessionStart: moor this session on the berth so the device knows who is here. Model/lab are
    unknown to a hook — the agent completes its own mooring with
    `berth moor --model <id> --lab <vendor> --task '<lane>'`.

    Every subprocess gets the time that remains of one overall `budget` (SESSION_DEADLINE_S, under
    HOOK_TIMEOUT_S). A step the deadline leaves no room for is skipped, and one line names it."""
    run = run or subprocess.run
    budget = budget or Budget()
    out = []
    skipped = []
    try:
        r = _run_step(budget, run, [sys.executable, BERTH, "moor", "--session", session, "--runtime", "claude-code",
                                    "--principal", os.environ.get("USER_EMAIL") or os.environ.get("USER") or "operator",
                                    "--pid", str(owner_pid())])
        if r.returncode:
            raise RuntimeError(f"moor exited {r.returncode}")
        held = None
        try:
            r = _run_step(budget, run, [sys.executable, BERTH, "status"])
            st = (r.stdout or "").strip().splitlines()
            held = [l.strip() for l in st if " held by " in l or "/" in l.split()[1:2]]
        except DeadlineSkipped:
            skipped.append("berth status")
        lease_note = (" · leases: unknown (berth status skipped)" if held is None
                      else " · leases: " + "; ".join(held) if held else " · no leases held")
        out.append(f"BERTH: moored as {session} (claude-code; complete it: `berth moor --model <id> --lab <vendor> --task '<lane>'`)"
                   + lease_note
                   + " · claim before mesh/cargo/disk-heavy work: `berth claim <resource>`; `berth status|ledger`")
        out.append(f"Arm a background wake before the first long wait: `berth inbox --session {session} --reader main --wait`; re-arm it after each wake.")
        out.append(f"Once work is named: `berth moor --session {session} --writes <globs> --task <text>`; run `berth holds <paths>` before the first write.")
    except DeadlineSkipped:
        skipped.append("berth moor/status")
    except Exception as e:
        out.append(f"BERTH: unavailable ({_reason(e)})")
    if skipped:
        out.append(f"SESSION-START: skipped {', '.join(skipped)} — the {budget.total:g}s deadline was spent "
                   f"(hook timeout {HOOK_TIMEOUT_S}s, .claude/settings.json); run them by hand if needed")
    return "\n".join(out)


def main(argv):
    event = argv[argv.index("--event") + 1] if "--event" in argv else "prompt"
    try:
        data = json.load(sys.stdin) if not sys.stdin.isatty() else {}
    except Exception:
        data = {}
    session = session_key(data)
    if event == "session":
        _emit("SessionStart", berth_lines(session))
    elif event == "prompt":
        berth_touch(session)
        berth_overrun_check()


if __name__ == "__main__":
    try:
        main(sys.argv)
    except Exception:
        pass  # fail-open: a hook bug must never block a turn
    sys.exit(0)
