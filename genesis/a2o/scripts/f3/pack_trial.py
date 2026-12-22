"""Disposable ThinkPad/Shem trial. Run from a Berth checkout with Brit 0.4.3.

Private v3: Shem challenge DIR, ThinkPad serve DIR NONCE, Shem fetch DIR HOST 1,
then fetch DIR HOST 0 in a new process, receive DIR and finally reconcile DIR.
verify DIR writes nothing and may be repeated, before or after reconcile and after the challenge expires.
Historical v2: advertise, send, receive. Only the admitted fold supplies incoming
messages. Protect the local directories and keep failed trials for inspection.
root/authority, written with the challenge, names who may take part and every project this receiver
requires. The live modes write LIVE, which names no project yet, so they refuse every tip.

Every tip needs one note from a listed signer for each required project:
`F3-tip@1 NONCE TIP PROJECT CLOSURE GRANT`. The note carries no authority. It says what to ask this
receiver's own epr, once before acceptance and again in the hook at each push. A ref moves only when
every project has a matching admission dated while its question was open. Nothing skips a question.
No mode sends tip notes. In a live trial each listed signer would send its own to the receiver, from its
own session, one for each required project once that project's gate has passed on that exact tip.

The receiver signs what it settles with its own repository key: the base with the challenge, before the
challenge is sent, and each kept tip with the request it answers. The hook is in place before the
challenge is sent. It checks all three signatures before it asks anything, and never signs. A trial
stopped partway refuses every later step and cannot be resumed: keep it and start another. Only verify and reconcile look past the challenge's expiry.
"""
import base64
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import zlib

from receive import SENDER
from request import DEVICE, PEER, SCOPE

import private_pack
import representative

AUTHOR = '01a293d4-5976-7681-9478-c806123bb594'
REFS = [f'refs/heads/fixture-{i:02}' for i in range(1, 11)]
LIVE = dict(epr='epr', brit='brit', path=os.environ['PATH'], root=str(Path(__file__).resolve().parents[4]),
            receiver=dict(device=DEVICE, session=PEER), carrier=dict(device=SENDER, session=AUTHOR),
            signers=[dict(device=SENDER, session=AUTHOR)], projects=[])
TTL = 7200
ASK_SECONDS = 15  # For all the questions about one ref update together.
CHUNK = 600
STEP = 'f3-head'


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def unique(path, value):
    with path.open('x') as out:
        json.dump(value, out, sort_keys=True)


def roles(root):
    path = root / 'authority'
    require(path.is_file(), 'no-authority')
    return json.loads(path.read_text())


def inbox(receiver):
    return json.loads(subprocess.check_output(
        ['berth', 'inbox', '--session', receiver, '--all', '--peek', '--json'], timeout=30))


def say(sender, receiver, body):
    require(len(body) <= 700, 'oversized note')
    subprocess.run(['berth', 'say', '--session', sender, '--to', receiver, body],
                   timeout=60, check=True)


def reply(root, body):
    who = roles(root)
    say(who['receiver']['session'], who['carrier']['session'], body)


def observations(notes, sender, target, prefix):
    return [n for n in notes if n.get('from_device') == sender['device']
            and n.get('session') == sender['session'] and n.get('to') == target['session']
            and n.get('cid') and n.get('text', '').startswith(prefix)]


def run(repo, *args, data=b'', check=True):
    env = dict(PATH=os.environ['PATH'], HOME=str(repo), GIT_CONFIG_NOSYSTEM='1',
               GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL='file', LC_ALL='C',
               GIT_AUTHOR_NAME='F3', GIT_COMMITTER_NAME='F3',
               GIT_AUTHOR_EMAIL='f3@example.invalid', GIT_COMMITTER_EMAIL='f3@example.invalid',
               GIT_AUTHOR_DATE='1700000000 +0000', GIT_COMMITTER_DATE='1700000000 +0000')
    # An installed brit is a launcher that finds its store through HOME, which is
    # the fixture here. Name the real store, or brit refuses before it runs.
    env['XDG_DATA_HOME'] = os.environ.get('XDG_DATA_HOME') or str(Path.home() / '.local/share')
    if os.environ.get('BIN_STORE'):
        env['BIN_STORE'] = os.environ['BIN_STORE']
    return subprocess.run(args, cwd=repo, input=data, capture_output=True, check=check,
                          timeout=30, env=env)


