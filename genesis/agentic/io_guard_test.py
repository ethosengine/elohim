#!/usr/bin/env python3
"""io-guard: which PSI reading the guard acts on.

Run: python3 -m pytest -q genesis/agentic/io_guard_test.py
"""
import importlib.machinery
import importlib.util
import os
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRATCH = tempfile.mkdtemp(prefix="io-guard-test-")
HOST_PSI = os.path.join(SCRATCH, "host-io-pressure")
os.environ["IO_GUARD_PSI_FILE"] = HOST_PSI  # read once, at import


def load():
    path = str(HERE / "bin" / "io-guard")
    loader = importlib.machinery.SourceFileLoader("io_guard_under_test", path)
    spec = importlib.util.spec_from_file_location("io_guard_under_test", path, loader=loader)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


ig = load()


def psi(full10):
    return (f"some avg10={full10} avg60={full10} avg300={full10} total=1\n"
            f"full avg10={full10} avg60={full10} avg300={full10} total=1\n")


class ActingPsiTest(unittest.TestCase):
    def test_host_psi_is_primary_when_no_pool_is_suspended(self):
        self.assertEqual(ig.acting_psi(25.0, 0.5, []), (25.0, None))

    def test_suspended_pool_discounts_host_psi_for_own(self):
        value, why = ig.acting_psi(25.0, 0.5, ["backup"])
        self.assertEqual(value, 0.5)
        self.assertIn("backup SUSPENDED", why)

    def test_without_an_own_reading_the_host_stands(self):
        self.assertEqual(ig.acting_psi(25.0, None, ["backup"]), (25.0, None))

    def test_suspended_pools_read_from_kstat(self):
        with tempfile.TemporaryDirectory() as d:
            for name, state in [("tank", "ONLINE"), ("backup", "SUSPENDED")]:
                os.makedirs(os.path.join(d, name))
                Path(d, name, "state").write_text(state + "\n")
            os.makedirs(os.path.join(d, "arcstats.d"))  # not a pool: no state file
            self.assertEqual(ig.suspended_zfs_pools(d), ["backup"])
        self.assertEqual(ig.suspended_zfs_pools(os.path.join(SCRATCH, "absent")), [])


class TickTest(unittest.TestCase):
    """2026-12-09: a SUSPENDED `backup` pool held host `full avg10` at 5-27% while this
    container's own io.pressure read under 1%, and the guard paused a gate's cargo test for
    ~30 min at a time. Under a suspended pool the guard must judge on the stall we feel."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory(prefix="io-guard-tick-")
        self.addCleanup(self.dir.cleanup)
        base = Path(self.dir.name)
        self.cgroup = base / "cgroup"
        self.cgroup.mkdir()
        (self.cgroup / "io.stat").write_text("8:48 rbytes=0 wbytes=0 rios=0 wios=0\n")
        (self.cgroup / "io.pressure").write_text(psi(0.5))
        self.kstat = base / "kstat"
        (self.kstat / "tank").mkdir(parents=True)
        (self.kstat / "tank" / "state").write_text("ONLINE\n")
        os.environ["IO_GUARD_ZFS_KSTAT"] = str(self.kstat)
        self.addCleanup(os.environ.pop, "IO_GUARD_ZFS_KSTAT", None)
        Path(HOST_PSI).write_text(psi(25.0))
        store = ig.RG.StateStore(str(base / "store"))
        self.daemon = ig.Daemon(dict(ig.IO_DEFAULTS, guard_mode="observe"), store, dry_run=True)
        self.daemon.sensor = ig.WriteSensor(str(self.cgroup), 30)

    def test_host_pressure_from_a_busy_disk_still_counts(self):
        level, _, psi_seen, _ = self.daemon.tick()
        self.assertEqual(level, "hard")
        self.assertEqual(psi_seen["full_avg10"], 25.0)

    def test_host_pressure_from_a_suspended_pool_does_not(self):
        (self.kstat / "backup").mkdir()
        (self.kstat / "backup" / "state").write_text("SUSPENDED\n")
        level, _, psi_seen, _ = self.daemon.tick()
        self.assertEqual(level, "ok")
        self.assertEqual(psi_seen["host_full_avg10"], 25.0)
        self.assertEqual(psi_seen["full_avg10"], 0.5)
        self.assertIn("own", ig.status_line(self.daemon.store.read_state()))

    def test_our_own_stall_under_a_suspended_pool_still_acts(self):
        (self.kstat / "backup").mkdir()
        (self.kstat / "backup" / "state").write_text("SUSPENDED\n")
        (self.cgroup / "io.pressure").write_text(psi(12.0))
        level, *_ = self.daemon.tick()
        self.assertEqual(level, "high")


if __name__ == "__main__":
    unittest.main()
