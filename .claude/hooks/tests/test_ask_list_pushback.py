"""ask-list-pushback refuses, before the prompt opens, what `permissions.ask` would stop on.

Every command here is data on stdin or an argument; none is ever run.
"""
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
HOOK = ROOT / '.claude/hooks/ask-list-pushback.py'


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


hook = load('ask_list_pushback', HOOK)
ASKS = json.loads((ROOT / '.claude/settings.json').read_text())['permissions']['ask']


def example(ask):
    """One command an ask pattern is written for."""
    pattern = re.sub(r' \*$', ' x', ask[len('Bash('):-1]).replace(' * ', ' x ')
    return re.sub(r'(?<=\w)\*(?=-)', ' ', pattern).replace('*', '')


ASK_LINE = '# Ask the steward: this ref has to move in place'
BRIT_LINE = '# Brit fallback: brit has no form for this'


class Case(unittest.TestCase):
    def refused(self, command):
        reason = hook.decide(command, ASKS)
        self.assertIsNotNone(reason, command)
        return reason

    def passes(self, command):
        self.assertIsNone(hook.decide(command, ASKS), command)


class Matching(Case):
    def test_plain_forms(self):
        for command in (
            'git branch -f scratch/x abc123', 'git reset --keep abc123', 'git rebase origin/dev',
            'git -C /projects/elohim rebase dev', 'git -C /x/y rebase --onto a b c',
            'git push --force-with-lease origin x', 'git push origin +HEAD:x', 'git stash drop',
            'git worktree remove --force .worktrees/x', 'git update-ref refs/heads/x abc',
            'rm -rf ~/x', 'rm -rf .', 'rm -rf /', 'git clean -fd',
        ):
            with self.subTest(command=command):
                self.refused(command)

    def test_every_ask_pattern_catches_its_own_example(self):
        for ask in ASKS:
            with self.subTest(ask=ask):
                self.refused(example(ask))

    def test_inside_a_compound_command(self):
        for command in (
            'git fetch origin && git rebase origin/dev', 'git status; git branch -f x y; git log',
            'git fetch || git reset --keep x', 'git log | git update-ref --stdin',
            '(git rebase origin/dev)', '(cd x && rm -rf .)', '{ git rebase x; }',
            'x=$(git rebase origin/dev)', 'echo "now $(git stash drop)"', 'echo `git stash drop`',
            "bash -c 'git fetch; git rebase origin/dev'", 'bash -lc "git branch -f x y"',
            "bash -c \"bash -c 'git stash clear'\"",
            'for b in a b; do git branch -f $b x; done', 'if ! git rebase x; then echo no; fi',
            'GIT_EDITOR=true git rebase origin/dev', 'env A=b git rebase x', 'timeout 60 git rebase x',
            'git status &\ngit rebase x', 'git \\\n  rebase origin/dev', 'rm -rf . 2>/dev/null',
            'git rebase x > /tmp/log 2>&1', 'cat <(git stash drop)', 'git stash list | xargs git stash drop',
        ):
            with self.subTest(command=command):
                self.refused(command)

    def test_a_comment_with_an_apostrophe_does_not_hide_the_next_line(self):
        self.refused("# don't lose this\ngit rebase origin/dev")
        self.refused("cat > /tmp/n <<'EOF'\nit's (odd\nEOF\ngit rebase origin/dev")

    def test_timeout_with_options_or_a_variable_duration(self):
        for command in (
            'timeout -k 10 600 git branch -f a b', 'timeout --foreground 60 git reset --hard x',
            'timeout -s INT 60 rm -rf ~/x', 'timeout --signal=KILL 5 git rebase dev', 'timeout $T git rebase dev',
            'timeout --kill-after 5 --preserve-status 60 git rebase dev', 'nice -n 5 timeout -v 60 git rebase dev',
        ):
            with self.subTest(command=command):
                self.refused(command)
        self.passes('echo timeout 5 git rebase dev')

    def test_a_case_arm(self):
        for command in (
            'case $1 in a) git rebase dev;; esac', 'case $1 in\n  a) git branch -f x y ;;\nesac',
            'case $1 in (a) git rebase dev;; esac', 'case $1 in a|b) git rebase dev;; esac',
            'case $1 in a) ls;; b) A=1 git rebase dev;; esac', 'case x in a) timeout 5 git push --force;; esac',
            'for f in a; do case $f in a) git branch -D $f;; esac; done',
        ):
            with self.subTest(command=command):
                self.refused(command)
        self.passes('case $1 in a) echo git rebase dev;; esac')
        self.passes("echo ')' git rebase dev")

    def test_a_substitution_in_an_open_here_document_runs(self):
        for command in ('cat <<EOF\n$(git branch -D x)\nEOF', 'git commit -F - <<EOF\n$(git update-ref a b)\nEOF',
                        'cat <<EOF\nnow `git stash drop`\nEOF'):
            with self.subTest(command=command):
                self.refused(command)
        for command in ('cat <<EOF\n\\$(git branch -D x) git rebase y\nEOF', 'cat <<\\EOF\n$(git branch -D x)\nEOF',
                        'cat <<"EOF"\n`git branch -D x`\nEOF'):
            with self.subTest(command=command):
                self.passes(command)

    def test_other_shell_forms_do_not_hide_a_command(self):
        for command in (
            '(( n << 3 ))\ngit rebase dev', 'x=$(( 1 << 3 )); git rebase dev', 'echo $(( $(git stash drop) + 1 ))',
            '((git rebase dev); ls)', 'echo ${x//\\"/}; git rebase dev', 'echo "${x%"}"}"; git rebase dev',
            'echo "${x:-it\'s}"; git rebase dev', 'echo ${x:-$(git stash drop)}',
            'function f { git rebase dev; }', 'function f() { git rebase dev; }', 'f() { git rebase dev; }',
            'A+=1 git rebase dev', 'A[0]=1 git rebase dev', 'X=(a b) git rebase dev', 'FOO=${BAR:-x y} git rebase dev',
        ):
            with self.subTest(command=command):
                self.refused(command)

    def test_what_was_read_before_an_unreadable_part_still_counts(self):
        self.refused("git rebase dev\necho 'open")
        self.passes("echo ok\ngit rebase 'open")

    def test_ordinary_work_passes(self):
        for command in (
            '', 'ls -la', 'git status --porcelain', 'git push origin HEAD:dev', 'git branch -d feat/x',
            'git switch -c new abc', 'git switch --detach abc', 'git cherry-pick a..b',
            'git worktree remove .worktrees/x', 'git restore src/lib.rs', 'rm -rf /tmp/scratch/x',
            'rm -rf ./build', 'brit rebase origin/dev', 'git stash list', 'git reset HEAD~1',
        ):
            with self.subTest(command=command):
                self.passes(command)

    def test_text_that_is_only_data_passes(self):
        for command in (
            "cat > /tmp/note.md <<'EOF'\ngit rebase origin/dev\n$(git stash drop)\nEOF",
            'python3 - <<EOF\nx = """\ngit rebase origin/dev\n"""\nEOF',
            'git commit -m "$(cat <<\'EOF\'\nit\'s about git rebase -i :)\nEOF\n)"',
            "echo 'git rebase origin/dev'", 'echo "a;" git rebase x', "echo 'use $(git rebase x)'",
            "berth say --to x 'do not run: git branch -f x y; git rebase x'",
            "grep -rn 'git rebase' .", 'ls # then; git rebase x', "printf '%s\\n' 'a' '&& git rebase x'",
            "node -e 'const x = \"git rebase\";\ngit rebase x'",
            'arr=( git rebase )', 'command -v git rebase',
        ):
            with self.subTest(command=command):
                self.passes(command)

    def test_a_message_on_the_command_line_is_refused_with_the_file_form(self):
        for command, verb in (
            ("git commit -m 'docs: why git rebase --onto is refused'", "commit"),
            ('git commit -am "stop using git branch -f; git reset --hard"', "commit"),
            ('git commit --message="no rebase --onto here" -- a', "commit"),
            ('git commit --trailer "Note: rebase --onto" -F m', "commit"),
            ('git -C /x tag -a v1 -m "after rebase -i"', "tag"),
        ):
            with self.subTest(command=command):
                self.assertIn(f"put it in a file, 'git {verb} -F <file>'", self.refused(command))
        self.passes("git commit -F /tmp/m -- a")
        self.passes("git commit -m 'docs: an ordinary message' -- a")

    def test_what_cannot_be_read_passes(self):
        for command in ("git rebase 'open", 'git rebase "$(x', "cat <<'EOF'\ngit rebase x"):
            with self.subTest(command=command):
                self.passes(command)

    def test_other_pattern_forms(self):
        self.assertIsNotNone(hook.decide('curl http://x', ['Bash(curl:*)']))
        self.assertIsNotNone(hook.decide('curl', ['Bash(curl *)']))
        self.assertIsNone(hook.decide('curlie x', ['Bash(curl:*)']))
        self.assertIsNotNone(hook.decide('sudo ls', ['Bash(sudo *)']))
        self.assertIsNone(hook.decide('curl x', ['Edit(curl*)', 'WebFetch', 7, None]))

    def test_a_rule_for_every_command_is_left_to_the_prompt(self):
        for rule in ('Bash', 'Bash(*)', 'Bash(:*)'):
            self.assertIsNone(hook.decide('ls', [rule]))