def plumbing(repo, *args, **kw):
    return run(repo, 'git', *args, **kw).stdout.decode().strip()


def sign_head(root, commit, text):
    """Sign this commit with this text, by the peer repository's own key. Never called from the hook."""
    with tempfile.NamedTemporaryFile(dir=root) as held:
        held.write(text.encode())
        held.flush()
        run(root / 'peer', 'brit-build-ref', 'build', 'put', '--step', STEP, '--commit', commit, '--epoch', '3',
            '--inputs-hash', digest(text.encode()), '--manifest-path', held.name, '--output-json', '{"f3":"head"}')


def check_head_note(root, commit, text):
    """Raise unless this repository's own key signed this commit with this text. Returns the signer."""
    refusal = f'predecessor-not-signed: {commit}'

    def read(*args):
        # brit-build-ref exits 0 when it has no note it can verify, and prints nothing.
        out = run(root / 'peer', 'brit-build-ref', *args, check=False).stdout
        require(out.strip(), refusal)
        return json.loads(out)

    note = read('build', 'get', '--step', STEP, '--commit', commit)
    signer = read('signer', '--json').get('agentId')
    signed = dict(commit=commit, epoch=3, stepName=STEP, success=True, inputsHash=digest(text.encode()),
                  agentId=signer)
    require(signer and all(note.get(key) == value for key, value in signed.items()), refusal)
    return signer


def tip_text(head, request):
    return f'{digest(head.encode())} {request["text"]}'


def seed(repo, nonce):
    repo.mkdir()
    plumbing(repo, 'init', '--bare', '-q', '--object-format=sha1')
    tree = plumbing(repo, 'mktree')
    base = plumbing(repo, 'commit-tree', tree, '-m', 'F3 base ' + nonce)
    plumbing(repo, 'update-ref', 'refs/heads/base', base)
    return tree, base


def install_hook(root):
    """From here on, every push to this peer asks guard. Nothing the pusher sets reaches it: env -i."""
    peer = root / 'peer'
    hook = peer / 'hooks/pre-receive'
    env = dict(PATH=roles(root)['path'], HOME=str(peer),
               XDG_DATA_HOME=os.environ.get('XDG_DATA_HOME') or str(Path.home() / '.local/share'))
    if os.environ.get('BIN_STORE'):
        env['BIN_STORE'] = os.environ['BIN_STORE']
    hook.parent.mkdir(exist_ok=True)
    hook.write_text('#!/bin/sh\nexec /usr/bin/env -i ' + shlex.join(
        [*(f'{key}={value}' for key, value in env.items()),
         sys.executable, '-B', str(Path(__file__).resolve()), 'guard', str(root)]) + '\n')
    hook.chmod(0o700)


def advertise(root, private=False, authority=LIVE):
    root.mkdir(mode=0o700)
    unique(root / 'authority', authority)
    nonce = secrets.token_hex(16)
    repo = root / 'peer'
    _, base = seed(repo, nonce)
    for ref in REFS:
        plumbing(repo, 'update-ref', ref, base)
    shutil.copytree(repo, root / 'offline')
    install_hook(root)  # Before any offer can exist, so no candidate finds an open door.
    body = f'F3-head@2 {nonce} {SCOPE} {base} {int(time.time()) + TTL}'
    if private:
        body = body.replace('head@2', 'head@3') + ' ' + private_pack.identity(root)
    unique(root / 'challenge', body)
    sign_head(root, base, body)
    reply(root, body)
    print(body)


