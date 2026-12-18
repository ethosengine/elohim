#!/usr/bin/env python3
"""quiesce-timeline.py first_converged_* fields: the first PASS poll, additive
beside the sustain-window verdict (which must stay unchanged).

Named ci_harvest_* so the orchestrator-tree harvest leg runs it.
Run: python3 -I -B -S .claude/scripts/_lib/__tests__/ci_harvest_quiesce_first_converged_test.py
"""
import importlib.util
import io
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

SCRATCH_PARENT = Path(tempfile.gettempdir()).resolve()
WORKTREE_ROOT = Path(__file__).resolve().parents[4]
if SCRATCH_PARENT == WORKTREE_ROOT or WORKTREE_ROOT in SCRATCH_PARENT.parents:
    raise RuntimeError("REFUSED: set TMPDIR outside the tree")

here = Path(__file__).resolve()
root = None
for _ in range(8):
    if (here / "genesis" / "scripts" / "quiesce-timeline.py").is_file():
        root = here
        break
    here = here.parent
assert root, "repo root not found"
spec = importlib.util.spec_from_file_location("qt", root / "genesis" / "scripts" / "quiesce-timeline.py")
qt = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qt)

START = "fleet-quiesce[2026-08-24T18:00:00Z]: starting — deadline=1200s poll=10s sustain=33s content=elohim-host-landing\n"
LOG = START + """fleet-quiesce[2026-08-24T18:00:00Z]: FAIL A-caughtUp=False B-caughtUp=True A-quiesced=False(actionable=None) — (A-not-caughtUp A-not-quiesced)
fleet-quiesce[2026-08-24T18:00:10Z]: PASS A-caughtUp=True B-caughtUp=True A-quiesced=True — sustained 0s, need 33s
fleet-quiesce[2026-08-24T18:00:40Z]: PASS A-caughtUp=True B-caughtUp=True A-quiesced=True — sustained 30s, need 33s
fleet-quiesce[2026-08-24T18:00:50Z]: PASS A-caughtUp=True B-caughtUp=True A-quiesced=True — sustained 40s, need 33s
FLEET QUIESCENT (A-QUIESCED; B excluded from predicate)
"""


def p(ts, verdict, body):
    return f"fleet-quiesce[2026-08-24T{ts}Z]: {verdict} A-caughtUp=True — {body}\n"


NONE4 = ("first_converged_s", "first_converged_at", "first_converged_poll", "first_converged_ref")


class FirstConverged(unittest.TestCase):
    def test_first_converged_after_initial_fail(self):
        r = qt.parse_quiesce(None, LOG, None, source="local")
        self.assertEqual(r["first_converged_s"], 10)
        self.assertEqual(r["first_converged_poll"], 2)
        self.assertEqual(r["first_converged_ref"], "gate_start")
        self.assertEqual(r["first_converged_at"], "2026-08-24T18:00:10Z")
        self.assertEqual(r["best_window_s"], 40)
        self.assertEqual(r["time_to_verdict_s"], 50)
        self.assertEqual(r["outcome"], "measured")
        self.assertEqual(r["resets"], 0)
        self.assertEqual(r["blocking_legs"], {"A-not-caughtUp": 1, "A-not-quiesced": 1})

    def test_first_poll_already_pass_reads_zero(self):
        log = (START.replace("18:00:00", "18:00:00")
               + p("18:00:00", "PASS", "anchor set (sustain window opened)")
               + p("18:01:00", "PASS", "elapsed 60s < sustain 330s, waiting")
               + p("18:06:02", "PASS", "sustained 362s, sweeps advanced 10 -> 11")
               + "FLEET QUIESCENT (A-QUIESCED)\n")
        r = qt.parse_quiesce(1, log, "SUCCESS")
        self.assertEqual(r["first_converged_s"], 0)
        self.assertEqual(r["first_converged_poll"], 1)
        self.assertEqual(r["time_to_verdict_s"], 362)
        self.assertEqual(r["best_window_s"], 362)

    def test_never_converged_is_null_not_zero(self):
        log = (START + p("18:00:00", "FAIL", "(A-not-quiesced)")
               + p("18:00:10", "FAIL", "(A-not-quiesced)")
               + "FLEET-CHURNING: DID NOT MEASURE\n")
        r = qt.parse_quiesce(2, log, "FAILURE")
        self.assertEqual(r["outcome"], "no_measure")
        for k in NONE4:
            self.assertIsNone(r[k])

    def test_reset_then_sustain_reports_first_pass(self):
        log = (START + p("18:00:00", "PASS", "anchor set (sustain window opened)")
               + p("18:01:00", "PASS", "elapsed 60s < sustain 330s, waiting")
               + p("18:02:00", "FAIL", "resetting sustain window (A-not-quiesced)")
               + p("18:03:00", "PASS", "anchor set (sustain window opened)")
               + p("18:09:02", "PASS", "sustained 362s, sweeps advanced 10 -> 11")
               + "FLEET QUIESCENT (A-QUIESCED)\n")
        r = qt.parse_quiesce(3, log, "SUCCESS")
        self.assertEqual(r["first_converged_poll"], 1)
        self.assertEqual(r["first_converged_s"], 0)
        self.assertEqual(r["resets"], 1)
        self.assertEqual(r["outcome"], "measured")

    def test_missing_starting_line_falls_back(self):
        r = qt.parse_quiesce(4, LOG.replace(START, ""), "SUCCESS")
        self.assertEqual(r["first_converged_ref"], "first_poll")
        self.assertEqual(r["first_converged_s"], 10)

    def test_starting_line_of_the_converging_run_is_the_reference(self):
        late = "fleet-quiesce[2026-08-24T18:30:00Z]: starting — deadline=1200s poll=10s sustain=33s content=x\n"
        r = qt.parse_quiesce(5, LOG + late, "SUCCESS")
        self.assertEqual(r["first_converged_ref"], "gate_start")
        self.assertEqual(r["first_converged_s"], 10)

    def test_interrupted_still_untrusted(self):
        r = qt.parse_quiesce(1373, LOG, "ABORTED")
        self.assertEqual(r["outcome"], "interrupted")
        self.assertIs(r["verdict_trustworthy"], False)
        out = io.StringIO()
        with redirect_stdout(out):
            qt.render([r])
        self.assertNotIn("first-converged:", out.getvalue())

    def test_render_tolerates_legacy_rows(self):
        legacy = {"build": 1300, "source": "fleet", "labels": {}, "outcome": "measured",
                  "build_result": "SUCCESS", "observed_at": "2026-08-20T16:35:30Z", "polls": 7,
                  "time_to_verdict_s": 362, "best_window_s": 362, "resets": 0,
                  "blocking_legs": {}, "verdict_trustworthy": True}
        new = qt.parse_quiesce(1301, LOG, "SUCCESS")
        out = io.StringIO()
        with redirect_stdout(out):
            qt.render([legacy, new])
        text = out.getvalue()
        self.assertIn("first-ok", text)
        row = next(l for l in text.splitlines() if l.strip().startswith("1300"))
        self.assertIn("—", row)
        self.assertIn("first-converged: min 10s / max 10s", text)


if __name__ == "__main__":
    unittest.main()
