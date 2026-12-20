"""Shape of 6f66f858..6ebc832c. Only counts and lengths came from that range."""
import secrets
import zlib

LENGTHS = (134865, 78421, 118929, 105866, 131029, 77070)
NIGHT = (496569, 494680, 314692, 314635, 313273, 313188, 313188, 262818, 240464, 186680, 186556, 152563, 149553, 147125, 140231, 134865, 131486, 131029, 128646, 128421, 118929, 117009, 115792, 114882, 114461, 112016, 105866, 91178, 90789, 89094, 84206, 83409, 78858, 78421, 77070, 74578, 72996, 72520, 72235, 71401, 70886, 48931, 48931, 48931, 42350, 42348, 41690, 39171, 38852, 38611, 37854, 37137, 35910, 30640, 30259, 27956, 27065, 26843, 26244, 23767, 23289, 21519, 21299, 21191, 20522, 18781, 18539, 18505, 18094, 15432, 14408, 14260, 12781, 11889, 10466, 8621, 6293, 6024, 6018, 5901, 5441, 4764, 3800, 3760, 3754, 3640, 3539, 2738, 1198)
LIMIT = 1376256


def require(ok, why):
    if not ok:
        raise ValueError(why)


def make(repo, base, plumbing, run, night=True):
    lengths, trees, commits = (NIGHT, 160, 25) if night else (LENGTHS, 20, 4)
    entries = []
    for i, length in enumerate(lengths):
        noise = secrets.token_bytes(length // 6)
        data = noise.ljust(length, b'.')
        oid = plumbing(repo, 'hash-object', '-w', '--stdin', data=data)
        entries.append(oid)
    branches = []
    for i in range(trees - 1):
        leaf = f'100644 blob {entries[i % len(entries)]}\tdata-{i}\n'
        oid = plumbing(repo, 'mktree', data=leaf.encode())
        branches.append(f'040000 tree {oid}\tbranch-{i}\n')
    tree = plumbing(repo, 'mktree', data=''.join(branches).encode())

    def commit(label, *parents):
        args = [arg for parent in parents for arg in ('-p', parent)]
        return plumbing(repo, 'commit-tree', tree, *args, '-m', label + ' ' + secrets.token_hex(32))

    first = base
    for _ in range(commits - 3):
        first = commit('first', first)
    left, right = commit('left', first), commit('right', base)
    merge = commit('merge', left, right)
    pack = run(repo, 'git', 'pack-objects', '--revs', '--window=0', '--stdout',
               data=f'{merge}\n^{base}\n'.encode()).stdout
    validate(pack)
    return [base, left, right, merge], pack


def validate(pack):
    require(96000 <= len(pack) <= LIMIT, 'pack size')
    lengths, trees, commits = (NIGHT, 160, 25) if len(pack) >= 1200000 else (LENGTHS, 20, 4)
    count = len(lengths) + trees + commits
    require(len(pack) >= 1200000 or len(pack) <= 131072, 'outside sample ranges')
    require(pack[:12] == b'PACK\0\0\0\2' + count.to_bytes(4, 'big'), 'object count')
    rest = pack[12:-20]
    sizes = {1: [], 2: [], 3: []}
    for _ in range(count):
        require(bool(rest), 'missing object')
        tag = rest[0]
        kind, size = (tag >> 4) & 7, tag & 15
        require(kind in sizes, 'deltas and non-fixture objects refused')
        pos = 1
        while tag & 128:
            require(pos <= 3 and len(rest) > pos, 'bad size')
            tag = rest[pos]
            size |= (tag & 127) << (4 + 7 * (pos - 1))
            pos += 1
        require(0 < size <= (max(lengths) if kind == 3 else 8192), 'expansion bound')
        sizes[kind].append(size)
        stream = zlib.decompressobj()
        body = stream.decompress(rest[pos:], size + 1)
        require(stream.eof and len(body) == size, 'invalid object length')
        rest = stream.unused_data
    require(not rest and len(sizes[1]) == commits and len(sizes[2]) == trees
            and sorted(sizes[3]) == sorted(lengths), 'wrong object distribution')


def check_graph(repo, tips, plumbing, objects):
    base, left, right, merge = tips
    count = len(objects(repo))
    require(count in (32, 276), 'object count')
    commits, trees = (25, 160) if count == 276 else (4, 20)
    chain = plumbing(repo, 'rev-list', '--first-parent', left, '^' + base).split()
    require(len(chain) == commits - 2, 'left ancestry')
    tree = plumbing(repo, 'rev-parse', merge + '^{tree}')
    for tip, parents in [(right, [base]), (merge, [left, right])] + [
            (c, [p]) for c, p in zip(chain, chain[1:] + [base])]:
        require(plumbing(repo, 'show', '-s', '--format=%T %P', tip) == ' '.join([tree, *parents]),
                'unexpected graph')
    reachable = set(plumbing(repo, 'rev-list', '--objects', '--no-object-names', merge).split())
    require(reachable == objects(repo), 'extra or missing objects')
    paths = plumbing(repo, 'ls-tree', '--name-only', '-r', tree).splitlines()
    require(paths == sorted(f'branch-{i}/data-{i}' for i in range(trees - 1)), 'unexpected paths')
