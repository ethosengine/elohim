import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import pack_trial as trial


class Trial(unittest.TestCase):
    def test_cross_store(self):
        with tempfile.TemporaryDirectory() as tmp:
            peer, sender = Path(tmp) / 'peer', Path(tmp) / 'sender'
            with patch.object(trial, 'say'):
                trial.advertise(peer)
            head = json.loads((peer / 'challenge').read_text())
            ad = dict(from_device=trial.DEVICE, session=trial.PEER, to=trial.AUTHOR, cid='ad', text=head)
            nonce = head.split()[1]
            with self.assertRaises(ValueError):
                trial.offer(sender, nonce, [ad, ad])
            messages = trial.offer(sender, nonce, [ad])
            notes = [dict(from_device=trial.SENDER, session=trial.AUTHOR, to=trial.PEER,
                          cid=str(i), text=text) for i, text in enumerate(messages)]
            self.assertGreater(len(notes), 2)
            for field in ('from_device', 'session', 'to', 'cid', 'text'):
                with self.assertRaises(ValueError):
                    trial.receive(peer, [*notes[:-1], dict(notes[-1], **{field: ''})])
            for broken in [notes[1:], notes[:-1], notes + notes[:1], notes + notes[-1:],
                           [dict(notes[0], text=messages[0][:-4] + 'AAAA'), *notes[1:]]]:
                with self.assertRaises(ValueError):
                    trial.receive(peer, broken)
            with patch('time.time', return_value=int(head.split()[-1])):
                with self.assertRaises(ValueError):
                    trial.receive(peer, notes)
            self.assertFalse((peer / 'accepted').exists())
            result = trial.receive(peer, notes[::-1])
            self.assertIn(trial.digest((sender / 'source.pack').read_bytes()), result)
            with self.assertRaisesRegex(ValueError, 'replay'):
                trial.receive(peer, notes)
            tips = messages[-1].split()[3:7]
            for ref in ['refs/heads/dev', 'refs/heads/fixture-11']:
                with self.assertRaises(ValueError):
                    trial.guard(peer, [f'{tips[0]} {tips[1]} {ref}'])


if __name__ == '__main__':
    unittest.main()
