"""local-hooks: a workspace's own hook sets go to its untracked settings.local.json, never the shared file."""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TOOL = REPO / 'genesis/agentic/bin/local-hooks'
DECL = REPO / 'genesis/agentic/bin/local-hooks.json'


def run(root, *args, env_sets=None):
    env = {k: v for k, v in os.environ.items() if k not in ('ELOHIM_LOCAL_HOOKS', 'CLAUDE_PROJECT_DIR')}
    if env_sets is not None:
        env['ELOHIM_LOCAL_HOOKS'] = env_sets
    return subprocess.run([sys.executable, str(TOOL), *args, '--root', str(root)], env=env,
                          capture_output=True, text=True, timeout=30)


def commands(settings):
    return [h['command'] for gs in settings.get('hooks', {}).values() for g in gs for h in g['hooks']]


class LocalHooksTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / '.claude').mkdir()
        self.local = self.root / '.claude/settings.local.json'

    def read(self):
        return json.loads(self.local.read_text())

    def test_env_set_installs_once_and_keeps_foreign_entries(self):
        self.local.write_text(json.dumps({'permissions': {'allow': ['Bash(ls)']},
                                          'hooks': {'Stop': [{'hooks': [{'type': 'command', 'command': 'mine'}]}]}}))
        for _ in range(2):
            self.assertEqual(run(self.root, 'install', env_sets='che-guards').returncode, 0)
        s = self.read()
        self.assertEqual(s['permissions'], {'allow': ['Bash(ls)']})
        cmds = commands(s)
        self.assertIn('mine', cmds)
        self.assertEqual(sum('ram-guard.py" --event session' in c for c in cmds), 1)
        self.assertEqual(s['hooks']['PreToolUse'][0]['matcher'], 'Bash')

    def test_unset_removes_only_owned_entries(self):
        run(self.root, 'install', 'che-guards')
        s = self.read()
        s['hooks']['Stop'] = [{'hooks': [{'type': 'command', 'command': 'mine'}]}]
        self.local.write_text(json.dumps(s))
        self.assertEqual(run(self.root, 'install', env_sets='').returncode, 0)
        self.assertEqual(commands(self.read()), ['mine'])

    def test_nothing_requested_writes_nothing(self):
        self.local.parent.rmdir()
        self.assertEqual(run(self.root, 'install', env_sets='').returncode, 0)
        self.assertFalse(self.local.exists())

    def test_unknown_set_refuses(self):
        r = run(self.root, 'install', 'nope')
        self.assertEqual(r.returncode, 2)
        self.assertIn('unknown set(s) nope', r.stderr)
        self.assertFalse(self.local.exists())

    def test_shared_settings_never_name_a_local_set_hook(self):
        shared = (REPO / '.claude/settings.json').read_text()
        for entries in json.loads(DECL.read_text())['sets'].values():
            for group in entries['hooks'].values():
                for hook in group:
                    self.assertNotIn(hook['command'], shared)


if __name__ == '__main__':
    unittest.main()
