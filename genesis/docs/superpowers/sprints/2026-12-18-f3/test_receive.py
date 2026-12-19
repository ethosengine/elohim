import unittest
from receive import BASE, BODY, LEFT, RIGHT, MERGE, SESSION, PEER, SENDER, authorize

note = dict(cid='local', session=SESSION, from_device=SENDER, to=PEER, text=BODY)
ref = 'refs/heads/fixture-01'


class Receive(unittest.TestCase):
    def test_edges(self):
        for old in [BASE, LEFT, RIGHT, MERGE]:
            for new in [BASE, LEFT, RIGHT, MERGE]:
                allowed = (old, new) in [(BASE, LEFT), (BASE, RIGHT), (LEFT, MERGE), (RIGHT, MERGE)]
                self.assertEqual(authorize([note], 'local', [f'{old} {new} {ref}'], (LEFT, RIGHT)), allowed)

    def test_refusals(self):
        push = f'{BASE} {LEFT} {ref}'
        for key in note:
            self.assertFalse(authorize([{**note, key: 'wrong'}], 'local', [push], (LEFT, RIGHT)))
        for lines in [[], [push, push], [push.replace(ref, 'refs/heads/dev')], [push + '1']]:
            self.assertFalse(authorize([note], 'local', lines, (LEFT, RIGHT)))
        self.assertFalse(authorize([note], 'local', [push], (LEFT, BASE)))


if __name__ == '__main__':
    unittest.main()
