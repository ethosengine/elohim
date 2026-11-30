#!/usr/bin/env python3
import os
import sys
import time
# The harness cancels this hook at 3 s. The clock starts here, before any other import.
START = time.monotonic()
if os.environ.get("STASIS_KEEPER") == "1" or os.environ.get("STASIS_SENSE") == "off":
    sys.exit(0)

"""Private dialogue sensor, bounded control transport and harness context relay.

Evidence: probe/20261030T162945Z and probe/20261030T163031Z establish serial
permission correlation, inferred denial, delayed dialog notifications and the
system-originated task-notification exclusion. No remote push/deny-relay claim.
Authoritative bytes: elohim-agent HookPackage dialogue-stasis-sense.
STASIS_JOURNAL_ROOT overrides the stasis root; STASIS_SEGMENT_BYTES overrides
5 MB for replay tests. STASIS_SENSE_DEADLINE_S overrides the synchronous hook's
1.4 s inner deadline for measurement and replay tests. STASIS_LOCK_WAIT_S bounds the
journal lock wait (0.25 s); STASIS_BASELINE_TAIL_BYTES bounds a first scan to the
transcript's tail (8 MB). None changes authority or enables session decisions.
"""
import datetime as dt
import fcntl
import hashlib
import json
import math
from pathlib import Path
import re
import shlex

# The transcript scan is the only phase that grows with the session (measured 2.4-3.5 s for a first
# scan of 64 MB at load 18; every other phase is under 0.1 s). It stops at SCAN_UNTIL seconds after
# process start and resumes from its cursor on the next call. The whole run (scan, lock, commit)
# ends inside DEADLINE_S, well under the registered 3 s: interpreter start under load (0.1-0.5 s)
# and the harness's own spawn latency (the 3020-3040 ms timeouts of 2026-11-29) need the margin.
SCAN_UNTIL = float(os.environ.get("STASIS_SCAN_UNTIL_S", 1.0))
try:
    DEADLINE_S = max(0.001, float(os.environ.get("STASIS_SENSE_DEADLINE_S", "1.4")))
except ValueError:
    DEADLINE_S = 1.4
DEADLINE_AT = START + DEADLINE_S
DEADLINE_FINISH_RESERVE_S = 0.3
try:
    LOCK_WAIT_S = max(0.0, float(os.environ.get("STASIS_LOCK_WAIT_S", "0.25")))
except ValueError:
    LOCK_WAIT_S = 0.25
try:
    BASELINE_TAIL_BYTES = max(0, int(os.environ.get("STASIS_BASELINE_TAIL_BYTES", 8 * 1024 * 1024)))
except ValueError:
    BASELINE_TAIL_BYTES = 8 * 1024 * 1024


class InnerDeadlineExceeded(Exception):
    pass


_DISARMED = False
_RAW_STDIN = ""


def disarm():
    """After a decision is recorded its output must reach the harness: no later check raises."""
    global _DISARMED
    _DISARMED = True


def deadline_remaining():
    if _DISARMED:
        return 3600.0
    remaining = DEADLINE_AT - time.monotonic()
    if remaining <= 0:
        raise InnerDeadlineExceeded()
    return remaining


def deadline_check():
    deadline_remaining()


class LockBusy(Exception):
    pass


