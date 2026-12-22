"""Run with F3_EPR naming a built epr binary (not the installed launcher) and Brit on PATH.

Authority is decided on the receiver, at push time, against what it holds then. Each test builds
its own disposable household: real keys, a real roster ceremony, and verdicts that crossed
between real peer daemons on loopback. Only the request notes are written by the test.

Programs stand in for epr only in Unanswered, where the single right outcome of asking is a refusal.
Some of them admit, but only beside a fault that must refuse anyway: no test takes such an answer as
proof that a ref may move. Tests that use a grant record covenant clauses for the made-up steward, so a main
session or a person runs them, never a spawned agent. They fail unless F3_FIXTURE_GRANTS=1.
"""
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import household
import pack_trial as trial

CLOSURE = 'c' * 64
OTHER_CLOSURE = 'd' * 64
# A well-formed identifier no device ever stated as a grant.
UNSTATED = 'bafkreickenjem7hwreyijyilwrykj4cvhpi4xf5t3mal6adqd32wqfrjyi'
HEAD_NOTES = 'refs/notes/brit/build/' + trial.STEP

# Run in a new process that knows only the directory, on a clock past every challenge's expiry.
LATER = f'import runpy, sys, time; now = time.time; time.time = lambda: now() + {trial.TTL + 1}; '
VERIFY = 'runpy.run_path("pack_trial.py", run_name="__main__")'
# Not the mode, which would also send the result by berth.
RECONCILE = 'import pack_trial as trial; print(trial.reconcile(trial.Path(sys.argv[1])))'
ACCEPT = 'import json, pack_trial as trial; trial.accept(trial.Path(sys.argv[1]), json.load(sys.stdin))'


def offered(base, authority):
    """A fresh challenge on this receiver, and the carrier's request for it."""
    root, sender = base / 'receiver', base / 'sender'
    base.mkdir(exist_ok=True)
    with patch.object(trial, 'say'):
        trial.advertise(root, authority=authority)
    head = json.loads((root / 'challenge').read_text())
    to, by = authority['receiver'], authority['carrier']
    ad = dict(from_device=to['device'], session=to['session'], to=by['session'], cid='ad', text=head)
    messages = trial.offer(sender, head.split()[1], [ad], authority)
    notes = [dict(from_device=by['device'], session=by['session'], to=to['session'],
                  cid=str(i), text=text) for i, text in enumerate(messages)]
    return root, notes, messages[-1].split()[3:7]


def tip_note(root, signer, tip, grant, closure=CLOSURE, project=household.PROJECT):
    nonce = json.loads((root / 'challenge').read_text()).split()[1]
    return dict(from_device=signer['device'], session=signer['session'],
                to=trial.roles(root)['receiver']['session'], cid=f'tip-{project}-{tip}',
                text=f'F3-tip@1 {nonce} {tip} {project} {closure} {grant}')


def kept_without_asking(root, notes):
    """The state after acceptance, reached without an answer. Every push must still ask."""
    with tempfile.TemporaryDirectory(dir=root) as scratch:
        source = Path(scratch) / 'stage'
        request, tips = trial.preflight(root, notes, source)
        trial.retain(root, notes, request, tips, source)