def offer(root, nonce, notes, authority=LIVE):
    require(re.fullmatch('[0-9a-f]{32}', nonce), 'bad nonce')
    heads = observations(notes, authority['receiver'], authority['carrier'], f'F3-head@2 {nonce} ')
    require(len(heads) == 1, 'missing or ambiguous advertisement')
    head = heads[0]['text']
    _, _, scope, expected, expiry = head.split()
    require(scope == SCOPE and time.time() < int(expiry) <= time.time() + TTL, 'scope or expiry')
    root.mkdir(mode=0o700)
    repo = root / 'source'
    tree, base = seed(repo, nonce)
    require(expected == base, 'unexpected base')
    unique(root / 'head', heads[0])

    def commit(label, *parents):
        args = [arg for parent in parents for arg in ('-p', parent)]
        return plumbing(repo, 'commit-tree', tree, *args, '-m', label + ' ' + secrets.token_hex(32))

    left, right = commit('left', base), commit('right', base)
    merge = commit('merge', left, right)
    pack = run(repo, 'git', 'pack-objects', '--window=0', '--stdout',
               data=f'{left}\n{right}\n{merge}\n'.encode()).stdout
    require(len(pack) <= 4096, 'oversized pack')
    (root / 'source.pack').write_bytes(pack)
    encoded = base64.b64encode(pack).decode()
    parts = [encoded[i:i+CHUNK] for i in range(0, len(encoded), CHUNK)]
    body = f'F3-pack@2 {nonce} {digest(head.encode())} {base} {left} {right} {merge} {digest(pack)} {len(parts)}'
    messages = [f'F3-part@2 {nonce} {i} {part}' for i, part in enumerate(parts)] + [body]
    unique(root / 'sent', messages)
    return messages


def private_offer(root, nonce, notes, authority=LIVE):
    require(re.fullmatch('[0-9a-f]{32}', nonce), 'nonce')
    heads = observations(notes, authority['receiver'], authority['carrier'], f'F3-head@3 {nonce} ')
    require(len(heads) == 1, 'missing or ambiguous advertisement')
    head = heads[0]['text']
    _, expected, _, _ = private_pack.check_head(head, SCOPE)
    root.mkdir(mode=0o700)
    repo = root / 'source'
    _, base = seed(repo, nonce)
    require(base == expected, 'wrong base')
    unique(root / 'head', heads[0])
    tips, pack = representative.make(repo, base, plumbing, run)
    (root / 'source.pack').write_bytes(pack)
    return private_pack.serve(root, head, tips, pack, authority['carrier']['device'],
                              authority['receiver']['device'], SCOPE)


def authorize(root, head, notes, fresh=True):
    nonce = head.split()[1]
    who = roles(root)
    selected = []
    for kind in ['pack', 'records']:
        rows = observations(notes, who['carrier'], who['receiver'], f'F3-{kind}@3 {nonce} ')
        require(len(rows) == 1, 'ambiguous request')
        selected.append(rows[0])
    request, records = selected
    signed = private_pack.authorize(head, request['text'], records['text'], who['carrier']['device'],
                                    who['receiver']['device'], SCOPE, fresh)
    for name, value in [('authorization', selected), ('parts.json', signed[6])]:
        path = root / name
        if fresh and not path.exists():
            unique(path, value)
        require(json.loads(path.read_text()) == value, 'transfer identity changed')
    return request, signed


def fetch(root, notes, host, stop=0):
    require(not (root / 'accepted').exists(), 'replay')
    head = json.loads((root / 'challenge').read_text())
    _, signed = authorize(root, head, notes)
    private_pack.draw(root, signed, host, stop)


def unpack(root, head, notes, fresh=True):
    if head.startswith('F3-head@3 '):
        request, signed = authorize(root, head, notes, fresh)
        return request, signed[0], private_pack.check_bytes(root, signed)
    return decode(head, notes, roles(root), fresh)


def decode(head, notes, who, fresh=True):
    _, nonce, scope, base, expiry = head.split()
    require(scope == SCOPE and (not fresh or time.time() < int(expiry) <= time.time() + TTL),
            'expired or wrong scope')
    requests, parts = [observations(notes, who['carrier'], who['receiver'], f'F3-{kind}@2 {nonce} ')
                       for kind in ('pack', 'part')]
    require(len(requests) == 1, 'missing or ambiguous request')
    request = requests[0]
    _, _, challenge, old, left, right, merge, sha, count = request['text'].split()
    require(challenge == digest(head.encode()) and old == base, 'wrong challenge or base')
    tips = [base, left, right, merge]
    require(len(set(tips)) == 4 and all(re.fullmatch('[0-9a-f]{40}', t) for t in tips), 'bad tips')
    require(0 < len(parts) == int(count) <= 10, 'incomplete transfer')
    chunks = {}
    for note in parts:
        _, _, index, chunk = note['text'].split()
        require(len(chunk) <= CHUNK and index not in chunks, 'duplicate or oversized part')
        chunks[index] = chunk
    require(set(chunks) == set(map(str, range(len(parts)))), 'missing part')
    pack = base64.b64decode(''.join(chunks[str(i)] for i in range(len(parts))), validate=True)
    require(len(pack) <= 4096 and digest(pack) == sha, 'pack digest')
    require(pack[:12] == b'PACK\0\0\0\2\0\0\0\3', 'expected three commits')
    # The sender disables deltas. Bound expansion before handing bytes to Git.
    remaining = pack[12:-20]
    for _ in range(3):
        require(len(remaining) >= 2 and remaining[0] & 0xF0 == 0x90
                and 0 < remaining[1] < 64, 'expected small undeltified commit')
        size = (remaining[0] & 15) + (remaining[1] << 4)
        stream = zlib.decompressobj()
        body = stream.decompress(remaining[2:], size + 1)
        require(stream.eof and len(body) == size, 'invalid commit length')
        remaining = stream.unused_data
    require(not remaining, 'extra objects')
    return request, tips, pack


