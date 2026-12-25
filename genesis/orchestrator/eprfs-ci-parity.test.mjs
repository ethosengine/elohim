// The eprfs pipeline in CI builds what the device's eprfs gate builds before its tests run.
//
// `bin_build_view` (elohim/eprfs/epr-cli/tests) reads the dep-info cargo writes beside `epr`, and
// cargo writes it only when the bin is built as a top-level target. The device recipe
// (`_gate-eprfs` in the root justfile, now genesis/orchestrator/gate-eprfs.sh) got a `bins` step for that on 2026-11-17, with the test.
// The pipeline's tests stage did not, so `elohim-eprfs/dev` failed on that one test in every run
// ("no dep-info at …/target/debug/epr.d") and held the orchestrator's baseline, while every
// device gate stayed green. Found 2026-11-19 from the Jenkins log, two days later.
// This file fails in seconds when the two recipes part again.
import { PINNED_JUST } from './gate-recipe-key.mjs';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const read = rel => readFileSync(resolve(ROOT, rel), 'utf8');

/** The eprfs gate's text: the script the root justfile's `_gate-eprfs` runs (F3 slice 1). */
function gateRecipe() {
  const justfile = read('justfile');
  const start = justfile.indexOf('\n_gate-eprfs:\n');
  assert.ok(start >= 0, 'the root justfile has a _gate-eprfs recipe');
  const end = justfile.indexOf('\n\n', start + 1);
  assert.equal(justfile.slice(start, end < 0 ? undefined : end).trim(),
    '_gate-eprfs:\n    bash genesis/orchestrator/gate-eprfs.sh', 'the recipe runs the gate script and nothing else');
  return read('genesis/orchestrator/gate-eprfs.sh');
}

// A device build step runs under the fixed build PATH (native-build-path.sh, row 328). The pipeline
// records no method and has the flake's PATH, so the command after this prefix is what must be equal.
const BUILD_PATH = 'env PATH="$build_path" ';

/** The command of the recipe's `<name> -- <command>` step (gate-steps.sh's form), less BUILD_PATH. */
function gateStep(name) {
  const step = new RegExp(`^\\s*(?:::: )?${name} -- (.*?)\\s*\\\\$`, 'm').exec(gateRecipe());
  assert.ok(step, `_gate-eprfs has a "${name} --" step on one line`);
  return step[1].startsWith(BUILD_PATH) ? step[1].slice(BUILD_PATH.length) : step[1];
}

/** The pipeline's tests stage, from its name to the next stage. */
function testsStage() {
  const jenkinsfile = read('elohim/eprfs/Jenkinsfile');
  const start = jenkinsfile.indexOf("stage('Rust — tests')");
  assert.ok(start >= 0, "elohim/eprfs/Jenkinsfile has a stage named 'Rust — tests'");
  const end = jenkinsfile.indexOf('\n    stage(', start + 1);
  return jenkinsfile.slice(start, end < 0 ? undefined : end);
}

/** Shell lines of the stage that are commands: comments and blank lines dropped. */
const commands = text => text.split('\n').map(line => line.trim()).filter(line => line && !line.startsWith('#') && !line.startsWith('//'));

test('the device recipe builds epr and bin-launch as top-level targets before its tests', () => {
  const bins = gateStep('bins');
  assert.match(bins, /^cargo build\b/);
  assert.match(bins, /--bin epr\b/, 'bin_build_view reads the dep-info this build writes beside epr');
  assert.match(bins, /--bin bin-launch\b/);
  const recipe = gateRecipe();
  assert.ok(recipe.indexOf('bins -- ') < recipe.indexOf('test -- '), 'the bins step comes before the test step');
});

test('the eprfs pipeline runs the same build before cargo nextest, in the same stage', () => {
  const bins = gateStep('bins');
  const lines = commands(testsStage());
  const built = lines.indexOf(bins);
  const tested = lines.findIndex(line => line.startsWith('cargo nextest run'));
  assert.ok(tested >= 0, 'the tests stage runs cargo nextest');
  assert.ok(built >= 0,
    `the pipeline's tests stage must run the device recipe's bins step as a command of its own:\n  ${bins}\n` +
    'without it cargo writes no epr.d and bin_build_view fails in CI while every device gate is green');
  assert.ok(built < tested, 'the build comes before cargo nextest');
});

