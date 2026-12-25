import assert from 'node:assert/strict';
import { test } from 'node:test';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { ALLOWED_AREAS, MAX_FILES, MAX_GROWTH, changedEntries, judgePair, judgePath } from './landing-judge.mjs';

const AREA = 'genesis/data/timeline/backlog/';
const DOC = `${AREA}plain.md`;

/** Asks about one change to a small tree. */
function world(t) {
  const repo = scratchRepo(scratchDir(t));
  const base = repo.commit(null, { [DOC]: 'plain\n', 'genesis/orchestrator/tool.mjs': 'tool\n' });
  const judge = (candidate, predecessor = base) => judgePair({ root: repo.dir, predecessor, candidate });
  return { repo, base, judge, ask: changes => judge(repo.commit(base, changes)).refused };
}

test('backlog documents may land, and one directory below them', () => {
  assert.deepEqual(ALLOWED_AREAS, ['genesis/data/timeline/backlog/']);
  for (const area of ALLOWED_AREAS) for (const name of ['CLUSTERS.md', '2026-12-24-a_b.md', 'sub-dir/x.md']) assert.equal(judgePath(area + name), null, area + name);
});

test('everything else is refused', () => {
  for (const area of ALLOWED_AREAS) {
    for (const name of ['', '.md', 'x', 'x.mjs', 'x.json', 'x.MD', 'x.md/', 'x.md/y', 'x.habit.md', 'x.md\n', 'a/b/x.md', '../x.md', './x.md', '/x.md', '.epr-meta', '.epr-meta/manifest.md', '.hidden.md',
      'CLAUDE.md', 'claude.md', 'GEMINI.md', 'sub/gemini.md', 'sub/AGENTS.md', 'SKILL.md', 'scripts/x.md', 'Scripts/x.md', 'node_modules/x.md',
      'a b.md', 'r\u00e9sum\u00e9.md', 'a"b.md', 'a\\b.md', 'a\tb.md', '\ufffd.md']) assert.ok(judgePath(area + name), area + name);
    assert.ok(judgePath(area.slice(0, -1)));
    assert.ok(judgePath(`x/${area}x.md`));
  }
  // The paths two reviews found missing from the list of dangerous ones.
  for (const path of ['genesis/a2o/src/framework/session.ts', 'elohim/elohim-storage/seam-registry.yaml', 'elohim/sdk/domains/lamad/manifest.json',
    'app/elohim-app/src/test-setup.ts', 'genesis/a2o/features/dataplane/app-delivery-refuses-fast.feature', 'genesis/orchestrator/landing-judge.mjs',
    '.husky/pre-push.bash', 'genesis/agentic/pool-policy.json', '.eprfs/status/participants/x.jsonl', 'genesis/docs/rust-style-guide.md', 'README.md',
    'genesis/docs/superpowers/plans/x.md', 'genesis/docs/superpowers/specs/x.md', 'genesis/data/timeline/chronicle/x.md']) assert.ok(judgePath(path), path);
});

test('both sides of every change count: a removal, a move, a mode, a link and a pin', t => {
  const { repo, base, judge, ask } = world(t);
  const edit = judge(repo.commit(base, { [DOC]: 'more\n' }));
  assert.deepEqual([edit.entries.map(({ blobs, ...entry }) => entry), edit.paths, edit.refused], [[{ path: DOC, before: '100644', after: '100644' }], [DOC], []]);
  assert.deepEqual(ask({ [`${AREA}new.md`]: 'x' }), []);
  const tool = { oid: repo.run(['rev-parse', `${base}:genesis/orchestrator/tool.mjs`]) };
  const TOOL = '"genesis/orchestrator/tool.mjs": not one of the documents a landing may change this way';
  assert.deepEqual(ask({ 'genesis/orchestrator/tool.mjs': null, [`${AREA}tool.md`]: tool }), [TOOL]);
  assert.deepEqual(ask({ 'genesis/orchestrator/tool.mjs': null }), [TOOL]);
  for (const entry of [{ mode: '100755', content: 'plain\n' }, { mode: '120000', content: '../x' }, { mode: '160000', oid: base }]) {
    assert.match(ask({ [DOC]: entry }).join(), /not a plain file on both sides/);
    // And back: the side that goes away counts too.
    const odd = repo.commit(base, { [DOC]: entry });
    assert.match(judge(repo.commit(odd, { [DOC]: null }), odd).refused.join(), /not a plain file on both sides/);
  }
});

