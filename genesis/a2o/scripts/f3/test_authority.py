"""Run with F3_EPR naming a built epr binary (not the installed launcher) and Brit on PATH.

Authority is decided on the receiver, at push time, against what it holds then. Each test builds
its own disposable household: real keys, a real roster ceremony, and verdicts that crossed
between real peer daemons on loopback. Only the request notes are written by the test.
"""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import household
import pack_trial as trial

CLOSURE = 'c' * 64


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


class Authority(unittest.TestCase):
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
        """A fresh challenge on this receiver, and the carrier's request for it."""
        authority = self.home.authority(receiver)
        root, sender = self.base / 'receiver', self.base / 'sender'
        with patch.object(trial, 'say'):
            trial.advertise(root, authority=authority)
        head = json.loads((root / 'challenge').read_text())
        to, by = authority['receiver'], authority['carrier']
        ad = dict(from_device=to['device'], session=to['session'], to=by['session'], cid='ad', text=head)
        messages = trial.offer(sender, head.split()[1], [ad], authority)
        notes = [dict(from_device=by['device'], session=by['session'], to=to['session'],
                      cid=str(i), text=text) for i, text in enumerate(messages)]
        return root, notes, messages[-1].split()[3:7]

    def test_household_crosses_a_verdict(self):
        home = self.home
        commit = 'a' * 40
        home.cross([home.verdict(home.left, commit, CLOSURE)])
        for receiver in (home.x, home.y):
            [row] = home.verdicts(receiver, CLOSURE)
            self.assertEqual((row['device'], row['commit'], row['success']), (home.left.did, commit, True))
        self.assertFalse(home.serving())
        self.assertEqual(home.berth_calls(), [])

    def test_revoked_signer_is_refused_after_acceptance(self):
        home, x = self.home, self.home.x
        root, notes, (base, left, _, _) = self.offered(x)
        home.cross([home.verdict(home.left, left, CLOSURE)])
        trial.accept(root, notes)
        peer, source = root / 'peer', root / 'source'
        # While left is admitted, the same edge is allowed on another ref.
        control = trial.push(source, peer, trial.REFS[1], base, 'left')
        self.assertEqual(control.returncode, 0, control.stderr.decode())
        self.assertEqual(trial.read_ref(peer, trial.REFS[1]), left)
        self.assertEqual([row['commit'] for row in home.verdicts(x, CLOSURE)], [left])

        home.contest(x, home.left)
        # The receiver itself no longer admits left: its verdict is no longer read.
        self.assertEqual(home.verdicts(x, CLOSURE), [])
        before = trial.objects(peer)
        result = trial.push(source, peer, trial.REFS[0], base, 'left')
        self.assertEqual(trial.read_ref(peer, trial.REFS[0]), base,
                         f'revoked signer moved {trial.REFS[0]}')
        # Unmoved for another reason would prove nothing: the hook must be what refused.
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b'pre-receive hook declined', result.stderr)
        self.assertEqual(trial.objects(peer), before)
        trial.clean(peer)
        self.assertEqual(home.berth_calls(), [])


if __name__ == '__main__':
    unittest.main()