def objects(repo):
    return set(plumbing(repo, 'cat-file', '--batch-all-objects', '--batch-check=%(objectname)').split())


def stage(repo, nonce, tips, pack):
    tree, base = seed(repo, nonce)
    require(tips[0] == base, 'base mismatch')
    before = objects(repo)
    require(before == {base, tree}, 'unexpected initial objects')
    if len(pack) > 4096:
        representative.validate(pack)
        plumbing(repo, 'index-pack', '--stdin', '--strict', f'--max-input-size={representative.LIMIT}', data=pack)
        representative.check_graph(repo, tips, plumbing, objects)
        for label, tip in zip(('left', 'right', 'merge'), tips[1:]):
            plumbing(repo, 'update-ref', 'refs/heads/' + label, tip)
        plumbing(repo, 'fsck', '--strict')
        return
    plumbing(repo, 'index-pack', '--stdin', '--strict', '--max-input-size=4096', data=pack)
    require(objects(repo) - before == set(tips[1:]), 'wrong imported objects')
    for label, tip, parents in zip(('left', 'right', 'merge'), tips[1:], ([base], [base], tips[1:3])):
        require(plumbing(repo, 'show', '-s', '--format=%T %P', tip) == ' '.join([tree, *parents]),
                'unexpected tree or parents')
        plumbing(repo, 'update-ref', 'refs/heads/' + label, tip)
    plumbing(repo, 'fsck', '--strict')


def read_ref(repo, name):
    return run(repo, 'brit', 'rev-parse', name).stdout.decode().strip()


def plain(repo, ref):
    """Refuse a name that points at another branch: admission judges the name, and the push would move the branch."""
    found = run(repo, 'git', 'symbolic-ref', '--quiet', ref, check=False)
    require(found.returncode == 1, 'symbolic ref' if found.returncode == 0 else 'unreadable ref')


def required(who):
    """Every project that must admit. A list that names none, or is not plainly a list, refuses."""
    names = who.get('projects')
    require(isinstance(names, list) and names
            and all(isinstance(name, str) and re.fullmatch('[A-Za-z0-9][A-Za-z0-9._-]*', name) for name in names)
            and len(set(names)) == len(names), 'no-projects: root/authority must list each required project once')
    return names


def check_answer(asked, started, ended, code, out):
    """Raise unless this is an admission of exactly what was asked, judged while the question was open."""
    try:
        answer = json.loads(out)
    except ValueError:
        answer = None
    require(isinstance(answer, dict), 'no-answer: unreadable')
    for key, value in asked.items():
        require(answer.get(key) == value, f'wrong-answer: {key}')
    try:
        as_of = datetime.fromisoformat(answer.get('asOf'))
    except (TypeError, ValueError):
        as_of = None
    require(as_of and as_of.tzinfo, 'wrong-answer: asOf is unreadable')
    require(as_of >= started, 'wrong-answer: asOf is before the question')
    require(as_of <= ended, 'wrong-answer: asOf is after the answer')
    reason = str(answer.get('reason'))
    if code == 1 and answer.get('admit') is False:
        raise ValueError(reason)
    require(code == 0 and answer.get('admit') is True and reason == 'admitted',
            'no-answer: exit status and answer disagree')
    return answer


