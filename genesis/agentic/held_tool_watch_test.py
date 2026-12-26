"""held-tool-watch: a tool call pending past a bound is seen from outside its session.

Run (from the repository root): python3 -m unittest genesis/agentic/held_tool_watch_test.py
"""
import base64
import contextlib
import io
import json
import os
import re
import runpy
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

HERE = Path(__file__).resolve().parent
os.environ["BERTH_UNDER_TEST"] = "1"
W = runpy.run_path(str(HERE / "bin/held-tool-watch"))
BERTH = runpy.run_path(str(HERE / "bin/berth"))
Berth = BERTH["Berth"]

SESSION = "0123abcd-aaaa-bbbb-cccc-000000000001"


def blob_id(data):
    """A blob's object id, computed here so the X2 fixtures do not borrow the code under test."""
    import hashlib
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()
T0 = 1_800_000_000.0
MANIFEST_SKIPS = (".claude", ".git", ".superpowers", ".worktrees", "local-dev", "node_modules")
_DISK_MANIFESTS = {}


def disk_manifests(top):
    """The build manifests a checkout holds on disk, described as an expectation lists them; walked
    here (as manifest-utils.mjs discoverManifests walks) so the fixtures do not borrow the code."""
    top = str(top)
    if top not in _DISK_MANIFESTS:
        rows = []
        for here, dirs, files in os.walk(top):
            dirs[:] = sorted(d for d in dirs if d not in MANIFEST_SKIPS
                             and not os.path.islink(os.path.join(here, d)))
            path = os.path.join(here, "build-manifest.json")
            if "build-manifest.json" in files and not os.path.islink(path):
                mode = "100755" if os.stat(path).st_mode & 0o100 else "100644"
                rows.append({"path": os.path.relpath(path, top), "mode": mode,
                             "oid": blob_id(Path(path).read_bytes())})
        _DISK_MANIFESTS[top] = sorted(rows, key=lambda row: row["path"])
    return _DISK_MANIFESTS[top]


def iso(t):
    import datetime
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")


def use(tool_id, name, at, **inputs):
    return json.dumps({"type": "assistant", "timestamp": iso(at), "message": {"content": [
        {"type": "tool_use", "id": tool_id, "name": name, "input": inputs}]}})


def result(tool_id, at):
    return json.dumps({"type": "user", "timestamp": iso(at), "message": {"content": [
        {"type": "tool_result", "tool_use_id": tool_id, "content": "ok"}]}})


class HeldToolTestCase(unittest.TestCase):
    def setUp(self):
        super().setUp()
        clean_env = {key: value for key, value in os.environ.items()
                     if not key.startswith("HELD_TOOL_")}
        held_tool_env = mock.patch.dict(os.environ, clean_env, clear=True)
        held_tool_env.start()
        self.addCleanup(held_tool_env.stop)


class CarrierRecordArgvContractTest(HeldToolTestCase):
    def test_fixture_is_generated_by_the_watchers_real_argv_builder(self):
        attestation = {
            "inputsHash": "closure-a",
            "builtAt": "2026-01-02T03:04:00Z",
            "agentId": "agent-key",
        }
        cases = []
        for name, exit_status in (("green", 0), ("red-with-attestation", 1),
                                  ("signal-exit", -15)):
            argv = W["_carrier_record_argv"](
                "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "closure-a",
                "0123456789abcdef0123456789abcdef01234567", exit_status,
                "2026-01-02T03:05:00Z", attestation, None)
            cases.append({"name": name, "argv": argv[1:]})
        for stopped in ("yield", "switch-off", "deadline", "supervision"):
            argv = W["_carrier_record_argv"](
                "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "closure-a",
                "0123456789abcdef0123456789abcdef01234567", -15,
                "2026-01-02T03:05:00Z", None, stopped)
            cases.append({"name": f"stopped-{stopped}", "argv": argv[1:]})
        argv = W["_carrier_record_argv"](
            "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "closure-a",
            "0123456789abcdef0123456789abcdef01234567", 1,
            "2026-01-02T03:05:00Z", None, None)
        cases.append({"name": "failed-attestation-read", "argv": argv[1:]})
        fixture = (HERE.parents[1] / "elohim/eprfs/epr-cli/tests/fixtures/"
                   "carrier-record-argv.json")
        self.assertEqual(json.loads(fixture.read_text()), cases)


class Fixture(HeldToolTestCase):
    def setUp(self):
        super().setUp()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.transcripts = self.root / "projects"
        (self.transcripts / "proj").mkdir(parents=True)
        self.main = self.transcripts / "proj" / f"{SESSION}.jsonl"
        self.stasis = self.root / "stasis"
        self.state = self.root / "state"

    def write(self, *lines, path=None, tail=""):
        (path or self.main).write_text("\n".join(lines) + "\n" + tail)

    def scan(self, now, bound=120):
        return W["scan"]([SESSION], str(self.transcripts), bound, now, str(self.stasis))


class ScanTest(Fixture):
    def test_dangling_bash_past_bound_reported_and_under_bound_not(self):
        self.write(use("t1", "Bash", T0, command="git rebase --exec x"))
        self.assertEqual(self.scan(T0 + 100), [])
        held = self.scan(T0 + 7000)
        self.assertEqual([(h["tool"], h["agent"], h["pendingS"]) for h in held], [("Bash", "main", 7000)])

    def test_matched_call_not_reported(self):
        self.write(use("t1", "Bash", T0, command="ls"), result("t1", T0 + 1))
        self.assertEqual(self.scan(T0 + 7000), [])

    def test_long_running_tools_not_reported(self):
        self.write(use("a", "Bash", T0, command="sleep 900", run_in_background=True),
                   use("b", "Agent", T0, prompt="x"), use("c", "Monitor", T0, command="tail -f x"),
                   use("d", "Bash", T0, command="make", timeout=600000))
        self.assertEqual(self.scan(T0 + 300), [])  # d is within its own 600 s timeout
        self.assertEqual([h["toolUseId"] for h in self.scan(T0 + 700)], ["d"])  # past timeout + grace

    def test_subagent_dangling_call_reported_under_its_agent_id(self):
        sub = self.transcripts / "proj" / SESSION / "subagents"
        sub.mkdir(parents=True)
        self.write(use("m", "Bash", T0, command="ls"), result("m", T0 + 1))
        self.write(use("s1", "Bash", T0, command="rm x"), path=sub / "agent-a1b2.jsonl")
        held = self.scan(T0 + 500)
        self.assertEqual([(h["agent"], h["toolUseId"]) for h in held], [("a1b2", "s1")])

    def test_a_torn_last_record_is_unknown_this_pass_not_pending(self):
        # The torn record may be the very result that resolves t1.
        self.write(use("t1", "Bash", T0, command="ls"), tail='{"type": "user", "message": {"content": [{"ty')
        self.assertEqual(self.scan(T0 + 500), [])
        self.write(use("t1", "Bash", T0, command="ls"))
        self.assertEqual(len(self.scan(T0 + 500)), 1)

    def test_resumption_is_never_read_from_a_tail_that_does_not_reach_the_call(self):
        since = W["rfc3339"](T0)
        self.write(use("held", "Bash", T0, command="ls"),
                   *[use(f"f{i}", "Read", T0 + 1 + i, file_path="/x" * 200) for i in range(600)],
                   *[result(f"f{i}", T0 + 1000 + i) for i in range(600)])
        # Reaching back, the tail grows for this file until it holds the call: still pending.
        self.assertIs(W["still_pending"](str(self.transcripts), SESSION, "main", "Bash", since), True)
        # Capped short of it: unknown, never "resumed".
        self.assertIsNone(W["still_pending"](str(self.transcripts), SESSION, "main", "Bash", since,
                                             tail_bytes=W["FIRST_TAIL_BYTES"]))
        self.write(use("held", "Bash", T0, command="ls"), result("held", T0 + 50))
        self.assertIs(W["still_pending"](str(self.transcripts), SESSION, "main", "Bash", since), False)

    def test_cause_is_approval_evidence_only_with_a_journal_entry(self):
        self.write(use("t1", "Bash", T0, command="ls"))
        self.assertEqual(self.scan(T0 + 500)[0]["cause"], "unknown")
        journal = self.stasis / SESSION
        journal.mkdir(parents=True)
        (journal / "events.jsonl").write_text(json.dumps(
            {"kind": "permission-requested", "source": {"precedingToolUseId": "other"}}) + "\n")
        self.assertEqual(self.scan(T0 + 500)[0]["cause"], "unknown")
        (journal / "events.jsonl").write_text(json.dumps(
            {"kind": "permission-requested", "source": {"precedingToolUseId": "t1"}}) + "\n")
        self.assertEqual(self.scan(T0 + 500)[0]["cause"], "approval-evidence")

    def test_redaction_masks_token_like_strings(self):
        shape = W["redact"]("curl -H 'Authorization: Bearer abc123' https://x.io/a?key=SECRET "
                            "ghp_abcdefghijklmnop1234 PASSWORD=hunter2")
        for leaked in ("abc123", "SECRET", "ghp_abcdefghij", "hunter2"):
            self.assertNotIn(leaked, shape)
        self.assertLessEqual(len(W["redact"]("x" * 500)), 80)

    def test_a_long_transcript_costs_a_small_tail_and_an_old_one_nothing(self):
        filler = [use(f"f{i}", "Read", T0 - 5000 + i, file_path="/x" * 200) for i in range(3000)]
        filler += [result(f"f{i}", T0 - 4000 + i) for i in range(3000)]
        self.write(*filler, use("held", "Bash", T0, command="ls"))
        size = self.main.stat().st_size
        self.assertGreater(size, 2 * 1024 * 1024)
        budget = W["Budget"]()
        held = W["scan"]([SESSION], str(self.transcripts), 120, T0 + 500, str(self.stasis), budget=budget)
        self.assertEqual([h["toolUseId"] for h in held], ["held"])
        self.assertEqual(budget.read, W["FIRST_TAIL_BYTES"])
        old = T0 - 3 * 86400
        os.utime(self.main, (old, old))
        budget = W["Budget"]()
        with mock.patch.dict(W["scan"].__globals__,
                             {"time": SimpleNamespace(time=lambda: T0)}):
            self.assertEqual(W["scan"]([SESSION], str(self.transcripts), 120, T0 + 500, budget=budget), [])
        self.assertEqual(budget.read, 0)

    def test_one_huge_last_record_grows_the_tail_for_that_file_only(self):
        self.write(use("held", "Bash", T0, command="x" * (600 * 1024)))
        budget = W["Budget"]()
        held = W["scan"]([SESSION], str(self.transcripts), 120, T0 + 500, budget=budget)
        self.assertEqual([h["toolUseId"] for h in held], ["held"])
        self.assertLess(budget.read, 4 * self.main.stat().st_size)

    def test_the_pass_budget_stops_reading_with_one_line(self):
        other = "0123abcd-aaaa-bbbb-cccc-000000000002"
        self.write(use("t1", "Bash", T0, command="ls"))
        self.write(use("t2", "Bash", T0, command="ls"), path=self.transcripts / "proj" / f"{other}.jsonl")
        lines = []
        budget = W["Budget"](self.main.stat().st_size)
        held = W["scan"]([SESSION, other], str(self.transcripts), 120, T0 + 500, budget=budget,
                         warn=lines.append)
        self.assertEqual(len(held), 1)
        self.assertEqual(len(lines), 1)
        self.assertIn("read budget", lines[0])

    def test_cli_exit_codes(self):
        sessions = self.root / "s.json"
        sessions.write_text(json.dumps({"moorings": [{"session": SESSION}]}))
        self.write(use("t1", "Bash", T0, command="ls"))
        args = ["scan", "--transcripts", str(self.transcripts), "--sessions-json", str(sessions),
                "--stasis-root", str(self.stasis)]
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(W["main"](args + ["--now", str(T0 + 500)]), 3)
            self.assertEqual(W["main"](args + ["--now", str(T0 + 5)]), 0)
        self.assertIn("0123abcd  main  Bash  500s  cause: unknown", out.getvalue())


def status_json(*incidents):
    """What `epr session stasis status --json` prints: incidents are (session, id) pairs."""
    sessions = {}
    for session, incident in incidents:
        sessions.setdefault(session, []).append(
            {"id": incident, "stallClass": "silence", "state": "open", "ageSeconds": 500})
    return json.dumps({"sessions": [{"session": k, "openIncidents": v} for k, v in sessions.items()]})


class NoStateDir(HeldToolTestCase):
    def tearDown(self):
        self.assertFalse(Path(W["REPO_ROOT"], ".eprfs/status/held-tool-watch").exists())
        self.assertFalse(Path(W["main_checkout"](W["REPO_ROOT"]), ".eprfs/status/held-tool-watch").exists())


CID_NEW = "bafyreinewnewnewnewnewnewnewnewnewnewnewnewnewnewnewnewnew"
CID_OLD = "bafyreioldoldoldoldoldoldoldoldoldoldoldoldoldoldoldoldold"
CID_BRIT = "bafyreibritbritbritbritbritbritbritbritbritbritbritbritbrit"
CID_BRIT2 = "bafyreibrittwobrittwobrittwobrittwobrittwobrittwobrittwobr"
CID_EPR2 = "bafyreieprtwoeprtwoeprtwoeprtwoeprtwoeprtwoeprtwoeprtwoeprt"
HELP_NEW = ("epr session stasis fold ...\nepr session stasis observe --session ID --source watcher:NAME "
            "--tool NAME [--pending-since RFC3339] [--agent ID] [--journal-root DIR]\n")
HELP_OLD = "epr session stasis fold ...\nepr session stasis status ...\n"


class ObserveFixture(Fixture, NoStateDir):
    """`observe`: one pass through the TARGET session's own pinned epr, faked as executables in a
    temporary bin-store; the real journals and the real store are never touched."""

    def setUp(self):
        super().setUp()
        self.store = self.root / "bin-store"
        self.log = self.root / "calls.jsonl"
        for cid, help_text in ((CID_NEW, HELP_NEW), (CID_OLD, HELP_OLD)):
            self.fake_epr(cid, help_text)
        self.sessions = self.root / "s.json"
        self.sessions.write_text(json.dumps({"moorings": [{"session": SESSION}]}))
        self.lines = []

    def fake_epr(self, cid, help_text):
        """An executable that logs its argv and answers `--help` with help_text; an old one (no
        `stasis observe` in its help) refuses `observe` the way the real pre-observe epr does."""
        binary = self.store / "epr" / cid / "epr"
        binary.parent.mkdir(parents=True)
        knows = "stasis observe" in help_text
        binary.write_text(f"""#!/usr/bin/env python3
import json, sys
with open({str(self.log)!r}, "a") as f:
    f.write(json.dumps({{"cid": {cid!r}, "argv": sys.argv[1:]}}) + "\\n")
if "--help" in sys.argv:
    sys.stdout.write({help_text!r}); sys.exit(0)
if sys.argv[1:4] == ["session", "stasis", "status"]:
    session = sys.argv[sys.argv.index("--session") + 1]
    try:
        with open({str(self.root / "open-incidents.json")!r}) as f:
            ids = json.load(f).get(session, [])
    except FileNotFoundError:
        ids = []
    print(json.dumps({{"sessions": [{{"session": session, "openIncidents": [
        {{"id": i, "stallClass": "silence", "state": "open", "ageSeconds": 1}} for i in ids]}}]}}))
    sys.exit(0)
if sys.argv[1:4] == ["session", "stasis", "observe"]:
    if not {knows!r}:
        sys.stderr.write("epr session stasis: unexpected stasis argument --source\\n"); sys.exit(1)
    print(json.dumps({{"recorded": True}})); sys.exit(0)
sys.exit(9)
""")
        binary.chmod(0o755)

    def pin(self, session=SESSION, cid=CID_NEW, raw=None):
        sessions = self.store / "epr" / "sessions"
        sessions.mkdir(parents=True, exist_ok=True)
        (sessions / session).write_text(raw if raw is not None else json.dumps(
            {"cid": cid, "session": session, "pinnedAt": "2026-11-25T00:00:00Z", "provisional": False}))

    def calls(self):
        if not self.log.exists():
            return []
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def observes(self):
        return [c for c in self.calls() if c["argv"][:3] == ["session", "stasis", "observe"]]

    def run_main(self, now, extra=()):
        args = ["observe", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--bin-store", str(self.store), "--now", str(now),
                *extra]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = W["main"](args)
        return code, out.getvalue().splitlines(), err.getvalue().splitlines()


class ObserveTest(ObserveFixture):
    def test_pending_past_the_threshold_makes_exactly_one_observe_with_the_right_argv(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))
        code, out, err = self.run_main(T0 + 200)
        self.assertEqual((code, out, err), (0, [], []))
        observes = self.observes()
        self.assertEqual(len(observes), 1)
        self.assertEqual(observes[0]["cid"], CID_NEW)
        self.assertEqual(observes[0]["argv"], [
            "session", "stasis", "observe", "--session", SESSION, "--source", "watcher:held-tool",
            "--tool", "Bash", "--pending-since", W["rfc3339"](T0), "--journal-root", str(self.stasis)])

    def test_a_repeat_run_names_the_same_pending_since_so_the_native_side_folds_one_incident(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))
        self.run_main(T0 + 200)
        self.run_main(T0 + 900)
        since = {tuple(c["argv"][c["argv"].index("--pending-since") + 1:][:1]) for c in self.observes()}
        self.assertEqual(since, {(W["rfc3339"](T0),)})

    def test_a_subagent_call_carries_its_agent_id(self):
        self.pin()
        sub = self.transcripts / "proj" / SESSION / "subagents"
        sub.mkdir(parents=True)
        self.write(use("m", "Bash", T0, command="ls"), result("m", T0 + 1))
        self.write(use("s1", "Read", T0 + 10, file_path="/x"), path=sub / "agent-a1b2.jsonl")
        self.run_main(T0 + 500)
        [only] = self.observes()
        self.assertEqual(only["argv"][only["argv"].index("--agent") + 1], "a1b2")
        self.assertEqual(only["argv"][only["argv"].index("--tool") + 1], "Read")

    def test_pending_under_the_threshold_makes_no_call(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))
        self.assertEqual(self.run_main(T0 + 60), (0, [], []))
        self.assertEqual(self.calls(), [])

    def test_a_resolved_call_makes_no_call(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"), result("t1", T0 + 1))
        self.assertEqual(self.run_main(T0 + 7000), (0, [], []))
        self.assertEqual(self.calls(), [])

    def test_a_session_pinned_to_an_epr_without_the_verb_is_not_written_and_one_line_says_so(self):
        self.pin(cid=CID_OLD)
        self.write(use("t1", "Bash", T0, command="ls"))
        code, out, err = self.run_main(T0 + 200)
        self.assertEqual(code, 0)
        self.assertEqual(out, [f"held-tool-watch: session {SESSION} runs an epr without stasis observe; "
                               "not observed"])
        self.assertEqual(err, [])
        self.assertEqual(self.observes(), [])
        self.assertEqual([c["argv"] for c in self.calls()], [["session", "stasis", "--help"]])
        self.assertFalse(self.stasis.exists())

    def test_the_writer_is_the_target_sessions_pin_not_the_newest_epr(self):
        other = "0123abcd-aaaa-bbbb-cccc-000000000002"
        self.sessions.write_text(json.dumps({"moorings": [{"session": SESSION}, {"session": other}]}))
        self.pin(cid=CID_OLD)
        self.pin(session=other, cid=CID_NEW)
        self.write(use("t1", "Bash", T0, command="ls"))
        self.write(use("t2", "Bash", T0, command="ls"), path=self.transcripts / "proj" / f"{other}.jsonl")
        code, out, _ = self.run_main(T0 + 200)
        self.assertEqual(code, 0)
        self.assertEqual([(c["cid"], c["argv"][4]) for c in self.observes()], [(CID_NEW, other)])
        self.assertEqual(len(out), 1)
        self.assertIn(SESSION, out[0])

    def test_an_undeterminable_pin_is_not_written_and_one_line_says_so(self):
        self.write(use("t1", "Bash", T0, command="ls"))
        cases = {
            "no pin file": None,
            "pin names another session": json.dumps({"cid": CID_NEW, "session": "someone-else"}),
            "pin has no valid cid": json.dumps({"cid": "../../bin/sh", "session": SESSION}),
            "unreadable pin": "{not json",
            "absent": json.dumps({"cid": "bafyreiabsentabsentabsentabsentabsent", "session": SESSION}),
        }
        for why, raw in cases.items():
            with self.subTest(why):
                pin = self.store / "epr" / "sessions" / SESSION
                if raw is None:
                    pin.unlink(missing_ok=True)
                else:
                    self.pin(raw=raw)
                code, out, err = self.run_main(T0 + 200)
                self.assertEqual((code, err), (0, []))
                self.assertEqual(len(out), 1)
                self.assertTrue(out[0].startswith(f"held-tool-watch: session {SESSION} has no determinable "
                                                  "epr pin ("), out[0])
                self.assertIn(why, out[0])
                self.assertTrue(out[0].endswith("; not observed"))
        self.assertEqual(self.calls(), [])

    def test_no_bin_store_at_all_writes_nothing(self):
        self.write(use("t1", "Bash", T0, command="ls"))
        resolve = []

        def runner(argv, timeout=60):
            resolve.append(argv)
            return 1, "", "epr: no bin-store"
        args = ["observe", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--now", str(T0 + 200)]
        with contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(W["main"](args, runner=runner), 0)
        self.assertEqual(resolve, [["epr", "bin", "resolve", "--tool", "epr", "--json"]])
        self.assertIn("(no bin-store); not observed", out.getvalue())

    def test_the_bin_store_comes_from_the_native_resolve_path(self):
        path = str(self.store / "epr" / CID_NEW / "epr")
        root = W["native_bin_store"](lambda argv, timeout=60: (0, json.dumps({"path": path}), ""))
        self.assertEqual(root, str(self.store))

    def test_a_malformed_transcript_exits_non_zero_with_one_line_and_no_call(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"), "this is not json", use("t2", "Bash", T0, command="ls"))
        code, out, err = self.run_main(T0 + 200)
        self.assertEqual(code, 1)
        self.assertEqual(out, [])
        self.assertEqual(len(err), 1)
        self.assertTrue(err[0].startswith("held-tool-watch: ValueError: malformed transcript"), err[0])
        self.assertEqual(self.calls(), [])

    def test_a_failing_observe_is_one_stderr_line_and_exit_1_never_2(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))

        def runner(argv, timeout=60):
            if "--help" in argv:
                return 0, HELP_NEW, ""
            return 101, "", "thread main panicked\nat journal.rs"
        code = W["observe_pass"](W["scan"]([SESSION], str(self.transcripts), 120, T0 + 200), str(self.stasis),
                                 str(self.store), runner=runner, say=self.fail, warn=self.lines.append)
        self.assertEqual(code, 1)
        self.assertEqual(self.lines, [f"held-tool-watch: observe for session {SESSION} failed (exit 101): "
                                      "thread main panicked at journal.rs"])

    def test_a_session_without_a_journal_is_one_line_not_a_failure(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))

        def runner(argv, timeout=60):
            if "--help" in argv:
                return 0, HELP_NEW, ""
            return 2, "", f"epr session stasis: no journal for session {SESSION}\n"
        said = []
        failed = W["observe_pass"](W["scan"]([SESSION], str(self.transcripts), 120, T0 + 200), str(self.stasis),
                                   str(self.store), runner=runner, say=said.append, warn=self.fail)
        self.assertEqual((failed, said), (0, [W["NO_JOURNAL_LINE"].format(session=SESSION)]))

    def test_any_internal_error_is_one_line_and_exit_1(self):
        for argv in (["bogus"], ["observe", "--sessions-json", str(self.root / "missing.json")]):
            with self.subTest(argv=argv), contextlib.redirect_stderr(io.StringIO()) as err:
                self.assertEqual(W["main"](argv), 1)
                self.assertEqual(len(err.getvalue().strip().splitlines()), 1)


def stage_carried(path, project, commit, closure, success, **extra):
    """F3: the stage gate-runner writes for its carrier (writeCarryStage, gate-runner.mjs)."""
    entry = {"v": 1, "outcome": "verdict", "project": project, "commit": commit, "closure": closure,
             "success": success, "seconds": 1, "cost": None, "jobs": None, "dirty": False,
             "nativeKey": None, "cargoEnv": {}, "endedAt": "2030-01-01T00:00:00Z"}
    entry.update(extra)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(json.dumps(entry) + "\n")


class CarryFixture(Fixture, NoStateDir):
    """`carry` with fake epr/berth/git/node/just calls; no real repository effect is possible."""

    def setUp(self):
        super().setUp()
        self.repo = self.root / "repo"
        (self.repo / ".worktrees").mkdir(parents=True)
        self.pool = self.root / "cargo-pool"
        (self.pool / "family").mkdir(parents=True)
        self.tmp = self.root / "held-tool-closure-fixture"
        self.tmp.mkdir()

        @contextlib.contextmanager
        def execution_root():
            yield str(self.tmp)

        closure_patch = mock.patch.dict(W["cmd_carry"].__globals__, {
            "_closure_execution_root": execution_root,
        })
        closure_patch.start()
        self.addCleanup(closure_patch.stop)
        self.store = self.root / "bin-store"
        self.head = self.store / "epr" / CID_NEW / "epr"
        self.head.parent.mkdir(parents=True)
        self.head.write_text("#!/bin/sh\nexit 99\n")
        self.head.chmod(0o755)
        (self.store / "epr" / "current.json").write_text(json.dumps({"cid": CID_NEW}))
        self.commit = "a" * 40
        self.closure = "b" * 64
        self.now = 1_900_000_000
        self.monotonic = 10_000.0
        clock = SimpleNamespace(time=lambda: self.now, monotonic=lambda: self.monotonic,
                                sleep=lambda _seconds: None)
        clock_patch = mock.patch.dict(W["cmd_carry"].__globals__, {"time": clock})
        clock_patch.start()
        self.addCleanup(clock_patch.stop)
        self.calls = []
        self.room = {"verdict": "admit", "reason": "two seats free"}
        self.holder = None
        self.cargo_holder = None
        self.fetch = 0
        self.computed = self.closure
        self.cargo_configs = {"trusted": None, "candidate": None}
        self.cargo_served = None  # bytes the code root's blob read returns instead of its own
        self.governance = {"changed": False, "paths": []}
        self.governance_reply = None
        self.gate_code = 0
        self.gate_timeout = False
        self.gate_stop = None
        # Ruling 2 of the F3 stop-fix review: after the stop decision the gate still finished green
        # ("green"), or its runner closed the run itself with no gate-stopped record ("self-close").
        self.stop_shortcut = None
        self.preflight_reply = None  # F3 slice 2 (A): a reply, or an exception, for the preflight read
        self.preflight_real = False  # run the real preflight program (see runner)
        self.notice_reply = None  # F3 slice 2 (B): a reply, or an exception, for the stop notice write
        self.gate_settled = True
        self.gate_verdict = True
        self.publish_result = (0, "[gate] eprfs evidence (carried, published after the end check): recorded\n", "")
        self.exited_at = "2030-03-17T17:46:40.123Z"
        self.attestation = {
            "epoch": 3, "commit": self.commit, "success": True,
            "inputsHash": self.closure,
            "builtAt": "2030-03-17T17:45:00.456Z",
            "agentId": "ab" * 32,
        }
        self.attestation_code = 0
        self.record_code = 0
        self.capacity = {"ram": "ok", "room": "admit", "pool": "ok"}
        self.release_failures = 0
        self.claim_replies = []
        self.make_slot = False
        self.commitment = "bafyreiaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        self.misses = [self.miss()]
        # E for the pass, and the trusted reader's answer about it (an empty expectation reads
        # nothing on disk); tests that read real checkouts replace both expectations.
        self.exec_root = "e" * 40
        self.dev_fetch = 0
        self.exec_root_reply = None
        self.expected = {"trusted": self.expectation(manifests=disk_manifests(W["REPO_ROOT"])),
                         "candidate": self.expectation()}
        self.during_gate = None
        self.module_heads = {}
        Path(self.root, W["CARRY_ON_FILE"]).write_text(W["rfc3339"](self.now + 7 * 86400) + "\n")
        self.pool_env = mock.patch.dict(os.environ, {
            "CARGO_TARGET_POOL_ROOT": str(self.pool), "TMPDIR": str(self.tmp),
            "BRIT_BUILD_REF_BIN": str(self.root / "brit-build-ref"),
        })
        self.pool_env.start()
        self.addCleanup(self.pool_env.stop)

    def miss(self, **changes):
        row = {"intent": "bafyreiintentintentintentintentintentintentintentintentintent",
               "event": "bafyreieventeventeventeventeventeventeventeventeventevent",
               "announcer": "did:key:z6MkSIBLING", "change": "change", "commit": self.commit,
               "gitRef": "refs/heads/self/integration", "project": "eprfs", "closure": self.closure,
               "p90S": 100, "waitUntil": self.now + 2000, "carriedBy": []}
        row.update(changes)
        return row

    @staticmethod
    def expectation(rows=(), packages=(), python_roots=(), targets=(), listings=(), recipe_files=(),
                    manifests=()):
        return {"rows": [list(row) for row in rows], "selectors": [], "targets": list(targets),
                "listings": list(listings), "recipeFiles": list(recipe_files),
                "manifests": list(manifests), "manifestSkips": list(MANIFEST_SKIPS),
                "lookups": {"node": {"store": "node_modules/.pnpm", "packages": list(packages)},
                            "python": {"roots": list(python_roots),
                                       "audited": [".claude/scripts/_lib/deadline.py"] if python_roots else [],
                                       "helpers": [".claude/scripts/_lib/deadline.py"] if python_roots else []},
                            "ark": {"root": "elohim/ark", "familyOverride": ".family"},
                            "cargo": {"cwds": [], "configNames": [".cargo/config", ".cargo/config.toml"],
                                      "toolchainNames": ["rust-toolchain", "rust-toolchain.toml"],
                                      "audited": [".cargo/config.toml"]}}}

    def exec_root_answer(self):
        return {"ok": True, "execRoot": self.exec_root, "commit": self.commit,
                "mergeBase": "d" * 40, **self.expected}

    def args(self, **changes):
        values = dict(repo_root=str(self.repo), stasis_root=str(self.stasis), bin_store=str(self.store),
                      now=self.now, carry_deadline_s=None, carry_seat_wait_s=0, parent_pid=None,
                      state="pass", until=None)
        values.update(changes)
        return SimpleNamespace(**values)

    def runner(self, argv, timeout=60, cwd=None, env=None, binary=False):
        argv = [str(v) for v in argv]
        self.calls.append(dict(argv=argv, timeout=timeout, cwd=str(cwd) if cwd else None,
                               env=dict(env) if env is not None else None))
        if "--publish-carried" in argv:
            # E's publisher names the project it was given.
            code, out, err = self.publish_result
            return code, out.replace("[gate] eprfs ", f"[gate] {argv[argv.index('--project') + 1]} "), err
        if argv[:2] == [str(self.head), "peer"]:
            # As the real CLI answers (epr-cli peer.rs render_intents): under --json, --misses
            # prints only the misses list; without it, the whole output, device and misses among
            # its keys. A carry that asked with --misses would see no device and take nothing.
            if "--misses" in argv:
                return 0, json.dumps(self.misses), ""
            return 0, json.dumps({
                "advisory": [], "device": "did:key:z6MkLOCAL", "error": None, "intents": [],
                "maxSkewS": 120, "misses": self.misses, "now": int(self.now or 0),
                "settledMisses": [], "siblingsRead": 1, "siblingsWhy": None,
                "standing": "device", "store": None, "unjoined": [],
            }), ""
        if "claim" in argv and "cargo" in argv:
            return (0 if self.room.get("verdict") == "admit" else 3), json.dumps(self.room), ""
        if "room" in argv and "cargo" in argv:
            room = {"verdict": self.capacity["room"], "reason": "capacity fixture"}
            return 0, json.dumps(room), ""
        if "release" in argv and "cargo" in argv:
            return 0, "released", ""
        if "say" in argv:
            return 0, "", ""
        if "who" in argv and "dev-integration" in argv:
            return 0, json.dumps(self.holder), ""
        if "who" in argv and "cargo" in argv:
            # The real `berth who cargo` prints a list (the lease has several seats).
            rows = self.cargo_holder if isinstance(self.cargo_holder, list) else (
                [] if self.cargo_holder is None else [self.cargo_holder])
            return 0, json.dumps(rows), ""
        if argv[:4] == ["git", "-C", str(self.repo), "fetch"]:
            if argv[-1] == "refs/heads/dev:refs/remotes/origin/dev":
                return self.dev_fetch, "", "dev fetch refused" if self.dev_fetch else ""
            return self.fetch, "", "fetch refused" if self.fetch else ""
        if argv[:4] == ["git", "-C", str(self.repo), "rev-parse"]:
            return 0, self.exec_root + "\n", ""
        if argv[0] == "git" and "rev-parse" in argv and "HEAD^{commit}" in argv:
            if argv[2] in self.module_heads:
                return 0, self.module_heads[argv[2]] + "\n", ""
            return 128, "", "not a module checkout"
        if argv[0].endswith("ram-guard"):
            return (0, "RAM-GUARD  OK\n", "") if self.capacity["ram"] == "ok" else (3, "RAM-GUARD  HARD\n", "")
        if argv[:2] == ["bash", "-c"] and argv[3] == W["POOL_PRESSURE_LABEL"]:
            if self.capacity["pool"] in ("ok", "warn", "critical", "unknown"):  # the words the real probe prints, with exit 0
                return 0, f"status={self.capacity['pool']}\n", ""
            return 3, "Volume: fixture (status=hard)\n", ""
        if "ls-tree" in argv:
            # The legacy carry's two reads of .cargo/config.toml: the code root's HEAD and the
            # candidate commit; by default neither holds one.
            data = self.cargo_configs["trusted" if argv[2] == str(W["REPO_ROOT"]) else "candidate"]
            if data is None:
                return 0, "", ""
            return 0, f"100644 blob {W['_git_blob_id'](data, 40)}\t.cargo/config.toml\0", ""
        if "cat-file" in argv and "blob" in argv:
            data = self.cargo_served if self.cargo_served is not None else self.cargo_configs["trusted"]
            return 0, (data if binary else data.decode("utf-8", "replace")), ""
        if "cat-file" in argv:
            return 0, "", ""
        if "worktree" in argv and "add" in argv:
            Path(argv[-2]).mkdir(parents=True)
            return 0, "", ""
        if "status" in argv and argv[0] == "git":
            return 0, "", ""
        if argv[:3] == ["node", "--input-type=module", "--eval"] and "runPreflight" in argv[3]:
            # F3 slice 2 (A): the gate's preflight read. By default a clear answer in the program's
            # own shape; `preflight_real` runs the real program against the real gate-preflight.mjs
            # (this checkout's, as the fixture's trusted checkout holds no code) on the candidate.
            if self.preflight_reply is not None:
                if isinstance(self.preflight_reply, BaseException):
                    raise self.preflight_reply
                return self.preflight_reply
            if self.preflight_real:
                real = dict(env, HELD_TOOL_CARRY_TRUSTED_ROOT=str(W["REPO_ROOT"]))
                return W["run_command"](argv, timeout=timeout, cwd=cwd, env=real)
            return 0, json.dumps({"rows": [{"check": "tmpdir", "level": "ok", "why": "", "cure": ""}]}), ""
        if argv[0] == "node" and len(argv) > 2 and argv[1].endswith("/genesis/orchestrator/gate-live.mjs") \
                and argv[2] == "event":
            # F3 slice 2 (B): the stop notice goes through the real gate-live writer (this
            # checkout's) onto the fixture's run log, unless a failure is asked for.
            if self.notice_reply is not None:
                if isinstance(self.notice_reply, BaseException):
                    raise self.notice_reply
                return self.notice_reply
            gate_live = os.path.join(W["REPO_ROOT"], "genesis", "orchestrator", "gate-live.mjs")
            return W["run_command"](["node", gate_live, *argv[2:]], timeout=timeout, cwd=W["REPO_ROOT"])
        if argv[:3] == ["node", "--input-type=module", "--eval"]:
            if "siblingGovernanceChange" in argv[3]:
                if self.governance_reply is not None:
                    return self.governance_reply
                return 0, json.dumps(self.governance), ""
            if "execRootExpectation" in argv[3]:
                if self.exec_root_reply is not None:
                    return self.exec_root_reply
                return 0, json.dumps(self.exec_root_answer()), ""
            return 0, json.dumps({"key": self.computed, "line": "miss"}), ""
        if argv[0].endswith("brit-build-ref") and argv[3:5] == ["build", "get"]:
            return (self.attestation_code,
                    json.dumps(self.attestation) if self.attestation is not None else "not json",
                    "attestation unavailable" if self.attestation_code else "")
        if argv[:4] == [str(self.head), "flow", "carry", "record"]:
            if self.record_code:
                return self.record_code, "", "record refused"
            return 0, json.dumps({"written": True, "event": "bafyreirecordevent"}), ""
        if argv[:3] == [str(self.head), "flow", "intend"]:
            if "--release-carry" in argv and self.release_failures:
                self.release_failures -= 1
                return 7, "", "release refused"
            if "--carry" in argv and self.claim_replies:
                return self.claim_replies.pop(0)
            return 0, json.dumps({"commitment": self.commitment}), ""
        if "worktree" in argv and "remove" in argv:
            import shutil
            gitfile = Path(argv[-1]) / ".git"
            if gitfile.is_file() and not gitfile.is_symlink():
                # As git does: the registration the link names goes with the work tree.
                shutil.rmtree(gitfile.read_text().split(": ", 1)[1].strip(), ignore_errors=True)
            shutil.rmtree(argv[-1], ignore_errors=True)
            return 0, "", ""
        raise AssertionError(f"unexpected call: {argv}")

    def gate(self, trusted, worktree, commit, project, env, deadline, stop_reason, runner=None):
        self.calls.append({"argv": ["just", "gate", project], "timeout": deadline,
                           "cwd": str(worktree), "env": dict(env)})
        if self.make_slot:
            slot = self.pool / "family" / "cd" / f"eprfs-wt-{Path(worktree).name}"
            slot.mkdir(parents=True)
        if self.during_gate:
            self.during_gate(Path(trusted), Path(worktree))
        if self.gate_stop:
            self.holder = {"holder": "local-lander"} if self.gate_stop == "landing" else self.holder
            self.cargo_holder = ({"holder": "interactive-builder"}
                                 if self.gate_stop == "cargo" else self.cargo_holder)
            if self.gate_stop == "interactive":
                self.open_live_run("just gate", "interactive-agent")
            if self.gate_stop == "off":
                Path(self.root, W["CARRY_ON_FILE"]).unlink()
            if self.gate_stop == "expired":
                Path(self.root, W["CARRY_ON_FILE"]).write_text(W["rfc3339"](W["time"].time() - 1) + "\n")
            if self.gate_stop == "signal":
                signal.raise_signal(signal.SIGTERM)
            stopped = stop_reason()
        else:
            stopped = None
        run_log = self.root / "gate.run"
        events = [{"kind": "run-open"}]
        # A shortcut is the worst case: the stopped gate still wrote and staged a green verdict,
        # and the gate runner even reports it.
        green = self.gate_verdict and (not stopped or self.stop_shortcut is not None)
        if green:
            events.append({"kind": "gate-verdict", "project": project})
        if self.stop_shortcut == "self-close":
            events.append({"kind": "run-close", "outcome": "passed"})
        if self.gate_settled:
            events.append({"kind": "run-close", "outcome": "interrupted" if stopped else "passed"})
        run_log.write_text("".join(json.dumps(event) + "\n" for event in events))
        code = 0 if self.stop_shortcut else (17 if stopped else self.gate_code)
        if green and env.get(W["CARRY_STAGE_ENV"]):
            # F3: what gate-runner stages for its carrier in place of recording.
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, commit, self.closure, code == 0)
        error = "stopped" if stopped else ("infra red" if self.gate_code else "")
        return (code, "", error, stopped, str(run_log), self.gate_settled,
                green, self.exited_at if self.gate_settled else None)

    def open_live_run(self, target, session):
        runs = self.repo / ".eprfs/status/gate-live/runs"
        runs.mkdir(parents=True, exist_ok=True)
        path = runs / f"{session}.jsonl"
        path.write_text(json.dumps({"kind": "run-open", "session": session,
                                    "candidate": {"target": target}}) + "\n")
        os.utime(path, (self.now, self.now))
        return path

    def run_carry(self, **changes):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), \
                mock.patch.dict(W["cmd_carry"].__globals__,
                                {"_carry_paths_in_use": lambda *_args: False}):
            code = W["cmd_carry"](self.args(**changes), runner=self.runner, gate_runner=self.gate)
        return code, out.getvalue().splitlines()

    def claims(self):
        return [c for c in self.calls if "--carry" in c["argv"] and "--publish-carried" not in c["argv"]]

    def releases(self):
        return [c for c in self.calls if "--release-carry" in c["argv"]]

    def gates(self):
        return [c for c in self.calls if c["argv"][:2] == ["just", "gate"]]

    def records(self):
        return [c for c in self.calls if c["argv"][:4]
                == [str(self.head), "flow", "carry", "record"]]

    def machinery(self):
        [record] = self.records()
        argv = record["argv"]
        machinery = argv[argv.index("--machinery") + 1]
        if machinery == "exec-root":
            return machinery, argv[argv.index("--exec-root-commit") + 1]
        self.assertNotIn("--exec-root-commit", argv)
        return machinery, None

    def exec_root_calls(self):
        return [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                and "execRootExpectation" in c["argv"][3]]

    def declines(self):
        return [" ".join(c["argv"]) for c in self.calls
                if "say" in c["argv"] and any("carry-decline@1" in a for a in c["argv"])]


class HouseholdSessionCarryTest(CarryFixture):
    def test_the_session_carry_never_takes_a_household_gate(self):
        self.misses = [self.miss(project="measure-household-peers")]
        code, lines = self.run_carry()
        self.assertEqual((code, self.claims(), self.gates()), (0, [], []), lines)
        self.assertTrue(any("only under a grant" in line for line in lines), lines)


class CarryTest(CarryFixture):
    def test_default_off_reads_no_misses_and_starts_no_subprocess(self):
        Path(self.root, W["CARRY_ON_FILE"]).unlink()
        code, lines = self.run_carry()
        self.assertEqual((code, lines, self.calls), (0, [], []))

    def test_carry_on_defaults_to_seven_days_and_records_the_until_time(self):
        Path(self.root, W["CARRY_ON_FILE"]).unlink()
        with mock.patch.dict(os.environ, {"ELOHIM_SESSION_ID": SESSION}):
            code, lines = self.run_carry(state="on")
        self.assertEqual(code, 0)
        until = W["rfc3339"](self.now + 7 * 86400)
        self.assertEqual(lines, [f"carry on until {until}; last: no carry pass recorded"])
        self.assertTrue(Path(self.root, W["CARRY_ON_FILE"]).is_file())
        self.assertEqual(Path(self.root, W["CARRY_ON_FILE"]).read_text(), until + "\n")
        self.assertFalse((self.repo / W["CARRY_ON_FILE"]).exists())
        self.assertIn("/.eprfs/status/*", Path(W["REPO_ROOT"], ".gitignore").read_text())
        log = Path(self.root, W["WATCH_LOG"]).read_text()
        self.assertIn(f"carry=on until={until} action=opt-in by={SESSION}", log)
        self.assertEqual(self.calls, [])

    def test_until_accepts_a_duration_and_an_iso_8601_utc_date(self):
        Path(self.root, W["CARRY_ON_FILE"]).unlink()
        code, lines = self.run_carry(state="on", until="12h")
        duration_until = W["rfc3339"](self.now + 12 * 3600)
        self.assertEqual((code, lines),
                         (0, [f"carry on until {duration_until}; last: no carry pass recorded"]))
        absolute = "2032-04-05T06:07:08Z"
        code, lines = self.run_carry(state="on", until=absolute)
        self.assertEqual((code, lines),
                         (0, [f"carry on until {absolute}; last: no carry pass recorded"]))
        self.assertEqual(Path(self.root, W["CARRY_ON_FILE"]).read_text(), absolute + "\n")

    def test_status_shows_on_until_and_expired_at(self):
        until = W["rfc3339"](self.now + 3600)
        Path(self.root, W["CARRY_ON_FILE"]).write_text(until + "\n")
        Path(self.root, W["LAST_CARRY"]).write_text("most recent carry state\n")
        code, lines = self.run_carry(state="status")
        self.assertEqual((code, lines),
                         (0, [f"carry on until {until}; last: most recent carry state"]))
        expired = W["rfc3339"](self.now - 1)
        Path(self.root, W["CARRY_ON_FILE"]).write_text(expired + "\n")
        Path(self.root, W["CARRY_EXPIRY_SAID_FILE"]).unlink(missing_ok=True)
        code, lines = self.run_carry(state="status")
        self.assertEqual((code, lines), (0, [
            f"carry opt-in expired at {expired}; run held-tool-watch carry on to renew",
            f"carry expired at {expired}; last: most recent carry state",
        ]))

    def test_expiry_turns_several_passes_off_and_is_said_once(self):
        expired = W["rfc3339"](self.now - 1)
        Path(self.root, W["CARRY_ON_FILE"]).write_text(expired + "\n")
        all_lines = []
        for _ in range(4):
            code, lines = self.run_carry()
            self.assertEqual(code, 0)
            all_lines.extend(lines)
        self.assertEqual(all_lines, [
            f"carry opt-in expired at {expired}; run held-tool-watch carry on to renew"
        ])
        self.assertEqual(self.calls, [])
        self.assertEqual(Path(self.root, W["CARRY_EXPIRY_SAID_FILE"]).read_text(), expired + "\n")

    def test_renewal_replaces_the_until_time_and_is_logged_as_a_renewal(self):
        old_until = Path(self.root, W["CARRY_ON_FILE"]).read_text()
        code, lines = self.run_carry(state="on", until="3d")
        renewed = W["rfc3339"](self.now + 3 * 86400)
        self.assertEqual((code, lines),
                         (0, [f"carry on until {renewed}; last: no carry pass recorded"]))
        self.assertNotEqual(Path(self.root, W["CARRY_ON_FILE"]).read_text(), old_until)
        self.assertEqual(Path(self.root, W["CARRY_ON_FILE"]).read_text(), renewed + "\n")
        self.assertIn(f"carry=on until={renewed} action=renewal",
                      Path(self.root, W["WATCH_LOG"]).read_text())

    def test_a_legacy_switch_without_an_until_time_reads_expired(self):
        switch = Path(self.root, W["CARRY_ON_FILE"])
        switch.write_text("")
        os.utime(switch, (self.now - 60, self.now - 60))
        expired = W["rfc3339"](self.now - 60)
        code, lines = self.run_carry(state="status")
        self.assertEqual((code, lines), (0, [
            f"carry opt-in expired at {expired}; run held-tool-watch carry on to renew",
            f"carry expired at {expired}; last: no carry pass recorded",
        ]))
        self.assertFalse(W["carry_enabled"](str(self.root), self.now))

    def test_carry_off_removes_the_switch(self):
        code, lines = self.run_carry(state="off")
        self.assertEqual((code, lines), (0, ["carry off; last: no carry pass recorded"]))
        self.assertFalse(Path(self.root, W["CARRY_ON_FILE"]).exists())

    def test_carry_asks_for_the_full_intents_output_never_the_misses_list(self):
        # Under --json, `epr peer intents --misses` prints only the misses list (epr-cli peer.rs
        # render_intents): no device, so a carry that asked with it could never see a miss.
        self.run_carry()
        intents = [c["argv"] for c in self.calls if c["argv"][1:3] == ["peer", "intents"]]
        self.assertEqual(len(intents), 1)
        self.assertIn("--json", intents[0])
        self.assertNotIn("--misses", intents[0])
        self.assertEqual(len(self.claims()), 1, "the miss is seen and claimed")

    def test_uses_device_head_exact_sha_and_ignores_own_device_misses(self):
        own = self.miss(announcer="did:key:z6MkLOCAL", project="own")
        self.misses.insert(0, own)
        code, _ = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.calls[0]["argv"][0], str(self.head))
        self.assertEqual(len(self.claims()), 1)
        self.assertIn("eprfs", self.claims()[0]["argv"])
        self.assertNotIn("own", self.claims()[0]["argv"])
        fetches = [c["argv"] for c in self.calls if c["argv"][:3] == ["git", "-C", str(self.repo)]
                   and "fetch" in c["argv"]]
        self.assertEqual(fetches, [
            ["git", "-C", str(self.repo), "fetch", "--no-tags", "origin",
             "refs/heads/dev:refs/remotes/origin/dev"],
            ["git", "-C", str(self.repo), "fetch", "--no-tags", "origin", self.commit]])

    def test_closure_recomputation_imports_only_the_runners_orchestrator(self):
        code, _ = self.run_carry()
        self.assertEqual(code, 0)
        [call] = [c for c in self.calls
                  if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                  and "HELD_TOOL_CARRY_COMMIT" in c["env"]]
        candidate = call["env"]["HELD_TOOL_CARRY_CANDIDATE_ROOT"]
        trusted = call["env"]["HELD_TOOL_CARRY_TRUSTED_ROOT"]
        self.assertEqual(trusted, W["REPO_ROOT"])
        self.assertNotEqual(candidate, trusted)
        self.assertEqual(call["cwd"], trusted)
        self.assertIn("`${trusted}/${p}`", call["argv"][3])
        self.assertNotIn("`${candidate}/genesis/orchestrator", call["argv"][3])
        self.assertIn("loadGateRegistry(trusted)", call["argv"][3])
        self.assertIn("HELD_TOOL_CARRY_EXECUTION_ROOT", call["argv"][3])
        self.assertTrue(Path(call["env"]["HELD_TOOL_CARRY_EXECUTION_ROOT"]).name.startswith("held-tool-closure-"))
        self.assertFalse(str(call["env"]["HELD_TOOL_CARRY_EXECUTION_ROOT"]).startswith(candidate + os.sep))
        self.assertNotEqual(call["env"]["HELD_TOOL_CARRY_CARGO_HOME"], candidate)

    def test_governance_change_is_declined_before_claim_or_gate_by_trusted_code(self):
        self.governance = {
            "changed": True,
            "why": "governance-class change: genesis/orchestrator/gate-runner.mjs",
            "paths": ["genesis/orchestrator/gate-runner.mjs"],
        }
        with mock.patch.dict(os.environ, {"GATE_EVIDENCE": "reuse"}):
            code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.claims(), [])
        self.assertEqual(self.gates(), [])
        self.assertIn("governance change: genesis/orchestrator/gate-runner.mjs", lines[-1])
        [call] = [c for c in self.calls
                  if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                  and "siblingGovernanceChange" in c["argv"][3]]
        self.assertEqual(call["cwd"], W["REPO_ROOT"])
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_PROJECT"], "eprfs")
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_TRUSTED_ROOT"], W["REPO_ROOT"])
        self.assertNotEqual(call["env"]["HELD_TOOL_CARRY_CANDIDATE_ROOT"], W["REPO_ROOT"])
        self.assertNotIn("GATE_EVIDENCE", call["env"])
        self.assertEqual(call["env"]["GIT_LFS_SKIP_SMUDGE"], "1")
        self.assertEqual(call["env"]["GIT_ATTR_NOSYSTEM"], "1")

    def test_unreadable_governance_answer_is_declined_before_claim_or_gate(self):
        self.governance_reply = (0, "not json", "")
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.claims(), [])
        self.assertEqual(self.gates(), [])
        self.assertIn("governance read failed: invalid JSON", lines[-1])
        said = [c for c in self.calls if "say" in c["argv"] and any("carry-decline@1" in a for a in c["argv"])]
        self.assertTrue(said and all("invalid JSON" not in " ".join(c["argv"]) for c in said), said)

    def test_a_fail_closed_governance_answer_declines_with_a_fixed_crossing_reason(self):
        # The why can quote a tool's output; only the local carry line may carry it.
        self.governance = {"changed": True, "paths": [],
                           "why": "justfile recipe _gate-x closure unavailable at HEAD: SECRET-LINE"}
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.claims(), [])
        self.assertEqual(self.gates(), [])
        said = [c for c in self.calls if "say" in c["argv"] and any("carry-decline@1" in a for a in c["argv"])]
        self.assertTrue(said, "the decline was told to the household")
        self.assertTrue(all("SECRET-LINE" not in " ".join(c["argv"]) for c in said), said)
        self.assertTrue(any("reason=governance change: read failed closed" in " ".join(c["argv"]) for c in said))
        self.assertIn("SECRET-LINE", lines[-1], "the detail stays in the local carry line")

    def test_unchanged_governance_proceeds_to_the_next_step_and_gate(self):
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(len(self.claims()), 1)
        self.assertEqual(len(self.gates()), 1)
        self.assertIn("gate green", lines[-1])

    def test_green_writes_one_candidate_record_from_the_recomputed_closure_and_exit(self):
        self.computed = self.closure
        # Without a passed end check the machinery stays the candidate's (X2).
        unreadable = mock.patch.dict(W["cmd_carry"].__globals__, {
            "exec_root_end": lambda _captured, _runner: "trusted checkout: machinery differs: x"})
        settled_at = "2030-03-17T17:47:01.000Z"
        clock = mock.patch.dict(W["cmd_carry"].__globals__, {"_carrier_exit_time": lambda: settled_at})
        with unreadable, clock:
            code, lines = self.run_carry()
        # F3: a green whose end check failed is withheld: nothing published, the record still written.
        self.assertEqual(code, 1)
        self.assertTrue(any("carried stage withheld" in line for line in lines), lines)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]])
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--closure") + 1], self.computed)
        self.assertEqual(argv[argv.index("--exit-status") + 1], "0")
        # Slice (c): a zero exit that was withheld says so; it is never read as green.
        self.assertEqual(argv[argv.index("--not-published") + 1], "end-check")
        # F3 (ruled): the record's exitedAt is the settlement's end; the gate's own exit is in the line.
        self.assertEqual(argv[argv.index("--exited-at") + 1], settled_at)
        self.assertTrue(any(f"gate exited at {self.exited_at}; settlement ended at {settled_at}" in line
                            for line in lines), lines)
        self.assertEqual(argv[argv.index("--machinery") + 1], "candidate")
        self.assertEqual(argv[argv.index("--inputs-hash") + 1], self.attestation["inputsHash"])
        self.assertEqual(argv[argv.index("--built-at") + 1], self.attestation["builtAt"])
        self.assertEqual(argv[argv.index("--agent-id") + 1], self.attestation["agentId"])
        self.assertEqual(record["cwd"], str(self.repo))
        [read] = [call for call in self.calls if call["argv"][0].endswith("brit-build-ref")]
        self.assertEqual(read["argv"][1:3], ["--repo", W["REPO_ROOT"]])
        self.assertEqual(read["cwd"], W["REPO_ROOT"])

    # ---------------------------------------------------------------- X2: the execution root E

    def x2_checkouts(self, yaml_package=False):
        """Real trusted and candidate checkouts holding E's committed machinery, an installed
        declared package, an audited Python helper and a clean pinned module."""
        trusted = self.root / "trusted"
        shutil.rmtree(trusted, ignore_errors=True)
        files = {"genesis/orchestrator/gate-runner.mjs": b"export const runner = 1;\n",
                 "elohim/sdk/schemas/scripts/check-dna.mjs": b"console.log('dna');\n",
                 ".claude/scripts/_lib/deadline.py": b"DEADLINE = 1\n"}
        rows = [[path, "100644", blob_id(body)] for path, body in sorted(files.items())]
        rows.append(["elohim/brit", "160000", "f" * 40])
        target = {"path": "elohim/sdk/domains/lamad/manifest/attestations.json", "mode": "100644",
                  "oid": blob_id(b"{}\n"),
                  "lookup": ["elohim/sdk/domains/lamad/manifest.json#attestations.$ref"]}
        listing = {"path": "elohim/sdk/schemas/v1/enums", "suffix": ".schema.json",
                   "names": ["reach.schema.json"], "lookup": "schema-dna enum directory"}
        package = {"name": "picomatch", "version": "4.0.4", "link": "node_modules/picomatch",
                   "target": ".pnpm/picomatch@4.0.4/node_modules/picomatch", "entry": "index.js",
                   "shadowPaths": ["genesis/orchestrator/node_modules/picomatch"]}
        # Decision 2: a package linked below the root, as yaml is, with no declared shadow path.
        yaml = {"name": "yaml", "version": "2.8.1", "link": "genesis/orchestrator/node_modules/yaml",
                "target": "../../../node_modules/.pnpm/yaml@2.8.1/node_modules/yaml", "entry": "dist/index.js",
                "shadowPaths": []}
        # The recipe file and a build manifest are each checkout's own commit's (X2 review B4).
        justfile = b"_gate-schema-dna:\n    node elohim/sdk/schemas/scripts/check-dna.mjs\n"
        manifest = b'{"pipeline": "fixture-dna"}\n'
        recipe = {"path": "justfile", "mode": "100644", "oid": blob_id(justfile), "lookup": "gate recipe file"}
        built = {"path": "elohim/holochain/dna/build-manifest.json", "mode": "100644", "oid": blob_id(manifest)}

        def populate(top, module_checked_out):
            for path, body in {**files, "justfile": justfile, built["path"]: manifest}.items():
                (top / path).parent.mkdir(parents=True, exist_ok=True)
                (top / path).write_bytes(body)
            (top / target["path"]).parent.mkdir(parents=True, exist_ok=True)
            (top / target["path"]).write_text("{}\n")
            (top / listing["path"]).mkdir(parents=True, exist_ok=True)
            (top / listing["path"] / "reach.schema.json").write_text("{}")
            real = top / "node_modules/.pnpm/picomatch@4.0.4/node_modules/picomatch"
            real.mkdir(parents=True, exist_ok=True)
            (real / "package.json").write_text(json.dumps({"version": "4.0.4"}))
            (real / "index.js").write_text("module.exports = 1;\n")
            (top / "node_modules/picomatch").symlink_to(package["target"])
            if yaml_package:
                real = top / "node_modules/.pnpm/yaml@2.8.1/node_modules/yaml"
                (real / "dist").mkdir(parents=True, exist_ok=True)
                (real / "package.json").write_text(json.dumps({"version": "2.8.1"}))
                (real / "dist/index.js").write_text("module.exports = 1;\n")
                (top / "genesis/orchestrator/node_modules").mkdir(parents=True, exist_ok=True)
                (top / yaml["link"]).symlink_to(yaml["target"])
            (top / "elohim/ark").mkdir(parents=True, exist_ok=True)
            module = top / "elohim/brit"
            module.mkdir(parents=True, exist_ok=True)
            if module_checked_out:
                (module / ".git").write_text("gitdir: elsewhere\n")
                self.module_heads[str(module)] = "f" * 40

        populate(trusted, True)
        self.trusted = trusted
        expectation = self.expectation(rows=rows, packages=[package, yaml] if yaml_package else [package],
                                       python_roots=[".claude/scripts", "."],
                                       targets=[target], listings=[listing],
                                       recipe_files=[recipe], manifests=[built])
        self.expected = {"trusted": expectation, "candidate": expectation}
        worktree_add = CarryFixture.runner.__get__(self)

        def runner(argv, timeout=60, cwd=None, env=None):
            result = worktree_add(argv, timeout=timeout, cwd=cwd, env=env)
            if "worktree" in argv and "add" in argv:
                populate(Path(argv[-2]), False)
            return result

        self.runner = runner
        return mock.patch.dict(W["cmd_carry"].__globals__, {"REPO_ROOT": str(trusted)})

    def test_x2_a_clean_run_on_an_inventoried_gate_earns_an_exec_root_record_carrying_e(self):
        self.misses = [self.miss(project="schema-dna")]
        with self.x2_checkouts():
            code, lines = self.run_carry()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))
        [call] = self.exec_root_calls()
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_EXEC_ROOT"], self.exec_root)
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_CANDIDATE_COMMIT"], self.commit)
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_PROJECT"], "schema-dna")
        self.assertEqual(call["env"]["HELD_TOOL_CARRY_TRUSTED_ROOT"], str(self.trusted))
        self.assertEqual(call["env"]["GATE_RUN_KIND"], "carried", "it describes the gate's own lookup")
        self.assertEqual(call["cwd"], str(self.trusted))
        # E is pinned once per pass from the dev fetch, never the trusted working tree.
        pins = [c["argv"] for c in self.calls if c["argv"][:4] == ["git", "-C", str(self.repo), "rev-parse"]]
        self.assertEqual(pins, [["git", "-C", str(self.repo), "rev-parse", "--verify", "--quiet",
                                 "refs/remotes/origin/dev^{commit}"]])
        self.assertLess(self.calls.index(call), self.calls.index(self.gates()[0]))

    def test_x2_covered_machinery_differing_from_e_declines_before_the_recipe_runs(self):
        cases = {
            "committed": lambda: setattr(self, "exec_root_reply", (0, json.dumps({
                "ok": False, "why": "governance-class change: genesis/orchestrator/gate-runner.mjs",
                "paths": ["genesis/orchestrator/gate-runner.mjs"]}), "")),
            "candidate on disk": lambda: None,
            "trusted on disk": lambda: (self.trusted / "genesis/orchestrator/gate-runner.mjs").write_text("// edited\n"),
        }
        for name, arrange in cases.items():
            with self.subTest(case=name):
                self.calls.clear()
                self.exec_root_reply = None
                # A miss is declined once (its intent, project and closure); each case is its own miss.
                self.misses = [self.miss(project=f"eprfs-{len(name)}")]
                with self.x2_checkouts():
                    arrange()
                    if name == "candidate on disk":
                        add = self.runner

                        def runner(argv, timeout=60, cwd=None, env=None, add=add):
                            result = add(argv, timeout=timeout, cwd=cwd, env=env)
                            if "worktree" in argv and "add" in argv:
                                Path(argv[-2], "elohim/sdk/schemas/scripts/check-dna.mjs").write_text("// x\n")
                            return result
                        self.runner = runner
                    code, lines = self.run_carry()
                self.assertEqual(code, 0)
                self.assertEqual(self.gates(), [], "no candidate recipe ran")
                self.assertEqual(self.claims(), [])
                self.assertEqual(self.records(), [])
                self.assertIn("governance change vs exec root", lines[-1])
                said = self.declines()
                self.assertTrue(said and all("reason=governance change vs exec root" in line for line in said), said)
                shutil.rmtree(self.trusted)

    def test_x2_unresolved_or_unreadable_lookup_declines_at_start_and_writes_candidate_at_end(self):
        starts = {
            "unresolved lookup": (0, json.dumps({"ok": False, "why": "execution-root coverage incomplete: "
                                                 "bootstrap lookup override: NODE_OPTIONS"}), ""),
            "unreadable answer": (0, "not json", ""),
            "reader failed": (1, "", "node: cannot import"),
        }
        for name, reply in starts.items():
            with self.subTest(start=name):
                self.calls.clear()
                self.exec_root_reply = reply
                code, lines = self.run_carry()
                self.assertEqual(code, 0)
                self.assertEqual((self.gates(), self.claims(), self.records()), ([], [], []))
                self.assertIn("governance change vs exec root", lines[-1])
        self.exec_root_reply = None
        with self.subTest(start="unreadable E"):
            self.calls.clear()
            self.dev_fetch = 1
            code, lines = self.run_carry()
            self.assertEqual((code, self.gates()), (0, []))
            self.assertIn("governance change vs exec root: dev fetch failed", lines[-1])
            self.dev_fetch = 0
        ends = {
            "lookup target replaced by a directory": lambda trusted, candidate: (
                (candidate / "elohim/sdk/domains/lamad/manifest/attestations.json").unlink(),
                (candidate / "elohim/sdk/domains/lamad/manifest/attestations.json").mkdir()),
            "lookup directory gained a selector": lambda trusted, candidate: (
                candidate / "elohim/sdk/schemas/v1/enums/extra.schema.json").write_text("{}"),
            "module checkout unreadable": lambda trusted, candidate: self.module_heads.clear(),
        }
        for name, during in ends.items():
            with self.subTest(end=name):
                self.calls.clear()
                self.misses = [self.miss(project="schema-dna")]
                with self.x2_checkouts():
                    self.during_gate = during
                    code, lines = self.run_carry()
                self.assertEqual(len(self.gates()), 1, "the start check passed")
                self.assertEqual(self.machinery(), ("candidate", None))
                self.assertTrue(any("execution-root end check" in line for line in lines), lines)
                shutil.rmtree(self.trusted)

    def test_x2_an_ignored_dependency_directory_appearing_during_the_run_writes_candidate(self):
        def shadow(_trusted, candidate):
            # An ignored, untracked node_modules that Node would resolve before the declared link.
            path = candidate / "genesis/orchestrator/node_modules/picomatch"
            path.mkdir(parents=True)
            (path / "index.js").write_text("module.exports = 'alternate';\n")

        def python_module(_trusted, candidate):
            (candidate / "sitecustomize.py").write_text("raise SystemExit\n")

        def package_bytes(trusted, _candidate):
            (trusted / "node_modules/.pnpm/picomatch@4.0.4/node_modules/picomatch/index.js").write_text("x\n")

        for during in (shadow, python_module, package_bytes):
            with self.subTest(during=during.__name__):
                self.calls.clear()
                self.misses = [self.miss(project="schema-dna")]
                with self.x2_checkouts():
                    self.during_gate = during
                    code, lines = self.run_carry()
                self.assertEqual(len(self.gates()), 1)
                self.assertEqual(self.machinery(), ("candidate", None))
                self.assertTrue(any("execution-root end check" in line for line in lines), lines)
                shutil.rmtree(self.trusted)

    def test_decision2_a_file_named_for_a_package_in_any_lookup_directory_writes_candidate(self):
        # Node resolves `require('yaml')` from genesis/orchestrator through every ancestor
        # node_modules, and a file `yaml.js` (or .json .node .cjs .mjs) there shadows the package
        # directory. The end check re-runs the shadow check for each declared name and suffix.
        for path in ("node_modules/yaml.js", "genesis/orchestrator/node_modules/yaml.json",
                     "genesis/node_modules/yaml.cjs", "node_modules/picomatch.mjs",
                     "genesis/orchestrator/node_modules/picomatch.node"):
            with self.subTest(dropped=path):
                def drop(_trusted, candidate):
                    (candidate / path).parent.mkdir(parents=True, exist_ok=True)
                    (candidate / path).write_text("module.exports = 'alternate';\n")
                self.calls.clear()
                self.misses = [self.miss(project="schema-dna")]
                with self.x2_checkouts(yaml_package=True):
                    self.during_gate = drop
                    _code, lines = self.run_carry()
                shutil.rmtree(self.trusted)
                self.assert_candidate_at_end(lines, f"undeclared package lookup: {path}")

    def test_decision2_boundary_an_unrelated_file_in_a_lookup_directory_keeps_exec_root(self):
        # The check is by declared name and suffix: a file named for no declared package, or a
        # declared name with a suffix Node does not try, changes nothing.
        for path in ("node_modules/unrelated.js", "node_modules/yaml.txt", "genesis/orchestrator/node_modules/yamlx.js"):
            with self.subTest(dropped=path):
                def drop(_trusted, candidate):
                    (candidate / path).parent.mkdir(parents=True, exist_ok=True)
                    (candidate / path).write_text("1\n")
                self.calls.clear()
                self.misses = [self.miss(project="schema-dna")]
                with self.x2_checkouts(yaml_package=True):
                    self.during_gate = drop
                    _code, lines = self.run_carry()
                shutil.rmtree(self.trusted)
                self.assertEqual(len(self.gates()), 1, lines)
                self.assertEqual(self.machinery()[0], "exec-root", lines)

    def test_x2_an_ignored_dependency_already_present_at_startup_declines(self):
        for name in ("present", "pycache"):
            with self.subTest(case=name):
                self.calls.clear()
                with self.x2_checkouts():
                    if name == "present":
                        (self.trusted / "genesis/orchestrator/node_modules/picomatch").mkdir(parents=True)
                    else:
                        cache = self.trusted / ".claude/scripts/_lib/__pycache__"
                        cache.mkdir(parents=True)
                        (cache / "deadline.cpython-312.pyc").write_bytes(b"\0")
                    code, lines = self.run_carry()
                self.assertEqual((code, self.gates()), (0, []))
                self.assertIn("governance change vs exec root: trusted checkout: undeclared", lines[-1])
                shutil.rmtree(self.trusted)

    def test_x2_a_trusted_checkout_change_during_the_run_writes_candidate(self):
        def edit(trusted, _candidate):
            (trusted / "genesis/orchestrator/gate-runner.mjs").write_text("export const runner = 2;\n")

        def mode(trusted, _candidate):
            (trusted / "elohim/sdk/schemas/scripts/check-dna.mjs").chmod(0o755)

        def family(trusted, _candidate):
            (trusted / ".family").write_text("other-slot\n")

        for during in (edit, mode, family):
            with self.subTest(during=during.__name__):
                self.calls.clear()
                self.misses = [self.miss(project="schema-dna")]
                with self.x2_checkouts():
                    self.during_gate = during
                    code, lines = self.run_carry()
                self.assertEqual(len(self.gates()), 1)
                self.assertEqual(self.machinery(), ("candidate", None))
                self.assertTrue(any("execution-root end check: trusted checkout" in line for line in lines), lines)
                shutil.rmtree(self.trusted)

    def test_x2_a_candidate_matching_e_but_not_its_merge_base_still_declines(self):
        # The trusted reader compares the candidate with its own merge base before E (see the
        # orchestrator test of the same name); the carrier declines on that answer even when the
        # ordinary merge-base fence was not what refused it.
        self.governance = {"changed": False, "paths": []}
        self.exec_root_reply = (0, json.dumps({
            "ok": False, "why": "governance-class change: .ci-ignore", "paths": [".ci-ignore"]}), "")
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual((self.gates(), self.claims(), self.records()), ([], [], []))
        self.assertIn("governance change vs exec root: governance-class change: .ci-ignore", lines[-1])
        # The existing merge-base decline still runs first and is unchanged.
        self.calls.clear()
        self.governance = {"changed": True, "why": "governance-class change: .ci-ignore", "paths": [".ci-ignore"]}
        self.exec_root_reply = None
        code, lines = self.run_carry()
        self.assertIn("governance change: .ci-ignore", lines[-1])
        self.assertEqual(self.exec_root_calls(), [])

    def test_x2_a_gate_with_an_incomplete_inventory_never_writes_exec_root(self):
        self.exec_root_reply = (0, json.dumps({
            "ok": False, "why": "execution-root coverage incomplete: unreviewed program lookups: tools/x.mjs"}), "")
        for gate_code in (0, 3):
            with self.subTest(gate_code=gate_code):
                self.calls.clear()
                self.gate_code = gate_code
                code, lines = self.run_carry()
                self.assertEqual(self.records(), [])
                self.assertFalse(any("exec-root" in " ".join(c["argv"]) for c in self.calls
                                     if c["argv"][:1] == [str(self.head)]))
                self.assertIn("coverage incomplete", lines[-1])
        # An answer that claims coverage but names another E or commit is not believed either.
        self.exec_root_reply = (0, json.dumps({**self.exec_root_answer(), "execRoot": "9" * 40}), "")
        self.calls.clear()
        code, lines = self.run_carry()
        self.assertEqual((self.gates(), self.records()), ([], []))
        self.assertIn("names other commits", lines[-1])

    # ---------------------------------------------------------------- the X2 review's fixes (C1)

    def x2_run(self, before=None, during=None):
        """One schema-dna carry over the X2 checkouts; `before` arranges both checkouts after the
        candidate worktree exists and before the start check, `during` runs inside the gate."""
        self.calls.clear()
        self.misses = [self.miss(project="schema-dna")]
        with self.x2_checkouts():
            if before:
                add = self.runner

                def runner(argv, timeout=60, cwd=None, env=None):
                    result = add(argv, timeout=timeout, cwd=cwd, env=env)
                    if "worktree" in argv and "add" in argv:
                        before(self.trusted, Path(argv[-2]))
                    return result
                self.runner = runner
            self.during_gate = during
            code, lines = self.run_carry()
        shutil.rmtree(self.trusted)
        return code, lines

    def assert_declined_at_start(self, lines, why):
        self.assertEqual(self.gates(), [], lines)
        self.assertIn("governance change vs exec root", lines[-1])
        self.assertIn(why, lines[-1])

    def assert_candidate_at_end(self, lines, why):
        self.assertEqual(len(self.gates()), 1, lines)
        self.assertEqual(self.machinery(), ("candidate", None))
        self.assertTrue(any("execution-root end check" in line and why in line for line in lines), lines)

    def test_review_b2_an_unreadable_package_subtree_never_yields_a_digest(self):
        package = "node_modules/.pnpm/picomatch@4.0.4/node_modules/picomatch"
        listdir = os.listdir

        def locked(path):
            if str(path).endswith("/lib"):
                raise PermissionError(13, "Permission denied", str(path))
            return listdir(path)

        def subtree(_trusted, candidate):
            (candidate / package / "lib").mkdir()
            (candidate / package / "lib/x.js").write_text("1\n")

        with mock.patch.object(os, "listdir", locked):
            _code, lines = self.x2_run(before=subtree)
        self.assert_declined_at_start(lines, "installed package unreadable: node_modules/picomatch")

        def lock_during(_trusted, candidate):
            subtree(None, candidate)
            os.listdir = locked

        try:
            _code, lines = self.x2_run(during=lock_during)
        finally:
            os.listdir = listdir
        self.assert_candidate_at_end(lines, "installed package unreadable: node_modules/picomatch")

    def test_review_b4_each_checkouts_recipe_file_is_its_own_commits_at_start_and_end(self):
        def rewrite(_trusted, candidate):
            (candidate / "justfile").write_text("export EPR_BIN := '/tmp/other-epr'\n_gate-schema-dna:\n    true\n")

        _code, lines = self.x2_run(before=rewrite)
        self.assert_declined_at_start(lines, "candidate checkout: recipe file differs: justfile")
        _code, lines = self.x2_run(during=rewrite)
        self.assert_candidate_at_end(lines, "candidate checkout: recipe file differs: justfile")

        def trusted_edit(trusted, _candidate):
            (trusted / "justfile").chmod(0o755)

        _code, lines = self.x2_run(before=trusted_edit)
        self.assert_declined_at_start(lines, "trusted checkout: recipe file mode differs: justfile")

        def second_justfile(_trusted, candidate):
            (candidate / ".justfile").write_text("_gate-schema-dna:\n    true\n")

        _code, lines = self.x2_run(before=second_justfile)
        self.assert_declined_at_start(lines, "candidate checkout: recipe file lookup differs: .")
        _code, lines = self.x2_run(during=second_justfile)
        self.assert_candidate_at_end(lines, "recipe file lookup differs")

    def test_review_b4_the_manifests_on_disk_are_exactly_the_committed_set(self):
        def extra(_trusted, candidate):
            (candidate / "genesis/planted").mkdir(parents=True, exist_ok=True)
            (candidate / "genesis/planted/build-manifest.json").write_text('{"pipeline": "planted"}\n')

        def changed(_trusted, candidate):
            (candidate / "elohim/holochain/dna/build-manifest.json").write_text('{"pipeline": "other"}\n')

        def missing(trusted, _candidate):
            (trusted / "elohim/holochain/dna/build-manifest.json").unlink()

        def skipped(_trusted, candidate):
            # The registry walk never enters these, so neither does the check.
            for name in ("node_modules", ".worktrees", "local-dev"):
                (candidate / name / "x").mkdir(parents=True, exist_ok=True)
                (candidate / name / "x/build-manifest.json").write_text("{}\n")

        _code, lines = self.x2_run(before=extra)
        self.assert_declined_at_start(lines, "candidate checkout: undeclared build manifest: genesis/planted/build-manifest.json")
        _code, lines = self.x2_run(during=extra)
        self.assert_candidate_at_end(lines, "undeclared build manifest: genesis/planted/build-manifest.json")
        _code, lines = self.x2_run(before=changed)
        self.assert_declined_at_start(lines, "candidate checkout: build manifest differs: elohim/holochain/dna/build-manifest.json")
        _code, lines = self.x2_run(during=changed)
        self.assert_candidate_at_end(lines, "build manifest differs")
        _code, lines = self.x2_run(before=missing)
        self.assert_declined_at_start(lines, "trusted checkout: build manifest missing: elohim/holochain/dna/build-manifest.json")
        _code, lines = self.x2_run(during=skipped)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)

    def test_review_b4_the_carried_gate_runs_direct_never_through_a_placement_task(self):
        with mock.patch.dict(os.environ, {"GATE_TASK": "on"}):
            env = W["_carry_gate_env"]("/fixture/epr")
            self.assertEqual(env["GATE_TASK"], "off")
            self.run_carry()
        [gate] = self.gates()
        self.assertEqual(gate["env"]["GATE_TASK"], "off")
        [call] = self.exec_root_calls()
        self.assertEqual(call["env"]["GATE_TASK"], "off", "the start check describes the direct route")

    def test_review_b4_package_bytes_are_read_through_links_inside_the_store(self):
        store = "node_modules/.pnpm"
        package = f"{store}/picomatch@4.0.4/node_modules/picomatch"
        dep = f"{store}/dep@1.0.0/node_modules/dep"

        def linked(_trusted, candidate):
            (candidate / dep).mkdir(parents=True)
            (candidate / dep / "index.js").write_text("module.exports = 'dep';\n")
            (candidate / package / "dep").symlink_to("../../../dep@1.0.0/node_modules/dep")

        def through_link(trusted, candidate):
            (candidate / dep / "index.js").write_text("module.exports = 'changed';\n")

        def retarget(_trusted, candidate):
            other = candidate / f"{store}/dep@2.0.0/node_modules/dep"
            other.mkdir(parents=True)
            (other / "index.js").write_text("module.exports = 'other';\n")
            (candidate / dep).rename(candidate / f"{store}/dep-old")
            (candidate / f"{store}/dep@1.0.0/node_modules/dep").symlink_to("../../dep@2.0.0/node_modules/dep")

        for during in (through_link, retarget):
            with self.subTest(during=during.__name__):
                _code, lines = self.x2_run(before=linked, during=during)
                self.assert_candidate_at_end(lines, "candidate checkout: installed package changed: package:node_modules/picomatch")

        def hardlinked(_trusted, candidate):
            # pnpm hardlinks package files from its content store outside the checkout.
            outside = self.root / "pnpm-store-file.js"
            outside.write_text("module.exports = 1;\n")
            (candidate / package / "index.js").unlink()
            os.link(outside, candidate / package / "index.js")

        def through_store(_trusted, _candidate):
            (self.root / "pnpm-store-file.js").write_text("module.exports = 'store edit';\n")

        _code, lines = self.x2_run(before=hardlinked, during=through_store)
        self.assert_candidate_at_end(lines, "installed package changed: package:node_modules/picomatch")

        def escapes(_trusted, candidate):
            (candidate / package / "dep").symlink_to(str(self.root))

        _code, lines = self.x2_run(before=escapes)
        self.assert_declined_at_start(lines, "candidate checkout: installed package unreadable: node_modules/picomatch")

    def test_red_with_or_without_a_verdict_writes_before_any_claim_release(self):
        for verdict in (True, False):
            with self.subTest(verdict=verdict):
                self.calls.clear()
                self.gate_code = 7
                self.gate_verdict = verdict
                code, _ = self.run_carry()
                self.assertEqual(code, 1)
                [record] = self.records()
                self.assertEqual(record["argv"][record["argv"].index("--exit-status") + 1], "7")
                if verdict:
                    self.assertEqual(self.releases(), [])
                else:
                    [release] = self.releases()
                    self.assertLess(self.calls.index(record), self.calls.index(release))

    def test_each_carrier_stop_reason_maps_to_one_closed_stopped_word_on_the_record(self):
        cases = [
            ("local landing started (local-lander)", "yield"),
            ("local cargo started (interactive-builder)", "yield"),
            ("interactive gate started (interactive-agent)", "yield"),
            ("carry switched off", "switch-off"),
            ("runner parent exited", "switch-off"),
            ("carry deadline reached", "deadline"),
            ("gate supervision failed: berth who failed", "supervision"),
        ]
        for reason, word in cases:
            with self.subTest(reason=reason):
                self.calls.clear()
                error = W["_write_carrier_record"](
                    str(self.head), str(self.repo), self.commitment, "eprfs", self.computed,
                    self.commit, 17, self.exited_at, reason, self.runner)
                self.assertIsNone(error)
                [record] = self.records()
                argv = record["argv"]
                self.assertEqual(argv[argv.index("--stopped") + 1], word)
                self.assertEqual(W["_carrier_stop_kind"](reason), word)
                # A stopped run states no attestation and does not even read one: the note at the
                # commit may be an earlier, clean run's (latest put wins).
                for flag in ("--inputs-hash", "--built-at", "--agent-id"):
                    self.assertNotIn(flag, argv)
                self.assertEqual(
                    [c for c in self.calls if c["argv"][0].endswith("brit-build-ref")], [])

    def test_an_unmapped_stop_reason_writes_no_record_and_says_why(self):
        self.calls.clear()
        error = W["_write_carrier_record"](
            str(self.head), str(self.repo), self.commitment, "eprfs", self.computed,
            self.commit, 17, self.exited_at, "a stop nobody named", self.runner)
        self.assertIn("unknown carrier stop reason", error)
        self.assertEqual(self.records(), [])

    def test_legacy_or_misplaced_note_cannot_supply_carrier_evidence(self):
        for override in ({"epoch": 2}, {"epoch": 4}, {"commit": "b" * 40}, {"success": None}):
            with self.subTest(override=override):
                def read(*args, **kwargs):
                    return 0, json.dumps({**self.attestation, **override}), ""
                with mock.patch.dict(os.environ, {"BRIT_BUILD_REF_BIN": "brit-build-ref"}):
                    self.assertIsNone(W["_carrier_attestation"](
                        W["REPO_ROOT"], "eprfs", self.commit, read, success=True))

    def test_failed_attestation_read_omits_all_three_attestation_flags(self):
        self.attestation_code = 1
        code, _ = self.run_carry()
        self.assertEqual(code, 0)
        [record] = self.records()
        for flag in ("--inputs-hash", "--built-at", "--agent-id"):
            self.assertNotIn(flag, record["argv"])

    def test_record_write_failure_is_said_and_does_not_change_the_gate_result(self):
        self.record_code = 9
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertTrue(any("carrier record write failed: record refused" in line for line in lines))
        self.assertIn("gate green", lines[-1])

    def test_candidate_checkout_disables_hooks_lfs_and_attributes_filters(self):
        code, _ = self.run_carry()
        self.assertEqual(code, 0)
        [checkout] = [c for c in self.calls if "worktree" in c["argv"] and "add" in c["argv"]]
        argv = checkout["argv"]
        for setting in ("core.hooksPath=/dev/null", "core.attributesFile=/dev/null",
                        "filter.lfs.smudge=", "filter.lfs.clean=", "filter.lfs.process=",
                        "filter.lfs.required=false"):
            self.assertIn(setting, argv)
        self.assertEqual(checkout["env"]["GIT_LFS_SKIP_SMUDGE"], "1")
        self.assertEqual(checkout["env"]["GIT_ATTR_NOSYSTEM"], "1")

    def test_closure_mismatch_and_unfetchable_commit_make_no_claim(self):
        for mode in ("mismatch", "unfetchable"):
            with self.subTest(mode=mode):
                self.calls.clear()
                self.computed = "c" * 64 if mode == "mismatch" else self.closure
                self.fetch = 1 if mode == "unfetchable" else 0
                code, lines = self.run_carry()
                self.assertEqual(code, 0)
                self.assertEqual(self.claims(), [])
                self.assertEqual(len(lines), 1)
                self.assertIn("closure mismatch" if mode == "mismatch" else "not fetchable", lines[0])

    def test_no_free_seat_or_local_landing_holder_makes_no_carry_claim(self):
        for mode in ("seat", "landing"):
            with self.subTest(mode=mode):
                self.calls.clear()
                self.room = ({"verdict": "refuse", "axis": "seats:cargo", "reason": "full"}
                             if mode == "seat" else {"verdict": "admit", "reason": "free"})
                self.holder = {"holder": "local-lander"} if mode == "landing" else None
                code, lines = self.run_carry()
                self.assertEqual(code, 0)
                self.assertEqual(self.claims(), [])
                self.assertIn("cargo seat" if mode == "seat" else "local dev-integration", lines[-1])

    def test_foreign_cargo_holder_declines_but_the_carriers_own_lease_does_not(self):
        self.cargo_holder = {"holder": "interactive-builder"}
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.claims(), [])
        self.assertIn("local cargo is held by interactive-builder", lines[-1])
        self.assertEqual(len([c for c in self.calls if "say" in c["argv"]]), 1)

        self.calls.clear()
        self.cargo_holder = {"holder": f"held-tool-carry-{os.getpid()}"}
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(len(self.claims()), 1)
        self.assertIn("gate green", lines[-1])

    def test_open_interactive_gate_declines_but_a_carrier_run_does_not(self):
        carrier = self.open_live_run("held-tool-carry:eprfs", "held-tool-carry-other")
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(len(self.claims()), 1)
        self.assertIn("gate green", lines[-1])

        self.calls.clear()
        carrier.unlink()
        self.open_live_run("just gate", "interactive-agent")
        code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertEqual(self.claims(), [])
        self.assertIn("interactive gate is held by interactive-agent", lines[-1])
        self.assertEqual(len([c for c in self.calls if "say" in c["argv"]]), 1)

    def test_failed_gate_verdict_settles_the_claim_and_releases_the_cargo_seat(self):
        self.gate_code = 7
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        [claim] = self.claims()
        valid = claim["argv"][claim["argv"].index("--valid-for") + 1]
        self.assertEqual(valid, "600")  # p90*3 floors to ten minutes
        self.assertEqual(len(self.claims()), 1)
        self.assertIn("only the gate's verdict stands", lines[-1])
        self.assertEqual(len(self.releases()), 0)
        self.assertTrue(any("release" in c["argv"] and "cargo" in c["argv"] for c in self.calls))

    def test_green_without_a_verdict_releases_the_claim_and_retries_release_once(self):
        self.gate_verdict = False
        self.release_failures = 1
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        # F3: exit 0 with no stage from gate-runner publishes nothing and is declined, not vetoed.
        self.assertTrue(any("carried stage decline: no usable stage (absent); exit 0 publishes nothing"
                            in line for line in lines), lines)
        # Slice (c): the carrier record says why nothing was published, so the requester can read it.
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--not-published") + 1], "no-stage")
        self.assertEqual(argv[argv.index("--exit-status") + 1], "0")
        self.assertEqual(len(self.releases()), 2)

    def test_unparseable_successful_claim_is_replayed_released_and_declined_once(self):
        self.claim_replies = [
            (0, "not json", ""),
            (0, json.dumps({"commitment": self.commitment}), ""),
        ]
        self.release_failures = 1
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        self.assertEqual(len(self.claims()), 2)
        self.assertEqual(len(self.releases()), 2)
        self.assertEqual(self.gates(), [])
        self.assertEqual(len(lines), 1)
        self.assertIn("claim returned no commitment; replayed claim released; gate not started", lines[0])
        declines = [call for call in self.calls if "say" in call["argv"]]
        self.assertEqual(len(declines), 1)

    def test_capacity_is_rechecked_immediately_before_gate_and_each_refusal_declines(self):
        for axis, refused in (("ram", "hard"), ("room", "refuse"), ("pool", "hard")):
            with self.subTest(axis=axis):
                self.calls.clear()
                self.capacity = {"ram": "ok", "room": "admit", "pool": "ok"}
                self.capacity[axis] = refused
                self.misses = [self.miss(intent=f"bafyreiintentintentintentintentintentintentintent{axis}")]
                code, lines = self.run_carry()
                self.assertEqual(code, 0)
                self.assertEqual(self.gates(), [])
                self.assertEqual(len(self.releases()), 1)
                self.assertIn("refused", lines[-1])
                self.assertEqual(len([c for c in self.calls if "say" in c["argv"]]), 1)

    def test_gate_gets_head_epr_and_carried_run_kind_without_reuse(self):
        with mock.patch.dict(os.environ, {"GATE_EVIDENCE": "reuse", "GATE_RUN_KIND": "pre-push"}):
            code, _ = self.run_carry()
        self.assertEqual(code, 0)
        [gate] = self.gates()
        self.assertEqual(gate["argv"], ["just", "gate", "eprfs"])
        self.assertEqual(gate["env"]["GATE_RUN_KIND"], "carried")
        self.assertEqual(gate["env"]["EPR_BIN"], str(self.head))
        self.assertNotIn("GATE_EVIDENCE", gate["env"])

    def test_never_pushes_or_lands_and_removes_its_worktree_and_target_slot(self):
        self.make_slot = True
        code, _ = self.run_carry()
        self.assertEqual(code, 0)
        words = [word for call in self.calls for word in call["argv"]]
        self.assertNotIn("push", words)
        self.assertNotIn("--land", words)
        self.assertFalse(any((self.repo / ".worktrees").iterdir()))
        self.assertEqual(list((self.pool / "family").rglob(f"*-wt-carry-{self.commit[:12]}-eprfs")), [])

    def test_a_decided_stop_settles_stopped_even_when_the_gate_ends_green_by_itself(self):
        # Ruling 2: once a stop reason exists the run settles STOPPED with it, whatever the exit:
        # nothing is published, the record carries the stop, and every asset is cleaned up.
        for shortcut in ("green", "self-close"):
            with self.subTest(shortcut=shortcut):
                self.calls.clear()
                self.gate_stop, self.stop_shortcut, self.make_slot = "off", shortcut, True
                Path(self.root, W["CARRY_ON_FILE"]).write_text(W["rfc3339"](self.now + 3600) + "\n")
                code, lines = self.run_carry()
                self.assertEqual(code, 1, lines)
                self.assertIn("yielded: carry switched off", lines[-1])
                self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]])
                [record] = self.records()
                self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "switch-off")
                self.assertEqual(len(self.releases()), 1)
                self.assertFalse(any((self.repo / ".worktrees").iterdir()))
                self.assertEqual(list((self.pool / "family").rglob(
                    f"*-wt-carry-{self.commit[:12]}-eprfs")), [])

    def test_unconfirmed_gate_stop_retains_claim_worktree_slot_and_cargo_seat(self):
        self.gate_stop = "off"
        self.gate_settled = False
        self.make_slot = True
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        self.assertIn("claim, worktree, target slot and cargo seat retained", lines[-1])
        self.assertEqual(self.releases(), [])
        self.assertEqual(self.records(), [])
        self.assertFalse(any("release" in c["argv"] and "cargo" in c["argv"] for c in self.calls))
        self.assertTrue((self.repo / ".worktrees" / f"carry-{self.commit[:12]}-eprfs").exists())

    def test_gate_runner_exception_after_start_retains_every_claimed_asset(self):
        def gate_raises(*_args, **_kwargs):
            raise RuntimeError("gate runner transport broke")

        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry"](self.args(), runner=self.runner, gate_runner=gate_raises)
        self.assertEqual(code, 1)
        self.assertIn("gate state unconfirmed", out.getvalue())
        self.assertEqual(self.releases(), [])
        self.assertFalse(any("release" in c["argv"] and "cargo" in c["argv"] for c in self.calls))
        self.assertTrue((self.repo / ".worktrees" / f"carry-{self.commit[:12]}-eprfs").exists())

    def test_both_off_files_win_over_the_on_marker_without_reading_misses(self):
        for stop in (W["STOP_FILE"], W["CARRY_STOP_FILE"]):
            with self.subTest(stop=stop):
                Path(self.root, stop).touch()
                code, lines = self.run_carry()
                self.assertEqual((code, lines, self.calls), (0, [], []))
                Path(self.root, stop).unlink()

    def test_local_landing_yields_the_gate_and_releases_the_carry(self):
        self.gate_stop = "landing"
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        self.assertIn("yielded: local landing started", lines[-1])
        self.assertEqual(len(self.releases()), 1)

    def test_foreign_cargo_or_interactive_gate_start_yields_the_running_carry(self):
        for mode, reason in (("cargo", "local cargo started (interactive-builder)"),
                             ("interactive", "interactive gate started (interactive-agent)")):
            with self.subTest(mode=mode):
                self.calls.clear()
                self.cargo_holder = None
                runs = self.repo / ".eprfs/status/gate-live/runs"
                if runs.exists():
                    for path in runs.iterdir():
                        path.unlink()
                self.gate_stop = mode
                code, lines = self.run_carry()
                self.assertEqual(code, 1)
                self.assertIn(f"yielded: {reason}", lines[-1])
                self.assertEqual(len(self.releases()), 1)

    def test_switching_off_during_the_gate_stops_and_releases(self):
        self.gate_stop = "off"
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        self.assertIn("yielded: carry switched off", lines[-1])
        self.assertEqual(len(self.releases()), 1)

    def test_expiring_during_the_gate_stops_and_releases(self):
        self.gate_stop = "expired"
        code, lines = self.run_carry()
        self.assertEqual(code, 1)
        self.assertIn("carry opt-in expired at", lines[-2])
        self.assertIn("yielded: carry switched off", lines[-1])
        self.assertEqual(len(self.releases()), 1)

    def test_dead_runner_parent_stops_the_gate_and_releases(self):
        self.gate_stop = "parent"
        alive = mock.Mock(side_effect=[True, True, False])
        with mock.patch.dict(W["cmd_carry"].__globals__, {"_parent_alive": alive}):
            code, lines = self.run_carry(parent_pid=12345)
        self.assertEqual(code, 1)
        self.assertIn("runner parent exited", lines[-1])
        self.assertEqual(len(self.releases()), 1)

    def test_decline_is_said_only_once_for_the_same_miss(self):
        self.computed = "c" * 64
        self.run_carry()
        self.run_carry()
        notes = [c for c in self.calls if "say" in c["argv"]]
        self.assertEqual(len(notes), 1)

    def test_no_cargo_pool_declines_once_without_fetch_claim_or_gate(self):
        with mock.patch.dict(W["cmd_carry"].__globals__, {"cargo_pool_root": lambda: None}):
            code, lines = self.run_carry()
        self.assertEqual(code, 0)
        self.assertIn("no cargo pool", lines[-1])
        words = [word for call in self.calls for word in call["argv"]]
        self.assertNotIn("fetch", words)
        self.assertEqual(self.claims(), [])
        self.assertEqual(self.gates(), [])

    def test_gate_stop_uses_gate_live_now_instead_of_killing_the_wrapper_group(self):
        popens, stop_calls = [], []
        run_log = self.root / "gate.run.jsonl"

        class GateProcess:
            def __init__(self):
                self.done = False

            def poll(self):
                return 17 if self.done else None

            def wait(self, timeout=None):
                self.done = True
                return 17

        gate_process = GateProcess()

        def popen(argv, **kwargs):
            popens.append(list(argv))
            return gate_process

        closes = []

        def runner(argv, timeout=60, cwd=None, env=None):
            self.calls.append({"argv": list(argv), "timeout": timeout, "cwd": str(cwd), "env": env})
            if "open" in argv:
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            if "stop" in argv:
                # gate-live's real contract (gate-live.mjs `stop`, awaitStopAnswer): `--until-stopped`
                # needs `--now`; the runner records gate-stopped naming the request; the run's close
                # is NOT written here, because only its owner (this carrier) closes it; and a plain
                # `--now` is confirmed only once the run has closed as well.
                stop_calls.append(list(argv))
                now, until_stopped = "--now" in argv, "--until-stopped" in argv
                if until_stopped and not now:
                    return 1, "", "[gate-live] --until-stopped needs --now"
                gate_process.done = True
                with run_log.open("a") as stream:
                    stream.write(json.dumps({"kind": "gate-stopped", "project": "eprfs",
                                             "requests": ["5eed5eed5eed5eed"]}) + "\n")
                out = f"stop requested: {run_log} (request 5eed5eed5eed5eed)\n"
                closed = any(json.loads(line).get("kind") == "run-close"
                             for line in run_log.read_text().splitlines() if line.strip())
                if until_stopped or not now or closed:
                    return 0, out + "[gate-live] eprfs stopped by this request\n", ""
                return 2, out + "[gate-live] stop requested but not confirmed by the run within 30 s\n", ""
            if "close" in argv:
                closes.append(argv[argv.index("--outcome") + 1])
                with run_log.open("a") as stream:
                    stream.write(json.dumps({"kind": "run-close", "outcome": closes[-1]}) + "\n")
                return 0, "", ""
            raise AssertionError(argv)

        globals_ = W["run_carried_gate"].__globals__
        clock = SimpleNamespace(time=lambda: self.now, monotonic=lambda: self.monotonic,
                                sleep=lambda _seconds: None)
        with mock.patch.object(globals_["subprocess"], "Popen", side_effect=popen), \
                mock.patch.dict(globals_, {"time": clock}), \
                mock.patch.object(globals_["os"], "killpg", side_effect=AssertionError("killpg")):
            code, _, _, stopped, returned_log, settled, verdict, exited_at = W["run_carried_gate"](
                W["REPO_ROOT"], self.repo, self.commit, "eprfs", {}, W["time"].monotonic() + 10,
                lambda: "carry switched off", runner=runner)
        self.assertEqual((code, stopped, returned_log, settled, verdict),
                         (17, "carry switched off", str(run_log), True, False))
        self.assertRegex(exited_at, r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$")
        [stop] = stop_calls
        self.assertIn("--now", stop)
        self.assertIn("--until-stopped", stop)
        self.assertEqual(stop[stop.index("--run") + 1], str(run_log))
        self.assertEqual(popens, [["just", "gate", "eprfs"]])
        self.assertEqual(closes, ["interrupted"])
        # The fake keeps the contract for the flag too: a plain `stop --now` on a carried run, whose
        # close only the carrier writes, is not confirmed.
        run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
        plain = ["node", "gate-live.mjs", "stop", "--run", str(run_log), "--now"]
        self.assertEqual(runner(plain)[0], 2)
        self.assertEqual(runner(plain[:-1] + ["--until-stopped"])[0], 1)

    def test_failed_berth_who_check_stops_the_gate_and_failed_stop_retries_three_times(self):
        run_log = self.root / "gate-retry.run.jsonl"

        class GateProcess:
            def poll(self):
                return None

        attempts = []

        def runner(argv, timeout=60, cwd=None, env=None):
            if "open" in argv:
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            if "stop" in argv:
                attempts.append(list(argv))
                return 9, "", "stop transport failed"
            raise AssertionError(argv)

        globals_ = W["run_carried_gate"].__globals__
        with mock.patch.object(globals_["subprocess"], "Popen", return_value=GateProcess()):
            result = W["run_carried_gate"](
                W["REPO_ROOT"], self.repo, self.commit, "eprfs", {}, W["time"].monotonic() + 10,
                mock.Mock(side_effect=RuntimeError("berth who failed")), runner=runner)
        self.assertEqual(len(attempts), 3)
        self.assertFalse(result[5])
        self.assertIn("stop unconfirmed after 3 attempts", result[2])

    def test_a_bounded_stop_ends_inside_its_bound_however_its_attempts_fail(self):
        run_log = self.root / "gate-bound.run.jsonl"
        waits = []

        class GateProcess:
            def poll(_self):
                return None

            def wait(_self, timeout=None):
                waits.append(timeout)
                self.monotonic += timeout
                raise subprocess.TimeoutExpired(["just"], timeout)

        def runner(argv, timeout=60, cwd=None, env=None):
            if "open" in argv:
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            self.assertLess(int(argv[argv.index("--wait") + 1]), timeout + 1)
            self.monotonic += timeout  # no answer in all the time it was given
            if confirmed:
                with run_log.open("a") as f:
                    f.write(json.dumps({"kind": "run-close"}) + "\n")
            raise subprocess.TimeoutExpired(argv, timeout)

        globals_ = W["run_carried_gate"].__globals__
        clock = SimpleNamespace(time=lambda: self.now, monotonic=lambda: self.monotonic, sleep=lambda _s: None)
        for confirmed in (False, True):
            for stop_s, bound in ((75, 75), (None, 180)):
                with self.subTest(confirmed=confirmed, stop_s=stop_s), \
                        mock.patch.object(globals_["subprocess"], "Popen", return_value=GateProcess()), \
                        mock.patch.dict(globals_, {"time": clock}):
                    before = self.monotonic
                    result = W["run_carried_gate"](W["REPO_ROOT"], self.repo, self.commit, "eprfs", {},
                                                   before + 10, lambda: "carry switched off", runner=runner, stop_s=stop_s)
                    self.assertFalse(result[5])
                    self.assertLessEqual(self.monotonic - before, bound)
        self.assertEqual(len(waits), 2)

    def test_stale_sweep_requires_a_closed_run_and_no_process_path(self):
        worktree = self.repo / ".worktrees" / "carry-aaaaaaaaaaaa-eprfs"
        worktree.mkdir(parents=True, exist_ok=True)
        os.utime(worktree, (self.now - 1000, self.now - 1000))
        said = []
        globals_ = W["sweep_carry_worktrees"].__globals__
        with mock.patch.dict(globals_, {"_closed_carry_run": lambda *_: None,
                                        "_carry_paths_in_use": lambda *_: False}):
            W["sweep_carry_worktrees"](str(self.repo), 10, self.runner, self.now, said.append,
                                       str(self.pool))
        self.assertTrue(worktree.exists())
        self.assertIn("no closed gate-live run", said[-1])

        said.clear()
        with mock.patch.dict(globals_, {"_closed_carry_run": lambda *_: "closed.run",
                                        "_carry_paths_in_use": lambda *_: True}):
            W["sweep_carry_worktrees"](str(self.repo), 10, self.runner, self.now, said.append,
                                       str(self.pool))
        self.assertTrue(worktree.exists())
        self.assertIn("process still names its assets", said[-1])

    def test_process_scan_sees_worktree_cwd_and_cargo_target_dir(self):
        worktree = self.repo / ".worktrees" / "carry-aaaaaaaaaaaa-eprfs"
        worktree.mkdir(parents=True, exist_ok=True)
        slot = self.pool / "family" / "cd" / f"eprfs-wt-{worktree.name}"
        slot.mkdir(parents=True)
        proc = self.root / "proc"
        pid = proc / "123"
        pid.mkdir(parents=True)
        os.symlink(worktree, pid / "cwd")
        (pid / "environ").write_bytes(b"PATH=/bin\0")
        self.assertTrue(W["_carry_paths_in_use"](str(worktree), str(self.pool), str(proc)))
        (pid / "cwd").unlink()
        os.symlink(self.root, pid / "cwd")
        (pid / "environ").write_bytes(f"CARGO_TARGET_DIR={slot}\0".encode())
        self.assertTrue(W["_carry_paths_in_use"](str(worktree), str(self.pool), str(proc)))
        (pid / "environ").write_bytes(b"PATH=/bin\0")
        self.assertFalse(W["_carry_paths_in_use"](str(worktree), str(self.pool), str(proc)))

    def test_slow_carry_does_not_stop_announce_cadence(self):
        announce_calls, carry_calls = [], []
        clock = [0.0]

        def run_pass(argv, timeout, cancelled=None):
            announce_calls.append(list(argv))
            return 0, "", ""

        def start(argv):
            carry_calls.append(list(argv))
            return {"still": "running"}

        def sleep(seconds):
            clock[0] += seconds

        args = ["run", "--stasis-root", str(self.stasis), "--bin-store", str(self.store),
                "--repo-root", str(self.repo), "--every", "60", "--carry-every", "60", "--passes", "3"]
        globals_ = W["cmd_run"].__globals__
        local_time = SimpleNamespace(time=lambda: T0, monotonic=lambda: clock[0], sleep=sleep)
        with mock.patch.dict(globals_, {"time": local_time}), \
                mock.patch.dict(globals_, {"run_pass": run_pass, "start_async_pass": start,
                                           "poll_async_pass": lambda job: None}), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(W["main"](args), 0)
        self.assertEqual(len(announce_calls), 3)
        self.assertEqual(len(carry_calls), 1)
        self.assertEqual({argv[2] for argv in announce_calls}, {"announce"})


LOCAL = "0123abcd-aaaa-bbbb-cccc-0000000000aa"   # another session moored on this device
SIBLING = "0123abcd-aaaa-bbbb-cccc-0000000000bb"  # a session moored on a sibling device
DID = "did:key:z6MkTESTdeviceTESTdeviceTESTdeviceTESTdevice"


GRANT = "bafyreigrantgrantgrantgrantgrantgrantgrantgrantgrantgrantgrant"
ANSWERER = "0123abcd-aaaa-bbbb-cccc-0000000000a1"
OTHER = "0123abcd-aaaa-bbbb-cccc-0000000000b2"


class CarryWatchArgvContractTest(HeldToolTestCase):
    def test_fixture_is_generated_by_the_watchers_argv_builders(self):
        commit, e = "0123456789abcdef0123456789abcdef01234567", "1123456789abcdef0123456789abcdef01234567"
        attestation = {"inputsHash": "abcdef", "builtAt": "2026-01-02T03:04:00Z", "agentId": "agent-key"}
        record = W["_carrier_record_argv"]
        cases = [
            ("granted-claim", "N1", W["_granted_claim_argv"](
                "@INTENT@", "eprfs", "abcdef", "@MISS@", 600, "@GRANT@", e, "@ROOT@")),
            ("carrier-record-granted", "record", record(
                "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "abcdef", commit, 0, "2026-01-02T03:05:00Z",
                attestation, None, e, grant="@GRANT@")[1:]),
            ("carrier-record-granted-stopped", "record", record(
                "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "abcdef", commit, -15, "2026-01-02T03:06:00Z",
                None, "deadline", None, grant="@GRANT@")[1:]),
            ("carrier-record-unacknowledged", "record", record(
                "/fixture/epr", "@ROOT@", "@CLAIM@", "eprfs", "abcdef", commit, 0, "2026-01-02T03:07:00Z",
                attestation, None, e, grant="@GRANT@", unacknowledged=True)[1:]),
            ("granted-release", "N3", W["_granted_release_argv"]("@CLAIM@", "@GRANT@", "@ROOT@")),
            ("declined-claim", "N2", W["_declined_claim_argv"](
                "@INTENT@", "eprfs", "abcdef", "@MISS@", "@GRANT@", "unanswered", "@ROOT@")),
            ("declined-claim-stopped", "N2", W["_declined_claim_argv"](
                "@INTENT@", "eprfs", "abcdef", "@MISS@", "@GRANT@", "stopped", "@ROOT@")),
            ("declined-claim-missing", "N2", W["_declined_claim_argv"](
                "@INTENT@", "eprfs", "abcdef", "@MISS@", "@GRANT@", "capacity", "@ROOT@",
                missing="household-peer-matthew")),
            ("answerer", "N5", W["_answerer_argv"]("@SESSION@", "@ROOT@")),
            ("observe-unanswered", "N6", W["_carry_observe_argv"](
                "carry-unanswered@1", "@GRANT@", "@MISS@", "@ROOT@")),
            ("observe-grant-expired", "N6", W["_carry_observe_argv"](
                "carry-grant-expired@1", "@GRANT@", "@GRANT@", "@ROOT@")),
            ("carry-show", "N7", W["_carry_show_argv"]("@MISS@", "eprfs", "abcdef", commit, "@GRANT@")),
            ("peer-intents", "N4", W["_peer_intents_argv"]()),
            ("carry-watch", "N9", W["_carry_watch_argv"]("@GRANT@", 60)),
            # C3 follow-up C: the launch argv `epr flow carry watch --code-root R` builds, after the
            # python and script path; flow_carry.rs holds run_watch's argv to these two rows.
            ("launch-supervised", "launch", W["_carry_watch_launch_argv"]("@GRANT@", "@STORE@", 60)),
            ("launch-supervised-default-every", "launch", W["_carry_watch_launch_argv"]("@GRANT@", "@STORE@")),
        ]
        fixture = HERE.parents[1] / "elohim/eprfs/epr-cli/tests/fixtures/carry-watch-argv.json"
        expected = json.loads(fixture.read_text())
        self.assertEqual([(row["name"], row["argv"]) for row in expected],
                         [(name, argv) for name, _contract, argv in cases])
        self.assertEqual([row["contract"] for row in expected], [contract for _, contract, _ in cases])
        # A reason outside R3's closed set is never sent.
        with self.assertRaises(ValueError):
            W["_declined_claim_argv"]("@INTENT@", "eprfs", "abcdef", "@MISS@", "@GRANT@", "busy", "@ROOT@")
        # Nor is a missing item outside the household's closed form.
        for item in ("", "household", "household-peer-", "household-peer-A/b", "household-fixture x",
                     "household-peer-a\n", "fixture"):
            with self.subTest(item=item), self.assertRaises(ValueError):
                W["_declined_claim_argv"]("@INTENT@", "eprfs", "abcdef", "@MISS@", "@GRANT@", "capacity",
                                          "@ROOT@", missing=item)


class TrustedNodeEvalTest(HeldToolTestCase):
    def test_a_trusted_eval_program_can_import_the_gate_evidence_chain(self):
        # Real node, real ci-ignore.mjs: under a bare --eval it throws at import (argv[1] undefined),
        # which every trusted program reaches through gate-evidence.mjs. The rehearsal found it.
        if not shutil.which("node"):
            self.skipTest("node is not installed")
        target = Path(W["REPO_ROOT"], "genesis/orchestrator/ci-ignore.mjs").as_uri()
        program = f"await import({json.dumps(target)}); process.stdout.write('imported');"
        argv = W["_node_eval_argv"](program)
        self.assertEqual(argv[:4], ["node", "--input-type=module", "--eval", program])
        code, out, err = W["run_command"](argv, timeout=60, cwd=W["REPO_ROOT"])
        self.assertEqual((code, out), (0, "imported"), err)
        bare = W["run_command"](argv[:4], timeout=60, cwd=W["REPO_ROOT"])
        self.assertNotEqual(bare[0], 0, "a bare --eval still fails: the label is what makes it work")


class GateLiveOpenTest(HeldToolTestCase):
    def test_the_run_path_is_read_as_real_gate_live_open_prints_it(self):
        # Real node, real gate-live.mjs: `open` prints the run log's path alone, not JSON. The
        # rehearsal's gate never started while the watcher parsed it as JSON.
        if not shutil.which("node"):
            self.skipTest("node is not installed")
        with tempfile.TemporaryDirectory() as root:
            code, out, err = W["run_command"](
                ["node", str(Path(W["REPO_ROOT"], "genesis/orchestrator/gate-live.mjs")), "open", "--sha",
                 "0123456789abcdef0123456789abcdef01234567", "--target", "held-tool-carry:schema-dna",
                 "--session", "held-tool-test"], timeout=30, cwd=root)
            self.assertEqual(code, 0, err)
            path = W["_gate_live_run_path"](out)
            self.assertIsNotNone(path, out)
            self.assertTrue(os.path.isfile(path))
            self.assertTrue(os.path.realpath(path).startswith(os.path.realpath(root)))
        for refused in ("", '{"path": "/x.jsonl"}', "relative.jsonl", "/a.jsonl\n/b.jsonl", "/not-a-log"):
            self.assertIsNone(W["_gate_live_run_path"](refused), refused)


class PoolPressureTest(HeldToolTestCase):
    def test_the_pressure_probe_prints_cargo_pool_status_verdict_without_the_family_walk(self):
        # Real bash, real pool-lib.sh: `cargo-pool status` walked every family for over five minutes
        # on the rehearsal device, so the probe reads only the verdict that command prints.
        with tempfile.TemporaryDirectory() as pool:
            env = dict(os.environ, CARGO_TARGET_POOL_ROOT=pool, POOL_PARENT_REPO=pool)
            code, out, err = W["run_command"](W["_pool_pressure_argv"](W["REPO_ROOT"]), timeout=30,
                                              cwd=W["REPO_ROOT"], env=env)
            self.assertEqual(code, 0, err)
            pct = int(subprocess.run(["df", "-P", pool], capture_output=True, text=True, check=True)
                      .stdout.splitlines()[1].split()[4].rstrip("%"))
            verdict = "critical" if pct >= 90 else "warn" if pct >= 80 else "ok"
            self.assertEqual(out, f"status={verdict}\n")
            self.assertTrue(os.path.isdir(os.path.join(pool, "family")))


class CarryWatchFixture(CarryFixture):
    """`carry-watch` on the carry fixture, extended with replies for the grant-bound verbs."""

    def setUp(self):
        super().setUp()
        self.bin = self.root / "bin"
        self.bin.mkdir()
        for name in ("just", "pnpm"):
            (self.bin / name).write_text("#!/bin/sh\nexit 99\n")
            (self.bin / name).chmod(0o755)
        self.just_version = "1.58.0"
        self.holder_kinds = ["grant", "session"]
        self.verify = [self.verified()]  # the last reply repeats
        self.show = {"status": "proposed", "reason": None, "reasonCode": None}
        self.moorings = [ANSWERER, OTHER]
        self.dseq = {ANSWERER: 41, OTHER: 42}
        self.said = {}  # session -> notes; None replies with the ack for that session's own note
        self.acks = {ANSWERER: True}
        self.eligible = {ANSWERER: True, OTHER: True}
        self.posted_fetch = 0
        self.ancestor = 0
        self.install = {}
        self.observed = []
        self.misses = [self.miss()]
        self.intents_seconds = 0  # how long the intents read takes on the fixture clock
        self.intents_fail = None  # an exit code the intents read fails with
        self.answerer_seconds = 0  # how long the eligibility read takes on the fixture clock
        self.claim_refusal = None  # an N1 refusal line for the granted claim, as `<code>: <detail>`
        # What `epr flow halts` answers, the last reply repeating. None: no carry may ask it, so a
        # call fails the test (the attended carry never reads it).
        self.halts = None
        self.old_recorder = False  # an epr from before `carry record --acknowledged`
        self.expected = {"trusted": self.expectation(), "candidate": self.expectation()}
        # W3: berth's policy file, as berth itself resolves it, and E's blobs for the served files.
        self.policy = self.root / "pool-policy.json"
        self.policy.write_text('{"fixture": "policy"}\n')
        # R12, W6: E's and the candidate's trees, the blobs trusted code reads from them, this
        # device's module stores, and the modules a carry materialises.
        self.blobs = {}
        self.blob_bytes = {}  # the same blobs as bytes, for a binary read
        self.served_bytes = {}  # oid -> bytes a binary read returns instead of the blob's own
        self.trees = {self.exec_root: self.base_tree()}
        self.trees[self.commit] = dict(self.trees[self.exec_root])
        self.stores_missing_pin = set()
        for name in ("elohim/brit", "sophia"):
            (self.repo / ".git" / "modules" / name).mkdir(parents=True)
        self.module_heads = {}
        self.module_dirty = {}
        self.module_adds = []
        self.module_removes = []
        self.own_seats = []
        self.gate_never_starts = None
        self.launch_refusals = []
        self.install_seconds = {}  # worktree name -> seconds its install takes on the fixture clock
        self.on_install = {}  # worktree name -> called as its install returns
        self.on_sleep = None  # called once, at the next sleep that advances the clock
        self.seat_ttl_none = False
        self.on_checkout = None  # called with each fresh checkout's path, after its blobs are written
        # W1: the granted claim as the native record lists it (`carriedBy`), held by the fixture.
        self.live_claim = None
        self.claim_lost = False  # the claim is gone from the native record (released elsewhere)
        # The ack window is waited on a clock that advances by each sleep.
        clock = SimpleNamespace(time=lambda: self.now, monotonic=lambda: self.monotonic,
                                sleep=self.sleep)
        # F1: each follow the barrier runs, and what the device head answers (default: unchanged at
        # the tool's head, no source change). Brit's head sits beside epr's in the bin store.
        self.follows = []
        self.follow_replies = {}
        (self.store / "brit").mkdir(parents=True, exist_ok=True)
        (self.store / "brit" / "current.json").write_text(json.dumps({"cid": CID_BRIT}))
        # Each release is a store directory of binaries; one that runs says which release it is.
        self.ran = self.root / "ran.log"
        for tool, cid, names in (("brit", CID_BRIT, ("brit", "brit-build-ref", "rakia")),
                                 ("brit", CID_BRIT2, ("brit", "brit-build-ref", "rakia")),
                                 ("epr", CID_EPR2, ("epr",))):
            (self.store / tool / cid).mkdir(parents=True, exist_ok=True)
            for name in names:
                binary = self.store / tool / cid / name
                binary.write_text(f"#!/bin/sh\necho '{name} {cid}' >> '{self.ran}'\n")
                binary.chmod(0o755)
        patch = mock.patch.dict(W["cmd_carry_watch"].__globals__, {
            "time": clock, "_carry_paths_in_use": lambda *_args: False, "run_follow": self.fake_follow})
        patch.start()
        self.addCleanup(patch.stop)
        # The gate runs this file with a relative entry on PATH (node_modules/.bin). The watcher drops
        # and reports such entries (C3 R4 S3), so the fixture hands it the caller's absolute ones only.
        callers = os.pathsep.join(part for part in os.environ.get("PATH", "").split(os.pathsep)
                                  if os.path.isabs(part))
        env = mock.patch.dict(os.environ, {"PATH": f"{self.bin}{os.pathsep}{callers}",
                                           "HOME": str(self.root)})
        env.start()
        self.addCleanup(env.stop)

    def fake_follow(self, argv, timeout, cwd, env, waiting, every=None):
        argv = [str(v) for v in argv]
        tool = argv[argv.index("--tool") + 1]
        self.follows.append(dict(argv=argv, timeout=timeout, cwd=str(cwd), env=env))
        self.calls.append(dict(argv=argv, timeout=timeout, cwd=str(cwd), env=None))
        reply = self.follow_replies.get(tool)
        if callable(reply):
            reply = reply(waiting)
        if reply is None:
            reply = (0, json.dumps({"followed": False, "why": "no source change", "attempt": {
                "outcome": "unchanged", "kind": "no-source-change", "head": self.tool_head(tool)}}), "")
        return reply

    def tool_head(self, tool):
        return json.loads((self.store / tool / "current.json").read_text())["cid"]

    def set_head(self, tool, cid):
        (self.store / tool / "current.json").write_text(json.dumps({"cid": cid}))

    def sleep(self, seconds):
        self.now += seconds
        self.monotonic += seconds
        if self.on_sleep and seconds > 0:
            hook, self.on_sleep = self.on_sleep, None
            hook()

    def blob(self, text):
        data = text.encode() if isinstance(text, str) else text
        oid = W["_git_blob_id"](data, 40)
        self.blobs[oid] = data.decode("utf-8", "replace")
        self.blob_bytes[oid] = data
        return ("100644", "blob", oid)

    def base_tree(self):
        """E's tree as trusted code reads it: the install inputs, the submodule declaration, two
        attested pins, and the three served files' real bytes."""
        tree = {
            ".gitmodules": self.blob('[submodule "sophia"]\n\tpath = sophia\n\turl = https://example.invalid/s\n'
                                     '[submodule "elohim/brit"]\n\tpath = elohim/brit\n'
                                     '\turl = https://example.invalid/b\n'),
            W["ATTESTED_LIST"]: self.blob("# attested\nelohim/brit\nsophia\n"),
            W["BOOTSTRAP_INVENTORY"]: self.blob(json.dumps({"lookup": {"node": {
                "lockfile": "pnpm-lock.yaml",
                "layoutFiles": [".npmrc", "pnpm-workspace.yaml", "package.json",
                                "genesis/orchestrator/package.json", ".pnpmfile.cjs"]}}})),
            "pnpm-workspace.yaml": self.blob("packages:\n  - genesis/orchestrator\n  - app/*\n"
                                             "  - '!app/held'\n\nonlyBuiltDependencies:\n  - esbuild\n"),
            "pnpm-lock.yaml": self.blob("lockfileVersion: '9.0'\n"),
            "package.json": self.blob('{"name": "root"}\n'),
            ".npmrc": self.blob("shamefully-hoist=true\n"),
            "genesis/orchestrator/package.json": self.blob('{"name": "orchestrator"}\n'),
            "app/web/package.json": self.blob('{"name": "web"}\n'),
            "app/held/package.json": self.blob('{"name": "held"}\n'),
            "docs/example/package.json": self.blob('{"name": "not-a-workspace-package"}\n'),
            "elohim/brit": ("160000", "commit", "1" * 40),
            "sophia": ("160000", "commit", "2" * 40),
        }
        for (_, rel), path in zip(W["SERVED_PATHS"], (W["__file__"], W["berth_bin"](), self.policy)):
            tree[rel] = self.blob(Path(path).read_bytes())
        # W3: berth's import closure, as the checkout berth lives in holds it.
        for rel, data in self.berth_imports().items():
            tree[rel] = self.blob(data)
        return tree

    @staticmethod
    def berth_root():
        return Path(os.path.realpath(W["berth_bin"]())).parents[3]

    def berth_imports(self):
        found = {}
        for root in W["BERTH_IMPORT_ROOTS"]:
            for directory, dirs, files in os.walk(self.berth_root() / root):
                dirs[:] = [d for d in dirs if d != "__pycache__"]
                for name in files:
                    rel = os.path.relpath(os.path.join(directory, name), self.berth_root())
                    if W["_berth_import_path"](rel):
                        found[rel] = Path(directory, name).read_bytes()
        return found

    def tree_reply(self, argv):
        commit = argv[7]
        rows = self.trees.get(commit)
        if rows is None:
            return 128, "", f"fatal: not a tree object: {commit}"
        wanted = argv[argv.index("--") + 1:] if "--" in argv else None
        listing = "".join(f"{mode} {kind} {oid}\t{path}\0" for path, (mode, kind, oid) in sorted(rows.items())
                          if wanted is None or any(path == w or path.startswith(w + "/") for w in wanted))
        return 0, listing, ""

    def module_reply(self, argv):
        """A trusted Git call into a module store (`--git-dir`), on the fixture's disk."""
        target = argv[argv.index("--git-dir") + 1]
        if "--work-tree" in argv:
            full = argv[argv.index("--work-tree") + 1]
            if "rev-parse" in argv:
                head = self.module_heads.get(full)
                if head is None:
                    rel = os.path.relpath(full, self.carry_worktree())
                    head = self.trees[self.commit][rel][2]
                return 0, head + "\n", ""
            if "status" in argv:
                return 0, self.module_dirty.get(os.path.relpath(full, self.carry_worktree()), ""), ""
            if "ls-files" in argv:
                return 0, "", ""
        if "cat-file" in argv:
            store = os.path.relpath(target, self.repo / ".git" / "modules")
            return (1 if store in self.stores_missing_pin else 0), "", ""
        if argv[-4:-2] == ["add", "--detach"] or "add" in argv:
            full = Path(argv[-2])
            admin = Path(target) / "worktrees" / full.name
            admin.mkdir(parents=True, exist_ok=True)
            (admin / "gitdir").write_text(f"{full}/.git\n")  # as git writes it
            full.mkdir(parents=True, exist_ok=True)
            (full / ".git").write_text(f"gitdir: {admin}\n")
            self.module_adds.append(str(full))
            return 0, "", ""
        if "remove" in argv:
            full = Path(argv[-1])
            gitfile = full / ".git"
            if gitfile.is_file():
                import shutil
                shutil.rmtree(gitfile.read_text().split(": ", 1)[1].strip(), ignore_errors=True)
                shutil.rmtree(full, ignore_errors=True)
            self.module_removes.append(str(full))
            return 0, "", ""
        if "prune" in argv:
            return 0, "", ""
        raise AssertionError(f"unexpected module call: {argv}")

    def carry_worktree(self):
        return self.repo / ".worktrees" / f"carry-{self.commit[:12]}-eprfs"

    def gate(self, trusted, worktree, commit, project, env, deadline, stop_reason, runner=None,
             launch_check=None, stop_s=None):
        self.stop_seconds = stop_s
        if self.gate_never_starts:
            raise W["GateNeverStarted"](self.gate_never_starts)
        if launch_check is not None:
            why = launch_check()
            if why:
                self.launch_refusals.append(why)
                raise W["GateNeverStarted"](why)
        return super().gate(trusted, worktree, commit, project, env, deadline, stop_reason, runner=runner)

    def verified(self, **changes):
        bound = {"steward": "human:fixture", "runner": "did:key:z6MkLOCAL", "projects": ["eprfs", "schema-dna"],
                 "refs": ["refs/heads/self/*"], "validFrom": iso(self.now - 60),
                 "validUntil": iso(self.now + 86400)}
        bound.update(changes)
        return {"status": "verified", "checks": [], "verifiedBound": bound}

    @staticmethod
    def refused(*checks):
        return {"status": "failed", "checks": [{"check": check, "passed": False} for check in checks],
                "verifiedBound": None}

    def args(self, **changes):
        values = dict(grant=GRANT, every=60, passes=1, repo_root=str(self.repo), bin_store=str(self.store),
                      stasis_root=str(self.stasis), carry_deadline_s=None, now=None)
        values.update(changes)
        return SimpleNamespace(**values)

    def runner(self, argv, timeout=60, cwd=None, env=None, binary=False):
        argv = [str(v) for v in argv]
        head = str(self.head)
        record = dict(argv=argv, timeout=timeout, cwd=str(cwd) if cwd else None,
                      env=dict(env) if env is not None else None)
        if argv[1:] == ["--version"] and argv[0].endswith("/just"):
            self.calls.append(record)
            return 0, f"just {self.just_version}\n", ""
        if argv[-1] == W["BERTH_POLICY_PROBE_LABEL"]:
            self.calls.append(record)
            return 0, f"{self.policy}\n", ""
        if argv[:4] == ["git", "-C", str(self.repo), "ls-tree"]:
            self.calls.append(record)
            return self.tree_reply(argv)
        if argv[:5] == ["git", "-C", str(self.repo), "cat-file", "blob"]:
            self.calls.append(record)
            commit, path = argv[5].split(":", 1)
            row = self.trees.get(commit, {}).get(path)
            if row is None:
                return 128, "", f"fatal: path '{path}' does not exist in '{commit}'"
            if binary:
                return 0, self.served_bytes.get(row[2], self.blob_bytes[row[2]]), ""
            return 0, self.blobs[row[2]], ""
        if argv[0] == "git" and "--git-dir" in argv:
            self.calls.append(record)
            return self.module_reply(argv)
        if argv[0] == "git" and "worktree" in argv and "add" in argv:
            # A checkout writes the commit's blobs (the install inputs pnpm will read among them).
            self.calls.append(record)
            target = Path(argv[-2])
            target.mkdir(parents=True)
            if target.name.startswith("carry-"):
                # As git does: the registration <common dir>/worktrees/<name> and the link to it.
                registration = Path(os.path.realpath(self.repo / ".git")) / "worktrees" / target.name
                registration.mkdir(parents=True)
                (registration / "gitdir").write_text(f"{target}/.git\n")
                (target / ".git").write_text(f"gitdir: {registration}\n")
            for rel, (mode, kind, oid) in self.trees.get(argv[-1], {}).items():
                if kind == "blob":
                    (target / rel).parent.mkdir(parents=True, exist_ok=True)
                    if mode == "120000":
                        (target / rel).symlink_to(self.blobs[oid])
                        continue
                    (target / rel).write_text(self.blobs[oid])
                    if mode == "100755":
                        (target / rel).chmod(0o755)
            if self.on_checkout:
                self.on_checkout(target)
            return 0, "", ""
        if argv[1:3] == ["claim", "cargo"] and "--grant" in argv:
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            if code == 0:
                self.own_seats.append({"holder": f"grant:{argv[argv.index('--grant') + 1]}",
                                       "pid": int(argv[argv.index("--pid") + 1]),
                                       "expires_at": None if self.seat_ttl_none
                                       else self.now + int(argv[argv.index("--ttl") + 1])})
            return code, out, err
        if argv[1:3] == ["release", "cargo"] and "--grant" in argv:
            self.own_seats = [seat for seat in self.own_seats
                              if seat["pid"] != int(argv[argv.index("--pid") + 1])]
            return super().runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
        if argv[1:3] == ["who", "cargo"]:
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            return code, json.dumps(json.loads(out) + list(self.own_seats)), err
        if argv[0].endswith("/pnpm"):
            self.calls.append(record)
            self.sleep(self.install_seconds.get(Path(cwd).name, 0))
            if Path(cwd).name in self.on_install:
                self.on_install[Path(cwd).name]()
            return self.install.get(Path(cwd).name, 0), "", "install refused" if self.install.get(Path(cwd).name) else ""
        if argv[1:3] == ["capabilities", "--json"]:
            self.calls.append(record)
            return 0, json.dumps({"holder_kinds": self.holder_kinds, "verbs": []}), ""
        if argv[1:4] == ["status", "--json", "--no-peer"]:
            self.calls.append(record)
            return 0, json.dumps({"moorings": [{"session": s} for s in self.moorings]}), ""
        if len(argv) > 2 and argv[1] == "say" and argv[3].startswith("carrier:"):
            self.calls.append(record)
            to = argv[argv.index("--to") + 1]
            return 0, "", f"berth say: note #{self.dseq[to]} at {iso(self.now)} to {to}\n"
        if argv[1:2] == ["said"]:
            self.calls.append(record)
            session = argv[argv.index("--session") + 1]
            notes = self.said.get(session)
            if notes is None and self.acks.get(session):
                notes = [{"session": session, "to": None, "text": f"carry-ack #{self.dseq[session]}",
                          "dseq": 900, "at": self.now, "from_device": "did:key:z6MkLOCAL"}]
            notes = [{k: v for k, v in note.items() if k != "_after"} for note in notes or []
                     if note.get("_after", 0) <= self.now]
            return 0, json.dumps(notes), ""
        if argv[:4] == [head, "flow", "carry", "verify-grant"]:
            self.calls.append(record)
            reply = self.verify.pop(0) if len(self.verify) > 1 else self.verify[0]
            return (0 if reply["status"] == "verified" else 1), json.dumps(reply), ""
        if argv[:3] == [head, "flow", "halts"] and self.halts is not None:
            self.calls.append(record)
            reply = self.halts.pop(0) if len(self.halts) > 1 else self.halts[0]
            if isinstance(reply, BaseException):
                raise reply
            return reply
        if argv[:4] == [head, "flow", "carry", "record"] and self.old_recorder and "--acknowledged" in argv:
            self.calls.append(record)
            return 2, "", "invalid arguments: unknown carry record argument `--acknowledged`\n"
        if argv[:4] == [head, "flow", "carry", "show"]:
            self.calls.append(record)
            return (0 if self.show["status"] == "proposed" else 1), json.dumps(self.show), ""
        if argv[:4] == [head, "flow", "carry", "answerer"]:
            self.calls.append(record)
            self.sleep(self.answerer_seconds)
            session = argv[argv.index("--session") + 1]
            ok = self.eligible.get(session, False)
            return (0 if ok else 1), json.dumps({"session": session, "eligible": ok,
                                                 "reason": None if ok else "not-live"}), ""
        if argv[:4] == [head, "flow", "carry", "observe"]:
            self.calls.append(record)
            self.observed.append((argv[argv.index("--measure") + 1], argv[argv.index("--subject") + 1]))
            return 0, json.dumps({"written": True}), ""
        if "fetch" in argv and argv[-1].endswith(W["POSTED_REF"]):
            self.calls.append(record)
            return self.posted_fetch, "", "posted fetch refused" if self.posted_fetch else ""
        if "merge-base" in argv and "--is-ancestor" in argv:
            self.calls.append(record)
            return self.ancestor, "", "not a commit" if self.ancestor > 1 else ""
        if argv[:3] == [head, "flow", "intend"] and "--valid-for" in argv and self.claim_refusal:
            # As N1 refuses: one line, exit 2, nothing appended.
            self.calls.append(record)
            return 2, "", self.claim_refusal + "\n"
        if argv[:2] == [head, "peer"]:
            # As the native verb (N4) prints: no --root, and this device's declines per miss.
            self.assertNotIn("--root", argv)
            if self.intents_seconds > timeout:
                # As run_command does when a child outlives its budget.
                self.calls.append(record)
                raise subprocess.TimeoutExpired(argv, timeout)
            self.sleep(self.intents_seconds)
            if self.intents_fail is not None:
                self.calls.append(record)
                return self.intents_fail, "", "peer daemon unreachable"
            listed, self.misses = self.misses, [
                dict(miss, carriedBy=list(miss.get("carriedBy") or []) + (
                    [self.live_claim[1]] if self.live_claim and not self.claim_lost
                    and self.live_claim[0] == miss.get("event") else []))
                for miss in self.misses]
            try:
                return super().runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
            finally:
                self.misses = listed
        if argv[:3] == [head, "flow", "intend"] and "--valid-for" in argv:
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            if code == 0:
                # As write_carry: a live claim of this device's on the miss is returned unchanged
                # (appended: false); otherwise one is made. The receipt names its validUntil.
                if self.live_claim and self.live_claim[0] == argv[argv.index("--miss") + 1] \
                        and not self.claim_lost:
                    until, appended = self.live_claim[2], False
                else:
                    until, appended = int(self.now) + int(argv[argv.index("--valid-for") + 1]), True
                    self.live_claim = (argv[argv.index("--miss") + 1], {
                        "device": "did:key:z6MkLOCAL", "until": iso(until)}, until)
                    self.claim_lost = False
                try:
                    reply = json.loads(out)
                except ValueError:
                    reply = None
                if isinstance(reply, dict) and "commitment" in reply and "validUntil" not in reply:
                    reply.update(validUntil=until, appended=appended)
                    out = json.dumps(reply)
            return code, out, err
        if argv[:4] == [head, "flow", "carry", "record"]:
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            if code == 0:
                self.live_claim = None  # the verdict settles the miss; no claim is listed on it
            return code, out, err
        if argv[:3] == [head, "flow", "intend"] and "--declined" in argv:
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            if code == 0:
                self.live_claim = None
            return code, out, err
        if argv[:3] == [head, "flow", "intend"] and "--release-carry" in argv:
            if not self.release_failures and (self.live_claim is None or self.claim_lost):
                self.calls.append(record)
                self.live_claim, self.claim_lost = None, False  # it ended elsewhere already
                commitment = argv[argv.index("--release-carry") + 1]
                return 2, "", f"invalid arguments: carry commitment {commitment} {W['RELEASE_ENDED']}\n"
            code, out, err = super().runner(argv, timeout=timeout, cwd=cwd, env=env)
            if code == 0:
                self.live_claim = None
            return code, out, err
        return super().runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)

    def run_watch(self, **changes):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry_watch"](self.args(**changes), runner=self.runner, gate_runner=self.gate)
        return code, out.getvalue().splitlines()

    def epr_calls(self, *verb):
        return [c for c in self.calls if c["argv"][:1 + len(verb)] == [str(self.head), *verb]]

    def granted_claims(self):
        return [c for c in self.epr_calls("flow", "intend") if "--valid-for" in c["argv"]]

    def declined(self):
        return [c["argv"][c["argv"].index("--declined") + 1] for c in self.epr_calls("flow", "intend")
                if "--declined" in c["argv"]]

    def proposals(self):
        return [c for c in self.calls if len(c["argv"]) > 3 and c["argv"][1] == "say"
                and c["argv"][3].startswith("carrier:")]

    def seats(self):
        return [c["argv"] for c in self.calls if c["argv"][1:3] in (["claim", "cargo"], ["release", "cargo"])]


class CarryUnderGrantTest(CarryWatchFixture):
    """The steward's ruling of 2026-12-25: a device may carry with no live yes when a grant he has
    already given covers the job. `berth.carry.acknowledge: "grant"` in E's pool policy turns it on."""

    CLEAR = (0, json.dumps({"answer": "clear", "halts": [], "unknown": []}), "")
    HALTED = (3, json.dumps({"answer": "halted", "halts": [{"cid": "bafyreihalt", "why": "stop"}],
                             "unknown": []}), "")
    # Every way the device can fail to show that no stop stands. The last is an epr without the verb.
    UNREADABLE = {
        "unknown": (1, json.dumps({"answer": "unknown", "halts": [], "unknown": [
            {"device": None, "cause": "the flow log is gone"}]}), ""),
        "exit 0 without a clear answer": (0, json.dumps({"answer": "unknown"}), ""),
        "a clear answer with a failing exit": (1, json.dumps({"answer": "clear"}), ""),
        "not an object": (0, "[]", ""),
        "timeout": subprocess.TimeoutExpired(["epr"], 60),
        "no such verb": (2, "", "invalid arguments: unknown flow subcommand halts\n"),
    }

    def setUp(self):
        super().setUp()
        self.halts = [self.CLEAR]
        self.pauses = []  # what the watcher slept, on the fixture clock
        W["cmd_carry"].__globals__["time"].sleep = self.pauses.append
        self.moorings = []
        self.set_policy({"berth": {"carry": {"acknowledge": "grant"}}})

    def set_policy(self, value):
        self.policy.write_text(value if isinstance(value, str) else json.dumps(value))
        self.trees[self.exec_root][W["POOL_POLICY"]] = self.blob(self.policy.read_bytes())

    def reset(self):
        self.calls.clear()
        Path(self.root, W["DECLINE_LEDGER"]).unlink(missing_ok=True)
        self.launch_refusals, self.verify, self.halts = [], [self.verified()], [self.CLEAR]
        self.during_gate, self.on_install, self.gate_stop = None, {}, None
        self.live_claim, self.claim_lost, self.observed = None, False, []
        with contextlib.suppress(FileNotFoundError):
            os.remove(self.stop_file())

    def stop_file(self):
        return Path(self.stasis).parent / W["CARRY_STOP_FILE"]

    def published(self):
        return [c for c in self.calls if "--publish-carried" in c["argv"]]

    def released(self):
        return [c for c in self.epr_calls("flow", "intend") if "--release-carry" in c["argv"]]

    def grant_failures(self):
        return {
            "expired": self.refused("grant has not expired"),
            "revoked": self.refused("no revocation names the clause"),
            "voided": self.refused("no void names the Commitment"),
            "unreadable": {"status": "failed", "verifiedBound": None, "checks": [
                {"check": "the flow log is readable", "passed": False, "basis": "unreadable"}]},
        }

    def test_a_covered_job_runs_with_no_session_and_the_record_says_nobody_acknowledged(self):
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual((self.proposals(), self.epr_calls("flow", "carry", "answerer")), ([], []))
        self.assertEqual((len(self.granted_claims()), len(self.gates()), len(self.published())), (1, 1, 1))
        self.assertEqual((self.declined(), self.observed), ([], []))
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--acknowledged") + 1], "none")
        self.assertEqual(argv[argv.index("--grant") + 1], GRANT)
        self.assertNotIn("--stopped", argv)
        self.assertTrue(any("no session was asked" in line and GRANT in line for line in lines), lines)
        self.assertFalse(any("acknowledged by" in line for line in lines), lines)

    def test_stops_and_the_grant_are_read_again_before_the_claim_the_launch_and_the_publication(self):
        _code, lines = self.run_watch()
        kinds = []
        for call in self.calls:
            argv = call["argv"]
            name = ("halts" if argv[1:3] == ["flow", "halts"]
                    else "grant" if argv[1:4] == ["flow", "carry", "verify-grant"]
                    else "claim" if "--valid-for" in argv
                    else "gate" if argv[:2] == ["just", "gate"]
                    else "publish" if "--publish-carried" in argv else None)
            if name:
                kinds.append(name)
        claim, gate, publish = kinds.index("claim"), kinds.index("gate"), kinds.index("publish")
        self.assertEqual(kinds[claim - 2:claim], ["halts", "grant"], lines)
        self.assertEqual(kinds[gate - 2:gate], ["halts", "grant"], lines)
        self.assertEqual(kinds[gate + 1:publish], ["halts", "grant"], lines)

    def test_a_signal_after_the_last_poll_still_withholds_the_result(self):
        for acknowledge in ("grant", "session"):
            with self.subTest(acknowledge=acknowledge):
                self.reset()
                self.set_policy({"berth": {"carry": {"acknowledge": acknowledge}}})
                self.moorings = [] if acknowledge == "grant" else [ANSWERER]
                self.during_gate = lambda *_a: signal.raise_signal(signal.SIGTERM)
                _code, lines = self.run_watch()
                self.assertEqual((len(self.gates()), self.published(), self.declined()), (1, [], ["stopped"]), lines)
                [record] = self.records()
                self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "switch-off")

    def test_a_restarted_watcher_does_not_run_a_miss_again_whose_decline_was_not_written(self):
        self.gate_code, self.gate_verdict = 1, False
        real = self.runner

        def refusing(argv, **kwargs):
            return (1, "", "the log is locked") if "--declined" in argv else real(argv, **kwargs)
        with mock.patch.object(self, "runner", refusing):
            _code, lines = self.run_watch()
            self.assertTrue(any("the declined claim was not written" in line for line in lines), lines)
            self.live_claim = None
            _code, lines = self.run_watch()  # a new CarryWatch, which knows only what is on disk
        self.assertEqual(len(self.gates()), 1, lines)

    def test_a_run_that_cannot_be_written_down_says_so(self):
        os.makedirs(os.path.join(self.root, W["DECLINE_LEDGER"]))
        _code, lines = self.run_watch()
        self.assertTrue(any("the run could not be written down" in line for line in lines), lines)
        self.assertEqual(len(self.published()), 1, lines)
        os.rmdir(os.path.join(self.root, W["DECLINE_LEDGER"]))

    def test_each_session_gets_one_note_after_the_claim_and_a_failed_note_changes_nothing(self):
        self.moorings = [ANSWERER, OTHER]
        _code, lines = self.run_watch()
        notes = self.proposals()
        self.assertEqual([c["argv"][c["argv"].index("--to") + 1] for c in notes], [ANSWERER, OTHER], lines)
        [claim] = self.granted_claims()
        for note in notes:
            text = note["argv"][-1]
            self.assertGreater(self.calls.index(note), self.calls.index(claim))
            self.assertLess(self.calls.index(note), self.calls.index(self.gates()[0]))
            self.assertEqual(note["argv"][3], f"carrier:{GRANT[:12]}")
            self.assertTrue(text.startswith(
                f"carry-notice@1 miss={self.misses[0]['event']} project=eprfs commit={self.commit} "
                f"closure={self.closure} grant={GRANT} until="), text)
            self.assertIn("no session was asked", text)
            # The note goes out at the claim: checks still stand between it and the gate.
            self.assertIn("this device has claimed it and will run it under the steward's grant if its "
                          "checks pass", text)
            self.assertNotIn("is running it", text)
            self.assertIn(str(self.stop_file()), text)
            self.assertNotIn("carry-ack", text)
        self.assertEqual(self.epr_calls("flow", "carry", "answerer"), [])
        self.assertEqual(len(self.published()), 1)
        real = self.runner

        def refusing(argv, **kwargs):
            if "say" in argv:
                raise OSError("no berth")
            return real(argv, **kwargs)
        self.reset()
        with mock.patch.object(self, "runner", refusing):
            _code, lines = self.run_watch()
        self.assertTrue(any("notice not delivered" in line for line in lines), lines)
        self.assertEqual((len(self.gates()), len(self.published())), (1, 1), lines)

    def test_without_the_key_the_carrier_asks_as_before(self):
        for name, policy in {"absent": {"berth": {}}, "session": {"berth": {"carry": {"acknowledge": "session"}}},
                             "misspelled": {"berth": {"carry": {"acknowledge": "grants"}}},
                             "not an object": {"berth": {"carry": "grant"}}, "a list": [],
                             "not JSON": "{"}.items():
            with self.subTest(policy=name):
                self.reset()
                self.halts = None  # the attended carry reads no stop, as before
                self.moorings = []
                self.set_policy(policy)
                _code, lines = self.run_watch()
                self.assertEqual((self.declined(), self.granted_claims(), self.gates()),
                                 (["unanswered"], [], []), lines)
                self.reset()
                self.halts = None
                self.moorings = [ANSWERER]
                _code, lines = self.run_watch()
                self.assertEqual((len(self.proposals()), len(self.gates())), (1, 1), lines)
                [record] = self.records()
                self.assertNotIn("--acknowledged", record["argv"])

    def test_a_grant_that_does_not_verify_runs_nothing(self):
        for name, refusal in self.grant_failures().items():
            for reads, stage in ((0, "before a miss is chosen"), (1, "before the claim")):
                with self.subTest(grant=name, stage=stage):
                    self.reset()
                    self.verify = [self.verified()] * reads + [refusal]
                    _code, lines = self.run_watch()
                    self.assertEqual((self.granted_claims(), self.gates(), self.published()), ([], [], []), lines)
                    self.assertEqual(self.declined(),
                                     [] if reads == 0 else ["expired" if name == "expired" else "grant"], lines)

    def test_a_job_the_grant_does_not_cover_runs_nothing(self):
        # A project outside the bound is never chosen. The device's own `carry show` judges the ref,
        # dev and main included (grant.rs covers_ref), and its refusal ends the carry.
        self.verify = [self.verified(projects=["schema-dna"])]
        _code, lines = self.run_watch()
        self.assertEqual((self.granted_claims(), self.gates(), self.declined()), ([], [], []), lines)
        for code in ("declined-by-grant", "signer", "grant", "unreadable", "settled", "stale"):
            with self.subTest(show=code):
                self.reset()
                self.show = {"status": "refused", "reasonCode": code, "reason": "outside the grant"}
                _code, lines = self.run_watch()
                self.assertEqual((self.granted_claims(), self.gates()), ([], []), lines)
                self.assertEqual(self.declined(), [code] if code in W["SHOW_DECLINES"] else [], lines)

    def test_a_standing_or_unreadable_stop_runs_nothing_and_the_miss_is_offered_again(self):
        for name, reply in {"halted": self.HALTED, **self.UNREADABLE}.items():
            with self.subTest(halts=name):
                self.reset()
                self.halts = [reply]
                _code, lines = self.run_watch()
                self.assertEqual((self.granted_claims(), self.gates(), self.declined()), ([], [], []), lines)
                self.assertTrue(any("skipped: " in line for line in lines), lines)
                self.halts = [self.CLEAR]
                _code, lines = self.run_watch()
                self.assertEqual(len(self.published()), 1, lines)

    def test_an_unknown_answer_is_asked_again_after_a_pause_and_a_halt_never(self):
        # Live, 2026-12-25: 2 of 15 reads answered `unknown` because a peer's head arrived during the
        # read ("ask again"). One such answer must not throw a finished gate's result away. Live,
        # 2026-12-26: three asks without a pause gave up while a sibling had yet to confirm its latest record.
        moved = (1, json.dumps({"answer": "unknown", "halts": [], "unknown": [
            {"device": None, "cause": "a head was heard or folded while this was read; ask again"}]}), "")
        self.halts = [self.CLEAR, self.CLEAR, moved, moved, self.CLEAR]
        _code, lines = self.run_watch()
        self.assertEqual((len(self.published()), len(self.epr_calls("flow", "halts"))), (1, 5), lines)
        self.assertEqual(self.pauses, [5, 5])
        for name, replies, asked in (("unknown throughout", [moved], 6), ("halted", [self.HALTED], 1),
                                     ("halted when asked again", [moved, self.HALTED], 2)):
            with self.subTest(case=name):
                self.reset()
                self.pauses.clear()
                self.halts = list(replies)
                _code, lines = self.run_watch()
                self.assertEqual(self.pauses, [5] * (asked - 1), lines)
                self.assertEqual((self.granted_claims(), self.gates()), ([], []), lines)
                self.assertEqual(len(self.epr_calls("flow", "halts")), asked, lines)

    def test_the_time_left_on_the_claim_is_read_after_the_pauses_of_the_stop_reading(self):
        unknown = self.UNREADABLE["unknown"]
        for name, seconds, gates in (("enough left", 0, 1), ("used up by the pauses", 10**6, 0)):
            with self.subTest(case=name):
                self.reset()
                self.halts = [self.CLEAR, unknown, self.CLEAR]

                def pause(_seconds, took=seconds):
                    self.now += took
                with mock.patch.object(W["cmd_carry"].__globals__["time"], "sleep", pause):
                    _code, lines = self.run_watch()
                self.assertEqual(len(self.gates()), gates, lines)
                self.assertEqual(any("less than the gate's p90 left" in line for line in lines), not gates, lines)

    def test_what_ends_between_the_claim_and_the_launch_starts_no_gate(self):
        cases = {name: ("verify", refusal) for name, refusal in self.grant_failures().items()}
        cases.update({name: ("halts", reply) for name, reply in {"halted": self.HALTED, **self.UNREADABLE}.items()})
        cases["switched off"] = ("off", None)
        cases["miss withdrawn"] = ("lost", None)
        for name, (kind, reply) in cases.items():
            with self.subTest(case=name, kind=kind):
                self.reset()
                if kind == "verify":  # chosen, claimed, at P15, then refused at the launch itself
                    self.verify = [self.verified()] * 3 + [reply]
                elif kind == "halts":
                    self.halts = [self.CLEAR, reply]
                else:
                    act = (self.stop_file().touch if kind == "off"
                           else lambda: setattr(self, "claim_lost", True))
                    self.on_install = {self.carry_worktree().name: act}
                _code, lines = self.run_watch()
                self.assertEqual((len(self.granted_claims()), self.gates(), self.published(), self.records()),
                                 (1, [], [], []), lines)
                self.assertEqual(len(self.released()), 1, "the claim is released")
                self.assertIsNone(None if self.claim_lost else self.live_claim)
                self.assertEqual(self.declined(), {"expired": ["expired"], "switched off": ["stopped"]}
                                 .get(name, []), lines)

    def test_what_ends_while_the_gate_runs_withholds_its_result(self):
        cases = {name: ("verify", refusal) for name, refusal in self.grant_failures().items()}
        cases.update({name: ("halts", reply) for name, reply in {"halted": self.HALTED, **self.UNREADABLE}.items()})
        cases["switched off"] = ("off", None)
        for name, (kind, reply) in cases.items():
            with self.subTest(case=name, kind=kind):
                self.reset()
                if kind == "verify":
                    self.verify = [self.verified()] * 4 + [reply]
                elif kind == "halts":
                    self.halts = [self.CLEAR, self.CLEAR, reply]
                else:
                    self.during_gate = lambda *_: self.stop_file().touch()
                _code, lines = self.run_watch()
                self.assertEqual((len(self.gates()), self.published()), (1, []), lines)
                [record] = self.records()
                argv = record["argv"]
                self.assertEqual(argv[argv.index("--stopped") + 1],
                                 "deadline" if name == "expired" else "switch-off")
                self.assertEqual(argv[argv.index("--acknowledged") + 1], "none")
                self.assertNotIn("--built-at", argv, "a withheld run states no attestation")
                self.assertEqual(self.declined(), ["stopped"], lines)
                self.assertTrue(any("withheld before publication" in line for line in lines), lines)

    def test_neither_the_gate_nor_its_seat_outlasts_the_grant(self):
        # The steward's condition was "until it expires": p90 1200 s would otherwise allow 4200 s.
        self.misses = [dict(self.miss(), p90S=1200)]
        self.verify = [self.verified(validUntil=iso(self.now + 1300))]
        ends = self.monotonic + 1300
        _code, lines = self.run_watch()
        [gate] = self.gates()
        self.assertLessEqual(gate["timeout"], ends, lines)
        self.assertGreater(gate["timeout"], ends - 60, "the grant's own time is still usable")
        [seat] = [argv for argv in self.seats() if argv[1] == "claim"]
        self.assertLessEqual(int(seat[seat.index("--ttl") + 1]), 1300, lines)
        # A longer grant leaves the pass its ordinary bound.
        self.reset()
        self.misses = [dict(self.miss(), p90S=1200)]
        begun = self.monotonic
        self.run_watch()
        self.assertGreaterEqual(self.gates()[0]["timeout"], begun + 4200)

    def test_a_running_gate_is_stopped_when_the_grant_ends_and_on_a_definite_stop_only(self):
        def content(*checks):
            return {"status": "failed", "verifiedBound": None,
                    "checks": [{"check": check, "passed": False, "basis": "content"} for check in checks]}
        ended, switched = "deadline", "switch-off"
        cases = {
            "the grant's time is over": (1250, None, None, ended),
            "expired": (61, [content("grant has not expired")], None, ended),
            "revoked": (61, [content("no revocation names the clause")], None, switched),
            "halted": (61, None, [self.HALTED], switched),
            # No gate is killed by one bad read: publication decides.
            "grant unreadable": (61, [self.grant_failures()["unreadable"], self.verified()], None, None),
            "halts unknown": (61, None, [self.UNREADABLE["unknown"], self.CLEAR], None),
            "halts timed out": (61, None, [self.UNREADABLE["timeout"], self.CLEAR], None),
            "not yet a minute": (30, None, [self.CLEAR], None),
        }
        for name, (seconds, grants, halts, word) in cases.items():
            with self.subTest(case=name):
                self.reset()
                self.misses = [dict(self.miss(), p90S=1200)]
                self.verify = [self.verified(validUntil=iso(self.now + 1240))]
                self.gate_stop = "polled"

                def later(*_):
                    self.calls_at_gate = len(self.calls)
                    self.sleep(seconds)
                    self.verify = list(grants or self.verify)
                    self.halts = list(halts or self.halts)
                self.during_gate = later
                _code, lines = self.run_watch()
                [record] = self.records()
                argv = record["argv"]
                if word is None:
                    self.assertNotIn("--stopped", argv, lines)
                    self.assertEqual(len(self.published()), 1, lines)
                else:
                    self.assertEqual(argv[argv.index("--stopped") + 1], word, lines)
                    self.assertEqual((self.published(), self.declined()), ([], ["stopped"]), lines)
                    self.assertFalse(any("withheld before publication" in line for line in lines),
                                     "the gate itself was stopped")
                if name == "not yet a minute":  # only the read before publication
                    after = [c for c in self.calls[self.calls_at_gate:] if c["argv"][1:3] == ["flow", "halts"]]
                    self.assertEqual(len(after), 1, lines)

    def test_a_gate_that_ran_and_settled_nothing_is_not_run_again(self):
        self.moorings = [OTHER]

        def no_stage(red):
            self.gate_code, self.gate_verdict = red, False
        real = self.runner

        def unpublishing(argv, **kwargs):
            if "--publish-carried" in argv:
                self.calls.append(dict(argv=[str(v) for v in argv], timeout=0, cwd=None, env=None))
                return 1, "", "publication refused"
            return real(argv, **kwargs)

        def undeclinable(argv, **kwargs):
            if "--declined" in argv:
                self.calls.append(dict(argv=[str(v) for v in argv], timeout=0, cwd=None, env=None))
                return 1, "", "store busy"
            return real(argv, **kwargs)
        for name, red, runner, reason in (("no usable stage", 1, real, "exec-root"),
                                          ("not published", 0, unpublishing, "stopped"),
                                          ("the decline cannot be written", 1, undeclinable, "exec-root")):
            with self.subTest(case=name):
                self.reset()
                self.gate_code, self.gate_verdict = 0, True
                if red:
                    no_stage(red)
                with mock.patch.object(self, "runner", runner):
                    _code, lines = self.run_watch(passes=3)
                self.assertEqual((len(self.gates()), len(self.proposals())), (1, 1), lines)
                self.assertEqual(self.declined(), [reason], lines)

    def test_a_carry_that_never_started_tells_each_session_once(self):
        self.moorings = [OTHER]
        self.halts = [self.CLEAR, self.HALTED, self.CLEAR, self.CLEAR]
        _code, lines = self.run_watch(passes=2)
        self.assertEqual((len(self.granted_claims()), len(self.gates())), (2, 1), lines)
        self.assertEqual(len(self.proposals()), 1, lines)

    def test_of_two_claims_the_lower_commitment_runs_and_the_other_withdraws(self):
        def commitment(byte):
            return "b" + base64.b32encode(b"\x01\x71\x12\x20\x00" + bytes([byte]) * 31).decode().lower().rstrip("=")
        # 0x00 encodes to letters and 0xff to digits, so an order by text names the other winner.
        low, mine, high = commitment(0), commitment(0x55), commitment(0xff)
        self.assertLess(high, low)
        real = self.runner

        def claiming(argv, **kwargs):
            code, out, err = real(argv, **kwargs)
            if "--valid-for" in argv and code == 0:
                out = json.dumps(dict(json.loads(out), commitment=mine))
            return code, out, err
        for name, sibling, gates in (("the sibling's is lower", {"commitment": low}, 0),
                                     ("ours is lower", {"commitment": high}, 1),
                                     ("an epr that names no commitment", {}, 1)):
            with self.subTest(case=name):
                self.reset()
                self.misses = [self.miss()]

                def arrives():
                    self.misses = [dict(self.misses[0], carriedBy=[
                        dict(sibling, device="did:key:z6MkOTHER", until=iso(self.now + 600))])]
                self.on_install = {self.carry_worktree().name: arrives}
                with mock.patch.object(self, "runner", claiming):
                    _code, lines = self.run_watch()
                self.assertEqual((len(self.gates()), self.declined()), (gates, [] if gates else ["raced"]), lines)

    def test_devices_whose_halts_cannot_be_seen_are_named(self):
        self.halts = [(0, json.dumps({"answer": "clear", "halts": [], "unknown": [], "notHeard": [
            {"device": "did:key:z6MkSILENT", "since": None}]}), "")]
        _code, lines = self.run_watch()
        self.assertEqual(len(self.published()), 1, lines)
        self.assertTrue(any("no session was asked" in line and "z6MkSILENT" in line for line in lines), lines)
        self.reset()
        _code, lines = self.run_watch()
        self.assertFalse(any("not heard from" in line for line in lines), lines)

    def test_an_epr_without_the_field_still_gets_the_record_and_the_log_says_what_it_lacks(self):
        self.old_recorder = True
        _code, lines = self.run_watch()
        first, second = self.records()
        self.assertEqual([a for a in first["argv"] if a not in ("--acknowledged", "none")], second["argv"])
        self.assertTrue(any("does not say that no session acknowledged" in line for line in lines), lines)
        self.assertFalse(any("carrier record write failed" in line for line in lines), lines)

    def test_the_tracked_policy_turns_it_on(self):
        policy = json.loads((HERE / "pool-policy.json").read_text())
        self.assertEqual(policy["berth"]["carry"]["acknowledge"], "grant")
        self.assertTrue(W["acknowledged_by_grant"](json.dumps(policy)))


class HouseholdCarryTest(CarryWatchFixture):
    """F4-household: a gate whose feature needs the household runs in this device's own, under a
    `mesh` lease the grant holds. The household check is a stand-in; the leases are the real berth's,
    over a store of the test's own."""

    PROJECT = "measure-household-peers"
    UP = (0, json.dumps({"ok": True, "household": {"peers": {"matthew": "12D3KooWfixture"}}}) + "\n", "")

    @staticmethod
    def down(*missing):
        return 1, json.dumps({"ok": False, "missing": list(missing)}) + "\n", ""

    def setUp(self):
        super().setUp()
        self.halts = [CarryUnderGrantTest.CLEAR]
        self.moorings = []
        self.policy.write_text(json.dumps({"berth": {"carry": {"acknowledge": "grant"}}}))
        self.trees[self.exec_root][W["POOL_POLICY"]] = self.blob(self.policy.read_bytes())
        self.misses = [self.miss(project=self.PROJECT, p90S=5)]
        self.verify = [self.verified(projects=[self.PROJECT, "eprfs"])]
        self.household = [self.UP]  # the check's answers, the last repeating
        self.mesh_reply = {}  # a berth verb -> replies that stand in for berth's own
        observation = SimpleNamespace(available=lambda: False, emit=lambda *_a, **_k: False)
        self.leases = Berth(str(self.root / "berth"), now=lambda: self.now, obs=observation,
                            policy_path=str(HERE / "pool-policy.json"))
        # The real guard would open its fixture session in this device's own store.
        self.leases._envelope_guard = lambda _session: contextlib.nullcontext()

    def carry_worktree(self):
        return self.repo / ".worktrees" / f"carry-{self.commit[:12]}-{self.misses[0]['project']}"

    def runner(self, argv, timeout=60, cwd=None, env=None, binary=False):
        argv = [str(v) for v in argv]
        record = dict(argv=argv, timeout=timeout, cwd=str(cwd) if cwd else None,
                      env=dict(env) if env is not None else None)
        if argv[0] == "node" and argv[1].endswith("/household-check.mjs"):
            self.calls.append(record)
            reply = self.household.pop(0) if len(self.household) > 1 else self.household[0]
            if isinstance(reply, BaseException):
                raise reply
            return reply
        if argv[2:3] == ["mesh"]:
            self.calls.append(record)
            replies = self.mesh_reply.get(argv[1])
            if replies:
                reply = replies.pop(0)
                if isinstance(reply, BaseException):
                    raise reply
                return reply
            out, err = io.StringIO(), io.StringIO()
            with mock.patch.dict(BERTH["_main"].__globals__, {"Berth": lambda **_kw: self.leases}), \
                    contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = BERTH["_main"](["berth", *argv[1:]])
            return code, out.getvalue(), err.getvalue()
        return super().runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)

    def mesh(self):
        return [c["argv"] for c in self.calls if c["argv"][2:3] == ["mesh"]]

    def checks(self):
        return [c for c in self.calls if c["argv"][0] == "node" and c["argv"][1].endswith("/household-check.mjs")]

    def declined_argv(self):
        return [c["argv"] for c in self.epr_calls("flow", "intend") if "--declined" in c["argv"]]

    def reset(self):
        self.calls.clear()
        Path(self.root, W["DECLINE_LEDGER"]).unlink(missing_ok=True)
        self.household, self.mesh_reply, self.halts = [self.UP], {}, [CarryUnderGrantTest.CLEAR]
        self.live_claim, self.claim_lost, self.launch_refusals = None, False, []

    def assert_nothing_started(self, lines):
        self.assertEqual((self.granted_claims(), self.gates(), self.seats(), self.proposals()),
                         ([], [], [], []), lines)
        self.assertFalse(any(argv[1] == "claim" for argv in self.mesh()), lines)
        self.assertFalse(self.carry_worktree().exists())

    def test_the_trusted_list_holds_every_feature_that_says_it_needs_a_household(self):
        table = json.loads((HERE / "compute/carried-features.json").read_text())
        needing = {row["project"] for row in table.values() if row.get("household")}
        self.assertLessEqual(needing, W["CARRY_HOUSEHOLD_GATES"])
        self.assertIn(self.PROJECT, W["CARRY_HOUSEHOLD_GATES"])

    def test_a_green_runs_in_this_devices_household_under_a_bounded_lease_given_back(self):
        held = []
        self.during_gate = lambda *_a: held.append(self.leases.who("mesh"))
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual((len(self.gates()), len(self.records()), self.declined()), (1, 1, []), lines)
        [lease] = held
        self.assertEqual((lease["holder"], lease["class"], lease["pid"]),
                         (f"grant:{GRANT}", "verify", os.getpid()))
        self.assertLessEqual(lease["ttl_s"], 3600)
        self.assertEqual(self.gates()[0]["env"]["GATE_HOUSEHOLD_DIR"],
                         str(self.repo / "genesis/local-dev/household-dowell"))
        self.assertIsNone(self.leases.who("mesh"))
        # The program is the trusted checkout's own, never the candidate's.
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        for check in self.checks():
            self.assertEqual(check["argv"], ["node", str(trusted / "genesis/agentic/compute/household-check.mjs"),
                                             "--household", str(self.repo / "genesis/local-dev/household-dowell")])
        self.assertEqual(len(self.checks()), 2, "before the claim and at the launch")

    def test_a_fairly_full_disk_refuses_a_build_and_not_a_household_run_which_builds_nothing(self):
        for pool, runs in (("warn", 1), ("critical", 0), ("unknown", 0), ("hard", 0)):
            with self.subTest(pool=pool):
                self.reset()
                self.capacity["pool"] = pool
                _code, lines = self.run_watch()
                self.assertEqual((len(self.gates()), self.declined()), (runs, [] if runs else ["capacity"]), lines)

    def test_no_running_household_declines_before_any_claim_and_names_what_is_missing(self):
        cases = {
            "peer": (self.down("household-peer-jessica", "household-peer-james"), "household-peer-jessica"),
            "fixture": (self.down("household-fixture"), "household-fixture"),
            "a word outside the form": (self.down("/etc/passwd"), None),
            "not JSON": ((1, "", "Cannot find module"), None),
            "no peers": ((0, json.dumps({"ok": True, "household": {"peers": {}}}), ""), None),
            "ok with a failing exit": ((1, self.UP[1], ""), None),
            "timeout": (subprocess.TimeoutExpired(["node"], 20), None),
        }
        for name, (reply, missing) in cases.items():
            with self.subTest(case=name):
                self.reset()
                self.household = [reply]
                _code, lines = self.run_watch()
                self.assert_nothing_started(lines)
                [argv] = self.declined_argv()
                self.assertEqual(argv[argv.index("--declined") + 1], "capacity")
                self.assertEqual(argv[argv.index("--missing") + 1] if "--missing" in argv else None, missing)
                if missing:
                    self.assertTrue(any(f"missing {missing}" in line for line in lines), lines)

    def test_the_attended_carrier_declines_before_it_asks_a_session(self):
        self.policy.write_text("{}")
        self.trees[self.exec_root][W["POOL_POLICY"]] = self.blob(self.policy.read_bytes())
        self.halts, self.moorings, self.household = None, [ANSWERER], [self.down("household-fixture")]
        _code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["capacity"], lines)
        self.assert_nothing_started(lines)

    def test_a_standing_halt_is_answered_before_the_household_is_asked(self):
        self.halts = [CarryUnderGrantTest.HALTED]
        _code, lines = self.run_watch()
        self.assertEqual((self.checks(), self.mesh(), self.declined()), ([], [], []), lines)

    def test_an_epr_without_the_field_still_gets_the_decline(self):
        self.household = [self.down("household-fixture")]
        real = self.runner

        def old(argv, **kwargs):
            if "--missing" in argv:
                # The whole line that the release before this field printed.
                return 2, "", "epr flow: invalid arguments: unknown intend argument `--missing`\n"
            return real(argv, **kwargs)
        with mock.patch.object(self, "runner", old):
            _code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["capacity"])
        self.assertTrue(any("too old for the field" in line for line in lines), lines)
        self.assertFalse(any("was not written" in line for line in lines), lines)

    def test_another_live_holder_declines_before_the_claim_and_is_not_displaced(self):
        for klass in ("mesh", "verify"):
            with self.subTest(klass=klass):
                self.reset()
                self.leases.moor("household-session")
                self.assertTrue(self.leases.claim("mesh", "household-session", klass=klass)[0])
                before = self.leases.raw_lease("mesh")
                _code, lines = self.run_watch()
                self.assert_nothing_started(lines)
                self.assertEqual(self.declined(), ["capacity"])
                self.assertTrue(any("mesh held by household-session" in line for line in lines), lines)
                self.assertEqual(self.leases.raw_lease("mesh"), before)
                self.leases.release("mesh", "household-session")

    def test_a_holder_that_arrives_after_the_read_is_named_and_kept(self):
        self.leases.moor("household-session")
        self.assertTrue(self.leases.claim("mesh", "household-session", klass="mesh")[0])
        self.mesh_reply = {"who": [(0, "null\n", "")]}
        _code, lines = self.run_watch()
        self.assertEqual((self.declined(), self.gates()), (["capacity"], []), lines)
        self.assertTrue(any("held by household-session" in line for line in lines), lines)
        self.assertFalse(self.carry_worktree().exists())
        self.assertEqual([argv[1] for argv in self.seats()], ["claim", "release"])
        self.assertEqual(self.leases.who("mesh")["holder"], "household-session")

    def test_a_lease_berth_cannot_read_declines(self):
        self.mesh_reply = {"who": [(4, "", "store unreadable")]}
        _code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["capacity"])
        self.assert_nothing_started(lines)

    def test_a_household_that_stops_meanwhile_starts_no_gate(self):
        self.household = [self.UP, self.down("household-peer-james")]
        _code, lines = self.run_watch()
        self.assertEqual((self.gates(), len(self.launch_refusals)), ([], 1), lines)
        [argv] = self.declined_argv()
        self.assertEqual(argv[argv.index("--missing") + 1], "household-peer-james")
        self.assertIsNone(self.leases.who("mesh"))

    def test_a_lease_lost_before_the_launch_starts_no_gate(self):
        real, asked = self.runner, []

        def lost(argv, **kwargs):
            if argv[1:2] == ["say"] and "A carried check uses" in argv[-1]:  # while the sessions are told
                asked.append(argv)
                self.leases.release_grant("mesh", GRANT, os.getpid())
            return real(argv, **kwargs)
        self.moorings = [ANSWERER]
        with mock.patch.object(self, "runner", lost):
            _code, lines = self.run_watch()
        self.assertEqual((self.gates(), len(asked)), ([], 1), lines)
        self.assertTrue(any("mesh lease is no longer held" in line for line in lines), lines)
        self.assertEqual(self.declined_as(), ("capacity", "mesh-wanted"))

    def test_the_lease_goes_back_on_a_red_a_stop_a_signal_and_a_failed_setup(self):
        def red():
            self.gate_code = 1

        def stop():
            self.gate_code, self.gate_stop = 0, "landing"

        def signalled():
            self.gate_stop, self.holder = "signal", None

        for arrange in (red, stop, signalled):
            with self.subTest(end=arrange.__name__):
                self.reset()
                arrange()
                _code, lines = self.run_watch()
                self.assertEqual([argv[1] for argv in self.mesh() if argv[1] != "who"], ["claim", "release"], lines)
                self.assertIsNone(self.leases.who("mesh"))

    def test_a_claim_call_that_timed_out_is_still_given_back(self):
        real = self.runner

        def slow(argv, **kwargs):
            answer = real(argv, **kwargs)
            if argv[1:3] == ["claim", "mesh"]:
                self.assertIsNotNone(self.leases.who("mesh"))
                raise subprocess.TimeoutExpired(argv, 60)
            return answer
        with mock.patch.object(self, "runner", slow):
            _code, lines = self.run_watch()
        self.assertEqual(self.gates(), [], lines)
        self.assertIsNone(self.leases.who("mesh"))

    def test_an_unconfirmed_stop_keeps_the_lease_until_this_process_ends(self):
        self.gate_settled = False
        _code, lines = self.run_watch()
        self.assertNotIn("release", [argv[1] for argv in self.mesh()], lines)
        self.assertEqual(self.leases.who("mesh")["pid"], os.getpid())
        self.leases.pid_alive = lambda _pid: False  # the watcher's crash or exit
        self.assertIsNone(self.leases.who("mesh"))

    def test_a_release_that_fails_twice_fails_the_pass(self):
        self.mesh_reply = {"release": [(1, "", "store busy")] * 4}  # after the gate, and at the cleanup
        code, lines = self.run_watch()
        self.assertNotEqual(code, 0, lines)
        self.assertTrue(any("mesh lease release failed twice" in line for line in lines), lines)

    def test_the_longest_pass_and_its_stop_fit_the_lease(self):
        self.assertEqual((W["MESH_HOLD_MAX_S"], W["MESH_GIVE_WAY_S"]),
                         (BERTH["GRANT_MESH_MAX_TTL_S"], BERTH["GRANT_MESH_GIVE_WAY_S"]))
        room = 300 - W["MESH_GIVE_WAY_S"]
        for seconds, stopped in ((room - 1, None), (room, "carry deadline reached")):
            with self.subTest(seconds=seconds):
                self.reset()
                self.gate_stop, ttl, ended, real = "polled", [], [], self.gate

                def busy(*_a):
                    ttl.append(self.leases.who("mesh")["ttl_s"])
                    self.sleep(seconds)
                self.during_gate = busy
                with mock.patch.object(self, "gate", lambda *a, **k: ended.append(real(*a, **k)) or ended[0]):
                    _code, lines = self.run_watch(carry_deadline_s=5400)
                self.assertEqual((ttl, ended[0][3], self.stop_seconds), ([300], stopped, 75), lines)

    def test_what_a_waiting_person_is_told_covers_a_poll_whose_reads_are_all_slow_and_the_whole_stop(self):
        limits, real = [], self.gate

        def due(*_a):
            self.sleep(61)  # the halts and the grant are read as well
            limits.append(len(self.calls))

        def gate(*args, **kwargs):
            result = real(*args, **kwargs)
            limits[:] = [call["timeout"] for call in self.calls[limits[0]:]]
            return result
        self.gate_stop, self.during_gate = "polled", due
        with mock.patch.object(self, "gate", gate):
            _code, lines = self.run_watch()
        self.assertEqual(len(limits), 5, lines)
        # A wish that comes just after one look at the lease is seen by the next, a second or two after that poll.
        self.assertLessEqual(self.stop_seconds + sum(limits) + 2, W["MESH_GIVE_WAY_S"])

    def test_telling_the_sessions_does_not_keep_the_household_waiting(self):
        self.moorings, real, told = [f"session-{n}" for n in range(9)], self.runner, []
        self.dseq = {session: 7 for session in self.moorings}

        def slow(argv, **kwargs):
            if argv[1:2] == ["say"] and "A carried check uses" in argv[-1]:
                told.append(kwargs["timeout"])
                self.sleep(12)
            return real(argv, **kwargs)
        with mock.patch.object(self, "runner", slow):
            _code, lines = self.run_watch()
        self.assertEqual((told, len(self.gates())), ([30, 18, 6], 1), lines)
        self.assertEqual(len([line for line in lines if "no time left" in line]), 6, lines)

    def test_the_household_is_taken_last_and_given_back_before_the_result_is_published(self):
        seen = {}
        real = self.runner

        def watch(argv, **kwargs):
            word = next((word for word in ("fetch", "--publish-carried") if word in argv), None)
            if not self.gates():  # the last of each before the gate: the launch's own slow reads
                word = next((word for word in ("intents", "halts", "verify-grant") if word in argv), word)
            seen[word] = self.leases.who("mesh")
            return real(argv, **kwargs)
        self.on_install = {self.carry_worktree().name: lambda: seen.update(installed=self.leases.who("mesh"))}
        with mock.patch.object(self, "runner", watch):
            code, lines = self.run_watch()
        self.assertEqual((code, len(self.gates())), (0, 1), lines)
        self.assertEqual([seen[word] for word in ("fetch", "installed", "intents", "halts", "verify-grant",
                                                  "--publish-carried")], [None] * 6)

    def test_each_session_here_is_told_when_the_household_is_used_and_how_to_take_it_back(self):
        self.moorings = [ANSWERER]
        self.during_gate = lambda *_a: self.assertEqual(
            self.leases.who("mesh")["note"], f"{self.PROJECT}, asked by {self.misses[0]['announcer']}")
        _code, lines = self.run_watch()
        first, taken = [call["argv"][-1] for call in self.proposals()]
        self.assertIn("uses this device's household for at most 5 minutes, and a claim of `mesh` takes", first)
        until = W["rfc3339"](self.now + 300)
        self.assertEqual(taken, f"A carried check uses this household until {until} at the latest: {self.PROJECT}, "
                                f"asked by {self.misses[0]['announcer']}. It gives way: claim `mesh` as usual and the "
                                f"run ends within 130 s. To stop only this run: berth release mesh --grant {GRANT} "
                                f"--pid {os.getpid()}", lines)

    def declined_as(self):
        [argv] = self.declined_argv()
        return argv[argv.index("--declined") + 1], argv[argv.index("--missing") + 1] if "--missing" in argv else None

    def assert_no_result(self, lines, stopped):
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], stopped)

    def ask_for_the_household(self, how):
        self.leases.moor("person")
        with mock.patch.dict(BERTH["_main"].__globals__, {"Berth": lambda **_kw: self.leases,
                             "envelope_guard": lambda *_a: contextlib.nullcontext()}), \
                contextlib.redirect_stderr(io.StringIO()) as err:
            code = BERTH["_main"](["berth", *how, "--session", "person"])
        self.assertEqual(code, 3)
        self.assertIn("It was told to give way", err.getvalue())

    def test_a_session_that_wants_the_household_ends_the_run_with_no_result(self):
        for how in (["claim", "mesh", "--class", "mesh"], ["owner-check", "mesh", "--action", "stop"]):
            for polled in (True, False):  # seen by a poll, or only by the look after the gate ended
                for code in (0, 1):
                    with self.subTest(how=how[0], polled=polled, code=code):
                        self.reset()
                        self.leases._end_mesh_wish("mesh", "person")
                        self.gate_code, self.gate_stop = code, "poll" if polled else None
                        self.during_gate = lambda *_a: self.ask_for_the_household(how)
                        ended, real = [], self.gate
                        with mock.patch.object(self, "gate", lambda *a, **k: ended.append(real(*a, **k)) or ended[0]):
                            _code, lines = self.run_watch()
                        self.assertEqual(len(self.gates()), 1, lines)
                        self.assertEqual("the household was given back: wanted by person" == ended[0][3], polled)
                        self.assert_no_result(lines, "yield")
                        self.assertEqual(self.declined_as(), ("capacity", "mesh-wanted"), lines)
                        self.assertIsNone(self.leases.who("mesh"))

    def test_a_lease_that_is_lost_or_unreadable_while_the_gate_runs_ends_it_with_no_result(self):
        def released():
            self.leases.release_grant("mesh", GRANT, os.getpid())

        def replaced():  # by the same grant and process, so only its generation says so
            released()
            self.now += 1
            self.assertTrue(self.leases.claim_grant("mesh", GRANT, os.getpid(), 300)[0])

        def expired():
            self.now += 301

        def unreadable():
            self.mesh_reply["who"] = [(4, "", "store unreadable")] * 2

        for lose, stopped, declined in ((released, "yield", ("capacity", "mesh-wanted")),
                                        (replaced, "yield", ("capacity", "mesh-wanted")),
                                        (expired, "yield", ("capacity", "mesh-wanted")),
                                        (unreadable, "supervision", ("stopped", None))):
            with self.subTest(lose=lose.__name__):
                self.reset()
                self.during_gate = lambda *_a: lose()
                _code, lines = self.run_watch()
                self.assert_no_result(lines, stopped)
                self.assertEqual(self.declined_as(), declined, lines)
                self.assertIsNone(self.leases.who("mesh"))

    def test_a_household_that_is_held_or_wanted_when_the_run_is_ready_is_named_as_that(self):
        def held():
            self.leases.moor("person")
            self.assertTrue(self.leases.claim("mesh", "person", klass="mesh")[0])

        def wanted():
            self.leases.moor("person")
            self.assertTrue(self.leases.claim_grant("mesh", CID_OLD, os.getpid(), 300)[0])
            self.assertFalse(self.leases.claim("mesh", "person", klass="mesh")[0])
            self.leases.release_grant("mesh", CID_OLD, os.getpid())

        for arrive, missing in ((held, "mesh-held"), (wanted, "mesh-wanted")):
            with self.subTest(missing=missing):
                self.reset()
                self.on_install = {self.carry_worktree().name: arrive}
                _code, lines = self.run_watch()
                self.assertEqual((self.gates(), self.declined_as()), ([], ("capacity", missing)), lines)
                self.leases.release("mesh", "person")

    def test_a_lease_that_berth_wrote_before_it_failed_is_given_back(self):
        real = self.runner

        def failed(argv, **kwargs):
            answer = real(argv, **kwargs)
            return (1, "", "OSError: No space left on device") if argv[1:3] == ["claim", "mesh"] else answer
        with mock.patch.object(self, "runner", failed):
            _code, lines = self.run_watch()
        self.assertEqual(self.gates(), [], lines)
        self.assertIsNone(self.leases.who("mesh"))

    def test_the_gate_is_told_which_process_carries_it(self):
        self.run_watch()
        with open("/proc/self/stat") as f:
            start = f.read().rsplit(")", 1)[1].split()[19]
        self.assertEqual(self.gates()[0]["env"]["GATE_HOUSEHOLD_CARRIER"], f"{os.getpid()}:{start}")

    def test_an_acknowledged_household_run_also_ends_with_its_grant_and_a_stop(self):
        self.policy.write_text("{}")
        self.trees[self.exec_root][W["POOL_POLICY"]] = self.blob(self.policy.read_bytes())
        self.moorings = [ANSWERER]

        def lapsed():
            self.verify = [self.refused("grant has not expired")]

        def halted():
            self.halts = [CarryUnderGrantTest.HALTED]

        for end, stopped in ((lapsed, "deadline"), (halted, "switch-off")):
            with self.subTest(end=end.__name__):
                self.reset()
                self.verify = [self.verified(projects=[self.PROJECT, "eprfs"])]
                self.during_gate = lambda *_a: end()
                _code, lines = self.run_watch()
                self.assertTrue(any("acknowledged by" in line for line in lines), lines)
                self.assert_no_result(lines, stopped)

    def test_a_late_decline_names_what_the_staged_not_run_lacked(self):
        for word, missing in (("household-changed",) * 2, ("household-peer-james",) * 2, ("household-unreadable",) * 2,
                              ("rm -rf", None), (None, None)):
            with self.subTest(word=word):
                self.reset()
                self.gate_code = 73
                real_gate = self.gate

                def gate(trusted, worktree, commit, project, env, *args, **kwargs):
                    stage = env[W["CARRY_STAGE_ENV"]]
                    result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""},
                                       *args, **kwargs)
                    stage_carried(stage, project, commit, None, False, outcome="not-run",
                                  reason="environment: the household was lost", **({"missing": word} if word else {}))
                    return result
                with mock.patch.object(self, "gate", gate):
                    _code, lines = self.run_watch()
                self.assertEqual(self.declined_as(), ("capacity", missing), lines)

    def test_an_epr_from_before_a_word_still_gets_the_decline(self):
        self.leases.moor("household-session")
        self.assertTrue(self.leases.claim("mesh", "household-session", klass="mesh")[0])
        real = self.runner

        def old(argv, **kwargs):
            if "--missing" in argv:
                return 2, "", ("missing-token: --missing applies to `--declined capacity` and is household-fixture or "
                               "household-peer-<name>, got mesh-held\n")
            return real(argv, **kwargs)
        with mock.patch.object(self, "runner", old):
            _code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["capacity"], lines)
        self.assertFalse(any("was not written" in line for line in lines), lines)

    def test_another_gate_reads_no_household_and_takes_no_mesh_lease(self):
        self.misses = [self.miss()]
        self.household = [AssertionError("asked")]
        code, lines = self.run_watch()
        self.assertEqual((code, len(self.gates()), self.declined()), (0, 1, []), lines)
        self.assertEqual((self.checks(), self.mesh()), ([], []))
        self.assertNotIn("GATE_HOUSEHOLD_DIR", self.gates()[0]["env"])


class CarryWatchTest(CarryWatchFixture):
    def assert_yielded(self, lines):
        """Finding 1: a pre-launch yield writes no declined claim and runs no gate; it releases the
        granted claim and says the miss is offered again."""
        self.assertEqual(self.declined(), [], lines)
        self.assertEqual(self.gates(), [], lines)
        self.assertEqual(self.records(), [], lines)
        self.assertTrue(any("yielded before launch" in line for line in lines), lines)
        self.assertTrue(any("--release-carry" in c["argv"] for c in self.epr_calls("flow", "intend")),
                        "the granted claim is released")

    def assert_declined(self, reason, lines):
        self.assertEqual(self.declined(), [reason], lines)
        [decline] = [c for c in self.epr_calls("flow", "intend") if "--declined" in c["argv"]]
        self.assertEqual(decline["argv"][1:], W["_declined_claim_argv"](
            self.misses[0]["intent"], "eprfs", self.closure, self.misses[0]["event"], GRANT, reason,
            str(self.repo)))
        self.assertEqual(self.gates(), [])
        self.assertEqual(self.records(), [])

    def test_an_acknowledged_run_stops_when_its_grant_is_taken_back_and_not_when_it_runs_out(self):
        def content(check):
            return {"status": "failed", "verifiedBound": None,
                    "checks": [{"check": check, "passed": False, "basis": "content"}]}
        unreadable = {"status": "failed", "verifiedBound": None,
                      "checks": [{"check": "grant signature verifies", "passed": False, "basis": "unreadable"}]}
        mixed = lambda check: {**unreadable, "checks": content(check)["checks"] + unreadable["checks"]}
        cases = {
            "taken back": (61, content("no revokesClause names the grant clause"), True),
            "taken back, and a check unread": (61, mixed("no revokesClause names the grant clause"), True),
            "ran out, and a check unread": (61, mixed("grant has not expired"), False),
            "ran out": (61, content("grant has not expired"), False),
            "one bad read": (61, unreadable, False),
            "still stands": (61, self.verified(), False),
            "not yet a minute": (30, content("no revocation names the clause"), False),
        }
        for name, (seconds, answer, stops) in cases.items():
            with self.subTest(case=name):
                self.calls.clear()
                Path(self.root, W["DECLINE_LEDGER"]).unlink(missing_ok=True)
                self.live_claim, self.claim_lost, self.verify = None, False, [self.verified()]
                self.gate_stop = "polled"

                def later(*_):
                    self.sleep(seconds)
                    self.verify = [answer]
                self.during_gate = later
                _code, lines = self.run_watch()
                [record] = self.records()
                argv = record["argv"]
                self.assertEqual("--stopped" in argv, stops, lines)
                if stops:
                    self.assertEqual(argv[argv.index("--stopped") + 1], "switch-off", lines)
                    self.assertEqual(self.declined(), ["stopped"], lines)

    def test_slice_b_rev3_the_key_is_read_under_the_environment_the_gate_is_launched_with(self):
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        [key] = [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                 and "HELD_TOOL_CARRY_COMMIT" in (c["env"] or {})]
        [gate] = [c for c in self.calls if c["argv"][:2] == ["just", "gate"]]
        added_by_key_read = lambda name: name.startswith("HELD_TOOL_CARRY_")
        added_at_launch = {W["CARRY_STAGE_ENV"], "GATE_LIVE_RUN"}
        key_env = {k: v for k, v in key["env"].items() if not added_by_key_read(k)}
        gate_env = {k: v for k, v in gate["env"].items() if k not in added_at_launch}
        self.assertEqual(key_env, gate_env)
        self.assertEqual(key_env["EPR_BIN"], gate_env["EPR_BIN"])

    def test_a_clean_pass_claims_under_the_grant_and_records_exec_root_with_the_grant(self):
        # W10: the disk reads are counted, so a pass that kept promotion but dropped the end check
        # (or ran it without the materialised modules) fails here.
        reads = []
        real_state = W["exec_root_disk_state"]

        def counted(checkout, expected, runner=None, modules=None, cargo_home=None):
            reads.append((Path(checkout).name, sorted(modules) if modules is not None else None))
            return real_state(checkout, expected, runner, modules, cargo_home)

        with mock.patch.dict(W["exec_root_end"].__globals__, {"exec_root_disk_state": counted}):
            code, lines = self.run_watch()
        candidate = f"carry-{self.commit[:12]}-eprfs"
        self.assertEqual(reads, [(W["EXEC_ROOT_WORKTREE"], None), (candidate, ["elohim/brit", "sophia"])] * 2,
                         lines)
        # R12: each attested pin checked out from this device's module store, then removed with
        # its registration before the candidate worktree goes.
        modules = [str(self.repo / ".worktrees" / candidate / path) for path in ("elohim/brit", "sophia")]
        self.assertEqual((self.module_adds, sorted(self.module_removes)), (modules, modules))
        self.assertEqual(code, 0, lines)
        start = [line for line in lines if " start grant=" in line]
        self.assertEqual(len(start), 1, lines)
        self.assertIn(f"just=1.58.0 ({self.bin / 'just'})", start[0])
        trusted = str(self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"])
        [claim] = self.granted_claims()
        self.assertEqual(claim["argv"][1:], W["_granted_claim_argv"](
            self.misses[0]["intent"], "eprfs", self.closure, self.misses[0]["event"], 600, GRANT,
            self.exec_root, str(self.repo)))
        # R2: the seat after the claim, as the grant holder, for the pass, then released by grant and pid.
        claim_at = self.calls.index(claim)
        seat = next(c for c in self.calls if c["argv"][1:3] == ["claim", "cargo"])
        self.assertGreater(self.calls.index(seat), claim_at)
        self.assertEqual(seat["argv"][3:9], ["--grant", GRANT, "--pid", str(os.getpid()), "--ttl", "900"])
        self.assertEqual(self.seats()[-1][1:], ["release", "cargo", "--grant", GRANT, "--pid", str(os.getpid())])
        # R6: the closure, the capacity probes and the start check run from E's private worktree,
        # never the main checkout.
        probes = [c["argv"][0] if c["argv"][0].endswith("/ram-guard") else c["argv"][4] for c in self.calls
                  if c["argv"][0].endswith("/ram-guard") or c["argv"][3:4] == [W["POOL_PRESSURE_LABEL"]]]
        self.assertEqual(probes, [f"{trusted}/genesis/agentic/bin/ram-guard", trusted])
        [start_check] = self.exec_root_calls()
        self.assertEqual(start_check["env"]["HELD_TOOL_CARRY_TRUSTED_ROOT"], trusted)
        [gate] = self.gates()
        self.assertEqual((gate["env"]["GATE_CARRY_GRANT"], gate["env"]["GATE_CARRY_COMMITMENT"],
                          gate["env"]["GATE_TASK"], gate["env"]["GATE_RUN_KIND"]),
                         (GRANT, self.commitment, "off", "carried"))
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--grant") + 1], GRANT)
        self.assertEqual(self.declined(), [])
        # R8: each worktree is installed from its own lockfile with lifecycle scripts off.
        installs = [c for c in self.calls if c["argv"][0].endswith("/pnpm")]
        self.assertEqual([Path(c["cwd"]).name for c in installs],
                         [W["EXEC_ROOT_WORKTREE"], f"carry-{self.commit[:12]}-eprfs"])
        for call in installs:
            # W6: E has no .pnpmfile.cjs, so pnpm is told to ignore any.
            self.assertEqual(call["argv"][1:], ["install", "--frozen-lockfile", "--ignore-scripts", "--prefer-offline",
                                                "--ignore-pnpmfile"])
        self.assertFalse(Path(trusted).exists(), "the trusted checkout goes when the watcher ends")

    def test_an_install_reads_the_commit_s_npmrc_without_a_token(self):
        # .npmrc names ${NPM_TOKEN}. While that is unset pnpm ignores the whole file, so the layout it
        # asks for (shamefully-hoist) is missing and a key that names a hoisted package is unavailable.
        with mock.patch.dict(os.environ, {"NPM_TOKEN": "private"}):
            _code, lines = self.run_watch()
        installs = [c for c in self.calls if c["argv"][0].endswith("/pnpm")]
        self.assertEqual(len(installs), 2, lines)
        self.assertEqual([c["env"].get("NPM_TOKEN") for c in installs], ["", ""])
        self.assertEqual([c["argv"] for c in self.calls + self.gates()
                          if c not in installs and "NPM_TOKEN" in (c["env"] or {})], [])

    def test_the_key_is_read_after_the_candidate_is_installed(self):
        # A suite's closure names the installed packages it loads, so before the install it has no key.
        _code, lines = self.run_watch()
        self.assertEqual(self.declined(), [], lines)
        name = self.carry_worktree().name
        [install] = [i for i, c in enumerate(self.calls)
                     if c["argv"][0].endswith("/pnpm") and Path(c["cwd"]).name == name]
        [key] = [i for i, c in enumerate(self.calls) if "HELD_TOOL_CARRY_COMMIT" in (c["env"] or {})]
        [start] = [self.calls.index(c) for c in self.exec_root_calls()]
        self.assertLess(install, key, "the key was read before the packages were in place")
        self.assertLess(key, start)

    def test_every_child_gets_no_session_or_git_variables(self):
        inherited = {"ELOHIM_SESSION_ID": SESSION, "ELOHIM_SESSION_OWNER_PID": "1",
                     "CLAUDE_CODE_SESSION_ID": SESSION, "CLAUDE_SESSION_ID": SESSION,
                     "CODEX_SESSION_ID": SESSION, "CODEX_THREAD_ID": "t", "ELOHIM_SHIFT_BERTH_TOKEN": "x",
                     "EPR_BIN": "/other/epr", "BRIT_BUILD_REF_BIN": "/other/brit-build-ref",
                     "BERTH_BIN": "/other/berth", "GIT_DIR": "/elsewhere", "GIT_INDEX_FILE": "/x",
                     "GIT_LFS_SKIP_SMUDGE": "0", "NODE_OPTIONS": "--require /x.js", "PYTHONPATH": "/x",
                     "XDG_CONFIG_HOME": str(self.root / "xdg")}
        with mock.patch.dict(os.environ, inherited):
            code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))
        children = [c for c in self.calls if c["argv"][:2] != ["just", "gate"]]
        self.assertTrue(children)
        for call in children + self.gates():
            env = call["env"]
            self.assertIsNotNone(env, call["argv"])
            leaked = sorted(name for name in env if name in inherited and env[name] == inherited[name]
                            and name != "XDG_CONFIG_HOME")
            self.assertEqual(leaked, [], call["argv"])
            self.assertEqual(env["PYTHONDONTWRITEBYTECODE"], "1")
            self.assertEqual(env["XDG_CONFIG_HOME"], str(self.root / "xdg"))
            self.assertTrue(env["PATH"].startswith(f"{self.bin}{os.pathsep}"), "R9: just's directory first")
        [gate] = self.gates()
        self.assertEqual(gate["env"]["EPR_BIN"], str(self.head), "the carrier sets the device head itself")
        # The berth it calls is its own checkout's, never an inherited override.
        self.assertTrue(all(c["argv"][0] != "/other/berth" for c in self.calls))

    # ---------------------------------------------------------------- F3: the staged verdict

    def test_f3_order_is_end_check_then_publication_then_the_carrier_record(self):
        order = []
        real_end = W["exec_root_end"]

        def end(captured, runner):
            order.append("end-check")
            return real_end(captured, runner)
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"exec_root_end": end}):
            code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        for call in self.calls:
            if "--publish-carried" in call["argv"]:
                order.append("publish")
            elif call["argv"][:4] == [str(self.head), "flow", "carry", "record"]:
                order.append("record")
        self.assertEqual(order, ["end-check", "publish", "record"], lines)
        [publish] = [c["argv"] for c in self.calls if "--publish-carried" in c["argv"]]
        # The carrier's own project, commit and closure, never the stage's.
        self.assertEqual(publish[publish.index("--closure") + 1], self.closure)
        self.assertEqual(publish[publish.index("--exit") + 1], "0")
        self.assertNotIn(W["CARRY_STAGE_ENV"], [c for c in self.calls if "--publish-carried" in c["argv"]][0]["env"])
        self.assertTrue(any("its verdict was published after the end check" in line for line in lines), lines)
        # The verdict names this run's carry claim and grant, the ones its carrier record names.
        [record] = self.records()
        self.assertEqual(publish[publish.index("--carry") + 1], record["argv"][4])
        self.assertEqual(publish[publish.index("--grant") + 1], record["argv"][record["argv"].index("--grant") + 1])

    def test_f3_the_record_states_the_settlements_end_read_after_publication(self):
        """Review finding 3 (ruled): the carrier record's exitedAt is read after publication, so a
        published builtAt or observedAt is never later than it; the gate's exit stays in the line."""
        order = []
        real_runner = self.runner

        def runner(argv, *args, **kwargs):
            if "--publish-carried" in argv:
                order.append("publish")
            elif argv[:4] == [str(self.head), "flow", "carry", "record"]:
                order.append("record")
            return real_runner(argv, *args, **kwargs)

        def clock():
            order.append("clock")
            return "2030-03-17T17:47:02.000Z"
        self.runner = runner
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_carrier_exit_time": clock}):
            code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(order, ["publish", "clock", "record"], lines)
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--exited-at") + 1], "2030-03-17T17:47:02.000Z")
        self.assertTrue(any(f"gate exited at {self.exited_at}; settlement ended at 2030-03-17T17:47:02.000Z"
                            in line for line in lines), lines)

    def test_f3_a_red_runs_record_states_no_green_attestation(self):
        """Over a carried red the store may keep this device's earlier green: the red's record does
        not state that green's attestation (carry record owes none for a non-zero exit)."""
        self.gate_code = 1
        self.attestation = {**self.attestation, "success": True}
        self.run_watch()
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--exit-status") + 1], "1")
        for flag in ("--inputs-hash", "--built-at", "--agent-id"):
            self.assertNotIn(flag, argv)
        self.calls.clear()
        self.attestation = {**self.attestation, "success": False}
        W["_write_carrier_record"](str(self.head), str(self.repo), "bafyclaim", "eprfs", self.closure,
                                   self.commit, 1, self.exited_at, None, self.runner)
        [record] = self.records()
        self.assertIn("--built-at", record["argv"], "a red note is a red run's attestation")

    def test_f3_a_stage_naming_another_closure_is_not_published_and_a_green_declines(self):
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, commit, "c" * 64, True)
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        [record] = self.records()  # no veto and no verdict; slice (c): the record says no-stage
        self.assertEqual(record["argv"][record["argv"].index("--not-published") + 1], "no-stage")
        self.assertTrue(any("declined exec-root: no usable stage (the stage names another project, commit or "
                            "closure than this carrier computed: " in line for line in lines), lines)
        named = f"stage closure {'c' * 64} is not this carrier's {self.closure}"
        self.assertTrue(any(f"carried stage decline: no usable stage (the stage names another project, commit "
                            f"or closure than this carrier computed: {named}); exit 0 publishes nothing" in line
                            for line in lines), lines)
        self.assertTrue(any(f"declined exec-root: no usable stage (the stage names another project, commit or "
                            f"closure than this carrier computed: {named})" in line for line in lines), lines)
        self.assertFalse([line for line in lines if "stage project" in line or "stage commit" in line], lines)
        [summary] = [line for line in lines if "stage summary:" in line]
        self.assertIn(f"project=eprfs commit={self.commit} closure={'c' * 64} outcome=verdict", summary)
        self.assertIn("keys=cargoEnv,closure,commit,cost,dirty,endedAt,jobs,nativeKey,outcome,project,seconds,"
                      "success,v ", summary)

    def run_watch_staging(self, **staged):
        """The carried gate stages a green whose fields are this carrier's except `staged`."""
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            fields = {"project": project, "commit": commit, "closure": self.closure, **staged}
            stage_carried(env[W["CARRY_STAGE_ENV"]], fields.pop("project"), fields.pop("commit"),
                          fields.pop("closure"), self.gate_code == 0, **fields)
            return result
        self.gate = gate
        return self.run_watch()

    def test_f3_a_mismatched_stage_names_each_differing_field_with_both_values(self):
        code, lines = self.run_watch_staging(project="other", commit="d" * 40, closure=None)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        [record] = self.records()  # the decision is unchanged: no veto and no verdict; slice (c): the record says no-stage
        self.assertEqual(record["argv"][record["argv"].index("--not-published") + 1], "no-stage")
        [line] = [line for line in lines if "carried stage decline:" in line]
        self.assertIn("the stage names another project, commit or closure than this carrier computed: "
                      "stage project other is not this carrier's eprfs; "
                      f"stage commit {'d' * 40} is not this carrier's {self.commit}; "
                      f"stage closure absent is not this carrier's {self.closure})", line)
        self.assertTrue(any("declined exec-root: no usable stage (the stage names another project" in line
                            for line in lines), lines)

    def test_f3_a_staged_verdict_without_a_closure_names_the_absent_field(self):
        code, lines = self.run_watch_staging(closure=None)
        [line] = [line for line in lines if "carried stage decline:" in line]
        self.assertIn("no usable stage (the staged verdict names no closure: stage closure absent is not this "
                      f"carrier's {self.closure}); exit 0 publishes nothing", line)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        [summary] = [line for line in lines if "stage summary:" in line]
        self.assertIn(f"project=eprfs commit={self.commit} closure=absent outcome=verdict", summary)

    def test_f3_a_red_with_a_mismatched_stage_vetoes_and_names_the_field(self):
        self.gate_code = 1
        self.gate_verdict = False
        code, lines = self.run_watch_staging(commit="e" * 40)
        [line] = [line for line in lines if "carried stage veto:" in line]
        self.assertIn(f"stage commit {'e' * 40} is not this carrier's {self.commit}); exit 1", line)
        [record] = self.records()  # slice (c): a veto is a no-stage end
        self.assertEqual(record["argv"][record["argv"].index("--not-published") + 1], "no-stage")
        self.assertNotIn("stage closure", line)
        self.assertTrue(any("stage summary:" in line for line in lines), lines)

    def test_f3_a_staged_value_is_bounded_and_one_line(self):
        value = W["_staged_value"]
        self.assertEqual(value(None), "absent")
        self.assertEqual(value(""), '""')
        self.assertEqual(value(7), "7")
        self.assertEqual(value("a" * 128), "a" * 128, "a value of exactly the cap is whole")
        long = value("x\n" * 400)
        self.assertNotIn("\n", long)
        self.assertEqual(len(long), 128, "the cap is 128 with the ellipsis")
        self.assertTrue(long.endswith("x\\x0a..."), long)
        escapes = value("\x1b" * 100)
        self.assertLessEqual(len(escapes), 128)
        self.assertEqual(escapes, "\\x1b" * 31 + "...", "an escape is never cut in half")

    def assert_declined_after_the_gate(self, lines):
        """The carried gate ran and its stage was refused: one exec-root decline, and one carrier
        record saying no-stage (slice c: every unpublished end says why)."""
        self.assertEqual(self.declined(), ["exec-root"], lines)
        self.assertEqual(len(self.gates()), 1, lines)
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--not-published") + 1], "no-stage", lines)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)

    def test_f3_a_staged_value_is_printable_ascii_with_every_other_code_point_escaped(self):
        value = W["_staged_value"]
        self.assertEqual(value("a b  c"), "a b \\x20c", "a second space is shown, not dropped")
        self.assertEqual(value("\x1b[2K\x08[gate-live]"), "\\x1b\\x5b2K\\x08\\x5bgate-live\\x5d")
        self.assertEqual(value("\ud800é \U0001f600"), "\\ud800\\xe9\\u2028\\U0001f600")
        self.assertEqual(value({"k": "\x1b"}), "\\x7b\\x22k\\x22: \\x22\\x5cu001b\\x22\\x7d")
        self.assertEqual(value("ok-1.2_3:/@+="), "ok-1.2_3:/@+=")
        for sample in ("\x1b\x08\x00\x7f", "\ud800" * 50, {"a": [1, "\x9b"]}, "π" * 200):
            self.assertRegex(value(sample), r"\A[\x20-\x7e]{1,128}\Z")

    def run_watch_utf8(self):
        """As run_watch, with stdout a strict UTF-8 stream (a lone surrogate cannot be printed)."""
        raw = io.BytesIO()
        out = io.TextIOWrapper(raw, encoding="utf-8", errors="strict", write_through=True)
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry_watch"](self.args(), runner=self.runner, gate_runner=self.gate)
        return code, raw.getvalue().decode("utf-8").splitlines()

    def test_f3_control_characters_in_a_staged_value_and_key_are_escaped(self):
        code, lines = self.run_watch_staging(project="x\x1b[2K\x08[gate-live] forged",
                                             **{"k\x1b]0;t\x07\x08": 1})
        for line in lines:
            self.assertNotRegex(line, r"[\x00-\x1f\x7f]", line)
        [line] = [line for line in lines if "carried stage decline:" in line]
        self.assertIn("stage project x\\x1b\\x5b2K\\x08\\x5bgate-live\\x5d forged is not this carrier's eprfs",
                      line)
        [summary] = [line for line in lines if "stage summary:" in line]
        self.assertIn("k\\x1b\\x5d0\\x3bt\\x07\\x08", summary)
        self.assert_declined_after_the_gate(lines)

    def test_f3_a_lone_surrogate_in_a_stage_leaves_the_decline_exec_root(self):
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            path = env[W["CARRY_STAGE_ENV"]]
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
            with os.fdopen(fd, "w") as f:  # JSON's own escape: the file is ASCII, the value is not
                f.write(json.dumps({"v": 1, "outcome": "verdict", "project": "\ud800", "commit": commit,
                                    "closure": self.closure, "success": True}) + "\n")
            return result
        self.gate = gate
        code, lines = self.run_watch_utf8()
        self.assert_declined_after_the_gate(lines)
        self.assertTrue(any("stage project \\ud800 is not this carrier's eprfs" in line for line in lines), lines)
        self.assertFalse([line for line in lines if "declined stopped" in line], lines)

    def test_f3_a_failing_diagnostic_never_changes_the_decision(self):
        def broken(*_):
            raise RuntimeError("formatter broke")
        patch = mock.patch.dict(W["settle_carried_stage"].__globals__, {"_stage_differences": broken})
        patch.start()
        self.addCleanup(patch.stop)

        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, "d" * 40, self.closure, True)
            return result
        self.gate = gate
        # The settlement's own line cannot be printed at all, and the formatter is broken.
        code, lines, err = self.run_watch_refusing(
            lambda text: "carried stage decline: no usable stage (the stage names" in text)
        self.assert_declined_after_the_gate(lines)
        self.assertTrue(any("carried stage decline: no usable stage (the stage names another project, commit or "
                            "closure than this carrier computed); exit 0 publishes nothing" in line for line in err),
                        err)

    def run_watch_refusing(self, refuse):
        """As run_watch, with a stdout whose write raises BrokenPipeError on the lines `refuse` names."""
        class Refusing(io.StringIO):
            def write(inner, text):
                if refuse(text):
                    raise BrokenPipeError(32, "Broken pipe")
                return super().write(text)
        out, err = Refusing(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = W["cmd_carry_watch"](self.args(), runner=self.runner, gate_runner=self.gate)
        return code, out.getvalue().splitlines(), err.getvalue().splitlines()

    def test_a_failed_write_before_the_record_still_records_and_settles_the_same(self):
        code, lines, err = self.run_watch_refusing(lambda text: "settlement ended at" in text)
        self.assertEqual(self.declined(), [], lines)
        self.assertEqual(len(self.records()), 1, lines)
        self.assertTrue(any("its verdict was published after the end check" in line for line in lines), lines)
        self.assertTrue(any("a line was not written (BrokenPipeError; 1 so far)" in line
                            and "settlement ended at" in line for line in err), err)

    def test_a_failed_write_during_cleanup_still_runs_the_later_cleanup_steps(self):
        self.gate_code = 1
        self.gate_verdict = False
        self.release_failures = 2
        code, lines, err = self.run_watch_refusing(
            lambda text: "stays live until" in text or "granted claim release failed" in text)
        self.assertEqual(self.seats()[-1][1:], ["release", "cargo", "--grant", GRANT, "--pid", str(os.getpid())],
                         lines)
        self.assertEqual(len(self.records()), 1, lines)
        self.assertTrue(any("stays live until" in line for line in err), err)

    def test_an_unrenderable_not_run_reason_still_declines_for_capacity(self):
        original = W["_staged_value"]

        def broken(value):
            if value == "slot-held":
                raise RuntimeError("formatter broke")
            return original(value)
        patch = mock.patch.dict(W["settle_carried_stage"].__globals__, {"_staged_value": broken})
        patch.start()
        self.addCleanup(patch.stop)
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            self.gate_code = 73
            self.gate_verdict = False
            result = real_gate(trusted, worktree, commit, project, env, *args, **kwargs)
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, commit, self.closure, False,
                          outcome="not-run", reason="slot-held")
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["capacity"], lines)
        self.assertTrue(any("declined capacity: reason unrenderable" in line for line in lines), lines)

    DEEP_STAGE_MARK = '"x": [[['

    def forced_recursion(self):
        """The stage reader's decoder raises RecursionError on a stage holding DEEP_STAGE_MARK,
        whatever this interpreter's own limit is (Python 3.14 decodes 20,000 levels without one)."""
        real_loads = json.loads

        def loads(text, *args, **kwargs):
            if self.DEEP_STAGE_MARK in (text.decode() if isinstance(text, bytes) else str(text)):
                raise RecursionError("maximum recursion depth exceeded while decoding a JSON array")
            return real_loads(text, *args, **kwargs)
        patch = mock.patch.object(W["read_carry_stage"].__globals__["json"], "loads", loads)
        patch.start()
        self.addCleanup(patch.stop)

    @staticmethod
    def write_stage(path, text):
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(fd, "w") as f:
            f.write(text)

    def test_f3_a_stage_the_decoder_cannot_nest_reads_as_unreadable(self):
        self.forced_recursion()
        directory, path = W["make_carry_stage"]()
        self.addCleanup(shutil.rmtree, directory, True)
        self.write_stage(path, '{"v": 1, "x": [[[]]]}')
        entry, why = W["read_carry_stage"](path)
        self.assertIsNone(entry)
        self.assertTrue(why.startswith("unreadable ("), why)
        self.assertIsNone(W["carry_stage_summary"](path))

    def test_f3_a_stage_the_decoder_cannot_nest_declines_and_does_not_crash_the_watcher(self):
        self.forced_recursion()
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            self.write_stage(env[W["CARRY_STAGE_ENV"]], '{"v": 1, "x": [[[]]]}')
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assert_declined_after_the_gate(lines)
        self.assertTrue(any("carried stage decline: no usable stage (unreadable (" in line for line in lines), lines)

    def test_f3_a_really_deep_stage_settles_through_the_bounded_formatter_whatever_the_interpreter(self):
        # Invariant only: no exception escapes and the stage is refused, either as unreadable (an
        # interpreter whose decoder recurses) or as naming another project, the deep value shown
        # through the bounded formatter (one that decodes it, Python 3.14).
        deep = "[" * 20000 + "]" * 20000
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            result = real_gate(trusted, worktree, commit, project, {**env, W["CARRY_STAGE_ENV"]: ""}, *args, **kwargs)
            self.write_stage(env[W["CARRY_STAGE_ENV"]], json.dumps(
                {"v": 1, "outcome": "verdict", "commit": commit, "closure": self.closure, "success": True})[:-1]
                + ', "project": ' + deep + "}")
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assert_declined_after_the_gate(lines)
        [line] = [line for line in lines if "carried stage decline:" in line]
        named = re.search(r"stage project (.*?) is not this carrier's eprfs", line)
        self.assertTrue("no usable stage (unreadable (" in line or named, line)
        if named:
            self.assertLessEqual(len(named.group(1)), W["CARRY_STAGE_VALUE_LIMIT"], line)
            self.assertRegex(named.group(1), r"\A[\x20-\x7e]+\Z")

    def test_f3_a_decoded_deep_value_renders_bounded_without_raising(self):
        # The branch an interpreter that decodes deep input takes: json.dumps of the decoded value
        # may itself recurse, and the formatter's fallback answers instead.
        deep = []
        for _ in range(20000):
            deep = [deep]
        rendered = W["_staged_value"](deep)
        self.assertLessEqual(len(rendered), W["CARRY_STAGE_VALUE_LIMIT"])
        self.assertRegex(rendered, r"\A[\x20-\x7e]+\Z")
        entry = {"v": 1, "outcome": "verdict", "project": deep, "commit": "a" * 40, "closure": "b" * 64}
        refusal = W["_stage_refusal"]("the stage names another project, commit or closure than this carrier computed",
                                      entry, "eprfs", "a" * 40, "b" * 64)
        self.assertIn(f"stage project {rendered} is not this carrier's eprfs", refusal)

    def test_f3_a_staged_not_run_declines_for_capacity_and_writes_no_carrier_record(self):
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            self.gate_code = 73
            self.gate_verdict = False
            result = real_gate(trusted, worktree, commit, project, env, *args, **kwargs)
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, commit, self.closure, False,
                          outcome="not-run", reason="slot-held")
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assertEqual(self.records(), [], "a not-run is no veto")
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]])
        self.assertTrue(any("declined capacity: slot-held" in line for line in lines), lines)

    def test_an_unsatisfied_envelope_stages_a_not_run_the_carrier_declines_with_its_reason(self):
        # gate-runner.mjs envelopeRefusedGate: a declared envelope that cannot be built on the carrier
        # exits 73 before anything runs and stages exactly this, with no closure. It is a decline that
        # names the reason, never a veto and never a record.
        real_gate = self.gate
        reason = ("environment: envelope cannot be satisfied on this device: just does not resolve on PATH "
                  "(install just, then rerun: just gate orchestrator-tree)")

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            self.gate_code = 73
            self.gate_verdict = False
            result = real_gate(trusted, worktree, commit, project, env, *args, **kwargs)
            stage_carried(env[W["CARRY_STAGE_ENV"]], project, commit, None, False,
                          outcome="not-run", reason=reason)
            return result
        self.gate = gate
        code, lines = self.run_watch()
        self.assertEqual(self.records(), [], "an unsatisfied envelope is no veto")
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]])
        self.assertTrue(any("declined capacity: environment: envelope cannot be satisfied on this device: just"
                            in line for line in lines), lines)

    def test_f3_a_failed_publication_releases_the_claim_and_settles_nothing(self):
        self.publish_result = (1, "", "[gate] eprfs evidence (carried, published after the end check): not recorded (put refused)")
        code, lines = self.run_watch()
        self.assertTrue(any("carried stage unpublished" in line for line in lines), lines)
        self.assertTrue(any("with no published verdict; the claim is released at cleanup" in line for line in lines), lines)
        [record] = self.records()  # slice (c)
        self.assertEqual(record["argv"][record["argv"].index("--not-published") + 1], "publish-failed")

    def test_f3_the_stage_directory_is_private_and_removed_after_the_run(self):
        seen = []
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, *args, **kwargs):
            stage = env[W["CARRY_STAGE_ENV"]]
            directory = os.lstat(os.path.dirname(stage))
            seen.append((stage, directory.st_mode & 0o777, os.path.exists(stage)))
            return real_gate(trusted, worktree, commit, project, env, *args, **kwargs)
        self.gate = gate
        self.run_watch()
        [(stage, mode, existed)] = seen
        self.assertEqual((mode, existed), (0o700, False))
        self.assertFalse(os.path.exists(os.path.dirname(stage)))

    def test_f3_read_carry_stage_refuses_what_is_not_this_users_single_regular_file(self):
        directory = tempfile.mkdtemp(dir=self.root)
        os.chmod(directory, 0o700)
        stage = os.path.join(directory, "verdict.json")
        self.assertEqual(W["read_carry_stage"](stage), (None, "absent"))
        os.mkfifo(stage)
        self.assertEqual(W["read_carry_stage"](stage)[1], "the stage is not a regular file")
        os.unlink(stage)
        stage_carried(stage, "eprfs", "a" * 40, "b" * 64, True)
        os.link(stage, os.path.join(directory, "second"))
        self.assertEqual(W["read_carry_stage"](stage)[1], "the stage is not this user's single small file")
        os.unlink(os.path.join(directory, "second"))
        self.assertEqual(W["read_carry_stage"](stage)[0]["closure"], "b" * 64)
        os.chmod(directory, 0o750)
        self.assertEqual(W["read_carry_stage"](stage)[1], "the stage directory is not private to this user")

    def test_r10_the_gate_child_gets_only_the_keep_list_and_what_the_gate_env_sets(self):
        inherited = {"NODE_OPTIONS": "--require /planted.js", "PYTHONPATH": "/planted",
                     "JUST_UNSTABLE": "1", "GIT_CONFIG_GLOBAL": "/planted.gitconfig",
                     "GIT_EXEC_PATH": "/planted", "LD_PRELOAD": "/planted.so", "SHELLOPTS": "xtrace",
                     "RUSTFLAGS": "--cfg planted", "TMPDIR": "/planted-tmp",
                     "CARGO_HOME": str(self.root / "cargo"), "RUSTUP_HOME": str(self.root / "rustup"),
                     "XDG_CACHE_HOME": str(self.root / "cache")}
        with mock.patch.dict(os.environ, inherited):
            code, lines = self.run_watch()
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)
        [gate] = self.gates()
        keep = {"HOME", "PATH", "CARGO_HOME", "RUSTUP_HOME", "CARGO_TARGET_POOL_ROOT", "PYTHONDONTWRITEBYTECODE",
                "GIT_NO_LAZY_FETCH", "PYTHONPYCACHEPREFIX"}
        set_by_carry = {"EPR_BIN", "GATE_DEFER", "GATE_CARRY", "GATE_CARRY_WAIT", "GATE_RUN_KIND", "GATE_TASK",
                        "GATE_GRADE", "GATE_CARRY_GRANT", "GATE_CARRY_COMMITMENT", "GATE_CARRY_STAGE"}
        self.assertEqual(sorted(name for name in gate["env"]
                                if name not in keep | set_by_carry and not name.startswith("XDG_")), [])
        for name in ("NODE_OPTIONS", "PYTHONPATH", "JUST_UNSTABLE", "GIT_CONFIG_GLOBAL", "GIT_EXEC_PATH"):
            self.assertNotIn(name, gate["env"])
        self.assertEqual((gate["env"]["CARGO_HOME"], gate["env"]["RUSTUP_HOME"], gate["env"]["XDG_CACHE_HOME"]),
                         (inherited["CARGO_HOME"], inherited["RUSTUP_HOME"], inherited["XDG_CACHE_HOME"]))
        # No child at all sees the planted lookups; the watcher's own GIT_LFS_SKIP_SMUDGE and
        # GIT_ATTR_NOSYSTEM go to its checkout calls only.
        for call in self.calls:
            env = call["env"] or {}
            self.assertFalse({"NODE_OPTIONS", "PYTHONPATH", "JUST_UNSTABLE", "LD_PRELOAD"} & set(env), call["argv"])
            extra = sorted(name for name in env if name.startswith("GIT_")
                           and name not in ("GIT_LFS_SKIP_SMUDGE", "GIT_ATTR_NOSYSTEM",
                                            "GIT_NO_REPLACE_OBJECTS", "GIT_NO_LAZY_FETCH"))
            self.assertEqual(extra, [], call["argv"])
            if any(name.startswith("GIT_") and name != "GIT_NO_LAZY_FETCH" for name in env):
                self.assertNotEqual(call["argv"][:2], ["just", "gate"])

    def test_f3_the_keep_list_closes_the_launch_environment_the_inventory_leaves_open(self):
        """Item-3 review finding 3. gate-bootstrap-inventory.mjs closes only the cargo, rustc,
        rustdoc and rustup families; other names (compiler and linker selection, library and
        package lookups, TLS and cache-wrapper settings) pass it unenumerated. What closes a carried
        launch environment is this keep-list: each kept name is listed with its reason, and none of
        those other names survives the scrub."""
        self.assertEqual(W["CARRY_WATCH_KEEP"], (
            "HOME",                    # the user's own files the tools read (git, rustup, pnpm)
            "PATH",                    # tool lookup, a trusted-device assumption
            "CARGO_HOME",              # the device's cargo home (registry, its config, held at both ends)
            "RUSTUP_HOME",             # the device's toolchains; the pin selects among them
            "CARGO_TARGET_POOL_ROOT",  # the device's pool, where the gate's slot is resolved
        ))
        self.assertEqual(W["CARRY_WATCH_KEEP_PREFIXES"], ("XDG_",))  # the device's config, key and caches
        unlisted = ["CC", "CXX", "AR", "LD", "CPP", "CFLAGS", "CXXFLAGS", "LDFLAGS", "CC_x86_64_unknown_linux_gnu",
                    "TARGET_CC", "HOST_CC", "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER", "RUSTC_LINKER",
                    "LD_LIBRARY_PATH", "LD_PRELOAD", "LIBRARY_PATH", "PKG_CONFIG_PATH", "PKG_CONFIG_SYSROOT_DIR",
                    "OPENSSL_DIR", "OPENSSL_LIB_DIR", "OPENSSL_STATIC", "SCCACHE_DIR", "SCCACHE_BUCKET",
                    "RUSTC_WRAPPER", "RUSTFLAGS", "CARGO_BUILD_RUSTC_WRAPPER", "RUSTUP_TOOLCHAIN", "CARGO_TARGET_DIR"]
        environ = {name: "/planted" for name in unlisted}
        environ.update({"HOME": "/h", "PATH": "/usr/bin", "XDG_CONFIG_HOME": "/x"})
        env = W["carry_watch_env"](environ, str(self.root / "pycache"))
        self.assertEqual(sorted(set(unlisted) & set(env)), [])
        self.assertEqual(sorted(env), sorted(["HOME", "PATH", "XDG_CONFIG_HOME", "PYTHONDONTWRITEBYTECODE",
                                              "PYTHONPYCACHEPREFIX", "GIT_NO_LAZY_FETCH"]))

    def test_r11_a_slow_intents_read_within_its_budget_is_used_and_said(self):
        # 45 s: past _json_call's default 30 s, which would have timed out and seen no miss.
        self.intents_seconds = 45
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(len(self.granted_claims()), 1, lines)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))
        # Two reads: P5's, and W1's re-read of the claim at the launch boundary.
        said = [line for line in lines if "intents read took" in line]
        self.assertEqual(said, ["held-tool-watch carry-watch: intents read took 45.0 s (budget 120 s)"] * 2, lines)
        reads = [c for c in self.epr_calls("peer", "intents")]
        self.assertEqual([read["timeout"] for read in reads], [120, 120])
        self.assertEqual(W["INTENTS_READ_BUDGET_S"], 120)
        # A read under 30 s says nothing.
        self.calls.clear()
        self.intents_seconds = 29
        _code, lines = self.run_watch()
        self.assertFalse([line for line in lines if "intents read took" in line], lines)

    def test_r11_a_failed_or_timed_out_intents_read_is_a_pass_line_never_a_decline_or_claim(self):
        for seconds, fail, expect in ((0, 1, "exit 1: peer daemon unreachable"), (121, None, "timed out")):
            with self.subTest(seconds=seconds, fail=fail):
                self.calls.clear()
                self.intents_seconds, self.intents_fail = seconds, fail
                code, lines = self.run_watch()
                self.assertEqual(code, 0, lines)
                unreadable = [line for line in lines if "intents unreadable" in line]
                self.assertEqual(len(unreadable), 1, lines)
                self.assertIn(expect, unreadable[0])
                self.assertEqual(self.epr_calls("flow", "intend"), [])
                self.assertEqual((self.proposals(), self.seats(), self.gates(), self.records()), ([], [], [], []))

    def test_n1_the_claims_ttl_never_outlives_the_grant(self):
        # 300 s of grant left at P8: max(600, p90*3) would ask for 600 s, which N1 refuses as expired.
        self.verify = [self.verified(validUntil=iso(self.now + 300))]
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        [claim] = self.granted_claims()
        valid_for = int(claim["argv"][claim["argv"].index("--valid-for") + 1])
        self.assertLessEqual(valid_for, 300)
        self.assertGreater(valid_for, 0)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))

    def test_n1_refused_expired_declines_expired_and_runs_no_gate(self):
        self.claim_refusal = "expired: the claim would outlive grant bafyrei… (valid until …)"
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.declined(), ["expired"], lines)
        self.assertEqual((self.seats(), self.gates(), self.records()), ([], [], []))
        candidates = [c for c in self.calls if "worktree" in c["argv"] and "add" in c["argv"]
                      and any(os.path.basename(a).startswith("carry-") for a in c["argv"])]
        self.assertEqual(candidates, [])

    def test_n1_refused_signer_declines_signer_and_stops_the_watcher(self):
        self.claim_refusal = "signer: this device stands on no roster"
        code, lines = self.run_watch(passes=3, every=1)
        self.assertEqual(code, 1, lines)
        self.assertEqual(self.declined(), ["signer"], lines)
        self.assertEqual(len(self.granted_claims()), 1, "the watcher stopped after the first pass")
        self.assertTrue(any("the watcher stops" in line for line in lines), lines)
        self.assertEqual((self.seats(), self.gates(), self.records()), ([], [], []))

    def test_n1_refused_grant_mismatch_skips_without_a_decline(self):
        self.claim_refusal = "grant-mismatch: a live claim bafyrei… holds this miss under other terms"
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.declined(), [])
        self.assertTrue(any("holds the miss under other terms" in line for line in lines), lines)
        self.assertEqual((self.seats(), self.gates(), self.records()), ([], [], []))

    def test_n1_an_unknown_refusal_or_none_is_printed_and_skipped_never_run(self):
        for refusal, said in (("runner-mismatch: the clause runner is not this device", "(runner-mismatch)"),
                              ("something went wrong", "(no code)")):
            with self.subTest(refusal=refusal):
                self.calls.clear()
                self.claim_refusal = refusal
                code, lines = self.run_watch()
                self.assertEqual(code, 0, lines)
                self.assertEqual(self.declined(), [])
                self.assertTrue(any(f"granted claim refused {said}" in line for line in lines), lines)
                self.assertEqual((self.seats(), self.gates(), self.records()), ([], [], []))

    def test_p1_an_off_switch_exits_before_any_pass(self):
        for switch in ("env", "stop-file", "carry-off"):
            with self.subTest(switch=switch):
                self.calls.clear()
                env = {"HELD_TOOL_CARRY": "off"} if switch == "env" else {}
                path = self.root / (W["STOP_FILE"] if switch == "stop-file" else W["CARRY_STOP_FILE"])
                if switch != "env":
                    path.write_text("off\n")
                with mock.patch.dict(os.environ, env):
                    code, lines = self.run_watch(passes=3)
                path.unlink(missing_ok=True)
                self.assertEqual(code, 0)
                self.assertIn("switched off", lines[-1])
                self.assertEqual((self.granted_claims(), self.proposals(), self.declined()), ([], [], []))

    def test_start_refuses_a_just_the_reader_does_not_close_and_a_berth_without_grant_holders(self):
        self.just_version = "1.59.0"
        code, lines = self.run_watch()
        self.assertEqual(code, 1)
        self.assertIn("just 1.59.0", lines[-1])
        self.assertIn("cure: put just 1.58.0 first on PATH", lines[-1])
        self.just_version = "1.58.0"
        self.holder_kinds = ["session"]
        self.calls.clear()
        code, lines = self.run_watch()
        # W3: berth is asked only after E is pinned and its bytes compared, so this is P2's idle.
        self.assertEqual(code, 0)
        self.assertIn("berth lists no grant holder kind; pass ends", lines[-1])
        self.assertEqual((self.epr_calls("flow"), self.epr_calls("peer")), ([], []))

    def test_p2_a_berth_that_loses_grant_holders_ends_the_pass_without_a_decline(self):
        kinds = iter([["session"]])
        holder = self.runner

        def runner(argv, **kw):
            if argv[1:3] == ["capabilities", "--json"]:
                self.holder_kinds = next(kinds)
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 0)
        self.assertIn("pass ends", lines[-1])
        self.assertEqual((self.granted_claims(), self.declined()), ([], []))

    def test_p4_an_unverified_grant_chooses_no_miss_and_an_expiry_with_a_miss_waiting_is_observed(self):
        self.verify = [self.refused("grant signature verifies")]
        code, lines = self.run_watch()
        self.assertEqual(code, 0)
        self.assertIn("grant not verified (grant)", lines[-1])
        self.assertEqual((self.epr_calls("peer"), self.proposals(), self.declined(), self.observed),
                         ([], [], [], []))
        # Verified once with nothing covered, then expired while a covered miss waits: one N6.
        self.calls.clear()
        self.verify = [self.verified(), self.refused("grant has not expired")]
        self.misses = [self.miss(project="outside")]
        # Capabilities are read at each pass's P2 (W3: never before the pass's comparison).
        passes = iter([lambda: None, lambda: setattr(self, "misses", [self.miss()])])
        holder = self.runner

        def runner(argv, **kw):
            if argv[1:3] == ["capabilities", "--json"]:
                next(passes)()
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch(passes=2)
        self.assertEqual(self.observed, [("carry-grant-expired@1", GRANT)])
        self.assertEqual((self.granted_claims(), self.declined()), ([], []))

    def test_p4_a_verified_grant_says_so_before_any_miss_is_chosen(self):
        # F3 late-commits review 6: readiness is a line of its own, after the pass line names E and
        # the tools, never read from a missing failure line.
        self.misses = []
        code, lines = self.run_watch()
        self.assertEqual(code, 0)
        verified = [i for i, line in enumerate(lines) if "grant verified: " in line]
        self.assertEqual(len(verified), 1, lines)
        line = lines[verified[0]]
        self.assertIn(f"grant verified: {GRANT} runner=did:key:z6MkLOCAL projects=2 until=", line)
        self.assertRegex(line, r"until=\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z \(checked now; admission checks again\)$")
        passed = [i for i, line in enumerate(lines) if " pass E=" in line]
        self.assertTrue(passed and passed[-1] < verified[0], lines)
        self.assertIn("no covered sibling miss", lines[verified[0] + 1])
        # An unverified grant prints no such line.
        self.verify = [self.refused("grant signature verifies")]
        _code, lines = self.run_watch()
        self.assertFalse([line for line in lines if "grant verified: " in line], lines)

    def test_p5_only_a_covered_waiting_uncarried_sibling_miss_is_considered(self):
        for name, miss in (("outside the grant", self.miss(project="other")),
                           ("own", self.miss(announcer="did:key:z6MkLOCAL")),
                           ("waited out", self.miss(waitUntil=self.now - 1)),
                           ("carried", self.miss(carriedBy=[{"device": "did:key:z6MkX", "until": "x"}]))):
            with self.subTest(miss=name):
                self.calls.clear()
                self.misses = [miss]
                code, lines = self.run_watch()
                self.assertIn("no covered sibling miss", lines[-1])
                self.assertEqual((self.epr_calls("flow", "carry", "show"), self.declined()), ([], []))

    def test_p6_carry_show_reason_codes_decline_or_skip_and_a_long_p90_is_expired(self):
        for code_name in ("grant", "signer", "declined-by-grant"):
            with self.subTest(reason=code_name):
                self.calls.clear()
                self.declined_reset()
                self.show = {"status": "refused", "reason": "fixture", "reasonCode": code_name}
                _code, lines = self.run_watch()
                self.assert_declined(code_name, lines)
                self.assertEqual(self.proposals(), [])
        for code_name in ("settled", "stale", "already-carried", "unreadable", None):
            with self.subTest(skip=code_name):
                self.calls.clear()
                self.declined_reset()
                self.show = {"status": "refused", "reason": "fixture", "reasonCode": code_name}
                _code, lines = self.run_watch()
                self.assertEqual((self.declined(), self.proposals()), ([], []))
                self.assertIn("skipped: carry show", lines[-1])
        self.calls.clear()
        self.declined_reset()
        self.show = {"status": "proposed"}
        self.verify = [self.verified(validUntil=iso(self.now + 50))]
        _code, lines = self.run_watch()
        self.assert_declined("expired", lines)
        self.assertEqual(self.proposals(), [])

    def declined_reset(self):
        Path(self.root, W["DECLINE_LEDGER"]).unlink(missing_ok=True)

    def test_no_moored_answerer_is_visible_and_never_takes_a_seat(self):
        self.moorings = []
        _code, lines = self.run_watch()
        self.assertTrue(any("no proposal delivered to a moored answerer" in line for line in lines))
        self.assert_declined("unanswered", lines)
        self.assertEqual(self.observed, [("carry-unanswered@1", self.misses[0]["event"])])
        self.assertEqual((self.proposals(), self.granted_claims(), self.seats()), ([], [], []))

    def test_p7_unanswered_declines_and_observes_once(self):
        self.acks = {}
        code, lines = self.run_watch()
        self.assertEqual(len(self.proposals()), 2)
        for call in self.proposals():
            to = call["argv"][call["argv"].index("--to") + 1]
            self.assertEqual(call["argv"][1:], ["say", "--session", f"carrier:{GRANT[:12]}", "--to", to,
                                                W["_proposal_text"](self.misses[0]["event"], "eprfs",
                                                                    self.commit, self.closure, GRANT)])
        self.assertEqual(self.observed, [("carry-unanswered@1", self.misses[0]["event"])])
        self.assert_declined("unanswered", lines)
        self.assertEqual((self.granted_claims(), self.seats()), ([], []))

    def test_first_accepted_reply_wins(self):
        # W2: replies are ordered by this device's record number, never by a clock: OTHER's ack was
        # recorded first even though its clock reading is the later one.
        self.acks = {ANSWERER: True, OTHER: True}
        self.said = {OTHER: [{"session": OTHER, "to": None, "text": f"carry-ack #{self.dseq[OTHER]}",
                              "dseq": 100, "at": self.now + 9}],
                     ANSWERER: [{"session": ANSWERER, "to": None, "text": f"carry-ack #{self.dseq[ANSWERER]}",
                                 "dseq": 101, "at": self.now + 2}]}
        code, lines = self.run_watch()
        self.assertTrue(any(f"acknowledged by {OTHER[:8]} (note #42)" in line for line in lines), lines)
        self.assertEqual(len(self.granted_claims()), 1)
        self.assertEqual([c["argv"][c["argv"].index("--session") + 1]
                          for c in self.epr_calls("flow", "carry", "answerer")], [OTHER])

    def test_late_wrong_dseq_or_ineligible_reply_is_ignored(self):
        sent = self.now
        cases = {
            # Recorded only after the window closed (the fixture shows it from sent + 121).
            "late": {"session": ANSWERER, "to": None, "text": "carry-ack #41", "dseq": 50, "_after": sent + 121},
            "wrong dseq": {"session": ANSWERER, "to": None, "text": "carry-ack #42", "dseq": 50, "at": sent + 1},
            "addressed": {"session": ANSWERER, "to": OTHER, "text": "carry-ack #41", "dseq": 50, "at": sent + 1},
            # W2: an ack written before the proposal it names (predicting its number) carries a
            # lower record number than the proposal, whatever its clock says.
            "written before the proposal": {"session": ANSWERER, "to": None, "text": "carry-ack #41",
                                            "dseq": 40, "at": sent + 1},
            "no record number": {"session": ANSWERER, "to": None, "text": "carry-ack #41", "at": sent + 1},
        }
        for name, note in cases.items():
            with self.subTest(reply=name):
                self.calls.clear()
                self.declined_reset()
                self.now = sent
                self.acks = {}
                self.said = {ANSWERER: [note]}
                _code, lines = self.run_watch()
                self.assert_declined("unanswered", lines)
        with self.subTest(reply="ineligible"):
            self.calls.clear()
            self.declined_reset()
            self.said = {}
            self.acks = {ANSWERER: True}
            self.eligible = {ANSWERER: False}
            _code, lines = self.run_watch()
            self.assert_declined("unanswered", lines)
            self.assertEqual(len(self.epr_calls("flow", "carry", "answerer")), 1, "asked once per session")
        with self.subTest(reply="eligibility read outlasts the window"):
            # W2: the window is read before a reply is accepted, not after.
            self.calls.clear()
            self.declined_reset()
            self.now = sent
            self.said = {}
            self.acks = {ANSWERER: True}
            self.eligible = {ANSWERER: True}
            self.answerer_seconds = 130
            _code, lines = self.run_watch()
            self.assert_declined("unanswered", lines)
            self.assertEqual(self.granted_claims(), [])

    def test_p8_a_grant_that_fails_after_the_answer_declines_before_the_claim(self):
        for refusal, reason in ((self.refused("grant has not expired"), "expired"),
                                (self.refused("no void names the Commitment"), "grant")):
            with self.subTest(reason=reason):
                self.calls.clear()
                self.declined_reset()
                self.verify = [self.verified(), refusal]
                _code, lines = self.run_watch()
                self.assert_declined(reason, lines)
                self.assertEqual(self.granted_claims(), [])

    def test_p9_a_refused_granted_claim_skips_without_a_decline_or_seat(self):
        self.claim_replies = [(2, "", "already carried by did:key:z6MkX")]
        _code, lines = self.run_watch()
        self.assertIn("skipped: granted claim refused (no code): already carried", lines[-1])
        self.assertEqual((self.declined(), self.seats(), self.gates()), ([], [], []))

    def test_p10_capacity_or_a_refused_seat_declines_capacity(self):
        for name in ("ram", "seat", "warn", "critical"):
            with self.subTest(refusal=name):
                self.calls.clear()
                self.declined_reset()
                self.capacity = {"ram": "hard" if name == "ram" else "ok", "room": "admit",
                                 "pool": name if name in ("warn", "critical") else "ok"}
                self.room = {"verdict": "refuse" if name == "seat" else "admit"}
                _code, lines = self.run_watch()
                self.assert_declined("capacity", lines)
                self.assertFalse(any(argv[1] == "release" for argv in self.seats()), "no seat was taken")

    def test_p11_an_unfetchable_or_unreachable_commit_declines_ref(self):
        for name in ("commit", "posted", "not-ancestor", "unreadable", "no-ref"):
            with self.subTest(case=name):
                self.calls.clear()
                self.declined_reset()
                self.fetch = 1 if name == "commit" else 0
                self.posted_fetch = 1 if name == "posted" else 0
                self.ancestor = {"not-ancestor": 1, "unreadable": 128}.get(name, 0)
                self.misses = [self.miss(gitRef="" if name == "no-ref" else "refs/heads/self/integration")]
                _code, lines = self.run_watch()
                self.assert_declined("ref", lines)
                self.assertEqual(self.seats()[-1][1], "release", "the seat goes back")

    def test_p12_p13_p14_closure_governance_and_start_check_decline_before_the_gate(self):
        def closure():
            self.computed = "c" * 64

        def governance():
            self.governance = {"changed": True, "why": "x", "paths": [".ci-ignore"]}

        def start():
            self.exec_root_reply = (0, json.dumps({"ok": False, "why": "covered machinery differs"}), "")

        def install():
            self.install = {f"carry-{self.commit[:12]}-eprfs": 1}

        def trusted_install():
            self.install = {W["EXEC_ROOT_WORKTREE"]: 1}

        for arrange, reason in ((closure, "key"), (governance, "governance"), (start, "exec-root"),
                                (install, "exec-root"), (trusted_install, "exec-root")):
            with self.subTest(reason=arrange.__name__):
                self.calls.clear()
                self.declined_reset()
                self.computed, self.exec_root_reply, self.install = self.closure, None, {}
                self.governance = {"changed": False, "paths": []}
                arrange()
                _code, lines = self.run_watch()
                self.assert_declined(reason, lines)

    def test_p15_the_launch_boundary_declines_expired_or_yields(self):
        self.verify = [self.verified(), self.verified(), self.refused("grant has not expired")]
        _code, lines = self.run_watch()
        self.assert_declined("expired", lines)
        for holder in ("landing", "cargo", "interactive"):
            with self.subTest(holder=holder):
                self.calls.clear()
                self.declined_reset()
                self.verify = [self.verified()]
                self.holder = {"holder": "lander"} if holder == "landing" else None
                self.cargo_holder = {"holder": "builder"} if holder == "cargo" else None
                runs = self.repo / ".eprfs/status/gate-live/runs"
                shutil.rmtree(runs, ignore_errors=True)
                if holder == "interactive":
                    self.open_live_run("just gate", "interactive-agent")
                _code, lines = self.run_watch()
                self.assert_yielded(lines)

    def test_own_grant_seat_is_not_a_foreign_cargo_holder(self):
        self.cargo_holder = [{"holder": f"grant:{GRANT}"}]
        self.gate_stop = "cargo-own"
        code, lines = self.run_watch()
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)
        self.assertEqual(self.declined(), [])
        self.calls.clear()
        self.declined_reset()
        self.cargo_holder = [{"holder": f"grant:{GRANT}"}, {"holder": "grant:bafyreiothergrant"}]
        _code, lines = self.run_watch()
        self.assert_yielded(lines)

    def test_a_yielded_miss_is_offered_again_once_the_holder_is_gone(self):
        """Finding 1 (2026-12-06): the supervised watcher yielded to an interactive gate and filed
        the yield as a declined claim, so the miss was never offered again. Now the next pass,
        with the holder gone, proposes it again and launches."""
        self.verify = [self.verified(), self.verified()]
        self.cargo_holder = [{"holder": "builder"}]
        _code, lines = self.run_watch()
        self.assert_yielded(lines)
        offered = len(self.proposals())
        self.cargo_holder = None
        self.verify = [self.verified(), self.verified()]
        _code, lines = self.run_watch()
        self.assertGreater(len(self.proposals()), offered, lines)
        self.assertEqual(len(self.gates()), 1, lines)
        self.assertEqual(self.declined(), [], lines)

    def test_an_owner_is_judged_gone_only_on_a_kernel_answer_that_it_is(self):
        """Review P3 (2026-12-06): every path of _run_owner_gone but a missing process keeps the
        hold: hidepid (ENOENT then EPERM), EACCES, a short stat, an unreadable reader identity,
        an invalid pid or start, an empty start (review of the batched ref, 2026-12-06); a zombie
        or ESRCH is gone."""
        gone = W["_run_owner_gone"]
        here = ("pid:[7]", "boot")
        owner = {"pid": 4242, "start": "99", "pidNamespace": "pid:[7]", "bootId": "boot"}

        def opening(error=None, text=None):
            def fake(path, *a, **k):
                if error:
                    raise error
                return io.StringIO(text)
            return fake

        def killing(error=None):
            def fake(pid, sig):
                if error:
                    raise error
            return fake

        cases = [
            ("hidepid, process lives (EPERM)", opening(FileNotFoundError()), killing(PermissionError()), False),
            ("hidepid, signal accepted", opening(FileNotFoundError()), killing(), False),
            ("no such process (ESRCH)", opening(FileNotFoundError()), killing(ProcessLookupError()), True),
            ("other kill error", opening(FileNotFoundError()), killing(OSError(22, "EINVAL")), False),
            ("EACCES on stat", opening(PermissionError()), killing(ProcessLookupError()), False),
            ("short stat", opening(text="4242 (x) S 1 2"), killing(), False),
            ("zombie", opening(text="4242 (x) Z " + " ".join(["0"] * 18) + " 99 0"), killing(), True),
            ("same start, running", opening(text="4242 (x) S " + " ".join(["0"] * 18) + " 99 0"), killing(), False),
        ]
        for name, opener, killer, expected in cases:
            with self.subTest(name), mock.patch("builtins.open", opener), mock.patch("os.kill", killer):
                self.assertIs(gone(owner, here), expected)
        for bad in ({**owner, "pid": 0}, {**owner, "pid": True}, {**owner, "pid": "4242"},
                    {**owner, "start": 99}, {**owner, "start": None}, {**owner, "start": ""}):
            with self.subTest(bad=bad):
                self.assertIs(gone(bad, here), False)
        with mock.patch.dict(W, {"_own_pid_identity": lambda: None}):
            self.assertIs(W["_run_owner_gone"](owner), False, "an unreadable reader identity holds")

    def test_an_open_gate_run_whose_process_is_gone_holds_nothing(self):
        """Finding 5 (2026-12-06): a `just gate` killed by SIGKILL left its run open, and the
        watcher yielded to it for six hours. A run whose recorded owner is gone holds nothing; one
        with no owner recorded, or whose owner runs, still does."""
        runs = self.repo / ".eprfs/status/gate-live/runs"
        namespace, boot = W["_own_pid_identity"]()
        here = {"pidNamespace": namespace, "bootId": boot}
        gone = {"pid": 2 ** 22 + 7, "start": "1", **here}
        with open("/proc/self/stat") as f:
            stat = f.read()
        alive = {"pid": os.getpid(), "start": stat[stat.rfind(")") + 2:].split()[19], **here}
        # Review P1 (2026-12-06): a pid is judged only in the namespace and boot it was read in.
        elsewhere = {**gone, "pidNamespace": "pid:[1]"}
        earlier_boot = {**gone, "bootId": "00000000-0000-0000-0000-000000000000"}
        unnamed = {"pid": 2 ** 22 + 7, "start": "1"}
        for owner, held in ((gone, None), (alive, "interactive-agent"), (None, "interactive-agent"),
                            ({**alive, "start": "1"}, None), (elsewhere, "interactive-agent"),
                            (earlier_boot, "interactive-agent"), (unnamed, "interactive-agent")):
            with self.subTest(owner=owner):
                shutil.rmtree(runs, ignore_errors=True)
                path = self.open_live_run("just gate", "interactive-agent")
                if owner is not None:
                    row = json.loads(path.read_text())
                    row["owner"] = owner
                    path.write_text(json.dumps(row) + "\n")
                    os.utime(path, (self.now, self.now))
                self.assertEqual(W["_interactive_gate_holder"](str(self.repo), self.now), held)

    def test_p17_a_stopped_gate_records_stopped_and_declines_stopped(self):
        self.gate_stop = "landing"
        code, lines = self.run_watch()
        [record] = self.records()
        argv = record["argv"]
        self.assertEqual(argv[argv.index("--stopped") + 1], "yield")
        self.assertEqual(argv[argv.index("--machinery") + 1], "exec-root", "both checks passed")
        self.assertEqual(argv[argv.index("--grant") + 1], GRANT)
        self.assertEqual(self.declined(), ["stopped"])
        # The record is written before the decline, and the seat goes back last.
        self.assertLess(self.calls.index(record), next(i for i, c in enumerate(self.calls) if "--declined" in c["argv"]))
        self.assertEqual(self.seats()[-1][1], "release")

    def test_a_declined_miss_is_not_retried_for_the_same_grant(self):
        self.acks = {}
        _code, _lines = self.run_watch()
        self.assertEqual(self.declined(), ["unanswered"])
        self.calls.clear()
        _code, lines = self.run_watch()  # the ledger is the cache of the declined claim
        self.assertEqual((self.proposals(), self.declined()), ([], []))
        self.declined_reset()
        self.calls.clear()
        self.misses = [self.miss(declined=[{"grant": GRANT, "reason": "unanswered", "at": "x"}])]
        _code, lines = self.run_watch()  # the native record (N4) alone is enough
        self.assertEqual((self.proposals(), self.declined()), ([], []))
        self.calls.clear()
        self.acks = {ANSWERER: True}
        self.misses = [self.miss(declined=[{"grant": "bafyreiothergrantothergrantothergrant", "reason": "x",
                                            "at": "x"}])]
        _code, lines = self.run_watch()  # another grant's decline does not bind this one
        self.assertEqual(len(self.granted_claims()), 1)

    def test_one_miss_per_pass_and_no_seat_between_passes(self):
        second = self.miss(event="bafyreisecondsecondsecondsecondsecondsecondsecondsecond",
                           intent="bafyreisecondintentsecondintentsecondintentsecondintent",
                           waitUntil=self.now + 3000)
        self.misses = [self.miss(), second]

        def carried(_trusted, worktree):
            # As N4 reads after a claim: the carried miss carries its carrier.
            self.misses[0]["carriedBy"] = [{"device": "did:key:z6MkLOCAL", "until": "x"}]
        self.during_gate = carried
        code, lines = self.run_watch(passes=2)
        claims = self.granted_claims()
        self.assertEqual([c["argv"][c["argv"].index("--miss") + 1] for c in claims],
                         [self.misses[0]["event"], second["event"]])
        self.assertEqual([argv[1] for argv in self.seats()], ["claim", "release", "claim", "release"])
        # Between the two passes nothing holds a seat: the first release precedes the second proposal.
        first_release = next(i for i, c in enumerate(self.calls) if c["argv"][1:3] == ["release", "cargo"])
        second_proposal = [i for i, c in enumerate(self.calls) if c in self.proposals()][2]
        self.assertLess(first_release, second_proposal)

    def test_holds_the_carry_lock_so_an_old_carry_pass_starts_nothing(self):
        seen = {}

        def during(_trusted, _worktree):
            before = len(self.calls)
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                seen["code"] = W["cmd_carry"](CarryFixture.args(self), runner=self.runner, gate_runner=self.gate)
            seen["calls"] = self.calls[before:]
        self.during_gate = during
        code, lines = self.run_watch()
        self.assertEqual(seen, {"code": 0, "calls": []})
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))

    # ---------------------------------------------------------------- W6, R12: read before any checkout

    def candidate_touched(self):
        """Every call that checks out, installs in or materialises a module for the candidate."""
        name = self.carry_worktree().name
        return [c for c in self.calls
                if any(name in arg for arg in c["argv"]) or (c["cwd"] or "").endswith(name)]

    def test_w6_an_install_input_that_differs_from_e_declines_before_any_checkout_or_install(self):
        cases = {
            "a root .pnpmfile.cjs": (".pnpmfile.cjs", "module.exports = { hooks: {} };\n"),
            "a nested .pnpmfile.cjs": ("genesis/orchestrator/.pnpmfile.cjs", "module.exports = {};\n"),
            "a nested .npmrc": ("app/web/.npmrc", "registry=https://example.invalid/\n"),
            "the root .npmrc": (".npmrc", "registry=https://example.invalid/\n"),
            "the lockfile": ("pnpm-lock.yaml", "lockfileVersion: '9.0'\nchanged: 1\n"),
            "the workspace list": ("pnpm-workspace.yaml", "packages:\n  - '**'\n"),
            "a workspace package's package.json": ("app/web/package.json", '{"name": "web", "scripts": {}}\n'),
            "a declared layout file": ("genesis/orchestrator/package.json", '{"name": "other"}\n'),
            "a patch pnpm applies": ("patches/x@1.0.0.patch", "diff --git a/index.js b/index.js\n"),
            "a removed workspace package.json": ("app/web/package.json", None),
        }
        for name, (path, text) in cases.items():
            with self.subTest(input=name):
                self.calls.clear()
                self.declined_reset()
                self.trees[self.commit] = dict(self.trees[self.exec_root])
                if text is None:
                    del self.trees[self.commit][path]
                else:
                    self.trees[self.commit][path] = self.blob(text)
                _code, lines = self.run_watch()
                self.assert_declined("exec-root", lines)
                self.assertIn(f"install input differs from the execution root: {path}", "\n".join(lines))
                self.assertEqual(self.candidate_touched(), [], "nothing of the candidate is checked out or run")

    def test_w6_files_no_install_reads_do_not_decline_and_e_without_a_pnpmfile_ignores_any(self):
        # A package.json outside the workspace list (or excluded from it) is not an install input.
        for path in ("docs/example/package.json", "app/held/package.json", "README.md"):
            self.trees[self.commit][path] = self.blob("changed\n")
        code, lines = self.run_watch()
        self.assertEqual((code, self.declined()), (0, []), lines)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root))
        # E with a .pnpmfile.cjs (and a candidate with the same one) installs without the switch.
        self.calls.clear()
        self.declined_reset()
        self.trees[self.exec_root][".pnpmfile.cjs"] = self.trees[self.commit][".pnpmfile.cjs"] = self.blob("module.exports = {};\n")
        code, lines = self.run_watch()
        installs = [c for c in self.calls if c["argv"][0].endswith("/pnpm")]
        self.assertTrue(installs, lines)
        self.assertTrue(all("--ignore-pnpmfile" not in c["argv"] for c in installs))

    def test_r12_a_candidate_gitmodules_that_differs_from_e_declines_governance_before_any_checkout(self):
        self.trees[self.commit][".gitmodules"] = self.blob(
            '[submodule "sophia"]\n\tpath = sophia\n\turl = https://example.invalid/other\n')
        _code, lines = self.run_watch()
        self.assert_declined("governance", lines)
        self.assertIn(".gitmodules differs from the execution root", "\n".join(lines))
        self.assertEqual(self.candidate_touched(), [])

    def test_r12_a_pin_this_devices_module_store_lacks_declines_ref_and_removes_what_was_made(self):
        self.stores_missing_pin = {"sophia"}
        _code, lines = self.run_watch()
        self.assert_declined("ref", lines)
        self.assertIn("sophia: pin 222222222222 is not in this device's module store", "\n".join(lines))
        self.assertEqual((self.module_adds, self.module_removes),
                         ([str(self.carry_worktree() / "elohim/brit")],) * 2)
        self.assertFalse(self.carry_worktree().exists())
        # No store at all for a required module is the same decline.
        self.calls.clear()
        self.declined_reset()
        self.stores_missing_pin = set()
        shutil.rmtree(self.repo / ".git/modules/sophia")
        _code, lines = self.run_watch()
        self.assert_declined("ref", lines)
        self.assertIn("this device holds no module store for sophia", "\n".join(lines))

    def test_r12_modules_are_checked_out_without_hooks_filters_fetch_or_recursion(self):
        self.run_watch()
        adds = [c for c in self.calls if "--git-dir" in c["argv"] and "add" in c["argv"]]
        self.assertEqual(len(adds), 2)
        for call in adds:
            argv = call["argv"]
            for setting in ("core.hooksPath=/dev/null", "filter.lfs.smudge=", "filter.lfs.process=",
                            "submodule.recurse=false", "core.fsmonitor=false"):
                self.assertIn(setting, argv)
            self.assertTrue(argv[argv.index("--git-dir") + 1].startswith(str(self.repo / ".git/modules")))
            self.assertEqual(argv[-4:-2], ["add", "--detach"])
            self.assertEqual(call["env"]["GIT_LFS_SKIP_SMUDGE"], "1")
        self.assertFalse(any("fetch" in c["argv"] and "--git-dir" in c["argv"] for c in self.calls))
        self.assertFalse(any(c["argv"][:2] == ["git", "submodule"] or "submodule" in c["argv"][1:4]
                             for c in self.calls if c["argv"][0] == "git"))

    def test_r12_a_materialised_module_that_differs_at_start_declines_exec_root(self):
        brit = str(self.carry_worktree() / "elohim/brit")
        for name, arrange, why in (
                ("untracked", lambda: self.module_dirty.update({"sophia": "?? planted.js\0"}),
                 "module sophia differs from its pin: ?? planted.js"),
                ("ignored", lambda: self.module_dirty.update({"sophia": "!! node_modules/x.js\0"}),
                 "module sophia differs from its pin: !! node_modules/x.js"),
                ("head", lambda: self.module_heads.update({brit: "9" * 40}),
                 "module elohim/brit is not checked out at its pin")):
            with self.subTest(case=name):
                self.calls.clear()
                self.declined_reset()
                self.module_dirty, self.module_heads = {}, {}
                arrange()
                _code, lines = self.run_watch()
                self.assert_declined("exec-root", lines)
                self.assertIn(why, "\n".join(lines))

    def test_r12_a_module_changed_during_the_gate_records_candidate(self):
        def untracked(_trusted, _worktree):
            self.module_dirty["sophia"] = "?? dropped.js\0"

        def ignored(_trusted, _worktree):
            self.module_dirty["elohim/brit"] = "!! target/x\0"

        def head(_trusted, worktree):
            self.module_heads[str(worktree / "elohim/brit")] = "9" * 40

        def link(_trusted, worktree):
            (worktree / "sophia/.git").write_text("gitdir: /elsewhere\n")

        for during, why in ((untracked, "module sophia differs from its pin: ?? dropped.js"),
                            (ignored, "module elohim/brit differs from its pin: !! target/x"),
                            (head, "module elohim/brit is not checked out at its pin"),
                            (link, "module sophia module link differs")):
            with self.subTest(during=during.__name__):
                self.calls.clear()
                self.declined_reset()
                self.module_dirty, self.module_heads = {}, {}
                self.during_gate = during
                _code, lines = self.run_watch()
                self.assertEqual(self.machinery(), ("candidate", None), lines)
                self.assertIn(f"execution-root end check: candidate checkout: {why}", "\n".join(lines))

    # ---------------------------------------------------------------- decision 4, W1, W7

    def test_decision4_a_gate_that_never_started_releases_everything_and_records_nothing(self):
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        self.gate_never_starts = "gate-live open failed: exit 1"
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual((self.records(), self.declined()), ([], []))
        [release] = self.epr_calls("flow", "intend", "--release-carry")
        self.assertEqual(release["argv"][1:], W["_granted_release_argv"](self.commitment, GRANT, str(self.repo)))
        self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])
        self.assertFalse(self.carry_worktree().exists())
        self.assertEqual(sorted(self.module_removes), sorted(self.module_adds))
        self.assertEqual(len([line for line in lines if "gate never started: gate-live open failed" in line]), 1)
        self.assertFalse(any("retained" in line for line in lines), lines)
        self.assertFalse(trusted.exists())

    def test_decision4_a_started_gate_that_does_not_settle_retains_its_assets_and_e(self):
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        self.gate_settled = False
        code, lines = self.run_watch()
        self.assertEqual(code, 0)
        self.assertEqual((self.records(), self.declined(), self.epr_calls("flow", "intend", "--release-carry")),
                         ([], [], []))
        self.assertEqual([seat[1] for seat in self.seats()], ["claim"], "the seat is not released")
        self.assertTrue(self.carry_worktree().exists())
        self.assertEqual(self.module_removes, [])
        # W7 (b): the trusted E checkout the retained gate uses stays too.
        self.assertTrue(trusted.exists())
        self.assertTrue(any("trusted checkout retained" in line for line in lines), lines)

    def test_run_carried_gate_starts_nothing_when_the_launch_check_refuses_or_popen_fails(self):
        run_log = self.root / "carried.jsonl"
        calls = []

        def runner(argv, timeout=60, cwd=None, env=None):
            calls.append(argv)
            if argv[2] == "open":
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            if argv[2] == "close":
                with run_log.open("a") as f:
                    f.write(json.dumps({"kind": "run-close", "outcome": argv[-1]}) + "\n")
                return 0, "", ""
            raise AssertionError(argv)

        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner, launch_check=lambda: "the claim lapsed")
            popen.assert_not_called()
        self.assertIn("the claim lapsed", str(refused.exception))
        self.assertEqual(calls[-1][-2:], ["--outcome", "interrupted"])
        calls.clear()
        with mock.patch.object(subprocess, "Popen", side_effect=FileNotFoundError(2, "No such file", "just")):
            with self.assertRaises(W["GateNeverStarted"]):
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner)
        self.assertEqual(calls[-1][-2:], ["--outcome", "interrupted"])
        # W1: a deadline already passed starts nothing either (it was read only after Popen).
        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as late:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, 0.0,
                                      lambda: None, runner=runner)
            popen.assert_not_called()
        self.assertIn("carry deadline reached before launch", str(late.exception))

    def test_w1_the_launch_boundary_is_read_again_immediately_before_the_gate(self):
        candidate = self.carry_worktree().name
        lapse = lambda: setattr(self, "verify", [self.verified()] * 3 + [  # noqa: E731
            self.refused("grant has not expired")])
        cases = {
            "claim too short": (lambda: self.install_seconds.update({candidate: 550}),
                                "the claim has less than the gate's p90 left"),
            "claim released in the native record": (
                lambda: self.on_install.update({candidate: lambda: setattr(self, "claim_lost", True)}),
                "this device holds no live claim on the miss"),
            # The order: the seat before the claim before the grant, so nothing read ages.
            "seat gone and grant lapsed": (
                lambda: (lapse(), self.on_install.update({candidate: self.own_seats.clear})),
                "the cargo seat is no longer held by this watcher"),
            "claim gone and grant lapsed": (
                lambda: (lapse(), self.on_install.update(
                    {candidate: lambda: setattr(self, "claim_lost", True)})),
                "this device holds no live claim on the miss"),
            "seat gone (an empty holder list)": (
                lambda: self.on_install.update({candidate: self.own_seats.clear}),
                "the cargo seat is no longer held by this watcher"),
            "deadline passed": (lambda: (self.install_seconds.update({candidate: 310}),
                                         setattr(self, "seat_ttl_none", True)),
                                "carry deadline reached before launch"),
        }
        for name, (arrange, why) in cases.items():
            with self.subTest(case=name):
                self.calls.clear()
                self.declined_reset()
                self.verify = [self.verified()]
                self.install_seconds, self.on_install, self.seat_ttl_none = {}, {}, False
                self.launch_refusals, self.claim_lost = [], False
                arrange()
                _code, lines = self.run_watch(carry_deadline_s=300 if name == "deadline passed" else None)
                self.assertEqual(self.launch_refusals, [why], lines)
                self.assertEqual((self.records(), self.declined()), ([], []))
                self.assertEqual(len(self.epr_calls("flow", "intend", "--release-carry")), 1)
                self.assertTrue(any(f"gate never started: {why}" in line for line in lines), lines)

    def test_w1_a_grant_lapsed_at_launch_declines_expired_and_releases_the_claim(self):
        self.verify = [self.verified()] * 3 + [self.refused("grant has not expired")]
        _code, lines = self.run_watch()
        self.assertEqual(self.launch_refusals, ["grant not verified at launch (expired)"], lines)
        self.assertEqual((self.records(), self.declined()), ([], ["expired"]))
        intends = self.epr_calls("flow", "intend")
        # The decline is the record and ends the same-grant claim in its own batch; the release
        # that follows answers "already released", which counts as released (H2).
        self.assertEqual(["--declined" in c["argv"] for c in intends[1:]], [True, False])
        self.assertIn("--release-carry", intends[-1]["argv"])
        self.assertIsNone(self.live_claim)

    def test_w7_sigterm_under_the_gate_stops_it_and_settles_the_normal_way(self):
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        self.gate_stop = "signal"
        code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "switch-off")
        self.assertEqual(self.declined(), ["stopped"])
        self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])
        self.assertFalse(self.carry_worktree().exists())
        self.assertFalse(trusted.exists())
        self.assertIs(signal.getsignal(signal.SIGTERM), signal.SIG_DFL, "the handler is restored")

    def test_a_decided_stop_declines_stopped_even_when_the_gate_ends_green_by_itself(self):
        # Ruling 2 (F3 stop-fix review): the unattended path settles a decided stop the same way.
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        for shortcut in ("green", "self-close"):
            with self.subTest(shortcut=shortcut):
                self.calls.clear()
                self.declined_reset()
                self.gate_stop, self.stop_shortcut = "signal", shortcut
                code, lines = self.run_watch()
                self.assertEqual(code, 128 + signal.SIGTERM, lines)
                self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
                [record] = self.records()
                self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "switch-off")
                self.assertEqual(self.declined(), ["stopped"])
                self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])
                self.assertFalse(self.carry_worktree().exists())
                self.assertFalse(trusted.exists())

    def test_w7_sigterm_during_setup_unwinds_through_cleanup_and_declines_stopped(self):
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        self.on_install = {self.carry_worktree().name: lambda: signal.raise_signal(signal.SIGTERM)}
        code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        self.assertEqual((self.gates(), self.records(), self.declined()), ([], [], ["stopped"]))
        self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])
        self.assertFalse(self.carry_worktree().exists())
        self.assertEqual(sorted(self.module_removes), sorted(self.module_adds))
        self.assertFalse(trusted.exists())

    def test_w7_sigint_between_passes_exits_after_removing_the_trusted_checkout(self):
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        self.misses = []
        self.on_sleep = lambda: signal.raise_signal(signal.SIGINT)
        code, lines = self.run_watch(passes=3)
        self.assertEqual(code, 128 + signal.SIGINT, lines)
        self.assertEqual(len([line for line in lines if " pass E=" in line]), 1)
        self.assertFalse(trusted.exists())

    # ---------------------------------------------------------------- W3: the served checkout

    def test_w3_a_served_file_that_differs_from_e_idles_the_pass_before_anything_runs(self):
        served = dict(zip((role for role, _ in W["SERVED_PATHS"]),
                          (os.path.realpath(W["__file__"]), os.path.realpath(W["berth_bin"]()),
                           os.path.realpath(self.policy))))
        for role, rel in W["SERVED_PATHS"]:
            with self.subTest(served=role):
                self.calls.clear()
                self.trees[self.exec_root] = self.base_tree()
                self.trees[self.exec_root][rel] = self.blob("E's other bytes\n")
                code, lines = self.run_watch()
                self.assertEqual(code, 0)
                self.assertIn(f"served checkout differs from exec root: {served[role]}; cure: update the "
                              f"served checkout", "\n".join(lines))
                # No berth code runs before the comparison (S2 moved to P2), nor anything after it.
                self.assertEqual([c for c in self.calls if c["argv"][0] == W["berth_bin"]()], [])
                self.assertEqual([c for c in self.calls if c["argv"][:4] == [str(self.head), "flow", "carry", "verify-grant"]
                                  or c["argv"][:2] == [str(self.head), "peer"]
                                  or ("worktree" in c["argv"] and "add" in c["argv"])], [])
                self.assertEqual((self.granted_claims(), self.declined()), ([], []))
        # Equal again: the pass line carries the three blob IDs.
        self.trees[self.exec_root] = self.base_tree()
        _code, lines = self.run_watch()
        ids = [self.trees[self.exec_root][rel][2] for _, rel in W["SERVED_PATHS"]]
        self.assertTrue(any(f"served watcher={ids[0]} berth={ids[1]} imports=" in line
                            and f" policy={ids[2]}" in line for line in lines), lines)

    def test_w3_an_unresolved_enrolled_policy_idles_before_claiming(self):
        runner = self.runner
        probe = self.repo / "berth-with-unreadable-enrollment.py"
        probe.write_text(f"POLICY_FILE = {str(self.policy)!r}\n"
                         "POLICY_ERROR = 'enrolled policy differs from its committed bytes'\n")

        def refuse_policy(argv, **kwargs):
            if argv[-1] == W["BERTH_POLICY_PROBE_LABEL"]:
                # Test the watcher program, not a canned subprocess error. A probe ignoring
                # POLICY_ERROR sees the otherwise admissible checkout policy and walks past W3.
                return W["run_command"]([*argv[:-2], str(probe), argv[-1]], **kwargs)
            return runner(argv, **kwargs)

        self.runner = refuse_policy
        code, lines = self.run_watch()
        self.assertEqual(code, 0)
        self.assertIn("berth's policy file unresolved: enrolled policy differs from its committed bytes",
                      "\n".join(lines))
        self.assertEqual((self.granted_claims(), self.declined()), ([], []))

    # ---------------------------------------------------------------- re-review round: W6/R12, W3, W7, d4

    def candidate_calls(self, *, pnpm=False):
        name = self.carry_worktree().name
        return [c for c in self.calls
                if (pnpm and c["argv"][0].endswith("/pnpm") and Path(c["cwd"]).name == name)
                or (not pnpm and "worktree" in c["argv"] and "add" in c["argv"]
                    and "--git-dir" not in c["argv"] and Path(c["argv"][-2]).name == name)]

    def test_w6_a_candidate_that_changes_a_gitattributes_declines_before_its_worktree_exists(self):
        for name, path in (("added at the root", ".gitattributes"), ("added below", "app/web/.gitattributes")):
            with self.subTest(change=name):
                self.calls.clear()
                self.declined_reset()
                self.trees[self.commit] = dict(self.trees[self.exec_root])
                self.trees[self.commit][path] = self.blob("* filter=planted\n")
                _code, lines = self.run_watch()
                self.assert_declined("exec-root", lines)
                self.assertIn(f"{path} differs from the execution root", "\n".join(lines))
                self.assertEqual(self.candidate_calls(), [])
                self.assertEqual(self.candidate_calls(pnpm=True), [])
        # E's own attributes, unchanged by the candidate, are no reason to decline.
        self.calls.clear()
        self.declined_reset()
        self.trees[self.exec_root][".gitattributes"] = self.blob("*.png binary\n")
        self.trees[self.commit] = dict(self.trees[self.exec_root])
        _code, lines = self.run_watch()
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)

    def test_w6_an_install_input_not_its_blob_on_disk_declines_before_pnpm_runs(self):
        name = self.carry_worktree().name

        def rewrite(target):
            (target / ".npmrc").write_text("registry=https://planted.invalid/\n")

        def executable(target):
            (target / "package.json").chmod(0o755)

        def linked(target):
            (target / "app/web/package.json").unlink()
            (target / "app/web/package.json").symlink_to(target / "package.json")

        for change, path in ((rewrite, ".npmrc"), (executable, "package.json"),
                             (linked, "app/web/package.json")):
            with self.subTest(change=change.__name__):
                self.calls.clear()
                self.declined_reset()
                self.on_checkout = lambda target, change=change: change(target) if target.name == name else None
                _code, lines = self.run_watch()
                self.assert_declined("exec-root", lines)
                self.assertIn(f"install input on disk is not the commit's blob: {path}", "\n".join(lines))
                self.assertEqual(self.candidate_calls(pnpm=True), [])
        # The trusted checkout the same way: its install never runs, and the pass declines at R8.
        self.calls.clear()
        self.declined_reset()
        trusted = W["EXEC_ROOT_WORKTREE"]
        self.on_checkout = lambda target: rewrite(target) if target.name == trusted else None
        _code, lines = self.run_watch()
        self.assertIn("install-refused: install input on disk is not E's blob: .npmrc", "\n".join(lines))
        self.assertEqual([c for c in self.calls if c["argv"][0].endswith("/pnpm")], [])
        self.assert_declined("exec-root", lines)

    def test_r12_a_candidate_that_moves_an_attested_pin_declines_before_any_module_checkout(self):
        self.trees[self.commit]["sophia"] = ("160000", "commit", "3" * 40)
        _code, lines = self.run_watch()
        self.assert_declined("governance", lines)
        self.assertIn("sophia: the candidate moves the attested pin from E's 222222222222 to 333333333333",
                      "\n".join(lines))
        self.assertEqual(self.module_adds, [])

    def test_r12_a_taken_registration_name_declines_and_an_interrupted_add_leaves_no_registration(self):
        taken = self.repo / ".git/modules/sophia/worktrees/sophia"
        taken.mkdir(parents=True)
        _code, lines = self.run_watch()
        self.assert_declined("exec-root", lines)
        self.assertIn(f"sophia: registration {taken} already exists in the module store", "\n".join(lines))
        self.assertTrue(taken.exists(), "a registration this carrier did not make is not removed")
        self.assertEqual(sorted(self.module_removes), sorted(self.module_adds))
        # An add interrupted after Git wrote the registration and before the work tree's link.
        taken.rmdir()
        self.calls.clear()
        self.declined_reset()
        holder = self.runner

        def runner(argv, **kw):
            if "--git-dir" in argv and "add" in argv and argv[-2].endswith("/sophia"):
                admin = Path(argv[argv.index("--git-dir") + 1]) / "worktrees" / "sophia"
                admin.mkdir(parents=True)
                (admin / "locked").write_text("initializing\n")
                # As git's add_worktree: `gitdir` is written right after `locked`, before the link.
                (admin / "gitdir").write_text(f"{argv[-2]}/.git\n")
                signal.raise_signal(signal.SIGTERM)
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        self.assertFalse(taken.exists(), "the half-made registration is removed")
        self.assertEqual(self.declined(), ["stopped"])

    def test_r12_every_git_call_the_watcher_makes_forbids_a_lazy_fetch(self):
        with mock.patch.dict(os.environ, {"GIT_NO_LAZY_FETCH": "0"}):
            _code, lines = self.run_watch()
            self.assertEqual(W["_git_read_env"]()["GIT_NO_LAZY_FETCH"], "1")
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)
        git = [c for c in self.calls if c["argv"][0] == "git"]
        self.assertTrue(git)
        self.assertEqual([c["argv"] for c in git if (c["env"] or {}).get("GIT_NO_LAZY_FETCH") != "1"], [])

    def test_w3_berths_import_closure_is_held_to_e_before_any_berth_code_runs(self):
        served = self.root / "served"
        berth = served / "genesis/agentic/bin/berth"
        berth.parent.mkdir(parents=True)
        berth.write_bytes(Path(W["berth_bin"]()).read_bytes())
        berth.chmod(0o755)
        for rel, data in self.berth_imports().items():
            (served / rel).parent.mkdir(parents=True, exist_ok=True)
            (served / rel).write_bytes(data)

        def changed_at_e():
            self.trees[self.exec_root][".claude/scripts/_lib/session.py"] = self.blob("# E's session\n")
            return served / ".claude/scripts/_lib/session.py"

        def shadow():
            (served / ".claude/hooks/json.py").write_text("raise SystemExit('planted')\n")
            return served / ".claude/hooks/json.py"

        def package():
            (served / ".claude/scripts/yaml").mkdir()
            (served / ".claude/scripts/yaml/__init__.py").write_text("")
            return served / ".claude/scripts/yaml/__init__.py"

        def removed():
            (served / ".claude/scripts/_lib/deadline.py").unlink()
            return served / ".claude/scripts/_lib/deadline.py"

        deadline = (served / ".claude/scripts/_lib/deadline.py").read_bytes()
        # S0 scrubs BERTH_BIN, so the served berth is named the way the watcher resolves it.
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"berth_bin": lambda: str(berth)}):
            for arrange in (changed_at_e, shadow, package, removed):
                with self.subTest(change=arrange.__name__):
                    self.calls.clear()
                    self.trees[self.exec_root] = self.base_tree()
                    path = arrange()
                    code, lines = self.run_watch()
                    self.assertEqual(code, 0)
                    self.assertIn(f"served checkout differs from exec root: {path}; cure:", "\n".join(lines))
                    self.assertEqual([c for c in self.calls if c["argv"][-1] == W["BERTH_POLICY_PROBE_LABEL"]
                                      or c["argv"][0] == str(berth)], [])
                    for planted in (served / ".claude/hooks/json.py", served / ".claude/scripts/yaml"):
                        if planted.is_dir():
                            shutil.rmtree(planted)
                        elif planted.exists():
                            planted.unlink()
                    (served / ".claude/scripts/_lib/deadline.py").write_bytes(deadline)
            # What Python cannot import from those roots is no difference.
            (served / ".claude/hooks/notes.txt").write_text("a note\n")
            (served / ".claude/scripts/_lib/__pycache__").mkdir(exist_ok=True)
            (served / ".claude/scripts/_lib/__pycache__/session.cpython-312.pyc").write_bytes(b"\0")
            self.calls.clear()
            self.trees[self.exec_root] = self.base_tree()
            _code, lines = self.run_watch()
        self.assertTrue(any(" pass E=" in line and " imports=" in line for line in lines), lines)

    def test_w7_a_signal_while_the_claim_is_written_releases_the_claim(self):
        holder = self.runner

        def runner(argv, **kw):
            result = holder(argv, **kw)
            if argv[:3] == [str(self.head), "flow", "intend"] and "--valid-for" in argv:
                signal.raise_signal(signal.SIGTERM)
            return result
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        self.assertEqual(len(self.granted_claims()), 1)
        self.assertEqual(self.declined(), ["stopped"])
        self.assertEqual(len(self.releases()), 1)
        self.assertIsNone(self.live_claim)
        self.assertEqual((self.seats(), self.gates(), self.records()), ([], [], []))

    def test_w7_a_signal_while_the_seat_is_claimed_releases_the_seat_and_the_claim(self):
        holder = self.runner

        def runner(argv, **kw):
            result = holder(argv, **kw)
            if argv[1:3] == ["claim", "cargo"] and "--grant" in argv:
                signal.raise_signal(signal.SIGTERM)
            return result
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        self.assertEqual([seat[1] for seat in self.seats()], ["claim", "release"])
        self.assertEqual(self.own_seats, [])
        self.assertEqual(self.declined(), ["stopped"])
        self.assertEqual(len(self.releases()), 1)
        self.assertEqual((self.gates(), self.records()), ([], []))

    def test_w7_a_killed_child_leaves_no_descendant_behind(self):
        marker = self.root / "descendant.pid"
        with self.assertRaises(subprocess.TimeoutExpired):
            W["run_command_grouped"](["sh", "-c", f"sleep 30 & echo $! > {marker}; wait"], timeout=1)
        pid = int(marker.read_text())

        def alive():
            try:
                with open(f"/proc/{pid}/stat") as f:
                    return f.read().split(") ", 1)[1][:1] not in ("Z", "X")
            except FileNotFoundError:
                return False
        import time as clock
        end = clock.monotonic() + 3
        while alive() and clock.monotonic() < end:
            clock.sleep(0.05)
        if alive():
            os.kill(pid, signal.SIGKILL)
            self.fail("the killed child's descendant outlived it")

    def test_decision4_an_open_that_raises_or_a_capture_failure_never_starts_the_gate(self):
        run_log = self.root / "carried.jsonl"
        closed = []

        def raising(error):
            def runner(argv, timeout=60, cwd=None, env=None):
                raise error
            return runner

        for error in (subprocess.TimeoutExpired(["node"], 30), OSError(24, "Too many open files")):
            with self.subTest(error=type(error).__name__), mock.patch.object(subprocess, "Popen") as popen:
                with self.assertRaises(W["GateNeverStarted"]):
                    W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                          lambda: None, runner=raising(error))
                popen.assert_not_called()

        def runner(argv, timeout=60, cwd=None, env=None):
            if argv[2] == "open":
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            closed.append(argv[-1])
            with run_log.open("a") as f:
                f.write(json.dumps({"kind": "run-close", "outcome": argv[-1]}) + "\n")
            return 0, "", ""

        with mock.patch.object(subprocess, "Popen") as popen, \
                mock.patch.object(W["tempfile"], "TemporaryFile", side_effect=OSError(28, "No space left")):
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner)
            popen.assert_not_called()
        self.assertIn("gate output capture failed", str(refused.exception))
        self.assertEqual(closed, ["interrupted"])

        def broken_check():
            raise RuntimeError("intents feed unreadable")
        closed.clear()
        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner, launch_check=broken_check)
            popen.assert_not_called()
        self.assertIn("launch check failed: RuntimeError: intents feed unreadable", str(refused.exception))
        self.assertEqual(closed, ["interrupted"])

    def test_h1_decision4_any_exception_before_the_process_exists_never_starts_the_gate(self):
        run_log = self.root / "carried.jsonl"
        closed = []

        def runner(argv, timeout=60, cwd=None, env=None):
            if argv[2] == "open":
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            closed.append(argv[-1])
            with run_log.open("a") as f:
                f.write(json.dumps({"kind": "run-close", "outcome": argv[-1]}) + "\n")
            return 0, "", ""

        def typed_check():
            raise TypeError("'<' not supported between instances of 'NoneType' and 'float'")
        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner, launch_check=typed_check)
            popen.assert_not_called()
        self.assertIn("launch check failed: TypeError: '<' not supported", str(refused.exception))
        self.assertEqual(closed, ["interrupted"])
        closed.clear()
        with mock.patch.object(subprocess, "Popen", side_effect=ValueError("embedded null byte")):
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner)
        self.assertIn("gate process did not start: ValueError: embedded null byte", str(refused.exception))
        self.assertEqual(closed, ["interrupted"])
        closed.clear()
        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", None, float("inf"),
                                      lambda: None, runner=runner)
            popen.assert_not_called()
        self.assertIn("gate environment unusable: TypeError", str(refused.exception))
        self.assertEqual(closed, ["interrupted"])

    # ---------------------------------------------------------------- third review: closure round

    def receipts_dir(self):
        return Path(os.path.dirname(str(self.stasis)), W["CARRY_RECEIPTS"])

    def registration(self, name):
        """The superproject registration `git worktree add` makes for a worktree named `name`."""
        return Path(os.path.realpath(self.repo / ".git")) / "worktrees" / name

    def test_h5_start_removes_only_its_own_unretained_leftovers_and_git_prunable_registrations(self):
        for store in ("sophia", "elohim/brit"):
            (self.repo / ".git/modules" / store / "HEAD").write_text("ref: refs/heads/main\n")
        worktrees = self.repo / ".worktrees"

        def leftover(name, module, store, receipt=None):
            tree = worktrees / name
            (tree / module).mkdir(parents=True)
            (tree / "package.json").write_text("{}\n")
            registration = self.registration(name)
            registration.mkdir(parents=True)
            (registration / "gitdir").write_text(f"{tree}/.git\n")
            (tree / ".git").write_text(f"gitdir: {registration}\n")
            admin = self.repo / ".git/modules" / store / "worktrees" / module
            admin.mkdir(parents=True)
            (admin / "gitdir").write_text(f"{tree / module}/.git\n")
            (tree / module / ".git").write_text(f"gitdir: {admin}\n")
            if receipt is not None:
                self.receipts_dir().mkdir(parents=True, exist_ok=True)
                (self.receipts_dir() / f"{name}.json").write_text(json.dumps(dict(
                    {"watcher": W["RECEIPT_WATCHER"], "run": "earlier-run", "pid": 1, "grant": GRANT,
                     "worktree": str(tree), "registration": str(registration), "created": True,
                     "modules": [str(admin)]}, **receipt)))
            return tree, admin

        ours, our_admin = leftover("carry-aaaaaaaaaaaa-eprfs", "sophia", "sophia", {"retained": False})
        developer, developer_admin = leftover("carry-bbbbbbbbbbbb-eprfs", "brit", "elohim/brit")
        # A receipt this watcher did not write names nothing it may remove, even one that records a
        # created worktree whose .git names the recorded registration (leftover() made both).
        (self.receipts_dir() / "carry-bbbbbbbbbbbb-eprfs.json").write_text(json.dumps(
            {"watcher": "another tool", "run": "x", "worktree": str(developer),
             "registration": str(self.registration("carry-bbbbbbbbbbbb-eprfs")), "created": True,
             "modules": [str(developer_admin)], "retained": False}))
        kept, kept_admin = leftover("carry-cccccccccccc-eprfs", "extra", "sophia", {"retained": True})
        gone = self.repo / ".git/modules/elohim/brit/worktrees/gone"
        gone.mkdir(parents=True)
        (gone / "gitdir").write_text(f"{self.root}/nowhere/gone/.git\n")
        locked = self.repo / ".git/modules/sophia/worktrees/held"
        locked.mkdir(parents=True)
        (locked / "gitdir").write_text(f"{self.root}/nowhere/held/.git\n")
        (locked / "locked").write_text("initializing\n")
        self.misses = []

        def no_scan(*_args):
            raise AssertionError("the start-up prune selects by no process scan")
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_carry_paths_in_use": no_scan}):
            _code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertFalse(ours.exists(), lines)
        self.assertFalse(our_admin.exists(), lines)
        self.assertFalse(self.registration("carry-aaaaaaaaaaaa-eprfs").exists(), lines)
        self.assertFalse((self.receipts_dir() / "carry-aaaaaaaaaaaa-eprfs.json").exists())
        self.assertIn(f"leftover carry worktree {ours} of run earlier-run removed", text)
        # A developer's carry-* worktree, without a receipt, and its live registration are untouched.
        self.assertTrue((developer / "package.json").exists())
        self.assertTrue(developer_admin.exists())
        self.assertTrue((self.receipts_dir() / "carry-bbbbbbbbbbbb-eprfs.json").exists(), "not this watcher's")
        # A retained run keeps its worktree, registration and receipt.
        self.assertTrue(kept.exists() and kept_admin.exists())
        self.assertTrue((self.receipts_dir() / "carry-cccccccccccc-eprfs.json").exists())
        self.assertIn(f"carry worktree {kept} of run earlier-run is retained; kept", text)
        # Git's prunable condition, whatever the name: the target is gone and it is not locked.
        self.assertFalse(gone.exists())
        self.assertIn(f"module registration whose work tree no longer exists pruned: {gone}", text)
        self.assertTrue(locked.exists())

    def test_h5_a_receipt_names_the_run_before_each_creation_and_goes_once_cleanup_is_done(self):
        name = self.carry_worktree().name
        seen = {}

        def at_checkout(target):
            if target.name == name:
                seen["checkout"] = json.loads((self.receipts_dir() / f"{name}.json").read_text())
        self.on_checkout = at_checkout
        self.during_gate = lambda _trusted, _worktree: seen.setdefault(
            "gate", json.loads((self.receipts_dir() / f"{name}.json").read_text()))
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.machinery(), ("exec-root", self.exec_root), lines)
        at_checkout_body = seen["checkout"]
        self.assertEqual((at_checkout_body["watcher"], at_checkout_body["worktree"], at_checkout_body["retained"],
                          at_checkout_body["modules"], at_checkout_body["created"],
                          at_checkout_body["registration"]),
                         (W["RECEIPT_WATCHER"], str(self.carry_worktree()), False, [], False,
                          str(self.registration(name))))
        self.assertTrue(seen["gate"]["created"], "the add returned success before the gate")
        self.assertTrue(at_checkout_body["run"])
        self.assertTrue(seen["gate"]["retained"], "a gate may use the worktree: the run retains it")
        self.assertEqual(len(seen["gate"]["modules"]), len(self.module_adds))
        self.assertEqual(seen["gate"]["run"], at_checkout_body["run"])
        self.assertFalse((self.receipts_dir() / f"{name}.json").exists(), "cleanup removed it all")

    def test_h5_a_carry_worktree_path_that_already_exists_is_declined_and_left(self):
        self.carry_worktree().mkdir(parents=True)
        (self.carry_worktree() / "notes.txt").write_text("a developer's\n")
        _code, lines = self.run_watch()
        self.assert_declined("exec-root", lines)
        self.assertIn(f"carry worktree {self.carry_worktree()} already exists", "\n".join(lines))
        self.assertTrue((self.carry_worktree() / "notes.txt").exists())
        self.assertFalse((self.receipts_dir() / f"{self.carry_worktree().name}.json").exists())

    def release_calls(self):
        return [c["argv"] for c in self.epr_calls("flow", "intend") if "--release-carry" in c["argv"]]

    def test_h2_a_failed_release_is_retried_once_and_the_obligation_kept_until_it_succeeds(self):
        self.capacity["pool"] = "hard"
        self.release_failures = 1
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assert_declined("capacity", lines)
        releases = self.release_calls()
        self.assertEqual(len(releases), 2, lines)
        self.assertEqual({r[r.index("--release-carry") + 1] for r in releases}, {self.commitment})
        self.assertNotIn("lapses on its own", "\n".join(lines))

    def test_h2_a_release_that_fails_twice_says_until_when_the_claim_stays_and_exits_non_zero(self):
        self.capacity["pool"] = "hard"
        self.release_failures = 2
        code, lines = self.run_watch(passes=3)
        self.assertEqual(code, 1, lines)
        until = int(self.now) + int(self.granted_claims()[0]["argv"][
            self.granted_claims()[0]["argv"].index("--valid-for") + 1])
        self.assertIn(f"claim {self.commitment} stays live until {W['rfc3339'](until)}; it lapses on its own "
                      f"(granted claim release failed twice: release refused)", "\n".join(lines))
        self.assertEqual(len(self.release_calls()), 2)
        self.assertEqual(len([line for line in lines if " pass E=" in line]), 1, "the watcher stops")

    def test_h2_the_obligation_is_cleared_only_by_a_confirmed_release(self):
        replies = [(7, "", "release refused"), (None, None, None)]
        said = []

        def epr(argv, timeout=60):
            reply = replies.pop(0)
            if reply[0] is None:
                raise subprocess.TimeoutExpired(argv, timeout)
            return reply
        stub = SimpleNamespace(grant=GRANT, repo=str(self.repo), store=str(self.repo), unreleased=False, say=said.append, epr=epr)
        stub.claim_may_stay = lambda *a, **k: W["CarryWatch"].claim_may_stay(stub, *a, **k)
        state = {"claim": self.commitment, "until": int(self.now) + 600}
        self.assertFalse(W["CarryWatch"].release_claim(stub, self.miss(), state))
        self.assertEqual(state["claim"], self.commitment, "a failed release leaves the obligation owed")
        self.assertTrue(stub.unreleased)
        self.assertIn("it lapses on its own", said[-1])
        replies.append((0, "{}", ""))
        self.assertTrue(W["CarryWatch"].release_claim(stub, self.miss(), state))
        self.assertIsNone(state["claim"], "a confirmed release discharges it")

    def test_h2_the_native_answer_already_released_counts_as_released(self):
        # The decline ends the claim natively; the release then answers RELEASE_ENDED.
        self.capacity["pool"] = "hard"
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(len(self.release_calls()), 1, lines)
        self.assertNotIn("release failed", "\n".join(lines))

    def claim_call_raising(self, persist, after=None):
        holder = self.runner

        def runner(argv, **kw):
            if (str(argv[0]) == str(self.head) and "--valid-for" in [str(a) for a in argv]
                    and not runner.raised):
                runner.raised = True
                if persist:
                    holder(argv, **kw)
                if after:
                    after()
                raise subprocess.TimeoutExpired([str(a) for a in argv], kw.get("timeout", 60))
            return holder(argv, **kw)
        runner.raised = False
        self.runner = runner

    def test_h7_a_claim_call_that_times_out_after_persisting_is_found_and_released(self):
        self.claim_call_raising(persist=True)
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        text = "\n".join(lines)
        self.assertIn("granted claim unconfirmed", text)
        self.assertIn(f"claim {self.commitment} found in the native record; released below", text)
        self.assertEqual([r[r.index("--release-carry") + 1] for r in self.release_calls()], [self.commitment])
        self.assertIsNone(self.live_claim)
        self.assertEqual(self.gates(), [])

    def test_h7_a_claim_call_that_raises_with_the_record_unreadable_says_the_claim_may_stay(self):
        self.claim_call_raising(persist=True, after=lambda: setattr(self, "intents_fail", 1))
        code, lines = self.run_watch()
        self.assertEqual(code, 1, lines)
        self.assertIn("claim (commitment unknown) may stay live until", "\n".join(lines))
        self.assertIn("it lapses on its own", "\n".join(lines))

    def test_h7_a_claim_call_that_raises_before_persisting_releases_nothing(self):
        self.claim_call_raising(persist=False)
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertIn("no claim of this device is listed on the miss; none was made", "\n".join(lines))
        self.assertEqual(self.release_calls(), [])

    def test_h7_a_signal_as_the_claim_answer_is_assigned_still_leaves_the_release_owed(self):
        real = W["_claim_receipt"]

        def receipt(out):
            signal.raise_signal(signal.SIGTERM)
            return real(out)
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_claim_receipt": receipt}):
            code, lines = self.run_watch()
        self.assertEqual(code, 128 + signal.SIGTERM, lines)
        self.assertEqual(self.declined(), ["stopped"])
        self.assertEqual([r[r.index("--release-carry") + 1] for r in self.release_calls()], [self.commitment])

    def test_h3_the_launch_reread_requires_the_until_this_watchers_claim_returned(self):
        name = self.carry_worktree().name

        def replaced(target):
            if target.name == name:
                event, row, until = self.live_claim
                self.live_claim = (event, dict(row, until=iso(until + 60)), until + 60)
        self.on_checkout = replaced
        _code, lines = self.run_watch()
        self.assertEqual(len(self.launch_refusals), 1, lines)
        self.assertIn("this device's live claim on the miss is not the one this watcher made",
                      self.launch_refusals[0])
        self.assertEqual(self.gates(), [])
        self.assertEqual(len(self.release_calls()), 1)

    def test_h4_an_install_input_held_as_a_symlink_declines_in_either_checkout(self):
        # The disk check itself: a link whose target text is the commit's blob passed before.
        checkout = self.root / "linked-checkout"
        checkout.mkdir()
        (checkout / ".npmrc").symlink_to("package.json")
        rows = {".npmrc": ("120000", "blob", W["_git_blob_id"](b"package.json", 40))}
        self.assertEqual(W["install_inputs_on_disk_difference"](str(checkout), rows, set(), []),
                         ".npmrc (a symlink: no install input is read through a link)")
        # The trusted checkout (E holds the link; the candidate equals E): no pnpm runs anywhere.
        link = ("120000", "blob", self.blob("package.json")[2])
        self.trees[self.exec_root][".npmrc"] = link
        self.trees[self.commit][".npmrc"] = link
        _code, lines = self.run_watch()
        self.assert_declined("exec-root", lines)
        self.assertIn("install input on disk is not E's blob: .npmrc (a symlink: no install input is read "
                      "through a link)", "\n".join(lines))
        self.assertEqual([c for c in self.calls if c["argv"][0].endswith("/pnpm")], [])
        # The candidate's: a link where the commit holds a file is named the same way.
        self.trees[self.exec_root] = self.base_tree()
        self.trees[self.commit] = dict(self.trees[self.exec_root])
        self.calls.clear()
        self.declined_reset()
        name = self.carry_worktree().name

        def linked(target):
            if target.name == name:
                (target / ".npmrc").unlink()
                (target / ".npmrc").symlink_to("package.json")
        self.on_checkout = linked
        _code, lines = self.run_watch()
        self.assert_declined("exec-root", lines)
        self.assertIn("candidate checkout: install input on disk is not the commit's blob: .npmrc (a symlink",
                      "\n".join(lines))
        self.assertEqual(self.candidate_calls(pnpm=True), [])

    def test_h6_a_prefix_left_non_empty_by_the_gate_fails_the_end_check_and_records_candidate(self):
        # What exists today (review of 2154bfba76, finding 2): the failed end check does not undo the
        # gate's own recorded verdict; it records the carrier's machinery as candidate, which carry
        # admission refuses when it enforces (GATE_CARRY_ADMIT is shadow by default).
        real_gate = self.gate

        def gate(trusted, worktree, commit, project, env, deadline, stop_reason, runner=None, launch_check=None):
            Path(env["PYTHONPYCACHEPREFIX"], "planted.cpython-312.pyc").write_bytes(b"\0")
            return real_gate(trusted, worktree, commit, project, env, deadline, stop_reason, runner=runner,
                             launch_check=launch_check)
        self.gate = gate
        _code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertIn("is no longer the empty directory the start check accepted", text)
        self.assertNotIn("execution-root end check passed", text)
        self.assertEqual(self.machinery(), ("candidate", None))

    def test_h6_python_children_get_a_private_empty_bytecode_prefix_removed_after_the_run(self):
        holder = self.runner
        prefixes = []

        def runner(argv, timeout=60, cwd=None, env=None):
            prefix = (env or {}).get("PYTHONPYCACHEPREFIX")
            if prefix:
                prefixes.append((prefix, os.path.isdir(prefix) and not os.listdir(prefix)))
            self.assertEqual((env or {}).get("PYTHONDONTWRITEBYTECODE"), "1", argv)
            return holder(argv, timeout=timeout, cwd=cwd, env=env)
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertTrue(prefixes)
        self.assertEqual({prefix for prefix, _ in prefixes}, {prefixes[0][0]}, "one prefix per run")
        self.assertTrue(all(empty for _, empty in prefixes), "it exists and is empty while children run")
        self.assertFalse(os.path.exists(prefixes[0][0]), "removed when the run ends")
        [gate] = self.gates()
        self.assertEqual(gate["env"]["PYTHONPYCACHEPREFIX"], prefixes[0][0])


    # ---------------------------------------------------------------- closure review of the closure round

    def test_a_the_no_verdict_branch_leaves_the_release_to_cleanup_alone(self):
        # Two failed releases are the whole obligation: two attempts, then the lapse line, never
        # four, and nothing says "claim released" between them.
        self.gate_verdict = False
        self.release_failures = 2
        code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertEqual(code, 1, lines)
        self.assertEqual(len(self.release_calls()), 2, lines)
        self.assertNotIn("claim released", text)
        self.assertIn("declined exec-root: no usable stage (absent); exit 0 publishes nothing", text)
        self.assertIn(f"claim {self.commitment} stays live until", text)

    def test_b_a_receipt_delete_that_raises_still_releases_the_claim_and_the_seat(self):
        self.gate_never_starts = "gate-live open failed: exit 1"
        real_remove = os.remove
        releases_before_receipt = []

        def remove(path, *args, **kwargs):
            if W["CARRY_RECEIPTS"] in str(path) and str(path).endswith(".json"):
                releases_before_receipt.append(len(self.release_calls()))
                raise PermissionError(13, "Permission denied", str(path))
            return real_remove(path, *args, **kwargs)
        with mock.patch.object(os, "remove", remove):
            code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertEqual(code, 1, lines)
        self.assertEqual([r[r.index("--release-carry") + 1] for r in self.release_calls()], [self.commitment])
        self.assertIsNone(self.live_claim)
        self.assertIn("carry receipt cleanup failed: PermissionError", text)
        self.assertEqual(releases_before_receipt, [1], "the claim is released before any disk step")
        self.assertEqual([seat[1] for seat in self.seats()], ["claim", "release"], "the later step still ran")
        self.assertIn("a cleanup step of this pass failed (above); exiting non-zero", text)

    def test_c_only_this_commitments_native_refusal_counts_as_already_released(self):
        other = "bafyreiotherotherotherotherotherotherotherotherotherotherother"
        replies = [(2, "", f"invalid arguments: carry commitment {other} {W['RELEASE_ENDED']}\n"),
                   (2, "", f"error: cannot open /x/carry commitment {W['RELEASE_ENDED']}/y\n"),
                   (1, "", f"carry commitment {self.commitment} {W['RELEASE_ENDED']}\n"),
                   (-9, "", f"carry commitment {self.commitment} {W['RELEASE_ENDED']}\n")]
        said = []
        stub = SimpleNamespace(grant=GRANT, repo=str(self.repo), store=str(self.repo), unreleased=False, say=said.append,
                               epr=lambda argv, timeout=60: replies.pop(0))
        stub.claim_may_stay = lambda *a, **k: W["CarryWatch"].claim_may_stay(stub, *a, **k)
        state = {"claim": self.commitment, "until": int(self.now) + 600}
        for _ in range(2):
            self.assertFalse(W["CarryWatch"].release_claim(stub, self.miss(), state))
            self.assertEqual(state["claim"], self.commitment, "the obligation stays owed")
        self.assertEqual(replies, [])
        replies.append((2, "", f"invalid arguments: carry commitment {self.commitment} {W['RELEASE_ENDED']}\n"))
        self.assertTrue(W["CarryWatch"].release_claim(stub, self.miss(), state))
        self.assertIsNone(state["claim"])

    def test_d_a_claim_process_killed_by_a_signal_after_persisting_is_found_and_released(self):
        holder = self.runner

        def runner(argv, **kw):
            if (str(argv[0]) == str(self.head) and "--valid-for" in [str(a) for a in argv]
                    and not runner.killed):
                runner.killed = True
                holder(argv, **kw)  # the claim is persisted, then the process is killed
                return -9, "", ""
            return holder(argv, **kw)
        runner.killed = False
        self.runner = runner
        code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertEqual(code, 0, lines)
        self.assertIn("granted claim unconfirmed: killed by signal 9", text)
        self.assertIn(f"claim {self.commitment} found in the native record; released below", text)
        self.assertEqual([r[r.index("--release-carry") + 1] for r in self.release_calls()], [self.commitment])
        self.assertIsNone(self.live_claim)
        self.assertEqual(self.gates(), [])

    def test_e_decision4_a_failing_close_inside_the_handlers_cannot_replace_the_conversion(self):
        run_log = self.root / "carried.jsonl"

        def runner(argv, timeout=60, cwd=None, env=None):
            if argv[2] == "open":
                run_log.write_text(json.dumps({"kind": "run-open"}) + "\n")
                return 0, f"{run_log}\n", ""
            return 0, "", ""

        class Unclosable:
            def __enter__(self):
                return self

            def __exit__(self, *_exc):
                raise OSError("capture close failed")
        with mock.patch.object(tempfile, "TemporaryFile", return_value=Unclosable()), \
                mock.patch.object(subprocess, "Popen", side_effect=ValueError("embedded null byte")):
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner)
        self.assertIn("gate process did not start: ValueError: embedded null byte; its capture files did not "
                      "close: OSError: capture close failed", str(refused.exception))

        # The close's own check (a run log line that is no event object) is contained too.
        def unclosed(argv, timeout=60, cwd=None, env=None):
            if argv[2] == "open":
                run_log.write_text("[1]\n")
                return 0, f"{run_log}\n", ""
            return 1, "", "close refused"
        with mock.patch.object(subprocess, "Popen") as popen:
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=unclosed, launch_check=lambda: "seat gone")
            popen.assert_not_called()
        self.assertIn("seat gone; its run log may stay open: AttributeError", str(refused.exception))

        # An exception whose own text raises is still named by its class.
        class Unprintable(Exception):
            def __str__(self):
                raise RuntimeError("no text")
        with mock.patch.object(subprocess, "Popen", side_effect=Unprintable()):
            with self.assertRaises(W["GateNeverStarted"]) as refused:
                W["run_carried_gate"](str(self.root), str(self.root), self.commit, "eprfs", {}, float("inf"),
                                      lambda: None, runner=runner)
        self.assertIn("gate process did not start: Unprintable: (its text is unreadable)", str(refused.exception))

    def test_f1_a_failed_add_leaves_a_destination_another_process_made(self):
        holder = self.runner
        name = self.carry_worktree().name

        def runner(argv, **kw):
            argv = [str(a) for a in argv]
            if argv[0] == "git" and "worktree" in argv and "add" in argv and Path(argv[-2]).name == name:
                Path(argv[-2]).mkdir(parents=True)
                (Path(argv[-2]) / "theirs.txt").write_text("another process's\n")
                return 128, "", "fatal: could not create work tree dir"
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch()
        self.assert_declined("key", lines)
        self.assertEqual(code, 0, "nothing of this run's was created, so no cleanup is attempted or failed")
        self.assertNotIn("cleanup failed", "\n".join(lines))
        self.assertTrue((self.carry_worktree() / "theirs.txt").exists(), lines)
        self.assertFalse((self.receipts_dir() / f"{name}.json").exists(), "nothing of this run's remains")

    def test_f1_a_taken_registration_name_is_declined_before_the_add(self):
        name = self.carry_worktree().name
        self.registration(name).mkdir(parents=True)
        _code, lines = self.run_watch()
        self.assert_declined("exec-root", lines)
        self.assertIn(f"registration {self.registration(name)} already exists", "\n".join(lines))
        self.assertEqual([c for c in self.calls if "worktree" in c["argv"] and "add" in c["argv"]
                          and c["argv"][-2] == str(self.carry_worktree())], [])
        self.assertFalse((self.receipts_dir() / f"{name}.json").exists())

    def receipted(self, name, created=True, gitfile="ours", retained=False, admins=(), registration=None):
        tree = self.repo / ".worktrees" / name
        tree.mkdir(parents=True, exist_ok=True)
        (tree / "package.json").write_text("{}\n")
        registration = registration or self.registration(name)
        if gitfile == "ours":
            (tree / ".git").write_text(f"gitdir: {registration}\n")
        elif gitfile is not None:
            (tree / ".git").write_text(f"gitdir: {gitfile}\n")
        self.receipts_dir().mkdir(parents=True, exist_ok=True)
        (self.receipts_dir() / f"{name}.json").write_text(json.dumps(
            {"watcher": W["RECEIPT_WATCHER"], "run": "earlier-run", "pid": 1, "grant": GRANT,
             "worktree": str(tree), "registration": str(registration), "created": created,
             "modules": [str(admin) for admin in admins], "retained": retained}))
        return tree

    def start_only(self):
        self.misses = []
        _code, lines = self.run_watch()
        return lines, "\n".join(lines)

    def test_f1_a_receipt_without_created_removes_nothing_and_is_itself_deleted(self):
        tree = self.receipted("carry-aaaaaaaaaaaa-eprfs", created=False)
        lines, text = self.start_only()
        self.assertTrue((tree / "package.json").exists(), lines)
        self.assertFalse((self.receipts_dir() / "carry-aaaaaaaaaaaa-eprfs.json").exists())
        self.assertIn(f"carry receipt for {tree} of run earlier-run records no created worktree; the receipt is "
                      f"removed, nothing else", text)

    def test_f2_a_directory_whose_git_link_is_not_the_recorded_registration_is_left(self):
        missing = self.receipted("carry-aaaaaaaaaaaa-eprfs", gitfile=None)
        other = self.receipted("carry-bbbbbbbbbbbb-eprfs", gitfile=str(self.registration("carry-other")))
        # A receipt recording another registration than its add makes, with a .git that agrees.
        foreign = self.receipted("carry-cccccccccccc-eprfs", registration=self.registration("carry-other"))
        lines, text = self.start_only()
        self.assertTrue((foreign / "package.json").exists(), lines)
        self.assertIn(f"the receipt records registration '{self.registration('carry-other')}', not "
                      f"{self.registration('carry-cccccccccccc-eprfs')}; nothing removed", text)
        self.assertTrue((missing / "package.json").exists(), lines)
        self.assertTrue((other / "package.json").exists(), lines)
        self.assertEqual(len([l for l in lines if f"leftover carry worktree {missing} " in l]), 1, lines)
        self.assertIn("its .git is missing or unreadable", text)
        self.assertIn(f"its .git does not name the recorded registration {self.registration('carry-bbbbbbbbbbbb-eprfs')}; "
                      f"left", text)

    def test_g_a_receipt_naming_a_worktree_that_is_not_a_carry_worktree_removes_nothing(self):
        # Its .git names the registration the receipt records, so only the carry-path check stops it.
        tree = self.receipted("dev-landing")
        lines, text = self.start_only()
        self.assertTrue((tree / "package.json").exists(), lines)
        self.assertIn(f"{tree} is not a carry worktree of this repository; nothing removed", text)

    def test_f3_a_symlinked_carry_path_is_refused_and_never_followed(self):
        target = self.repo / ".worktrees" / "carry-eeeeeeeeeeee-eprfs"
        target.mkdir(parents=True)
        (target / "package.json").write_text("a developer's\n")
        alias = self.repo / ".worktrees" / "carry-dddddddddddd-eprfs"
        alias.symlink_to(target)
        # The alias's .git (read through the link) names the recorded registration, so only F3 stops it.
        (target / ".git").write_text(f"gitdir: {self.registration(alias.name)}\n")
        self.receipted(alias.name, gitfile="ours")
        lines, text = self.start_only()
        self.assertTrue((target / "package.json").exists(), lines)
        self.assertTrue(alias.is_symlink())
        self.assertIn("a symlink is on its path below the repository root; nothing is followed or removed", text)

    def test_f4_a_module_registration_is_removed_only_when_it_points_into_the_worktree(self):
        (self.repo / ".git/modules/sophia/HEAD").write_text("ref: refs/heads/main\n")
        registrations = self.repo / ".git/modules/sophia/worktrees"
        name = "carry-aaaaaaaaaaaa-eprfs"
        tree = self.repo / ".worktrees" / name
        inside, unreadable, elsewhere = (registrations / n for n in ("inside", "unreadable", "elsewhere"))
        for admin in (inside, unreadable, elsewhere):
            admin.mkdir(parents=True)
        (inside / "gitdir").write_text(f"{tree}/sophia/.git\n")
        (self.root / "elsewhere").mkdir()
        (self.root / "elsewhere/.git").write_text(f"gitdir: {elsewhere}\n")  # live: Git's rule keeps it
        (elsewhere / "gitdir").write_text(f"{self.root}/elsewhere/.git\n")
        self.receipted(name, admins=(inside, unreadable, elsewhere))
        lines, _text = self.start_only()
        self.assertFalse(inside.exists(), lines)
        self.assertTrue(unreadable.exists(), "unreadable: left to Git's own prunable rule")
        self.assertTrue(elsewhere.exists(), "elsewhere: not this worktree's")
        self.assertFalse(tree.exists(), lines)


    # ---------------------------------------------------------------- G: one guarded removal path

    def test_g_in_pass_cleanup_leaves_and_reports_a_directory_whose_git_names_another_registration(self):
        def relinked(_trusted, worktree):
            (worktree / ".git").write_text(f"gitdir: {self.registration('carry-other')}\n")
        self.during_gate = relinked
        code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertEqual(code, 1, lines)
        self.assertTrue(self.carry_worktree().exists(), lines)
        self.assertIn("carry worktree cleanup failed: CarryRemovalRefused: its .git does not name the recorded "
                      f"registration {self.registration(self.carry_worktree().name)}; left", text)

    def test_g_in_pass_cleanup_leaves_the_target_of_a_substituted_symlink_untouched(self):
        other = self.repo / ".worktrees" / "carry-ffffffffffff-eprfs"

        def substituted(_trusted, worktree):
            other.mkdir(parents=True)
            (other / "package.json").write_text("another carry's\n")
            # Its .git (read through the link) names the recorded registration, so only F3 stops it.
            (other / ".git").write_text(f"gitdir: {self.registration(worktree.name)}\n")
            shutil.rmtree(worktree)
            worktree.symlink_to(other)
        self.during_gate = substituted
        code, lines = self.run_watch()
        self.assertEqual(code, 1, lines)
        self.assertTrue((other / "package.json").exists(), lines)
        self.assertTrue(self.carry_worktree().is_symlink())
        self.assertIn("carry worktree cleanup failed: CarryRemovalRefused: a symlink is on its path below the "
                      "repository root; nothing is followed or removed", "\n".join(lines))

    def test_g_in_pass_cleanup_leaves_a_module_registration_whose_gitdir_points_outside(self):
        elsewhere = self.root / "elsewhere"
        moved = {}

        def repointed(_trusted, worktree):
            admin = self.repo / ".git/modules/sophia/worktrees/sophia"
            elsewhere.mkdir()
            (elsewhere / ".git").write_text(f"gitdir: {admin}\n")
            (admin / "gitdir").write_text(f"{elsewhere}/.git\n")
            moved["admin"] = admin
        self.during_gate = repointed
        _code, lines = self.run_watch()
        self.assertTrue(moved["admin"].exists(), lines)
        self.assertIn(f"module registration {moved['admin']} does not point into {self.carry_worktree()}; left",
                      "\n".join(lines))
        self.assertNotIn(str(self.carry_worktree() / "sophia"), self.module_removes)
        self.assertFalse(self.carry_worktree().exists(), "the worktree itself is still removed")

    def test_g_a_refused_git_removal_deletes_only_the_checked_path_and_its_recorded_registration(self):
        holder = self.runner
        refused = []

        def runner(argv, **kw):
            argv = [str(a) for a in argv]
            if (argv[0] == "git" and "--git-dir" not in argv and "worktree" in argv and "remove" in argv
                    and Path(argv[-1]).name.startswith("carry-")):
                refused.append(argv[-1])
                return 128, "", "fatal: working trees containing submodules cannot be moved or removed"
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertEqual(refused, [str(self.carry_worktree())], "git was asked about the checked path itself")
        self.assertFalse(self.carry_worktree().exists(), lines)
        self.assertFalse(self.registration(self.carry_worktree().name).exists(), "its recorded registration goes too")

    def test_g_a_module_removal_error_fails_the_pass_with_its_class_named(self):
        holder = self.runner

        def runner(argv, **kw):
            argv = [str(a) for a in argv]
            if "--git-dir" in argv and "remove" in argv and argv[-1].endswith("/sophia"):
                raise RuntimeError("module store locked")
            return holder(argv, **kw)
        self.runner = runner
        code, lines = self.run_watch()
        text = "\n".join(lines)
        self.assertEqual(code, 1, lines)
        self.assertIn("cleanup failed: RuntimeError: module store locked", text)
        self.assertIn("a cleanup step of this pass failed (above); exiting non-zero", text)
        self.assertFalse(self.carry_worktree().exists(), "the worktree removal goes on")

    # ---------------------------------------------------------------- W10: P3, P4

    def test_w10_p3_an_unfetchable_e_idles_and_a_moved_e_refreshes_the_trusted_checkout(self):
        self.dev_fetch = 1
        code, lines = self.run_watch()
        self.assertIn("no execution root this pass: dev fetch failed", lines[-1])
        self.assertEqual([c for c in self.calls if "worktree" in c["argv"]], [])
        self.calls.clear()
        self.dev_fetch = 0
        self.misses = []
        moved = "f" * 40

        def move():
            self.trees[moved] = dict(self.trees[self.exec_root])
            self.exec_root = moved
        self.on_sleep = move
        self.run_watch(passes=2)
        adds = [c["argv"][-1] for c in self.calls if "worktree" in c["argv"] and "add" in c["argv"]
                and c["argv"][-2].endswith(W["EXEC_ROOT_WORKTREE"])]
        self.assertEqual(adds, ["e" * 40, moved])

    def test_w10_p4_a_grant_expired_at_a_pass_start_observes_the_waiting_covered_miss(self):
        waiting = self.misses
        self.misses = []
        self.verify = [self.verified(), self.refused("grant has not expired")]
        self.on_sleep = lambda: setattr(self, "misses", waiting)
        _code, lines = self.run_watch(passes=2)
        self.assertEqual(self.observed, [("carry-grant-expired@1", GRANT)], lines)
        self.assertEqual((self.granted_claims(), self.declined()), ([], []))
        # With no verified bound yet (the watcher's first pass), nothing says which misses the
        # grant covers, so nothing is observed.
        self.calls.clear()
        self.observed = []
        self.verify = [self.refused("grant has not expired")]
        _code, lines = self.run_watch()
        self.assertEqual(self.observed, [], lines)

    def test_the_two_launch_paths_race_for_one_carry_lock(self):
        # W10: the other carrier is another process holding the lock while this one starts.
        lock = os.path.join(self.root, W["CARRY_LOCK"])
        os.makedirs(os.path.dirname(lock), exist_ok=True)
        holder = subprocess.Popen(
            [sys.executable, "-I", "-c",
             "import fcntl, os, sys\n"
             "fd = os.open(sys.argv[1], os.O_RDWR | os.O_CREAT, 0o644)\n"
             "fcntl.flock(fd, fcntl.LOCK_EX)\n"
             "print('held', flush=True)\n"
             "sys.stdin.read()\n", lock],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.addCleanup(holder.stdout.close)
        self.addCleanup(holder.kill)
        self.assertEqual(holder.stdout.readline().strip(), "held")
        code, lines = self.run_watch()
        self.assertEqual(code, 3)
        self.assertIn("another carrier holds the carry lock", lines[-1])
        self.assertEqual(self.calls, [], "it reads nothing and starts nothing")
        holder.stdin.close()
        holder.wait(timeout=10)
        code, _ = self.run_watch()
        self.assertEqual(code, 0)

    def test_run_loop_spawns_no_carry_child_while_carry_watch_runs(self):
        started = []
        fakes = {"start_async_pass": lambda argv: started.append(argv) or {"argv": argv},
                 "poll_async_pass": lambda job: None,
                 "run_pass": lambda argv, timeout=None, cancelled=None: (0, "", "")}
        args = SimpleNamespace(stasis_root=str(self.stasis), sense_after_s=120,
                               tail_bytes=W["DEFAULT_TAIL_BYTES"], recent_s=W["DEFAULT_RECENT_S"],
                               max_pass_bytes=W["DEFAULT_PASS_BYTES"], transcripts=None, sessions_json=None,
                               bin_store=None, repo_root=str(self.repo), carry_deadline_s=None,
                               carry_seat_wait_s=0, every=60, carry_every=60, passes=1)
        lock = os.path.join(self.root, W["CARRY_LOCK"])
        with mock.patch.dict(W["cmd_run"].__globals__, fakes), contextlib.redirect_stderr(io.StringIO()):
            with W["file_lock"](lock, 0) as mine:
                self.assertTrue(mine)
                W["cmd_run"](args)
            self.assertEqual(started, [])
            W["cmd_run"](args)
        self.assertEqual(len(started), 1, "with the lock free the session-launched carry pass starts")
        self.assertIn("carry", started[0])


class CarryPreflightAndStopNoticeTest(CarryWatchFixture):
    """F3 slice 2. (A) Before the gate child starts, the watcher reads the gate's own preflight (the
    real gate-preflight.mjs, through the real program) and declines on a REFUSED row; WARN rows are
    said; a read that cannot run launches as before. (B) After a decided stop settles, one notice
    goes onto the run's live log through the real gate-live writer, best-effort."""

    # The candidate's gate registry: the miss's project, a node gate rooted at the checkout.
    MANIFEST = {"pipeline": "fixture", "steps": {"check": {"sources": ["x/**"]}},
                "gate": {"projects": {"eprfs": {"dir": ".", "steps": ["check"],
                                                "run": {"kind": "recipe", "recipe": "_gate-fixture"}}}}}

    def setUp(self):
        super().setUp()
        for tool in ("node", "git", "bash"):
            if not shutil.which(tool):
                self.skipTest(f"{tool} is not installed")
        # The real tmpdir row refuses a TMPDIR inside any Git repository; this host's temp root is
        # not something a fixture can choose, so such a host skips rather than reads another row.
        for parent in [Path(self.tmp), *Path(self.tmp).parents]:
            if (parent / ".git").exists():
                self.skipTest(f"the fixture's TMPDIR sits inside the repository at {parent}")

    def host_tools(self, cargo_deny=None):
        """The real preflight's whole PATH: the fixture's just/pnpm, then a directory holding only
        node, git and bash, so no cargo, cargo-deny or other host tool reaches it. With
        `cargo_deny` an exit status, a stub `cargo-deny` is present and `cargo deny …` exits with it."""
        tools = self.root / "preflight-tools"
        tools.mkdir(exist_ok=True)
        for name in ("node", "git", "bash"):
            if not (tools / name).exists():
                (tools / name).symlink_to(shutil.which(name))
        for name in ("cargo-deny", "cargo"):
            (tools / name).unlink(missing_ok=True)
        if cargo_deny is not None:
            for name, status in (("cargo-deny", 0), ("cargo", cargo_deny)):
                (tools / name).write_text(f"#!/bin/sh\nexit {status}\n")
                (tools / name).chmod(0o755)
        return f"{self.bin}{os.pathsep}{tools}"

    def real_preflight(self, installed, cargo_deny=None):
        """The real preflight on the candidate checkout; `installed` is what pnpm leaves behind.
        PATH and the device-store variables are this test's, never the host's (review finding 6)."""
        self.preflight_real = True
        env = mock.patch.dict(os.environ, {"PATH": self.host_tools(cargo_deny)})
        env.start()
        self.addCleanup(env.stop)
        for name in ("EPR_STORE", "BIN_STORE", "GATE_PUSH_REFS", "GATE_PUSH_TARGETS", "GATE_CHANGED_FILES",
                     "GATE_NARROW_BASE", "GATE_ALLOW_EPR_BIN"):
            os.environ.pop(name, None)
        # The commit holds the manifest; the trusted reader declares it, as it would a real one.
        data = json.dumps(self.MANIFEST).encode()
        self.trees[self.commit]["build-manifest.json"] = self.blob(data)
        self.expected["candidate"] = self.expectation(manifests=[
            {"path": "build-manifest.json", "mode": "100644", "oid": blob_id(data)}])
        if installed:
            def install():
                modules = self.carry_worktree() / "node_modules"
                modules.mkdir(exist_ok=True)
                (modules / ".modules.yaml").write_text("")
            self.on_install = {self.carry_worktree().name: install}

    def preflight_calls(self):
        return [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                and "runPreflight" in c["argv"][3]]

    def declined_reset(self):
        Path(self.root, W["DECLINE_LEDGER"]).unlink(missing_ok=True)

    def test_a_refused_preflight_declines_before_any_gate_child_and_releases_the_claim(self):
        self.real_preflight(installed=False)
        code, lines = self.run_watch()
        CarryWatchTest.assert_declined(self, "exec-root", lines)  # no gate child, no record
        text = "\n".join(lines)
        self.assertIn("declined exec-root: gate preflight REFUSED node_modules: no installed workspace for "
                      "eprfs", text)
        self.assertIn("nothing was run", text)
        # Read the way `just gate eprfs` will: the carry worktree as root, the gate's environment.
        [call] = self.preflight_calls()
        worktree = str(self.carry_worktree())
        self.assertEqual((call["cwd"], call["env"]["GATE_ROOT"], call["env"]["HELD_TOOL_CARRY_CANDIDATE_ROOT"],
                          call["env"]["HELD_TOOL_CARRY_PROJECT"], call["env"]["GATE_RUN_KIND"]),
                         (worktree, worktree, worktree, "eprfs", "carried"))
        self.assertNotIn("GATE_PREFLIGHT", call["env"])
        self.assertNotIn("GATE_LIVE_RUN", call["env"])
        self.assertLessEqual(call["timeout"], W["CARRY_PREFLIGHT_TIMEOUT_S"])
        # The claim goes back through cleanup, with the worktree and the seat.
        self.assertEqual(len(self.releases()), 1, lines)
        self.assertIsNone(self.live_claim)
        self.assertFalse(self.carry_worktree().exists())
        self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])

    def warned(self, lines):
        return sorted(re.search(r"gate preflight WARN ([^:]+):", line).group(1)
                      for line in lines if "gate preflight WARN " in line)

    def test_warn_rows_are_said_and_do_not_block_the_gate(self):
        # Every WARN the real preflight gives this fixture, named: the device head is unreadable
        # under the fixture HOME (epr-bin), the checkout's Git link names no real repository
        # (submodules; the read-set audit throws, `preflight`; doc-cut cannot resolve origin/dev),
        # and cargo-deny is absent from the test's PATH. With a stub cargo-deny whose `cargo deny`
        # passes, that row is `ok` instead; the host's own tools are never on the PATH either way.
        common = ["doc-cut", "epr-bin", "preflight", "submodules"]
        for name, cargo_deny, expected in (("cargo-deny absent", None, sorted(common + ["cargo-deny-bans"])),
                                           ("cargo-deny present, bans pass", 0, common)):
            with self.subTest(case=name):
                self.calls.clear()
                self.declined_reset()
                self.live_claim = None
                self.real_preflight(installed=True, cargo_deny=cargo_deny)
                code, lines = self.run_watch()
                self.assertEqual(self.declined(), [], lines)
                self.assertEqual(len(self.gates()), 1, lines)
                [call] = self.preflight_calls()
                self.assertEqual(self.warned(lines), expected, lines)
                self.assertTrue(any("gate preflight WARN submodules: git submodule status failed" in line
                                    for line in lines), lines)
                self.assertFalse(any("REFUSED" in line for line in lines), lines)
                # Said before the launch.
                self.assertLess(next(i for i, c in enumerate(self.calls) if c is call),
                                next(i for i, c in enumerate(self.calls) if c["argv"][:2] == ["just", "gate"]))

    def test_a_refused_cargo_deny_row_from_the_real_check_declines(self):
        # The same real check refusing: a stub cargo-deny whose `cargo deny` fails.
        self.real_preflight(installed=True, cargo_deny=1)
        code, lines = self.run_watch()
        CarryWatchTest.assert_declined(self, "exec-root", lines)
        self.assertIn("declined exec-root: gate preflight REFUSED cargo-deny-bans: deny.toml boundary violation",
                      "\n".join(lines))

    def test_an_unknown_row_status_is_said_and_not_read_as_a_refusal(self):
        # Defensive, synthetic: the program's own answer shape carrying a status gate-preflight does
        # not print today (it prints ok, WARN and REFUSED only).
        self.preflight_reply = (0, json.dumps({"rows": [
            {"check": "tmpdir", "level": "ok", "why": "", "cure": ""},
            {"check": "future-check", "level": "MAYBE", "why": "something new", "cure": ""}]}), "")
        code, lines = self.run_watch()
        self.assertEqual(self.declined(), [], lines)
        self.assertEqual(len(self.gates()), 1, lines)
        said = [line for line in lines if "gate preflight row future-check has an unknown status 'MAYBE'" in line]
        self.assertEqual(len(said), 1, lines)
        self.assertIn("not read as a refusal", said[0])

    def test_a_preflight_read_that_cannot_run_launches_the_gate_with_one_line(self):
        for name, reply in (("exit", (1, "", "SyntaxError: boom")),
                            ("timeout", subprocess.TimeoutExpired(["node"], 60)),
                            ("shape", (0, json.dumps({"key": "c" * 64}), "")),
                            ("not json", (0, "not json", ""))):
            with self.subTest(case=name):
                self.calls.clear()
                self.declined_reset()
                self.live_claim = None
                self.preflight_reply = reply
                code, lines = self.run_watch()
                self.assertEqual(self.declined(), [], lines)
                self.assertEqual(len(self.gates()), 1, lines)
                said = [line for line in lines if "gate preflight not read before launch" in line]
                self.assertEqual(len(said), 1, lines)
                self.assertIn("the gate's own preflight decides", said[0])

    # ------------------------------------------------------------------- (B) the stop notice

    def real_run_closed_passed(self):
        """Wrap the fixture gate: its run log becomes a real gate-live run that the runner itself
        closed `passed` before the carrier settled its stop."""
        live = self.root / "live"
        live.mkdir(exist_ok=True)
        gate_live = os.path.join(W["REPO_ROOT"], "genesis", "orchestrator", "gate-live.mjs")
        fixture_gate = self.gate

        def gate(*args, **kwargs):
            result = fixture_gate(*args, **kwargs)
            code, out, err = W["run_command"](["node", gate_live, "open", "--sha", self.commit, "--target",
                                               "held-tool-carry:eprfs"], timeout=60, cwd=str(live))
            self.assertEqual(code, 0, err)
            run = out.strip().splitlines()[-1]
            code, _, err = W["run_command"](["node", gate_live, "close", "--run", run, "--outcome", "passed"],
                                            timeout=60, cwd=str(live))
            self.assertEqual(code, 0, err)
            self.run_log = run
            return result[:4] + (run,) + result[5:]
        return gate

    def run_watch_on(self, gate):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry_watch"](self.args(), runner=self.runner, gate_runner=gate)
        return code, out.getvalue().splitlines()

    def test_a_decided_stop_appends_one_notice_after_the_runners_passed_close(self):
        self.gate_stop = "landing"
        code, lines = self.run_watch_on(self.real_run_closed_passed())
        self.assertEqual(self.declined(), ["stopped"], lines)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        events = [json.loads(line) for line in Path(self.run_log).read_text().splitlines() if line.strip()]
        self.assertEqual([e["kind"] for e in events[-2:]], ["run-close", "notice"], events)
        self.assertEqual(events[-2]["outcome"], "passed")
        notices = [e for e in events if e["kind"] == "notice"]
        self.assertEqual(len(notices), 1, events)
        [notice] = notices
        self.assertEqual((notice["project"], notice["notice"]["class"]), ("eprfs", "carry-stopped"))
        self.assertIn("the carry was stopped (", notice["notice"]["text"])
        self.assertIn("nothing was published", notice["notice"]["text"])
        # The settlement came first: the decline is written before the notice.
        decline = next(i for i, c in enumerate(self.calls) if "--declined" in c["argv"])
        written = next(i for i, c in enumerate(self.calls) if c["argv"][:1] == ["node"]
                       and c["argv"][1].endswith("gate-live.mjs") and c["argv"][2] == "event")
        self.assertLess(decline, written)
        self.assertFalse(any("stop notice not written" in line for line in lines), lines)
        # A reader of the run (gate-live's own formatter) hears the notice after the close.
        from_reader = subprocess.run(
            ["node", "--input-type=module", "--eval",
             "const { formatEvent } = await import(process.argv[1]);"
             "for (const e of JSON.parse(process.argv[2])) { const l = formatEvent(e); if (l) console.log(l); }",
             Path(W["REPO_ROOT"], "genesis/orchestrator/gate-live.mjs").as_uri(), json.dumps(events[-2:])],
            capture_output=True, text=True, timeout=60)
        self.assertEqual(from_reader.returncode, 0, from_reader.stderr)
        rendered = from_reader.stdout.splitlines()
        self.assertEqual(rendered[0], "[gate-live] run passed", rendered)
        self.assertTrue(rendered[1].startswith("[gate-live] NOTICE eprfs carry-stopped: the carry was stopped"),
                        rendered)

    def assert_stop_settled_as_without_a_notice(self, lines):
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "yield")
        self.assertEqual(self.declined(), ["stopped"], lines)
        self.assertFalse([c for c in self.calls if "--publish-carried" in c["argv"]], lines)
        self.assertEqual(self.seats()[-1][1:3], ["release", "cargo"])
        self.assertFalse(self.carry_worktree().exists())
        said = [line for line in lines if "stop notice not written to the live log" in line]
        self.assertEqual(len(said), 1, lines)
        return said[0]

    def test_a_notice_the_real_writer_cannot_append_never_changes_the_settlement(self):
        # The real gate-live `event` against a run log in a directory that does not exist: it
        # exits 0 and says `[gate-live] could not append event to …` on stderr, which the watcher
        # reads as the failure it is; the settlement is the one it would have been.
        unappendable = str(self.root / "no-such-dir" / "run.jsonl")
        fixture_gate = self.gate

        def gate(*args, **kwargs):
            result = fixture_gate(*args, **kwargs)
            return result[:4] + (unappendable,) + result[5:]
        self.gate_stop = "landing"
        code, lines = self.run_watch_on(gate)
        [written] = [c for c in self.calls if c["argv"][:1] == ["node"] and len(c["argv"]) > 2
                     and c["argv"][1].endswith("gate-live.mjs") and c["argv"][2] == "event"]
        self.assertEqual(written["argv"][written["argv"].index("--run") + 1], unappendable)
        said = self.assert_stop_settled_as_without_a_notice(lines)
        self.assertIn("could not append event to", said)
        self.assertFalse(Path(unappendable).exists())

    def test_a_lock_timeout_diagnostic_before_a_real_append_reads_as_written(self):
        # The real writer under a lock a live process holds (this test's own: pid and /proc start,
        # as file-lock.mjs records a holder): it waits out its 10 s, prints `[file-lock] … proceeding
        # unlocked` on stderr, then appends. That stderr is not a failure; the notice is on the log.
        run = self.root / "locked-run.jsonl"
        run.write_text(json.dumps({"kind": "run-open"}) + "\n")
        stat = Path(f"/proc/{os.getpid()}/stat").read_text()
        start = stat[stat.rindex(")") + 2:].split(" ")[19]
        Path(f"{run}.lock").write_text(json.dumps({"pid": os.getpid(), "start": start}))
        fixture_gate = self.gate
        stderr = []
        runner = self.runner

        def gate(*args, **kwargs):
            result = fixture_gate(*args, **kwargs)
            return result[:4] + (str(run),) + result[5:]

        def heard(argv, timeout=60, cwd=None, env=None, binary=False):
            code, out, err = runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
            if [str(a) for a in argv[:1]] == ["node"] and len(argv) > 2 and str(argv[2]) == "event":
                stderr.append(err)
            return code, out, err
        self.gate_stop = "landing"
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            W["cmd_carry_watch"](self.args(), runner=heard, gate_runner=gate)
        lines = out.getvalue().splitlines()
        self.assertEqual(len(stderr), 1, lines)
        self.assertIn("[file-lock]", stderr[0])
        self.assertIn("proceeding unlocked", stderr[0])
        events = [json.loads(line) for line in run.read_text().splitlines() if line.strip()]
        self.assertEqual([(e["kind"], (e.get("notice") or {}).get("class")) for e in events[-1:]],
                         [("notice", "carry-stopped")], events)
        self.assertFalse(any("stop notice not written" in line for line in lines), lines)
        [record] = self.records()
        self.assertEqual(record["argv"][record["argv"].index("--stopped") + 1], "yield")
        self.assertEqual(self.declined(), ["stopped"], lines)

    def test_defensive_a_notice_writer_that_cannot_be_spawned_never_changes_the_settlement(self):
        # Defensive, synthetic: the spawn itself raises (no node, an I/O error).
        self.gate_stop, self.notice_reply = "landing", OSError(5, "Input/output error")
        code, lines = self.run_watch()
        self.assertIn("Input/output error", self.assert_stop_settled_as_without_a_notice(lines))

    def test_a_gate_that_was_not_stopped_writes_no_notice(self):
        code, lines = self.run_watch()
        self.assertEqual(len(self.gates()), 1, lines)
        self.assertFalse([c for c in self.calls if c["argv"][:1] == ["node"] and len(c["argv"]) > 2
                          and c["argv"][1].endswith("gate-live.mjs") and c["argv"][2] == "event"], lines)


class AnnounceTest(ObserveFixture):
    """`announce`: the observe pass, then one line per held call per addressee, read for once-ness
    from what a FAKE berth (on BERTH_BIN) recorded. No real journal, berth store or channel is touched."""

    def setUp(self):
        super().setUp()
        self.notes = self.root / "notes.jsonl"
        self.berth_log = self.root / "berth-calls.jsonl"
        self.status_file = self.root / "berth-status.json"
        self.status({"device": DID, "moorings": [{"session": SESSION}, {"session": LOCAL}],
                     "siblings": [{"device": "did:key:z6MkSIBLING", "session": SIBLING}]})
        fake = self.root / "fake-berth"
        fake.write_text(f"""#!/usr/bin/env python3
import json, os, sys, time
args = sys.argv[1:]
with open({str(self.berth_log)!r}, "a") as f:
    f.write(json.dumps(args) + "\\n")
def opt(name):
    if name in args:
        i = args.index(name); value = args[i + 1]; del args[i:i + 2]; return value
    return None
cmd = args.pop(0)
if os.path.exists({str(self.root / "berth-broken")!r}):
    sys.stderr.write("berth: store unavailable\\n"); sys.exit(4)
if cmd == "status":
    print(open({str(self.status_file)!r}).read()); sys.exit(0)
if cmd == "said":
    session = opt("--session")
    rows = [json.loads(l) for l in open({str(self.notes)!r})] if os.path.exists({str(self.notes)!r}) else []
    print(json.dumps([r for r in rows if r["session"] == session])); sys.exit(0)
if cmd == "say":
    session, to = opt("--session"), opt("--to")
    with open({str(self.notes)!r}, "a") as f:
        f.write(json.dumps({{"session": session, "to": to, "text": " ".join(args), "at": float(os.environ.get("FAKE_BERTH_NOW") or time.time()),
                            "from_device": None}}) + "\\n")
    sys.exit(0)
sys.exit(9)
""")
        fake.chmod(0o755)
        env = mock.patch.dict(os.environ, {"BERTH_BIN": str(fake)})
        env.start()
        self.addCleanup(env.stop)
        carry = mock.patch.dict(os.environ, {"HELD_TOOL_CARRY": "off"})
        carry.start()
        self.addCleanup(carry.stop)

    def status(self, data):
        """The full status (device id) and the --no-peer status the pass reads moorings and siblings from."""
        self.status_file.write_text(json.dumps(data))
        self.sessions.write_text(json.dumps({k: v for k, v in data.items() if k != "device"}))

    def hold_open(self, *ids):
        (self.root / "open-incidents.json").write_text(json.dumps({SESSION: list(ids)}))

    def said(self):
        if not self.notes.exists():
            return []
        return [json.loads(line) for line in self.notes.read_text().splitlines()]

    def announce(self, now):
        args = ["announce", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--bin-store", str(self.store), "--now", str(now)]
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err), \
                mock.patch.dict(os.environ, {"FAKE_BERTH_NOW": str(now)}):
            code = W["main"](args)
        return code, out.getvalue().splitlines(), err.getvalue().splitlines()

    def test_one_held_call_is_said_once_to_each_addressee_for_the_life_of_the_incident(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.write(use("t1", "Bash", T0, command="git rebase -i main"))
        # Minutes apart, then eight days on with the call still pending: no expiry, no repeat.
        for now in (T0 + 200, T0 + 260, T0 + 320, T0 + 900, T0 + 7000, T0 + 8 * 86400):
            self.assertEqual(self.announce(now), (0, [], []))
        said = self.said()
        self.assertEqual(sorted(n["to"] for n in said), sorted([LOCAL, SIBLING]))
        self.assertEqual({n["session"] for n in said}, {"held-tool-watch"})
        [text] = {n["text"] for n in said}
        kind, fields = W["parse_mark"](text)
        self.assertEqual((kind, fields), ("open", {"device": DID, "session": SESSION, "agent": "main",
                                                   "tool": "Bash", "since": W["rfc3339"](T0)}))
        self.assertIn("Nothing here approves, cancels or retries it", text)
        self.assertEqual(len(self.observes()), 6)  # the native side is told every pass; it folds them

    def test_nothing_of_the_call_itself_crosses_the_device(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        marker = "SECRETMARKER-9f3a"
        self.write(use("toolu_MARKERID", "Bash", T0, command=f"curl https://x.io/{marker} -d {marker}"))
        self.announce(T0 + 200)
        self.write(use("toolu_MARKERID", "Bash", T0, command=marker), result("toolu_MARKERID", T0 + 300))
        self.announce(T0 + 400)
        sent = self.berth_log.read_text() + self.notes.read_text()
        self.assertEqual(len(self.said()), 4)  # open and resumed, to two sessions
        for leaked in (marker, "toolu_MARKERID", "curl", "x.io", "cause", f"{SESSION}:7"):
            self.assertNotIn(leaked, sent)

    def test_recipients_are_capped_for_the_life_of_an_incident_then_the_household_once(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        many = [f"0123abcd-aaaa-bbbb-cccc-0000000001{i:02d}" for i in range(12)]
        self.status({"device": DID, "moorings": [{"session": SESSION}] + [{"session": s} for s in many[:10]],
                     "siblings": []})
        self.write(use("t1", "Bash", T0, command="ls"))
        self.announce(T0 + 200)
        self.status({"device": DID, "moorings": [{"session": s} for s in many[10:]], "siblings": []})
        self.announce(T0 + 300)
        self.announce(T0 + 400)
        targets = [n["to"] for n in self.said()]
        self.assertEqual(targets, many[:8] + [None])

    def berth_calls(self):
        if not self.berth_log.exists():
            return []
        return [json.loads(line)[0] for line in self.berth_log.read_text().splitlines()]

    def test_only_a_first_line_reads_the_full_status_and_a_quiet_pass_reads_none(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.announce(T0 + 200)  # nothing held yet: no store reader at all
        self.assertEqual(self.berth_calls(), ["said"])
        self.write(use("t1", "Bash", T0, command="ls"))
        self.announce(T0 + 300)  # first line: one full status, for the device id
        self.assertEqual(self.berth_calls()[1:], ["said", "status", "say", "say"])
        native = [c for c in self.calls() if c["argv"][:3] == ["session", "stasis", "status"]]
        for now in (T0 + 360, T0 + 420):  # held and told: neither the full status nor the native one
            self.announce(now)
        self.assertEqual(self.berth_calls()[5:], ["said", "said"])
        self.assertEqual(len([c for c in self.calls() if c["argv"][:3] == ["session", "stasis", "status"]]),
                         len(native))

    def test_a_session_that_moors_later_is_told_with_the_first_lines_device_id(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.status({"device": DID, "moorings": [{"session": SESSION}, {"session": LOCAL}], "siblings": []})
        self.write(use("t1", "Bash", T0, command="ls"))
        self.announce(T0 + 200)
        self.status({"device": "did:key:z6MkOTHERwrongwrongwrongwrong", "moorings": [{"session": SESSION},
                     {"session": LOCAL}], "siblings": [{"device": "did:key:z6MkSIB", "session": SIBLING}]})
        self.announce(T0 + 300)
        said = self.said()
        self.assertEqual([n["to"] for n in said], [LOCAL, SIBLING])
        self.assertEqual({W["parse_mark"](n["text"])[1]["device"] for n in said}, {DID})
        self.assertEqual(self.berth_calls().count("status"), 1)

    def test_resolution_says_resumed_once_then_nothing_more(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.write(use("t1", "Bash", T0, command="ls"))
        self.announce(T0 + 200)
        # Answered: the result is in the transcript. The native incident stays open until the agent's
        # turn ends, so the transcript, not the incident, says resumed.
        self.write(use("t1", "Bash", T0, command="ls"), result("t1", T0 + 2400))
        for now in (T0 + 2460, T0 + 2520, T0 + 9000):
            self.assertEqual(self.announce(now), (0, [], []))
        kinds = [(W["parse_mark"](n["text"])[0], n["to"]) for n in self.said()]
        self.assertEqual(sorted(kinds), sorted([("open", LOCAL), ("open", SIBLING),
                                                ("resumed", LOCAL), ("resumed", SIBLING)]))
        resumed = [n["text"] for n in self.said() if W["parse_mark"](n["text"])[0] == "resumed"]
        self.assertIn("is no longer pending", resumed[0])

    def test_a_pin_without_the_verb_gives_the_not_observed_line_and_no_note(self):
        self.pin(cid=CID_OLD)
        self.hold_open(f"{SESSION}:7")
        self.write(use("t1", "Bash", T0, command="ls"))
        code, out, err = self.announce(T0 + 200)
        self.assertEqual((code, err), (0, []))
        self.assertEqual(out, [W["NO_VERB_LINE"].format(session=SESSION)])
        self.assertEqual(self.said(), [])

    def test_nothing_is_said_while_the_native_side_holds_no_open_incident(self):
        self.pin()
        self.write(use("t1", "Bash", T0, command="ls"))
        self.assertEqual(self.announce(T0 + 200), (0, [], []))
        self.assertEqual(self.said(), [])

    def test_with_no_other_session_listed_the_line_goes_to_the_household(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.status({"device": DID, "moorings": [{"session": SESSION}], "siblings": []})
        self.write(use("t1", "Bash", T0, command="ls"))
        self.announce(T0 + 200)
        self.announce(T0 + 300)
        self.assertEqual([n["to"] for n in self.said()], [None])

    def test_an_unreadable_record_says_nothing_with_one_line_and_exit_1(self):
        self.pin()
        self.hold_open(f"{SESSION}:7")
        self.write(use("t1", "Bash", T0, command="ls"))
        (self.root / "berth-broken").touch()
        code, out, err = self.announce(T0 + 200)
        self.assertEqual((code, out, len(err)), (1, [], 1))
        self.assertTrue(err[0].startswith("held-tool-watch: cannot read what was already said"), err[0])
        self.assertEqual(self.said(), [])

    def test_the_off_switch_stops_a_running_loop_at_its_next_pass(self):
        args = ["run", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--bin-store", str(self.store), "--every", "0",
                "--passes", "3"]
        (self.root / W["STOP_FILE"]).touch()
        with contextlib.redirect_stderr(io.StringIO()) as err:
            self.assertEqual(W["main"](args), 0)
        self.assertIn("switched off", err.getvalue())
        self.assertFalse((self.root / W["LAST_PASS"]).exists())

    def test_a_failing_pass_backs_off_and_says_so_once_per_change_of_state(self):
        (self.root / "berth-broken").touch()
        self.write(use("t1", "Bash", 0, command="ls"))
        args = ["run", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--bin-store", str(self.store), "--every", "0",
                "--passes", "2"]
        sleeps = []
        clock = [0.0]

        def sleep(seconds):
            sleeps.append(seconds)
            clock[0] += seconds

        def failed_pass(argv, timeout, cancelled=None):
            return 1, "", "berth unavailable"

        globals_ = W["cmd_run"].__globals__
        local_time = SimpleNamespace(time=lambda: T0, monotonic=lambda: clock[0], sleep=sleep)
        with contextlib.redirect_stderr(io.StringIO()) as err, \
                mock.patch.dict(globals_, {"time": local_time}), \
                mock.patch.dict(globals_, {"run_pass": failed_pass}):
            self.assertEqual(W["main"](args), 0)
        lines = err.getvalue().splitlines()
        self.assertEqual(len(lines), 1, lines)
        self.assertIn("failing (exit 1), next pass in 1 s", lines[0])
        self.assertAlmostEqual(sum(sleeps), 1.0, delta=0.02)
        self.assertTrue(all(wait <= 0.1 for wait in sleeps))

    def dead(self, pid):
        import time as _time
        for _ in range(60):
            try:
                state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
            except OSError:
                return True
            if state in ("Z", "X"):
                return True
            _time.sleep(0.05)
        return False

    def test_a_pass_takes_its_whole_process_group_with_it_and_nothing_else(self):
        import subprocess as sp
        decoy = sp.Popen(["sleep", "60"])  # outside the pass's group
        self.addCleanup(decoy.wait)
        self.addCleanup(decoy.kill)
        orphan, stuck, hung = (self.root / n for n in ("orphan.pid", "stuck.pid", "hung.pid"))
        # A child that forks a grandchild and exits: the grandchild ends with the pass.
        code, _, _ = W["run_pass"](["sh", "-c", f"sleep 60 & echo $! > {orphan}; exit 0"], timeout=10)
        self.assertEqual(code, 0)
        self.assertTrue(self.dead(int(orphan.read_text())))
        # A child that forks a grandchild and hangs past the timeout: both end, code None.
        code, _, _ = W["run_pass"](["sh", "-c", f"sleep 60 & echo $! > {stuck}; echo $$ > {hung}; sleep 60"],
                                   timeout=0.5)
        self.assertIsNone(code)
        self.assertTrue(self.dead(int(stuck.read_text())))
        self.assertTrue(self.dead(int(hung.read_text())))
        self.assertIsNone(decoy.poll())  # the decoy outside the group is untouched

    def test_a_call_inside_a_pass_has_its_own_timeout(self):
        with self.assertRaises(W["subprocess"].TimeoutExpired):
            W["run_command"](["sleep", "60"], timeout=0.3)

    def test_the_device_runner_is_one_per_device_and_announces_through_fresh_passes(self):
        import time as _time
        self.pin()
        self.hold_open(f"{SESSION}:7")
        start = _time.time() - 600
        self.write(use("t1", "Bash", start, command="ls"))
        args = ["run", "--transcripts", str(self.transcripts), "--sessions-json", str(self.sessions),
                "--stasis-root", str(self.stasis), "--bin-store", str(self.store), "--every", "0"]
        lock = self.root / W["LOOP_LOCK"]
        with W["file_lock"](str(lock), 0) as mine:
            self.assertTrue(mine)
            self.assertEqual(W["main"](args + ["--passes", "2"]), 0)  # another runner holds it: no pass
        self.assertEqual(self.said(), [])
        self.assertEqual(W["main"](args + ["--passes", "2"]), 0)
        self.assertEqual(sorted(n["to"] for n in self.said()), sorted([LOCAL, SIBLING]))
        self.assertIn("exit 0", (self.root / W["LAST_PASS"]).read_text())


class BerthStatusTest(NoStateDir):
    def setUp(self):
        super().setUp()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = Path(tmp.name)
        self.now = 1000
        self.b = Berth(str(self.dir / "berth"), now=lambda: self.now, policy_path="/nonexistent/pool-policy.json")
        guard = mock.patch.dict(Berth.moor.__globals__, {"envelope_guard": lambda *a: contextlib.nullcontext(1)})
        guard.start()
        self.addCleanup(guard.stop)
        self.b.moor("live", model="m", lab="l", runtime="r")
        self.render = BERTH["render_status"]

    def status(self, runner):
        with mock.patch.dict(self.render.__globals__, {"_guard_state": lambda _: None,
                                                       "_steward_view": lambda b: (None, None),
                                                       "_stasis_status_runner": lambda t: runner(t)}):
            return self.render(self.b)

    def test_held_renders_from_the_native_status_and_leaves_liveness_alone(self):
        calls = []
        text = self.status(lambda t: calls.append(t) or status_json(("live", "inc-9")))
        self.assertEqual(len(calls), 1)
        self.assertIn("  held  live", text)
        self.assertIn("    held: native stasis incident inc-9 open 500s", text)
        self.assertTrue(self.b.is_live(self.b.mooring("live")))
        with mock.patch.dict(BERTH["status_json"].__globals__, {"_stasis_status_runner": lambda t: status_json(("live", "inc-9"))}):
            self.b._read_peer_leases = mock.Mock(return_value=({"others": {}}, None))
            self.b._read_peer_status = mock.Mock(return_value=({"devices": []}, None))
            row = BERTH["status_json"](self.b)["moorings"][0]
        self.assertEqual((row["held"]["incident"], row["held"]["pendingS"]), ("inc-9", 500))

    def test_unavailable_or_failing_read_renders_plain_live(self):
        def boom(_):
            raise OSError("no epr")
        for runner in (boom, lambda t: "not json", lambda t: status_json()):
            text = self.status(runner)
            self.assertIn("  live  live", text)
            self.assertNotIn("held", text)


REAL_INTENTS = HERE / "fixtures/peer-intents-json.real.json"


class RealIntentsShapeTest(HeldToolTestCase):
    """Carry reads the shape the real CLI prints, captured from `epr peer intents --json`."""

    def test_the_captured_full_output_yields_the_announced_miss_and_skips_unannounced_rows(self):
        data = json.loads(REAL_INTENTS.read_text())
        self.assertIsInstance(data, dict)
        self.assertIn("device", data)
        self.assertIn("misses", data)
        before = min(m["waitUntil"] for m in data["misses"] if m.get("announcer")) - 1
        rows = W["_eligible_misses"](data, before)
        self.assertEqual([(r["project"], r["commit"]) for r in rows],
                         [("eprfs-live-corpus", "d12c22740c46766d8a5e4b68ce86e406b74244c2")])

    def test_the_misses_only_list_is_what_hid_every_miss(self):
        data = json.loads(REAL_INTENTS.read_text())
        before = min(m["waitUntil"] for m in data["misses"] if m.get("announcer")) - 1
        self.assertEqual(W["_eligible_misses"](data["misses"], before), [])

    def test_a_built_epr_prints_device_and_misses_under_intents_json(self):
        epr = os.environ.get("EPR_BIN")
        if not epr or not os.access(epr, os.X_OK):
            self.skipTest("no EPR_BIN to run; the captured fixture stands in")
        code, out, err = W["run_command"]([epr, "peer", "intents", "--json", "--root",
                                           W["main_checkout"](W["REPO_ROOT"])], timeout=60)
        if code != 0:
            self.skipTest(f"epr peer intents exited {code} here: {' '.join(err.split())[:120]}")
        data = json.loads(out)
        self.assertIsInstance(data, dict)
        self.assertIn("device", data)
        self.assertIsInstance(data.get("misses"), list)



class SupervisedCarryWatchTest(CarryWatchFixture):
    """C3 R2: `carry-watch --store-root S`, the supervised launch. The code root R is the fixture
    repository; S is a separate store that keeps the lock, status, receipts and native --root."""

    def setUp(self):
        super().setUp()
        self.store_root = self.root / "store"
        (self.store_root / ".eprfs" / "status").mkdir(parents=True)
        self.root_heads = [self.exec_root]  # R's HEAD as each read finds it; the last repeats
        self.root_calls = []
        self.verify_code = None
        self.verify_raw = None  # (exit, stdout) the grant read answers with
        self.status = self.store_root / ".eprfs" / "status"
        # Follow-up A: the fixture repository stands in for an enrolled carry root; the identity
        # checks themselves run against real repositories in SupervisedCodeRootFastForwardTest.
        self.identity = None
        identity = mock.patch.object(W["CarryWatch"], "root_identity", lambda _watch: self.identity)
        identity.start()
        self.addCleanup(identity.stop)

    def runner(self, argv, timeout=60, cwd=None, env=None, binary=False):
        argv = [str(v) for v in argv]
        if argv[:2] == ["git", "--no-optional-locks"] and str(self.repo) in argv:
            self.root_calls.append(argv)
            if "rev-parse" in argv:
                head = self.root_heads.pop(0) if len(self.root_heads) > 1 else self.root_heads[0]
                return 0, head + "\n", ""
            raise AssertionError(f"unexpected code-root call: {argv}")
        if self.verify_code is not None and argv[:4] == [str(self.head), "flow", "carry", "verify-grant"]:
            self.calls.append(dict(argv=argv, timeout=timeout, cwd=str(cwd) if cwd else None, env=None))
            return self.verify_code, "not json", "flow log unreadable"
        if self.verify_raw is not None and argv[:4] == [str(self.head), "flow", "carry", "verify-grant"]:
            self.calls.append(dict(argv=argv, timeout=timeout, cwd=str(cwd) if cwd else None, env=None))
            return self.verify_raw[0], self.verify_raw[1], ""
        return super().runner(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)

    def supervised(self, **changes):
        return self.run_watch(**dict(dict(store_root=str(self.store_root), stasis_root=None), **changes))

    @staticmethod
    def read_refusal(*checks, basis="content"):
        return {"status": "failed", "verifiedBound": None,
                "checks": [{"check": check, "passed": False, "basis": basis} for check in checks]}

    def abnormal(self):
        path = self.status / W["CARRY_ABNORMAL_FILE"]
        return path.read_text().strip() if path.exists() else None

    def dev_fetches(self):
        return [c for c in self.calls if c["argv"][:4] == ["git", "-C", str(self.repo), "fetch"]
                and c["argv"][-1] == "refs/heads/dev:refs/remotes/origin/dev"]

    def foreign_receipt(self):
        receipts = self.status / W["CARRY_RECEIPTS"]
        receipts.mkdir(exist_ok=True)
        path = receipts / "carry-foreign.json"
        path.write_text(json.dumps({"watcher": "someone else"}))
        return path

    def test_s_declines_observations_and_releases_name_the_store(self):
        self.acks = {}  # nobody answers: carry-unanswered is observed and the miss declined
        code, lines = self.supervised()
        self.assertEqual((code, self.declined(), self.observed[:1]),
                         (0, ["unanswered"], [("carry-unanswered@1", self.misses[0]["event"])]), lines)
        self.acks = {ANSWERER: True}
        (self.status / W["DECLINE_LEDGER"]).unlink()
        self.install = {f"carry-{self.commit[:12]}-eprfs": 1}  # after the claim: declined, then released
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        rooted = [c for c in self.calls if c["argv"][:1] == [str(self.head)] and "--root" in c["argv"]]
        kinds = {next((flag for flag in ("--declined", "--release-carry", "--measure", "--valid-for")
                       if flag in c["argv"]), c["argv"][3]) for c in rooted}
        self.assertTrue({"--declined", "--release-carry", "--measure", "--valid-for"} <= kinds, kinds)
        self.assertEqual({c["argv"][c["argv"].index("--root") + 1] for c in rooted}, {str(self.store_root)})

    def test_s_the_device_holders_are_read_from_the_store(self):
        asked = []
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {
                "_interactive_gate_holder": lambda repo, now=None: asked.append(repo)}):
            code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(asked)
        self.assertEqual(set(asked), {str(self.store_root)})

    def test_r_a_refusal_not_exiting_1_is_not_a_reading_of_the_grant(self):
        self.verify_raw = (2, json.dumps(self.read_refusal("grant has not expired")))
        code, lines = self.supervised()
        self.assertEqual(code, 1, lines)
        self.assertIn(f"held-tool-watch carry-watch: grant {GRANT} unreadable at start; not ready, exiting 1",
                      lines)

    def test_distinct_refreshes_have_distinct_restart_causes(self):
        for digit in "abc":
            self.exec_root = digit * 40
            self.root_heads = [self.exec_root, "f" * 40]
            code, lines = self.supervised(passes=3)
            self.assertEqual(code, 4, lines)
            self.assertEqual(lines[-1], f"held-tool-watch carry-watch: refresh-generation root {self.exec_root}")

    def test_p_a_refresh_ends_the_run_at_once(self):
        self.root_heads = [self.exec_root, "f" * 40]
        code, lines = self.supervised(passes=3, every=1)
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertEqual(len([line for line in lines if line.endswith("exiting 4 to refresh")]), 1, lines)
        self.assertEqual(len(self.dev_fetches()), 2, "the start-up fetch and one pass")

    def test_p_the_launchers_argv_parses_with_and_without_the_store(self):
        # The launch argv of `epr flow carry watch` (carry/c3-native 0ccee4a2): after the script,
        # `carry-watch --grant G --store-root S [--every N]`; without --code-root, no --store-root.
        launch = W["_carry_watch_launch_argv"](GRANT, str(self.store_root), 60)
        self.assertEqual(launch, ["carry-watch", "--grant", GRANT, "--store-root", str(self.store_root),
                                  "--every", "60"])
        args = W["parser"]().parse_args(launch)
        self.assertEqual((args.run, args.grant, args.store_root, args.every, args.passes, args.repo_root),
                         (W["cmd_carry_watch"], GRANT, str(self.store_root), 60.0, 0, None))
        args = W["parser"]().parse_args(W["_carry_watch_launch_argv"](GRANT, str(self.store_root)))
        self.assertEqual((args.store_root, args.every), (str(self.store_root), 60))
        args = W["parser"]().parse_args(["carry-watch", "--grant", GRANT, "--every", "60"])
        self.assertEqual((args.run, args.store_root, args.every), (W["cmd_carry_watch"], None, 60.0))

    def test_s_native_calls_and_status_use_the_store_and_git_uses_the_code_root(self):
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(len(self.granted_claims()), 1, lines)
        epr = [c for c in self.calls if c["argv"][:1] == [str(self.head)]]
        self.assertTrue(epr)
        for call in epr:
            self.assertEqual(call["cwd"], str(self.store_root), call["argv"])
            if "--root" in call["argv"]:
                self.assertEqual(call["argv"][call["argv"].index("--root") + 1], str(self.store_root))
        berth = [c for c in self.calls if c["argv"][0].endswith("/berth")]
        self.assertTrue(berth)
        trusted = str(self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"])  # R6: capacity from E's tree
        self.assertEqual({c["cwd"] for c in berth if c["argv"][1:2] != ["room"]}, {str(self.store_root)},
                         [(c["argv"][1:3], c["cwd"]) for c in berth])
        self.assertEqual({c["cwd"] for c in berth if c["argv"][1:2] == ["room"]}, {trusted})
        # R4 S6: no call of the supervised watcher inherits R as its cwd.
        self.assertEqual([c["argv"][:3] for c in self.calls if c["cwd"] is None], [])
        git = [c["argv"][c["argv"].index("-C") + 1] for c in self.calls
               if c["argv"][0] == "git" and "-C" in c["argv"] and "--git-dir" not in c["argv"]
               and not os.path.basename(c["argv"][c["argv"].index("-C") + 1]).startswith(("carry-", "exec-root"))]
        self.assertTrue(git)
        self.assertEqual(set(git), {str(self.repo)})
        self.assertTrue((self.status / W["CARRY_LOCK"]).exists())
        self.assertFalse((self.root / W["CARRY_LOCK"]).exists())
        self.assertTrue((self.status / W["CARRY_RECEIPTS"]).is_dir())

    def test_s_the_supervised_code_root_is_this_checkout_never_the_main_checkout(self):
        main = self.root / "main"
        admin = main / ".git" / "worktrees" / "carry-root"
        admin.mkdir(parents=True)
        (admin / "commondir").write_text("../..\n")
        linked = main / ".worktrees" / "carry-root"
        linked.mkdir(parents=True)
        (linked / ".git").write_text(f"gitdir: {admin}\n")
        with mock.patch.dict(W["CarryWatch"].__init__.__globals__, {"REPO_ROOT": str(linked)}):
            supervised = W["CarryWatch"](self.args(repo_root=None, store_root=str(main), stasis_root=None),
                                         None, None)
            attended = W["CarryWatch"](self.args(repo_root=None), None, None)
        self.assertEqual((supervised.repo, supervised.store), (str(linked), str(main)))
        self.assertEqual(supervised.status_dir, str(main / ".eprfs" / "status"))
        self.assertEqual((attended.repo, attended.store), (str(main), str(main)))

    def test_r_one_ready_line_after_the_start_line_flushed_before_the_first_pass(self):
        flushed = []

        class Out(io.StringIO):
            def flush(self):
                flushed.append(self.getvalue())

        out = Out()
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry_watch"](self.args(store_root=str(self.store_root), stasis_root=None),
                                        runner=self.runner, gate_runner=self.gate)
        lines = out.getvalue().splitlines()
        self.assertEqual(code, 0, lines)
        ready = f"held-tool-watch carry-watch: ready under grant {GRANT}"
        self.assertEqual([line for line in lines if "carry-watch: ready" in line], [ready], lines)
        at = lines.index(ready)
        self.assertIn(" start grant=", lines[at - 1])
        self.assertTrue(any(" pass E=" in line for line in lines[at + 1:]), lines)
        self.assertTrue(any(snapshot.splitlines()[-1:] == [ready] for snapshot in flushed), flushed)

    def test_r_attended_watch_prints_no_ready_line_and_reads_the_grant_only_in_the_pass(self):
        code, lines = self.run_watch()
        self.assertEqual(code, 0, lines)
        self.assertFalse(any("carry-watch: ready" in line for line in lines), lines)
        attended = len(self.epr_calls("flow", "carry", "verify-grant"))
        self.calls.clear()
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(len(self.epr_calls("flow", "carry", "verify-grant")), attended + 1,
                         "the supervised start reads the grant once more")

    def test_r_a_grant_read_and_refused_exits_0_before_the_ready_line(self):
        for checks in (("grant has not expired",), ("grant has not been revoked",),
                       ("grant record is well formed", "grant has not expired")):
            with self.subTest(checks=checks):
                self.calls.clear()
                self.verify = [self.read_refusal(*checks)]
                code, lines = self.supervised()
                self.assertEqual(code, 0, lines)
                kind = "expired" if checks == ("grant has not expired",) else "grant"
                self.assertIn(f"held-tool-watch carry-watch: grant {GRANT} refused ({kind}); not ready, "
                              f"exiting 0", lines)
                self.assertFalse(any("carry-watch: ready" in line or " pass E=" in line for line in lines), lines)
                self.assertEqual(self.granted_claims(), [])

    def test_r_a_grant_unreadable_or_a_tool_failure_exits_1_before_the_ready_line(self):
        for case in ("unreadable-check", "exit-2", "refusal-without-checks"):
            with self.subTest(case=case):
                self.calls.clear()
                self.verify_code = 2 if case == "exit-2" else None
                self.verify = [self.read_refusal("grant has not expired", basis="unreadable")
                               if case == "unreadable-check" else self.read_refusal()]
                code, lines = self.supervised()
                self.assertEqual(code, 1, lines)
                self.assertIn(f"held-tool-watch carry-watch: grant {GRANT} unreadable at start; not ready, "
                              f"exiting 1", lines)
                self.assertFalse(any("carry-watch: ready" in line for line in lines), lines)

    def test_r_a_malformed_grant_cid_stops_the_supervised_watcher_with_0(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            supervised = W["cmd_carry_watch"](self.args(grant="not-a-cid", store_root=str(self.store_root)),
                                              runner=self.runner)
            attended = W["cmd_carry_watch"](self.args(grant="not-a-cid"), runner=self.runner)
        self.assertEqual((supervised, attended), (0, 1), out.getvalue())

    def test_p_dev_moved_since_start_exits_4_before_the_pass_launches_anything(self):
        self.root_heads = [self.exec_root, "f" * 40]
        code, lines = self.supervised(passes=3)
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertIn(f"held-tool-watch carry-watch: dev is at {self.exec_root}, the code root at {'f' * 40}; "
                      f"exiting 4 to refresh", lines)
        self.assertFalse(any(" pass E=" in line for line in lines), lines)
        self.assertEqual([c for c in self.calls if "worktree" in c["argv"] and "add" in c["argv"]], [])
        self.assertEqual([c for c in self.calls if c["argv"][1:3] == ["capabilities", "--json"]], [])
        self.assertEqual((self.granted_claims(), self.abnormal()), ([], None))

    def test_p_own_bytes_changed_in_a_pass_exits_4_before_the_fetch(self):
        answers = iter([W["LOADED_SHA256"]])
        with mock.patch.dict(W["cmd_carry_watch"].__globals__,
                             {"_script_sha256": lambda: next(answers, "0" * 64)}):
            code, lines = self.supervised(passes=3)
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertIn("held-tool-watch carry-watch: the watcher's own bytes on disk differ from those it runs; "
                      "exiting 4 to restart on them", lines)
        self.assertEqual(len(self.dev_fetches()), 1, "only the start-up fetch ran")
        self.assertEqual(self.granted_claims(), [])

    def test_p_own_bytes_changed_at_start_exits_4_after_the_fast_forward_before_the_sweep(self):
        # Follow-up B: the byte check follows the fast-forward, after the ready line; the sweep and
        # the passes never start, and an exit 4 after ready leaves the abnormal count alone.
        self.foreign_receipt()
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("1\n")
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_script_sha256": lambda: "0" * 64}):
            code, lines = self.supervised()
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertIn(f"held-tool-watch carry-watch: ready under grant {GRANT}", lines)
        self.assertIn("refresh-generation script ", lines[-1])
        self.assertEqual(lines[-2], "held-tool-watch carry-watch: the watcher's own bytes on disk differ from "
                                    "those it runs; exiting 4 to restart on them")
        self.assertFalse(any("carry receipt" in line or " pass E=" in line for line in lines), lines)
        self.assertEqual((len(self.dev_fetches()), self.abnormal()), (1, "1"))

    def test_p_passes_complete_keeps_exit_0_supervised(self):
        code, lines = self.supervised(passes=2, every=1)
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.abnormal(), None)

    def test_f_a_refused_fast_forward_exits_0_after_ready_before_the_sweep(self):
        self.root_heads = ["f" * 40]
        self.foreign_receipt()
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(lines[-1].startswith("held-tool-watch carry-watch: code root not fast-forwarded: ")
                        and lines[-1].endswith("; exiting 0 (no restart cures this)"), lines)
        self.assertIn(f"held-tool-watch carry-watch: ready under grant {GRANT}", lines)
        self.assertFalse(any("carry receipt" in line or " pass E=" in line for line in lines), lines)

    def test_f_a_failed_start_fetch_is_not_an_exit_the_passes_go_on(self):
        self.dev_fetch = 1
        code, lines = self.supervised(passes=2, every=1)
        self.assertEqual(code, 0, lines)
        said = ("held-tool-watch carry-watch: no execution root at start: dev fetch failed: dev fetch refused; "
                "the fast-forward is skipped, the passes go on")
        self.assertIn(said, lines)
        self.assertLess(lines.index(f"held-tool-watch carry-watch: ready under grant {GRANT}"), lines.index(said))
        self.assertEqual(len([line for line in lines if "no execution root this pass" in line]), 2, lines)
        self.assertEqual(len(self.dev_fetches()), 3, "the start-up fetch and one in each pass")
        self.assertEqual([c for c in self.root_calls if "rev-parse" in c], [], "no fast-forward was tried")

    def test_a_an_unenrolled_code_root_refuses_to_start_even_at_e(self):
        # Follow-up A: R is already at E (root_heads), so nothing would move; the identity check runs
        # anyway, after the grant and before the ready line, and nothing else follows it.
        self.identity = f"{self.repo} is not enrolled as a carry code root (the steward enrols it: ...)"
        self.foreign_receipt()
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(lines[-1], f"held-tool-watch carry-watch: code root not fast-forwarded: {self.identity}; "
                                    f"exiting 0 (no restart cures this)")
        self.assertFalse(any("carry-watch: ready" in line or "carry receipt" in line for line in lines), lines)
        self.assertEqual((self.dev_fetches(), self.root_calls), ([], []))
        self.assertEqual(len(self.epr_calls("flow", "carry", "verify-grant")), 1, "the grant was read first")

    def test_b_nothing_network_bound_runs_before_the_ready_line_and_the_sweep_follows_the_refresh(self):
        out = io.StringIO()
        seen, order = [], []
        runner = self.runner

        def watching(argv, timeout=60, cwd=None, env=None):
            argv = [str(v) for v in argv]
            if argv[:4] == ["git", "-C", str(self.repo), "fetch"] or argv[:2] == ["git", "--no-optional-locks"]:
                seen.append((argv[3] if argv[1] == "-C" else "code-root",
                             "carry-watch: ready under grant" in out.getvalue()))
                order.append(("fetch" if argv[1] == "-C" else "ff", len(out.getvalue().splitlines())))
            return runner(argv, timeout=timeout, cwd=cwd, env=env)

        self.runner = watching
        self.foreign_receipt()
        with contextlib.redirect_stdout(out):
            code = W["cmd_carry_watch"](self.args(store_root=str(self.store_root), stasis_root=None),
                                        runner=watching, gate_runner=self.gate)
        lines = out.getvalue().splitlines()
        self.assertEqual(code, 0, lines)
        self.assertTrue(seen)
        self.assertEqual([what for what, ready in seen if not ready], [], seen)
        ready = lines.index(f"held-tool-watch carry-watch: ready under grant {GRANT}")
        swept = next(i for i, line in enumerate(lines) if "carry-foreign.json" in line)
        self.assertLess(ready, swept, lines)
        self.assertLess(swept, next(i for i, line in enumerate(lines) if " pass E=" in line), lines)
        # R4 M7: the start-up fetch, then the fast-forward's read of R, both after the ready line
        # and both before the sweep prints.
        fetch = next(at for kind, at in order if kind == "fetch")
        ff = next(at for kind, at in order if kind == "ff")
        self.assertLess(ready, fetch)
        self.assertLessEqual(fetch, ff)
        self.assertLessEqual(ff, swept, (order, lines))

    def test_b_a_refused_grant_fetches_nothing(self):
        self.verify = [self.read_refusal("grant has not expired")]
        code, lines = self.supervised()
        self.assertEqual((code, self.dev_fetches(), self.root_calls), (0, [], []), lines)

    def test_b_an_exception_in_the_start_refresh_after_ready_is_counted(self):
        def boom(_self, _exec_root):
            raise RuntimeError("a defect in the fast-forward")

        with mock.patch.object(W["CarryWatch"], "fast_forward_root", boom):
            with self.assertRaises(RuntimeError):
                self.supervised()
        self.assertEqual(self.abnormal(), "1")

    def test_e_start_up_residue_left_is_one_stable_line(self):
        receipt = self.foreign_receipt()
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertIn("held-tool-watch carry-watch: start-up residue left: 1 item(s) named above; "
                      "the watcher does not remove them", lines)
        receipt.unlink()
        _code, lines = self.supervised()
        self.assertFalse(any("residue left" in line for line in lines), lines)

    def test_c_abnormal_exits_after_ready_are_counted_and_the_third_stops_the_next_start(self):
        self.claim_refusal = "signer: this device stands on no roster"
        for count in (1, 2, 3):
            (self.status / W["DECLINE_LEDGER"]).unlink(missing_ok=True)  # the miss is offered again
            code, lines = self.supervised()
            self.assertEqual((code, self.abnormal()), (1, str(count)), lines)
        fetches = len(self.dev_fetches())
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        path = self.status / W["CARRY_ABNORMAL_FILE"]
        self.assertIn(f"held-tool-watch carry-watch: stopped: 3 consecutive abnormal exits after ready; "
                      f"exiting 0. Cure: read why above, then remove {path} and, if present, "
                      f"{self.status / W['CARRY_RUNNING_FILE']}", lines)
        self.assertEqual(len(self.dev_fetches()), fetches, "nothing ran after the stop line")

    def test_c_a_clean_pass_resets_the_count(self):
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("2\n")
        code, lines = self.supervised()
        self.assertEqual((code, self.abnormal()), (0, None), lines)

    def test_c_a_refresh_or_a_held_lock_is_not_abnormal(self):
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("1\n")
        self.root_heads = [self.exec_root, "f" * 40]
        code, _lines = self.supervised()
        self.assertEqual((code, self.abnormal()), (W["CARRY_REFRESH_EXIT"], "1"))
        holder = subprocess.Popen(
            [sys.executable, "-I", "-c",
             "import fcntl, os, sys\n"
             "fd = os.open(sys.argv[1], os.O_RDWR | os.O_CREAT, 0o644)\n"
             "fcntl.flock(fd, fcntl.LOCK_EX)\n"
             "print('held', flush=True)\n"
             "sys.stdin.read()\n", str(self.status / W["CARRY_LOCK"])],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        self.addCleanup(holder.stdout.close)
        self.addCleanup(holder.kill)
        self.assertEqual(holder.stdout.readline().strip(), "held")
        code, _lines = self.supervised()
        self.assertEqual((code, self.abnormal()), (3, "1"))

    def running(self):
        return (self.status / W["CARRY_RUNNING_FILE"]).exists()

    def test_r4_m1_a_start_fetch_that_times_out_is_a_failed_fetch_not_an_exit(self):
        pin = W["_pin_exec_root"]
        raised = []

        def times_out(repo, runner):
            if not raised:
                raised.append(1)
                raise subprocess.TimeoutExpired(["git", "fetch"], 120)
            return pin(repo, runner)

        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("1\n")
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_pin_exec_root": times_out}):
            code, lines = self.supervised(passes=1)
        self.assertEqual(code, 0, lines)
        self.assertIn("held-tool-watch carry-watch: no execution root at start: dev fetch failed: Command "
                      "'['git', 'fetch']' timed out after 120 seconds; the fast-forward is skipped, the passes "
                      "go on", lines)
        self.assertTrue(any(" pass E=" in line for line in lines), lines)
        self.assertEqual(self.abnormal(), None, "not counted, and the pass that read dev cleared the count")

    def test_r4_m2_the_start_record_lives_from_ready_to_every_orderly_end(self):
        during = []
        with mock.patch.object(W["CarryWatch"], "run_pass", lambda watch: during.append(self.running()) or "idle"):
            code, lines = self.supervised()
        self.assertEqual((code, during, self.running(), self.abnormal()), (0, [True], False, None), lines)

    def test_r4_m2_a_record_left_by_a_hard_death_is_one_abnormal_exit(self):
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("2\n")
        (self.status / W["CARRY_RUNNING_FILE"]).write_text("4242\n")
        code, lines = self.supervised()
        path = self.status / W["CARRY_RUNNING_FILE"]
        self.assertEqual(code, 0, lines)
        self.assertIn(f"held-tool-watch carry-watch: an earlier start left {path} (it never ended in order): "
                      f"one abnormal exit", lines)
        self.assertTrue(any("stopped: 3 consecutive abnormal exits" in line for line in lines), lines)
        self.assertEqual((self.abnormal(), self.running()), ("3", False))
        self.assertEqual(self.dev_fetches(), [])
        (self.status / W["CARRY_ABNORMAL_FILE"]).unlink()
        path.write_text("4242\n")
        code, lines = self.supervised()
        self.assertEqual((code, self.running(), self.abnormal()), (0, False, None), lines)

    def test_r4_m2_a_handled_signal_and_an_exit_4_remove_the_record_uncounted(self):
        def stopped(_watch):
            os.kill(os.getpid(), signal.SIGTERM)
            return "idle"

        with mock.patch.object(W["CarryWatch"], "run_pass", stopped):
            code, lines = self.supervised()
        self.assertEqual((code, self.running(), self.abnormal()), (128 + signal.SIGTERM, False, None), lines)
        self.root_heads = [self.exec_root, "f" * 40]
        code, lines = self.supervised(passes=3)
        self.assertEqual((code, self.running(), self.abnormal()), (W["CARRY_REFRESH_EXIT"], False, None), lines)

    def test_r4_m2_a_counted_abnormal_exit_is_counted_once(self):
        self.claim_refusal = "signer: this device stands on no roster"
        code, lines = self.supervised()
        self.assertEqual((code, self.abnormal(), self.running()), (1, "1", False), lines)

    def test_r4_m3_an_unreadable_or_bad_count_is_the_bound_reached(self):
        path = self.status / W["CARRY_ABNORMAL_FILE"]
        for case in ("x", "-1", "", "directory"):
            with self.subTest(case=case):
                self.calls.clear()
                if case == "directory":
                    path.mkdir()
                else:
                    path.write_text(case + "\n")
                code, lines = self.supervised()
                self.assertEqual(code, 0, lines)
                self.assertIn(f"held-tool-watch carry-watch: abnormal-exit count {path} is unreadable, not an "
                              f"integer or negative: read as the bound reached; exiting 0. Cure: read why above, "
                              f"then remove {path} and, if present, {self.status / W['CARRY_RUNNING_FILE']}",
                              lines)
                self.assertEqual(self.dev_fetches(), [])
                path.rmdir() if case == "directory" else path.unlink()

    def test_r4_m3_an_abnormal_exit_that_cannot_be_recorded_exits_0(self):
        path = self.status / W["CARRY_ABNORMAL_FILE"]
        (self.status / (W["CARRY_ABNORMAL_FILE"] + ".tmp")).mkdir()  # the write cannot land
        self.claim_refusal = "signer: this device stands on no roster"
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(any(line.startswith(f"held-tool-watch carry-watch: abnormal-exit count not recorded at "
                                            f"{path}: ") and line.endswith("; exiting 0 so a full disk ends the "
                                                                           "restart loop instead of hiding it")
                            for line in lines), lines)

        def boom(_watch):
            raise RuntimeError("a defect in the pass")

        with mock.patch.object(W["CarryWatch"], "run_pass", boom):
            with self.assertRaises(SystemExit) as stop:
                self.supervised()
        self.assertEqual((stop.exception.code, self.running()), (0, False))

    def test_r4_m3_a_left_record_over_a_bad_count_reaches_the_bound(self):
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("garbage\n")
        (self.status / W["CARRY_RUNNING_FILE"]).write_text("4242\n")
        code, lines = self.supervised()
        self.assertEqual((code, self.abnormal()), (0, "3"), lines)
        self.assertTrue(any("stopped: 3 consecutive abnormal exits" in line for line in lines), lines)

    def test_r4_m2_a_left_record_that_cannot_be_counted_exits_0(self):
        (self.status / W["CARRY_RUNNING_FILE"]).write_text("4242\n")
        (self.status / (W["CARRY_ABNORMAL_FILE"] + ".tmp")).mkdir()
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(lines[-1].endswith("; exiting 0 so a full disk ends the restart loop instead of hiding it"),
                        lines)
        self.assertEqual(self.dev_fetches(), [])

    def test_r4_m2_a_start_record_that_cannot_be_written_exits_0_after_ready(self):
        with self.record_open(refuse=True):
            code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(lines[-1].startswith("held-tool-watch carry-watch: start record not written (")
                        and lines[-1].endswith("); exiting 0, a hard death would go unseen"), lines)
        self.assertIn(f"held-tool-watch carry-watch: ready under grant {GRANT}", lines)
        self.assertEqual((self.abnormal(), self.running(), self.dev_fetches()), (None, False, []))

    def record_open(self, refuse=False, write=False, close=False):
        """The start record's open: refused, or created and then failing to write or to close."""
        real = open
        record = str(self.status / W["CARRY_RUNNING_FILE"])

        class Failing:
            def __init__(self, f):
                self.f = f

            def __enter__(self):
                return self

            def __exit__(self, *exc):
                self.f.close()
                if close:
                    raise OSError(28, "No space left on device")
                return False

            def write(self, text):
                if write:
                    raise OSError(28, "No space left on device")
                return self.f.write(text)

        def opened(path, mode="r", *rest, **kw):
            if str(path) == record and "w" in mode:
                if refuse:
                    raise PermissionError(13, "Permission denied", record)
                return Failing(real(path, mode, *rest, **kw))
            return real(path, mode, *rest, **kw)

        return mock.patch.dict(W["cmd_carry_watch"].__globals__, {"open": opened})

    def signal_in(self, phase, sig=signal.SIGTERM):
        """A supervisor's signal delivered during one start-up phase after the ready line."""
        g = W["cmd_carry_watch"].__globals__

        def kill(*_a, **_k):
            os.kill(os.getpid(), sig)
            raise AssertionError("the signal did not end the phase")

        if phase == "fetch":
            return mock.patch.dict(g, {"_pin_exec_root": kill})
        if phase == "fast-forward":
            return mock.patch.object(W["CarryWatch"], "fast_forward_root", lambda _w, _e: kill())
        if phase == "interrupt":
            def interrupted(*_a, **_k):
                raise KeyboardInterrupt
            return mock.patch.dict(g, {"_pin_exec_root": interrupted})
        return mock.patch.dict(g, {"_carry_start_sweep": kill})

    def test_r5_1_a_signal_during_the_start_fetch_fast_forward_or_sweep_is_an_orderly_end(self):
        before = (signal.getsignal(signal.SIGTERM), signal.getsignal(signal.SIGINT))
        for phase, sig in (("fetch", signal.SIGTERM), ("fast-forward", signal.SIGTERM), ("sweep", signal.SIGTERM),
                           ("fetch", signal.SIGINT), ("interrupt", signal.SIGINT)):
            with self.subTest(phase=phase, sig=sig.name):
                with self.signal_in(phase, sig):
                    code, lines = self.supervised()
                self.assertEqual((code, self.running(), self.abnormal()), (128 + sig, False, None), lines)
                self.assertIn(f"held-tool-watch carry-watch: ready under grant {GRANT}", lines)
                self.assertEqual(lines[-1], f"held-tool-watch carry-watch: received {sig.name}; exiting")
                self.assertEqual((signal.getsignal(signal.SIGTERM), signal.getsignal(signal.SIGINT)), before)
                code, lines = self.supervised()  # the next start counts nothing
                self.assertEqual((code, self.abnormal()), (0, None), lines)

    def test_r5_1_attended_a_sigint_before_the_pass_loop_is_still_a_keyboard_interrupt(self):
        def interrupted(_watch):
            os.kill(os.getpid(), signal.SIGINT)  # Python's own handler: no record, nothing converted
            raise AssertionError("the signal did not end the sweep")

        with (mock.patch.dict(W["cmd_carry_watch"].__globals__, {"_carry_start_sweep": interrupted}),
              self.assertRaises(KeyboardInterrupt)):
            self.run_watch()
        self.assertEqual((self.running(), self.abnormal()), (False, None))

    def test_r5_1_the_handlers_stay_until_the_record_is_removed_and_a_signal_there_never_interrupts(self):
        before = signal.getsignal(signal.SIGTERM)
        seen = []
        remove = W["CarryWatch"].remove_record

        def removing(watch):
            seen.append(signal.getsignal(signal.SIGTERM))
            os.kill(os.getpid(), signal.SIGTERM)  # arrives during the removal itself
            return remove(watch)

        for end in ("pass loop", "start-up refusal"):
            with self.subTest(end=end):
                seen.clear()
                refuse = "R is elsewhere" if end == "start-up refusal" else None  # exit 0 before any pass
                with (mock.patch.object(W["CarryWatch"], "run_pass", lambda _w: "idle"),
                      mock.patch.object(W["CarryWatch"], "fast_forward_root", lambda _w, _e: refuse),
                      mock.patch.object(W["CarryWatch"], "remove_record", removing)):
                    code, lines = self.supervised()
                self.assertEqual((code, self.running(), self.abnormal()), (0, False, None), lines)
                self.assertEqual(len(seen), 1, lines)
                if refuse:
                    self.assertEqual(lines[-1], f"held-tool-watch carry-watch: code root not fast-forwarded: "
                                                f"{refuse}; exiting 0 (no restart cures this)")
        self.assertIs(getattr(seen[0], "__func__", None), W["CarryWatch"].on_signal)
        self.assertEqual(signal.getsignal(signal.SIGTERM), before)

    def test_r5_3_a_record_already_gone_at_an_orderly_end_is_not_a_failed_removal(self):
        def gone(watch):
            os.remove(self.status / W["CARRY_RUNNING_FILE"])
            return "idle"

        with mock.patch.object(W["CarryWatch"], "run_pass", gone):
            code, lines = self.supervised()
        self.assertEqual((code, self.running(), self.abnormal()), (0, False, None), lines)
        self.assertFalse(any("could not be removed" in line for line in lines), lines)

    def test_r5_2_a_record_created_but_not_written_or_closed_is_removed(self):
        for failing in ("write", "close"):
            with self.subTest(failing=failing):
                with self.record_open(**{failing: True}):
                    code, lines = self.supervised()
                self.assertEqual(code, 0, lines)
                self.assertTrue(lines[-1].startswith("held-tool-watch carry-watch: start record not written ("),
                                lines)
                self.assertEqual((self.running(), self.abnormal(), self.dev_fetches()), (False, None, []))

    def test_r5_2_a_partial_record_that_cannot_be_removed_is_said(self):
        path = self.status / W["CARRY_RUNNING_FILE"]
        with (self.record_open(write=True),
              mock.patch.object(W["CarryWatch"], "remove_record", lambda _w: "denied")):
            code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertIn(f"held-tool-watch carry-watch: start record {path} could not be removed (denied); the "
                      f"next start will count it as one abnormal exit", lines)
        self.assertTrue(lines[-1].startswith("held-tool-watch carry-watch: start record not written ("), lines)
        self.assertEqual((self.running(), self.abnormal()), (True, None))

    def test_r5_3_a_record_not_removed_at_an_orderly_end_is_said_and_counted_by_the_next_start(self):
        path = self.status / W["CARRY_RUNNING_FILE"]
        with (mock.patch.object(W["CarryWatch"], "run_pass", lambda _w: "idle"),
              mock.patch.object(W["CarryWatch"], "remove_record", lambda _w: "denied")):
            code, lines = self.supervised()
        self.assertEqual((code, self.running(), self.abnormal()), (0, True, None), lines)
        self.assertEqual(lines[-1], f"held-tool-watch carry-watch: start record {path} could not be removed "
                                    f"(denied); the next start will count it as one abnormal exit")
        with mock.patch.object(W["CarryWatch"], "run_pass", lambda _w: "idle"):  # no pass clears the count
            code, lines = self.supervised()
        self.assertEqual((code, self.running(), self.abnormal()), (0, False, "1"), lines)
        self.assertIn(f"held-tool-watch carry-watch: an earlier start left {path} (it never ended in order): "
                      f"one abnormal exit", lines)

    def test_r5_3_a_left_record_that_cannot_be_removed_stops_every_start_counted_once(self):
        path = self.status / W["CARRY_RUNNING_FILE"]
        counter = self.status / W["CARRY_ABNORMAL_FILE"]
        path.mkdir()  # os.remove cannot remove it
        for prior, held in ((None, None), ("1", "1"), ("x", "3")):  # an unreadable count stays the bound
            if prior:
                counter.write_text(prior + "\n")
            for _start in range(2):
                code, lines = self.supervised()
                self.assertEqual((code, self.abnormal(), self.dev_fetches()), (0, held, []), lines)
                self.assertTrue(lines[-1].startswith(f"held-tool-watch carry-watch: stopped: {path} cannot be "
                                                     f"removed ("), lines)
                self.assertTrue(lines[-1].endswith(f") and is not counted while it stays; exiting 0. Cure: read "
                                                   f"why above, then remove {counter} and, if present, {path}"),
                                lines)
                self.assertNotIn(f"held-tool-watch carry-watch: ready under grant {GRANT}", lines)

    def test_r4_m4_a_pass_whose_fetch_failed_does_not_clear_the_count(self):
        (self.status / W["CARRY_ABNORMAL_FILE"]).write_text("2\n")
        self.dev_fetch = 1
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertTrue(any("no execution root this pass" in line for line in lines), lines)
        self.assertEqual(self.abnormal(), "2")

    def test_r4_s2_a_status_directory_inside_the_code_root_is_refused_before_the_lock(self):
        inside = self.repo / ".eprfs" / "status" / "stasis"
        code, lines = self.supervised(stasis_root=str(inside))
        self.assertEqual(code, 0, lines)
        self.assertEqual(lines, [f"held-tool-watch carry-watch: status directory {inside.parent} is inside the "
                                 f"code root {self.repo}; exiting 0"])
        self.assertFalse((inside.parent / W["CARRY_LOCK"]).exists())

    def test_r4_s3_path_entries_that_are_not_absolute_are_dropped_in_both_modes(self):
        for supervised in (True, False):
            with self.subTest(supervised=supervised):
                with mock.patch.dict(os.environ, {"PATH": os.pathsep.join(["bin", os.environ["PATH"], ""])}):
                    code, lines = self.supervised() if supervised else self.run_watch()
                    path = os.environ["PATH"]
                self.assertEqual(code, 0, lines)
                self.assertIn("held-tool-watch carry-watch: PATH entries that are not absolute dropped: "
                              "['bin', '']", lines)
                self.assertTrue(all(os.path.isabs(part) for part in path.split(os.pathsep)), path)

    def test_r4_s5_an_unreadable_identity_exits_1_before_ready(self):
        def unreadable(_watch):
            raise W["CodeRootUnreadable"]("config exited 128: fatal")

        with mock.patch.object(W["CarryWatch"], "root_identity", unreadable):
            code, lines = self.supervised()
        self.assertEqual(code, 1, lines)
        self.assertEqual(lines[-1], f"held-tool-watch carry-watch: code root {self.repo} identity unreadable: "
                                    f"config exited 128: fatal; not ready, exiting 1")
        self.assertEqual((self.running(), self.abnormal()), (False, None))

    def test_r4_s6_the_bin_lookup_runs_in_the_store(self):
        runner = self.runner
        asked = []

        def lookup(argv, timeout=60, cwd=None, env=None):
            if list(map(str, argv[:3])) == ["epr", "bin", "resolve"]:
                asked.append(str(cwd))
                return 0, json.dumps({"path": str(self.store / "epr" / "cid" / "epr")}), ""
            return runner(argv, timeout=timeout, cwd=cwd, env=env)

        self.runner = lookup
        code, lines = self.supervised(bin_store=None)
        self.assertEqual((code, asked), (0, [str(self.store_root)]), lines)

    def test_c_an_exception_after_ready_is_counted_and_one_before_is_not(self):
        def boom(_self):
            raise RuntimeError("a defect in the pass")

        with mock.patch.object(W["CarryWatch"], "run_pass", boom):
            with self.assertRaises(RuntimeError):
                self.supervised()
        self.assertEqual(self.abnormal(), "1")
        with mock.patch.object(W["CarryWatch"], "grant_answer", boom):
            with self.assertRaises(RuntimeError):
                self.supervised()
        self.assertEqual(self.abnormal(), "1")

    # ------------------------------------------------------------ F1: the follow barrier

    def test_f1_follow_after_refresh_before_pass_supervised(self):
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual([f["argv"][3] for f in self.follows], ["brit", "epr"])
        for follow in self.follows:
            argv = follow["argv"]
            self.assertEqual(argv[:3], [str(self.head), "bin", "--tool"])
            self.assertEqual(argv[4], "follow")
            self.assertEqual(argv[argv.index("--repo") + 1], str(self.repo))
            self.assertEqual(argv[argv.index("--health-repo") + 1], str(self.store_root))
            self.assertEqual(argv[argv.index("--restart-after") + 1], str(os.getpid()))
            self.assertEqual(follow["cwd"], str(self.store_root))
            self.assertGreaterEqual(follow["timeout"], 3600, "native budgets bound a build, not 60 s")
            self.assertEqual(follow["env"].get("RUSTUP_AUTO_INSTALL"), "0", "a follow downloads no toolchain")
        said = [i for i, line in enumerate(lines) if "carry-watch: follow " in line]
        ready = lines.index(f"held-tool-watch carry-watch: ready under grant {GRANT}")
        passed = next(i for i, line in enumerate(lines) if " pass E=" in line)
        self.assertTrue(said and ready < said[0] and said[-1] < passed, lines)
        first = next(i for i, c in enumerate(self.calls) if c["argv"][3:5] == ["brit", "follow"])
        self.assertEqual([c for c in self.calls[:first] if c["argv"][1:3] == ["capabilities", "--json"]], [])
        self.assertLess(self.calls.index(self.dev_fetches()[0]), first, "the refresh runs first")

    def test_f1_refusal_never_carries_supervised(self):
        cases = {
            "exit-0 refusal": ((0, json.dumps({"followed": False, "why": "R has local changes", "attempt": {
                "outcome": "refused", "kind": "checkout-dirty"}}), ""), 0, "checkout-dirty"),
            "REFUSED line": ((3, "", "REFUSED not-a-builder: this device does not build brit\n"), 0,
                             "not-a-builder"),
            "other refusal": ((2, "", "REFUSED git-unavailable: git exited 128\n"), 1, "git-unavailable"),
            "unreadable": ((0, "not json", ""), 1, "unreadable"),
            "no attempt": ((0, json.dumps({"followed": False, "why": "x"}), ""), 1, "unreadable"),
            "unchanged without a head": ((0, json.dumps({"followed": False, "why": "x", "attempt": {
                "outcome": "unchanged", "kind": "no-source-change"}}), ""), 1, "unreadable"),
            "unchanged, not said equal": ((0, json.dumps({"followed": False, "why": "x", "attempt": {
                "outcome": "unchanged", "kind": "unclassified", "head": CID_BRIT}}), ""), 1, "unreadable"),
        }
        for case, (reply, expected, kind) in cases.items():
            with self.subTest(case=case):
                self.calls.clear()
                self.follows.clear()
                self.follow_replies = {"brit": reply}
                code, lines = self.supervised()
                self.assertEqual(code, expected, lines)
                self.assertTrue(any(f"carry-watch: follow brit refused {kind}" in line and line.endswith("; no carry")
                                    for line in lines), lines)
                self.assertEqual([f["argv"][3] for f in self.follows], ["brit"], "epr is not followed")
                self.assertFalse(any(" pass E=" in line for line in lines), lines)
                self.assertEqual(self.granted_claims(), [])

    def test_f1_adoption_exits_4_supervised(self):
        new = self.store / "epr" / CID_OLD
        new.mkdir(parents=True)
        (new / "epr").write_text("#!/bin/sh\nexit 99\n")
        (new / "epr").chmod(0o755)

        def adopt(_waiting):
            (self.store / "epr" / "current.json").write_text(json.dumps({"cid": CID_OLD}))
            return 0, json.dumps({"followed": True, "cid": CID_OLD, "attempt": {
                "outcome": "landed", "head": CID_OLD}, "restart": {"outcome": "deferred"}}), ""
        self.follow_replies = {"epr": adopt}
        code, lines = self.supervised()
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertIn(f"held-tool-watch carry-watch: follow epr adopted {CID_OLD} (restart deferred)", lines)
        self.assertIn("refresh-generation tools ", lines[-1])
        self.assertIn("held-tool-watch carry-watch: device tools adopted; exiting 4 to run on them", lines)
        self.assertFalse(any(" pass E=" in line for line in lines), lines)
        self.assertEqual(self.granted_claims(), [])

    def test_f1_head_change_refreshes_a_pass_supervised(self):
        new = self.store / "epr" / CID_OLD
        new.mkdir(parents=True)
        (new / "epr").write_text("#!/bin/sh\nexit 99\n")
        (new / "epr").chmod(0o755)
        self.on_sleep = lambda: (self.store / "epr" / "current.json").write_text(json.dumps({"cid": CID_OLD}))
        code, lines = self.supervised(passes=3, every=1)
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertEqual(len([line for line in lines if " pass E=" in line]), 1, lines)
        self.assertIn(f"held-tool-watch carry-watch: device head is {new / 'epr'}, this watcher runs {self.head}; "
                      f"exiting 4 to refresh", lines)

    def test_f1_unfollowed_and_observed_never_carry_supervised(self):
        unfollowed = (0, json.dumps({"followed": False, "why": "this device does not follow bin:epr"}), "")
        observed = (0, json.dumps({"followed": False, "observed": CID_OLD, "mode": "observe",
                                   "attempt": {"outcome": "observed", "head": CID_NEW}}), "")
        for case, (tool, reply, line) in {
            "unfollowed": ("brit", unfollowed, "held-tool-watch carry-watch: follow brit: this device does not "
                                               "follow brit; no carry"),
            "observed": ("epr", observed, f"held-tool-watch carry-watch: follow epr observed {CID_OLD}: this device "
                                          "observes epr and adopts nothing, so its head is not shown to be R's; no "
                                          "carry this pass; exiting 0 (no restart cures this)"),
        }.items():
            with self.subTest(case=case):
                self.calls.clear()
                self.follows.clear()
                self.follow_replies = {tool: reply}
                code, lines = self.supervised()
                self.assertEqual(code, 0, lines)
                self.assertIn(line, lines)
                self.assertEqual([f["argv"][3] for f in self.follows], ["brit"] + (["epr"] if tool == "epr" else []))
                self.assertFalse(any(" pass E=" in line for line in lines), lines)
                self.assertEqual(self.granted_claims(), [])

    def test_f1_concurrent_brit_movement_never_carries_supervised(self):
        def brit_moves(_waiting):  # another session replaces Brit while epr follows
            self.set_head("brit", CID_BRIT2)
            return None
        cases = {
            # Brit unchanged, then replaced while epr follows; epr's own answer is unchanged.
            "moved during epr's follow": {"epr": lambda w: (brit_moves(w), self.fake_follow_default("epr"))[1]},
            # Brit's head committed, then its follow refused: a refusal after the head moved.
            "refused after commit": {"brit": lambda w: (brit_moves(w), (
                2, "", "REFUSED feedback-peer-moved: the peer moved under the landing\n"))[1]},
            # Brit answers unchanged at a head the store no longer holds.
            "answer not the store's": {"brit": (0, json.dumps({"followed": False, "why": "x", "attempt": {
                "outcome": "unchanged", "kind": "head-is-checkout", "head": CID_BRIT2}}), "")},
        }
        for case, replies in cases.items():
            with self.subTest(case=case):
                self.set_head("brit", CID_BRIT)
                self.calls.clear()
                self.follows.clear()
                self.follow_replies = replies
                code, lines = self.supervised()
                self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
                self.assertTrue(any(line.startswith(("held-tool-watch carry-watch: device brit head is ",
                                                     "held-tool-watch carry-watch: follow brit answered "
                                                     "unchanged at "))
                                    and line.endswith("during the follow barrier; no carry; exiting 4 to refresh")
                                    for line in lines), lines)
                self.assertFalse(any(" pass E=" in line for line in lines), lines)
                self.assertEqual(self.granted_claims(), [])

    def test_f1_unchanged_names_the_starting_head_supervised(self):
        """The re-check's sequence: Brit is A at the barrier's start; during its follow another
        session installs B and the answer reads unchanged/head-is-checkout at B. B was never
        compared with R: no carry, exit 4, and epr is not followed on it."""
        def replaced(_waiting):
            self.set_head("brit", CID_BRIT2)
            return 0, json.dumps({"followed": False, "why": "x", "attempt": {
                "outcome": "unchanged", "kind": "head-is-checkout", "head": CID_BRIT2}}), ""
        self.follow_replies = {"brit": replaced}
        code, lines = self.supervised()
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertIn(f"held-tool-watch carry-watch: follow brit answered unchanged at {CID_BRIT2}, not at "
                      f"{CID_BRIT}, its head at the barrier's start during the follow barrier; no carry; "
                      "exiting 4 to refresh", lines)
        self.assertEqual([f["argv"][3] for f in self.follows], ["brit"])
        self.assertFalse(any(" pass E=" in line for line in lines), lines)
        self.assertEqual(self.granted_claims(), [])

    def test_absent_tool_is_not_progress(self):
        self.on_sleep = lambda: self.set_head("brit", "baf" + "a" * 56)
        code, lines = self.supervised(passes=3, every=1)
        self.assertEqual(code, 4)
        self.assertNotIn("refresh-generation", lines[-1])

    def test_f1_brit_change_refreshes_a_pass_supervised(self):
        self.on_sleep = lambda: self.set_head("brit", CID_BRIT2)
        code, lines = self.supervised(passes=3, every=1)
        self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
        self.assertEqual(len([line for line in lines if " pass E=" in line]), 1, lines)
        self.assertIn(f"held-tool-watch carry-watch: device brit head is {CID_BRIT2}, not {CID_BRIT} since the "
                      "follow barrier; no carry; exiting 4 to refresh", lines)

    def test_f1_a_head_replaced_before_launch_starts_no_gate_and_exits_4(self):
        # After the pass's last pair check, another process replaces a device head; every check up to
        # the launch passes, and the launch check re-reads the pair.
        for tool, cid in (("epr", CID_EPR2), ("brit", CID_BRIT2)):
            with self.subTest(tool=tool):
                self.calls.clear()
                self.launch_refusals.clear()
                self.set_head("epr", CID_NEW)
                self.set_head("brit", CID_BRIT)
                start = self.tool_head(tool)
                fixture_gate = self.gate

                def gate(*args, tool=tool, cid=cid, **kwargs):
                    self.set_head(tool, cid)
                    return fixture_gate(*args, **kwargs)
                with mock.patch.object(self, "gate", gate):
                    code, lines = self.supervised()
                self.assertEqual(code, W["CARRY_REFRESH_EXIT"], lines)
                self.assertEqual(self.launch_refusals,
                                 [f"device {tool} head is {cid}, not {start} since the follow barrier"])
                self.assertEqual(self.gates(), [], "no gate started")
                self.assertIn("held-tool-watch carry-watch: a device head moved before the launch; the claim "
                              "is released at cleanup; exiting 4 to refresh", lines)
                self.assertEqual(len(self.releases()), 1, lines)

    def test_f1_the_gate_child_runs_the_verified_pair_when_the_heads_move_after_launch(self):
        # Every route a gate tool takes to Brit or epr (an inherited BRIT_BIN, PATH, `EPR_BIN || epr`)
        # reaches the releases the barrier verified, though both heads moved after the launch check.
        launcher = self.root / "launcher"
        launcher.mkdir()
        for tool in ("brit", "epr", "rakia"):  # stand-ins for bin-launch: they follow current.json
            store_tool = "epr" if tool == "epr" else "brit"
            (launcher / tool).write_text(
                f"#!/bin/sh\ncid=$(sed 's/.*\"cid\": *\"\\([^\"]*\\)\".*/\\1/' "
                f"'{self.store / store_tool / 'current.json'}')\nexec '{self.store / store_tool}'/$cid/{tool}\n")
            (launcher / tool).chmod(0o755)
        fixture_gate = self.gate
        self.head.write_text(f"#!/bin/sh\necho 'epr {CID_NEW}' >> '{self.ran}'\n")

        def gate(trusted, worktree, commit, project, env, deadline, stop_reason, runner=None,
                 launch_check=None):
            self.assertIsNone(launch_check())
            self.assertNotIn("EPR_PRODUCER_BIN", env, "an inherited override of a binary under test")
            self.assertEqual(env.get("GATE_GRADE"), "off", "the grade line reads the device head")
            self.set_head("brit", CID_BRIT2)
            self.set_head("epr", CID_EPR2)
            # What gate tools run: resolveBin's `BRIT_BIN` else PATH, the build-ref and oracle names,
            # and a session act's `EPR_BIN || 'epr'`.
            subprocess.run(["sh", "-c", '"${BRIT_BIN:-brit}" && "${BRIT_BUILD_REF_BIN:-brit-build-ref}" '
                                        '&& rakia && "${EPR_BIN:-epr}"'],
                           env=env, check=True, timeout=30)
            return fixture_gate(trusted, worktree, commit, project, env, deadline, stop_reason, runner=runner)
        inherited = {"PATH": f"{self.bin}{os.pathsep}{launcher}{os.pathsep}{os.environ['PATH']}",
                     "BRIT_BIN": str(self.store / "brit" / CID_BRIT2 / "brit"),
                     "EPR_PRODUCER_BIN": str(self.store / "epr" / CID_EPR2 / "epr")}
        with mock.patch.object(self, "gate", gate), mock.patch.dict(os.environ, inherited):
            code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.ran.read_text().splitlines(),
                         [f"brit {CID_BRIT}", f"brit-build-ref {CID_BRIT}", f"rakia {CID_BRIT}",
                          f"epr {CID_NEW}"])
        self.assertTrue(any(f" device tools brit={CID_BRIT} epr={CID_NEW}" in line and " pass E=" in line
                            for line in lines), lines)
        # The key was read under the same lookup: the closure's `brit` is the verified release.
        [closure] = [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                     and "HELD_TOOL_CARRY_COMMIT" in (c["env"] or {})]
        self.assertNotIn("BRIT_BIN", closure["env"])
        self.assertEqual(closure["env"]["BRIT_PIN_CID"], CID_BRIT)
        self.assertEqual(shutil.which("brit", path=closure["env"]["PATH"]),
                         str(self.store / "brit" / CID_BRIT / "brit"))
        self.assertTrue(any(line.endswith(f"device brit head is {CID_BRIT2}, not {CID_BRIT} after the launch")
                            for line in lines), lines)
        self.assertTrue(any(line.endswith(f"the gate ran brit={CID_BRIT} epr={CID_NEW}") for line in lines), lines)

    def test_f1_a_brit_name_shadowed_before_the_verified_release_declines(self):
        (self.bin / "rakia").write_text("#!/bin/sh\nexit 0\n")
        (self.bin / "rakia").chmod(0o755)
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.declined(), ["exec-root"], lines)
        self.assertEqual(self.gates(), [])
        self.assertTrue(any(f"tools: rakia resolves to {self.bin / 'rakia'} before the verified release "
                            f"{CID_BRIT}" in line for line in lines), lines)

    def test_f1_a_gate_resolving_a_tool_through_the_device_head_is_declined(self):
        self.verify = [self.verified(projects=["eprfs", "schema-dna", "agentic-tools"])]
        self.misses = [self.miss(project="agentic-tools")]
        code, lines = self.supervised()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.declined(), ["exec-root"], lines)
        self.assertEqual((self.gates(), self.granted_claims()), ([], []), "nothing runs, nothing is claimed")
        self.assertTrue(any(line.endswith("declined exec-root: the gate's recipe resolves a tool through the "
                                          "device head (device-epr.mjs), which the carry's pin does not reach")
                            for line in lines), lines)

    def fake_follow_default(self, tool):
        return (0, json.dumps({"followed": False, "why": "no source change", "attempt": {
            "outcome": "unchanged", "kind": "no-source-change", "head": self.tool_head(tool)}}), "")


class NotPublishedArgvTest(unittest.TestCase):
    """Slice (c): the record verb's notPublished word is the settle outcome's, and a published or
    stopped run's record carries none."""

    def test_each_unpublished_settle_maps_to_one_word_and_a_published_run_names_none(self):
        self.assertEqual(W["SETTLE_NOT_PUBLISHED"], {"decline": "no-stage", "veto": "no-stage",
                                                     "withheld": "end-check",
                                                     "unpublished": "publish-failed"})
        for kind in ("published", None, "not-run"):
            argv = W["_carrier_record_argv"]("epr", "/r", "c", "p", "k", "x", 0, "t", None, None,
                                             not_published=W["SETTLE_NOT_PUBLISHED"].get(kind))
            self.assertNotIn("--not-published", argv, kind)
        argv = W["_carrier_record_argv"]("epr", "/r", "c", "p", "k", "x", 0, "t", None, None,
                                         not_published="end-check")
        self.assertEqual(argv[argv.index("--not-published") + 1], "end-check")


class CarriedGradeOffKeyTest(unittest.TestCase):
    """F1: the carried child runs with GATE_GRADE=off, and that does not move its closure key: the
    key is computed with the variable unset and off, by the watcher's own closure program, for one
    gate project of this checkout at HEAD."""

    def test_grade_off_leaves_the_closure_key_unchanged(self):
        for tool in ("node", "brit", "git"):
            if not shutil.which(tool):
                self.skipTest(f"{tool} is not on PATH")
        self.assertEqual(W["_carry_gate_env"]("/nonexistent/epr")["GATE_GRADE"], "off")
        root = W["REPO_ROOT"]
        code, out, err = W["run_command"](["git", "-C", root, "rev-parse", "HEAD"], timeout=30)
        self.assertEqual(code, 0, err)
        base = {k: v for k, v in os.environ.items() if k not in ("GATE_GRADE", "GATE_EVIDENCE")}
        keys = {label: W["recompute_closure"](root, root, out.strip(), "schema-dna", timeout=300,
                                              base_env=env)
                for label, env in (("unset", base), ("off", dict(base, GATE_GRADE="off")))}
        self.assertRegex(keys["unset"], r"^[0-9a-f]{64}$")
        self.assertEqual(keys["off"], keys["unset"])


class GateShapedPreLaunchKeyTest(unittest.TestCase):
    """Slice (b): before launch the watcher keys the candidate exactly as the carried gate will
    (gate-runner's gateEvidence call: its child env, no carry execution env) and compares that key with
    the announced one, so a device whose gate would key otherwise declines in seconds. Attempt 1 of
    carry-trial-7 (no RUSTUP_HOME in the watcher) ran a green 1110 s gate whose key no claim named.
    The announced key here is the lander's, read the gate's way by this test's own program."""

    LANDER = r"""
import { pathToFileURL } from 'url';
const root = process.argv[1];
const load = p => import(pathToFileURL(`${root}/${p}`).href);
const { loadGateRegistry } = await load('genesis/orchestrator/pipeline-registry.mjs');
const { gateChildEnv } = await load('genesis/orchestrator/gate-runner.mjs');
const { gateEvidence } = await load('genesis/orchestrator/gate-evidence.mjs');
const project = loadGateRegistry(root).get('eprfs');
const env = gateChildEnv(project, process.env, root, { warn: () => {} });
delete env.GATE_EVIDENCE;
let cargoEnv = {}; try { cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}'); } catch {}
const commit = process.argv[2];
process.stdout.write(gateEvidence(project, { env, root, commit, cargoEnv, warn: () => {} }).key || '');
"""

    def _base_env(self):
        return {k: v for k, v in os.environ.items() if k not in ("GATE_EVIDENCE", "RUSTUP_TOOLCHAIN")}

    def _setup(self):
        for tool in ("node", "brit", "git", "rustup"):
            if not shutil.which(tool):
                self.skipTest(f"{tool} is not on PATH")
        root = W["REPO_ROOT"]
        code, out, err = W["run_command"](["git", "-C", root, "status", "--porcelain"], timeout=30)
        if code != 0 or out.strip():
            self.skipTest("the checkout is not clean, so the eprfs source closure is dirty")
        code, out, err = W["run_command"](["git", "-C", root, "rev-parse", "HEAD"], timeout=30)
        self.assertEqual(code, 0, err)
        head = out.strip()
        code, announced, err = W["run_command"](
            ["node", "--input-type=module", "-e", self.LANDER, root, head], timeout=300, env=self._base_env())
        self.assertEqual(code, 0, err)
        self.assertRegex(announced, r"^[0-9a-f]{64}$")
        return root, head, announced

    def test_the_watcher_names_the_key_the_gate_computes(self):
        root, head, announced = self._setup()
        # The watcher passes the code root's committed cargo config, as its own callers do. Without
        # it cargo in the private directory cannot resolve the `elohim` registry, the native
        # evaluator falls back to the whole checkout, and the gate then declines the key.
        computed = W["recompute_closure"](root, root, head, "eprfs", timeout=300, base_env=self._base_env(),
                                          cargo_config=W["_committed_cargo_config"](root, head, W["run_command"]))
        self.assertEqual(computed, announced)

    def test_without_rustup_home_the_watcher_still_names_the_gate_key_of_that_environment(self):
        """Since the native evaluator runs under the gate's pinned toolchain (gate-source-state.mjs,
        landed in the same batch), a missing rustup home no longer has to change the key, so this
        cannot assert a difference. What holds on every device: under one environment the watcher
        names the key the gate computes under that same environment, or declines before launch."""
        root, head, _ = self._setup()
        # Vary only the rustup override. HOME also locates the device's epr and Brit
        # launchers; moving it made this test exercise a device with no installed head.
        env = self._base_env()
        env.pop("RUSTUP_HOME", None)
        code, gate_key, err = W["run_command"](
            ["node", "--input-type=module", "-e", self.LANDER, root, head], timeout=300, env=env)
        try:
            computed = W["recompute_closure"](root, root, head, "eprfs", timeout=300, base_env=env,
                                              cargo_config=W["_committed_cargo_config"](root, head, W["run_command"]))
        except W["GateKeyDiffers"]:
            self.assertEqual(code, 0, err)
            self.assertEqual(gate_key, "")
            return
        self.assertEqual(code, 0, err)
        self.assertEqual(computed, gate_key)

    def test_a_program_without_a_gate_key_declines_and_a_differing_start_key_is_named(self):
        start, gate = "a" * 64, "b" * 64
        runner = lambda argv, **kw: (0, json.dumps({"key": start, "line": "", "gateKey": None,
                                                     "gateLine": "rustc unavailable", "differs": []}), "")
        with self.assertRaises(W["GateKeyDiffers"]) as raised:
            W["recompute_closure"](W["REPO_ROOT"], W["REPO_ROOT"], "f" * 40, "eprfs", runner)
        self.assertIn("rustc unavailable", str(raised.exception))
        runner = lambda argv, **kw: (0, json.dumps({"key": start, "line": "", "gateKey": gate,
                                                     "gateLine": "", "differs": ["native"]}), "")
        computed = W["recompute_closure"](W["REPO_ROOT"], W["REPO_ROOT"], "f" * 40, "eprfs", runner)
        self.assertEqual(computed, gate)
        self.assertEqual(computed.detail(), f"; start check {start[:12]}, fields differ: native")


class DeviceHeadGatesTest(unittest.TestCase):
    """CARRY_DEVICE_HEAD_GATES is exactly the gate projects whose recipe reaches device-epr.mjs: in its
    own body, through a script its body names that statically imports device-epr.mjs, or through a
    recipe it depends on or names in a `just` call. Fails when a gate recipe starts resolving a tool
    through the device head and the watcher would still carry it.

    A tripwire, not a proof. It follows recipe text, dependencies, `just` calls and one level of static
    import from the scripts a recipe names. It does not follow a script's own imports further, dynamic
    imports, or what a spawned program (cargo test, pnpm, a Python suite) goes on to run, so a gate
    that reaches the device head that way is not caught here."""

    # The gate runner's own device-head act is exempt (pin_verified_tools): the verdict crossing
    # (emitGateVerdict), which feeds no gate step and cannot change the verdict, ruled 2026-12-04. Its
    # grade-line reads are switched off in a carried child (GATE_GRADE=off) and its reuse-path reads
    # do not run there. So a recipe that names the runner (`gate`, `test`, `status`) is not counted.
    ACCEPTED = frozenset({"genesis/orchestrator/gate-runner.mjs"})
    IMPORT = re.compile(r"""(?:\bfrom\s*|\bimport\s*\(?\s*)['"]([^'"]+)['"]""")

    @staticmethod
    def recipes(justfile):
        dump = subprocess.run(["just", "--justfile", str(justfile), "--working-directory",
                               str(justfile.parent), "--dump", "--dump-format", "json"],
                              capture_output=True, text=True, timeout=60, check=True)
        return json.loads(dump.stdout)["recipes"]

    @staticmethod
    def lines(recipe):
        """Each body line's text; an interpolation (`{{justfile_directory()}}` and the like) is dropped,
        so a path written after one reads from the justfile's directory."""
        return ["".join(part for part in line if isinstance(part, str)) for line in recipe["body"]]

    @classmethod
    def imports_device_head(cls, directory, repo, recipe):
        """One level: a .mjs/.js script the body names whose own source statically imports
        device-epr.mjs."""
        for line in cls.lines(recipe):
            for named in re.findall(r"[\w./-]+\.m?js\b", line):
                script = (directory / named.lstrip("/")).resolve()
                try:
                    if str(script.relative_to(repo)) in cls.ACCEPTED:
                        continue
                    source = script.read_text(errors="replace")
                except (ValueError, OSError):
                    continue
                if any(os.path.basename(spec) == "device-epr.mjs" for spec in cls.IMPORT.findall(source)):
                    return True
        return False

    @classmethod
    def reaching(cls, recipes, directory, repo):
        reach = {name for name, recipe in recipes.items()
                 if any("device-epr.mjs" in line for line in cls.lines(recipe))
                 or cls.imports_device_head(directory, repo, recipe)}
        while True:
            more = {name for name, recipe in recipes.items() if name not in reach and (
                any(dep.get("recipe") in reach for dep in recipe.get("dependencies") or [])
                or any(re.search(rf"\bjust\b.*\b{re.escape(other)}\b", line)
                       for line in cls.lines(recipe) for other in reach))}
            if not more:
                return reach
            reach |= more

    def test_a_recipe_naming_a_script_that_imports_the_resolver_is_caught(self):
        if not shutil.which("just"):
            self.skipTest("just is not on PATH")
        root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, root, True)
        (root / "tools").mkdir()
        (root / "tools/reads-head.mjs").write_text("import { deviceEpr } from './device-epr.mjs';\n")
        (root / "tools/plain.mjs").write_text("import { join } from 'node:path';\n")
        (root / "justfile").write_text(
            "_gate-a:\n    node tools/reads-head.mjs\n"
            "_gate-b:\n    node \"{{justfile_directory()}}/tools/reads-head.mjs\"\n"
            "_gate-c:\n    node tools/plain.mjs\n"
            "_gate-d: _gate-a\n    true\n"
            "_gate-e:\n    just _gate-b\n")
        self.assertEqual(self.reaching(self.recipes(root / "justfile"), root, root),
                         {"_gate-a", "_gate-b", "_gate-d", "_gate-e"})

    def test_the_set_is_every_gate_whose_recipe_reaches_the_device_head(self):
        if not shutil.which("just"):
            self.skipTest("just is not on PATH")
        root = Path(W["REPO_ROOT"])
        listing = subprocess.run(["node", str(root / "genesis/orchestrator/gate-runner.mjs"), "--list"],
                                 capture_output=True, text=True, timeout=120, check=True, cwd=root)
        found, files = set(), {}
        for row in listing.stdout.splitlines():
            project, directory, how = row.split("\t")
            kind, _, recipe = how.partition(":")
            if kind == "root-just":
                justfile = root / "justfile"
            elif kind == "just":
                justfile = root / directory / "justfile"
            else:
                continue
            if justfile not in files:
                files[justfile] = self.reaching(self.recipes(justfile), justfile.parent, root.resolve())
            if recipe in files[justfile]:
                found.add(project)
        self.assertIn("agentic-tools", found, "the derivation still sees today's case")
        self.assertEqual(found, set(W["CARRY_DEVICE_HEAD_GATES"]))


class RunFollowTest(unittest.TestCase):
    """F1: a follow that outlives its backstop leaves nothing running: its whole process group,
    a grandchild included, is killed before the timeout propagates."""

    def test_timeout_leaves_no_child(self):
        root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, root, True)
        pidfile = root / "grandchild"
        argv = ["sh", "-c", f"sleep 60 & echo $! > {pidfile}; wait"]
        waited = []
        began = time.monotonic()
        # The backstop is long enough for a loaded machine to start the child and its grandchild;
        # the bounds below only say how long a hung run takes to fail.
        with self.assertRaises(subprocess.TimeoutExpired):
            W["run_follow"](argv, 10.0, str(root), {"PATH": "/usr/bin:/bin"}, waited.append, every=0.2)
        self.assertLess(time.monotonic() - began, 60)
        self.assertTrue(waited, "the wait was said while it lasted")
        self.assertTrue(pidfile.exists(), "the follow started its grandchild within the backstop")
        grandchild = int(pidfile.read_text())

        def gone(pid):
            try:
                with open(f"/proc/{pid}/stat") as f:
                    return f.read().rsplit(")", 1)[1].split()[0] == "Z"
            except (FileNotFoundError, ProcessLookupError):
                # Reaped between the open and the read: /proc answers ESRCH, and it is gone.
                return True
        deadline = time.monotonic() + 30
        while not gone(grandchild) and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertTrue(gone(grandchild), "the follow's grandchild still runs")


class EnrolledCodeRoot(HeldToolTestCase):
    """A real store S on dev and R, its linked worktree on carry/root, enrolled and one commit
    behind S's tip."""

    def setUp(self):
        super().setUp()
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(os.path.realpath(tmp.name))
        self.env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        self.env.update(GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid", GIT_COMMITTER_NAME="t",
                        GIT_COMMITTER_EMAIL="t@example.invalid", GIT_CONFIG_NOSYSTEM="1",
                        GIT_CONFIG_GLOBAL=str(self.root / "gitconfig"), HOME=str(self.root))
        self.store = self.root / "store"
        self.vcs("init", "-q", "-b", "dev", str(self.store))
        (self.store / "a.txt").write_text("a\n")
        (self.store / "keep.txt").write_text("keep\n")
        self.vcs("-C", self.store, "add", ".")
        self.vcs("-C", self.store, "commit", "-q", "-m", "a")
        self.base = self.rev(self.store)
        self.code = self.store / ".worktrees" / "carry-root"
        self.vcs("-C", self.store, "worktree", "add", "-q", "-b", "carry/root", str(self.code), self.base)
        (self.store / "a.txt").write_text("b\n")
        self.vcs("-C", self.store, "commit", "-q", "-am", "b")
        self.tip = self.rev(self.store)
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], str(self.code))
        self.lines = []

    def vcs(self, *argv):
        result = subprocess.run(["git", *map(str, argv)], env=self.env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def rev(self, where):
        return self.vcs("-C", where, "rev-parse", "HEAD").strip()

    def call(self, argv, timeout=60, cwd=None, env=None):
        # The watcher's read environment drops GIT_*; the throwaway global config stays this test's.
        return W["run_command"](argv, timeout=timeout, cwd=cwd, env=None if env is None else dict(env, **{
            k: v for k, v in self.env.items() if k.startswith("GIT_CONFIG") or k == "HOME"}))


class SupervisedCodeRootFastForwardTest(EnrolledCodeRoot):
    """C3 R2 (4) against a real repository: R, a linked worktree of the store on carry/root, moves to
    E only when every condition holds; each refusal leaves R's HEAD where it was."""

    def forward(self, code_root=None, runner=None, store=None):
        args = SimpleNamespace(grant=GRANT, store_root=str(store or self.store),
                               repo_root=str(code_root or self.code), stasis_root=None, now=None)
        watch = W["CarryWatch"](args, runner or self.call, None, say=self.lines.append)
        return watch.root_identity() or watch.fast_forward_root(self.tip)  # as the start runs them

    def refused(self, says, code_root=None, runner=None):
        why = self.forward(code_root, runner)
        self.assertIsNotNone(why)
        self.assertIn(says, why)
        self.assertEqual(self.rev(self.code), self.base, why)

    def test_an_enrolled_clean_root_fast_forwards_to_e_and_says_so(self):
        self.assertIsNone(self.forward(), self.lines)
        self.assertEqual(self.rev(self.code), self.tip)
        self.assertEqual(self.lines, [f"held-tool-watch carry-watch: code root {self.code} fast-forwarded "
                                      f"{self.base} -> {self.tip}"])
        self.assertIsNone(self.forward(), "a root at E needs nothing")

    def test_an_unenrolled_root_is_refused(self):
        self.vcs("-C", self.store, "config", "--unset-all", W["CARRY_ROOT_KEY"])
        self.refused("is not enrolled as a carry code root")

    def test_a_root_on_another_branch_is_refused(self):
        self.vcs("-C", self.code, "switch", "-q", "-c", "elsewhere")
        self.refused(f"is not on {W['CARRY_ROOT_BRANCH']}")

    def test_changed_tracked_bytes_or_index_are_refused(self):
        (self.code / "keep.txt").write_text("changed\n")
        self.refused("index or tracked files are not clean")
        self.vcs("-C", self.code, "add", "keep.txt")
        self.refused("index or tracked files are not clean")

    def test_an_operation_or_lock_in_progress_is_refused(self):
        admin = Path(self.vcs("-C", self.code, "rev-parse", "--absolute-git-dir").strip())
        for name in ("index.lock", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge",
                     "rebase-apply", "sequencer", "BISECT_START", "BISECT_HEAD"):
            with self.subTest(name=name):
                (admin / name).write_text("x\n")
                try:
                    self.refused(f"{admin / name} exists")
                finally:
                    (admin / name).unlink()

    def test_a_head_that_is_not_an_ancestor_of_e_is_refused(self):
        (self.code / "keep.txt").write_text("local\n")
        self.vcs("-C", self.code, "commit", "-q", "-am", "local")
        local = self.rev(self.code)
        why = self.forward()
        self.assertIn(f"HEAD {local} is not an ancestor of E={self.tip}", why or "")
        self.assertEqual(self.rev(self.code), local)

    def test_the_main_checkout_or_another_repositorys_worktree_is_refused(self):
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], str(self.store))
        self.vcs("-C", self.store, "switch", "-q", "--detach", self.base)
        # R4 M6: R = S is refused first; the main checkout as R under a linked store is not linked.
        self.assertIn(f"{self.store} is the store itself", self.forward(self.store) or "")
        why = self.forward(self.store, store=self.code)
        self.assertIn(f"{self.store} is not a linked worktree", why or "")
        other = self.root / "other"
        self.vcs("init", "-q", "-b", "dev", str(other))
        (other / "x").write_text("x\n")
        self.vcs("-C", other, "add", ".")
        self.vcs("-C", other, "commit", "-q", "-m", "x")
        linked = other / ".worktrees" / "carry-root"
        self.vcs("-C", other, "worktree", "add", "-q", "-b", "carry/root", str(linked))
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], str(linked))
        self.refused(f"is not a linked worktree of the store {self.store}", code_root=linked)

    def test_no_hook_runs_during_the_fast_forward(self):
        hooks = self.root / "hooks"
        hooks.mkdir()
        (hooks / "post-merge").write_text(f"#!/bin/sh\ntouch {self.root / 'hook-ran'}\n")
        (hooks / "post-merge").chmod(0o755)
        self.vcs("-C", self.store, "config", "core.hooksPath", str(hooks))
        self.assertIsNone(self.forward(), self.lines)
        self.assertEqual(self.rev(self.code), self.tip)
        self.assertFalse((self.root / "hook-ran").exists())

    def test_head_is_verified_after_the_fast_forward(self):
        def merge_does_nothing(argv, timeout=60, cwd=None, env=None):
            if "merge" in argv and "--ff-only" in argv:
                return 0, "", ""
            return self.call(argv, timeout=timeout, cwd=cwd, env=env)
        self.refused(f"HEAD is not E={self.tip} after the fast-forward", runner=merge_does_nothing)


    def test_a_main_checkout_with_a_separate_git_dir_is_not_a_linked_worktree(self):
        separate = self.root / "separate"
        self.vcs("init", "-q", "-b", "dev", "--separate-git-dir", str(self.root / "separate.git"), str(separate))
        (separate / "x").write_text("x\n")
        self.vcs("-C", separate, "add", ".")
        self.vcs("-C", separate, "commit", "-q", "-m", "x")
        self.vcs("-C", separate, "config", "--add", W["CARRY_ROOT_KEY"], str(separate))
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(separate),
                               stasis_root=None, now=None)
        why = W["CarryWatch"](args, self.call, None, say=self.lines.append).root_identity()
        self.assertIn(f"{separate} is not a linked worktree", why or "")

    def test_a_relative_enrolment_does_not_count(self):
        self.vcs("-C", self.store, "config", "--unset-all", W["CARRY_ROOT_KEY"])
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], ".worktrees/carry-root")
        here = os.getcwd()
        os.chdir(self.store)
        self.addCleanup(os.chdir, here)
        self.refused("is not enrolled as a carry code root")

    def test_a_failed_merge_is_said_as_such(self):
        def merge_fails(argv, timeout=60, cwd=None, env=None):
            if "merge" in argv and "--ff-only" in argv:
                return 1, "", "fatal: not possible to fast-forward"
            return self.call(argv, timeout=timeout, cwd=cwd, env=env)
        self.refused("fast-forward failed: fatal: not possible to fast-forward", runner=merge_fails)

    def test_identity_is_checked_when_the_root_is_already_at_e(self):
        # Follow-up A: nothing has to move, and the root is still refused unless it is the enrolled
        # carry root on carry/root; the fast-forward alone would have said nothing.
        self.assertIsNone(self.forward(), self.lines)
        self.assertEqual(self.rev(self.code), self.tip)
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(self.code),
                               stasis_root=None, now=None)
        watch = W["CarryWatch"](args, self.call, None, say=self.lines.append)
        self.assertIsNone(watch.root_identity())
        self.vcs("-C", self.store, "config", "--unset-all", W["CARRY_ROOT_KEY"])
        self.assertIn("is not enrolled as a carry code root", watch.root_identity() or "")
        self.assertIsNone(watch.fast_forward_root(self.tip))
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], str(self.code))
        self.vcs("-C", self.code, "switch", "-q", "-c", "elsewhere")
        self.assertIn(f"is not on {W['CARRY_ROOT_BRANCH']}", watch.root_identity() or "")

    def test_a_dot_git_file_naming_no_gitdir_is_not_a_linked_worktree(self):
        bogus = self.root / "bogus"
        bogus.mkdir()
        (bogus / ".git").write_text("not a gitdir line\n")
        self.vcs("-C", self.store, "config", "--add", W["CARRY_ROOT_KEY"], str(bogus))
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(bogus),
                               stasis_root=None, now=None)
        watch = W["CarryWatch"](args, self.call, None, say=self.lines.append)
        said = f"{bogus} is not a linked worktree (its .git names no gitdir)"
        self.assertEqual(watch.root_identity(), said)
        with mock.patch.object(W["CarryWatch"], "root_head", lambda _watch: self.base):
            self.assertEqual(watch.fast_forward_root(self.tip), said, "the fast-forward reads it the same way")

    def test_r4_m5_a_bisect_without_checkout_is_refused(self):
        self.vcs("-C", self.code, "bisect", "start", "--no-checkout")
        admin = Path(self.vcs("-C", self.code, "rev-parse", "--absolute-git-dir").strip())
        self.assertEqual(self.vcs("-C", self.code, "symbolic-ref", "HEAD").strip(), W["CARRY_ROOT_BRANCH"])
        self.refused(f"{admin / 'BISECT_START'} exists")

    def test_r4_m5_an_ignored_file_e_starts_tracking_is_never_overwritten(self):
        (self.store / "gen.txt").write_text("from dev\n")
        self.vcs("-C", self.store, "add", "gen.txt")
        self.vcs("-C", self.store, "commit", "-q", "-m", "gen")
        self.tip = self.rev(self.store)
        (self.store / ".git" / "info").mkdir(exist_ok=True)
        (self.store / ".git" / "info" / "exclude").write_text("gen.txt\n")
        (self.code / "gen.txt").write_text("local and ignored\n")
        self.refused("fast-forward failed: ")
        self.assertEqual((self.code / "gen.txt").read_text(), "local and ignored\n")

    def test_r4_m6_enrolment_is_read_from_the_common_config_file_only(self):
        self.vcs("-C", self.store, "config", "--unset-all", W["CARRY_ROOT_KEY"])
        self.vcs("config", "--global", "--add", W["CARRY_ROOT_KEY"], str(self.code))
        self.refused("is not enrolled as a carry code root")
        self.vcs("config", "--global", "--unset-all", W["CARRY_ROOT_KEY"])
        self.vcs("-C", self.store, "config", "extensions.worktreeConfig", "true")
        self.vcs("-C", self.code, "config", "--worktree", "--add", W["CARRY_ROOT_KEY"], str(self.code))
        self.assertIn(str(self.code), self.vcs("-C", self.code, "config", "--get-all", W["CARRY_ROOT_KEY"]))
        self.refused("is not enrolled as a carry code root")

    def test_r4_m6_a_code_root_that_is_the_store_itself_is_refused(self):
        # S itself a linked worktree, enrolled and on carry/root: every other check would pass.
        why = self.forward(self.code, store=self.code)
        self.assertEqual(why, f"{self.code} is the store itself, not a linked worktree of it")

    def test_r4_s1_the_admin_directory_is_a_registered_worktree_with_a_back_link(self):
        admin = Path(self.vcs("-C", self.code, "rev-parse", "--absolute-git-dir").strip())
        link = (admin / "gitdir").read_text()
        (admin / "gitdir").write_text(str(self.root / "elsewhere" / ".git") + "\n")
        self.refused("is not a registered worktree of the store")
        (admin / "gitdir").write_text(link)
        outside = self.root / "outside-admin"
        shutil.copytree(admin, outside)
        (outside / "commondir").write_text(str(self.store / ".git") + "\n")
        (self.code / ".git").write_text(f"gitdir: {outside}\n")
        self.refused("is not a registered worktree of the store")

    def test_r4_s5_a_failed_identity_read_is_an_error_not_a_refusal(self):
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(self.code),
                               stasis_root=None, now=None)
        for verb in ("config", "symbolic-ref"):
            with self.subTest(verb=verb):
                def failing(argv, timeout=60, cwd=None, env=None, verb=verb):
                    if verb in argv:
                        return 128, "", "fatal: unreadable"
                    return self.call(argv, timeout=timeout, cwd=cwd, env=env)
                watch = W["CarryWatch"](args, failing, None, say=self.lines.append)
                with self.assertRaises(W["CodeRootUnreadable"]) as raised:
                    watch.root_identity()
                self.assertIn(f"{verb} exited 128: fatal: unreadable", str(raised.exception))

    def test_r5_4_a_filesystem_error_reading_the_link_or_back_link_is_an_error(self):
        admin = Path(self.vcs("-C", self.code, "rev-parse", "--absolute-git-dir").strip())
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(self.code),
                               stasis_root=None, now=None)
        for target in (admin / "gitdir", self.code / ".git"):
            with self.subTest(target=target.name):
                saved = target.read_text()
                target.unlink()
                loop = target.with_name(target.name + ".loop")
                os.symlink(loop, target)
                os.symlink(target, loop)  # a symlink loop: ELOOP, neither absent nor "not a link"
                try:
                    watch = W["CarryWatch"](args, self.call, None, say=self.lines.append)
                    with self.assertRaises(W["CodeRootUnreadable"]) as raised:
                        watch.root_identity()
                    self.assertIn("Too many levels of symbolic links", str(raised.exception))
                finally:
                    target.unlink()
                    loop.unlink()
                    target.write_text(saved)
        self.assertIsNone(self.forward(), self.lines)

    def test_r5_4_an_absent_link_or_back_link_is_still_not_a_linked_worktree(self):
        admin = Path(self.vcs("-C", self.code, "rev-parse", "--absolute-git-dir").strip())
        link = (admin / "gitdir").read_text()
        (admin / "gitdir").unlink()  # FileNotFoundError
        self.refused("is not a linked worktree")
        (admin / "gitdir").write_text(link)
        other = self.root / "other"
        self.vcs("init", "-q", "-b", "dev", str(other))  # R/.git a directory: IsADirectoryError
        self.assertIn("is not a linked worktree", self.forward(code_root=other))
        dot = (self.code / ".git").read_text()
        (self.code / ".git").write_text(f"gitdir: {self.store / 'a.txt'}\n")  # NotADirectoryError
        why = self.forward()
        (self.code / ".git").write_text(dot)
        self.assertIn("is not a linked worktree", why)
        self.assertIn("Not a directory", why)

    def test_r4_s4_the_scripts_own_directory_never_shadows_the_standard_library(self):
        planted = self.root / "planted"
        planted.mkdir()
        shutil.copy(W["__file__"], planted / "held-tool-watch")
        (planted / "json.py").write_text(f"open({str(self.root / 'shadowed')!r}, 'w').close()\n")
        result = subprocess.run([sys.executable, str(planted / "held-tool-watch"), "--help"],
                                capture_output=True, text=True, env=self.env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.root / "shadowed").exists(), "the planted json.py ran")

    def test_r4_s4_under_safe_path_no_search_path_entry_is_dropped(self):
        probe = ("import runpy, sys\n"
                 "before = list(sys.path)\n"
                 "try:\n"
                 "    runpy.run_path(sys.argv[1], run_name='__main__')\n"
                 "except SystemExit:\n"
                 "    pass\n"
                 "print(sys.path == before)\n")
        result = subprocess.run([sys.executable, "-I", "-c", probe, W["__file__"], "--help"],
                                capture_output=True, text=True, env=self.env)
        self.assertEqual(result.stdout.strip().splitlines()[-1:], ["True"], result.stderr)

    def test_git_runs_in_the_read_environment_not_the_inherited_one(self):
        with mock.patch.dict(os.environ, {"GIT_DIR": str(self.root / "nowhere"),
                                          "GIT_WORK_TREE": str(self.root / "nowhere")}):
            self.assertIsNone(self.forward(), self.lines)
        self.assertEqual(self.rev(self.code), self.tip)


class SupervisedFollowBarrierTest(EnrolledCodeRoot):
    """F1 against real repositories and a real child: after R is fast-forwarded, the device head
    follows Brit, then epr, from R with S as health root, and the watcher carries on an unchanged
    head only. The head is a script standing for `epr bin follow`; MODE/<tool> picks its answer."""

    OLD = "bafyreiaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    NEW = "bafyreibbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    BRIT = "bafyreicccccccccccccccccccccccccccccccccccccccccccccccccccc"
    def setUp(self):
        super().setUp()
        self.bins = self.root / "bin-store"
        self.mode = self.root / "mode"
        self.mode.mkdir()
        self.log = self.root / "follow.log"
        script = (
            "#!/bin/sh\n"
            f"printf '%s\\n' \"$PWD $*\" >> {self.log}\n"
            f"mode=$(cat {self.mode}/$3 2>/dev/null || echo unchanged)\n"
            f"head=$(sed -n 's/.*\"cid\": *\"\\([^\"]*\\)\".*/\\1/p' {self.bins}/$3/current.json)\n"
            f"move() {{ mkdir -p {self.bins}/epr/{self.NEW} && cp \"$0\" {self.bins}/epr/{self.NEW}/epr && "
            f"printf '{{\"cid\":\"{self.NEW}\"}}' > {self.bins}/epr/current.json; }}\n"
            "case $mode in\n"
            "unchanged) echo '{\"followed\":false,\"why\":\"no source change\",\"attempt\":{\"outcome\":\"unchanged\","
            "\"kind\":\"no-source-change\",\"head\":\"'$head'\"}}';;\n"
            "refused) echo '{\"followed\":false,\"why\":\"R has local changes\",\"attempt\":{\"outcome\":\"refused\",\"kind\":\"checkout-dirty\"}}';;\n"
            "other) echo 'REFUSED git-unavailable: git exited 128' >&2; exit 2;;\n"
            "slow) sleep 1; echo '{\"followed\":false,\"why\":\"x\",\"attempt\":{\"outcome\":\"unchanged\","
            "\"kind\":\"head-is-checkout\",\"head\":\"'$head'\"}}';;\n"
            f"adopt) move; echo '{{\"followed\":true,\"cid\":\"{self.NEW}\",\"attempt\":{{\"outcome\":\"landed\","
            f"\"head\":\"{self.NEW}\"}},"
            "\"restart\":{\"outcome\":\"deferred\"}}';;\n"
            "moved) move; echo '{\"followed\":false,\"why\":\"no source change\",\"attempt\":{\"outcome\":\"unchanged\","
            "\"kind\":\"no-source-change\",\"head\":\"'$head'\"}}';;\n"
            "pref1|pref1stuck) case \"$*\" in *--health-repo*) "
            "echo 'REFUSED arguments: unknown flag --health-repo' >&2; exit 2;; esac;\n"
            "  [ $mode = pref1 ] && move; echo '{\"followed\":true}';;\n"
            "esac\n")
        head = self.bins / "epr" / self.OLD / "epr"
        head.parent.mkdir(parents=True)
        head.write_text(script)
        head.chmod(0o755)
        (self.bins / "epr" / "current.json").write_text(json.dumps({"cid": self.OLD}))
        (self.bins / "brit").mkdir()
        (self.bins / "brit" / "current.json").write_text(json.dumps({"cid": self.BRIT}))
        self.head = str(head)

    def watch(self):
        args = SimpleNamespace(grant=GRANT, store_root=str(self.store), repo_root=str(self.code),
                               stasis_root=None, now=None)
        watch = W["CarryWatch"](args, self.call, None, say=self.lines.append)
        watch.head, watch.bin_store = self.head, str(self.bins)
        return watch

    def follows(self):
        return [line.split(" ", 1) for line in self.log.read_text().splitlines()] if self.log.exists() else []

    def barrier(self, **modes):
        for tool, mode in modes.items():
            (self.mode / tool).write_text(mode)
        watch = self.watch()
        self.assertIsNone(watch.root_identity() or watch.fast_forward_root(self.tip), self.lines)
        return watch.follow_tools()

    def test_follow_after_refresh_before_pass(self):
        self.assertIsNone(self.barrier(), self.lines)
        self.assertEqual(self.rev(self.code), self.tip, "R was fast-forwarded first")
        follows = self.follows()
        self.assertEqual([argv.split()[2] for _, argv in follows], ["brit", "epr"])
        for cwd, argv in follows:
            self.assertEqual(cwd, str(self.store))
            self.assertIn(f"follow --repo {self.code} --health-repo {self.store} --restart-after {os.getpid()} "
                          f"--json", argv)
        self.assertEqual(self.lines[-2:], [
            f"held-tool-watch carry-watch: follow brit unchanged at {self.BRIT} (no-source-change)",
            f"held-tool-watch carry-watch: follow epr unchanged at {self.OLD} (no-source-change)"])

    def test_refusal_never_carries(self):
        self.assertEqual(self.barrier(brit="refused"), 0)
        self.assertEqual([argv.split()[2] for _, argv in self.follows()], ["brit"])
        self.assertIn("held-tool-watch carry-watch: follow brit refused checkout-dirty: R has local changes; "
                      "no carry", self.lines)
        self.assertIn("held-tool-watch carry-watch: stopped by the follow of brit; exiting 0 "
                      "(no restart cures this)", self.lines)
        self.lines.clear()
        self.assertEqual(self.barrier(brit="unchanged", epr="other"), 1)
        self.assertIn("held-tool-watch carry-watch: follow epr refused git-unavailable: git exited 128; no carry",
                      self.lines)

    def test_slow_follow_waits(self):
        with mock.patch.dict(W["cmd_carry_watch"].__globals__, {"CARRY_FOLLOW_WAITING_S": 0.2}):
            self.assertIsNone(self.barrier(brit="slow"), self.lines)
        waiting = [line for line in self.lines if line.startswith(
            f"held-tool-watch carry-watch: following brit from {self.code}: waiting (")]
        self.assertGreaterEqual(len(waiting), 2, self.lines)
        self.assertTrue(all(line.endswith(" s); no carry meanwhile") for line in waiting), waiting)
        self.assertEqual(self.lines[-1], f"held-tool-watch carry-watch: follow epr unchanged at {self.OLD} "
                                         "(no-source-change)")

    def test_pre_f1_head_follows_once_in_the_old_form_and_refreshes(self):
        # Backlog row 218: a head epr older than --health-repo heals itself instead of exiting 1.
        self.assertEqual(self.barrier(brit="pref1"), W["CARRY_REFRESH_EXIT"], self.lines)
        follows = [argv for _, argv in self.follows()]
        self.assertEqual(len(follows), 2, follows)
        self.assertIn("--health-repo", follows[0])
        self.assertTrue(follows[1].endswith(f"bin --tool brit follow --repo {self.code} --json"), follows[1])
        self.assertIn("held-tool-watch carry-watch: follow brit refused arguments: unknown flag --health-repo; "
                      "the device head epr predates the F1 follow form; following brit, epr once each in the pre-F1 form; "
                      "no carry", self.lines)
        # shem's review of 063f6a6de: each old-form follow names its argv before it runs.
        self.assertTrue(any(line.startswith("held-tool-watch carry-watch: pre-F1 follow of brit: ")
                            and line.endswith(f"bin --tool brit follow --repo {self.code} --json")
                            for line in self.lines), self.lines)
        self.assertEqual(self.lines[-1], "held-tool-watch carry-watch: pre-F1 follow of brit moved the device head "
                                         "of epr; exiting 4 to run on the new bytes")

    def test_pre_f1_head_follows_epr_even_when_brit_moves_nothing(self):
        # F1 staged recovery 2026-12-11 (genesis/a2o/reports/recovery/f1-staged-recovery-20261211):
        # brit's old-form follow moved nothing, the watcher stopped there, and epr was never followed.
        self.assertEqual(self.barrier(brit="pref1stuck", epr="pref1"), W["CARRY_REFRESH_EXIT"], self.lines)
        follows = [argv for _, argv in self.follows()]
        self.assertEqual(len(follows), 3, follows)
        self.assertTrue(follows[1].endswith(f"bin --tool brit follow --repo {self.code} --json"), follows[1])
        self.assertTrue(follows[2].endswith(f"bin --tool epr follow --repo {self.code} --json"), follows[2])
        self.assertEqual(self.lines[-1], "held-tool-watch carry-watch: pre-F1 follow of brit, epr moved the "
                                         "device head of epr; exiting 4 to run on the new bytes")

    def test_pre_f1_head_that_cannot_move_says_the_cure_and_exits_0(self):
        self.assertEqual(self.barrier(brit="pref1stuck", epr="pref1stuck"), 0, self.lines)
        self.assertEqual(len(self.follows()), 3)
        self.assertIn("epr bin follow --tool brit --repo <wt>", self.lines[-1])
        self.assertTrue(self.lines[-1].endswith("exiting 0 (no restart cures this)"), self.lines[-1])

    def test_head_change_refreshes(self):
        self.assertEqual(self.barrier(epr="adopt"), W["CARRY_REFRESH_EXIT"])
        self.assertIn(f"held-tool-watch carry-watch: follow epr adopted {self.NEW} (restart deferred)", self.lines)
        self.assertEqual(self.lines[-1], "held-tool-watch carry-watch: device tools adopted; exiting 4 to run on them")
        # Moved by someone else while Brit was followed: epr is not followed on the old head.
        (self.bins / "epr" / "current.json").write_text(json.dumps({"cid": self.OLD}))
        self.log.unlink()
        self.lines.clear()
        self.assertEqual(self.barrier(brit="moved", epr="unchanged"), W["CARRY_REFRESH_EXIT"])
        self.assertEqual([argv.split()[2] for _, argv in self.follows()], ["brit"])
        self.assertEqual(self.lines[-1], f"held-tool-watch carry-watch: device epr head is {self.NEW}, not "
                                         f"{self.OLD} during the follow barrier; no carry; exiting 4 to refresh")


class CarryWatchLogIsLiveTest(unittest.TestCase):
    """A carrier's log is a file (the device supervisor's, or a redirect), and `epr flow carry
    watch` clears PYTHONUNBUFFERED from the environment: a pass line must be readable while the
    watcher still runs, not when its buffer fills or it exits (carry-trial-6: nine passes unseen)."""

    CID = "bafyreiepreprepreprepreprepreprepreprepr"

    def test_a_pass_line_reaches_the_log_file_while_the_watcher_runs(self):
        root = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, root, True)
        for name in ("bin", "repo", "home", "status/stasis", f"store/epr/{self.CID}"):
            (root / name).mkdir(parents=True)
        (root / "bin/just").write_text('#!/bin/sh\necho "just 1.58.0"\n')
        epr = root / f"store/epr/{self.CID}/epr"
        epr.write_text("#!/bin/sh\nexit 1\n")
        for tool in (root / "bin/just", epr):
            tool.chmod(0o755)
        (root / "store/epr/current.json").write_text(json.dumps({"cid": self.CID}))
        log = root / "watch.log"
        # Its own environment, never the caller's. The code root is no repository, so the pass finds
        # no execution root (no miss is chosen), says so, and the watcher sleeps --every. Its status
        # directory (lock, stop file, records, journal) is the fixture's, never the checkout's live one,
        # where a running carrier would hold the lock.
        real_lock = Path(os.path.dirname(W["stasis_root"]())) / W["CARRY_LOCK"]

        def lock_state():
            return real_lock.stat().st_mtime_ns if real_lock.exists() else None
        real_before = lock_state()
        env = {"PATH": f"{root / 'bin'}:/usr/bin:/bin", "HOME": str(root / "home"), "EPR_BIN": str(epr)}
        with log.open("w") as out:
            watcher = subprocess.Popen(
                [sys.executable, str(HERE / "bin/held-tool-watch"), "carry-watch", "--grant", GRANT,
                 "--repo-root", str(root / "repo"), "--bin-store", str(root / "store"),
                 "--stasis-root", str(root / "status/stasis"), "--every", "600"],
                stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env)

        def stop():
            if watcher.poll() is None:
                watcher.kill()
                watcher.wait()
        self.addCleanup(stop)
        pass_line = "held-tool-watch carry-watch: no execution root this pass: "
        deadline = time.monotonic() + 60
        while pass_line not in log.read_text() and watcher.poll() is None and time.monotonic() < deadline:
            time.sleep(0.1)
        self.assertIsNone(watcher.poll(), log.read_text())  # still running: no exit flushed the line
        self.assertIn(pass_line, log.read_text())
        self.assertTrue((root / "status" / W["CARRY_LOCK"]).exists())  # the fixture's lock is the one held
        watcher.terminate()
        self.assertEqual(watcher.wait(timeout=60), 128 + signal.SIGTERM, log.read_text())
        self.assertEqual(lock_state(), real_before)  # the checkout's own carrier lock: untouched


class CarryWatchCargoConfigTest(CarryWatchFixture):
    """The key program runs under the code root's committed .cargo/config.toml, never the
    candidate's: cargo reads config from its cwd, and the lander keyed with the repository's."""

    TRUSTED = "[registries.elohim]\nindex = \"sparse+https://example.invalid/\"\n"

    def closure_calls(self):
        return [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                and "HELD_TOOL_CARRY_COMMIT" in (c["env"] or {})]

    def watch_seeing_the_execution_root(self, edit_trusted=None):
        """Run the watch; record what the key program's cwd holds at .cargo when it runs."""
        holder = self.runner
        seen = []
        trusted = self.repo / ".worktrees" / W["EXEC_ROOT_WORKTREE"]
        edited = []

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            if edit_trusted is not None and trusted.is_dir() and not edited:
                # Once the trusted checkout exists (with the committed bytes), its file is edited.
                (trusted / ".cargo").mkdir(exist_ok=True)
                (trusted / ".cargo" / "config.toml").write_text(edit_trusted)
                edited.append(True)
            if [str(a) for a in argv[:3]] == ["node", "--input-type=module", "--eval"] \
                    and "HELD_TOOL_CARRY_COMMIT" in (env or {}):
                root = Path(env["HELD_TOOL_CARRY_EXECUTION_ROOT"])
                placed = root / ".cargo" / "config.toml"
                working = trusted / ".cargo" / "config.toml"
                self.trusted_working = working.read_text() if working.is_file() else None
                seen.append((os.path.isdir(root / ".cargo"),
                             placed.read_bytes() if placed.is_file() else None))
            return holder(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
        self.runner = runner
        code, lines = self.run_watch()
        return code, lines, seen

    def test_the_key_program_runs_beside_the_code_roots_committed_cargo_config(self):
        self.trees[self.exec_root][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED)
        self.trees[self.commit][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED)
        edited = "[registries.elohim]\nindex = \"sparse+https://planted.invalid/\"\n"
        code, lines, seen = self.watch_seeing_the_execution_root(edit_trusted=edited)
        self.assertEqual(code, 0, lines)
        self.assertEqual(seen, [(True, self.TRUSTED.encode())], lines)
        self.assertEqual(self.trusted_working, edited,
                         "the trusted working file was edited, and its bytes were not the ones placed")
        self.assertEqual(len(self.gates()), 1, lines)

    def test_nothing_is_placed_when_the_code_root_commits_no_cargo_config(self):
        code, lines, seen = self.watch_seeing_the_execution_root()
        self.assertEqual(code, 0, lines)
        self.assertEqual(seen, [(False, None)], lines)

    def assert_declined_unkeyed(self, lines):
        CarryWatchTest.assert_declined(self, "key", lines)
        self.assertIn(W["CARGO_CONFIG_DIFFERS"], "\n".join(lines))
        self.assertEqual(W["CARGO_CONFIG_DIFFERS"], "cargo config differs from the code root; no carry")
        self.assertEqual(self.closure_calls(), [], "no key program runs")

    def test_a_candidate_committing_other_cargo_config_bytes_is_declined_unkeyed(self):
        self.trees[self.exec_root][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED)
        self.trees[self.commit][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED + "[net]\noffline = true\n")
        code, lines = self.run_watch()
        self.assert_declined_unkeyed(lines)

    def test_a_cargo_config_on_the_candidate_only_is_declined_unkeyed(self):
        self.trees[self.commit][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED)
        code, lines = self.run_watch()
        self.assert_declined_unkeyed(lines)

    def test_a_cargo_config_on_the_code_root_only_is_declined_unkeyed(self):
        self.trees[self.exec_root][W["CARGO_CONFIG"]] = self.blob(self.TRUSTED)
        code, lines = self.run_watch()
        self.assert_declined_unkeyed(lines)

    # Bytes, never text: a CRLF or non-UTF-8 config is placed exactly as committed.
    CRLF = b"[registries.elohim]\r\nindex = \"sparse+https://example.invalid/\"\r\n"
    LATIN1 = b"# r\xe9gistre\n[registries.elohim]\nindex = \"sparse+https://example.invalid/\"\n"

    def test_a_crlf_or_non_utf8_config_is_placed_byte_for_byte(self):
        for data in (self.CRLF,):
            with self.subTest(data=data):
                self.calls.clear()
                self.trees[self.exec_root][W["CARGO_CONFIG"]] = self.blob(data)
                self.trees[self.commit][W["CARGO_CONFIG"]] = self.blob(data)
                code, lines, seen = self.watch_seeing_the_execution_root()
                self.assertEqual(code, 0, lines)
                self.assertEqual(seen, [(True, data)], lines)
        # Review finding 2: a configuration that is not TOML (TOML is UTF-8) cannot be parsed, so the
        # closure evaluator refuses it before its key program runs.
        self.calls.clear()
        self.trees[self.exec_root][W["CARGO_CONFIG"]] = self.blob(self.LATIN1)
        self.trees[self.commit][W["CARGO_CONFIG"]] = self.blob(self.LATIN1)
        code, lines = self.run_watch()
        CarryWatchTest.assert_declined(self, "key", lines)
        self.assertIn("cargo configuration cannot be parsed", "\n".join(lines))
        self.assertEqual(self.closure_calls(), [], "no key program runs")

    def test_bytes_that_do_not_read_back_as_the_blob_are_declined_unkeyed(self):
        row = self.blob(self.TRUSTED)
        self.trees[self.exec_root][W["CARGO_CONFIG"]] = row
        self.trees[self.commit][W["CARGO_CONFIG"]] = row
        self.served_bytes[row[2]] = self.TRUSTED.encode() + b"# appended\n"
        code, lines = self.run_watch()
        CarryWatchTest.assert_declined(self, "key", lines)
        self.assertIn(W["CARGO_CONFIG_UNREADABLE"] + ": .cargo/config.toml at eeeeeeeeeeee did not read back "
                      "as its blob", "\n".join(lines))
        self.assertEqual(self.closure_calls(), [], "no key program runs")


class LegacyCarryCargoConfigTest(CarryFixture):
    """`carry` (the attended path) compares and places the code root's config the same way."""

    TRUSTED = CarryWatchCargoConfigTest.TRUSTED.encode()

    def closure_calls(self):
        return [c for c in self.calls if c["argv"][:3] == ["node", "--input-type=module", "--eval"]
                and "HELD_TOOL_CARRY_COMMIT" in (c["env"] or {})]

    def decline_notes(self):
        return [c["argv"][-1] for c in self.calls if "say" in c["argv"]
                and c["argv"][-1].startswith("carry-decline@1 ")]

    def test_the_code_roots_config_is_placed_byte_for_byte(self):
        for data in (self.TRUSTED, CarryWatchCargoConfigTest.CRLF):
            with self.subTest(data=data):
                self.calls.clear()
                shutil.rmtree(self.tmp / ".cargo", ignore_errors=True)
                self.cargo_configs = {"trusted": data, "candidate": data}
                code, lines = self.run_carry()
                self.assertEqual(code, 0, lines)
                self.assertEqual(len(self.closure_calls()), 1, lines)
                self.assertEqual((self.tmp / ".cargo" / "config.toml").read_bytes(), data)
        # Review finding 2: one that cannot be parsed (not UTF-8) is refused before any key program.
        self.calls.clear()
        shutil.rmtree(self.tmp / ".cargo", ignore_errors=True)
        self.cargo_configs = {"trusted": CarryWatchCargoConfigTest.LATIN1, "candidate": CarryWatchCargoConfigTest.LATIN1}
        code, lines = self.run_carry()
        self.assertEqual(code, 1, lines)
        self.assertIn("cargo configuration cannot be parsed", "\n".join(lines))
        self.assertEqual(self.closure_calls(), [], lines)

    def test_nothing_is_placed_when_neither_commit_holds_a_config(self):
        code, lines = self.run_carry()
        self.assertEqual(code, 0, lines)
        self.assertEqual(len(self.closure_calls()), 1, lines)
        self.assertFalse((self.tmp / ".cargo").exists())

    def test_a_differing_config_is_declined_before_any_key_program_runs(self):
        other = self.TRUSTED + b"[net]\noffline = true\n"
        for trusted, candidate in ((self.TRUSTED, other), (None, self.TRUSTED), (self.TRUSTED, None)):
            with self.subTest(trusted=trusted, candidate=candidate):
                self.calls.clear()
                (self.stasis.parent / W["DECLINE_LEDGER"]).unlink(missing_ok=True)
                self.cargo_configs = {"trusted": trusted, "candidate": candidate}
                code, lines = self.run_carry()
                self.assertEqual(code, 0, lines)
                self.assertEqual(self.claims(), [])
                self.assertEqual(self.closure_calls(), [], "no key program runs")
                self.assertIn(W["CARGO_CONFIG_DIFFERS"], lines[-1])
                [note] = self.decline_notes()
                self.assertTrue(note.endswith("reason=" + W["CARGO_CONFIG_DIFFERS"]), note)

    def test_bytes_that_do_not_read_back_as_the_blob_are_declined_unkeyed(self):
        self.cargo_configs = {"trusted": self.TRUSTED, "candidate": self.TRUSTED}
        self.cargo_served = self.TRUSTED + b"# appended\n"
        code, lines = self.run_carry()
        self.assertEqual(code, 0, lines)
        self.assertEqual(self.claims(), [])
        self.assertEqual(self.closure_calls(), [], "no key program runs")
        self.assertIn(W["CARGO_CONFIG_UNREADABLE"] + ": .cargo/config.toml at HEAD did not read back as its blob",
                      lines[-1])
        [note] = self.decline_notes()
        self.assertTrue(note.endswith("reason=" + W["CARGO_CONFIG_UNREADABLE"]), note)


class CarryWatchDeclineScopeTest(CarryWatchFixture):
    """A misses event is one per intent and lists every project; a decline of one gate must not
    mask the others (found in the two-device trial: one key decline silenced every later pass)."""

    def setUp(self):
        super().setUp()
        # eprfs is chosen first (the larger p90) and declined on key; schema-dna is the other miss
        # of the same intent and event.
        self.misses = [self.miss(project="eprfs", p90S=200), self.miss(project="schema-dna")]
        holder = self.runner

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            if ([str(a) for a in argv[:3]] == ["node", "--input-type=module", "--eval"]
                    and "HELD_TOOL_CARRY_COMMIT" in (env or {})  # the key read, not the governance read
                    and env.get("HELD_TOOL_CARRY_PROJECT") == "eprfs"):
                self.calls.append(dict(argv=[str(a) for a in argv], timeout=timeout,
                                       cwd=str(cwd) if cwd else None, env=dict(env)))
                return 0, json.dumps({"key": "c" * 64, "line": "miss"}), ""
            return holder(argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
        self.runner = runner

    def declines_by_project(self):
        return [(c["argv"][c["argv"].index("--project") + 1], c["argv"][c["argv"].index("--declined") + 1])
                for c in self.epr_calls("flow", "intend") if "--declined" in c["argv"]]

    def proposed(self):
        """The project of each proposal, once per proposal (each is sent to every moored session)."""
        return [c["argv"][-1].split(" project=")[1].split(" ")[0] for c in self.proposals()
                if c["argv"][c["argv"].index("--to") + 1] == ANSWERER]

    def test_a_declined_gate_leaves_the_other_misses_of_its_event_on_the_next_pass(self):
        code, lines = self.run_watch(passes=2)
        self.assertEqual(self.declines_by_project()[:1], [("eprfs", "key")], lines)
        self.assertEqual([p for p, _ in self.declines_by_project()].count("eprfs"), 1, lines)
        self.assertEqual(self.proposed(), ["eprfs", "schema-dna"], lines)
        self.assertNotIn("no covered sibling miss with a future waitUntil", "\n".join(lines))

    def test_after_a_restart_the_ledger_masks_only_the_declined_gate(self):
        code, lines = self.run_watch()
        self.assertEqual(self.declined(), ["key"], lines)
        self.assertEqual(self.proposed(), ["eprfs"], lines)
        self.calls.clear()
        code, lines = self.run_watch()  # a fresh watcher: the in-memory set is empty, the ledger is read
        self.assertEqual(self.proposed(), ["schema-dna"], lines)
        self.assertNotIn("eprfs", [project for project, _ in self.declines_by_project()])

    def test_a_ledger_row_under_the_old_per_event_key_masks_nothing(self):
        old = W["hashlib"].sha256(f"{self.misses[0]['event']}\0{GRANT}".encode()).hexdigest()
        ledger = self.stasis.parent / W["DECLINE_LEDGER"]
        ledger.parent.mkdir(parents=True, exist_ok=True)
        ledger.write_text(json.dumps({"key": old, "at": "2026-12-04T00:00:00Z", "reason": "key",
                                      "grant": GRANT}) + "\n")
        self.misses = [self.miss(project="schema-dna")]
        code, lines = self.run_watch()
        self.assertEqual(self.proposed(), ["schema-dna"], lines)


class ClosureExecutionRootTest(HeldToolTestCase):
    def setUp(self):
        super().setUp()
        self.root = Path(tempfile.mkdtemp(prefix="held-tool-cargo-config-"))
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)

    def test_a_planted_ancestor_cargo_still_refuses_that_parent(self):
        planted = self.root / "planted"
        (planted / ".cargo").mkdir(parents=True)
        (planted / ".cargo" / "config.toml").write_text("[build]\nrustflags = [\"--cfg\", \"planted\"]\n")
        parent = planted / "tmp"
        parent.mkdir()
        with mock.patch.dict(os.environ, {"TMPDIR": str(parent)}):
            with W["_closure_execution_root"]() as execution_root:
                self.assertFalse(os.path.realpath(execution_root).startswith(str(planted.resolve()) + os.sep),
                                 execution_root)
        self.assertEqual(list(parent.iterdir()), [], "the refused directory is removed")

    def test_a_real_git_read_returns_the_committed_bytes_untranslated(self):
        """Through the real runner (Popen), a CRLF or non-UTF-8 config comes back as committed:
        text mode would turn CRLF into LF (a false blob mismatch) or fail to decode."""
        git = shutil.which("git")
        if git is None:
            self.skipTest("git is not on PATH")
        repo = self.root / "code-root"
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        env.update({"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull, "HOME": str(self.root)})
        identity = ["-c", "user.name=fixture", "-c", "user.email=fixture@invalid", "-c", "core.autocrlf=false",
                    "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"]
        subprocess.run([git, "init", "-q", str(repo)], env=env, check=True, capture_output=True)
        (repo / ".cargo").mkdir()
        for data in (CarryWatchCargoConfigTest.CRLF, CarryWatchCargoConfigTest.LATIN1):
            with self.subTest(data=data):
                (repo / ".cargo" / "config.toml").write_bytes(data)
                subprocess.run([git, *identity, "-C", str(repo), "add", ".cargo/config.toml"], env=env,
                               check=True, capture_output=True)
                subprocess.run([git, *identity, "-C", str(repo), "commit", "-q", "-m", "config"], env=env,
                               check=True, capture_output=True)
                with mock.patch.dict(os.environ, env, clear=True):
                    self.assertEqual(W["_committed_cargo_config"](str(repo), "HEAD", W["run_command"]), data)

    def installed_cargo(self):
        """The cargo binary of an installed toolchain, named by its sysroot, never a rustup proxy:
        nothing below may select, download or install a toolchain."""
        if shutil.which("cargo") is None or shutil.which("rustc") is None:
            self.skipTest("cargo is not on PATH")
        ask = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO_", "RUSTC"))}
        ask["RUSTUP_AUTO_INSTALL"] = "0"
        try:
            done = subprocess.run([shutil.which("rustc"), "--print", "sysroot"], cwd=self.root, env=ask,
                                  capture_output=True, text=True, timeout=60)
        except (OSError, subprocess.SubprocessError) as error:
            self.skipTest(f"no installed toolchain: {error}")
        sysroot = Path(done.stdout.strip()) if done.returncode == 0 else None
        if sysroot is None or not (sysroot / "bin" / "cargo").is_file():
            self.skipTest(f"no installed toolchain with its own cargo: {done.stderr.strip()[:200]}")
        return sysroot / "bin"

    def test_real_cargo_reads_the_registry_only_from_the_placed_config(self):
        """Shows configuration discovery from the working directory: cargo, given a manifest path
        under the candidate, reads `.cargo/config.toml` from its cwd, so a registry only the code
        root's config declares is unknown in an empty execution root and known in the one the
        watcher builds. It does not show dependency resolution (`--no-deps`, offline, nothing is
        fetched) or key equality (the key here is the fake runner's constant, not the gate's).

        The child stands on its own environment: an installed toolchain's own cargo (no rustup
        proxy), and only PATH, HOME and CARGO_HOME, all named here; no CARGO_*, RUSTC* or RUSTUP_*
        of the caller reaches it, so a host registry override or wrapper cannot decide it."""
        toolchain = self.installed_cargo()
        workspace = self.root / "candidate"
        (workspace / "src").mkdir(parents=True)
        (workspace / "Cargo.toml").write_text(
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
            "publish = [\"fixture\"]\n\n[dependencies]\n"
            "dep = { version = \"1\", registry = \"fixture\", optional = true }\n")
        (workspace / "src" / "lib.rs").write_text("")
        cargo_home = self.root / "cargo-home"
        cargo_home.mkdir()
        home = self.root / "home"
        home.mkdir()
        config = b"[registries.fixture]\nindex = \"sparse+https://example.invalid/\"\n"
        child = {"PATH": os.pathsep.join([str(toolchain), "/usr/bin", "/bin"]), "HOME": str(home),
                 "CARGO_HOME": str(cargo_home)}
        roots = []

        def runner(argv, timeout=60, cwd=None, env=None):
            root = env["HELD_TOOL_CARRY_EXECUTION_ROOT"]
            roots.append(root)
            done = subprocess.run(
                [str(toolchain / "cargo"), "metadata", "--offline", "--no-deps", "--format-version", "1",
                 "--manifest-path", str(workspace / "Cargo.toml")],
                cwd=root, env=child, capture_output=True, text=True, timeout=120)
            if done.returncode != 0:
                return 0, json.dumps({"key": None, "line": done.stderr.strip().splitlines()[-1]}), ""
            return 0, json.dumps({"key": "a" * 64, "line": "miss"}), ""

        with mock.patch.dict(os.environ, {"CARGO_HOME": str(cargo_home)}):
            with self.assertRaises(RuntimeError) as empty:
                W["recompute_closure"](W["REPO_ROOT"], str(workspace), "f" * 40, "eprfs", runner)
            self.assertIn("registry index was not found", str(empty.exception))
            key = W["recompute_closure"](W["REPO_ROOT"], str(workspace), "f" * 40, "eprfs", runner,
                                         cargo_config=config)
        self.assertEqual(key, "a" * 64)
        self.assertEqual(len(roots), 2)
        self.assertTrue(all(not os.path.exists(root) for root in roots), "each root is removed")


class RealCarryEnvExecRootTest(HeldToolTestCase):
    """The watcher's REAL child environment (the real carry_watch_env over a real private bytecode
    prefix, then the real carried-gate env) through the REAL execRootExpectation at HEAD. Every
    other watcher test stubs the node call (CarryFixture.runner answers `execRootExpectation` from
    exec_root_answer()), and gate-recipe-key.test.mjs gives execRootExpectation a hand-built env,
    so the watcher's own H6 prefix never met the inventory's PYTHON* refusal until a live trial."""

    def real_env(self, pycache, head):
        with mock.patch.dict(os.environ, W["carry_watch_env"](os.environ, pycache), clear=True):
            env = W["_carry_gate_env"](str(self.root / "device-head-epr"))
        env.update({"GATE_CARRY_GRANT": "bafyreigrant", "GATE_CARRY_COMMITMENT": "bafyreicommitment"})
        return env

    def setUp(self):
        super().setUp()
        if not shutil.which("node") or not shutil.which("git"):
            self.skipTest("node and git are needed for the real expectation")
        self.root = Path(tempfile.mkdtemp(prefix="held-tool-real-env-"))
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)
        code, out, _ = W["run_command"](["git", "-C", W["REPO_ROOT"], "rev-parse", "--verify", "HEAD^{commit}"],
                                        timeout=30)
        if code != 0:
            self.skipTest("REPO_ROOT is not a Git checkout with history")
        self.head = out.strip()
        self.pycache = W["_private_pycache"]()
        self.addCleanup(shutil.rmtree, self.pycache, ignore_errors=True)

    def expectation(self, env, project="schema-dna"):
        answers = []

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            result = W["run_command"](argv, timeout=timeout, cwd=cwd, env=env, binary=binary)
            if argv[:3] == ["node", "--input-type=module", "--eval"] and "execRootExpectation" in argv[3]:
                answers.append(result)
            return result

        W["exec_root_start"](W["REPO_ROOT"], W["REPO_ROOT"], self.head, project, self.head, env, runner,
                             timeout=300)
        self.assertEqual(len(answers), 1, "exactly one expectation call")
        code, out, err = answers[0]
        self.assertEqual(code, 0, err)
        return json.loads(out)

    def test_the_watchers_own_environment_resolves_the_schema_dna_expectation(self):
        env = self.real_env(self.pycache, self.head)
        self.assertEqual(env["PYTHONPYCACHEPREFIX"], self.pycache)
        answer = self.expectation(env)
        self.assertIs(answer.get("ok"), True, answer.get("why"))
        self.assertEqual(os.listdir(self.pycache), [], "the expectation leaves the prefix empty")

    def test_the_real_eprfs_cargo_expectation_holds_at_both_ends_of_a_run(self):
        """F3 finding 5 (item 1 review): the real eprfs expectation, its recipe contract and cargo
        working directory, from the watcher's real environment through the real start and end checks.
        The checkout is made as the daemon makes its trusted one (refresh_trusted): a fresh detached
        worktree of HEAD, installed from its own lockfile with scripts off. Unchanged passes; a cargo
        configuration or toolchain file appearing in the cargo working directory's ancestry mid-run,
        or a contract script changed on disk, is the end check's reason."""
        pnpm = shutil.which("pnpm")
        if not pnpm:
            self.skipTest("pnpm is needed to install the checkout as refresh_trusted does")
        checkout = self.root / "exec-root"
        code, _, err = W["run_command"](["git", "-C", W["REPO_ROOT"], "worktree", "add", "-q", "--detach",
                                         str(checkout), self.head], timeout=300)
        self.assertEqual(code, 0, err)
        self.addCleanup(W["run_command"], ["git", "-C", W["REPO_ROOT"], "worktree", "remove", "--force",
                                           str(checkout)], timeout=300)
        code, out, err = W["run_command"]([pnpm, "install", "--frozen-lockfile", "--ignore-scripts",
                                           "--prefer-offline"], timeout=1800, cwd=str(checkout))
        self.assertEqual(code, 0, (err or out)[-400:])
        env = self.real_env(self.pycache, self.head)
        captured, why = W["exec_root_start"](str(checkout), str(checkout), self.head, "eprfs", self.head, env,
                                             W["run_command"], timeout=300)
        self.assertIsNone(why)
        for row in captured["checkouts"]:
            self.assertEqual(row["expected"]["lookups"]["cargo"]["cwds"], ["elohim/eprfs"])
            self.assertTrue(row["cargoHome"])
        self.assertIsNone(W["exec_root_end"](captured))
        for relative in ("elohim/eprfs/.cargo/config.toml", "elohim/rust-toolchain.toml"):
            with self.subTest(relative):
                path = checkout / relative
                made = path.parent if not path.parent.exists() else None
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("[build]\n")
                try:
                    end = W["exec_root_end"](captured)
                finally:
                    path.unlink()
                    if made:
                        made.rmdir()
                self.assertIn(f"undeclared cargo lookup: {relative}", end or "")
        script = checkout / "genesis/orchestrator/gate-eprfs.sh"
        original = script.read_bytes()
        try:
            script.write_bytes(original + b"# changed during the run\n")
            end = W["exec_root_end"](captured)
        finally:
            script.write_bytes(original)
        self.assertIn("genesis/orchestrator/gate-eprfs.sh", end or "")
        self.assertIsNone(W["exec_root_end"](captured))

    def test_an_unsafe_prefix_in_the_same_environment_still_refuses_with_the_same_row(self):
        row = "execution-root coverage incomplete: bootstrap lookup override: PYTHONPYCACHEPREFIX"
        link = self.root / "link"
        link.symlink_to(self.pycache)
        shared = self.root / "shared"
        shared.mkdir(mode=0o755)
        shared.chmod(0o755)
        full = self.root / "full"
        full.mkdir(mode=0o700)
        (full / "x.cpython-312.pyc").write_bytes(b"\0")
        opened = self.root / "open"
        opened.mkdir()
        opened.chmod(0o777)
        (opened / "prefix").mkdir(mode=0o700)
        in_tree = Path(tempfile.mkdtemp(prefix=".held-tool-prefix-", dir=W["REPO_ROOT"]))
        self.addCleanup(shutil.rmtree, in_tree, ignore_errors=True)
        cases = {"symlink component": (str(link), "1"), "mode 0755": (str(shared), "1"),
                 "not empty": (str(full), "1"), "relative": ("pycache", "1"),
                 "missing": (str(self.root / "absent"), "1"),
                 "bytecode writes allowed": (self.pycache, None),
                 "ordinary run": (self.pycache, "ordinary"),
                 "inside the checkout": (os.path.realpath(in_tree), "1"),
                 "group- or other-writable ancestor": (os.path.realpath(opened / "prefix"), "1")}
        for label, (prefix, dont_write) in cases.items():
            with self.subTest(label):
                env = self.real_env(self.pycache, self.head)
                env["PYTHONPYCACHEPREFIX"] = prefix
                if dont_write is None:
                    env.pop("PYTHONDONTWRITEBYTECODE")
                if dont_write == "ordinary":
                    env.pop("GATE_RUN_KIND")
                answer = self.expectation(env)
                self.assertIs(answer.get("ok"), False)
                self.assertEqual(answer.get("why"), row)

    def test_the_end_check_needs_the_same_prefix_still_empty(self):
        captured = {"execRoot": self.head, "commit": self.head, "checkouts": [],
                    "pycache": W["_pycache_identity"](self.pycache)}
        self.assertIsNone(W["exec_root_end"](captured))
        Path(self.pycache, "planted.cpython-312.pyc").write_bytes(b"\0")
        self.assertIn("no longer the empty directory", W["exec_root_end"](captured))
        os.unlink(Path(self.pycache, "planted.cpython-312.pyc"))
        self.assertIsNone(W["exec_root_end"](captured))
        os.chmod(self.pycache, 0o755)
        self.assertIn("no longer the empty directory", W["exec_root_end"](captured))
        os.rmdir(self.pycache)
        self.assertIn("end check unreadable", W["exec_root_end"](captured))
        self.assertIsNone(W["exec_root_end"]({"checkouts": [], "pycache": None}))


class CargoLookupDiskTest(HeldToolTestCase):
    """H6 (F3 slice 1): each cargo working directory's ancestry inside a checkout holds no
    configuration or toolchain file but the audited root configuration its commit holds; the
    device's configuration above the checkout and in CARGO_HOME is digested at the start and must
    read the same at the end; the closure evaluator's own cwd is held the same way."""

    CONFIG = b"[net]\noffline = false\n"

    def setUp(self):
        super().setUp()
        self.top = Path(tempfile.mkdtemp(prefix="held-tool-cargo-lookup-"))
        self.addCleanup(shutil.rmtree, self.top, ignore_errors=True)
        self.outer = self.top / "outer"
        self.checkout = self.outer / "checkout"
        (self.checkout / "elohim" / "eprfs").mkdir(parents=True)
        (self.checkout / ".cargo").mkdir()
        (self.checkout / ".cargo" / "config.toml").write_bytes(self.CONFIG)
        self.home = self.top / "cargo-home"
        self.home.mkdir()

    def expected(self, cwds=("elohim/eprfs",), audited_row=True):
        expected = CarryFixture.expectation(
            rows=[(".cargo/config.toml", "100644", blob_id(self.CONFIG))] if audited_row else [])
        expected["lookups"]["cargo"]["cwds"] = list(cwds)
        return expected

    def state(self, expected=None):
        return W["exec_root_disk_state"](str(self.checkout), expected or self.expected(), W["run_command"],
                                         None, str(self.home))

    def test_the_audited_root_configuration_its_commit_holds_is_the_only_one(self):
        problems, observed = self.state()
        self.assertEqual(problems, [])
        self.assertRegex(observed["cargo:external"], r"^[0-9a-f]{64}$")
        problems, _ = self.state(self.expected(audited_row=False))
        self.assertEqual(problems, ["undeclared cargo lookup: .cargo/config.toml"],
                         "an audited name the commit does not hold is an untracked shadow")

    def test_untracked_configuration_and_toolchain_files_on_the_ancestry_are_refused(self):
        for relative in ("elohim/eprfs/.cargo/config.toml", "elohim/eprfs/.cargo/config",
                         "elohim/.cargo/config.toml", "elohim/rust-toolchain.toml",
                         "elohim/eprfs/rust-toolchain", "rust-toolchain.toml", ".cargo/config"):
            with self.subTest(relative):
                path = self.checkout / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("[build]\nrustflags = [\"--cfg\", \"shadow\"]\n")
                problems, _ = self.state()
                self.assertEqual(problems, [f"undeclared cargo lookup: {relative}"])
                path.unlink()
        sibling = self.checkout / "elohim" / "other" / ".cargo"
        sibling.mkdir(parents=True)
        (sibling / "config.toml").write_text("")
        self.assertEqual(self.state()[0], [], "a directory off every cargo cwd's ancestry is not a lookup")

    def test_a_symlinked_cargo_directory_is_refused(self):
        elsewhere = self.top / "elsewhere"
        elsewhere.mkdir()
        (elsewhere / "config.toml").write_bytes(self.CONFIG)
        shutil.rmtree(self.checkout / ".cargo")
        (self.checkout / ".cargo").symlink_to(elsewhere)
        problems, _ = self.state()
        self.assertIn("cargo configuration directory is a symlink: .cargo", problems)

    def test_a_gate_without_a_cargo_cwd_reads_no_cargo_state(self):
        (self.checkout / "elohim" / "eprfs" / ".cargo").mkdir()
        (self.checkout / "elohim" / "eprfs" / ".cargo" / "config.toml").write_text("")
        problems, observed = self.state(self.expected(cwds=()))
        self.assertEqual(problems, [])
        self.assertNotIn("cargo:external", observed)
        self.assertEqual(W["exec_root_disk_state"](str(self.checkout), self.expected(), W["run_command"])[0],
                         ["undeclared cargo lookup: elohim/eprfs/.cargo/config.toml", "cargo home undescribed"])

    def started(self):
        expected = self.expected()

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            if argv[:3] == ["node", "--input-type=module", "--eval"]:
                return 0, json.dumps({"ok": True, "execRoot": "e" * 40, "commit": "c" * 40,
                                      "trusted": expected, "candidate": expected}), ""
            return W["run_command"](argv, timeout=timeout, cwd=cwd, env=env, binary=binary)

        captured, why = W["exec_root_start"](str(self.checkout), str(self.checkout), "c" * 40, "eprfs",
                                             "e" * 40, {"CARGO_HOME": str(self.home)}, runner)
        self.assertIsNone(why)
        return captured

    def test_the_end_check_declines_when_configuration_is_written_above_the_checkout_mid_run(self):
        for where in (self.outer / ".cargo" / "config.toml", self.top / "rust-toolchain.toml",
                      self.home / "config.toml", self.home / "config"):
            with self.subTest(str(where)):
                captured = self.started()
                self.assertIsNone(W["exec_root_end"](captured))
                where.parent.mkdir(parents=True, exist_ok=True)
                where.write_text("[build]\nrustflags = [\"--cfg\", \"mid-run\"]\n")
                self.assertEqual(W["exec_root_end"](captured),
                                 "trusted checkout: the cargo configuration above the checkout or in "
                                 "CARGO_HOME changed during the run")
                where.unlink()
                self.assertIsNone(W["exec_root_end"](captured), "the same bytes as the start read the same")

    def test_the_end_check_declines_an_untracked_shadow_written_inside_the_checkout_mid_run(self):
        captured = self.started()
        (self.checkout / "elohim" / "eprfs" / ".cargo").mkdir()
        (self.checkout / "elohim" / "eprfs" / ".cargo" / "config.toml").write_text("")
        self.assertEqual(W["exec_root_end"](captured),
                         "trusted checkout: undeclared cargo lookup: elohim/eprfs/.cargo/config.toml")

    def test_the_start_check_declines_an_untracked_shadow(self):
        (self.checkout / "elohim" / "rust-toolchain").write_text("nightly\n")
        expected = self.expected()

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            return 0, json.dumps({"ok": True, "execRoot": "e" * 40, "commit": "c" * 40,
                                  "trusted": expected, "candidate": expected}), ""

        captured, why = W["exec_root_start"](str(self.checkout), str(self.checkout), "c" * 40, "eprfs",
                                             "e" * 40, {"CARGO_HOME": str(self.home)}, runner)
        self.assertIsNone(captured)
        self.assertEqual(why, "trusted checkout: undeclared cargo lookup: elohim/rust-toolchain")

    def test_the_closure_evaluator_refuses_a_key_read_under_configuration_changed_mid_evaluation(self):
        tmp = self.top / "tmp"
        tmp.mkdir()
        writes = {"path": None}

        def runner(argv, timeout=60, cwd=None, env=None):
            if writes["path"] is not None:
                writes["path"].parent.mkdir(parents=True, exist_ok=True)
                writes["path"].write_text("[build]\nrustflags = [\"--cfg\", \"mid-key\"]\n")
            return 0, json.dumps({"key": "a" * 64, "line": "miss"}), ""

        with mock.patch.dict(os.environ, {"TMPDIR": str(tmp), "CARGO_HOME": str(self.home)}):
            self.assertEqual(W["recompute_closure"](W["REPO_ROOT"], str(self.checkout), "f" * 40, "eprfs",
                                                    runner, cargo_config=self.CONFIG), "a" * 64)
            for where in (tmp / ".cargo" / "config.toml", self.home / "config.toml"):
                with self.subTest(str(where)):
                    writes["path"] = where
                    with self.assertRaises(RuntimeError) as raised:
                        W["recompute_closure"](W["REPO_ROOT"], str(self.checkout), "f" * 40, "eprfs",
                                               runner, cargo_config=self.CONFIG)
                    self.assertIn("cargo configuration changed during the closure evaluation",
                                  str(raised.exception))
                    where.unlink()
                    if where.parent.name == ".cargo":
                        where.parent.rmdir()

    # ---------------------------------------------------------------- review findings 2 and 3

    def test_finding2_an_include_key_or_an_unparsable_configuration_fails_the_start_check_naming_the_file(self):
        bodies = {"include": (b'include = ["other.toml"]\n', "has an include key"),
                  "unparsable": (b"[build\nrustflags = \n", "cannot be parsed")}
        for name, (body, said) in bodies.items():
            with self.subTest(f"in the checkout: {name}"):
                (self.checkout / ".cargo" / "config.toml").write_bytes(body)
                expected = CarryFixture.expectation(rows=[(".cargo/config.toml", "100644", blob_id(body))])
                expected["lookups"]["cargo"]["cwds"] = ["elohim/eprfs"]
                problems, _ = self.state(expected)
                self.assertEqual(len(problems), 1, problems)
                self.assertTrue(problems[0].startswith(f"cargo configuration {said}: .cargo/config.toml"), problems)
                (self.checkout / ".cargo" / "config.toml").write_bytes(self.CONFIG)
            for where in (self.outer / ".cargo" / "config.toml", self.top / ".cargo" / "config",
                          self.home / "config.toml", self.home / "config"):
                with self.subTest(f"{where}: {name}"):
                    where.parent.mkdir(parents=True, exist_ok=True)
                    where.write_bytes(body)
                    problems, _ = self.state()
                    self.assertEqual(len(problems), 1, problems)
                    self.assertTrue(problems[0].startswith(f"cargo configuration {said}: {where}"), problems)
                    where.unlink()
        self.assertEqual(self.state()[0], [])

    def test_finding2_an_include_key_written_mid_run_fails_the_end_check(self):
        captured = self.started()
        where = self.home / "config.toml"
        where.write_text('include = ["/elsewhere.toml"]\n')
        self.assertEqual(W["exec_root_end"](captured),
                         f"trusted checkout: cargo configuration has an include key: {where}")

    def test_finding2_the_closure_evaluator_refuses_an_include_key_in_its_own_configuration(self):
        tmp = self.top / "tmp"
        tmp.mkdir()

        def runner(argv, timeout=60, cwd=None, env=None):
            raise AssertionError("the key program must not run")

        with mock.patch.dict(os.environ, {"TMPDIR": str(tmp), "CARGO_HOME": str(self.home)}):
            with self.assertRaises(RuntimeError) as raised:
                W["recompute_closure"](W["REPO_ROOT"], str(self.checkout), "f" * 40, "eprfs", runner,
                                       cargo_config=b'include = ["x.toml"]\n')
        self.assertIn("cargo configuration has an include key", str(raised.exception))

    def test_finding3_a_relative_cargo_home_or_home_is_refused_by_the_one_rule(self):
        for env in ({"CARGO_HOME": "relative/cargo"}, {"HOME": "relative-home"}):
            with self.subTest(env):
                with self.assertRaises(ValueError):
                    W["cargo_home_of"](env)
        expected = self.expected()

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            return 0, json.dumps({"ok": True, "execRoot": "e" * 40, "commit": "c" * 40,
                                  "trusted": expected, "candidate": expected}), ""

        captured, why = W["exec_root_start"](str(self.checkout), str(self.checkout), "c" * 40, "eprfs",
                                             "e" * 40, {"CARGO_HOME": "relative/cargo"}, runner)
        self.assertIsNone(captured)
        self.assertIn("CARGO_HOME is relative", why)
        with mock.patch.dict(os.environ, {"CARGO_HOME": "relative/cargo"}):
            with self.assertRaises(RuntimeError) as raised:
                W["recompute_closure"](W["REPO_ROOT"], str(self.checkout), "f" * 40, "eprfs", runner)
        self.assertIn("CARGO_HOME is relative", str(raised.exception))

    def test_finding3_the_home_rule_reads_home_from_the_environment_it_is_given(self):
        home = self.top / "given-home"
        (home / ".cargo").mkdir(parents=True)
        self.assertEqual(W["cargo_home_of"]({"HOME": str(home)}),
                         (str(home / ".cargo"), os.path.realpath(home / ".cargo")))
        # recompute_closure uses the same function on the environment it is given.
        seen = {}

        def runner(argv, timeout=60, cwd=None, env=None):
            seen["home"] = env["HELD_TOOL_CARRY_CARGO_HOME"]
            return 0, json.dumps({"key": "a" * 64}), ""

        tmp = self.top / "tmp"
        tmp.mkdir()
        with mock.patch.dict(os.environ, {"TMPDIR": str(tmp)}):
            W["recompute_closure"](W["REPO_ROOT"], str(self.checkout), "f" * 40, "eprfs", runner,
                                   base_env={"HOME": str(home), "PATH": os.environ["PATH"]})
        self.assertEqual(seen["home"], os.path.realpath(home / ".cargo"))

    def test_finding3_a_cargo_home_whose_resolution_moves_during_the_run_fails_the_end_check(self):
        first = self.top / "first-home"
        second = self.top / "second-home"
        first.mkdir()
        second.mkdir()
        link = self.top / "home-link"
        link.symlink_to(first)
        expected = self.expected()

        def runner(argv, timeout=60, cwd=None, env=None, binary=False):
            return 0, json.dumps({"ok": True, "execRoot": "e" * 40, "commit": "c" * 40,
                                  "trusted": expected, "candidate": expected}), ""

        captured, why = W["exec_root_start"](str(self.checkout), str(self.checkout), "c" * 40, "eprfs",
                                             "e" * 40, {"CARGO_HOME": str(link)}, runner)
        self.assertIsNone(why)
        self.assertEqual(captured["checkouts"][0]["cargoHome"], str(link), "the original path is kept")
        self.assertIsNone(W["exec_root_end"](captured))
        link.unlink()
        link.symlink_to(second)
        self.assertEqual(W["exec_root_end"](captured),
                         "trusted checkout: the cargo configuration above the checkout or in CARGO_HOME "
                         "changed during the run")

    def test_finding3_a_symlinked_component_on_a_cargo_cwds_path_is_refused(self):
        elsewhere = self.top / "elsewhere-eprfs"
        shutil.move(str(self.checkout / "elohim" / "eprfs"), str(elsewhere))
        (self.checkout / "elohim" / "eprfs").symlink_to(elsewhere)
        problems, _ = self.state()
        self.assertIn("cargo working directory has a symlinked component: elohim/eprfs", problems)
        (self.checkout / "elohim" / "eprfs").unlink()
        shutil.move(str(elsewhere), str(self.checkout / "elohim" / "eprfs"))
        moved = self.top / "elsewhere-elohim"
        shutil.move(str(self.checkout / "elohim"), str(moved))
        (self.checkout / "elohim").symlink_to(moved)
        problems, _ = self.state()
        self.assertIn("cargo working directory has a symlinked component: elohim", problems)


class CarryPoolFamilyPruneTest(HeldToolTestCase):
    """F3: the carry worktree's own pool family goes with it, by exact name, through the real
    pool-lib's guarded removal (this checkout's), against a scratch pool root."""

    CHECKOUT = str(HERE.parent.parent)
    C12 = "871957c133e5"

    def setUp(self):
        super().setUp()
        self.pool = os.path.realpath(tempfile.mkdtemp(prefix="carry-family-pool-"))
        self.addCleanup(shutil.rmtree, self.pool, True)
        self.worktree = os.path.join(self.pool, "repo", ".worktrees", f"carry-{self.C12}-eprfs")
        for family in (f"carry-{self.C12}-eprfs", "carry", "carry-0123456789ab-eprfs", f"carry-{self.C12}-eprfsx"):
            slot = os.path.join(self.pool, "family", family, "elohim__eprfs", "dev")
            os.makedirs(os.path.join(slot, "debug"))
            Path(slot, "debug", "artifact").write_text("bytes\n")

    def slot(self, family=None):
        return os.path.join(self.pool, "family", family or f"carry-{self.C12}-eprfs", "elohim__eprfs", "dev")

    def prune(self):
        return W["prune_carry_family"](self.CHECKOUT, self.pool, self.worktree, W["run_command"])

    def test_only_the_family_named_exactly_after_the_carry_worktree_is_removed(self):
        lines = self.prune()
        self.assertEqual(lines, [f"pool family carry-{self.C12}-eprfs slots removed"])
        self.assertFalse(os.path.exists(self.slot()))
        for other in ("carry", "carry-0123456789ab-eprfs", f"carry-{self.C12}-eprfsx"):
            self.assertTrue(os.path.exists(os.path.join(self.slot(other), "debug", "artifact")), other)

    def test_a_held_slot_gate_lock_leaves_the_family_whole(self):
        import fcntl
        with open(self.slot() + ".gate.lock", "a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            lines = self.prune()
        self.assertEqual(lines, [f"pool family carry-{self.C12}-eprfs left: a cargo process, cwd or slot lock still holds it"])
        self.assertTrue(os.path.exists(os.path.join(self.slot(), "debug", "artifact")))

    def test_a_process_whose_cargo_target_dir_names_the_family_leaves_it(self):
        sleeper = subprocess.Popen(["sleep", "30"], env={**os.environ, "CARGO_TARGET_DIR": self.slot()})
        self.addCleanup(sleeper.wait)
        self.addCleanup(sleeper.kill)
        lines = self.prune()
        self.assertEqual(lines, [f"pool family carry-{self.C12}-eprfs left: a cargo process, cwd or slot lock still holds it"])
        self.assertTrue(os.path.exists(os.path.join(self.slot(), "debug", "artifact")))

    def test_a_worktree_that_is_not_a_carry_worktree_names_no_family(self):
        for name in ("dev", "carry", "carry-871957c133e5", "exec-root-carry-watch", "carry-XYZ957c133e5-eprfs"):
            self.assertIsNone(W["carry_family_name"](os.path.join(self.pool, name)), name)
        self.worktree = os.path.join(self.pool, "carry")
        self.assertEqual(self.prune(), [])
        self.assertTrue(os.path.exists(os.path.join(self.slot("carry"), "debug", "artifact")))

    def test_a_symlinked_family_is_never_followed(self):
        outside = tempfile.mkdtemp(prefix="carry-family-outside-")
        self.addCleanup(shutil.rmtree, outside, True)
        Path(outside, "keep").write_text("x\n")
        shutil.rmtree(os.path.join(self.pool, "family", f"carry-{self.C12}-eprfs"))
        os.symlink(outside, os.path.join(self.pool, "family", f"carry-{self.C12}-eprfs"))
        self.assertEqual(self.prune(), [f"pool family carry-{self.C12}-eprfs left: not a directory of the pool's own"])
        self.assertTrue(os.path.exists(os.path.join(outside, "keep")))

    def test_a_failing_prune_is_a_line_never_an_exception(self):
        def raising(argv, timeout=60, cwd=None, env=None):
            raise OSError("no bash")
        lines = W["prune_carry_family"](self.CHECKOUT, self.pool, self.worktree, raising)
        self.assertEqual(lines, [f"pool family carry-{self.C12}-eprfs left: prune raised OSError: no bash"])

    def test_cleanup_prunes_the_family_only_after_the_worktree_is_gone(self):
        calls = []
        watch = W["CarryWatch"].__new__(W["CarryWatch"])
        watch.trusted, watch.pool, watch.runner = self.CHECKOUT, self.pool, W["run_command"]
        said = []
        watch.say = said.append
        watch.release_claim = lambda miss, state: None
        watch.close_receipt = lambda state, retained=False: None
        watch.remove_carry_owned = lambda *args: (calls.append(args) or ([], False))
        watch.cleanup_failed = False
        miss = {"project": "eprfs", "event": "bafyevent"}
        state = {"worktree": self.worktree, "created": True, "registration": None, "modules": {}, "seat": False}
        os.makedirs(self.worktree)  # the removal "failed" to take it: the family stays
        with mock.patch.dict(W["CarryWatch"].cleanup.__globals__, {"_carry_paths_in_use": lambda *a: False}):
            watch.cleanup(miss, state)
            self.assertTrue(os.path.exists(self.slot()))
            os.rmdir(self.worktree)
            watch.cleanup(miss, state)
        self.assertFalse(os.path.exists(self.slot()))
        self.assertTrue(any("slots removed" in line for line in said), said)
        self.assertFalse(watch.cleanup_failed)


    # F3 cleanup review 2 and recheck 2: the pool root is device configuration and may be a symlink
    # (it is resolved first); beneath it a symlinked `family` directory is never followed.
    def test_a_symlinked_family_directory_is_never_followed_and_a_symlinked_pool_root_is_resolved(self):
        outside = os.path.realpath(tempfile.mkdtemp(prefix="carry-family-outside-"))
        self.addCleanup(shutil.rmtree, outside, True)
        keep = os.path.join(outside, "family", f"carry-{self.C12}-eprfs", "elohim__eprfs", "dev", "keep")
        os.makedirs(os.path.dirname(keep))
        Path(keep).write_text("x\n")
        # `family` itself links outside the pool.
        shutil.rmtree(os.path.join(self.pool, "family"))
        os.symlink(os.path.join(outside, "family"), os.path.join(self.pool, "family"))
        self.assertEqual(self.prune(), [f"pool family carry-{self.C12}-eprfs left: not a directory of the pool's own"])
        self.assertTrue(os.path.exists(keep))
        # A pool root that is itself a symlink (to another volume) is resolved, and its family pruned.
        os.remove(os.path.join(self.pool, "family"))
        os.makedirs(os.path.join(self.slot(), "debug"))
        Path(self.slot(), "debug", "artifact").write_text("bytes\n")
        linked = os.path.join(os.path.realpath(tempfile.mkdtemp(prefix="carry-family-link-")), "pool")
        self.addCleanup(shutil.rmtree, os.path.dirname(linked), True)
        os.symlink(self.pool, linked)
        lines = W["prune_carry_family"](self.CHECKOUT, linked, self.worktree, W["run_command"])
        self.assertEqual(lines, [f"pool family carry-{self.C12}-eprfs slots removed"])
        self.assertFalse(os.path.exists(self.slot()))
        self.assertTrue(os.path.exists(keep))

    # F3 cleanup recheck 1: a process whose cwd, executable or CARGO_TARGET_DIR lies under the carry's
    # own unsuffixed family is "in use", so the worktree and the family are kept.
    def test_a_process_under_the_carry_family_marks_it_in_use(self):
        family = os.path.join(self.pool, "family", f"carry-{self.C12}-eprfs")
        proc = Path(self.pool, "proc")
        proc.mkdir()
        # Keep real process state and restrict the inventory to this fixture's processes.
        (proc / str(os.getpid())).symlink_to(f"/proc/{os.getpid()}")

        def in_use(worktree):
            return W["_carry_paths_in_use"](worktree, self.pool, str(proc))

        self.assertFalse(in_use(self.worktree))
        exe = os.path.join(self.slot(), "debug", "sleeper")
        shutil.copy(os.path.realpath(sys.executable), exe)
        target_env = {**os.environ, "CARGO_TARGET_DIR": os.path.join(family, "x")}
        cases = (("cwd", sys.executable, {"cwd": family}),
                 ("CARGO_TARGET_DIR", sys.executable, {"env": target_env}),
                 ("exe", exe, {}))
        for name, binary, kwargs in cases:
            with self.subTest(by=name):
                sleeper = subprocess.Popen([binary, "-I", "-S", "-c", "import time; time.sleep(30)"], **kwargs)
                entry = proc / str(sleeper.pid)
                try:
                    entry.symlink_to(f"/proc/{sleeper.pid}")
                    self.assertTrue(in_use(self.worktree), name)
                finally:
                    sleeper.kill()
                    sleeper.wait()
                    entry.unlink(missing_ok=True)
        self.assertFalse(in_use(self.worktree))
        self.assertFalse(in_use(os.path.join(self.pool, "not-a-carry")))

        # A foreign process the device cannot inspect must keep the assets.
        readlink = os.readlink

        def denied_cwd(path, *args, **kwargs):
            if path == str(proc / str(os.getpid()) / "cwd"):
                raise PermissionError(path)
            return readlink(path, *args, **kwargs)

        with mock.patch.object(os, "readlink", side_effect=denied_cwd):
            self.assertTrue(in_use(self.worktree))

    def test_a_worktree_name_that_is_not_its_own_family_name_prunes_nothing(self):
        for base in (f"carry-{self.C12}-EPRFS", f"carry-{self.C12}-eprfs-", f"carry-{self.C12}-eprfs_",
                     f"Carry-{self.C12}-eprfs"):
            with self.subTest(name=base):
                self.assertIsNone(W["carry_family_name"](os.path.join(self.pool, base)))
                lines = W["prune_carry_family"](self.CHECKOUT, self.pool, os.path.join(self.pool, base),
                                                W["run_command"])
                self.assertEqual(lines, [f"pool family for {base} left: the worktree name is not its own family name"])
                self.assertTrue(os.path.exists(os.path.join(self.slot(), "debug", "artifact")))

    # F3 cleanup review 1 and 3: one order for every removal path: in use => retained and nothing
    # removed; the worktree; then, only once it is gone, the family.
    def watch(self, removal):
        watch = W["CarryWatch"].__new__(W["CarryWatch"])
        watch.trusted, watch.pool, watch.runner = self.CHECKOUT, self.pool, W["run_command"]
        watch.remove_carry_owned = removal
        return watch

    def test_a_kept_worktree_keeps_its_family(self):
        os.makedirs(self.worktree)
        calls = []
        watch = self.watch(lambda *args: (calls.append(args) or (["refused nothing"], True)))
        with mock.patch.dict(W["CarryWatch"].cleanup.__globals__, {"_carry_paths_in_use": lambda *a: False}):
            lines, failed, retained = watch.remove_carry_and_family(self.worktree, None, [])
        self.assertEqual((failed, retained, len(calls)), (True, False, 1))
        self.assertIn(f"pool family carry-{self.C12}-eprfs kept: the carry worktree is still present", lines)
        self.assertTrue(os.path.exists(os.path.join(self.slot(), "debug", "artifact")))

    def test_a_worktree_still_in_use_is_retained_and_neither_it_nor_its_family_is_touched(self):
        os.makedirs(self.worktree)
        calls = []
        watch = self.watch(lambda *args: (calls.append(args) or ([], False)))
        with mock.patch.dict(W["CarryWatch"].cleanup.__globals__, {"_carry_paths_in_use": lambda *a: True}):
            lines, failed, retained = watch.remove_carry_and_family(self.worktree, None, [])
        self.assertEqual((lines, failed, retained, calls),
                         (["carry worktree retained: a process still names it"], False, True, []))
        self.assertTrue(os.path.exists(os.path.join(self.slot(), "debug", "artifact")))

    def test_a_failed_module_registration_does_not_keep_the_family_once_the_worktree_is_gone(self):
        watch = self.watch(lambda *args: (["module registration x cleanup failed: OSError: busy"], True))
        lines, failed, retained = watch.remove_carry_and_family(self.worktree, None, ["x"])
        self.assertEqual((failed, retained), (True, False))
        self.assertIn(f"pool family carry-{self.C12}-eprfs slots removed", lines)
        self.assertFalse(os.path.exists(self.slot()))

    def test_the_restart_prune_removes_the_family_after_the_worktree(self):
        order = []
        watch = self.watch(lambda *args: (order.append("worktree") or ([], False)))
        watch.receipt_lines = []
        real = W["prune_carry_family"]

        def pruning(*args):
            order.append("family")
            return real(*args)
        with mock.patch.dict(W["CarryWatch"].cleanup.__globals__, {"prune_carry_family": pruning}):
            self.assertIsNone(watch._remove_receipted(self.worktree, None, []))
        self.assertEqual(order, ["worktree", "family"])
        self.assertIn(f"pool family carry-{self.C12}-eprfs slots removed", watch.receipt_lines)
        self.assertFalse(os.path.exists(self.slot()))


class CarriedStopAgainstRealGateLiveTest(unittest.TestCase):
    """The carried stop against the real gate-live.mjs and a real gate process. Before the fix the
    carrier asked `stop --now`, which confirms only once the run has closed, while only the carrier
    itself closes a carried run (after its stop is confirmed): every real carried stop was
    unconfirmed and retained. The stubbed tests passed because their fake gate-live wrote the
    run's close itself, which the real one never does."""

    HONOUR = r"""
import json, os, subprocess, sys, time
run, gate_live, mode = os.environ["GATE_LIVE_RUN"], sys.argv[1], sys.argv[2]
if mode == "green":
    # Finishes green by itself once the carrier has decided its stop (the go file), before any
    # stop request is made.
    while not os.path.exists(sys.argv[3]):
        time.sleep(0.02)
    subprocess.run(["node", gate_live, "event", "--run", run, "--json", json.dumps({
        "kind": "gate-verdict", "project": "eprfs"})], check=True)
    sys.exit(0)
while True:
    events = [json.loads(line) for line in open(run) if line.strip()]
    asked = [e for e in events if e.get("kind") == "stop-request" and e.get("immediate")]
    if asked:
        break
    time.sleep(0.05)
if mode == "ignore":
    time.sleep(600)
if mode == "self-close":
    # The runner ends the run itself, green, and names no request: no gate-stopped record.
    subprocess.run(["node", gate_live, "event", "--run", run, "--json", json.dumps({
        "kind": "gate-verdict", "project": "eprfs"})], check=True)
    subprocess.run(["node", gate_live, "close", "--run", run, "--outcome", "passed"], check=True)
    sys.exit(0)
if mode == "self-close-linger":
    subprocess.run(["node", gate_live, "close", "--run", run, "--outcome", "passed"], check=True)
    time.sleep(600)
subprocess.run(["node", gate_live, "event", "--run", run, "--json", json.dumps({
    "kind": "gate-stopped", "project": "eprfs", "requests": [asked[0]["id"]], "signal": "SIGTERM",
    "evidence": "none"})], check=True)
if mode == "linger":
    time.sleep(600)
sys.exit(143)
"""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="carried-stop-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        # A trusted root that is not a Git checkout: gate-live keeps its run logs under it.
        # gate-live.mjs runs as main only when its own path is not a symlink, so it is copied; the
        # modules it imports are linked to this checkout's.
        source = Path(W["REPO_ROOT"]) / "genesis" / "orchestrator"
        orchestrator = self.tmp / "genesis" / "orchestrator"
        orchestrator.mkdir(parents=True)
        for entry in source.iterdir():
            if entry.name == "gate-live.mjs":
                shutil.copy2(entry, orchestrator / entry.name)
            else:
                (orchestrator / entry.name).symlink_to(entry)
        self.gate_live = str(self.tmp / "genesis" / "orchestrator" / "gate-live.mjs")
        self.children = []
        self.addCleanup(self.reap)

    def reap(self):
        for child in self.children:
            if child.poll() is None:
                child.kill()
                child.wait()

    def carry(self, mode, stop_reason=lambda: None, deadline_s=0.5, **bounds):
        real_popen = subprocess.Popen

        def popen(argv, *args, **kwargs):
            if list(argv[:2]) != ["just", "gate"]:  # gate-live itself, and every other call: real
                return real_popen(argv, *args, **kwargs)
            child = real_popen([sys.executable, "-c", self.HONOUR, self.gate_live, mode,
                                str(self.tmp / "go")],
                               env={**kwargs["env"], "PATH": os.environ["PATH"]}, stdin=kwargs.get("stdin"),
                               stdout=kwargs.get("stdout"), stderr=kwargs.get("stderr"))
            self.children.append(child)
            return child

        globals_ = W["run_carried_gate"].__globals__
        started = time.monotonic()
        with mock.patch.object(globals_["subprocess"], "Popen", side_effect=popen), \
                mock.patch.dict(os.environ, {"GIT_CEILING_DIRECTORIES": str(self.tmp.parent)}), \
                mock.patch.dict(globals_, bounds):
            result = W["run_carried_gate"](
                str(self.tmp), str(self.tmp), "a" * 40, "eprfs", {},
                time.monotonic() + deadline_s, stop_reason, runner=W["run_command"])
        return result, time.monotonic() - started

    def events(self, run_log):
        return [json.loads(line) for line in Path(run_log).read_text().splitlines() if line.strip()]

    def test_a_deadline_stop_on_a_gate_that_honours_it_is_confirmed_and_the_run_closed(self):
        (code, _, err, stopped, run_log, settled, verdict, exited_at), seconds = self.carry("honour")
        self.assertEqual(stopped, "carry deadline reached")
        self.assertTrue(settled, err)
        self.assertEqual(code, 143)
        self.assertFalse(verdict)
        self.assertIsNotNone(exited_at)
        kinds = [event["kind"] for event in self.events(run_log)]
        self.assertEqual(kinds.count("gate-stopped"), 1)
        self.assertEqual(kinds[-1], "run-close")
        self.assertEqual(self.events(run_log)[-1]["outcome"], "interrupted")
        self.assertLess(seconds, 20, "confirmed in seconds, not after gate-live's wait")

    def test_a_gate_that_records_the_stop_but_does_not_exit_stays_unconfirmed_and_retained(self):
        (code, _, err, _, run_log, settled, _, _), _ = self.carry("linger", CARRY_STOP_EXIT_S=2)
        self.assertFalse(settled)
        self.assertIn("gate stop unconfirmed: gate-stopped names this carrier's request, but its "
                      "process still runs", err)
        self.assertNotIn("run-close", [event["kind"] for event in self.events(run_log)])

    def test_a_gate_that_ignores_the_stop_stays_unconfirmed_and_retained(self):
        (code, _, err, _, run_log, settled, _, _), _ = self.carry("ignore", CARRY_STOP_WAIT_S=1)
        self.assertFalse(settled)
        self.assertIn("gate stop unconfirmed after 3 attempts", err)
        self.assertNotIn("run-close", [event["kind"] for event in self.events(run_log)])

    def test_a_gate_green_by_itself_after_the_stop_decision_settles_stopped_and_unverdicted(self):
        # Ruling 1 and 2: the child exits between the decision and the stop request (the old
        # bypass). The first half is that exit; the carrier still observes it, and the run settles
        # stopped: closed interrupted, no verdict reported although the gate wrote one.
        def decide():
            (self.tmp / "go").touch()
            deadline = time.monotonic() + 20
            while self.children[0].poll() is None and time.monotonic() < deadline:
                time.sleep(0.02)
            return "carry switched off"

        (code, _, err, stopped, run_log, settled, verdict, exited_at), _ = self.carry(
            "green", stop_reason=decide, deadline_s=60)
        self.assertEqual((code, stopped, settled, verdict), (0, "carry switched off", True, False), err)
        self.assertIsNotNone(exited_at)
        events = self.events(run_log)
        self.assertNotIn("stop-request", [event["kind"] for event in events])
        self.assertIn("gate-verdict", [event["kind"] for event in events])
        self.assertEqual(events[-1], {**events[-1], "kind": "run-close", "outcome": "interrupted"})

    def test_a_run_closed_by_its_runner_without_gate_stopped_settles_stopped_and_unverdicted(self):
        # Ruling 1 and 2: the runner's own close (no gate-stopped naming the request) is a first half
        # only; the carrier observes its child's exit, and the run settles stopped with no verdict.
        (code, _, err, stopped, run_log, settled, verdict, _), seconds = self.carry("self-close")
        self.assertEqual((code, stopped, settled, verdict), (0, "carry deadline reached", True, False), err)
        kinds = [event["kind"] for event in self.events(run_log)]
        self.assertNotIn("gate-stopped", kinds)
        self.assertIn("run-close", kinds)
        self.assertLess(seconds, 20)

    def test_a_runner_close_whose_process_does_not_exit_stays_unconfirmed_and_retained(self):
        # The exit observation is required after every first half, the runner's close included.
        (code, _, err, _, _, settled, _, _), _ = self.carry("self-close-linger", CARRY_STOP_EXIT_S=2)
        self.assertFalse(settled)
        self.assertIn("gate stop unconfirmed: the run was closed by its runner, but its process "
                      "still runs", err)

    def test_until_stopped_is_refused_without_now_and_writes_nothing(self):
        run = subprocess.run(["node", self.gate_live, "open", "--sha", "a" * 40, "--target", "t"],
                             cwd=self.tmp, capture_output=True, text=True,
                             env={**os.environ, "GIT_CEILING_DIRECTORIES": str(self.tmp.parent)})
        self.assertEqual(run.returncode, 0, run.stderr)
        log = run.stdout.strip()
        before = Path(log).read_text()
        refused = subprocess.run(["node", self.gate_live, "stop", "--run", log, "--until-stopped"],
                                 cwd=self.tmp, capture_output=True, text=True)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("--until-stopped needs --now", refused.stderr + refused.stdout)
        self.assertEqual(Path(log).read_text(), before)

if __name__ == "__main__":
    unittest.main()