test('a comment that only mentions the build does not satisfy the check', () => {
  const bins = gateStep('bins');
  const stage = `stage('Rust — tests') {\n  # ${bins}\n  cargo nextest run --workspace\n}`;
  assert.equal(commands(stage).indexOf(bins), -1);
});

/** Every `<name> -- cargo build …` step the recipe runs before its test step, in order. */
function buildSteps() {
  const recipe = gateRecipe();
  const before = recipe.slice(0, recipe.indexOf('test -- '));
  return [...before.matchAll(/^\s*(?:::: )?([\w-]+) -- (?:env PATH="\$build_path" )?(cargo build\b.*?)\s*\\$/gm)].map(
    ([, name, command]) => ({ name, command }),
  );
}

test('every build step of the device recipe runs under the fixed build PATH', () => {
  const steps = buildSteps();
  assert.deepEqual(steps.map(step => step.name), ['bins', 'ark']);
  for (const { name } of steps) assert.ok(gateRecipe().includes(`${name} -- ${BUILD_PATH}cargo build `), name);
});

// Row 35: the device_supervise stories run a real ark and fail, naming its build command, when
// none is found. The device gate and the pipeline therefore build one the way they build epr.
test('the device recipe builds the ark the supervise stories run, and hands it to the tests', () => {
  const ark = gateStep('ark');
  assert.match(ark, /^cargo build\b/);
  assert.match(ark, /-p elohim-ark\b/);
  assert.match(ark, /--bin ark\b/);
  const recipe = gateRecipe();
  assert.ok(recipe.indexOf('ark -- ') < recipe.indexOf('test -- '), 'the ark step comes before the test step');
  assert.match(recipe, /export ARK_BIN=/, 'the recipe hands the ark it built to the test step');
});

test('every build step the device recipe runs before its tests, the pipeline runs before nextest', () => {
  const steps = buildSteps();
  assert.ok(steps.some(step => step.name === 'bins') && steps.some(step => step.name === 'ark'),
    `the recipe's build steps are ${JSON.stringify(steps.map(step => step.name))}`);
  const lines = commands(testsStage());
  const tested = lines.findIndex(line => line.startsWith('cargo nextest run'));
  assert.ok(tested >= 0, 'the tests stage runs cargo nextest');
  for (const { name, command } of steps) {
    const built = lines.indexOf(command);
    assert.ok(built >= 0 && built < tested,
      `the pipeline's tests stage must run the device recipe's ${name} step before cargo nextest:\n  ${command}`);
  }
  const exported = lines.findIndex(line => line.startsWith('export ARK_BIN='));
  assert.ok(exported >= 0 && exported < tested, 'the tests stage exports ARK_BIN before cargo nextest');
});

test('the tests stage script stays one single-quoted bash string: no apostrophe inside it', () => {
  const stage = testsStage();
  const open = stage.indexOf("--command bash -c '");
  assert.ok(open >= 0, 'the stage runs its commands through bash -c');
  const body = stage.slice(open + "--command bash -c '".length);
  const close = body.indexOf("\n              '");
  assert.ok(close >= 0, 'the bash -c string closes on its own line');
  assert.equal(body.slice(0, close).indexOf("'"), -1, 'an apostrophe would end the bash -c string early');
});

test('session fixtures parse the root justfile with the admitted just before nextest', () => {
  const stage = testsStage();
  assert.equal('just ' + stage.match(/just_version=([0-9.]+)/)?.[1], PINNED_JUST);
  const steps = ['sha256sum -c -', 'tar -xzf', 'export PATH="$just_dir:$PATH"',
    'just --version | grep -Fx "just $just_version"', 'just --justfile "$WORKSPACE/justfile" --list', 'cargo nextest run'];
  let previous = -1;
  for (const step of steps) {
    const index = stage.indexOf(step);
    assert.ok(index > previous, `missing or out of order: ${step}`);
    previous = index;
  }
});