def admit_update(root, notes, ref, tip):
    """Ask this receiver's epr, once per required project, whether the tip may move the ref now.

    Every answer must admit. No clear yes is a refusal, and so is running out of the shared time.
    """
    who = roles(root)
    nonce = json.loads((root / 'challenge').read_text()).split()[1]
    questions = []
    for project in required(who):
        found = [(signer, note) for signer in who['signers'] for note in
                 observations(notes, signer, who['receiver'], f'F3-tip@1 {nonce} {tip} {project} ')]
        require(len(found) == 1, f'missing or ambiguous tip note: {project}')
        signer, note = found[0]
        fields = note['text'].split()
        require(len(fields) == 6, 'bad tip note')
        questions.append((signer, project, *fields[4:]))
    deadline = time.monotonic() + ASK_SECONDS
    return [ask(who, ref, tip, deadline, *question) for question in questions]


def ask(who, ref, tip, deadline, signer, project, closure, grant):
    """One question. Returns the admission or raises."""
    argv = [who['epr'], 'flow', 'carry', 'admit-update', '--device', signer['device'], '--grant', grant,
            '--project', project, '--closure', closure, '--commit', tip, '--ref', ref,
            '--root', who['root'], '--json']
    start, started = time.monotonic(), datetime.now(timezone.utc)
    try:
        result = subprocess.run(argv, cwd=who['root'], stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=max(0, deadline - start))
    except subprocess.TimeoutExpired:
        raise ValueError('no-answer: timeout') from None
    except OSError as error:
        raise ValueError(f'no-answer: {error.strerror}') from None
    ended = datetime.now(timezone.utc)
    print(f'F3 asked: {round((time.monotonic() - start) * 1000)} ms', file=sys.stderr)
    said = result.stderr.decode(errors='replace')
    require(result.returncode != 2 or 'admit-update' in said, 'no-answer: this epr has no carry admit-update')
    said = (said.splitlines() or [''])[0][:200]
    require(result.returncode in (0, 1), f'no-answer: exit {result.returncode}: {said}')
    asked = dict(receiver=who['receiver']['device'], signer=signer['device'], grant=grant,
                 project=project, closure=closure, commit=tip, ref=ref)
    return check_answer(asked, started, ended, result.returncode, result.stdout)


def guard(root, lines):
    roles(root)
    require((root / 'accepted').exists(), 'nothing accepted')
    state = json.loads((root / 'accepted').read_text())
    head = json.loads((root / 'challenge').read_text())
    request, tips, _ = unpack(root, head, state['notes'])
    require(request['cid'] == state['receipt'], 'request changed')
    base, left, right, merge = tips
    for name, tip in [('left', left), ('right', right)]:
        require(read_ref(root / 'peer', 'refs/keep/' + name) == tip, 'missing retained tip')
    require(len(lines) == 1, 'one ref only')
    old, new, ref = lines[0].split()
    require(ref in REFS and ((old == base and new in (left, right))
                             or (old in (left, right) and new == merge)), 'private edge refused')
    plain(root / 'peer', ref)
    check_head_note(root, base, head)
    # A crash can keep the tips and not sign them. Neither may then be moved to, nor built on.
    for tip in (left, right):
        check_head_note(root, tip, tip_text(head, request))
    admit_update(root, state['notes'], ref, new)


def push(source, dest, ref, old, label):
    return run(source, 'brit', 'push', '--ff-only', f'--force-with-lease={ref}:{old}',
               str(dest), f'refs/heads/{label}:{ref}', check=False)


def clean(repo):
    require(not list((repo / 'objects').glob('tmp_objdir-incoming-*')), 'abandoned quarantine')


def preflight(root, notes, source):
    """Check the offer and unpack it into source. Nothing else is written."""
    roles(root)
    head = json.loads((root / 'challenge').read_text())
    nonce = head.split()[1]
    # Before anything that can expire, so that an old replay is still called one.
    require(not (root / 'accepted').exists(), 'replay')
    request, tips, pack = unpack(root, head, notes)
    check_head_note(root, tips[0], head)
    require(not objects(root / 'peer').intersection(tips[1:]), 'tips already present')
    stage(source, nonce, tips, pack)
    return request, tips