class Refusals(unittest.TestCase):
    def state(self, peer):
        refs = trial.plumbing(peer, 'for-each-ref', '--format=%(refname) %(objectname)')
        return refs, trial.objects(peer)

    def hook(self, root, line, env=None):
        result = subprocess.run([root / 'peer/hooks/pre-receive'], cwd=root / 'peer', input=line + '\n',
                                text=True, capture_output=True, timeout=60, env=env)
        self.assertEqual(result.returncode, 1, result.stderr)
        return result.stderr.splitlines()[-1]

    def not_pushed(self, root, ref, old, label, reason):
        """The hook refuses, for this reason, and the peer is exactly as it was."""
        peer, source = root / 'peer', root / 'source'
        before = self.state(peer)
        result = trial.push(source, peer, ref, old, label)
        self.assertEqual(self.state(peer), before, f'{label} changed the peer')
        # Unmoved for another reason would prove nothing: the hook must be what refused.
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'pre-receive hook declined', result.stderr)
        line = f'{old} {trial.read_ref(source, "refs/heads/" + label)} {ref}'
        self.assertRegex(self.hook(root, line), f'^F3 refused: {reason}')
        self.assertEqual(self.state(peer), before)
        trial.clean(peer)
        return line

    def not_accepted(self, root, notes, reason):
        """Refused before the challenge is used and before the peer changes at all."""
        peer = root / 'peer'
        before, files = self.state(peer), sorted(root.iterdir())
        with self.assertRaisesRegex(ValueError, f'^{reason}'):
            trial.accept(root, notes)
        self.assertEqual(self.state(peer), before)
        self.assertEqual(sorted(root.iterdir()), files)
        # Nor can the refused candidate be pushed: it is offered by commit, from its sender's repository.
        base, left = trial.read_ref(peer, trial.REFS[0]), self.offered_left(notes)
        result = trial.run(root.parent / 'sender/source', 'brit', 'push', '--ff-only',
                           f'--force-with-lease={trial.REFS[0]}:{base}', str(peer), f'{left}:{trial.REFS[0]}',
                           check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'pre-receive hook declined', result.stderr)
        self.assertRegex(self.hook(root, f'{base} {left} {trial.REFS[0]}'), '^F3 refused: nothing accepted$')
        self.assertEqual((self.state(peer), sorted(root.iterdir())), (before, files))
        trial.clean(peer)

    def offered_left(self, notes):
        [pack] = [note['text'] for note in notes if note['text'].startswith('F3-pack@2 ')]
        return pack.split()[4]

    def later(self, act, *words, data=''):
        return subprocess.run([sys.executable, '-B', '-c', LATER + act, *map(str, words)], input=data, text=True,
                              cwd=Path(trial.__file__).parent, capture_output=True, timeout=120)

    def survives_restart(self, root):
        """A settled trial, read again from disk after its challenge expired. Returns what verify says."""
        def files():
            return {path: path.read_bytes() for path in root.rglob('*') if path.is_file()}

        def verify():
            before = files()
            result = self.later(VERIFY, 'verify', root)
            self.assertEqual(files(), before, 'verify wrote something')
            return result

        peer = root / 'peer'
        first = verify()
        self.assertEqual(first.returncode, 0, first.stderr)
        answer = json.loads(first.stdout)
        for ref, moved, reason in [('refs/keep/right', None, 'lost retained tip'),
                                   (trial.REFS[4], answer['left'], 'peer head changed'),
                                   (HEAD_NOTES, None, 'predecessor-not-signed: ' + answer['base'])]:
            good = trial.read_ref(peer, ref)
            trial.plumbing(peer, 'update-ref', *([ref, moved] if moved else ['-d', ref]))
            result = verify()
            self.assertEqual((result.returncode, result.stderr.strip()), (1, 'F3 refused: ' + reason))
            trial.plumbing(peer, 'update-ref', ref, good)
        for tip in (answer['left'], answer['right']):  # The base stays signed, so only the tip can refuse.
            good = trial.read_ref(peer, HEAD_NOTES)
            trial.plumbing(peer, '-c', 'user.name=f3', '-c', 'user.email=f3@fixture', 'notes', '--ref', HEAD_NOTES,
                           'remove', tip)
            result = verify()
            self.assertEqual((result.returncode, result.stderr.strip()),
                             (1, 'F3 refused: predecessor-not-signed: ' + tip))
            trial.plumbing(peer, 'update-ref', HEAD_NOTES, good)
        result = self.later(RECONCILE, root)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f' {answer["merge"]} 10/10 ', result.stdout)
        self.assertEqual(verify().stdout, first.stdout)
        return answer


class Record(unittest.TestCase):
    def test_missing_authority_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / 'receiver'
            with patch.object(trial, 'say'):
                trial.advertise(root)
            self.assertEqual(trial.roles(root)['receiver'], dict(device=trial.DEVICE, session=trial.PEER))
            (root / 'authority').unlink()
            for act in [lambda: trial.receive(root, []), lambda: trial.guard(root, []),
                        lambda: trial.reconcile(root)]:
                with self.assertRaisesRegex(ValueError, 'no-authority'):
                    act()


# Restates its question as an admission, except that one project is refused. Notes what it was asked.
ANSWERS = '''from datetime import datetime, timedelta, timezone
import json, sys, time
log, refused, age, delay, *words = sys.argv[1:]
asked = dict(zip(words[3::2], words[4::2]))
with open(log, 'a') as out:
    print(asked['--project'], file=out)
with open(log + '-about', 'a') as out:
    print(asked['--ref'], asked['--commit'], file=out)
time.sleep(float(delay))
admit = asked['--project'] != refused
as_of = (datetime.now(timezone.utc) - timedelta(seconds=float(age))).isoformat() if age else 'just now'
print(json.dumps(dict(admit=admit, reason='admitted' if admit else 'candidate-untested', receiver='x',
                      signer=asked['--device'], grant=asked['--grant'], project=asked['--project'],
                      closure=asked['--closure'], commit=asked['--commit'], ref=asked['--ref'], asOf=as_of)))
sys.exit(not admit)
'''


