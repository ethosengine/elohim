import assert from 'node:assert/strict';
import { test } from 'node:test';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { ALLOWED_AREAS, changedEntries, judgePair, judgePath } from './landing-judge.mjs';

const DOC = 'genesis/data/timeline/backlog/plain.md';

/** Asks about one change to a small tree. */
function world(t) {
  const repo = scratchRepo(scratchDir(t));
  const base = repo.commit(null, { [DOC]: 'plain\n', 'genesis/orchestrator/tool.mjs': 'tool\n' });
  const judge = (candidate, predecessor = base) => judgePair({ root: repo.dir, predecessor, candidate });
  return { repo, base, judge, ask: changes => judge(repo.commit(base, changes)).refused };
}

test('documents in the named directories may land, and one directory below them', () => {
  assert.deepEqual(ALLOWED_AREAS, ['genesis/data/timeline/backlog/', 'genesis/docs/superpowers/plans/', 'genesis/docs/superpowers/specs/']);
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
    '.husky/pre-push.bash', 'genesis/agentic/pool-policy.json', '.eprfs/status/participants/x.jsonl', 'genesis/docs/rust-style-guide.md', 'README.md']) assert.ok(judgePath(path), path);
});

test('both sides of every change count: a removal, a move, a mode, a link and a pin', t => {
  const { repo, base, judge, ask } = world(t);
  const edit = judge(repo.commit(base, { [DOC]: 'more\n' }));
  assert.deepEqual(edit, { entries: [{ path: DOC, before: '100644', after: '100644' }], paths: [DOC], refused: [] });
  assert.deepEqual([ask({ [DOC]: null }), ask({ 'genesis/docs/superpowers/specs/new.md': 'x' })], [[], []]);
  const tool = { oid: repo.run(['rev-parse', `${base}:genesis/orchestrator/tool.mjs`]) };
  const TOOL = 'genesis/orchestrator/tool.mjs: not one of the documents a landing may change this way';
  assert.deepEqual(ask({ 'genesis/orchestrator/tool.mjs': null, 'genesis/docs/superpowers/plans/tool.md': tool }), [TOOL]);
  assert.deepEqual(ask({ 'genesis/orchestrator/tool.mjs': null }), [TOOL]);
  for (const entry of [{ mode: '100755', content: 'plain\n' }, { mode: '120000', content: '../x' }, { mode: '160000', oid: base }]) {
    assert.match(ask({ [DOC]: entry }).join(), /not a plain file on both sides/);
    // And back: the side that goes away counts too.
    const odd = repo.commit(base, { [DOC]: entry });
    assert.match(judge(repo.commit(odd, { [DOC]: null }), odd).refused.join(), /not a plain file on both sides/);
  }
});

test('a change that a later commit takes back is still seen, and only plain steps are taken', t => {
  const { repo, base, judge } = world(t);
  const there = repo.commit(base, { [DOC]: 'more\n', 'doorway/src/lib.rs': 'x' });
  const back = repo.commit(there, { 'doorway/src/lib.rs': null });
  assert.deepEqual(judge(back).entries.map(entry => entry.path), [DOC]);
  assert.deepEqual([...judge(back).paths].sort(), ['doorway/src/lib.rs', DOC]);
  assert.deepEqual(judge(back).refused, [there, back].reverse().map(oid => `commit ${oid.slice(0, 12)}: doorway/src/lib.rs: not one of the documents a landing may change this way`));
  const two = repo.commit(repo.commit(base, { [DOC]: 'a\n' }), { [DOC]: 'b\n' });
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