def accept(root, notes):
    with tempfile.TemporaryDirectory(dir=root) as scratch:
        source = Path(scratch) / 'stage'
        request, tips = preflight(root, notes, source)
        # A refusal here leaves the challenge unused, so its cause can be put right.
        for tip in tips[1:]:
            admit_update(root, notes, REFS[0], tip)
        retain(root, notes, request, tips, source)


def retain(root, notes, request, tips, staged):
    """Consume the challenge and keep both tips. Moves no branch: each push asks."""
    who = roles(root)
    head = json.loads((root / 'challenge').read_text())
    nonce = head.split()[1]
    base = tips[0]
    peer = root / 'peer'
    before = objects(peer)
    # Freeze only the signed observations used by this request. O_EXCL
    # consumes the challenge before any receiver mutation.
    offers = tuple(f'F3-{kind} {nonce} ' for kind in ('pack@2', 'part@2', 'pack@3', 'records@3'))
    signers = [signer['device'] for signer in who['signers']]
    selected = [n for n in notes
                if (n.get('from_device') == who['carrier']['device'] and n.get('text', '').startswith(offers))
                or (n.get('from_device') in signers and n.get('text', '').startswith(f'F3-tip@1 {nonce} '))]
    unique(root / 'accepted', dict(notes=selected, receipt=request['cid'], before=sorted(before)))
    source = root / 'source'
    staged.rename(source)
    other = root / 'other'
    shutil.copytree(source, other)
    rejected = push(source, peer, REFS[0], base, 'left')
    require(b'pre-receive hook declined' in rejected.stderr or not rejected.returncode,
            f'the push failed before the hook could refuse: {rejected.stderr.decode()}')
    require(rejected.returncode and b'pre-receive hook declined' in rejected.stderr
            and objects(peer) == before and read_ref(peer, REFS[0]) == base, 'missing retention accepted')
    clean(peer)
    run(peer, 'brit', 'fetch', '--remote', str(source),
        'refs/heads/left:refs/keep/left', 'refs/heads/right:refs/keep/right')
    for tip in tips[1:3]:
        sign_head(root, tip, tip_text(head, request))


def race(root):
    head = json.loads((root / 'challenge').read_text())
    state = json.loads((root / 'accepted').read_text())
    _, (base, left, right, merge), _ = unpack(root, head, state['notes'])
    peer, source, other = root / 'peer', root / 'source', root / 'other'
    races = {}
    with ThreadPoolExecutor(2) as pool:
        for ref in REFS:
            start = time.monotonic()
            jobs = [pool.submit(push, repo, peer, ref, base, label)
                    for repo, label in [(source, 'left'), (other, 'right')]]
            results = [job.result() for job in jobs]
            elapsed = round((time.monotonic() - start) * 1000)
            require(sum(r.returncode == 0 for r in results) == 1, [r.stderr for r in results])
            winner = left if results[0].returncode == 0 else right
            loser = 'right' if winner == left else 'left'
            require(read_ref(peer, ref) == winner, 'winner mismatch')
            for old in [base, winner]:
                refusal = push(source, peer, ref, old, loser)
                require(refusal.returncode and read_ref(peer, ref) == winner, 'stale or divergent moved')
            clean(peer)
            races[ref] = dict(winner=winner, ms=elapsed)
    unique(root / 'races', races)
    plumbing(peer, 'fsck', '--strict')
    for ref in REFS:
        require(read_ref(root / 'offline', ref) == base, 'mirror moved early')
        require(push(source, peer, ref, races[ref]['winner'], 'merge').returncode == 0
                and read_ref(peer, ref) == merge, 'merge failed')
    clean(peer)


def receive(root, notes):
    accept(root, notes)
    race(root)
    if json.loads((root / 'challenge').read_text()).startswith('F3-head@3 '):
        return None
    return reconcile(root)