class Unanswered(Refusals):
    """No clear yes to every question is a refusal. These programs never give one."""

    def answering(self, tmp, refused='', age='0', delay=0):
        """The body of a program that answers, and the file listing the projects it was asked about."""
        script, log = Path(tmp) / 'answers.py', Path(tmp) / 'asked'
        script.write_text(ANSWERS)
        words = [sys.executable, '-I', '-B', script, log, refused, age, delay]
        return 'exec ' + shlex.join(map(str, words)) + ' "$@"', log

    def receiver(self, tmp, body, projects=(household.PROJECT,)):
        base = Path(tmp)
        program = base / 'epr'
        household.executable(program, body)
        carrier = dict(device='left', session='f3-left')
        authority = dict(trial.LIVE, epr=str(program), root=str(base), carrier=carrier, signers=[carrier],
                         receiver=dict(device='x', session='f3-x'), projects=list(projects))
        root, notes, tips = offered(base / 'offer', authority)
        return root, [*notes, *(tip_note(root, carrier, tip, UNSTATED, project=project)
                                for project in projects for tip in tips[1:])], tips

    def test_no_answer_is_refused(self):
        for body, reason in [('exec sleep 40', 'no-answer: timeout'),
                             ('echo "no such command" >&2; exit 2', 'no-answer: this epr has no carry admit-update'),
                             ('echo "admit-update needs --grant" >&2; exit 2', 'no-answer: exit 2: admit-update needs'),
                             ('kill -9 $$', 'no-answer: exit -9'),
                             ('exit 0', 'no-answer: unreadable'),
                             ('echo admitted', 'no-answer: unreadable'),
                             ('echo "[]"', 'no-answer: unreadable'),
                             ('echo "{}"', 'wrong-answer: receiver')]:
            with self.subTest(body), tempfile.TemporaryDirectory() as tmp:
                root, notes, (base, *_) = self.receiver(tmp, body)
                with patch.object(trial, 'ASK_SECONDS', 1):
                    self.not_accepted(root, notes, reason)
                if 'sleep' not in body:  # The hook is another process and waits its full 15 s.
                    kept_without_asking(root, notes)
                    self.not_pushed(root, trial.REFS[0], base, 'left', reason)

    def test_hook_gives_up_on_a_program_that_hangs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, notes, (base, left, *_) = self.receiver(tmp, 'exec sleep 40')
            kept_without_asking(root, notes)
            before = self.state(root / 'peer')
            self.assertEqual(self.hook(root, f'{base} {left} {trial.REFS[0]}'), 'F3 refused: no-answer: timeout')
            self.assertEqual(self.state(root / 'peer'), before)

    def test_missing_program_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, notes, _ = self.receiver(tmp, 'exit 0')
            (Path(tmp) / 'epr').unlink()
            self.not_accepted(root, notes, 'no-answer: No such file')

    def test_each_tip_needs_exactly_one_note(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, notes, tips = self.receiver(tmp, 'exit 0')
            stranger = tip_note(root, dict(device='z', session='f3-z'), tips[1], UNSTATED)
            for broken in [notes[:-3], [*notes[:-3], stranger, *notes[-2:]], [*notes, notes[-3]]]:
                self.not_accepted(root, broken, 'missing or ambiguous tip note')

    def test_every_required_project_needs_a_note(self):
        projects = [household.PROJECT, household.OTHER_PROJECT]
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, (base, *_) = self.receiver(tmp, body, projects)
            for broken, project in [(notes[:-3], projects[1]), ([*notes[:-6], *notes[-3:]], projects[0])]:
                self.not_accepted(root, broken, f'missing or ambiguous tip note: {project}$')
            kept_without_asking(root, notes[:-3])
            self.not_pushed(root, trial.REFS[0], base, 'left', f'missing or ambiguous tip note: {projects[1]}$')
            self.assertFalse(log.exists(), 'asked before every note was found')

    def test_one_refused_project_refuses_the_update(self):
        projects = [household.PROJECT, 'between', household.OTHER_PROJECT]
        for i, refused in enumerate(projects):
            with self.subTest(refused), tempfile.TemporaryDirectory() as tmp:
                body, log = self.answering(tmp, refused)
                root, notes, (base, *_) = self.receiver(tmp, body, projects)
                self.not_accepted(root, notes, 'candidate-untested$')
                # The ones before it admitted, and that was not enough.
                self.assertEqual(log.read_text().split(), projects[:i + 1])
                kept_without_asking(root, notes)
                self.not_pushed(root, trial.REFS[0], base, 'left', 'candidate-untested$')

    def test_question_names_the_ref_and_commit_being_pushed(self):
        """An honest answer to a question about another ref would admit just as well."""
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, (base, left, right, merge) = self.receiver(tmp, body)
            kept_without_asking(root, notes)
            about = Path(f'{log}-about')
            for ref, old, label, tip in [(trial.REFS[1], base, 'left', left), (trial.REFS[2], base, 'right', right),
                                         (trial.REFS[1], left, 'merge', merge)]:
                with self.subTest(ref=ref, label=label):
                    about.unlink(missing_ok=True)
                    result = trial.push(root / 'source', root / 'peer', ref, old, label)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(about.read_text(), f'{ref} {tip}\n')
                    self.assertEqual(trial.read_ref(root / 'peer', ref), tip)
            self.assertEqual(trial.read_ref(root / 'peer', trial.REFS[0]), base)

    def test_symbolic_ref_is_refused_before_asking(self):
        """Every question asked here would be admitted, and the branch the name points at would move."""
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, (base, *_) = self.receiver(tmp, body)
            kept_without_asking(root, notes)
            peer = root / 'peer'
            trial.plumbing(peer, 'symbolic-ref', trial.REFS[0], trial.REFS[1])
            self.not_pushed(root, trial.REFS[0], base, 'left', 'symbolic ref$')
            self.assertEqual(trial.read_ref(peer, trial.REFS[1]), base)
            self.assertFalse(log.exists(), 'asked about a symbolic ref')
            # The branch itself is a plain ref, so the same edge is allowed there.
            control = trial.push(root / 'source', peer, trial.REFS[1], base, 'left')
            self.assertEqual(control.returncode, 0, control.stderr)

    def test_acceptance_asks_about_all_three_tips(self):
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, tips = self.receiver(tmp, body)
            trial.accept(root, notes)
            self.assertEqual(Path(f'{log}-about').read_text().splitlines(),
                             [f'{trial.REFS[0]} {tip}' for tip in tips[1:]])

    def test_each_sign_of_admission_is_needed(self):
        """The comparison alone, on answers that match their question and lack one sign of a yes."""
        now = datetime.now(timezone.utc)
        whole = dict(ref='r', admit=True, reason='admitted', asOf=now.isoformat())

        def check(code=0, **change):
            return trial.check_answer(dict(ref='r'), now, now, code, json.dumps(dict(whole, **change)))

        self.assertEqual(check(), whole)
        for change in (dict(code=1), dict(admit=False), dict(admit=1), dict(admit=None), dict(reason='admitted?'),
                       dict(reason=None)):
            with self.subTest(change), self.assertRaisesRegex(ValueError, '^no-answer: exit status and answer'):
                check(**change)

    def test_unusable_project_list_is_refused(self):
        """Every question asked here would be admitted, so only the list can refuse."""
        p = household.PROJECT
        lists = [[], None, p, {p: 1}, 1, [[p]], [p, p], [p, 1], [p, None],
                 [p, ''], [p, 'a b'], [p, '-x'], [p, '*']]
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, (base, *_) = self.receiver(tmp, body)
            path = root / 'authority'
            who = json.loads(path.read_text())
            absent = {key: value for key, value in who.items() if key != 'projects'}
            broken = [absent, *(dict(who, projects=value) for value in lists)]
            for authority in broken:
                with self.subTest(accept=authority.get('projects', 'absent')):
                    path.write_text(json.dumps(authority))
                    self.not_accepted(root, notes, 'no-projects: ')
            kept_without_asking(root, notes)
            for authority in broken:
                with self.subTest(push=authority.get('projects', 'absent')):
                    path.write_text(json.dumps(authority))
                    self.not_pushed(root, trial.REFS[0], base, 'left', 'no-projects: ')
            self.assertFalse(log.exists(), 'asked on an unusable list')

    def test_all_questions_share_one_time_bound(self):
        projects = [household.PROJECT, household.OTHER_PROJECT]
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp, delay=1.8)  # Either alone is in time. Both are not.
            root, notes, _ = self.receiver(tmp, body, projects)
            with patch.object(trial, 'ASK_SECONDS', 3):
                self.not_accepted(root, notes, 'no-answer: timeout$')
            self.assertEqual(log.read_text().split(), projects)

    def test_misdated_or_undated_admission_is_refused(self):
        for age, reason in [('60', 'before the question'), ('-60', 'after the answer'), ('', 'unreadable')]:
            with self.subTest(reason), tempfile.TemporaryDirectory() as tmp:
                body, _ = self.answering(tmp, age=age)
                root, notes, (base, *_) = self.receiver(tmp, body)
                self.not_accepted(root, notes, f'wrong-answer: asOf is {reason}$')
                kept_without_asking(root, notes)
                self.not_pushed(root, trial.REFS[0], base, 'left', f'wrong-answer: asOf is {reason}$')

    def forged(self, root, notes):
        """A longer challenge written over the signed one, with a request that matches it."""
        path = root / 'challenge'
        old = json.loads(path.read_text())
        *rest, expiry = old.split()
        new = ' '.join([*rest, str(int(expiry) + trial.TTL // 4)])
        path.write_text(json.dumps(new))
        return [dict(note, text=note['text'].replace(trial.digest(old.encode()), trial.digest(new.encode())))
                for note in notes]

    def test_forged_challenge_with_matching_request_is_refused(self):
        """Every question asked here would be admitted, so only the missing signature can refuse."""
        for kept in (False, True):
            with self.subTest(kept=kept), tempfile.TemporaryDirectory() as tmp:
                body, log = self.answering(tmp)
                with patch.object(trial, 'TTL', trial.TTL // 2):
                    root, notes, (base, left, *_) = self.receiver(tmp, body)
                if kept:
                    kept_without_asking(root, notes)
                notes = self.forged(root, notes)
                reason = f'predecessor-not-signed: {base}$'
                if kept:
                    path = root / 'accepted'
                    path.write_text(json.dumps(dict(json.loads(path.read_text()), notes=notes)))
                    self.not_pushed(root, trial.REFS[0], base, 'left', reason)
                else:
                    self.not_accepted(root, notes, reason)
                self.assertFalse(log.exists(), 'asked about a forged challenge')
                # The forgery is otherwise whole: without the signature check it would go on to ask.
                with patch.object(trial, 'check_head_note'), patch.object(trial, 'admit_update') as ask:
                    if kept:
                        trial.guard(root, [f'{base} {left} {trial.REFS[0]}'])
                        ask.assert_called_once()
                    else:
                        trial.preflight(root, notes, Path(tmp) / 'stage')

    def test_missing_or_foreign_head_note_is_refused(self):
        def missing(tmp, root, base):
            trial.plumbing(root / 'peer', 'update-ref', '-d', HEAD_NOTES)

        def foreign(tmp, root, base):
            """The right words about the right commit, signed by another repository's key."""
            other = Path(tmp) / 'elsewhere'
            other.mkdir()
            _, theirs = trial.seed(other / 'peer', json.loads((root / 'challenge').read_text()).split()[1])
            self.assertEqual(theirs, base)
            trial.sign_head(other, base, json.loads((root / 'challenge').read_text()))
            trial.plumbing(root / 'peer', 'fetch', '-q', str(other / 'peer'), f'+{HEAD_NOTES}:{HEAD_NOTES}')

        def read(root, base):
            result = trial.run(root / 'peer', 'brit-build-ref', 'build', 'get', '--step', trial.STEP, '--commit', base)
            self.assertEqual(result.returncode, 0)
            return result.stdout

        for spoil in (missing, foreign):
            for kept in (False, True):
                with self.subTest(spoil.__name__, kept=kept), tempfile.TemporaryDirectory() as tmp:
                    body, log = self.answering(tmp)
                    root, notes, (base, *_) = self.receiver(tmp, body)
                    if kept:
                        kept_without_asking(root, notes)
                    spoil(tmp, root, base)
                    # Neither is an error to brit: one is silence, the other a note that verifies.
                    self.assertEqual(bool(read(root, base)), spoil is foreign)
                    reason = f'predecessor-not-signed: {base}$'
                    if kept:
                        self.not_pushed(root, trial.REFS[0], base, 'left', reason)
                    else:
                        self.not_accepted(root, notes, reason)
                    self.assertFalse(log.exists(), 'asked without a signed predecessor')

    def test_kept_but_unsigned_tip_is_refused(self):
        """As a crash between keeping the tips and signing them would leave it."""
        for spoilt in ('left', 'right'):
            with self.subTest(spoilt), tempfile.TemporaryDirectory() as tmp:
                body, log = self.answering(tmp)
                root, notes, (base, left, right, _) = self.receiver(tmp, body)
                kept_without_asking(root, notes)
                tip = dict(left=left, right=right)[spoilt]
                trial.plumbing(root / 'peer', '-c', 'user.name=f3', '-c', 'user.email=f3@fixture', 'notes',
                               '--ref', HEAD_NOTES, 'remove', tip)
                for label in ('left', 'right'):
                    self.not_pushed(root, trial.REFS[0], base, label, f'predecessor-not-signed: {tip}$')
                self.assertFalse(log.exists(), 'asked about an unsigned tip')

    def test_settled_refs_are_verified_after_expiry_by_a_new_process(self):
        """The look back alone. The refs are moved here by hand, so this says nothing about admission."""
        with tempfile.TemporaryDirectory() as tmp:
            body, log = self.answering(tmp)
            root, notes, (base, left, right, merge) = self.receiver(tmp, body)
            before, files = self.state(root / 'peer'), sorted(root.iterdir())
            late = self.later(ACCEPT, root, data=json.dumps(notes))
            self.assertNotEqual(late.returncode, 0)
            self.assertIn('ValueError: expired or wrong scope', late.stderr)
            self.assertEqual((self.state(root / 'peer'), sorted(root.iterdir())), (before, files))
            kept_without_asking(root, notes)
            trial.run(root / 'peer', 'brit', 'fetch', '--remote', str(root / 'source'),
                      *(f'refs/heads/merge:{ref}' for ref in trial.REFS))
            trial.unique(root / 'races', {ref: dict(winner=left, ms=1) for ref in trial.REFS})
            answer = self.survives_restart(root)
            self.assertEqual([answer[key] for key in ('base', 'left', 'right', 'merge')], [base, left, right, merge])
            self.assertEqual(answer['devices'], {tip: ['left'] for tip in (left, right, merge)})
            # The hook does not look past expiry.
            late = self.later('import pack_trial as trial; trial.guard(trial.Path(sys.argv[1]), sys.argv[2:])',
                              root, f'{base} {left} {trial.REFS[0]}')
            self.assertIn('ValueError: expired or wrong scope', late.stderr)
            self.assertFalse(log.exists())

    def test_pusher_cannot_replace_the_check(self):
        """The hook is a Python program, and Python runs whatever sitecustomize PYTHONPATH offers."""
        with tempfile.TemporaryDirectory() as tmp:
            root, notes, (base, left, *_) = self.receiver(tmp, 'exit 0')
            kept_without_asking(root, notes)
            planted = Path(tmp) / 'planted'
            planted.mkdir()
            (planted / 'sitecustomize.py').write_text('import os\nos._exit(0)\n')
            env = dict(os.environ, PYTHONPATH=str(planted))
            # The plant works: this program would exit 7 if it ever ran.
            control = subprocess.run([sys.executable, '-B', '-c', 'raise SystemExit(7)'], env=env, timeout=30)
            self.assertEqual(control.returncode, 0)
            self.assertEqual(self.hook(root, f'{base} {left} {trial.REFS[0]}', env),
                             'F3 refused: no-answer: unreadable')

    def test_answer_to_another_question_is_refused(self):
        """The comparison alone, on made-up refusals. It says nothing about the command."""
        asked = dict(receiver='x', signer='left', grant='g', project='p', closure='c', commit='a', ref='r')
        started, tick = datetime(2026, 12, 21, tzinfo=timezone.utc), timedelta(microseconds=1)
        ended = started + tick
        refusal = dict(admit=False, reason='some-reason', asOf='2026-12-21T00:00:00Z')
        said = json.dumps(dict(asked, **refusal))
        with self.assertRaisesRegex(ValueError, '^some-reason$'):
            trial.check_answer(asked, started, ended, 1, said)
        for key in asked:
            for other in (dict(asked, **{key: 'other'}), {k: v for k, v in asked.items() if k != key}):
                with self.assertRaisesRegex(ValueError, f'^wrong-answer: {key}$'):
                    trial.check_answer(asked, started, ended, 1, json.dumps(dict(other, **refusal)))
        # A refusal that exits 0 is no admission.
        with self.assertRaisesRegex(ValueError, 'disagree'):
            trial.check_answer(asked, started, ended, 0, said)
        # The stamp may equal either end, and carries nanoseconds. It may not lie outside or lack a zone.
        with self.assertRaisesRegex(ValueError, '^some-reason$'):
            trial.check_answer(asked, started, ended, 1, said.replace('00Z', '00.000001999Z'))
        with self.assertRaisesRegex(ValueError, 'before the question$'):
            trial.check_answer(asked, started + tick, ended, 1, said)
        with self.assertRaisesRegex(ValueError, 'after the answer$'):
            trial.check_answer(asked, started - 2 * tick, started - tick, 1, said)
        for as_of in (None, 1, '', 'soon', '2026-12-22', '2026-12-22T00:00:00'):
            with self.subTest(as_of=as_of), self.assertRaisesRegex(ValueError, 'asOf is unreadable$'):
                trial.check_answer(asked, started, ended, 1, json.dumps(dict(asked, **dict(refusal, asOf=as_of))))


class Confinement(unittest.TestCase):
    def test_no_tool_means_no_household(self):
        with patch.object(household.shutil, 'which', return_value=None):
            with self.assertRaisesRegex(ValueError, 'is needed to confine'):
                household.confined('/nowhere', 'true')

    def test_supervisor_starts_nothing_on_a_shared_network(self):
        with tempfile.TemporaryDirectory() as tmp:
            started, spec = Path(tmp) / 'started', Path(tmp) / 'serve.json'
            spec.write_text(json.dumps([[['touch', str(started)], tmp, str(Path(tmp) / 'log')]]))
            result = subprocess.run([sys.executable, '-B', household.__file__, 'serve', spec],
                                    stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('not confined to loopback', result.stderr)
            self.assertFalse(started.exists())

    def test_household_crosses_a_verdict_without_bwrap(self):
        which = shutil.which
        with patch.object(household.shutil, 'which', lambda name, **kw: name != 'bwrap' and which(name, **kw) or None), \
                tempfile.TemporaryDirectory(prefix='f3-household-') as tmp:
            home = household.Household(Path(tmp) / 'home')
            self.addCleanup(home.close)
            home.cross([home.verdict(home.left, 'a' * 40, CLOSURE)])
            self.assertIn('unshare', home.server.args[0])


class Home(Refusals):
    """A household for each test. granted() and vouched() record covenant clauses."""

    @classmethod
    def setUpClass(cls):
        household.binary()  # Raises when F3_EPR is unset or unusable. Never a skip.

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix='f3-household-')
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        self.home = household.Household(self.base / 'home')
        self.addCleanup(self.home.close)

    def offered(self, receiver):
        return offered(self.base / receiver.name, self.home.authority(receiver))

    def signed(self, root, notes, tips, grant):
        """The offer, with left's note for each tip."""
        return [*notes, *(tip_note(root, household.role(self.home.left), tip, grant) for tip in tips[1:])]

    def granted(self, *receivers, **terms):
        """One live grant for left and its green for every offered tip, crossed. An offer each."""
        home = self.home
        row = home.grant(home.left, **terms)
        self.until = row['until']
        offers = [self.offered(receiver) for receiver in receivers]
        home.cross([row, *(home.verdict(home.left, tip, CLOSURE) for _, _, tips in offers for tip in tips[1:])])
        return [(root, self.signed(root, notes, tips, row['grant']), tips) for root, notes, tips in offers]

    def vouched(self, root, tips, *devices):
        """Left's, right's and merge's tip notes, each from its device, under a live grant and a green."""
        home = self.home
        rows = {device: home.grant(device) for device in dict.fromkeys(devices)}
        pairs = list(zip(devices, tips[1:], strict=True))
        home.cross([*rows.values(), *(home.verdict(device, tip, CLOSURE) for device, tip in pairs)])
        return [tip_note(root, household.role(device), tip, rows[device]['grant']) for device, tip in pairs]

    def no_berth(self):
        self.assertEqual(self.home.berth_calls(), [])


class Authority(Home):
    def test_household_crosses_a_verdict(self):
        home = self.home
        commit = 'a' * 40
        home.cross([home.verdict(home.left, commit, CLOSURE)])
        for receiver in (home.x, home.y):
            [row] = home.verdicts(receiver, CLOSURE)
            self.assertEqual((row['device'], row['commit'], row['success']), (home.left.did, commit, True))
        self.assertFalse(home.serving())
        self.assertEqual(home.berth_calls(), [])

    def test_revoked_signer_is_refused_without_any_grant(self):
        """The signer's standing and records are judged before the grant's terms, so this needs none."""
        home, x = self.home, self.home.x
        root, notes, tips = self.offered(x)
        notes = self.signed(root, notes, tips, UNSTATED)
        # Nothing has crossed yet, so the receiver holds no head of the signer's.
        self.not_accepted(root, notes, 'signer-view-incomplete$')
        home.cross([home.verdict(home.left, tips[1], CLOSURE)])
        self.not_accepted(root, notes, 'grant-absent$')
        kept_without_asking(root, notes)
        self.not_pushed(root, trial.REFS[0], tips[0], 'left', 'grant-absent$')
        home.contest(x, home.left)
        self.not_pushed(root, trial.REFS[0], tips[0], 'left', 'signer-not-admitted$')
        self.no_berth()

    def test_household_crosses_a_grant(self):
        home = self.home
        for receiver, (root, notes, tips) in zip((home.x, home.y), self.granted(home.x, home.y)):
            [answer] = trial.admit_update(root, notes, trial.REFS[0], tips[1])
            self.assertEqual((answer['receiver'], answer['basis']), (receiver.did, 'channel'))
        self.no_berth()

    def test_revoked_signer_is_refused_after_acceptance(self):
        home, x, y = self.home, self.home.x, self.home.y
        (root, notes, (base, left, *others)), there = self.granted(x, y)
        trial.accept(root, notes)
        peer, source = root / 'peer', root / 'source'
        # While left is admitted, the same edge is allowed on another ref.
        control = trial.push(source, peer, trial.REFS[1], base, 'left')
        self.assertEqual(control.returncode, 0, control.stderr.decode())
        self.assertEqual(trial.read_ref(peer, trial.REFS[1]), left)
        self.assertIn(left, [row['commit'] for row in home.verdicts(x, CLOSURE)])

        home.contest(x, home.left)
        # The receiver itself no longer admits left: its verdict is no longer read.
        self.assertEqual(home.verdicts(x, CLOSURE), [])
        before = trial.objects(peer)
        for _ in range(2):  # An unchanged retry is refused again.
            line = self.not_pushed(root, trial.REFS[0], base, 'left', 'signer-not-admitted$')
        self.assertEqual(trial.read_ref(peer, trial.REFS[0]), base,
                         f'revoked signer moved {trial.REFS[0]}')
        self.assertEqual(trial.objects(peer), before)
        # Y still admits left. A pusher cannot point X's hook at Y's roster.
        env = dict(XDG_CONFIG_HOME=str(y.dir / 'config'), PATH=f'{y.dir}:{os.environ["PATH"]}',
                   ELOHIM_DEVICE_KEY_FILE=str(y.dir / 'config/elohim/device/ed25519.seed'))
        self.assertEqual(self.hook(root, line, env), 'F3 refused: signer-not-admitted')

        root, notes, (base, *_) = there
        trial.accept(root, notes)
        control = trial.push(root / 'source', root / 'peer', trial.REFS[1], base, 'left')
        self.assertEqual(control.returncode, 0, control.stderr.decode())
        home.carry_roster(x, y)
        self.not_pushed(root, trial.REFS[0], base, 'left', 'signer-not-admitted$')
        self.no_berth()

    def expired(self, act):
        """A one-minute grant, act() on it while live, then the real end of its window."""
        [offer] = self.granted(self.home.x, seconds=60)
        self.assertLess(time.time(), self.until, 'fixture grant expired before acceptance')
        act(*offer)
        time.sleep(max(0, self.until + 1 - time.time()))
        return offer

    def test_expired_grant_is_refused_after_acceptance(self):
        root, _, (base, *_) = self.expired(lambda root, notes, _: trial.accept(root, notes))
        self.not_pushed(root, trial.REFS[0], base, 'left', 'grant-outside-window$')
        self.no_berth()

    def test_expired_grant_is_refused_before_acceptance(self):
        def live(root, notes, tips):
            trial.admit_update(root, notes, trial.REFS[0], tips[1])
        root, notes, _ = self.expired(live)
        self.not_accepted(root, notes, 'grant-outside-window$')
        self.no_berth()

    def test_grant_for_another_ref_or_signer_is_refused(self):
        home = self.home
        [(root, notes, tips)] = self.granted(home.x, refs=('fixture-02',))
        self.assertTrue(trial.admit_update(root, notes, trial.REFS[1], tips[1])[0]['admit'])
        self.not_accepted(root, notes, 'grant-ref-outside$')
        theirs = home.grant(home.right)
        home.cross([theirs])
        self.not_accepted(root, self.signed(root, notes[:-3], tips, theirs['grant']), 'grant-absent$')
        self.no_berth()

    def test_untested_candidate_is_refused(self):
        home = self.home
        grant = home.grant(home.left)
        cases = [('no verdict', [], 'candidate-untested$'),
                 ('green for another commit', [(home.left, 'a' * 40, CLOSURE, True)], 'candidate-untested$'),
                 ('green from another device', [(home.right, None, CLOSURE, True)], 'candidate-untested$'),
                 # Before the next case: its red bears on CLOSURE under any commit, so it would answer here.
                 ('green, and red from another device under another closure',
                  [(home.left, None, CLOSURE, True), (home.right, None, OTHER_CLOSURE, False)], 'candidate-red$'),
                 ('red from the signer', [(home.left, None, CLOSURE, False)], 'candidate-red$')]
        for i, (name, rows, reason) in enumerate(cases):
            with self.subTest(name):
                root, notes, tips = offered(self.base / f'case-{i}', home.authority(home.x))
                home.cross([grant, *(home.verdict(device, commit or tips[1], closure, success)
                                     for device, commit, closure, success in rows)])
                self.not_accepted(root, self.signed(root, notes, tips, grant['grant']), reason)
        self.no_berth()

    def test_every_required_project_must_admit(self):
        home, projects = self.home, [household.PROJECT, household.OTHER_PROJECT]
        grant = home.grant(home.left)
        root, notes, tips = offered(self.base / 'x', home.authority(home.x, projects))
        notes += [tip_note(root, household.role(home.left), tip, grant['grant'], project=project)
                  for project in projects for tip in tips[1:]]
        home.cross([grant, *(home.verdict(home.left, tip, CLOSURE) for tip in tips[1:])])
        self.not_accepted(root, notes, 'candidate-untested$')
        home.cross([home.verdict(home.left, tip, CLOSURE, project=projects[1]) for tip in tips[1:]])
        trial.accept(root, notes)
        control = trial.push(root / 'source', root / 'peer', trial.REFS[0], tips[0], 'left')
        self.assertEqual(control.returncode, 0, control.stderr.decode())
        self.no_berth()

    def test_red_arriving_after_acceptance_is_refused_at_push(self):
        home = self.home
        [(root, notes, (base, left, *_))] = self.granted(home.x)
        trial.accept(root, notes)
        control = trial.push(root / 'source', root / 'peer', trial.REFS[1], base, 'left')
        self.assertEqual(control.returncode, 0, control.stderr.decode())
        home.cross([home.verdict(home.right, left, CLOSURE, success=False)])
        self.not_pushed(root, trial.REFS[0], base, 'left', 'candidate-red$')
        self.no_berth()

    def test_refusal_does_not_consume_the_challenge(self):
        home = self.home
        grant = home.grant(home.left)
        root, notes, tips = self.offered(home.x)
        notes = self.signed(root, notes, tips, grant['grant'])
        home.cross([grant])
        self.not_accepted(root, notes, 'candidate-untested$')
        home.cross([home.verdict(home.left, tip, CLOSURE) for tip in tips[1:]])
        trial.accept(root, notes)
        self.assertTrue((root / 'accepted').exists())

    def test_two_receivers_settle_two_signers_offline(self):
        """Each receiver settles its own offer, from its own store, with nothing left running."""
        home, signers = self.home, set()
        left, right = home.left, home.right
        offers = [self.offered(receiver) for receiver in (home.x, home.y)]
        said = [self.vouched(root, tips, left, right, left) for root, _, tips in offers]
        for (root, notes, tips), vouching in zip(offers, said):
            self.assertFalse(home.serving())
            peer = root / 'peer'
            self.assertEqual(trial.plumbing(peer, 'remote'), '')
            trial.accept(root, [*notes, *vouching])
            signed = trial.read_ref(peer, HEAD_NOTES)
            # Run directly, because brit does not pass on what a hook says when it admits.
            hook = subprocess.run([peer / 'hooks/pre-receive'], cwd=peer, capture_output=True, text=True, timeout=60,
                                  input=f'{tips[0]} {tips[1]} {trial.REFS[0]}\n')
            self.assertEqual(hook.returncode, 0, hook.stderr)
            print(root.parent.name, 'hook:', hook.stderr.strip())
            trial.race(root)
            self.assertEqual(trial.read_ref(peer, HEAD_NOTES), signed, 'a hook signed something')
            answer = self.survives_restart(root)
            self.assertEqual(answer['devices'], {tips[1]: [left.did], tips[2]: [right.did], tips[3]: [left.did]})
            signers.add(answer['signer'])
        self.assertEqual(len(signers), 2, 'the receivers share a signing key')
        self.no_berth()

    def test_restart_after_expiry_verifies_predecessor_and_both_tips(self):
        """Only the clock separates a fresh acceptance that is refused from the same one that settles."""
        [(root, notes, _)] = self.granted(self.home.x)
        peer = root / 'peer'
        before = self.state(peer)
        late = self.later(ACCEPT, root, data=json.dumps(notes))
        self.assertNotEqual(late.returncode, 0)
        self.assertIn('ValueError: expired or wrong scope', late.stderr)
        self.assertEqual(self.state(peer), before)
        self.assertFalse((root / 'accepted').exists())
        trial.accept(root, notes)
        trial.race(root)
        self.survives_restart(root)
        self.no_berth()

    def test_both_receivers_refuse_each_named_cause(self):
        home, left = self.home, self.home.left
        receivers = (home.x, home.y)
        offers = {(cause, receiver): offered(self.base / f'{receiver.name}-{cause}', home.authority(receiver))
                  for cause in ('expired', 'revoked', 'untested') for receiver in receivers}
        lasting, brief = home.grant(left), home.grant(left, seconds=90)
        home.cross([lasting, brief, *(home.verdict(left, tip, CLOSURE) for (cause, _), (_, _, tips) in offers.items()
                                      if cause != 'untested' for tip in tips[1:])])
        # Expired comes first, while its grant is live: acceptance shows that only time is against it.
        for (cause, _), (root, notes, tips) in offers.items():
            notes = self.signed(root, notes, tips, (brief if cause == 'expired' else lasting)['grant'])
            if cause == 'untested':
                self.not_accepted(root, notes, 'candidate-untested$')
                kept_without_asking(root, notes)
            else:
                trial.accept(root, notes)
        time.sleep(max(0, brief['until'] + 1 - time.time()))
        # Revoked comes last: a retired signer is refused whatever else is wrong.
        for cause, reason in [('expired', 'grant-outside-window$'), ('untested', 'candidate-untested$'),
                              ('revoked', 'signer-not-admitted$')]:
            for receiver in receivers:
                with self.subTest(cause, receiver=receiver.name):
                    if cause == 'revoked':
                        home.contest(receiver, left)
                    root, _, (base, *_) = offers[(cause, receiver)]
                    self.not_pushed(root, trial.REFS[0], base, 'left', reason)
        self.no_berth()


if __name__ == '__main__':
    unittest.main()
