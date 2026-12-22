"""Run as test_authority says. Trial records covenant clauses, so a spawned agent never runs it."""
from itertools import product
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import pack_trial as trial
import test_authority as authority


class Trial(authority.Home):
    def test_cross_store(self):
        home = self.home
        peer, sender, who = self.base / 'peer', self.base / 'sender', home.authority(home.x)
        with patch.object(trial, 'say'):
            trial.advertise(peer, authority=who)
        head = json.loads((peer / 'challenge').read_text())
        to, by = who['receiver'], who['carrier']
        ad = dict(from_device=to['device'], session=to['session'], to=by['session'], cid='ad', text=head)
        nonce = head.split()[1]
        with self.assertRaises(ValueError):
            trial.offer(sender, nonce, [ad, ad], who)
        messages = trial.offer(sender, nonce, [ad], who)
        notes = [dict(from_device=by['device'], session=by['session'], to=to['session'],
                      cid=str(i), text=text) for i, text in enumerate(messages)]
        self.assertGreater(len(notes), 2)
        tips = messages[-1].split()[3:7]
        # Given every time, so that only the broken offer can be what is refused.
        vouching = self.vouched(peer, tips, home.left, home.left, home.left)
        for field in ('from_device', 'session', 'to', 'cid', 'text'):
            with self.assertRaises(ValueError):
                trial.receive(peer, [*notes[:-1], dict(notes[-1], **{field: ''}), *vouching])
        for broken in [notes[1:], notes[:-1], notes + notes[:1], notes + notes[-1:],
                       [dict(notes[0], text=messages[0][:-4] + 'AAAA'), *notes[1:]]]:
            with self.assertRaises(ValueError):
                trial.receive(peer, broken + vouching)
        with patch('time.time', return_value=int(head.split()[-1])):
            with self.assertRaises(ValueError):
                trial.receive(peer, notes + vouching)
        self.assertFalse((peer / 'accepted').exists())
        result = trial.receive(peer, (notes + vouching)[::-1])
        self.assertIn(trial.digest((sender / 'source.pack').read_bytes()), result)
        with self.assertRaisesRegex(ValueError, 'replay'):
            trial.receive(peer, notes + vouching)
        for ref in ['refs/heads/dev', 'refs/heads/fixture-11']:
            with self.assertRaises(ValueError):
                trial.guard(peer, [f'{tips[0]} {tips[1]} {ref}'])


class Edges(unittest.TestCase):
    def test_guard_refuses_every_other_edge(self):
        """The receiver's own check, called directly: brit's check at the sender never sees these lines."""
        with tempfile.TemporaryDirectory() as tmp:
            root, notes, tips = authority.offered(Path(tmp) / 'offer', trial.LIVE)
            authority.kept_without_asking(root, notes)
            base, left, right, merge = tips
            allowed = {(base, left), (base, right), (left, merge), (right, merge)}
            for old, new in product([*tips, '0' * 40, 'f' * 40], repeat=2):
                # An allowed edge gets as far as the project list, which is empty here.
                reason = 'no-projects: ' if (old, new) in allowed else 'private edge refused$'
                with self.subTest(old=old, new=new), self.assertRaisesRegex(ValueError, '^' + reason):
                    trial.guard(root, [f'{old} {new} {trial.REFS[0]}'])
            line = f'{base} {left} '
            for ref in ('refs/heads/dev', 'refs/heads/main', 'refs/heads/fixture-11', 'refs/keep/left', 'fixture-01'):
                with self.subTest(ref), self.assertRaisesRegex(ValueError, '^private edge refused$'):
                    trial.guard(root, [line + ref])
            for lines in ([], [line + ref for ref in trial.REFS[:2]]):
                with self.assertRaisesRegex(ValueError, '^one ref only$'):
                    trial.guard(root, lines)


if __name__ == '__main__':
    unittest.main()
