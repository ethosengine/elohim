/**
 * The just admission probe: the behaviour of `just` that gate-recipe-key.mjs relies on when it
 * closes a recipe's nested `just` calls and reads `just --dump --dump-format json`. A `just`
 * version is admitted (added to ADMITTED_JUST) only after this probe passes against that binary.
 * The gate itself never runs the probe; it admits by the version line alone.
 *
 * Run against the just on PATH:
 *   node --test genesis/orchestrator/just-admission.test.mjs
 * Run against a candidate before admitting it:
 *   JUST_PROBE_BIN=/path/to/just node --test genesis/orchestrator/just-admission.test.mjs
 *
 * With JUST_PROBE_BIN unset, the just on PATH must also be admitted, so a device whose image
 * carries an unadmitted just learns it here with the cure, not from five recipe-key tests.
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { ADMITTED_JUST, justPinMismatch } from './gate-recipe-key.mjs';

const candidate = (process.env.JUST_PROBE_BIN || '').trim();
const onPath = spawnSync('bash', ['-c', 'command -v just'], { encoding: 'utf8' });
const JUST = candidate || (onPath.status === 0 ? onPath.stdout.trim() : null);
const skip = JUST ? false : 'just is not installed and JUST_PROBE_BIN is unset';
// The probe runs with no JUST_* variable, as the recipe key requires of a gate's environment.
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('JUST_')));

const run = (args, cwd) => spawnSync(JUST, args, { cwd, env, encoding: 'utf8', timeout: 10000, killSignal: 'SIGKILL' });

function tree(t, files) {
  const root = mkdtempSync(join(tmpdir(), 'just-admission-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

test('the probed just reports a version line', { skip }, () => {
  const r = run(['--version']);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout.trim(), /^just \d+\.\d+\.\d+$/);
});

test('the just on PATH is admitted (skipped when probing a candidate)', { skip: skip || (candidate ? 'probing a candidate' : false) }, () => {
  const version = run(['--version']).stdout.trim();
  assert.ok(ADMITTED_JUST.includes(version), justPinMismatch(version));
});

test('a nested just call runs the recipe of the unique justfile in its directory, not a parent one', { skip }, t => {
  const root = tree(t, {
    justfile: 'helper:\n    @echo parent\n',
    'child/justfile': 'start:\n    just helper\nhelper:\n    @echo child\n',
  });
  const child = join(root, 'child');
  const r = run(['--justfile', join(child, 'justfile'), '--working-directory', child, 'start'], child);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout.trim(), 'child');
});

test('name lookup is case-insensitive and accepts a leading dot, as the recipe key assumes', { skip }, t => {
  for (const name of ['Justfile', '.justfile', 'JUSTFILE']) {
    const root = tree(t, { [`d/${name}`]: 'helper:\n    @echo found\n' });
    const r = run(['helper'], join(root, 'd'));
    assert.equal(r.status, 0, `${name}: ${r.stderr}`);
    assert.equal(r.stdout.trim(), 'found', name);
  }
});

test('with no justfile in its directory a nested just climbs to the parent (why the key requires a unique local file)', { skip }, t => {
  const root = tree(t, { justfile: 'helper:\n    @echo parent\n', 'child/.keep': '' });
  const r = run(['helper'], join(root, 'child'));
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout.trim(), 'parent');
});

test('two justfiles in one directory are refused, so a found count above one never runs', { skip }, t => {
  const root = tree(t, { 'd/justfile': 'a:\n    @echo a\n', 'd/.justfile': 'a:\n    @echo b\n' });
  const r = run(['a'], join(root, 'd'));
  assert.notEqual(r.status, 0, `ran: ${r.stdout}`);
});

test('the JSON dump has the shape gate-recipe-key.mjs reads', { skip }, t => {
  const root = tree(t, {
    justfile: [
      'set dotenv-load := false',
      'set shell := ["bash", "-c"]',
      'root := justfile_directory()',
      'alias b := build',
      '',
      '# Build it.',
      'build mode="debug": dep',
      '    echo {{ root }} {{ mode }}',
      '',
      'dep:',
      '    echo dep',
      '',
    ].join('\n'),
  });
  const r = run(['--justfile', join(root, 'justfile'), '--working-directory', root, '--dump', '--dump-format', 'json'], root);
  assert.equal(r.status, 0, r.stderr);
  const dump = JSON.parse(r.stdout);
  for (const key of ['recipes', 'settings', 'aliases', 'assignments', 'first']) assert.ok(Object.hasOwn(dump, key), `dump lacks ${key}`);
  assert.equal(dump.first, 'build');
  assert.equal(dump.aliases.b.target, 'build');
  assert.ok(Object.hasOwn(dump.assignments, 'root'));
  assert.deepEqual(dump.settings.shell, { command: 'bash', arguments: ['-c'] });
  const build = dump.recipes.build;
  for (const key of ['body', 'dependencies', 'parameters', 'shebang']) assert.ok(Object.hasOwn(build, key), `recipe lacks ${key}`);
  assert.deepEqual(build.dependencies.map(dep => dep.recipe), ['dep']);
  assert.deepEqual(build.parameters.map(param => param.name), ['mode']);
  assert.ok(Array.isArray(build.body) && build.body.length === 1);
});
