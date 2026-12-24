import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { SIBLING_REUSE_GOVERNANCE_PATHS } from './gate-governance-paths.mjs';
import { ownPrograms, scratchDir, scratchRepo } from './landing-fixture.mjs';
import { changedEntries, judgePath, judgeTouched } from './landing-judge.mjs';

const HERE = import.meta.dirname;

/** What one change to a small tree answers: null, or why the one path is the judge. */
function world(t) {
  const repo = scratchRepo(scratchDir(t));
  const base = repo.commit(null, { ...ownPrograms(), 'genesis/data/plain.md': 'plain\n', 'genesis/orchestrator/tool.mjs': 'tool\n', 'app/link': { mode: '120000', content: 'x' } });
  const ask = (changes, from = base) => judgeTouched({ root: repo.dir, predecessor: from, candidate: repo.commit(from, changes) });
  return { repo, base, ask };
}

test('every path sibling reuse is governed by is the judge', () => {
  for (const rule of SIBLING_REUSE_GOVERNANCE_PATHS) assert.ok(judgePath(rule.replaceAll('*', 'x')), rule);
});

test('one path of each class of the judge is the judge', () => {
  for (const path of [
    'elohim/eprfs/epr-cli/src/flow/carry/halt.rs', 'elohim/eprfs/epr-cli/src/actor.rs', 'elohim/epr-rea/src/participants.rs',
    '.eprfs/status/participants/x.jsonl', 'genesis/agentic/pool-policy.json', 'genesis/orchestrator/landing-checks.mjs',
    'genesis/orchestrator/landing-checks.test.mjs', 'genesis/orchestrator/scripts/t2-receipt.sh', 'genesis/seeder/src/validate-humans.ts',
    'elohim/ark/cli/src/main.rs', 'elohim/Cargo.lock', '.claude/scripts/yaml.py', '.claude/epr-meta/measures.yaml', '.husky/pre-push.bash',
    'app/elohim-app/build-manifest.json', 'app/elohim-app/package.json', 'doorway/justfile', 'doorway/JUSTFILE', 'genesis/docs/x.just',
    'doorway/.cargo/config.toml', 'genesis/docs/.epr-meta/manifest.md', 'genesis/docs/.epr-meta/deep/x.habit.md', 'genesis/data/.gitattributes',
    'steward/rust-toolchain.toml', 'doorway/deny.toml', '.gitmodules', 'justfile',
  ]) assert.ok(judgePath(path), path);
  // The registry both compose-gate hosts read: with every validator out of scope, no rule refuses.
  assert.equal(judgePath('elohim/sdk/schemas/v1/registries/governance-validators.json'), 'in elohim/sdk/schemas/');
  // What the rules, the lints and the test runners are configured by, and programs a manifest names.
  for (const path of [
    'elohim/sdk/schemas/v1/frames/frame-ontology.json', 'elohim/sdk/schemas/v1/gate-live-event.schema.json',
    'elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json', 'genesis/data/rakia/compute-capacity.json',
    'genesis/data/devices/archetype-resource-budgets.json', 'doorway/doorway-service/clippy.toml', 'doorway/doorway-service/rustfmt.toml',
    'doorway/doorway-service/Cargo.toml', 'app/elohim-app/eslint.config.js', 'app/elohim-app/vite.config.ts', 'app/elohim-app/.prettierrc.js',
    'app/elohim-app/.prettierignore', 'app/elohim-app/tsconfig.spec.json', 'app/elohim-elements/.stylelintrc.json', 'genesis/a2o/cucumber.mjs',
    'elohim/holochain/Jenkinsfile', 'app/scripts/check-cem-fresh.mjs', 'app/elohim-app/scripts/__tests__/hc-test-report.sh', 'steward/device/flake.nix',
  ]) assert.ok(judgePath(path), path);
  // Named, and not only left out of the free areas.
  assert.equal(judgePath('.eprfs/status/participants/x.jsonl'), 'in .eprfs/');
});

test('what no rule places is the judge', () => {
  for (const path of ['NEW.md', 'newtop/x.md', 'genesis/new/x.md', 'genesis/manifests/cluster-state.yaml', 'app/../justfile', 'app//x', 'app/.git/config',
    'app/.GIT/config', 'app/node_modules/x.js', 'app/a\nb', 'app/a\\b', 'app/\ufffd', '', undefined]) assert.ok(judgePath(path), String(path));
});

test('documents, data, application code and habit ledgers are free of the judge', () => {
  for (const path of ['genesis/data/timeline/backlog/x.md', 'genesis/docs/superpowers/plans/x.md', 'app/elohim-app/src/main.ts', 'doorway/src/lib.rs',
    'genesis/data/devices/x.json', 'elohim/sdk/domains/lamad/x.md', 'app/elohim-app/src/scripts.ts',
    'genesis/orchestrator/.epr-meta/x.habit.md', 'genesis/orchestrator/.epr-meta/x.stations.md', 'genesis/manifests/habits.yaml']) assert.equal(judgePath(path), null, path);
});