def record_early_stop(directory, reason, **fields):
    """Leave one line saying this call stopped early. Never locks, never raises, never prints:
    a single O_APPEND write of a short line is atomic, so it is safe beside the lock holder."""
    try:
        line = json.dumps({"wall": wall(), "reason": reason, "deadlineS": DEADLINE_S,
                           "elapsedS": round(time.monotonic() - START, 3), **fields},
                          separators=(",", ":")) + "\n"
        fd = os.open(str(directory / "early-stops.jsonl"), os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
        try:
            os.write(fd, line.encode())
        finally:
            os.close(fd)
    except Exception:
        pass


def say_deadline(phase, directory=None):
    # Quiet by design: nothing reaches the session. The record is on disk beside the journal.
    if directory is not None:
        record_early_stop(directory, "inner-deadline", phase=phase)


def lock_journal(stream, live):
    """Try the lock for at most LOCK_WAIT_S (and never past the inner deadline), then give up.
    A contended call skips its journal turn rather than block the harness."""
    until = time.monotonic() + LOCK_WAIT_S
    while True:
        deadline_check()
        try:
            fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return
        except BlockingIOError:
            if live or time.monotonic() >= until:
                raise LockBusy()
            time.sleep(min(0.01, deadline_remaining()))

RETIRE_WHEN = "Native session runtimes provide private observation and exception context."
OPERATORS = ";&|()<>\n"
COMMANDS = {
    "git": {"status", "diff", "log", "show", "rebase", "push", "fetch", "pull", "clone", "ls-remote", "rev-parse", "branch", "switch", "checkout", "reset", "add", "commit", "merge", "stash"},
    "pnpm": {"exec", "run", "test", "build", "install"},
    "cargo": {"test", "check", "build", "run", "fmt", "clippy"},
    "vitest": {"run", "watch"},
    "just": {"gate", "test", "dev", "mesh", "seed", "status", "look", "codegen"},
}
# A question dialog is the steward answering, never an authorization stall: it opens
# no incident, so no keeper ladder, native park or inferred close (backlog brit-0-3-0 row 7).
QUESTION_TOOLS = {"AskUserQuestion"}
EXECUTABLES = set(COMMANDS) | {"cd", "curl", "wget", "ssh", "scp", "bash", "sh", "python", "python3", "node", "echo", "printf", "cat", "rg", "ls", "env", "export", "true", "false"}


def digest(value):
    return "sha256:" + hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


def placeholder(word, hint=None):
    if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*://", word):
        return "<url>"
    if hint == "ref":
        return "<ref>"
    if re.fullmatch(r"-?\d+(\.\d+)?", word):
        return "<num>"
    if any(c in word for c in "*?["):
        return "<glob>"
    if hint == "path" or "/" in word or re.search(r"\.[a-zA-Z0-9]{1,8}$", word):
        return "<path>"
    return "<str>"


def shape(command):
    """Keep known command grammar and flags; never preserve arbitrary words.

    This is a redactor, not a shell parser or a concern/effect classifier.
    Heredoc bodies and interpreter programs are opaque arguments.
    """
    if not isinstance(command, str):
        return "<str>"
    if "<<" in command:
        return shape(command.split("<<", 1)[0]) + " << <str>"
    try:
        lexer = shlex.shlex(command, posix=True, punctuation_chars=OPERATORS)
        lexer.whitespace = " \t\r"
        lexer.whitespace_split = True
        words = list(lexer)
    except ValueError:
        return "<str>"
    out, executable, subcommand, hint = [], None, None, None
    grammar = True
    for word in words:
        if word and all(c in OPERATORS for c in word):
            out.append(word)
            executable, subcommand, hint, grammar = None, None, None, True
            continue
        if executable is None:
            if "=" in word:
                out.append("<str>")
                continue
            base = word.rsplit("/", 1)[-1]
            executable = base
            out.append(base if base in EXECUTABLES and "/" not in word else placeholder(word))
            continue
        if hint:
            out.append(placeholder(word, hint))
            hint = None
            continue
        if re.fullmatch(r"--?[A-Za-z][A-Za-z0-9-]*(=.*)?", word):
            flag, sep, value = word.partition("=")
            out.append(flag + ("=" + placeholder(value) if sep else ""))
            if not sep and flag in {"-C", "--manifest-path", "--git-dir", "--work-tree"}:
                hint = "path"
            elif not sep and flag in {"--onto", "--branch"}:
                hint = "ref"
            elif not sep and flag in {"-c", "-e", "-m", "-H", "-o", "--token", "--header", "--password"}:
                hint = "str"
            continue
        if grammar and word in COMMANDS.get(executable, set()) and subcommand is None:
            out.append(word)
            subcommand = word
        elif grammar and executable == "pnpm" and subcommand == "exec" and word == "vitest":
            out.append(word)
            executable, subcommand = "vitest", None
        else:
            out.append(placeholder(word, "path" if executable == "cd" else
                                   "ref" if executable == "git" and subcommand in {"rebase", "show", "diff", "merge"} else None))
            grammar = False
    return " ".join(out)


def number(value):
    return value if type(value) in (int, float) and math.isfinite(value) and value >= 0 else None


def text_or_none(value):
    return value if isinstance(value, str) else None


def wall(seconds=None):
    return dt.datetime.fromtimestamp(time.time() if seconds is None else seconds, dt.timezone.utc).isoformat().replace("+00:00", "Z")


def clock():
    deadline_check()
    boot_id = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    deadline_check()
    uptime = float(Path("/proc/uptime").read_text().split()[0])
    return {"wall": wall(), "bootId": boot_id,
            "uptimeSeconds": uptime,
            "provenance": "claude-hook/linux-proc"}


def initial_state():
    return {"schemaVersion": 1, "nextSeq": 1, "lastPreToolUse": {}, "activeCalls": {},
            "openPrompts": {}, "presence": {}, "exceptions": {}, "transcripts": {}}


def sync_path(path):
    fd = os.open(str(path), os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


class Journal:
    """Caller holds journal.lock across recovery, append, rotation and state save."""
    def __init__(self, directory, payload):
        deadline_check()
        self.directory, self.payload = directory, payload
        self.path = directory / "events.jsonl"
        self.state_path = directory / "state.json"
        # Events, interrupted-line repairs and retention are committed with state only after
        # the budgeted read/decision phases finish. A deadline therefore leaves no half-turn.
        self.pending, self.newline_repairs, self.retired = [], [], []
        self.now = clock()
        self.agent = text_or_none(payload.get("agent_id")) or "main"
        self.source = {"hookEvent": text_or_none(payload.get("hook_event_name")) or "unknown",
                       "promptId": text_or_none(payload.get("prompt_id")),
                       "toolUseId": text_or_none(payload.get("tool_use_id"))}
        self.state = initial_state()
        stale = False
        try:
            deadline_check()
            self.state.update(json.loads(self.state_path.read_text()))
        except FileNotFoundError:
            stale = bool(self.segments() or self.path.exists())
        except (ValueError, TypeError):
            stale = True
        deadline_check()
        files = self.segments() + ([self.path] if self.path.exists() else [])
        tail = None
        if files:
            deadline_check()
            with files[-1].open("rb") as stream:
                stream.seek(max(0, files[-1].stat().st_size - 65536))
                lines = stream.read().splitlines()
            try:
                tail = json.loads(lines[-1]) if lines else None
            except (ValueError, IndexError):
                stale = True
        expected = tail["seq"] + 1 if tail else 1
        if stale or self.state["nextSeq"] != expected:
            self.recover(files)
            self.gap("sequence-discontinuity")
        self.retain()

    def segments(self):
        deadline_check()
        paths = []
        for path in self.directory.glob("events.*.jsonl"):
            deadline_check()
            if path.name.split(".")[1].isdigit():
                paths.append(path)
        return sorted(paths, key=lambda p: int(p.name.split(".")[1]))

    def recover(self, files):
        # PreToolUse is cache-only in v1. Rebuild incident evidence, and explicitly
        # drop unprovable pre-tool matches. Keep valid transcript cursors: no replay.
        old = self.state
        self.state = initial_state()
        self.state["transcripts"] = old.get("transcripts", {})
        self.state["exceptions"] = old.get("exceptions", {})
        self.state["transcriptHistoryLost"] = not bool(self.state["transcripts"])
        highest = 0
        for path in files:
            deadline_check()
            with path.open("rb+") as stream:
                for count, raw in enumerate(iter(stream.readline, b"")):
                    if count % 64 == 0:
                        deadline_check()
                    try:
                        event = json.loads(raw)
                        highest = max(highest, event["seq"])
                        agent = event["agentId"]
                        if event["kind"] == "permission-requested":
                            self.state["openPrompts"].setdefault(agent, []).append(self.open_record(event))
                        elif event["kind"] == "prompt-closed":
                            incident = event["correlation"]["incidentId"]
                            self.state["openPrompts"][agent] = [p for p in self.state["openPrompts"].get(agent, []) if p["incidentId"] != incident]
                    except (ValueError, KeyError, TypeError):
                        pass
                # An interrupted append must not concatenate the next JSON record.
                if path.stat().st_size:
                    stream.seek(-1, 2)
                    if stream.read(1) != b"\n":
                        self.newline_repairs.append(path)
        self.state["nextSeq"] = max(highest + 1, old.get("nextSeq", 1))

    def presence(self):
        p = self.state["presence"]
        age = None
        if p.get("lastWitnessWall"):
            age = max(0, time.time() - dt.datetime.fromisoformat(p["lastWitnessWall"].replace("Z", "+00:00")).timestamp())
            if p.get("bootId") == self.now["bootId"]:
                age = max(0, self.now["uptimeSeconds"] - p["lastWitnessUptimeSeconds"])
        return {"disposition": "unknown" if age is None else "collaborative" if age <= 600 else "automated",
                "basis": {"lastWitnessedAgeSeconds": age, "rulingRef": None}}

    def witness(self, duration=0):
        seconds = (duration or 0) / 1000
        self.state["presence"] = {"lastWitnessWall": wall(time.time() - seconds),
                                  "lastWitnessUptimeSeconds": max(0, self.now["uptimeSeconds"] - seconds),
                                  "bootId": self.now["bootId"]}

    def append(self, kind, **fields):
        deadline_check()
        event = {"schemaVersion": 1, "kind": kind,
                 "session": {"runtime": self.payload.get("_runtime", "claude-code"), "session": self.payload["session_id"]},
                 "agentId": self.agent, "seq": self.state["nextSeq"],
                 "clock": self.now, "presence": self.presence(), "source": self.source, **fields}
        raw = (json.dumps(event, separators=(",", ":"), allow_nan=False) + "\n").encode()
        self.pending.append(raw)
        self.state["nextSeq"] += 1
        return event

    def gap(self, reason, start=None, end=None):
        self.append("observation-gap", gap={"reason": reason, "from": start, "to": end})

    def retain(self):
        removed = False
        for path in self.segments():
            deadline_check()
            if path.stat().st_mtime < time.time() - 30 * 86400:
                self.retired.append(path)
                removed = True
        if removed:
            self.gap("retention")

    @staticmethod
    def open_record(event):
        return {"incidentId": event["correlation"]["incidentId"], "seq": event["seq"],
                "tool": event["tool"], "precedingToolUseId": event["source"].get("precedingToolUseId"),
                "inputDigest": event.get("inputDigest"), "promptId": event["source"].get("promptId"),
                "openedAt": event["clock"], "shape": event.get("shape", "<str>")}

    def save(self):
        # From here through state replacement is one short commit phase. There are no deadline
        # checks inside it: starting the commit means finishing the buffered journal atomically
        # with respect to this hook's journal lock.
        for path in self.newline_repairs:
            with path.open("ab") as stream:
                stream.write(b"\n")
                stream.flush()
                os.fsync(stream.fileno())
        for path in self.retired:
            path.unlink(missing_ok=True)
        limit = max(1, int(os.environ.get("STASIS_SEGMENT_BYTES", 5 * 1024 * 1024)))
        for raw in self.pending:
            if self.path.exists() and self.path.stat().st_size and self.path.stat().st_size + len(raw) > limit:
                segments = sorted((p for p in self.directory.glob("events.*.jsonl")
                                   if p.name.split(".")[1].isdigit()),
                                  key=lambda p: int(p.name.split(".")[1]))
                index = max(self.state.get("nextSegment", 1),
                            int(segments[-1].name.split(".")[1]) + 1 if segments else 1)
                sync_path(self.path)
                self.path.rename(self.directory / f"events.{index}.jsonl")
                self.state["nextSegment"] = index + 1
            with self.path.open("ab") as stream:
                stream.write(raw)
        if self.pending:
            sync_path(self.path)  # one fsync for the whole batch, not one per event
        temp = self.directory / "state.json.tmp"
        with temp.open("w") as stream:
            json.dump(self.state, stream, separators=(",", ":"), allow_nan=False)
            stream.flush()
            os.fsync(stream.fileno())
        temp.replace(self.state_path)


def correlation(incident=None, confidence="unknown", method="none"):
    return {"incidentId": incident, "confidence": confidence, "method": method}


def map_event(j):
    p, s, agent = j.payload, j.state, j.agent
    event, tool = p.get("hook_event_name"), text_or_none(p.get("tool_name")) or "unknown"
    prompt, tool_id = p.get("prompt_id"), p.get("tool_use_id")
    inputs = p.get("tool_input", {})
    hashed = digest(inputs)
    redacted = shape(inputs.get("command")) if tool == "Bash" and isinstance(inputs, dict) else "<str>"
    opens = s["openPrompts"].setdefault(agent, [])
    calls = s["activeCalls"].setdefault(agent, {})
    key = json.dumps([agent, prompt, tool])
    if event in {"PreToolUse", "Stop", "UserPromptSubmit"}:
        for opened in opens[:]:
            known = bool(opened["precedingToolUseId"]) and p.get("_runtime", "claude-code") == "claude-code"
            j.append("prompt-closed", closedBy="denied-inferred" if known else "unknown",
                     correlation=correlation(opened["incidentId"], "low", "inferred-next-event"))
            if not known:
                j.gap("unknown-close", opened["openedAt"]["wall"], j.now["wall"])
            calls.pop(opened["precedingToolUseId"], None)
            opens.remove(opened)
    if event == "PreToolUse":
        record = {"toolUseId": tool_id, "seq": s["nextSeq"], "promptId": prompt,
                  "tool": tool, "inputDigest": hashed, "ambiguous": bool(calls)}
        if calls:
            for call in calls.values():
                call["ambiguous"] = True
        s["lastPreToolUse"][key] = record
        if tool_id:
            calls[tool_id] = record
    elif event == "PermissionRequest" and tool in QUESTION_TOOLS:
        return {"hookEvent": event, "agentId": agent, "tool": tool, "humanAnswering": True}
    elif event == "PermissionRequest":
        candidate = s["lastPreToolUse"].get(key)
        same = [o for o in opens if o["inputDigest"] == hashed]
        reliable = (candidate and prompt and candidate["toolUseId"] in calls
                    and len(calls) == 1 and not calls[candidate["toolUseId"]]["ambiguous"]
                    and candidate["inputDigest"] == hashed and not same)
        preceding = candidate["toolUseId"] if reliable else None
        # Repeated prompts make prior cached correlation ambiguous too.
        for opened in same:
            opened["precedingToolUseId"] = None
        incident = f'{p["session_id"]}:{s["nextSeq"]}'
        recorded = j.append("permission-requested", tool=tool, shape=redacted, inputDigest=hashed,
                            source={**j.source, "precedingToolUseId": preceding},
                            correlation=correlation(incident, "high" if reliable else "low",
                                                    "prompt-id-preceding-pretooluse" if reliable else "none"))
        opens.append(j.open_record(recorded))
        if not reliable:
            j.gap("ambiguous-permission-correlation")
        return recorded
    elif event == "Notification" and p.get("notification_type") == "permission_prompt":
        candidates = [o for o in opens if not prompt or o["promptId"] == prompt]
        opened = candidates[0] if len(candidates) == 1 else None
        j.append("dialog-displayed", tool=opened["tool"] if opened else tool,
                 correlation=correlation(opened["incidentId"], "high", "prompt-id-preceding-pretooluse") if opened and opened["precedingToolUseId"] else correlation())
        if not opened or not opened["precedingToolUseId"]:
            j.gap("ambiguous-dialog-correlation")
    elif event in {"PostToolUse", "PostToolUseFailure"}:
        matches = [o for o in opens if tool_id and o["precedingToolUseId"] == tool_id]
        if len(matches) == 1:
            opened = matches[0]
            duration = number(p.get("duration_ms"))
            # A tool completion proves permission, including a failed tool.
            # Only a matching pending dialog supplies an interaction witness.
            if duration is not None and p.get("_runtime", "claude-code") == "claude-code":
                j.witness(duration)
            j.append("prompt-closed", closedBy="approved", durationMs=duration,
                     correlation=correlation(opened["incidentId"], "high", "tool-use-id"))
            opens.remove(opened)
        elif opens:
            j.gap("unmatched-tool-completion")
        calls.pop(tool_id, None)
    elif event == "PermissionDenied":
        j.append("classifier-denied", tool=tool, shape=redacted, inputDigest=hashed)
    elif event == "Stop":
        message = p.get("last_assistant_message")
        question = "uncertain" if not isinstance(message, str) or not message.strip() else "yes" if "?" in message else "no"
        import stasis_control as control
        recorded = (j.append("turn-ended", question=question) if control.mode() == "off"
                    else control.stop_event(j, question))
        calls.clear()
        return recorded
    elif event == "UserPromptSubmit":
        text = p.get("prompt")
        if p.get("_runtime", "claude-code") == "claude-code" and isinstance(text, str) and not text.startswith("<task-notification>"):
            j.witness()
            if re.search(r"\b(stuck|status|progress|still there)\b", text, re.I):
                j.append("steward-ping")
        calls.clear()
    elif event == "SessionEnd":
        for opened in opens:
            j.append("prompt-closed", closedBy="unknown",
                     correlation=correlation(opened["incidentId"], "low", "none"))
            j.gap("unknown-close", opened["openedAt"]["wall"], j.now["wall"])
        opens.clear()
        j.append("session-ended")
    elif event in {"HookError", "StopFailure"}:
        j.gap("hook-error")


def exception_record(record):
    data = record.get("attachment") or record
    if not isinstance(data, dict):
        return None
    kind = data.get("hook_event_name") or data.get("subtype") or data.get("type")
    source = {"hook_cancelled": "hook_cancelled", "hook_error": "hook_error",
              "hook-error": "hook_error", "StopFailure": "stop_failure",
              "stop_failure": "stop_failure"}.get(kind)
    if source is None:
        return None
    name = data.get("hookName") or ("StopFailure" if source == "stop_failure" else "unknown")
    # Hook identifiers enter a single context line; prohibit markup/newline injection.
    name = re.sub(r"[^A-Za-z0-9_.:-]", "_", str(name))[:160] or "unknown"
    command = data.get("command")
    key = digest([source, name, command])
    return key, {"source": source, "hookName": name,
                 "command": shape(command) if command is not None else None,
                 "durationMs": number(data.get("durationMs")), "timeoutMs": number(data.get("timeoutMs")), "count": 1}


def transcript(j):
    deadline_check()
    path = j.payload.get("transcript_path")
    if not isinstance(path, str) or not path:
        j.gap("transcript-path-absent")
        return
    key = digest(path)
    cursors = j.state["transcripts"]
    try:
        deadline_check()
        with open(path, "rb") as stream:
            stat = os.fstat(stream.fileno())
            identity = [stat.st_dev, stat.st_ino]
            cursor = cursors.get(key)
            baseline = cursor is None
            if cursor is not None and (cursor["identity"] != identity or cursor["offset"] > stat.st_size):
                baseline = True
                j.gap("transcript-discontinuity")
            if baseline:
                if cursor is not None or j.state.get("transcriptHistoryLost"):
                    j.gap("transcript-cursor-lost")
                # Preserve historical evidence without replaying it into context.
                # `baselineEnd` persists with the cursor: a scan stopped by its budget resumes with
                # everything before it still historical, so old exceptions never alert as new.
                cursor = {"offset": 0, "identity": identity, "partial": False, "baselineEnd": stat.st_size}
                if stat.st_size > BASELINE_TAIL_BYTES:
                    # A first scan reads only the transcript's tail: everything before it is
                    # historical by definition, so skipping it costs the baseline exception counts
                    # of that older stretch (they would only have been marked baseline) and nothing else.
                    stream.seek(stat.st_size - BASELINE_TAIL_BYTES)
                    stream.readline()  # drop the partial line the seek landed in
                    cursor["offset"] = stream.tell()
                    j.state["baselineSkippedBytes"] = cursor["offset"]
                cursors[key] = cursor
            baseline_end = cursor.get("baselineEnd", 0)
            stream.seek(cursor["offset"])
            batch = {}
            for count, raw in enumerate(stream):
                if count % 64 == 63:
                    # Breaks, never raises: the cutoff sits DEADLINE_FINISH_RESERVE_S before the
                    # deadline, and stopping here still saves the cursor so the next call resumes.
                    if time.monotonic() >= min(START + SCAN_UNTIL,
                                               DEADLINE_AT - DEADLINE_FINISH_RESERVE_S):
                        stops = j.state.setdefault("scanStops", {"count": 0})
                        stops.update(count=stops["count"] + 1, wall=wall(), offset=cursor["offset"],
                                     size=stat.st_size)
                        break
                at = cursor["offset"]
                cursor["offset"] += len(raw)
                partial = not raw.endswith(b"\n")
                if cursor["partial"] or partial:
                    if not cursor["partial"]:
                        j.gap("transcript-partial-record")
                    cursor["partial"] = partial
                    continue
                try:
                    record = json.loads(raw)
                    item = exception_record(record) if isinstance(record, dict) else None
                except (ValueError, TypeError):
                    j.gap("transcript-invalid-record")
                    continue
                if item:
                    item_key, exc = item
                    historical = at < baseline_end
                    if (item_key, historical) in batch:
                        exc["count"] += batch[(item_key, historical)]["count"]
                    batch[(item_key, historical)] = exc
            for (item_key, historical), exc in batch.items():
                if historical:
                    exc["baseline"] = True
                j.append("harness-exception", exception=exc)
                if exc["source"] in {"hook_error", "stop_failure"}:
                    j.gap("hook-error")
                entry = j.state["exceptions"].setdefault(item_key, {"count": 0, "notifiedCount": 0, "noticeAt": 0})
                entry["count"] += exc["count"]
                entry["exception"] = exc
                if historical:
                    entry.update(baselineCount=entry["count"], notifiedCount=entry["count"], noticeAt=0)
    except OSError:
        j.gap("transcript-unreadable")


def relay(j):
    deadline_check()
    # gate-live-inject's verified transport is PostToolUse. UserPromptSubmit's
    # plain-text transport and PreToolUse JSON are the hooks manifest's ABI.
    event = j.payload.get("hook_event_name")
    if event not in {"PostToolUse", "PreToolUse", "UserPromptSubmit"}:
        return None
    lines = []
    for entry in j.state["exceptions"].values():
        deadline_check()
        # Rate limiting and doubling count only occurrences past the baseline.
        baseline = entry.get("baselineCount", 0)
        total, sent, at = entry["count"] - baseline, entry["notifiedCount"] - baseline, entry["noticeAt"]
        if total <= sent or (sent and time.time() - at < 1800 and total < sent * 2):
            continue
        exc = entry["exception"]
        duration = exc["durationMs"] if exc["durationMs"] is not None else "unknown"
        timeout = exc["timeoutMs"] if exc["timeoutMs"] is not None else "unknown"
        lines.append(f'harness exception: `{exc["hookName"]}` timed out (`{duration}` ms against `{timeout}` ms) ×{total - sent} since the last notice. Investigate and fix it now, or dispatch a subagent to.')
        entry.update(notifiedCount=entry["count"], noticeAt=time.time())
    if not lines:
        return None
    context = "\n".join(lines)
    if event == "UserPromptSubmit":
        return context
    return json.dumps({"hookSpecificOutput": {"hookEventName": event, "additionalContext": context}})


def main():
    global _RAW_STDIN
    _RAW_STDIN = sys.stdin.read()
    payload = json.loads(_RAW_STDIN)
    deadline_check()
    if not isinstance(payload, dict):
        return
    # Runtime comes from the registered command, never from quoted tool input.
    runtime = "codex" if "--runtime=codex" in sys.argv else "claude-code"
    payload["_runtime"] = runtime
    if runtime == "codex":
        payload["prompt_id"] = payload.get("turn_id")
    session = payload.get("session_id")
    if not isinstance(session, str) or not session or session in {".", ".."} or not re.fullmatch(r"[A-Za-z0-9._-]+", session):
        return
    root = Path(os.environ.get("STASIS_JOURNAL_ROOT") or Path(os.environ.get("CLAUDE_PROJECT_DIR") or Path(__file__).resolve().parents[2]) / ".eprfs/status/stasis")
    repo = Path(os.environ.get("CLAUDE_PROJECT_DIR") or Path(__file__).resolve().parents[2])
    # Package-owned hook; host-local transport is shared with the coordinator.
    sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "genesis/agentic"))
    import stasis_control as control
    if payload.get("hook_event_name") == "SessionStart":
        control.set_hook_deadline(DEADLINE_AT)
        result = control.session_start(repo, root, session)
        print(result)
        return
    if "--rewake" in sys.argv:
        # This registration must never journal a second Stop.
        raise SystemExit(control.rewake(repo, root, payload))
    control.set_hook_deadline(DEADLINE_AT)
    deadline_check()
    directory = root / session
    directory.mkdir(parents=True, exist_ok=True, mode=0o700)
    output, normalized = None, None
    with (directory / "journal.lock").open("a") as lock:
        try:
            lock_journal(lock, control.mode() == "live")
        except LockBusy:
            record_early_stop(directory, "journal-lock-busy", lockWaitS=LOCK_WAIT_S)
            return
        j = Journal(directory, payload)
        try:
            if runtime == "codex" and not j.state.get("codexCoverageRecorded"):
                j.gap("codex-notification-human-denial-and-presence-unobserved")
                j.state["codexCoverageRecorded"] = True
            if payload.get("hook_event_name") == "Notification" and payload.get("notification_type") == "idle_prompt":
                # Probe 20261030T162945Z: arrives ~60 s after Stop, never while
                # a dialog is open. Evidence only: no witness, inferred close,
                # transcript scan or relay. Slice 5's native fold owns silence
                # timing independently of notifications; no Python timer.
                j.append("idle-prompt")
            else:
                if control.mode() == "live" and control.question_answered(payload):
                    j.witness()
                normalized = map_event(j)
                if normalized is None:
                    normalized = {"hookEvent": payload.get("hook_event_name"), "agentId": j.agent,
                                  "tool": payload.get("tool_name"),
                                  "shape": shape((payload.get("tool_input") or {}).get("command"))}
                if payload.get("hook_event_name") == "Stop":
                    j.state["stasisStop"] = {"seq": normalized["seq"],
                        "messageDigest": hashlib.sha256(str(payload.get("last_assistant_message")).encode()).hexdigest()}
                elif payload.get("hook_event_name") in {"PreToolUse", "PostToolUse", "UserPromptSubmit", "SessionEnd"}:
                    j.state.pop("stasisStop", None)
                transcript(j)
                output = relay(j)
        except InnerDeadlineExceeded:
            say_deadline("before the journal commit", directory)
            return
        except Exception:
            # Never persist the exception text: it can contain raw tool arguments.
            j.gap("adapter-error")
        # Once the read and decision phases are done the commit always runs, even past the inner
        # deadline: the transcript cursor must advance, or a loaded device would rescan the same
        # stretch on every call and never progress. The commit is short (DEADLINE_FINISH_RESERVE_S).
        j.save()
    # Native decide may append to events.jsonl: never call it while holding
    # journal.lock. An inert result cannot deliver pending control context.
    try:
        if time.monotonic() >= DEADLINE_AT:
            # Nothing is decided yet: skip the decision. The relay state above is committed,
            # so its output still prints below.
            raise InnerDeadlineExceeded()
        # From here a decision may be recorded (a park, a stall closed by it) before it returns:
        # whatever it returns must be printed, so no later check may raise.
        disarm()
        action = (control.live_hook(repo, root, payload, normalized or {})
                  if not (normalized or {}).get("humanAnswering") and (
                      runtime == "claude-code" or payload.get("hook_event_name") in
                      {"PostToolUse", "UserPromptSubmit"}) else None)
        if action:
            if output and payload.get("hook_event_name") in {"PostToolUse", "UserPromptSubmit"}:
                event = payload["hook_event_name"]
                if event == "UserPromptSubmit":
                    action = output + "\n" + action
                else:
                    old = json.loads(output)["hookSpecificOutput"]["additionalContext"]
                    current = json.loads(action)["hookSpecificOutput"]["additionalContext"]
                    action = control.context(event, old + "\n" + current)
            output = action
            if payload.get("hook_event_name") == "PermissionRequest":
                # The deny reaches the harness first; the bookkeeping's lock and fsync come after,
                # and its failure cannot cost the decision.
                print(output, flush=True)
                output = None
                try:
                    iid = normalized["correlation"]["incidentId"]
                    with (directory / "journal.lock").open("a") as lock:
                        lock_journal(lock, control.mode() == "live")
                        j = Journal(directory, payload)
                        j.gap("native-park-fold-pending")
                        j.state["openPrompts"][j.agent] = [o for o in j.state["openPrompts"].get(j.agent, []) if o["incidentId"] != iid]
                        j.save()
                except Exception:
                    pass
    except InnerDeadlineExceeded:
        say_deadline("before the decision", directory)
    except Exception:
        pass
    if output:
        print(output)


def _early_dir():
    """Best-effort journal directory for an early-stop record when main() never got that far."""
    try:
        payload = json.loads(_RAW_STDIN) if _RAW_STDIN else {}
        root = Path(os.environ.get("STASIS_JOURNAL_ROOT") or Path(os.environ.get("CLAUDE_PROJECT_DIR") or Path(__file__).resolve().parents[2]) / ".eprfs/status/stasis")
        directory = root / payload["session_id"]
        return directory if re.fullmatch(r"[A-Za-z0-9._-]+", payload["session_id"]) and directory.is_dir() else None
    except Exception:
        return None


if __name__ == "__main__":
    try:
        main()
    except InnerDeadlineExceeded:
        say_deadline("before the journal opened", _early_dir())
    except Exception:
        pass  # Fail open even when no safe journal append is possible.
