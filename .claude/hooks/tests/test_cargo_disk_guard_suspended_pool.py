"""Rule 3 judges the host's I/O pressure, except while a ZFS pool reads SUSPENDED: then the
host number is not a disk reading and the rule judges this container's own io.pressure.

Run: python3 -m unittest discover -s .claude/hooks/tests -p 'test_cargo_disk_guard*.py'
(CARGO_GUARD_HOOK_UNDER_TEST names another copy of the hook to load.)
"""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock


HOOK = Path(os.environ.get('CARGO_GUARD_HOOK_UNDER_TEST')
            or Path(__file__).resolve().parents[1] / 'cargo-disk-guard.py')
spec = importlib.util.spec_from_file_location('cargo_disk_guard_suspended_pool', HOOK)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


def psi_text(full10, some60):
    return (f'some avg10={full10:.2f} avg60={some60:.2f} avg300=0.00 total=1\n'
            f'full avg10={full10:.2f} avg60={full10:.2f} avg300=0.00 total=1\n')


class SuspendedPoolTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.proc = self.root / 'proc'
        self.proc.mkdir()
        self.kstat = self.root / 'zfs'
        self.kstat.mkdir()
        self.host = self.root / 'host-io-pressure'
        self.own = self.root / 'own-io-pressure'
        for patch in (
            mock.patch.object(guard, 'PROC_DIR', str(self.proc)),
            mock.patch.object(guard, 'PSI_FILE', str(self.host)),
            mock.patch.object(guard, 'OWN_PSI_FILE', str(self.own)),
            mock.patch.object(guard, 'ZFS_KSTAT_DIR', str(self.kstat)),
            mock.patch.object(guard, 'disk_pct', return_value=50),
            mock.patch.object(guard, 'read_policy', return_value=(85, 75)),
            mock.patch.object(guard, 'read_io_policy', side_effect=lambda: dict(guard.IO_DEFAULTS)),
            mock.patch.dict(os.environ, {'CARGO_BUILD_JOBS': '1'}),
            mock.patch.object(guard.os, 'kill'),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def pool(self, name, state):
        d = self.kstat / name
        d.mkdir(exist_ok=True)
        (d / 'state').write_text(state + '\n')

    def run_hook(self, command='just gate eprfs'):
        out = io.StringIO()
        data = {'tool_name': 'Bash', 'cwd': '/scratch', 'tool_input': {'command': command}}
        with mock.patch.object(guard.sys, 'stdin', io.StringIO(json.dumps(data))), contextlib.redirect_stdout(out):
            try:
                guard.main()
            except SystemExit as e:
                self.assertEqual(e.code, 0)
        lines = out.getvalue().splitlines()
        return json.loads(lines[0])['hookSpecificOutput'] if lines else {}

    def denied(self, result):
        return result.get('permissionDecision') == 'deny'

    def test_a_busy_host_disk_still_denies_when_no_pool_is_suspended(self):
        self.host.write_text(psi_text(31.0, 37.0))
        self.own.write_text(psi_text(1.0, 1.0))
        self.pool('rpool', 'ONLINE')
        result = self.run_hook()
        self.assertTrue(self.denied(result))
        self.assertIn('HOST I/O PRESSURE', result['permissionDecisionReason'])

    def test_a_suspended_pool_sets_the_host_reading_aside_for_our_own(self):
        self.host.write_text(psi_text(31.0, 37.0))
        self.own.write_text(psi_text(1.0, 1.0))
        self.pool('rpool', 'ONLINE')
        self.pool('backup', 'SUSPENDED')
        self.assertFalse(self.denied(self.run_hook()))

    def test_our_own_stall_under_a_suspended_pool_still_denies_and_says_whose(self):
        self.host.write_text(psi_text(31.0, 37.0))
        self.own.write_text(psi_text(24.0, 12.0))
        self.pool('backup', 'SUSPENDED')
        result = self.run_hook()
        self.assertTrue(self.denied(result))
        reason = result['permissionDecisionReason']
        self.assertIn('OWN I/O PRESSURE', reason)
        self.assertIn('backup', reason)

    def test_own_some_avg60_alone_denies_under_a_suspended_pool(self):
        self.host.write_text(psi_text(5.0, 5.0))
        self.own.write_text(psi_text(3.0, 55.0))
        self.pool('backup', 'SUSPENDED')
        self.assertTrue(self.denied(self.run_hook()))

    def test_without_an_own_reading_the_host_stands(self):
        self.host.write_text(psi_text(31.0, 37.0))
        self.pool('backup', 'SUSPENDED')  # self.own was never written
        result = self.run_hook()
        self.assertTrue(self.denied(result))
        self.assertIn('HOST I/O PRESSURE', result['permissionDecisionReason'])

    def test_a_light_command_is_never_gated(self):
        self.host.write_text(psi_text(90.0, 90.0))
        self.own.write_text(psi_text(90.0, 90.0))
        self.assertFalse(self.denied(self.run_hook('ls -la')))


if __name__ == '__main__':
    unittest.main()
