"""Signed F3 coordination. The disposable Rust example transfers only private fixture segments."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

from representative import LIMIT, require, validate


def native(*args):
    return [os.environ['F3_BIN'], *map(str, args)]


def identity(root):
    return subprocess.check_output(native('id', root), text=True, timeout=10).strip()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def binding(head, tips, size, sha, sender, receiver, node):
    return digest(' '.join([head, *tips, str(size), sha, sender, receiver, node]).encode())


def check_head(head, scope, fresh=True):
    version, nonce, actual, base, expire, remote = head.split()
    require(version == 'F3-head@3' and actual == scope and re.fullmatch('[a-f0-9]{32}', nonce)
            and re.fullmatch('[a-f0-9]{64}', remote), 'bad advertisement')
    require(not fresh or time.time() < int(expire) <= time.time() + 7200, 'expired advertisement')
    return nonce, base, expire, remote


def serve(root, head, tips, pack, sender, receiver, scope):
    nonce, base, expiry, remote = check_head(head, scope)
    require(tips[0] == base, 'wrong base')
    node = identity(root)
    sha = digest(pack)
    token = binding(head, tips, len(pack), sha, sender, receiver, node)
    process = subprocess.Popen(native('serve', root, token, expiry, remote), stdout=subprocess.PIPE,
                               text=True)
    try:
        body = json.loads(process.stdout.readline())
        require(body['id'] == node, 'endpoint changed')
        records = ' '.join(p['output'] + ':' + p['manifest'] for p in body['parts'])
        first = f'F3-records@3 {nonce} {records}'
        last = ' '.join(['F3-pack@3', nonce, token, *tips, str(len(pack)), sha, node,
                         str(body['port']), digest(first.encode())])
        return process, [first, last]
    except BaseException:
        process.terminate()
        process.wait()
        raise


def authorize(head, request, records, sender, receiver, scope, fresh=True):
    nonce, base, expiry, remote = check_head(head, scope, fresh)
    kind, challenge, token, old, left, right, merge, length, sha, node, port, index = request.split()
    tips = [old, left, right, merge]
    require(kind == 'F3-pack@3' and challenge == nonce and old == base, 'challenge mismatch')
    require(len(set(tips)) == 4 and all(re.fullmatch('[a-f0-9]{40}', t) for t in tips), 'tips')
    require(96000 <= int(length) <= LIMIT and 0 < int(port) <= 65535, 'bounds')
    require(all(re.fullmatch('[a-f0-9]{64}', item) for item in (sha, node)), 'bad digest or node')
    require(token == binding(head, tips, int(length), sha, sender, receiver, node), 'wrong binding')
    require(digest(records.encode()) == index, 'manifest changed')
    tag, n, *pairs = records.split()
    require(tag == 'F3-records@3' and n == nonce and len(pairs) == 4,
            'incomplete records')
    parts = []
    for pair in pairs:
        output, manifest = pair.split(':')
        require(all(re.fullmatch('b[a-z2-7]{58}', s) for s in (output, manifest)), 'invalid CID')
        parts.append(dict(output=output, manifest=manifest))
    for field in ('manifest', 'output'):
        require(len({p[field] for p in parts}) == len(parts), 'duplicate record')
    return tips, token, expiry, remote, node, port, parts, int(length), sha


def draw(root, signed, host, stop=0):
    tips, token, expiry, remote, node, port, parts, size, sha = signed
    require(identity(root) == remote, 'receiver changed')
    require(0 <= stop < len(parts), 'invalid breakpoint')
    start = time.monotonic()
    result = subprocess.run(native('fetch', root, token, expiry, node, f'{host}:{port}', stop, size),
                            capture_output=True, text=True, timeout=140)
    stats = [json.loads(line) for line in result.stdout.splitlines()]
    with (root / 'progress.jsonl').open('a') as log:
        print(json.dumps(dict(parts=stats, elapsed=time.monotonic()-start, status=result.returncode,
                              error=result.stderr, stop=stop)), file=log)
    result.check_returncode()
    require(len(stats) == (stop or len(parts)), 'missing fetch result')
    if not stop:
        check_bytes(root, signed)


def check_bytes(root, signed):
    path = root / 'received.pack'
    require(path.stat().st_size == signed[-2], 'wrong size')
    pack = path.read_bytes()
    require(digest(pack) == signed[-1], 'digest mismatch')
    validate(pack)
    return pack


def summarize(runs, size):
    complete = [run for run in runs if run['status'] == 0]
    require(len(complete) >= 2 and complete[0]['stop'] and not complete[-1]['stop'],
            'interruption and restart required')
    first = complete[0]['parts']
    final = complete[-1]['parts']
    require(len(final) == 4 and [p['index'] for p in final] == list(range(4)), 'missing segment')
    require(sum(p['bytes'] for p in final) == size, 'wrong total')
    require(all(p['fetched'] > 0 for p in first), 'no initial progress')
    require(all(p['resumed'] > 0 and not p['fetched'] for p in final[:len(first)]),
            'verified bytes resent')
    sent = sum(p['fetched'] for run in runs for p in run['parts'])
    resumed = sum(p['bytes'] - p['fetched'] for p in final)
    require(sent == size and 0 < resumed < size, 'incomplete or duplicate transfer')
    elapsed = [round(1000*run['elapsed']) for run in runs]
    return f'bytes={size} resumed={resumed} failed={len(runs)-len(complete)} ms={elapsed}'