class Advice(Case):
    def test_every_reason_is_short_and_names_its_pattern(self):
        for ask in ASKS:
            pattern = ask[len('Bash('):-1]
            reason = hook.refusal(pattern, example(ask).split())
            with self.subTest(ask=ask):
                self.assertLessEqual(len(reason), 400, reason)
                self.assertIn(pattern, reason)

    def test_no_advised_command_is_itself_on_the_list(self):
        advised = set()
        for ask in ASKS:
            pattern = ask[len('Bash('):-1]
            for extra in ([], ['-d'], ['--continue']):
                reason = hook.refusal(pattern, example(ask).split() + extra)
                advised.update(c for c in re.findall(r"'([^']+)'", reason) if c.startswith(('git', 'rm')))
        self.assertGreater(len(advised), 5)
        for command in advised:
            with self.subTest(command=command):
                self.passes(re.sub(r'<([^>]*)>', lambda m: re.sub(r'\W+', '-', m[1]), command))

    def test_by_verb(self):
        for command, wanted in (
            ('git branch -f x y', 'git branch <name>-<short id> <id>'),
            ('git checkout -B x y', 'git checkout --detach <id>'),
            ('git switch -C x y', 'git checkout --detach <id>'),
            ('git rebase origin/dev', 'cherry-pick'),
            ('git reset --hard x', 'git switch --detach <id>'),
            ('git update-ref refs/heads/x y', 'git branch <new name> <id>'),
            ('git worktree remove --force x', "'git worktree remove <path>'"),
        ):
            with self.subTest(command=command):
                self.assertIn(wanted, self.refused(command))
        for command in ('git stash drop', 'git stash clear', 'git clean -fd', 'git push --force origin x',
                        'git branch -D x', 'git branch -d -f x', 'git push origin --delete x',
                        'git update-ref -d refs/x', 'git filter-branch x', 'git rebase --continue',
                        'git reflog expire --all', 'rm -rf ~', 'git checkout .', 'git restore .'):
            with self.subTest(command=command):
                self.assertIn('note it for the steward', self.refused(command))
        self.assertIn('note it for the steward', hook.decide('curl x', ['Bash(curl *)']))

    def test_a_name_that_matches_is_said_to_be_a_name(self):
        reason = self.refused('git diff --stat lane/x-pre-rebase HEAD -- a/gate-read-input.mjs')
        self.assertIn('name', reason)
        self.assertIn('git diff', reason)
        self.assertNotIn('cherry-pick', reason)
        self.assertIn('glob', self.refused('git add docs/update-ref.md'))

    def test_a_command_that_does_it_is_never_called_a_name(self):
        for command in (
            'git --git-dir /x/.git reset --hard abc', 'git --git-dir /x/.git push --force origin a',
            'git --git-dir /x/.git branch -D a', 'git --git-dir /x/.git branch -f a b',
            'git --work-tree /x --git-dir /x/.git clean -fd', 'git --namespace n update-ref -d refs/heads/a',
            "git submodule foreach 'git reset --hard'", 'git submodule foreach git clean -fdx',
            "git submodule foreach --recursive 'git push --force'", "git rebase -x 'git reset --hard' dev",
            'git bisect run git reset --hard', "git -c alias.z='reset --hard' z",
            "git -c core.pager='git reset --hard' log",
        ):
            with self.subTest(command=command):
                reason = self.refused(command)
                self.assertNotIn('Only a name', reason)
                self.assertRegex(reason, 'steward\\. |Do not move a branch|Keep this branch')

    def test_the_advice_for_a_ref_fits_the_ref(self):
        for command, wanted in (
            ('git update-ref refs/heads/x y', "'git branch <new name> <id>'"),
            ('git update-ref refs/remotes/origin/dev y', "'git fetch <remote>'"),
            ('git update-ref refs/notes/x y', 'note it for the steward'),
            ('git symbolic-ref --short refs/remotes/origin/HEAD', "'git rev-parse --abbrev-ref <ref>'"),
            ('git symbolic-ref HEAD refs/heads/x', "'git switch <branch>'"),
            ('git symbolic-ref refs/heads/a refs/heads/b', 'note it for the steward'),
        ):
            with self.subTest(command=command):
                reason = self.refused(command)
                self.assertIn(wanted, reason)
                self.assertLessEqual(len(reason), 400)
        for command in ('git fetch origin', 'git rev-parse --abbrev-ref refs/remotes/origin/HEAD'):
            self.passes(command)


