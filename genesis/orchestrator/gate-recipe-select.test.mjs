import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  SELECT_BUDGET, recipeSelectBudgetExhausted, recipeSelectProjects, recipeSelectSpawn, recipeSelectionRanges,
  resetRecipeSelectBudget, withPrivateSelectBudget,
} from './gate-recipe-select.mjs';
import { recipeClosureAt } from './gate-recipe-key.mjs';

const project = (name, kind = 'root-just') => ({
  name, dir: name, inputs: { sources: [], buildProcess: [] }, steps: [],
  run: { kind, recipe: kind === 'root-just' ? `_gate-${name}` : name },
});

function scene(mode = 'shadow', overrides = {}) {
  const keep = { ...project('keep'), reasons: ['buildProcess: justfile'] };
  const drop = { ...project('drop'), reasons: ['buildProcess: justfile'] };
  const source = { ...project('source'), reasons: ['source: justfile'] };
  const nonroot = { ...project('nonroot', 'just'), reasons: ['buildProcess: justfile'] };
  const added = project('added');
  const unknown = project('unknown');
  const reader = project('reader');
  const orchestrator = project('orchestrator', 'just');
  const untouched = project('untouched', 'just');
  const projects = [keep, drop, source, nonroot, added, unknown, reader, orchestrator, untouched];
  const today = [keep, drop, source, nonroot];
  const digests = {
    '_gate-keep': ['a', 'b'],
    '_gate-drop': ['same', 'same'],
    '_gate-source': ['same', 'same'],
    '_gate-added': ['c', 'd'],
    '_gate-unknown': [{ why: 'base cannot be read' }, 'z'],
    '_gate-reader': ['same', 'same'],
  };
  const lines = [];
  let closureCalls = 0;
  let holderCalls = 0;
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today,
    registry: new Map(projects.map(value => [value.name, value])),
    env: { GATE_RECIPE_SELECT: mode },
    ranges: [{ base: 'base123456789', head: 'head123456789' }],
    run: () => ({ status: 0, stdout: '' }),
    budgetExhausted: () => false,
    closureAt: (_root, commit, recipe) => {
      closureCalls++;
      const value = digests[recipe]?.[commit.startsWith('base') ? 0 : 1] ?? 'same';
      return typeof value === 'object' ? value : { digest: value };
    },
    holder: value => {
      holderCalls++;
      return ['reader', 'orchestrator'].includes(value.name) ? { holder: 'fixture read set' } : {};
    },
    log: line => lines.push(line),
    ...overrides,
  });
  return { result, today, lines, closureCalls, holderCalls };
}

test('shadow returns today byte-for-byte while reporting the recipe-scoped set', () => {
  const { result, today, lines } = scene('shadow');
  assert.strictEqual(result, today);
  assert.deepEqual(result.map(value => value.name), ['keep', 'drop', 'source', 'nonroot']);
  assert.match(lines[0], /today 4, recipe-scoped 7/);
});

test('add enforces every addition and never drops a today project', () => {
  const { result } = scene('add');
  assert.deepEqual(result.map(value => value.name),
    ['keep', 'drop', 'source', 'nonroot', 'added', 'unknown', 'reader', 'orchestrator']);
});

test('on returns R: recipe-only unchanged roots drop, additions enter, non-root gates stay untouched', () => {
  const { result } = scene('on');
  assert.deepEqual(result.map(value => value.name),
    ['keep', 'source', 'nonroot', 'added', 'unknown', 'reader', 'orchestrator']);
  assert.ok(!result.some(value => value.name === 'untouched'));
});

test('unknown at either closure end selects fail-safe', () => {
  for (const [before, after, why] of [
    [{ why: 'base missing' }, { digest: 'x' }, 'base missing'],
    [{ digest: 'x' }, { why: 'head missing' }, 'head missing'],
  ]) {
    const gate = project('mystery');
    const lines = [];
    const result = recipeSelectProjects({
      root: '/fixture', changedFiles: ['justfile'], today: [], registry: new Map([[gate.name, gate]]),
      env: { GATE_RECIPE_SELECT: 'on' }, ranges: [{ base: 'base', head: 'head' }],
      run: () => ({ status: 0 }), budgetExhausted: () => false, holder: () => ({}),
      closureAt: (_root, commit) => commit === 'base' ? before : after,
      log: line => lines.push(line),
    });
    assert.deepEqual(result.map(value => value.name), ['mystery']);
    assert.match(lines[0], new RegExp(`mystery \\(unknown: ${why}\\)`));
  }
});

