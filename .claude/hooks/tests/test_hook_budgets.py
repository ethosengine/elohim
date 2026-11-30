"""
epr-meta-resolver ends inside its 3 s harness budget when `epr` is slow (observed 2026-11-25: PreToolUse:Write
3088 ms), and `epr_client` still loads by filename the way stasis_control.worker() loads it.
"""
import fcntl
import importlib.util
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import unittest.mock

REPO = Path(__file__).resolve().parents[3]
RESOLVER = REPO / '.claude/hooks/epr-meta-resolver.py'
SENSE = REPO / '.claude/hooks/dialogue-stasis-sense.py'
BUDGET = 3.0  # the harness's timeout for both hooks


class ResolverBudgetTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def run_hook(self, hook, event, env):
        started = time.monotonic()
        result = subprocess.run([sys.executable, str(hook)], input=json.dumps(event), text=True,
                                capture_output=True, env=env, timeout=20)
        return result, time.monotonic() - started

    def test_resolver_skips_a_slow_epr_inside_the_budget(self):
        stubs = self.root / 'bin'
        stubs.mkdir()
        epr = stubs / 'epr'
        epr.write_text('#!/bin/sh\nsleep 10\n')
        epr.chmod(epr.stat().st_mode | stat.S_IXUSR)
        env = {k: v for k, v in os.environ.items() if k not in {'EPR_BIN', 'EPR_SESSION_RESOLVING'}}
        env.update(PATH=f'{stubs}:{os.environ["PATH"]}', CLAUDE_PROJECT_DIR=str(REPO),
                   EPR_CLIENT_CACHE_TTL='0')
        target = REPO / 'genesis/docs/hook-budget-probe.md'
        event = {'session_id': 'hook-budget', 'hook_event_name': 'PreToolUse', 'tool_name': 'Write',
                 'tool_input': {'file_path': str(target), 'content': 'probe\n'}, 'cwd': str(REPO)}
        result, seconds = self.run_hook(RESOLVER, event, env)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertLess(seconds, BUDGET, f'{seconds:.2f}s')
        self.assertIn('epr-meta-resolver: skipped', result.stderr)
        self.assertEqual(len([l for l in result.stderr.splitlines() if 'skipped' in l]), 1, result.stderr)

    def test_epr_client_loads_by_filename_as_the_native_worker_does(self):
        spec = importlib.util.spec_from_file_location('stasis_epr_client', REPO / '.claude/scripts/_lib/epr_client.py')
        client = importlib.util.module_from_spec(spec)
        code = ('import importlib.util,sys\n'
                f'spec = importlib.util.spec_from_file_location("stasis_epr_client", {str(spec.origin)!r})\n'
                'm = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)\n'
                'assert callable(m.resolve_binary) and m.deadline.cap(2, "x") == 2\n')
        result = subprocess.run([sys.executable, '-c', code], cwd=self.root, capture_output=True, text=True,
                                env={k: v for k, v in os.environ.items() if k != 'PYTHONPATH'})
        self.assertEqual((result.returncode, result.stderr), (0, ''))

    def test_dialogue_sensor_fails_open_before_a_slow_child_reaches_the_harness_limit(self):
        child = self.root / 'slow-child'
        child.write_text('#!/bin/sh\nsleep 10\n')
        child.chmod(child.stat().st_mode | stat.S_IXUSR)
        env = {k: v for k, v in os.environ.items() if not k.startswith('STASIS_')}
        env.update(CLAUDE_PROJECT_DIR=str(self.root),
                   STASIS_JOURNAL_ROOT=str(self.root / 'journal'),
                   STASIS_COORDINATOR_BIN=str(child), EPR_BIN=str(child),
                   STASIS_SENSE_DEADLINE_S='0.15')
        event = {'session_id': 'hook-budget', 'hook_event_name': 'SessionStart'}
        result, seconds = self.run_hook(SENSE, event, env)
        # Its children are cut at the time left, so it ends inside the budget and still says
        # what it could not read, rather than going silent.
        self.assertEqual((result.returncode, result.stderr), (0, ''), result.stderr)
        self.assertIn('coordinator unknown', result.stdout)
        self.assertLess(seconds, BUDGET, f'{seconds:.2f}s')
        self.assertFalse((self.root / 'journal').exists(), 'deadline path writes no partial journal')


    def run_sensor_in_process(self, payload, fake_control, before_commit=None):
        """main() of a fresh copy of the sensor, in this process, with stasis_control replaced.
        `before_commit(module)` runs after the scan and relay, just before the journal commit."""
        import contextlib
        import io
        spec = importlib.util.spec_from_file_location('dss_under_test', SENSE)
        module = importlib.util.module_from_spec(spec)
        env = {'STASIS_JOURNAL_ROOT': str(self.root / 'journal'), 'CLAUDE_PROJECT_DIR': str(self.root),
               'STASIS_SENSE_DEADLINE_S': '30.0'}
        out, err = io.StringIO(), io.StringIO()
        saved = sys.modules.get('stasis_control')
        old_env = {k: os.environ.get(k) for k in env}
        try:
            os.environ.update(env)
            sys.modules['stasis_control'] = fake_control
            spec.loader.exec_module(module)
            if before_commit:
                real_relay = module.relay

                def relay(j):
                    result = real_relay(j)
                    before_commit(module)
                    return result
                module.relay = relay
            with unittest.mock.patch.object(sys, 'stdin', io.StringIO(json.dumps(payload))), \
                    contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                try:
                    module.main()
                except module.InnerDeadlineExceeded:
                    pass
        finally:
            for key, value in old_env.items():
                if value is None:
                    os.environ.pop(key, None)
                else:
                    os.environ[key] = value
            if saved is None:
                sys.modules.pop('stasis_control', None)
            else:
                sys.modules['stasis_control'] = saved
        return module, out.getvalue(), err.getvalue()

    def inert_control(self):
        import types
        fake = types.ModuleType('stasis_control')
        fake.mode = lambda: 'shadow'
        fake.question_answered = lambda payload: False
        fake.set_hook_deadline = lambda deadline: None
        fake.context = lambda event, message: message
        fake.live_hook = lambda repo, root, payload, normalized: None
        return fake

    def test_dialogue_sensor_cut_short_by_its_deadline_still_advances_its_transcript_cursor(self):
        # Row 108: a scan cut short and a deadline that passes before the journal commit must still
        # commit the cursor, or a loaded device rescans the same stretch on every call and never
        # progresses. Deterministic: the scan stops at its first check (SCAN_UNTIL 0), and the
        # deadline is moved into the past after the scan, just before the commit.
        transcript = self.root / 'transcript.jsonl'
        line = json.dumps({'type': 'assistant', 'message': {'content': 'x' * 200}}) + '\n'
        transcript.write_text(line * 1000)
        payload = {'session_id': 'hook-progress', 'hook_event_name': 'PostToolUse',
                   'transcript_path': str(transcript), 'tool_name': 'Bash',
                   'tool_input': {'command': 'true'}, 'tool_response': {}}

        def past_deadline(module):
            module.DEADLINE_AT = time.monotonic() - 1.0

        offsets = []
        for _ in range(2):
            with unittest.mock.patch.dict(os.environ, {'STASIS_SCAN_UNTIL_S': '0'}):
                self.run_sensor_in_process(payload, self.inert_control(), before_commit=past_deadline)
            state_path = self.root / 'journal' / 'hook-progress' / 'state.json'
            self.assertTrue(state_path.exists(), 'the commit did not run past the deadline')
            state = json.loads(state_path.read_text())
            offsets.append(max(c['offset'] for c in state['transcripts'].values()))
        self.assertGreater(offsets[0], 0)
        self.assertGreater(offsets[1], offsets[0], offsets)
        self.assertLess(offsets[1], transcript.stat().st_size, 'the fixture must outlast two scans')

    def test_a_decision_recorded_before_the_deadline_is_printed_after_it(self):
        # The integrator's reader on b8deb34c8: live_hook can write a park (and close the stall
        # as parked) before it returns its deny; a deadline that passes after that must not
        # drop the deny, or the journal says parked while the harness shows an ordinary prompt.
        import contextlib
        import io
        import types
        deny = json.dumps({'hookSpecificOutput': {'hookEventName': 'PreToolUse',
                                                  'permissionDecision': 'deny',
                                                  'permissionDecisionReason': 'parked'}})
        fake = types.ModuleType('stasis_control')
        fake.mode = lambda: 'live'
        fake.question_answered = lambda payload: False
        fake.set_hook_deadline = lambda deadline: None
        fake.context = lambda event, message: message
        recorded = []

        def live_hook(repo, root, payload, normalized):
            recorded.append('park')                        # the decision is on record ...
            module.DEADLINE_AT = time.monotonic() - 1.0     # ... and the inner deadline has passed
            return deny
        fake.live_hook = live_hook
        spec = importlib.util.spec_from_file_location('dss_under_test', SENSE)
        module = importlib.util.module_from_spec(spec)
        env = {'STASIS_JOURNAL_ROOT': str(self.root / 'journal'), 'CLAUDE_PROJECT_DIR': str(self.root),
               'STASIS_SENSE_DEADLINE_S': '30.0'}  # no race before live_hook; it moves the deadline
        payload = {'session_id': 'decision-print', 'hook_event_name': 'PreToolUse',
                   'tool_name': 'Bash', 'tool_input': {'command': 'true'}}
        out = io.StringIO()
        saved = sys.modules.get('stasis_control')
        old_env = {k: os.environ.get(k) for k in env}
        try:
            os.environ.update(env)
            sys.modules['stasis_control'] = fake
            spec.loader.exec_module(module)
            with unittest.mock.patch.object(sys, 'stdin', io.StringIO(json.dumps(payload))), \
                    contextlib.redirect_stdout(out):
                module.main()
        finally:
            for key, value in old_env.items():
                if value is None:
                    os.environ.pop(key, None)
                else:
                    os.environ[key] = value
            if saved is None:
                sys.modules.pop('stasis_control', None)
            else:
                sys.modules['stasis_control'] = saved
        self.assertEqual(recorded, ['park'])
        self.assertIn('"permissionDecision": "deny"', out.getvalue())