def settled(root):
    """Check from disk alone that the trial ended where its signed records say. Writes nothing.

    This looks back, so an expired challenge or a signer retired since does not matter.
    """
    who = roles(root)
    head = json.loads((root / 'challenge').read_text())
    state = json.loads((root / 'accepted').read_text())
    request, (base, left, right, merge), _ = unpack(root, head, state['notes'], fresh=False)
    require(request['cid'] == state['receipt'], 'request changed')
    peer = root / 'peer'
    signer = check_head_note(root, base, head)
    for label, tip in [('left', left), ('right', right)]:
        require(plumbing(peer, 'for-each-ref', '--format=%(objectname)', 'refs/keep/' + label) == tip,
                'lost retained tip')
        check_head_note(root, tip, tip_text(head, request))
    for ref in REFS:
        require(read_ref(peer, ref) == merge, 'peer head changed')
    require(plumbing(peer, 'show', '-s', '--format=%P', merge) == f'{left} {right}', 'merge lost a tip')
    plumbing(peer, 'fsck', '--strict')
    devices = {tip: sorted({device['device'] for device in who['signers'] if observations(
        state['notes'], device, who['receiver'], f'F3-tip@1 {head.split()[1]} {tip} ')})
        for tip in (left, right, merge)}
    require(all(devices.values()), 'a tip has no signer')
    return dict(base=base, left=left, right=right, merge=merge, signer=signer, devices=devices)


def reconcile(root):
    settled(root)
    head = json.loads((root / 'challenge').read_text())
    state = json.loads((root / 'accepted').read_text())
    request, tips, pack = unpack(root, head, state['notes'], fresh=False)
    nonce = head.split()[1]
    base, *_, merge = tips
    peer = root / 'peer'
    races = json.loads((root / 'races').read_text())
    require(set(races) == set(REFS), 'missing race')
    mirror = root / 'mirror'
    require(not mirror.exists(), 'mirror already exists')
    for ref in REFS:
        require(read_ref(root / 'offline', ref) == base, 'offline mirror changed')
    (root / 'offline').rename(mirror)
    for ref in REFS:
        run(peer, 'brit', 'push', '--ff-only', f'--force-with-lease={ref}:{base}', str(mirror), f'{ref}:{ref}')
        require(read_ref(mirror, ref) == merge, 'mirror failed')
    for repo in [peer, mirror]:
        clean(repo)
        plumbing(repo, 'fsck', '--strict')
    result = f'F3-result@2 {nonce} {request["cid"]} {digest(pack)} {merge} 10/10 {digest((root / "races").read_bytes())}'
    if head.startswith('F3-head@3 '):
        try:
            receive(root, state['notes'])
        except ValueError as exc:
            require(str(exc) == 'replay', 'wrong replay refusal')
        else:
            raise ValueError('replay accepted')
        for ref in REFS:
            require(read_ref(peer, ref) == read_ref(mirror, ref) == merge, 'replay moved a head')
        times = [races[ref]['ms'] for ref in REFS]
        p90 = sorted(times)[8]
        progress = (root / 'progress.jsonl').read_bytes()
        runs = [json.loads(line) for line in progress.splitlines()]
        summary = private_pack.summarize(runs, len(pack))
        result = ' '.join([result.replace('result@2', 'result@3'), digest(progress),
                           f'p90-ms={p90}', 'races-ms=' + ','.join(map(str, times)),
                           'both-tips clean replay-refused', summary])
    unique(root / 'result', result)
    return result


if __name__ == '__main__':
    mode, directory, *extra = sys.argv[1:]
    path = Path(directory).absolute()
    if mode == 'challenge':
        advertise(path, True)
    elif mode == 'serve':
        process, messages = private_offer(path, extra[0], inbox(AUTHOR))
        try:
            unique(path / 'sent', messages)
            for body in messages:
                say(AUTHOR, PEER, body)
            process.wait()
        finally:
            process.terminate()
            process.wait()
    elif mode == 'fetch':
        fetch(path, inbox(roles(path)['receiver']['session']), extra[0], int(extra[1]))
    elif mode == 'reconcile':
        result = reconcile(path)
        print(result)
        reply(path, result)
    elif mode == 'advertise':
        advertise(path)
    elif mode == 'send':
        for message in offer(path, extra[0], inbox(AUTHOR)):
            say(AUTHOR, PEER, message)
            print(message[:48])
    elif mode == 'receive':
        result = receive(path, inbox(roles(path)['receiver']['session']))
        if result:
            print(result)
            reply(path, result)
    elif mode in ('guard', 'verify'):
        try:
            if mode == 'verify':
                print(json.dumps(settled(path), sort_keys=True))
            else:
                guard(path, sys.stdin.read().splitlines())
        except Exception as error:
            sys.exit(f'F3 refused: {error}')
    else:
        sys.exit('expected challenge, serve, fetch, receive, reconcile, verify, advertise or send')
