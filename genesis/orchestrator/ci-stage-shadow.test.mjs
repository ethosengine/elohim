import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { observe, stages } from './ci-stage-shadow.mjs';

test('covers every unconditional declarative stage', () => {
  const file = readFileSync(new URL('./Jenkinsfile', import.meta.url), 'utf8');
  const blocks = file.split(/^\s*stage\s*\(\s*['"]([^'"]+)['"]\s*\)\s*\{/m);
  const unconditional = [];
  for (let i = 1; i < blocks.length; i += 2) {
    if (!/\bwhen\s*\{/.test(blocks[i + 1].split(/\bsteps\s*\{/)[0])) unconditional.push(blocks[i]);
  }
  assert.deepEqual(unconditional, stages);
  const wrapper = readFileSync(new URL('./rust-style-ci.sh', import.meta.url), 'utf8');
  for (const name of stages) assert.ok(wrapper.includes("'" + name + "'"));
  assert.match(file, /stageComparison\(false\)[\s\S]*sh 'bash genesis\/orchestrator\/rust-style-ci.sh'[\s\S]*stageComparison\(true\)/);
});

const head = 'a'.repeat(40);
const base = 'b'.repeat(40);
const env = { JOB_NAME: 'ci/dev', GIT_COMMIT_FULL: head, BUILD_NUMBER: '8', STAGE_PRIOR: '7' };
const run = (cmd, ...args) => cmd !== 'git' ? cmd : args.at(-1).startsWith('HEAD') ? head : base;
let receipt;
observe({ ...env, BUILD_NUMBER: '7' }, base, run, () => '', data => { receipt = data; });
const replay = (read = () => receipt, exec = run, baseline = base, vars = env) =>
  observe(vars, baseline, exec, read, () => { throw Error('no storage'); });
const runs = lines => {
  assert.equal(lines.length, 5);
  assert.ok(lines.every(line => line.includes('would-run')));
};

test('only identical paid comparisons predict a skip', () => {
  const lines = replay();
  assert.match(lines[2], /would-skip reason=paid-comparison evidence=[a-f0-9]{64} paid=7$/);
  assert.equal(lines.filter(line => line.includes('would-skip')).length, 1);
  assert.deepEqual(replay(undefined, run, base, { ...env, CI_STAGE_SHADOW: 'off' }), []);
});

test('missing, stale, interrupted, foreign and malformed observations fail open to execution', () => {
  for (const value of ['', '{', 'null', '{}', ...[
    { version: 2 }, { job: 'other' }, { build: '6' }, { result: 'ABORTED' }, { key: null },
  ].map(change => JSON.stringify({ ...JSON.parse(receipt), ...change }))]) runs(replay(() => value));
  const fail = () => { throw Error('service down'); };
  runs(replay(fail));
  runs(replay(undefined, fail));
  runs(replay(undefined, run, 'c'.repeat(40)));
  runs(replay(undefined, run, base, { ...env, STAGE_PRIOR: '' }));
  runs(replay(undefined, (cmd, ...args) => cmd === 'rustc' ? 'new compiler' : run(cmd, ...args)));
});
