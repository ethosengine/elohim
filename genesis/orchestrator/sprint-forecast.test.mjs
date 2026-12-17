import test from 'node:test';
import assert from 'node:assert/strict';
import { declaredInputs, inputs, forecast, fresh } from './sprint-forecast.mjs';
import { gates } from './sprint-delivery.mjs';
import { monitor } from './sprint.mjs';
import { wait, notify } from './sprint-wait.mjs';

const request = { id: 'event/project/key', project: 'a', actionable: true, summary: 'untrusted' };
const view = (items, seconds = { a: 4, b: 10 }) => forecast({
  projects: [{ name: 'a', reasons: ['source: x'] }, { name: 'b' }], seconds, builds: { items },
  delivery: { devices: [], gates: { running: [] } },
});

test('rank by cost without promoting a project overlap to evidence or permission', () => {
  const predicted = view([]);
  assert.equal(predicted.items[0].project, 'b');
  const blocked = view([{ ...request, actionable: false }]);
  assert.equal(blocked.items[1].overlap, true);
  assert.deepEqual(fresh(predicted, blocked), []);
  assert.deepEqual(fresh(blocked, view([request])), [request]);
  assert.deepEqual(fresh(view([request]), view([request], { a: 55 })), []);
  assert.deepEqual(fresh(view([request]), view([{ ...request, historical: true }])), []);
});

test('forecast callbacks are one-shot and never queue peer text', async () => {
  const event = await wait(['forecast'], {}, kind => ({ kind, items: [request] }));
  let calls = 0;
  await notify('01234567-1234-1234-1234-123456789abc', event, async (_, args) => {
    calls++;
    assert.match(args.join(' '), /sprint forecast/);
    assert.doesNotMatch(args.join(' '), /untrusted/);
    return {};
  });
  assert.equal(calls, 1);
  await assert.rejects(wait(['forecast', 'extra'], {}, () => {}));
});

test('forecast unifies range, staged and working changes, and declared work', () => {
  const result = inputs('/missing', [{ writes: ['x', 'src/*', '../bad', '.worktrees/elsewhere/**'] }],
    (_, [verb]) => verb === 'diff' ? 'x\ny\n' : ' M z\0?? new file\0');
  assert.deepEqual(result.paths, ['x', 'y', 'z', 'new file', 'src/*']);
  assert.deepEqual(result.unavailable, ['unsupported path']);
});

test('declared input shadow tracks scripts, files and deletions, excludes unrelated documentation', () => {
  const p = { name: 'test', manifestPath: './manifest', inputs: { sources: ['tools/**'], buildProcess: ['run@func'] } };
  const files = ['manifest','justfile','genesis/orchestrator/run-local-gate.sh','genesis/orchestrator/gate-runner.mjs',
    'tools/x','run','other.md'].map(path => ({ path, oid: '1', mode: '100644' }));
  const change = path => files.map(e => e.path === path ? { ...e, oid: '2' } : e);
  const key = declaredInputs(p, files);
  assert.equal(key.reusable, false);
  assert.deepEqual(declaredInputs(p, change('other.md')), key);
  for (const path of ['tools/x', 'run', 'justfile']) assert.notDeepEqual(declaredInputs(p, change(path)), key);
  assert.notDeepEqual(declaredInputs(p, files.filter(e => e.path !== 'tools/x')), key);
  assert.equal(declaredInputs(p, files.slice(1)), null);
});

test('only executed gates started after a failure count as post-failure work', () => {
  const data = gates([{ events: [{ kind: 'run-open', run: 'r' }, { kind: 'gate-start', project: 'a' },
    { kind: 'failure' }, { kind: 'gate-verdict', project: 'a', verdict: { exit: 1, seconds: 12 } },
    { kind: 'gate-start', project: 'b' }, { kind: 'gate-verdict', project: 'b',
      verdict: { exit: 0, seconds: 3, reuseReason: 'dirty inputs' } },
    { kind: 'gate-verdict', project: 'c', verdict: { exit: 0, seconds: 0, reused: true } }] }]);
  assert.deepEqual(data.executions.map(e => e.afterFailure), [true, false]);
  assert.equal(data.executions[0].reason, 'dirty inputs');
});

test('a new expensive forecast wakes once for coordination, never for mere cost changes', () => {
  const before = view([]);
  const after = view([], { a: 700 });
  assert.deepEqual(fresh(before, after), []);
  before.items = before.items.filter(i => i.project !== 'a');
  assert.deepEqual(fresh(before, after).map(i => i.kind), ['coordinate']);
  before.unavailable.push('affected projects');
  assert.deepEqual(fresh(before, after), []);
});

test('a graph outage preserves the last complete prediction across recovery', async () => {
  const baseline = view([]);
  baseline.items = baseline.items.filter(row => row.project !== 'a');
  const sequence = [baseline, { items: [], unavailable: ['affected projects'] }, view([], { a: 683 })];
  const result = await monitor('wait-forecast', new AbortController().signal, () => {},
    async () => ({ sprint: { stations: [] }, builds: { items: [] }, unavailable: [] }),
    async () => assert.ok(sequence.length, 'missed the transition'), () => sequence.shift());
  assert.deepEqual(result.items.map(row => row.project), ['a']);
});