test('a document may not go away: a deletion, and a rename inside the area', t => {
  const { repo, base, judge, ask } = world(t);
  const GONE = 'it is deleted or renamed, and a landing may only add documents and change them';
  assert.deepEqual(ask({ [DOC]: null }), [`"${DOC}": ${GONE}`]);
  const same = { oid: repo.run(['rev-parse', `${base}:${DOC}`]) };
  assert.deepEqual(ask({ [DOC]: null, [`${AREA}moved.md`]: same }), [`"${DOC}": ${GONE}`]);
  assert.deepEqual(ask({ [DOC]: null, [`${AREA}done/plain.md`]: same }), [`"${DOC}": ${GONE}`]);
  // One that a later commit brings back was away in between.
  const away = repo.commit(base, { [DOC]: null });
  assert.deepEqual(judge(repo.commit(away, { [DOC]: 'more\n' })).refused, [`commit ${away.slice(0, 12)}: "${DOC}": ${GONE}`]);
});

test('a document keeps a text: not emptied, not bytes that are no text, and at least half of what it was', t => {
  const { repo, base, judge, ask } = world(t);
  const EMPTY = 'it would hold no text, and a landing may not empty a document';
  const BINARY = 'it holds a NUL or is not UTF-8, so it is no text';
  // A tag lifts none of this: it is for an ordinary push.
  const say = (changes, from = base) => judge(repo.commit(from, changes, 'docs: tidy [doc:cut]'), from).refused;
  const LONG = `${AREA}long.md`;
  const long = repo.commit(base, { [LONG]: 'line\n'.repeat(5000) });
  for (const [text, why] of [['', EMPTY], [' \n\t\n', EMPTY], ['\u200b\ufeff\u00a0'.repeat(3000), EMPTY], ['---\n'.repeat(5000), EMPTY], ['x\0\n', BINARY], [`${'line\n'.repeat(5000)}\0`, BINARY]]) {
    assert.deepEqual(say({ [DOC]: text }), [`${DOC}: ${why}`]);
    assert.deepEqual(say({ [LONG]: text }, long), [`${LONG}: ${why}`]);
    assert.deepEqual(say({ [`${AREA}new.md`]: text }), [`${AREA}new.md: ${why}`]);
  }
  const latin = { oid: repo.run(['hash-object', '-w', '--stdin'], { input: Buffer.from([0x72, 0xe9, 0x73, 0x75, 0x6d, 0xe9]) }) };
  assert.deepEqual(ask({ [DOC]: latin }), [`${DOC}: ${BINARY}`]);
  // Half may go, and no byte more. Lines do not count, so fewer and longer ones are no cut.
  assert.deepEqual(say({ [LONG]: 'line'.repeat(5000) }, long), []);
  assert.deepEqual(say({ [LONG]: 'line\n'.repeat(2500) }, long), []);
  assert.deepEqual(say({ [LONG]: 'line\n'.repeat(2500).slice(1) }, long), [`${LONG}: it falls from 25000 to 12499 bytes, and a landing may take away half of a document at most`]);
  assert.match(ask({ [DOC]: 'x\n' }).join(), /falls from 6 to 2 bytes/, 'a short one too');
  // In steps: the pair sees what they come to, and a commit sees what the next one puts back.
  const steps = [3000, 1800].reduce((from, lines) => repo.commit(from, { [LONG]: 'line\n'.repeat(lines) }), long);
  assert.deepEqual(judge(steps, long).refused, [`${LONG}: it falls from 25000 to 9000 bytes, and a landing may take away half of a document at most`]);
  for (const [text, why] of [['', EMPTY], ['x\0\n', BINARY], ['line\n', 'it falls from 25000 to 5 bytes, and a landing may take away half of a document at most']]) {
    const away = repo.commit(long, { [LONG]: text });
    assert.deepEqual(judge(repo.commit(away, { [LONG]: 'line\n'.repeat(5001) }), long).refused, [`commit ${away.slice(0, 12)}: ${LONG}: ${why}`]);
  }
});

