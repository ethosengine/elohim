"""Run with F3_BIN pointing at the built pack_trial example and Brit 0.4.3 on PATH."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import pack_trial as trial
import private_pack as transport
import representative


class PrivateTrial(unittest.TestCase):
    def test_both_sizes_and_quarantine(self):
        for night in (False, True):
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp) / 'sender'
                _, base = trial.seed(repo, 'test')
                tips, pack = representative.make(repo, base, trial.plumbing, trial.run, night)
                for bad in (pack[:-1], pack + bytes(1024), pack[:12] + b'\x70' + pack[13:]):
                    with self.assertRaises(ValueError):
                        representative.validate(bad)
                trial.stage(Path(tmp) / 'receiver', 'test', tips, pack)

    def test_signed_index(self):
        nonce = 'a'*32
        tips = [str(i)*40 for i in range(4)]
        head = f'F3-head@3 {nonce} scope {tips[0]} {int(time.time())+60} ' + 'f'*64
        node, sha = 'a'*64, 'b'*64
        token = transport.binding(head, tips, 111000, sha, 'A', 'B', node)
        chunks = ['b'+ch*58 + ':b' + chr(ord(ch)+4)*58 for ch in 'bcde']

        def records(items):
            return ' '.join(['F3-records@3', nonce, *items])

        def request(items):
            return ' '.join(['F3-pack@3', nonce, token, *tips, '111000', sha, node, '2000',
                             transport.digest(records(items).encode())])

        def check(body, parts):
            return transport.authorize(head, body, records(parts), 'A', 'B', 'scope')

        valid = request(chunks)
        check(valid, chunks)
        for bad in [chunks[1:], chunks + chunks[:1], [chunks[0]]*4, ['x'*600]*4]:
            with self.assertRaises(ValueError):
                check(request(bad), bad)
        for bad in [chunks[::-1], [chunks[1], *chunks[1:]]]:
            with self.assertRaises(ValueError):
                check(valid, bad)
        for bad in [valid.replace(sha, 'e'*64), valid.replace('111000', '9999999'),
                    valid.replace(tips[1], tips[2]), valid.replace(token, sha)]:
            with self.assertRaises(ValueError):
                check(bad, chunks)
        with patch('time.time', return_value=time.time()+90), self.assertRaises(ValueError):
            check(valid, chunks)

    @unittest.skipUnless(os.getenv('F3_BIN'), 'requires the native EPRFS example')
    def test_receiver_restart(self):
        with tempfile.TemporaryDirectory() as tmp:
            root, source = Path(tmp)/'receiver', Path(tmp)/'sender'
            with patch.object(trial, 'say'):
                trial.advertise(root, True)
            head = json.loads((root/'challenge').read_text())
            ad = dict(from_device=trial.DEVICE, session=trial.PEER, to=trial.AUTHOR, cid='ad', text=head)
            server, messages = trial.private_offer(source, head.split()[1], [ad])
            try:
                notes = [dict(from_device=trial.SENDER, session=trial.AUTHOR, to=trial.PEER,
                              cid=str(i), text=text) for i, text in enumerate(messages)]
                self.assertTrue(all(len(text) <= 700 for text in messages))
                trial.fetch(root, notes, '127.0.0.1', 1)
                self.assertFalse((root/'received.pack').exists())
                for changed in [notes*2, [dict(notes[0], cid='changed'), notes[1]]]:
                    with self.assertRaises(ValueError):
                        trial.fetch(root, changed, '127.0.0.1')
                # A distinct, internally consistent replacement offer is valid in isolation.
                # Its native keys, pack and record CIDs all differ from the saved transfer.
                replacement, revised = trial.private_offer(Path(tmp)/'other-source', head.split()[1], [ad])
                try:
                    changed = [dict(n, cid='new'+n['cid'], text=text) for n,text in zip(notes,revised)]
                    with self.assertRaisesRegex(ValueError, 'transfer identity changed'):
                        trial.fetch(root, changed, '127.0.0.1')
                finally:
                    replacement.terminate()
                    replacement.wait()
                    replacement.stdout.close()
                trial.fetch(root, notes, '127.0.0.1')
            finally:
                server.terminate()
                server.wait()
                server.stdout.close()
            progress = [json.loads(line) for line in (root/'progress.jsonl').read_text().splitlines()]
            self.assertEqual(progress[1]['parts'][0]['fetched'], 0)
            self.assertGreater(progress[1]['parts'][0]['resumed'], 0)
            pack = (source/'source.pack').read_bytes()
            self.assertEqual(sum(p['fetched'] for r in progress for p in r['parts']), len(pack))
            (root/'received.pack').write_bytes(pack[:-1] + bytes([pack[-1]^1]))
            with self.assertRaises(ValueError):
                trial.receive(root, notes)
            (root/'received.pack').write_bytes(pack)
            trial.receive(root, notes)
            self.assertTrue((root/'offline').exists())
            command = [sys.executable, '-B', '-c',
                       'import pack_trial as t, sys; print(t.reconcile(t.Path(sys.argv[1])))', str(root)]
            result = subprocess.check_output(command, cwd=Path(__file__).parent, text=True)
            self.assertIn(trial.digest(pack), result)
            with self.assertRaisesRegex(ValueError, 'replay'):
                trial.receive(root, notes)
            print(json.dumps(progress), result)


if __name__ == '__main__':
    unittest.main()
