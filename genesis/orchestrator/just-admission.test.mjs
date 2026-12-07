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
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { ADMITTED_JUST, justPinMismatch, recipeClosureFromText } from './gate-recipe-key.mjs';

const candidate = (process.env.JUST_PROBE_BIN || '').trim();
const onPath = spawnSync('bash', ['-c', 'command -v just'], { encoding: 'utf8' });
const JUST = candidate ? resolve(candidate) : (onPath.status === 0 ? onPath.stdout.trim() : null);
const skip = JUST ? false : 'just is not installed and JUST_PROBE_BIN is unset';

// The probed binary is the only `just` the fixtures can reach: it is first on PATH under that name,
// so a recipe's nested `just` call is the candidate's own lookup, never the installed one's.
let binDir = null;
if (JUST) {
  binDir = mkdtempSync(join(tmpdir(), 'just-admission-bin-'));
  symlinkSync(JUST, join(binDir, 'just'));
  process.on('exit', () => rmSync(binDir, { recursive: true, force: true }));
}
// No JUST_* variable, as the recipe key requires of a gate's environment.
const env = {
  ...Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('JUST_'))),
  PATH: [binDir, '/usr/bin', '/bin'].filter(Boolean).join(':'),
};

const run = (args, cwd) => spawnSync(join(binDir, 'just'), args, { cwd, env, encoding: 'utf8', timeout: 10000, killSignal: 'SIGKILL' });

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
  // The recipe key hashes the trimmed line verbatim; a prerelease suffix is a version like any other.
  assert.match(r.stdout.trim(), /^just \S+$/);
});

test('the just on PATH is admitted (skipped when probing a candidate)', { skip: skip || (candidate ? 'probing a candidate' : false) }, () => {
  const version = run(['--version']).stdout.trim();
  assert.ok(ADMITTED_JUST.includes(version), justPinMismatch(version));
});

test('a nested just call runs the recipe of the justfile in its directory, not a parent one', { skip }, t => {
  const root = tree(t, {
    justfile: 'helper:\n    @echo parent\n',
    'child/justfile': 'start:\n    just helper\nhelper:\n    @echo child\n',
  });
  const child = join(root, 'child');
  const r = run(['--justfile', join(child, 'justfile'), '--working-directory', child, 'start'], child);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout.trim(), 'child');
});

test('name lookup is case-insensitive and takes a leading dot, as the found-justfile count assumes', { skip }, t => {
  for (const name of ['Justfile', '.justfile', 'JUSTFILE']) {
    const root = tree(t, { [`d/${name}`]: 'helper:\n    @echo found\n' });
    const r = run(['helper'], join(root, 'd'));
    assert.equal(r.status, 0, `${name}: ${r.stderr}`);
    assert.equal(r.stdout.trim(), 'found', name);
  }
});

test('beside any name the gate counts, no other file name is preferred (the gate counts only /^\\.?justfile$/i)', { skip }, t => {
  // A name the gate does not count, which a later just could accept: if one were chosen over the
  // counted file, the gate would inventory one file and the nested call would run another. Each
  // competitor is tried beside every counted spelling, since precedence need not be uniform.
  for (const counted of ['justfile', 'Justfile', '.justfile', 'JUSTFILE']) {
    for (const other of ['justfile.just', '.justfile.just', 'Justfile.just', 'justfile.txt', 'main.just', 'mod.just']) {
      const root = tree(t, { [`d/${counted}`]: 'helper:\n    @echo counted\n', [`d/${other}`]: 'helper:\n    @echo other\n' });
      const r = run(['helper'], join(root, 'd'));
      assert.equal(r.status, 0, `${counted} beside ${other}: ${r.stderr}`);
      assert.equal(r.stdout.trim(), 'counted', `${counted} beside ${other}`);
    }
  }
});

const FIXTURE = [
  'set shell := ["bash", "-c"]',
  'root := justfile_directory()',
  'alias b := build',
  '',
  'build mode="debug": dep',
  '    echo {{ root }} {{ mode }}',
  '    just helper',
  '',
  'dep:',
  '    echo dep',
  '',
  'helper:',
  '    echo helper',
  '',
  'via-default target=`just other`:',
  '    echo {{ target }}',
  '',
  'other:',
  '    echo other',
  '',
  'unrelated:',
  '    echo unrelated',
  '',
].join('\n');

test('the production reader closes the same recipes over the probed just\'s dump', { skip }, () => {
  const closure = recipe => recipeClosureFromText(FIXTURE, recipe, { env, justBin: join(binDir, 'just') });
  // Dependencies and a nested call in a recipe body, read from the dump's body fragments.
  const build = closure('build');
  assert.equal(build.why, undefined, build.why);
  assert.deepEqual(Object.keys(build.members), ['build', 'dep', 'helper']);
  assert.equal(build.programs.nestedJust, true);
  // A nested call in a parameter's default expression, read from the dump's parameters.
  const viaDefault = closure('via-default');
  assert.equal(viaDefault.why, undefined, viaDefault.why);
  assert.deepEqual(Object.keys(viaDefault.members), ['other', 'via-default']);
  // The same call beside a literal body: the default must still be read as a nested call the
  // inventory cannot resolve, so the recipe is named unresolved (observed on just 1.58.0).
  const literal = recipeClosureFromText(
    'via-default target=`just other`:\n    echo literal\n\nother:\n    echo other\n', 'via-default',
    { env, justBin: join(binDir, 'just') });
  assert.equal(literal.why, undefined, literal.why);
  assert.deepEqual(Object.keys(literal.members), ['other', 'via-default']);
  assert.deepEqual(literal.programs.unresolved, ['via-default']);
  assert.equal(literal.programs.nestedJust, false);
  // What the reader leaves unresolved in the main fixture, as observed on just 1.58.0.
  assert.deepEqual(build.programs.unresolved, ['build', 'build: unresolved command echo', 'justfile setting shell']);
});

test('the JSON dump has the top-level shape gate-recipe-key.mjs reads', { skip }, t => {
  const root = tree(t, { justfile: FIXTURE });
  const r = run(['--justfile', join(root, 'justfile'), '--working-directory', root, '--dump', '--dump-format', 'json'], root);
  assert.equal(r.status, 0, r.stderr);
  const dump = JSON.parse(r.stdout);
  for (const key of ['recipes', 'settings', 'aliases', 'assignments', 'first']) assert.ok(Object.hasOwn(dump, key), `dump lacks ${key}`);
  assert.equal(dump.first, 'build');
  assert.equal(dump.aliases.b.target, 'build');
  assert.ok(Object.hasOwn(dump.assignments, 'root'));
  assert.deepEqual(dump.settings.shell, { command: 'bash', arguments: ['-c'] });
});