class SensorEarlyStopTest(unittest.TestCase):
    """The sensor's whole run ends inside its inner deadline, quietly, and records that it stopped."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def run_sensor(self, session, transcript, **extra):
        env = {k: v for k, v in os.environ.items() if not k.startswith('STASIS_') and k != 'EPR_BIN'}
        env.update(CLAUDE_PROJECT_DIR=str(REPO), STASIS_JOURNAL_ROOT=str(self.root / 'journal'), **extra)
        event = {'session_id': session, 'hook_event_name': 'PreToolUse', 'tool_name': 'Bash',
                 'tool_use_id': 't1', 'prompt_id': 'p1', 'tool_input': {'command': 'true'},
                 'transcript_path': str(transcript)}
        started = time.monotonic()
        result = subprocess.run([sys.executable, str(SENSE)], input=json.dumps(event), text=True,
                                capture_output=True, env=env, timeout=30)
        return result, time.monotonic() - started

    def big_transcript(self, megabytes):
        path = self.root / 'transcript.jsonl'
        line = json.dumps({'type': 'assistant', 'message': {'content': 'x' * 100}}) + '\n'
        path.write_text(line * (megabytes * 1024 * 1024 // len(line)))
        return path

    def early_stops(self, session):
        path = self.root / 'journal' / session / 'early-stops.jsonl'
        return [json.loads(l) for l in path.read_text().splitlines()] if path.exists() else []

    def test_a_large_scan_stops_at_the_deadline_exits_zero_and_records_where(self):
        transcript = self.big_transcript(48)
        result, seconds = self.run_sensor('early-scan', transcript, STASIS_BASELINE_TAIL_BYTES=str(1 << 40),
                                          STASIS_SENSE_DEADLINE_S='0.8', STASIS_SCAN_UNTIL_S='0.3')
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, '', ''), result.stderr)
        self.assertLess(seconds, BUDGET - 1.0, f'{seconds:.2f}s')
        state = json.loads((self.root / 'journal' / 'early-scan' / 'state.json').read_text())
        stops = state['scanStops']
        self.assertGreaterEqual(stops['count'], 1)
        self.assertLess(stops['offset'], stops['size'], 'the scan was meant to be cut short')

    def test_a_held_journal_lock_does_not_block_and_the_skip_is_recorded(self):
        directory = self.root / 'journal' / 'early-lock'
        directory.mkdir(parents=True)
        transcript = self.root / 'small.jsonl'
        transcript.write_text('')
        with (directory / 'journal.lock').open('a') as held:
            fcntl.flock(held, fcntl.LOCK_EX)
            result, seconds = self.run_sensor('early-lock', transcript, STASIS_SENSE_DEADLINE_S='1.4')
        self.assertEqual((result.returncode, result.stdout, result.stderr), (0, '', ''), result.stderr)
        self.assertLess(seconds, 1.4, f'{seconds:.2f}s')
        reasons = [r['reason'] for r in self.early_stops('early-lock')]
        self.assertEqual(reasons, ['journal-lock-busy'])

    def test_a_first_scan_reads_only_the_tail_and_says_how_much_it_skipped(self):
        transcript = self.big_transcript(8)
        result, _ = self.run_sensor('early-tail', transcript, STASIS_BASELINE_TAIL_BYTES=str(1 << 20))
        self.assertEqual((result.returncode, result.stderr), (0, ''), result.stderr)
        state = json.loads((self.root / 'journal' / 'early-tail' / 'state.json').read_text())
        size = transcript.stat().st_size
        self.assertGreater(state['baselineSkippedBytes'], size - (1 << 20) - 1)
        self.assertEqual(max(c['offset'] for c in state['transcripts'].values()), size)


if __name__ == '__main__':
    unittest.main()
