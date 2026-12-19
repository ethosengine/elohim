import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkCarriedPackages, checkLockVersions, writeBlobs, closureDigest, gitEnv, moduleStore } from './suite-inventory.mjs';

test('package digest traversal stops before doing work after its deadline check fails', t => {
  const root = mkdtempSync(join(tmpdir(), 'suite-inventory-budget-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const pkg = join(root, 'package');
  mkdirSync(pkg);
  writeFileSync(join(pkg, 'a.js'), 'a');
  writeFileSync(join(pkg, 'b.js'), 'b');
  writeFileSync(join(pkg, 'c.js'), 'c');

  let checks = 0;
  const read = [];
  const deadline = new Error('budget 1 ms exhausted in read-shadow traversal');
  assert.throws(() => closureDigest({ packages: ['package'], links: [] }, root, {
    check: () => {
      checks++;
      if (checks === 3) throw deadline;
    },
    readFile: path => {
      read.push(path);
      return readFileSync(path);
    },
  }), error => error === deadline);

  assert.equal(checks, 3);
  assert.deepEqual(read.map(path => path.slice(pkg.length + 1)), ['a.js'],
    'the entry whose deadline check failed and every later entry do no hashing work');
});

test('moduleStore finds a pin from a linked worktree when the main checkout keeps the submodule git directory in place', t => {
  // The carrier's layout in the two-device trial: the superproject's main checkout holds the
  // submodule as a plain clone (`<main>/<path>/.git` a directory, never absorbed), and a linked
  // worktree of the superproject has no submodule checkout at all.
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'suite-inventory-unabsorbed-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = { ...gitEnv(), HOME: root };
  const run = (cwd, ...args) => {
    const r = spawnSync('git', ['-c', 'user.name=fixture', '-c', 'user.email=fixture@invalid',
      '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', '-c', 'protocol.file.allow=always',
      '-c', 'init.defaultBranch=main', ...args], { cwd, env, encoding: 'utf8' });
    assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const sub = join(root, 'sub');
  mkdirSync(sub);
  run(sub, 'init', '-q');
  writeFileSync(join(sub, 'build-manifest.json'), '{}\n');
  run(sub, 'add', 'build-manifest.json');
  run(sub, 'commit', '-q', '-m', 'sub');
  const pin = run(sub, 'rev-parse', 'HEAD');

  const main = join(root, 'main');
  mkdirSync(main);
  run(main, 'init', '-q');
  run(main, 'clone', '-q', sub, join(main, 'elohim', 'conductor'));
  run(main, 'add', 'elohim/conductor');
  run(main, 'commit', '-q', '-m', 'super');
  assert.equal(statSync(join(main, 'elohim', 'conductor', '.git')).isDirectory(), true, 'not absorbed');
  const linked = join(root, 'linked');
  run(main, 'worktree', 'add', '-q', '--detach', linked, 'HEAD');
  assert.equal(existsSync(join(linked, 'elohim', 'conductor', '.git')), false, 'no submodule checkout');

  assert.equal(moduleStore(linked, 'elohim/conductor', pin, env), join(main, 'elohim', 'conductor'));
  assert.equal(moduleStore(linked, 'elohim/conductor', 'f'.repeat(40), env), null);
  // The main checkout itself still finds it through the first candidate.
  assert.equal(moduleStore(main, 'elohim/conductor', pin, env), join(main, 'elohim', 'conductor'));
});

test('F3b materialises the inventoried blob even when a checkout has replacement refs', t => {
  const root = mkdtempSync(join(tmpdir(), 'suite-replace-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const run = (args, input) => {
    const result = spawnSync('git', args, { cwd: root, env: { PATH: gitEnv().PATH, HOME: root }, input, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
  run(['init', '-q']);
  const blob = text => run(['hash-object', '-w', '--stdin'], text);
  const oid = blob('original');
  run(['replace', oid, blob('replacement')]);
  assert.equal(run(['cat-file', 'blob', oid]), 'replacement');
  writeBlobs(root, [{ path: 'entry', oid, mode: '100644' }], root);
  assert.equal(readFileSync(join(root, 'entry'), 'utf8'), 'original');
});

test('F3b binds carried packages to the right suite and rejects digest drift', () => {
  const named = '7652b3f9676d9691ea17fdfe01b10d48ea581e17b1db7be930d111c7120806cb';
  const tree = 'a31ae95efe25ea5efe85b0be4835c6cf328d6493a25dc6011a911abb9d6916e2';
  for (const [side, digest] of [['named', named], ['tree', tree]]) {
    checkCarriedPackages(side, digest);
    for (const bad of [undefined, '', digest.slice(1), side === 'tree' ? named : tree]) {
      assert.throws(() => checkCarriedPackages(side, bad), /unreviewed/);
    }
  }
  assert.throws(() => checkCarriedPackages('constructor', named), /unreviewed/);
});

test('F3b refuses a version prefix collision and a mismatched package name', t => {
  const root = mkdtempSync(join(tmpdir(), 'suite-store-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [dir, leaf] of [['a@1.0.10', 'a'], ['a@1.0.1', 'b']]) {
    const pkg = 'node_modules/.pnpm/' + dir + '/node_modules/' + leaf;
    mkdirSync(join(root, pkg), { recursive: true });
    writeFileSync(join(root, pkg, 'package.json'), JSON.stringify({ name: 'a', version: '1.0.1' }));
    assert.throws(() => checkLockVersions({ packages: [pkg] }, 'packages:\n  a@1.0.1:\n', { root }), /is not what/);
  }
});

test('storage image checks key their eight scripts and ignore unrelated CI documentation', async () => {
  const { suiteInventory } = await import('./suite-inventory.mjs');
  const listText = readFileSync(new URL('./suite-reads.json', import.meta.url), 'utf8');
  const paths = ['closure-image.test', 'closure-input-digest', 'storage-input-digest', 'harbor-oracle',
    'build-storage-image', 'build-doorway-app-image', 'build-agent-sdk-image', 'storage-workload-image']
    .map(file => 'scripts/ci/' + file + '.sh');
  const outside = 'scripts/ci/other.md';
  const digest = changed => suiteInventory({ root: '.', commit: 'HEAD', listText, spawn(_, args) {
    if (args[0] === 'config') return { status: 1 };
    assert.equal(args[0], 'ls-tree');
    const stdout = [...paths, outside].map(path =>
      '100644 blob ' + (path === changed ? 'a' : 'b').repeat(40) + '\t' + path + '\0').join('');
    return { status: 0, stdout };
  } }).digest;
  const base = digest();
  assert.equal(digest(outside), base);
  for (const path of paths) assert.notEqual(digest(path), base, path);
});
