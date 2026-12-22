"""Private fixture pre-receive. Never install on production or a shared remote.

Historical: the first trial's hook, kept with its test as a record. It checks no expiry, no signature
and no authority, so nothing new should install it. The hook in use is pack_trial.guard.

Install in an isolated bare receiver with base already at each fixture ref
and refs/keep/{left,right} pinned. The private hook launcher supplies the
absolute Berth checkout and the receiver's locally verified request CID.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import sys

from request import PEER, SESSION, SCOPE

SENDER = 'did:key:z6MkgHjuD5WZ3JFJFv51NZwN61LYaDowFfm3REjiqSuYxMbu'
HEAD = 'bafyreifx5mznin5hfhptbezcsurdr36naexkbirzwcaamtqbn3rdu6nwum'
BASE = '435e63d81489a38c6caf9b924b45d756b1b814f2'
LEFT = 'bd96b60fedd73bc010b439246d9aaa11a0d082bf'
RIGHT = 'a42e0a8d7ade3c1677802a271881ab21b0292c34'
MERGE = '279336b15f89c79b2e4e02adc0feaa38e046709a'
BODY = ' '.join(['F3-CAS@1', SESSION, SCOPE, HEAD, BASE, LEFT, RIGHT, MERGE])


def authorize(notes, receipt, lines, retained):
    # Peer folding verified the signed channel. A CID in the request text
    # alone cannot substitute for the receiver's own inbox observation.
    if not receipt or not any(n.get('cid') == receipt and n.get('session') == SESSION
                              and n.get('from_device') == SENDER and n.get('to') == PEER
                              and n.get('text') == BODY for n in notes):
        return False
    if len(lines) != 1 or retained != (LEFT, RIGHT):
        return False
    old, new, name = lines[0].split()
    if not re.fullmatch(r'refs/heads/fixture-(0[1-9]|10)', name):
        return False
    # These exact precomputed edges are fast-forwards. receive-pack
    # compares old under the ref lock. There is no edge out of MERGE.
    return (old == BASE and new in (LEFT, RIGHT)) or (old in (LEFT, RIGHT) and new == MERGE)


if __name__ == '__main__':
    checkout, receipt = sys.argv[1:]
    if not Path(checkout).is_absolute():
        sys.exit('absolute checkout required')
    env = {k: v for k, v in os.environ.items() if not k.startswith('GIT_')}
    inbox = subprocess.check_output(['berth', 'inbox', '--session', PEER, '--all', '--peek', '--json'],
                                    cwd=checkout, env=env, timeout=15)
    kept = tuple(subprocess.check_output(['brit', '-C', os.getcwd(), 'rev-parse', 'refs/keep/' + side],
                                         env=env, text=True, timeout=10).strip()
                 for side in ('left', 'right'))
    if not authorize(json.loads(inbox), receipt, sys.stdin.read().splitlines(), kept):
        sys.exit('private settlement refused')