test('a document holds no character that steers a terminal', t => {
  const { ask } = world(t);
  const says = text => ask({ [`${AREA}new.md`]: text });
  for (const code of [1, 7, 8, 11, 12, 14, 27, 31, 127]) {
    assert.deepEqual(says(`a text ${String.fromCharCode(code)}[2J`), [`${AREA}new.md: it holds a control character, which a terminal that shows the text could obey`], String(code));
  }
  // These are two bytes each. The last text holds the same second byte in other letters.
  for (const code of [0x80, 0x85, 0x9b, 0x9d, 0x9f]) assert.match(says(`a text ${String.fromCharCode(code)}2J`).join(), /holds a control character/, String(code));
  assert.deepEqual(says('a\ttext\r\n\u00e9 \u2713 \u00a0 \u00db \u015b\n'), []);
});

test('a refused name is written so that a terminal cannot obey it', t => {
  const { ask } = world(t);
  const why = 'not one of the documents a landing may change this way';
  assert.deepEqual(ask({ 'a\x1b]0;x\x07b"\x7f\x9b\u202ec': 'x' }), [`"a\\u001b]0;x\\u0007b\\"\\u007f\\u009b\\u202ec": ${why}`]);
});

test('padding does not stand in for a text: half of the letters and digits stay too', t => {
  const { repo, base, judge } = world(t);
  const LONG = `${AREA}long.md`;
  const long = repo.commit(base, { [LONG]: 'line\n'.repeat(5000) });
  const say = text => judge(repo.commit(long, { [LONG]: text }), long).refused;
  const fell = to => [`${LONG}: it falls from 20000 to ${to} letters and digits, each run of the same one counted once, and a landing may take away half of a document at most`];
  // Line ends, invisible characters, letters among them, marks, and one letter many times, also with spaces between.
  for (const pad of ['\n', '\u200b\ufeff', '\u3164\u115f', '|-- ', 'a', 'a ', 'a\u200b']) assert.deepEqual(say(`a${pad.repeat(50_000 / Buffer.byteLength(pad))}`), fell(1), JSON.stringify(pad));
  const half = 'line\n'.repeat(2500);
  assert.deepEqual(say(half + '\n'.repeat(12_500)), []);
  assert.deepEqual(say(half.slice(1) + '\n'.repeat(12_500)), fell(9999));
  // A commit in between counts too.
  const away = repo.commit(long, { [LONG]: `a${'\n'.repeat(25_000)}` });
  assert.deepEqual(judge(repo.commit(away, { [LONG]: 'line\n'.repeat(5001) }), long).refused, fell(1).map(line => `commit ${away.slice(0, 12)}: ${line}`));
  // Not seen: one line many times over.
  assert.deepEqual(say('nonsense\n'.repeat(3000)), []);
});

test('a landing changes a few documents, counted over all of its commits', t => {
  const { repo, base, judge, ask } = world(t);
  const some = (from, count) => Object.fromEntries(Array.from({ length: count }, (_, i) => [`${AREA}n${from + i}.md`, 'x\n']));
  assert.equal(MAX_FILES, 5);
  assert.deepEqual(ask(some(0, 5)), []);
  assert.deepEqual(ask(some(0, 6)), ['the pair changes 6 documents, and a landing may change 5']);
  // The sixth one is changed and changed back, so the pair does not show it.
  const there = repo.commit(base, { ...some(0, 5), [DOC]: 'more\n' });
  const back = judge(repo.commit(there, { [DOC]: 'plain\n' }));
  assert.deepEqual([back.entries.length, back.refused], [5, ['its commits change 6 documents, and a landing may change 5']]);
});

