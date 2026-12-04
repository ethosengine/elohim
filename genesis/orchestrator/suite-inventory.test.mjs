import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { closureDigest, gitEnv, moduleStore } from './suite-inventory.mjs';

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
