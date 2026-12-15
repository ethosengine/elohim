"""Exercise both projected adapters with isolated reader state and a stub EPR."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


REPO = Path(__file__).resolve().parents[3]


class WorkPresenceTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.stub = self.root / 'epr'
        self.stub.write_text('''#!/usr/bin/env python3
import json, os, sys
with open("calls", "a") as f:
    print(json.dumps(sys.argv[1:]), file=f)
sys.stdout.write(os.environ["TEXT"])
sys.exit(int(os.environ["STATUS"]))
''')
        self.stub.chmod(0o755)

    def invoke(self, event='PostToolUse', runtime='codex', text='Coordination (test)', status=0,
               **extra):
        rel = f'.{runtime}/hooks/work-presence.py'
        hook = self.root / rel
        hook.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO / rel, hook)
        payload = {'hook_event_name': event, 'session_id': 'parent', **extra}
        env = {**os.environ, 'EPR_BIN': str(self.stub), 'TEXT': text, 'STATUS': str(status),
               'CLAUDE_AGENT_TYPE': '', 'ELOHIM_AGENT_ROLE': ''}
        result = subprocess.run([sys.executable, str(hook), runtime], input=json.dumps(payload),
                                capture_output=True, text=True, timeout=3, env=env)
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
        self.assertIn('Coordination', self.invoke())
        self.assertIsNone(self.invoke())
        self.assertIn('Coordination', self.invoke(runtime='claude', agent_id='child'))
        self.assertIsNone(self.invoke(agent_id='child'))
        parent, child = self.calls()
        self.assertIn('--updates', child)
        self.assertIn('--updates', parent)
        self.assertNotEqual(parent[parent.index('--session') + 1], child[child.index('--session')+1])
        markers = list((self.root / '.eprfs/status/presence').glob('poll-*'))
        self.assertEqual(len(markers), 2)
        for path in markers:
            self.assertEqual(path.read_text(), '1')
            os.utime(path, (0, 0))
        self.assertIsNone(self.invoke(text=''))
        self.assertEqual(len(self.calls()), 3)

    def test_isolated_roles_and_unknown_sessions_do_not_read(self):
        for event in ('SessionStart', 'PostToolUse'):
            for role in ('blind_reader', 'stasis-keeper', 'acceptor'):
                self.assertIsNone(self.invoke(event, role=role))
            self.assertIsNone(self.invoke(event, session_id=''))
        self.assertEqual(self.calls(), [])

    def test_failure_is_quiet_mid_work_and_output_is_bounded(self):
        self.assertIsNone(self.invoke(status=1))
        self.assertIn('unavailable', self.invoke('SessionStart', status=1))
        out = self.invoke('SessionStart', text='Coordination (' + ('a' * 6000))
        self.assertLess(len(out), 3700)


if __name__ == '__main__':
    unittest.main()
