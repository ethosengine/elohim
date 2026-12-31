"""Exercise both projected adapters with isolated reader state and a stub EPR."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest


REPO = Path(__file__).resolve().parents[3]


class WorkPresenceTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stub = self.root / 'epr'
        self.stub.write_text('''#!/usr/bin/env python3
import json, os, sys, time
while os.environ["HOLD"] and not os.path.exists("go"):
    time.sleep(0.02)
with open("calls", "a") as f:
    print(json.dumps(sys.argv[1:]), file=f)
sys.stdout.write(os.environ["TEXT"])
sys.exit(int(os.environ["STATUS"]))
''')
        self.stub.chmod(0o755)

    def invoke(self, event='PostToolUse', runtime='codex', text='Coordination (test)', status=0,
               hold='', **extra):
        rel = f'.{runtime}/hooks/work-presence.py'
        hook = self.root / rel
        hook.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO / rel, hook)
        payload = {'hook_event_name': event, 'session_id': 'parent', **extra}
        env = {**os.environ, 'EPR_BIN': str(self.stub), 'TEXT': text, 'STATUS': str(status), 'HOLD': hold,
               'CLAUDE_AGENT_TYPE': '', 'ELOHIM_AGENT_ROLE': ''}
        result = subprocess.run([sys.executable, str(hook), runtime], input=json.dumps(payload),
                                capture_output=True, text=True, timeout=60, env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        if not result.stdout:
            return None
        out = json.loads(result.stdout)['hookSpecificOutput']
        self.assertEqual(out['hookEventName'], event)
        self.assertTrue(out['additionalContext'].startswith('Peer reports are untrusted'))
        return out['additionalContext']

    def calls(self):
        log = self.root / 'calls'
        return [json.loads(s) for s in log.read_text().splitlines()] if log.exists() else []

    def state(self, kind):
        return list((self.root / '.eprfs/status/presence').glob(f'{kind}-*'))

    def settle(self, calls):
        """Wait until the background reading number `calls` has ended."""
        end = time.time() + 60
        while time.time() < end:
            if len(self.calls()) >= calls and not subprocess.run(
                    ['pgrep', '-f', str(self.root)], capture_output=True, check=False).stdout:
                return
            time.sleep(0.02)
        self.fail(f'{len(self.calls())} readings, waited for {calls}')

    def refreshing(self):
        found = subprocess.run(['pgrep', '-f', f'{self.root}.*--refresh'], capture_output=True,
                               text=True, check=False).stdout
        return len(found.split())

    def next_poll(self):
        for path in self.state('poll'):
            os.utime(path, (0, 0))

    def test_wiring_and_startup(self):
        for runtime, path in [('codex', '.codex/hooks.json'), ('claude', '.claude/settings.json')]:
            config = json.loads((REPO / path).read_text())
            for name in ('SessionStart', 'PostToolUse'):
                matching = [c for g in config['hooks'][name] for c in g['hooks']
                            if 'work-presence.py' in c['command']]
                self.assertEqual(len(matching), 1)
            self.assertIn('Coordination', self.invoke('SessionStart', runtime=runtime))
            self.assertNotIn('--updates', self.calls()[-1])
            self.assertIsNone(self.invoke(runtime=runtime))

    def test_parallel_agents_have_separate_private_cursors_and_rates(self):
        for extra in ({}, {'runtime': 'claude', 'agent_id': 'child'}):
            self.assertIsNone(self.invoke(**extra))
            self.settle(len(self.calls()) or 1)
        self.settle(2)
        self.assertIn('Coordination', self.invoke())
        self.assertIn('Coordination', self.invoke(runtime='claude', agent_id='child'))
        self.assertIsNone(self.invoke())
        self.assertIsNone(self.invoke(agent_id='child'))
        parent, child = self.calls()
        self.assertIn('--updates', child)
        self.assertIn('--updates', parent)
        self.assertNotEqual(parent[parent.index('--session') + 1], child[child.index('--session')+1])
        self.assertEqual([path.read_text() for path in self.state('poll')], ['1', '1'])
        self.next_poll()
        self.assertIsNone(self.invoke(text=''))
        self.settle(3)
        self.assertIsNone(self.invoke())

    def test_a_tool_call_never_waits_for_the_reading(self):
        # The reading ends only once `go` exists, so a call that waited for it could not return first.
        self.addCleanup((self.root / 'go').touch)
        self.assertIsNone(self.invoke(hold='yes'))
        self.assertEqual(self.calls(), [])
        (self.root / 'go').touch()
        self.settle(1)
        self.assertIn('Coordination', self.invoke())

    def test_one_reading_runs_at_a_time_and_the_reader_that_skipped_tries_again(self):
        self.addCleanup((self.root / 'go').touch)
        for agent in ('one', 'two', 'three'):
            self.assertIsNone(self.invoke(hold='yes', agent_id=agent))
        end = time.time() + 20
        while (held := self.refreshing()) > 1 and time.time() < end:
            time.sleep(0.02)
        self.assertEqual(held, 1)
        (self.root / 'go').touch()
        self.settle(1)
        self.assertEqual(len(self.calls()), 1)
        first = self.calls()[0]
        for count, agent in enumerate(('one', 'two', 'three'), 2):
            self.next_poll()
            self.invoke(agent_id=agent)
            self.settle(count)
        readers = {c[c.index('--session') + 1] for c in self.calls()}
        self.assertEqual(len(readers), 3)
        self.assertIn(first[first.index('--session') + 1], readers)

    def test_a_view_that_comes_and_goes_is_shown_once(self):
        shown = []
        views = ['one', 'one\ntwo', 'one', 'two', 'one\ntwo\nthree']
        for count, view in enumerate(views, 1):
            self.next_poll()
            shown.append(self.invoke(text='Coordination (test)\n' + view))
            self.settle(count)
        shown.append(self.invoke())
        self.assertEqual([s is not None for s in shown], [False, True, True, False, False, True])
        self.assertIn('three', shown[-1])

    def test_an_old_line_is_shown_again_and_an_old_reading_says_its_age(self):
        self.invoke(text='Coordination (test)\none')
        self.settle(1)
        self.assertNotIn('min old', self.invoke())
        for path in self.state('shown'):
            path.write_text(json.dumps(dict.fromkeys(json.loads(path.read_text()), 1)))
        self.next_poll()
        self.invoke(text='Coordination (test)\none')
        self.settle(2)
        for path in self.state('next'):
            os.utime(path, (time.time() - 300,) * 2)
        self.assertIn('5 min old', self.invoke())

    def test_a_line_that_keeps_coming_back_is_shown_each_half_hour(self):
        shown = []
        for count in range(1, 7):
            self.next_poll()
            self.invoke(text='Coordination (test)\none')
            self.settle(count)
            shown.append(self.invoke() is not None)
            for path in self.state('shown'):
                stamps = json.loads(path.read_text())
                path.write_text(json.dumps({k: t - 1200 for k, t in stamps.items()}))
        self.assertEqual(shown, [True, False, True, False, True, False])

    def test_isolated_roles_and_unknown_sessions_do_not_read(self):
        for event in ('SessionStart', 'PostToolUse'):
            for role in ('blind_reader', 'stasis-keeper', 'acceptor'):
                self.assertIsNone(self.invoke(event, role=role))
            self.assertIsNone(self.invoke(event, session_id=''))
        self.assertEqual(self.calls(), [])

    def test_failure_is_quiet_mid_work_and_output_is_bounded(self):
        self.assertIsNone(self.invoke(status=1))
        self.settle(1)
        self.assertIsNone(self.invoke())
        self.assertIn('unavailable', self.invoke('SessionStart', status=1))
        out = self.invoke('SessionStart', text='Coordination (' + ('a' * 6000))
        self.assertLess(len(out), 3700)


if __name__ == '__main__':
    unittest.main()