test('an exhausted selection budget selects remaining root-just gates fail-safe', () => {
  const gate = project('budgeted');
  const lines = [];
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today: [], registry: new Map([[gate.name, gate]]),
    env: { GATE_RECIPE_SELECT: 'on' }, ranges: [{ base: 'base', head: 'head' }],
    run: () => ({ status: 0 }), budgetExhausted: () => true, holder: () => ({}),
    closureAt: () => { throw new Error('closure must not run after budget exhaustion'); },
    log: line => lines.push(line),
  });
  assert.deepEqual(result.map(value => value.name), ['budgeted']);
  assert.match(lines[0], /budgeted \(unknown: the selection budget is spent\)/);
});

test('several pushed refs union recipe-selected gates', () => {
  const left = project('left');
  const right = project('right');
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today: [],
    registry: new Map([[left.name, left], [right.name, right]]),
    env: { GATE_RECIPE_SELECT: 'on' },
    ranges: [{ base: 'base-a', head: 'head-a' }, { base: 'base-b', head: 'head-b' }],
    run: () => ({ status: 0 }), budgetExhausted: () => false, holder: () => ({}),
    closureAt: (_root, commit, recipe) => ({
      digest: recipe === '_gate-left'
        ? (commit === 'head-a' ? 'left-moved' : 'left')
        : (commit === 'head-b' ? 'right-moved' : 'right'),
    }),
    log: () => {},
  });
  assert.deepEqual(result.map(value => value.name), ['left', 'right']);
});

test('an audited or declared holder selects with the reads-the-justfile reason', () => {
  const { result, lines } = scene('on');
  assert.ok(result.some(value => value.name === 'reader'));
  assert.ok(result.some(value => value.name === 'orchestrator'));
  assert.match(lines[0], /reader \(reads the justfile\)/);
  assert.match(lines[0], /orchestrator \(reads the justfile\)/);
});

test('a pushed ref uses its destination tip, not the integration base', () => {
  let integrations = 0;
  const asked = [];
  const ranges = recipeSelectionRanges({
    root: '/fixture',
    env: { GATE_PUSH_REFS: 'refs/heads/dev pushed destination' },
    run: (_bin, args) => { asked.push(args); return { status: 0, stdout: 'destination\n' }; },
    integrationBase: () => { integrations++; return 'integration'; },
  });
  assert.deepEqual(ranges, [{ base: 'destination', head: 'pushed', ref: 'refs/heads/dev', fallback: null }]);
  assert.equal(integrations, 0);
  assert.deepEqual(asked[0], ['rev-parse', '--verify', '--quiet', 'destination^{commit}']);
});

test('outside a push the comparison is the integration base against HEAD', () => {
  const ranges = recipeSelectionRanges({
    root: '/fixture', env: {}, head: 'HEAD', run: () => { throw new Error('no ref read'); },
    integrationBase: (_root, head) => head === 'HEAD' ? 'integration' : null,
  });
  assert.deepEqual(ranges, [{ base: 'integration', head: 'HEAD' }]);
});

test('a recipe changed and restored inside one push is unchanged at the ruled endpoints', () => {
  const gate = { ...project('restored'), reasons: ['buildProcess: justfile'] };
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today: [gate], registry: new Map([[gate.name, gate]]),
    env: { GATE_RECIPE_SELECT: 'on' }, ranges: [{ base: 'destination', head: 'pushed' }],
    run: () => ({ status: 0 }), budgetExhausted: () => false, holder: () => ({}),
    closureAt: () => ({ digest: 'restored' }), log: () => {},
  });
  assert.deepEqual(result, []);
});

