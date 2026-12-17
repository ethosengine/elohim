import assert from 'node:assert/strict';
import test from 'node:test';
import { opportunities } from './sprint-opportunities.mjs';

const miss = {
  event: 'bafymiss', project: 'eprfs', closure: 'a'.repeat(64), commit: 'b'.repeat(40),
  p90S: 300, announcer: 'peer', intent: 'intent', at: '1',
};
const local = { exchange: 'local', device: 'here', cargo: 'admit' };
const peer = { exchange: 'exchanging', device: 'peer' };
const delivery = { devices: [local, peer], gates: { running: [] } };
const request = { miss, verdicts: [], pending: true, stations: [{ address: 'delivery/F1' }] };
const intents = { device: 'here', standing: 'device', siblingsRead: true, store: '/main',
  intents: [], settledMisses: [], misses: [{ ...miss, carriedBy: [] }] };

function inspect({ row = request, rows = [row], status = delivery, queue = intents,
  read = async () => queue, available = () => new Set([miss.commit]), draws } = {}) {
  return opportunities({ sprint: { ledgerRoot: '/main', verificationRequests: rows, draws },
    root: '/main/worktree', epr: '/native/epr', delivery: status }, { read, available });
}

test('one peer read and one local batch expose exact work with estimates separate from actual reuse', async () => {
  let probes = 0;
  let batches = 0;
  const other = { ...miss, project: 'orchestrator' };
  const result = await inspect({
    rows: [request, request, { ...request, miss: other }],
    read(epr, root, args) {
      assert.equal(epr, '/native/epr');
      assert.equal(root, '/main');
      assert.deepEqual(args, ['intents', '--all']);
      probes++;
      return { ...intents, misses: [...intents.misses, { ...other, carriedBy: [] }] };
    },
    available(_root, commits) {
      assert.deepEqual(commits, [miss.commit]);
      batches++;
      return new Set(commits);
    },
  });
  assert.equal(probes, 1);
  assert.equal(batches, 1);
  assert.equal(new Set(result.items.map(r => r.id)).size, 2);
  assert.equal(result.items.length, 2);
  for (const item of result.items) {
    assert.equal(item.kind, 'verify');
    assert.equal(item.actionable, true);
    assert.ok(item.summary.includes(item.project + ' ' + miss.commit));
    assert.match(item.summary, /from peer .*delivery\/F1/);
    assert.equal(item.estimateSeconds, 300);
    assert.equal(item.producerSeconds, undefined);
  }
});

test('disconnected, wrong store, missing commit, busy gate and unavailable capacity fail closed', async () => {
  for (const override of [
    { queue: { ...intents, siblingsRead: false } },
    { queue: { ...intents, store: '/other' } },
    { queue: { ...intents, misses: [{ ...miss, commit: 'c'.repeat(40), carriedBy: [] }] } },
    { read() { throw new Error('no response'); } },
    { status: { ...delivery, devices: [local, { ...peer, exchange: 'silent' }] } },
    { status: { ...delivery, devices: [{ ...local, cargo: 'refuse' }, peer] } },
    { status: { ...delivery, gates: { running: [{ project: miss.project }] } } },
    { status: null },
    { available: () => new Set() },
    { available() { throw new Error('unknown'); } },
  ]) {
    const [item] = (await inspect(override)).items;
    assert.equal(item.kind, 'blocked');
    assert.equal(item.actionable, false);
  }
});

test('carry and terminal native evidence preserve identity and never offer the same work again', async () => {
  const closed = { ...request, pending: false };
  const offered = (await inspect()).items[0];
  for (const [kind, queue] of [
    ['carried', { misses: [{ ...miss, carriedBy: [{ device: 'third' }] }] }],
    ['expired', { settledMisses: [{ miss, by: 'waitUntil' }] }],
    ['completed', { settledMisses: [{ miss, by: 'landing' }] }],
    ['superseded', { intents: [{ announcer: 'peer', intent: miss.intent, state: 'superseded' }] }],
    ['withdrawn', { intents: [{ announcer: 'peer', intent: miss.intent, state: 'withdrawn' }] }],
  ]) {
    const result = await inspect({ row: kind === 'carried' ? request : closed, queue: { ...intents, misses: [], ...queue } });
    const [item] = result.items;
    assert.equal(item.id, offered.id);
    assert.equal(item.kind, kind);
    assert.equal(item.actionable, false);
    assert.equal(item.historical, kind !== 'carried');
  }
});

