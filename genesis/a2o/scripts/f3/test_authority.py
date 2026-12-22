"""Run with F3_EPR naming a built epr binary (not the installed launcher) and Brit on PATH.

Authority is decided on the receiver, at push time, against what it holds then. Each test builds
its own disposable household: real keys, a real roster ceremony, and verdicts that crossed
between real peer daemons on loopback. Only the request notes are written by the test.

No admission is ever written by a test. Broken programs stand in for epr only in Unanswered, where
the single right outcome is a refusal. Tests that call granted() fail until Household.grant exists.
"""
import json
import os
from pathlib import Path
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


def tip_note(root, signer, tip, grant, closure=CLOSURE):
    nonce = json.loads((root / 'challenge').read_text()).split()[1]
    return dict(from_device=signer['device'], session=signer['session'],
                to=trial.roles(root)['receiver']['session'], cid='tip-' + tip,
                text=f'F3-tip@1 {nonce} {tip} {household.PROJECT} {closure} {grant}')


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
        self.assertFalse((peer / 'hooks/pre-receive').exists())
        trial.clean(peer)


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


class Unanswered(Refusals):
    """No clear yes is a refusal. These programs never answer the question."""

    def receiver(self, tmp, body):
        base = Path(tmp)
        program = base / 'epr'
        household.executable(program, body)
        carrier = dict(device='left', session='f3-left')
        authority = dict(trial.LIVE, epr=str(program), root=str(base), carrier=carrier, signers=[carrier],
                         receiver=dict(device='x', session='f3-x'))
        root, notes, tips = offered(base / 'offer', authority)
        return root, [*notes, *(tip_note(root, carrier, tip, UNSTATED) for tip in tips[1:])], tips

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

    def test_answer_to_another_question_is_refused(self):
        """The comparison alone, on made-up refusals. It says nothing about the command."""
        asked = dict(receiver='x', signer='left', grant='g', project='p', closure='c', commit='a', ref='r')
        said = json.dumps(dict(asked, admit=False, reason='some-reason'))
        with self.assertRaisesRegex(ValueError, '^some-reason$'):
            trial.check_answer(asked, 1, said)
        for key in asked:
            for other in (dict(asked, **{key: 'other'}), {k: v for k, v in asked.items() if k != key}):
                with self.assertRaisesRegex(ValueError, f'^wrong-answer: {key}$'):
                    trial.check_answer(asked, 1, json.dumps(dict(other, admit=False, reason='some-reason')))
        # A refusal that exits 0 is no admission.
        with self.assertRaisesRegex(ValueError, 'disagree'):
            trial.check_answer(asked, 0, said)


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


class Authority(Refusals):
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

    def no_berth(self):
        self.assertEqual(self.home.berth_calls(), [])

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
        """The signer is judged before the grant, so this needs none."""
        home, x = self.home, self.home.x
        root, notes, tips = self.offered(x)
        notes = self.signed(root, notes, tips, UNSTATED)
        self.not_accepted(root, notes, 'grant-absent$')
        kept_without_asking(root, notes)
        self.not_pushed(root, trial.REFS[0], tips[0], 'left', 'grant-absent$')
        home.contest(x, home.left)
        self.not_pushed(root, trial.REFS[0], tips[0], 'left', 'signer-not-admitted$')
        self.no_berth()

    def test_household_crosses_a_grant(self):
        home = self.home
        for receiver, (root, notes, tips) in zip((home.x, home.y), self.granted(home.x, home.y)):
            answer = trial.admit_update(root, notes, trial.REFS[0], tips[1])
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
        self.assertTrue(trial.admit_update(root, notes, trial.REFS[1], tips[1])['admit'])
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
                 ('red from the signer', [(home.left, None, CLOSURE, False)], 'candidate-red$'),
                 ('green, and red from another device under another closure',
                  [(home.left, None, CLOSURE, True), (home.right, None, OTHER_CLOSURE, False)], 'candidate-red$')]
        for i, (name, rows, reason) in enumerate(cases):
            with self.subTest(name):
                root, notes, tips = offered(self.base / f'case-{i}', home.authority(home.x))
                home.cross([grant, *(home.verdict(device, commit or tips[1], closure, success)
                                     for device, commit, closure, success in rows)])
                self.not_accepted(root, self.signed(root, notes, tips, grant['grant']), reason)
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


if __name__ == '__main__':
    unittest.main()
