#!/usr/bin/env python3
"""Structured-observation emitter for the drift-signal hooks.

Station one of the memory-kit replacement (genesis/docs/superpowers/plans/
2026-09-10-memory-kit-replacement-finish.md). Each drift-signal hook used to keep a private JSON
accumulator under `.claude/memory-kit/`; the replacement shape is:

    bound declared in .claude/epr-meta/{measures,policies}.yaml
      -> outcome witnessed by `epr flow note --kind observation --measure <id@version>`
      -> history as folds in the flows sidecar
      -> headline as a projection (`epr flow report --headline`).

**The JSON accumulators are gone (station six round (b), 2026-09-11).** Each hook now writes ONE
thing — the fold — and every accumulated number that used to come from a private JSON file is
derived from the fold plane by the native report:

    cleanup-pressure-ceiling@1       derive: distinct-subjects-since-reset over the five drift measures
    placement-drift-due-ceiling@1    derive: distinct-subjects-since-reset
    map-currency-drift-ceiling@1     derive: distinct-subjects-since-reset
    mempalace-surfaces-changed@1     derive: files-newer-than (reads the tree, not a fold)
    sovereignty-landings-ceiling@1   derive: count-since-reset  (read back by `bound_count` below)
    memkit-report-tier-mb@1          status: superseded — the tier it measured no longer exists

`_HEADLINE_BRIDGE` is EMPTY and `bridge_headline` is GONE: every headline slot has a native
producer, so bridging a kit reading would double a value that is already derived. An emit that
fails now costs the fold, not just a duplicate — which is why `emit` is still fail-open and
silent, and why a hook must never depend on its return value to do its own job.

Nothing is printed on either path: ordinary hooks are best-effort and must never narrate. A timed
out append is retried twice with bounded backoff because the killed writer has an uncertain result;
callers that carry crossing records (notably berth notes and steward leases) turn the final False
into a non-zero command exit instead of reporting success and forgetting the record.

Probe cost discipline: the hooks run on EVERY Edit|Write under a tight budget, so the probe
result is cached in-process AND on disk, keyed by the resolved executable CID. A different pin
re-probes; an unchanged artifact never spawns the trial again. A missing binary costs zero
subprocesses and never writes a negative cache entry.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

__all__ = ["resolve", "resolve_bin", "resolved_cid", "available", "emit", "emit_many", "reset_cache",
           "bound_count", "bootstrap_session_id"]

_scripts = Path(__file__).resolve().parents[1] / "scripts"
if str(_scripts) not in sys.path:
    sys.path.insert(0, str(_scripts))
from _lib import deadline, epr_client  # noqa: E402

_PROBE_TIMEOUT = 4  # seconds; a slow/hung binary must degrade to the JSON fallback
_EMIT_TIMEOUT = 5
_EMIT_TIMEOUT_BACKOFFS = (0.05, 0.15)

_probe_memo: dict | None = None  # in-process cache: {"bin":…, "key":…, "available":bool}


def reset_cache() -> None:
    """Drop the in-process probe memo (tests re-probe with a different stub)."""
    global _probe_memo
    _probe_memo = None


def resolve_bin() -> str | None:
    """The `epr` binary this hook should talk to, or None when there is none."""
    return epr_client.resolve_binary()


def resolve() -> tuple[str | None, str | None]:
    """The executable and its CID from one store resolution."""
    return epr_client.resolve()


def resolved_cid() -> str | None:
    """The content identity behind ``resolve_bin``, without executing it."""
    return epr_client.resolved_cid()


def bootstrap_session_id(project_dir, payload: dict) -> str:
    """Bootstrap joins P1; payload and date never mint another facet identity."""
    from _lib.session import resolve
    return resolve()["session"] or ""


def _disk_cache_path(key: str) -> str:
    slug = re.sub(r"[^A-Za-z0-9]+", "-", key).strip("-")[-120:]
    return os.path.join(tempfile.gettempdir(), f"claude-epr-measure-probe-{slug}.json")


def _read_disk_cache(key: str):
    try:
        with open(_disk_cache_path(key), encoding="utf-8") as fh:
            blob = json.load(fh)
        if isinstance(blob, dict) and blob.get("key") == key:
            return bool(blob.get("available"))
    except (OSError, json.JSONDecodeError, ValueError):
        pass
    return None


def _write_disk_cache(key: str, value: bool) -> None:
    try:
        with open(_disk_cache_path(key), "w", encoding="utf-8") as fh:
            json.dump({"key": key, "available": value}, fh)
    except OSError:
        pass  # the cache is an optimisation; losing it only costs a re-probe


def _run(argv: list[str], timeout: int) -> str:
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=deadline.cap(timeout, "observation probe"))
        return (r.stdout or "") + (r.stderr or "")
    except (OSError, subprocess.SubprocessError):
        return ""


def _probe(binary: str) -> bool:
    """True when this binary's `flow note` accepts `--measure`.

    `epr flow note --help` is the documented probe. Today it answers with an argument
    error rather than a usage dump, so a miss falls through to the bare `epr flow` usage
    (which prints the full `note` signature) before concluding the verb is absent.
    """
    if "--measure" in _run([binary, "flow", "note", "--help"], _PROBE_TIMEOUT):
        return True
    return "--measure" in _run([binary, "flow"], _PROBE_TIMEOUT)


def available() -> bool:
    """Whether structured observations can be appended natively right now."""
    global _probe_memo
    binary, key = resolve()
    if not binary or not key:
        return False
    if _probe_memo and _probe_memo.get("key") == key:
        return bool(_probe_memo["available"])
    cached = _read_disk_cache(key)
    if cached is None:
        cached = _probe(binary)
        if not cached and deadline.active():
            return False  # a time-limited probe cannot establish a missing capability
        _write_disk_cache(key, cached)
    _probe_memo = {"bin": binary, "key": key, "available": cached}
    return cached


# Measures whose ZERO is a BULK CLEAR of the whole accumulator rather than one subject healing.
#
# The two shapes look identical at the call site and are not the same event.
# `placement-drift-signal.py:167-170` pops ONE re-opened doc — a per-subject heal, and the native
# report retires that subject by reading its latest fold value. `map-drift-signal.py:143-147`
# empties `store["changed"]` ENTIRELY when MAP.md is refreshed, so a per-subject zero on MAP.md
# would leave every other accumulated seed counted forever. The fold-plane equivalent of emptying a
# collection is the reset measure the registry already declares, so that path is routed to it.
#
# `cleanup-pressure-reset@1` has the same shape and no automated producer: it is the cleanup-CYCLE
# stamp, appended by whoever finishes a cleanup pass, and it replaces `cleanup-pressure.py --reset`:
#   epr flow note --kind observation --measure cleanup-pressure-reset@1 --subject . --value 1
_BULK_CLEAR_ON_ZERO = {
    "map-currency-drift@1": "map-currency-drift-reset@1",
}


def emit(measure: str, subject: str, value, *, reason: str,
         env: dict | None = None, root: str | None = None, retry_if=None, timeout: float = _EMIT_TIMEOUT) -> bool:
    """Append one structured observation. Returns True only when it landed.

    Timeouts and explicit transient stderr diagnostics selected by the caller share two retries. A missing binary,
    absent verb, non-zero exit, exhausted timeout retry, or operating-system error returns False;
    the caller decides whether its record is best-effort or must make the command fail. Never prints.
    """
    argv = _emit_argv(measure, subject, value, reason=reason, env=env, root=root)
    if argv is None:
        return False
    for attempt in range(len(_EMIT_TIMEOUT_BACKOFFS) + 1):
        try:
            r = subprocess.run(argv, capture_output=True, text=True, timeout=deadline.cap(timeout, "observation append"))
            if r.returncode == 0:
                return True
            if retry_if is None or not retry_if(r.stderr or ""):
                return False
        except subprocess.TimeoutExpired:
            pass
        except (OSError, subprocess.SubprocessError):
            return False
        if attempt < len(_EMIT_TIMEOUT_BACKOFFS):
            backoff = _EMIT_TIMEOUT_BACKOFFS[attempt]
            remaining = deadline.remaining()
            if remaining is not None and remaining <= backoff:
                return False
            time.sleep(backoff)
    return False


def emit_many(notes: list[dict], *, wait: bool = True) -> list[bool]:
    """Append several observations CONCURRENTLY; one bool per note, in order.

    `wait=False` hands the appends to their own session and returns at once, each entry True
    when its process STARTED (not when it landed). For a hook that never reads the result:
    on a loaded host one `epr` start costs 0.7-1.5 s (measured at load average 20-24), so
    waiting at all keeps a 2 s hook at the edge of its budget.

    Each note is the keyword set `emit` takes (`measure`, `subject`, `value`, `reason`, and
    optionally `env`, `root`). A hook that emits once per enclosing scope paid one
    `epr flow note` (~0.5 s) per scope in sequence: a file inside a worktree has three
    enclosing CLAUDE.md scopes, and `claude-md-drift-signal` reached 1.9 s against its 2 s
    budget (2026-11-07, PostToolUse:Edit cancelled six times). The notes are independent
    appends, so they run side by side and the hook pays roughly one. Same fail-open contract
    as `emit`: one shared `_EMIT_TIMEOUT` deadline, and a note that cannot land is False.
    """
    procs: list = []
    for note in notes:
        argv = _emit_argv(note["measure"], note["subject"], note["value"],
                          reason=note["reason"], env=note.get("env"), root=note.get("root"))
        if argv is None:
            procs.append(None)
            continue
        try:
            procs.append(subprocess.Popen(argv, stdin=subprocess.DEVNULL,
                                          stdout=subprocess.DEVNULL,
                                          stderr=subprocess.DEVNULL,
                                          start_new_session=not wait))
        except OSError:
            procs.append(None)
    if not wait:
        return [proc is not None for proc in procs]
    deadline = time.monotonic() + _EMIT_TIMEOUT
    landed: list[bool] = []
    for proc in procs:
        if proc is None:
            landed.append(False)
            continue
        try:
            landed.append(proc.wait(timeout=max(0.0, deadline - time.monotonic())) == 0)
        except subprocess.TimeoutExpired:
            proc.kill()
            landed.append(False)
    return landed


def _emit_argv(measure: str, subject: str, value, *, reason: str,
               env: dict | None = None, root: str | None = None) -> list[str] | None:
    """The `epr flow note` argv for one observation, or None when the binary is unavailable."""
    if not available():
        return None
    binary = resolve_bin()
    if not binary:
        return None
    # Measure routing: a bulk clear is the reset measure on the repository, never a zero on one
    # subject (see _BULK_CLEAR_ON_ZERO).
    try:
        is_clear = float(value) == 0.0
    except (TypeError, ValueError):
        is_clear = False
    if is_clear and measure in _BULK_CLEAR_ON_ZERO:
        measure, subject, value = _BULK_CLEAR_ON_ZERO[measure], ".", 1
    # NO `--on`: the native verb REFUSES it alongside `--measure` ("a structured observation's
    # subject IS its target" — elohim/eprfs/epr-cli/src/flow/mod.rs run_observation).
    argv = [binary, "flow", "note",
            "--kind", "observation",
            "--measure", measure,
            "--subject", subject,
            "--value", str(value),
            "--reason", reason]
    for k, v in (env or {}).items():
        argv += ["--env", f"{k}={v}"]
    if root:
        argv += ["--root", root]
    return argv


# ── native bound reader ─────────────────────────────────────────────────────────────────
# The inverse direction of `emit`: a hook that needs the ACCUMULATED value of a bound it has
# just folded onto reads it back from the report rather than keeping its own tally.
#
# This replaces the last private accumulator — `sovereignty-guard-signal.py` escalated on a
# `landings` count it summed into a private JSON file under the deleted kit. Only that
# hook calls this, and only on the rare path where a landing actually fired, so the extra
# subprocess is paid per LANDING rather than per edit. Fail-open: a miss returns None and the
# caller says so in its own message instead of reporting a number it did not measure.


def bound_count(bound_id: str, *, root: str, timeout: int = 10):
    """Folds contributing to a derived bound since its last reset, or None.

    `bound_id` is the ceiling row's id WITHOUT the version suffix, as `--bound` takes it.
    """
    if not available():
        return None
    binary = resolve_bin()
    if not binary:
        return None
    try:
        r = subprocess.run([binary, "flow", "report", "--bound", bound_id,
                            "--json", "--root", root],
                           capture_output=True, text=True, timeout=timeout, cwd=root)
        if r.returncode != 0:
            return None
        payload = json.loads(r.stdout)
    except (OSError, subprocess.SubprocessError, json.JSONDecodeError, ValueError):
        return None
    for recipe in payload.get("recipes") or []:
        for outcome in recipe.get("outcomes") or []:
            if outcome.get("bound", "").split("@")[0] == bound_id:
                folds = outcome.get("contributingFolds")
                if isinstance(folds, int):
                    return folds
    return None


if __name__ == "__main__":  # tiny manual probe: `python3 _observation.py`
    print(json.dumps({"bin": resolve_bin(), "measure_verb": available()}), file=sys.stderr)
