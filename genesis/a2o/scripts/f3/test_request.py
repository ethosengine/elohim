import unittest

from request import DEVICE, PEER, SCOPE, SESSION, request

tips = dict(base='a'*40, left='b'*40, right='c'*40, merge='d'*40)
head = dict(session=PEER, from_device=DEVICE, to=SESSION, cid='receipt',
            text=f"F3-head@1 {SESSION} {SCOPE} {tips['base']}")


class Request(unittest.TestCase):
    def test_repeat_is_one_request(self):
        first = request([head], tips)
        self.assertEqual(first, request([head, dict(head, cid='second')], tips))
        self.assertEqual(first[1].split(), ['F3-CAS@1', SESSION, SCOPE, 'receipt', *tips.values()])

    def test_wrong_principal_or_authority(self):
        for field in ['from_device', 'session', 'to', 'cid']:
            with self.subTest(field=field), self.assertRaises(ValueError):
                request([{**head, field: ''}], tips)

    def test_conflicting_or_wrong_scope(self):
        for old, new in [(tips['base'], tips['left']), (SESSION, PEER), (SCOPE, 'refs/heads/dev')]:
            changed = dict(head, text=head['text'].replace(old, new))
            for notes in [[changed], [head, changed]]:
                with self.subTest(old=old), self.assertRaises(ValueError):
                    request(notes, tips)


if __name__ == '__main__':
    unittest.main()
