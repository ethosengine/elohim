"""Validate the folded Berth observation against the private trial, then render one request.

The device signature and admission boundary is epr peer serve. Read the local
Berth inbox directly. Never treat pasted JSON or the note text as authority.
"""
import json
from pathlib import Path
import subprocess
import sys

SESSION = '01a28c29-cd3a-7351-8fbf-7cd4668c2d44'
PEER = 'd07191f5-bd48-47fb-ba46-dd6d038ab4cd'
DEVICE = 'did:key:z6Mkm5deEA87WrC3PDDGjkZwnWhUGhwHS43UinXhy5N6bowj'
SCOPE = 'refs/heads/fixture-01..10'


def request(notes, tips):
    expected = f"F3-head@1 {SESSION} {SCOPE} {tips['base']}"
    heads = [n for n in notes if n.get('session') == PEER and n.get('from_device') == DEVICE
             and n.get('to') == SESSION and n.get('text', '').startswith('F3-head@1 ')]
    if not heads or any(n['text'] != expected or not n.get('cid') for n in heads):
        raise ValueError('missing, conflicting or unauthorized head')
    return heads[0], ' '.join(['F3-CAS@1', SESSION, SCOPE, heads[0]['cid'],
                               *(tips[k] for k in ('base', 'left', 'right', 'merge'))])


if __name__ == '__main__':
    root = Path(sys.argv[1])
    notes = json.loads(subprocess.check_output(
        ['berth', 'inbox', '--session', SESSION, '--all', '--peek', '--json']))
    tips = {k: subprocess.check_output(
        ['brit', '-C', str(root / 'sender.git'), 'rev-parse', 'refs/heads/' + k],
        text=True).strip() for k in ('base', 'left', 'right', 'merge')}
    head, body = request(notes, tips)
    with (root / 'request.json').open('x') as out:
        json.dump(dict(head=head, request=body), out, indent=2)
    print(body)
