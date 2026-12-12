#!/usr/bin/env python3
"""berth-session hook: the SessionStart deadline and the prompt heartbeat's store resolution.

Run: python3 -m unittest discover -s .claude/hooks/__tests__ -p 'berth_session_test.py'
"""
from __future__ import annotations

import importlib.machinery
import importlib.util
import json
import os
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

HOOKS = Path(__file__).resolve().parent.parent


def load():
    path = str(HOOKS / "berth-session.py")
    loader = importlib.machinery.SourceFileLoader("berth_session_under_test", path)
    spec = importlib.util.spec_from_file_location("berth_session_under_test", path, loader=loader)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


bs = load()


class FakeClock:
    def __init__(self):
        self.t = 100.0

    def __call__(self):
        return self.t


class Deadline(unittest.TestCase):
    def runner(self, clock, costs, seen):
        """A fake subprocess.run: records the timeout it was handed and advances the clock."""
        it = iter(costs)

        def run(argv, capture_output=True, text=True, timeout=None):
            seen.append((os.path.basename(argv[1]), argv[2] if len(argv) > 2 else "", timeout))
            cost = next(it)
            if cost is None or cost >= timeout:
                clock.t += timeout
                raise subprocess.TimeoutExpired(argv, timeout)
            clock.t += cost
            return subprocess.CompletedProcess(argv, 0, stdout="ok\n", stderr="")
        return run

    def test_moor_then_status_get_what_remains(self):
        c = FakeClock()
        seen = []
        out = bs.berth_lines("s", bs.Budget(8.0, clock=c), run=self.runner(c, [4, 1], seen))
        self.assertEqual([(n, v) for n, v, _ in seen], [("berth", "moor"), ("berth", "status")])
        self.assertEqual([round(t, 3) for _, _, t in seen], [6, 4.0])
        self.assertIn("BERTH: moored as s", out)
        self.assertNotIn("skipped", out)

    def test_moor_timeout_is_named_without_argv(self):
        c = FakeClock()
        out = bs.berth_lines("s", bs.Budget(8.0, clock=c), run=self.runner(c, [None], []))
        self.assertIn("BERTH: unavailable (timed out after 6.0s)", out)
        self.assertNotIn("['", out)

    def test_skipped_line_when_deadline_spent(self):
        c = FakeClock()
        b = bs.Budget(8.0, clock=c)
        c.t += 7.95
        seen = []
        out = bs.berth_lines("s", b, run=self.runner(c, [], seen))
        self.assertEqual(seen, [])
        self.assertIn("SESSION-START: skipped berth moor/status", out)

    def test_status_skipped_keeps_moored_line_and_names_only_status(self):
        c2 = FakeClock()
        b2 = bs.Budget(8.0, clock=c2)
        c2.t += 2.1  # moor gets 5.9s, finishes in 5.75 → 0.15s left
        out = bs.berth_lines("s", b2, run=self.runner(c2, [5.75], []))
        self.assertIn("BERTH: moored as s", out)
        self.assertIn("berth status skipped", out)
        self.assertIn("berth inbox --session s", out)
        self.assertIn("SESSION-START: skipped berth status ", out)
        self.assertIn(f"{bs.HOOK_TIMEOUT_S}s", out)


class OverrunCheck(unittest.TestCase):
    def test_reads_berths_own_store_not_a_host_path(self):
        """The heartbeat asks berth where its store is; with no overrun lease it spawns nothing."""
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "leases.json"), "w") as f:
                json.dump({"mesh": {"holder": "x", "claimed_at": time.time(), "ttl_s": 3600}}, f)
            fake = mock.Mock()
            fake.store_dir.return_value = d
            with mock.patch.object(bs, "_berth", return_value=fake), \
                    mock.patch.object(bs.subprocess, "Popen") as popen:
                bs.berth_overrun_check()
            fake.store_dir.assert_called_once_with()
            popen.assert_not_called()

    def test_overrun_lease_is_handed_to_berth(self):
        with tempfile.TemporaryDirectory() as d:
            with open(os.path.join(d, "leases.json"), "w") as f:
                json.dump({"mesh": {"holder": "x", "claimed_at": time.time() - 100, "ttl_s": 10}}, f)
            fake = mock.Mock()
            fake.store_dir.return_value = d
            with mock.patch.object(bs, "_berth", return_value=fake), \
                    mock.patch.object(bs.subprocess, "Popen") as popen:
                bs.berth_overrun_check()
            self.assertEqual(popen.call_args[0][0][-2:], ["overrun-check", "mesh"])

    def test_no_host_path_in_source(self):
        self.assertNotIn("/projects", (HOOKS / "berth-session.py").read_text())


if __name__ == "__main__":
    unittest.main()
