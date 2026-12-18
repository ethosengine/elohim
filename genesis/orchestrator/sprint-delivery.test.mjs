import assert from 'node:assert/strict';
import test from 'node:test';
import { devices, gates, render, settlements, shadow } from './sprint-delivery.mjs';

test('a partition never borrows the local capacity reading or makes a silent device available', () => {
  const status = { device: 'self', devices: [{ device: 'a', silent: true }, { device: 'b', silent: false }] };
  const rows = devices(status, { verdict: 'refuse', seats: 1, builds: [{}] });
  assert.deepEqual(rows.map(d => [d.exchange, d.cargo]),
    [['local', 'refuse'], ['silent', 'unknown'], ['exchanging', 'unknown']]);
  const text = render({ devices: rows, unavailable: [{ source: 'presence', reason: 'timeout' }] });
  assert.match(text, /presence \(timeout\)/);
  assert.match(text, /Reuse · unknown/);
});

test('an interrupted run retires its owner but retains observed successful reuse', () => {
  const events = [{ kind: 'run-open', run: 'r', session: 's' },
    { kind: 'gate-start', project: 'a' }, { kind: 'gate-start', project: 'b' },
    { kind: 'gate-verdict', project: 'b', verdict: { reused: true, exit: 0 } },
    { kind: 'gate-verdict', project: 'c', verdict: { reused: true, exit: 1 } }];
  assert.deepEqual(gates([{ events, outcome: 'running' }]).running, [{ project: 'a', owner: 's', run: 'r' }]);
  const result = gates([{ events, outcome: 'interrupted' }]);
  assert.deepEqual(result.running, []);
  assert.deepEqual(result.reused.map(r => r.project), ['b']);
});

test('a missing release or a mismatched remote tip is never a settled landing', () => {
  const line = '2026-12-17T02:41:32Z settle ' + 'a'.repeat(40) + ' landed dev=aaaaaaaaaaaa tool=brit held=6s released=ok';
  assert.equal(settlements([line, line.replace('=ok', '=failed'), line.replace('dev=a','dev=b')].join('\n')).length, 1);
});

test('counterfactual selection, style parity and input movement cannot turn into observed savings', () => {
  const result = shadow([
    '[gate] recipe-select (shadow): justfile changed since abc; today 7, recipe-scoped 4; added: none',
    '[rust-style-shadow] sdk: v1=0 prepared-v2=0 verdict=match',
    '[rust-style-shadow] sdk: v1=0 prepared-v2=1 verdict=different',
    '[gate] sdk inputs (shadow): since abc the step fingerprints moved under all (s) and are unchanged under sources',
  ].join('\n'));
  assert.deepEqual(result, { selections: [{ today: 7, scoped: 4 }], styleMatched: 1, styleDiffered: 1, stableSources: ['sdk'] });
});