test('the documents of a landing grow by a bounded number of bytes, counted over all of its commits', t => {
  const { repo, base, judge, ask } = world(t);
  assert.equal(MAX_GROWTH, 65536);
  const text = bytes => 'x'.repeat(bytes);
  const big = repo.commit(base, { [`${AREA}big.md`]: text(100_000) });
  assert.deepEqual(ask({ [`${AREA}a.md`]: text(MAX_GROWTH) }), []);
  assert.deepEqual(ask({ [`${AREA}a.md`]: text(MAX_GROWTH + 1) }), ['the pair changes documents that grow by 65537 bytes together, and a landing may add 65536']);
  assert.match(ask({ [`${AREA}a.md`]: text(40_000), [`${AREA}b.md`]: text(40_000) }).join(), /grow by 80000 bytes together/);
  // Bytes, not characters. The size of a long document does not count, and what it loses makes no room.
  assert.match(ask({ [`${AREA}a.md`]: '\u00e9'.repeat(40_000) }).join(), /grow by 80000 bytes together/);
  assert.deepEqual(judge(repo.commit(big, { [`${AREA}big.md`]: text(100_001) }), big).refused, []);
  assert.match(judge(repo.commit(big, { [`${AREA}big.md`]: text(60_000), [`${AREA}a.md`]: text(70_000) }), big).refused.join(), /grow by 70000 bytes together/);
  // Added by one commit and taken away by the next: it would stay in the history.
  const steps = [40_000, 20_000, 50_000].reduce((from, bytes) => repo.commit(from, { [`${AREA}a.md`]: text(bytes) }), base);
  assert.deepEqual(judge(steps).refused, ['its commits change documents that grow by 70000 bytes together, and a landing may add 65536']);
});

test('a change that a later commit takes back is still seen, and only plain steps are taken', t => {
  const { repo, base, judge } = world(t);
  const there = repo.commit(base, { [DOC]: 'more\n', 'doorway/src/lib.rs': 'x' });
  const back = repo.commit(there, { 'doorway/src/lib.rs': null });
  assert.deepEqual(judge(back).entries.map(entry => entry.path), [DOC]);
  assert.deepEqual([...judge(back).paths].sort(), ['doorway/src/lib.rs', DOC]);
  assert.deepEqual(judge(back).refused, [there, back].reverse().map(oid => `commit ${oid.slice(0, 12)}: "doorway/src/lib.rs": not one of the documents a landing may change this way`));
  const two = repo.commit(repo.commit(base, { [DOC]: 'one\n' }), { [DOC]: 'two\n' });
  assert.deepEqual(judge(two).refused, []);
  const merge = repo.run(['commit-tree', `${two}^{tree}`, '-p', two, '-p', repo.commit(base, { 'app/x': 'x' }), '-m', 'x']);
  assert.match(judge(merge).refused[0], new RegExp(`^commit ${merge.slice(0, 12)}: not one step from one parent$`));
});

test('a name that is not UTF-8, and anything but two full commit ids, is no pair', t => {
  const { repo, base, judge } = world(t);
  const blob = repo.run(['rev-parse', `${base}:${DOC}`]);
  repo.run(['read-tree', base]);
  repo.run(['update-index', '-z', '--index-info'], { input: Buffer.concat([Buffer.from(`100644 ${blob}\t${ALLOWED_AREAS[0]}`), Buffer.from([0xff]), Buffer.from('.md\0')]) });
  const candidate = repo.run(['commit-tree', repo.run(['write-tree']), '-p', base, '-m', 'x']);
  assert.throws(() => judge(candidate), /not UTF-8/);
  for (const bad of ['HEAD', base.slice(0, 12), repo.run(['rev-parse', `${base}^{tree}`]), 'f'.repeat(40), undefined]) {
    assert.throws(() => changedEntries({ root: repo.dir, predecessor: base, candidate: bad }), String(bad));
    assert.throws(() => changedEntries({ root: repo.dir, predecessor: bad, candidate: base }), String(bad));
  }
});