test('an exact sibling verdict changes the waiting item once without promising admission', async () => {
  const ownMiss = { ...miss, announcer: null };
  const row = { ...request, miss: ownMiss };
  const queue = { ...intents, misses: [{ ...ownMiss, carriedBy: [] }] };
  const [before] = (await inspect({ row, queue })).items;
  assert.equal(before.kind, 'waiting');
  const complete = { ...row, pending: false, verdicts: ['verdict'] };
  const read = async (_epr, _root, args) => {
    if (args[0] === 'intents') return { ...queue, misses: [] };
    assert.deepEqual(args, ['verdicts', '--project', miss.project, '--closure', miss.closure]);
    return [{ ...miss, success: true, device: 'peer' }];
  };
  const [after] = (await inspect({ row: complete, read })).items;
  assert.equal(after.kind, 'sibling-verdict');
  assert.equal(after.id, before.id);
  assert.match(after.summary, /admission unconfirmed/);
  assert.equal(after.actionable, false);
  const [different] = (await inspect({ row: complete, read: (_e, _r, args) =>
    args[0] === 'intents' ? queue : [{ ...miss, commit: 'd'.repeat(40), device: 'peer', success: true }] })).items;
  assert.equal(different.kind, 'completed');
  const [refused] = (await inspect({ row: complete, read: (_e, _r, args) =>
    args[0] === 'intents' ? queue : [{ ...miss, device: 'peer', success: true, derivationRefused: 'invalid' }] })).items;
  assert.match(refused.summary, /refused/);
  assert.doesNotMatch(refused.summary, /green/);
});

test('history stays bounded and a mere artifact read never claims verified installation', async () => {
  const rows = Array.from({ length: 20 }, (_, i) => ({
    miss: { ...miss, event: 'event' + i, at: String(i) }, pending: false, verdicts: [],
  }));
  const draws = { recent: [
    { kind: 'artifact', use: 'read', produce: 'producer', seconds: 6 },
    { kind: 'artifact', use: 'installed', produce: 'producer', seconds: 6, installation: 'cite' },
    { kind: 'gate', use: 'verified', produce: 'producer', seconds: 2 },
    { kind: 'gate', use: 'unmeasured', produce: 'producer', seconds: null },
  ] };
  const { items } = await inspect({ rows, draws });
  assert.equal(items.length, 11);
  assert.ok(items.every(item => item.historical && !item.actionable));
  assert.equal(items[0].event, 'event19');
  assert.match(items[8].summary, /read only/);
  assert.match(items[9].summary, /variant install/);
  assert.equal(items[10].producerSeconds, 2);
});

test('absent or malformed requests cannot reach a probe', async () => {
  const absent = await opportunities({ sprint: null });
  assert.ok(absent.unavailable.length);
  const invalid = await inspect({ row: { ...request, miss: { ...miss, commit: miss.commit + '\nHEAD' } },
    read: assert.fail, available: assert.fail });
  assert.equal(invalid.items.length, 0);
  assert.ok(invalid.unavailable.length);
});

test('a cancelled native read cannot start the commit probe or a second read', async () => {
  const controller = new AbortController();
  const sprint = { verificationRequests: [request] };
  let calls = 0;
  await assert.rejects(opportunities({ sprint, delivery, root: '/main', signal: controller.signal }, {
    read(epr, root, args, signal) {
      assert.equal(epr, 'epr');
      assert.equal(signal, controller.signal);
      calls++;
      controller.abort();
      throw signal.reason;
    },
    available: assert.fail,
  }), { name: 'AbortError' });
  assert.equal(calls, 1);
});

test('conflicting views of a single event cannot become work through row ordering', async () => {
  const other = { ...request, pending: false, verdicts: ['cid'] };
  for (const rows of [[request, other], [other, request]]) {
    const { items, unavailable } = await inspect({ rows, read: assert.fail });
    assert.deepEqual(items, []);
    assert.deepEqual(unavailable, ['conflicting verification requests']);
  }
});

test('a previously waiting request still reports its exact sibling verdict behind the history window', async () => {
  const own = { ...miss, announcer: null };
  const before = await inspect({ row: { ...request, miss: own }, queue: {
    ...intents, misses: [{ ...own, carriedBy: [] }],
  } });
  const older = { ...request, miss: own, pending: false, verdicts: ['result'] };
  const newer = Array.from({ length: 12 }, (_, i) => ({
    ...older, miss: { ...own, at: String(i + 2), event: 'new' + i, project: 'newer' },
  }));
  const sprint = { verificationRequests: [...newer, older] };
  const previousPending = new Set([before.items[0].id]);
  const { items } = await opportunities({ sprint, delivery, root: '/main', previousPending }, {
    read: (_epr, _root, args) => {
      if (args[0] === 'intents') return { ...intents, misses: [] };
      assert.equal(args[2], own.project);
      return [{ ...own, device: 'peer', success: false }];
    },
  });
  assert.equal(items[0].id, before.items[0].id);
  assert.equal(items[0].kind, 'sibling-verdict');
  assert.match(items[0].summary, /sibling red/);
  assert.equal(items.length, 9);
});