class WayThrough(Case):
    def test_the_declared_line_is_silent(self):
        for head in (ASK_LINE, f'{ASK_LINE}\n{BRIT_LINE}', f'{BRIT_LINE}\n{ASK_LINE}'):
            self.passes(f'{head}\ngit branch -f x y')

    def test_a_thin_reason_or_a_misplaced_line_is_refused(self):
        for head in ('# Ask the steward: please', '# Ask the steward:', BRIT_LINE,
                     f'# note\n{ASK_LINE}', f'{BRIT_LINE}\n# note\n{ASK_LINE}', f'ls\n{ASK_LINE}'):
            with self.subTest(head=head):
                self.refused(f'{head}\ngit branch -f x y')

    def test_the_reason_names_the_order_brit_first_accepts(self):
        brit = load('brit_first_for_order', ROOT / '.claude/hooks/brit-first.py')

        def denied(head):
            event = {'tool_name': 'Bash', 'tool_input': {'command': f'{head}\ngit branch -f x y'}}
            return (brit.evaluate(event) or {}).get('permissionDecision') == 'deny'
        with patch.object(brit, 'installed_brit_version', return_value=None):
            self.assertTrue(denied(f'{ASK_LINE}\n{BRIT_LINE}'))
            self.assertFalse(denied(f'{BRIT_LINE}\n{ASK_LINE}'))
        reason = self.refused('git branch -f x y')
        self.assertLess(reason.index('# Brit fallback: '), reason.index('# Ask the steward: '))
        self.assertNotIn('Brit', self.refused('rm -rf ~'))
        self.assertIn('Brit', self.refused('rm -rf .; git status'))
        self.assertIn('12+ characters', reason)


