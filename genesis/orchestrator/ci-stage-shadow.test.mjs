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
const run = (cmd, ...args) => cmd !== 'git' ? cmd :
  args[0] === 'ls-tree' ? '100644 blob ' + args.at(-1) + '\tlib.rs\0' :
  args[0] === 'merge-base' ? args[1] : args.at(-1).startsWith('HEAD') ? head : base;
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
    { version: 1 }, { inputs: {} }, { job: 'other' }, { build: '6' }, { result: 'ABORTED' }, { key: null },
  ].map(change => JSON.stringify({ ...JSON.parse(receipt), ...change }))]) runs(replay(() => value));
  const fail = () => { throw Error('service down'); };
  runs(replay(fail));
  runs(replay(undefined, fail));
  runs(replay(undefined, run, 'c'.repeat(40)));
  runs(replay(undefined, run, base, { ...env, STAGE_PRIOR: '' }));
  runs(replay(undefined, (cmd, ...args) => cmd === 'rustc' ? 'new compiler' : run(cmd, ...args)));
});

test('commit and unrelated document changes retain both closures and audit identities', () => {
  const next = 'c'.repeat(40);
  const exec = (cmd, ...args) => {
    if (args[0] === 'rev-parse') return next;
    if (args[0] === 'ls-tree') {
      const blob = args.at(-1) === next ? head : base;
      return '100644 blob ' + blob + '\tlib.rs\0' + '100644 blob ' + next + '\tdocs/readme.md\0';
    }
    return run(cmd, ...args);
  };
  let archived;
  const lines = observe({ ...env, GIT_COMMIT_FULL: next, GIT_PREVIOUS_SUCCESSFUL_COMMIT: head },
    base, exec, () => receipt, data => { archived = JSON.parse(data); });
  assert.match(lines[2], /would-skip/);
  assert.deepEqual([archived.requested, archived.base, archived.effective, archived.head], [head, base, base, next]);
  assert.equal(archived.key, JSON.parse(receipt).key);
});

test('checker, policy, build inputs and settings invalidate an otherwise identical comparison', () => {
  for (const path of ['nested/.cargo/config.toml', 'nested/Cargo.lock', 'nested/.epr-meta/manifest.md',
    '.epr-meta/rust-style-policy.json', '.claude/epr-meta/policies.yaml', 'genesis/orchestrator/gate-steps.sh',
    'genesis/orchestrator/rust-style/tests/data.txt', 'genesis/orchestrator/cargo-lint.mjs']) {
    runs(replay(undefined, (cmd, ...args) => run(cmd, ...args) +
      (args[0] === 'ls-tree' ? '100644 blob ' + head + '\t' + path + '\0' : '')));
  }
  for (const name of ['RUST_STYLE_SHADOW_V2', 'CARGO_BUILD_JOBS', 'RUSTFLAGS', 'CARGO_NET_OFFLINE',
    'CARGO_PROFILE_TEST_DEBUG', 'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER']) {
    runs(replay(undefined, run, base, { ...env, [name]: '0' }));
  }
});

test('local tracked and untracked checker inputs prevent a skip', () => {
  for (const command of ['diff', 'ls-files']) {
    runs(replay(undefined, (cmd, ...args) => args[0] === command ? 'extra.rs\0' : run(cmd, ...args)));
  }
});