test('a new ref falls back to the integration base and the line says so', () => {
  const gate = { ...project('same'), reasons: ['buildProcess: justfile'] };
  const lines = [];
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today: [gate], registry: new Map([[gate.name, gate]]),
    env: { GATE_RECIPE_SELECT: 'on', GATE_PUSH_REFS: `refs/heads/new pushed ${'0'.repeat(40)}` },
    run: () => ({ status: 1, stdout: '' }), budgetExhausted: () => false,
    integrationBase: () => 'integration123456', holder: () => ({}),
    closureAt: () => ({ digest: 'same' }), log: line => lines.push(line),
  });
  assert.deepEqual(result, []);
  assert.match(lines[0], /fallback: refs\/heads\/new uses integration base integrati \(new ref\)/);
});

test('off prints nothing and computes nothing', () => {
  let work = 0;
  const today = [project('today')];
  const result = recipeSelectProjects({
    root: '/fixture', changedFiles: ['justfile'], today, registry: new Map(),
    env: { GATE_RECIPE_SELECT: 'off', GATE_PUSH_REFS: 'refs/heads/dev p d' },
    spawn: () => { work++; }, run: () => { work++; }, closureAt: () => { work++; },
    holder: () => { work++; }, integrationBase: () => { work++; }, log: () => { work++; },
  });
  assert.strictEqual(result, today);
  assert.equal(work, 0);
});

test('the line names moved, unknown, reads, and unchanged reasons', () => {
  const { lines } = scene('shadow');
  assert.match(lines[0], /added: .*added \(recipe moved\).*unknown \(unknown: base cannot be read\).*reader \(reads the justfile\)/);
  assert.match(lines[0], /dropped: drop \(recipe unchanged\)/);
  assert.match(lines[0], /kept: keep \(recipe moved\).*source \(recipe unchanged\)|kept: keep \(recipe moved\)/);
});

test('selection spends its own budget, not the recipe-key shadow\'s, and a refusal is never cached', () => {
  resetRecipeSelectBudget({ totalMs: 1, callMs: 1 });
  let calls = 0;
  const slow = () => { calls += 1; const until = Date.now() + 3; while (Date.now() < until) { /* spend */ } return { status: 0, stdout: '' }; };
  const run = recipeSelectSpawn(slow);
  run('git', ['status']);
  assert.equal(recipeSelectBudgetExhausted(), true);
  const refused = run('git', ['status']);
  assert.equal(refused.error?.code, 'EBUDGET');
  assert.equal(calls, 1);
  // A refused read through recipe-key's readers leaves nothing cached for the shadow's own runner.
  const root = '/fixture-budget';
  const before = recipeClosureAt(root, 'c0ffee', '_gate-x', { run });
  assert.match(before.why, /no justfile/);
  let shadowCalls = 0;
  const shadowRun = (bin, args) => {
    shadowCalls += 1;
    if (args[0] === 'rev-parse') return { status: 0, stdout: 'blobsha\n' };
    return { status: 1, stdout: '' };
  };
  recipeClosureAt(root, 'c0ffee', '_gate-x', { run: shadowRun });
  assert.ok(shadowCalls >= 1, 'the shadow runner reads the repository itself after a refused selection read');
  resetRecipeSelectBudget();
  assert.equal(recipeSelectBudgetExhausted(), false);
  assert.deepEqual(SELECT_BUDGET, { totalMs: 5000, callMs: 2000 });
});

test('a private selection budget is spent alone, and the live one is back after it, a throw included', () => {
  resetRecipeSelectBudget();
  const spend = () => {
    resetRecipeSelectBudget({ totalMs: 0 });
    recipeSelectSpawn(() => ({ status: 0 }))('git', []);
    return recipeSelectBudgetExhausted();
  };
  assert.equal(withPrivateSelectBudget(spend), true);
  assert.equal(recipeSelectBudgetExhausted(), false);
  assert.throws(() => withPrivateSelectBudget(() => { spend(); throw new Error('cut'); }), /cut/);
  assert.equal(recipeSelectBudgetExhausted(), false);
  // And a live budget that is spent stays spent.
  spend();
  assert.equal(withPrivateSelectBudget(recipeSelectBudgetExhausted), false);
  assert.equal(recipeSelectBudgetExhausted(), true);
  resetRecipeSelectBudget();
});