class Process(unittest.TestCase):
    """The hook as Claude Code runs it."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = Path(tmp.name)

    def run_hook(self, raw, **env):
        clean = {k: v for k, v in os.environ.items() if k not in ('ASK_LIST_PUSHBACK', 'CLAUDE_CONFIG_DIR')}
        result = subprocess.run([sys.executable, str(HOOK), 'claude'], input=raw, text=True, capture_output=True,
                                env={**clean, 'CLAUDE_CONFIG_DIR': str(self.tmp), **env}, timeout=20)
        self.assertEqual((result.returncode, result.stderr), (0, ''))
        return result.stdout

    def event(self, command, tool='Bash'):
        return json.dumps({'tool_name': tool, 'tool_input': {'command': command}})

    def test_a_match_is_denied_and_nothing_else_is_said(self):
        out = json.loads(self.run_hook(self.event('git fetch && git rebase origin/dev')))
        self.assertEqual(set(out), {'hookSpecificOutput'})
        self.assertEqual(set(out['hookSpecificOutput']),
                         {'hookEventName', 'permissionDecision', 'permissionDecisionReason'})
        self.assertEqual(out['hookSpecificOutput']['hookEventName'], 'PreToolUse')
        self.assertEqual(out['hookSpecificOutput']['permissionDecision'], 'deny')

    def test_silence(self):
        self.assertEqual(self.run_hook(self.event('git status')), '')
        self.assertEqual(self.run_hook(self.event('git rebase x', tool='Edit')), '')
        self.assertEqual(self.run_hook(self.event('git rebase x'), ASK_LIST_PUSHBACK='off'), '')
        for raw in ('', 'not json', '[]', '{"tool_name":"Bash"}', '{"tool_name":"Bash","tool_input":{"command":7}}'):
            self.assertEqual(self.run_hook(raw), '')

    def test_the_user_settings_are_read_and_a_broken_file_is_skipped(self):
        settings = self.tmp / 'settings.json'
        settings.write_text(json.dumps({'permissions': {'ask': ['Bash(terraform *)']}}))
        self.assertIn('terraform *', self.run_hook(self.event('terraform apply')))
        settings.write_text('{ broken')
        self.assertEqual(self.run_hook(self.event('terraform apply')), '')
        self.assertIn('deny', self.run_hook(self.event('git rebase x')))

    def test_the_list_is_read_from_the_checkout_and_its_local_file(self):
        (self.tmp / '.claude').mkdir()
        for name, rule in (('settings.json', 'Bash(aa *)'), ('settings.local.json', 'Bash(bb *)')):
            (self.tmp / '.claude' / name).write_text(json.dumps({'permissions': {'ask': [rule]}}))
        with patch.dict(os.environ, {'CLAUDE_CONFIG_DIR': str(self.tmp / 'none')}):
            self.assertEqual(hook.ask_rules(self.tmp), ['Bash(aa *)', 'Bash(bb *)'])

    def test_it_never_allows_or_asks_and_keeps_no_copy_of_the_list(self):
        source = HOOK.read_text()
        self.assertEqual(re.findall(r'"permissionDecision": *"(\w+)"', source), ['deny'])
        self.assertNotIn('updatedInput', source)
        for ask in ASKS:
            self.assertNotIn(ask[len('Bash('):-1], source)

    def test_it_is_fast(self):
        raw = self.event('git fetch origin && git rebase origin/dev')
        times = []
        for _ in range(5):
            started = time.monotonic()
            self.run_hook(raw)
            times.append(time.monotonic() - started)
        # About 100 ms is the aim; the bound leaves room for a busy device and stays far inside
        # the 2 s registration.
        self.assertLess(min(times), 0.5, times)


class Wiring(unittest.TestCase):
    def test_registered_for_bash_in_claude_only(self):
        found = [(g.get('matcher'), h['timeout']) for g in
                 json.loads((ROOT / '.claude/settings.json').read_text())['hooks']['PreToolUse']
                 for h in g['hooks'] if 'ask-list-pushback.py' in h['command']]
        self.assertEqual(found, [('Bash', 2)])
        self.assertNotIn('ask-list-pushback', (ROOT / '.codex/hooks.json').read_text())
        self.assertFalse((ROOT / '.codex/hooks/ask-list-pushback.py').exists())


if __name__ == '__main__':
    unittest.main()