test('the pair is read from the two trees: both sides of a move, a removal, a mode, a link and a pin', t => {
  const { repo, base, ask } = world(t);
  assert.deepEqual([ask({ 'genesis/data/plain.md': 'more\n' }).judge, ask({ 'genesis/data/new.md': 'x' }).judge], [false, false]);
  // A move out of the judge names the old path only on one side.
  const tool = { oid: repo.run(['rev-parse', `${base}:genesis/orchestrator/tool.mjs`]) };
  const moved = ask({ 'genesis/orchestrator/tool.mjs': null, 'genesis/data/tool.md': tool });
  assert.deepEqual([moved.changed, moved.touched.map(entry => entry.path)], [2, ['genesis/orchestrator/tool.mjs']]);
  assert.equal(ask({ 'genesis/data/plain.md': null, 'genesis/orchestrator/new.mjs': 'x' }).judge, true);
  assert.equal(ask({ 'genesis/orchestrator/tool.mjs': null }).judge, true);
  assert.match(ask({ 'genesis/data/plain.md': { mode: '100755', content: 'plain\n' } }).touched[0].why, /mode change/);
  assert.match(ask({ 'genesis/data/plain.md': { mode: '120000', content: '../orchestrator' } }).touched[0].why, /symlink/);
  assert.match(ask({ 'app/link': null }).touched[0].why, /symlink/);
  assert.match(ask({ 'app/pin': { mode: '160000', oid: base } }).touched[0].why, /submodule pin/);
});

test('a name that is not UTF-8 is the judge', t => {
  const { repo, base } = world(t);
  const blob = repo.run(['rev-parse', `${base}:genesis/data/plain.md`]);
  repo.run(['read-tree', base]);
  repo.run(['update-index', '-z', '--index-info'], { input: Buffer.concat([Buffer.from(`100644 ${blob}\tapp/`), Buffer.from([0xff, 0])]) });
  const candidate = repo.run(['commit-tree', repo.run(['write-tree']), '-p', base, '-m', 'x']);
  assert.match(judgeTouched({ root: repo.dir, predecessor: base, candidate }).touched[0].why, /cannot be classified/);
});

test('only two full commit ids are a pair', t => {
  const { repo, base } = world(t);
  const tree = repo.run(['rev-parse', `${base}^{tree}`]);
  for (const bad of ['HEAD', base.slice(0, 12), tree, 'f'.repeat(40), undefined]) {
    assert.throws(() => changedEntries({ root: repo.dir, predecessor: base, candidate: bad }), String(bad));
    assert.throws(() => changedEntries({ root: repo.dir, predecessor: bad, candidate: base }), String(bad));
  }
});

test('the reader answers only with the predecessor\'s own programs', t => {
  const { repo, base, ask } = world(t);
  assert.equal(ask({ 'genesis/data/x.md': 'x' }).judge, false);
  // An older or edited list beside it, a program that is gone, and one it loads from scripts/.
  for (const change of [{ 'genesis/orchestrator/landing-judge.mjs': 'other\n' }, { 'genesis/orchestrator/doc-cut-guard.mjs': null },
    { 'genesis/orchestrator/scripts/brit-attest.mjs': 'other\n' }]) {
    const other = repo.commit(base, change);
    assert.throws(() => ask({ 'genesis/data/x.md': 'x' }, other), /here is not the predecessor's/, Object.keys(change)[0]);
  }
});

test('the command judges only with the predecessor\'s own programs', t => {
  const repo = scratchRepo(scratchDir(t));
  const base = repo.commit(null, ownPrograms());
  const cli = (...args) => {
    const r = spawnSync(process.execPath, [join(HERE, 'landing-judge.mjs'), '--root', repo.dir, ...args], { encoding: 'utf8' });
    return [r.status, JSON.parse(r.stdout)];
  };
  const plain = repo.commit(base, { 'genesis/data/x.md': 'x' });
  const judge = repo.commit(plain, { 'genesis/orchestrator/doc-cut-guard.mjs': 'x' });
  const [free, freeAnswer] = cli(base, plain);
  assert.deepEqual([free, freeAnswer.judge, freeAnswer.predecessor, freeAnswer.candidate], [0, false, base, plain]);
  const [touched, touchedAnswer] = cli(plain, judge);
  assert.deepEqual([touched, touchedAnswer.touched.map(entry => entry.path)], [3, ['genesis/orchestrator/doc-cut-guard.mjs']]);
  // The next landing's predecessor is `judge`, which this checkout does not hold.
  const [stale, staleAnswer] = cli(judge, repo.commit(judge, { 'genesis/data/y.md': 'y' }));
  assert.deepEqual([stale, staleAnswer.judge], [2, true]);
  assert.match(staleAnswer.error, /doc-cut-guard\.mjs here is not the predecessor's/);
  assert.equal(cli('HEAD', plain)[0], 2);
});
