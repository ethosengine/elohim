import test from 'node:test';
import assert from 'node:assert/strict';
import { collaboration, stationAlerts } from './sprint-alerts.mjs';
import { monitor } from './sprint.mjs';
import { inbox, invokingThread, notify, wait } from './sprint-wait.mjs';

const row = { address: 'h/work', action: 'blocked', waitingOn: ['h/base (open)'], contributions: [], peers: [] };
const view = (changes = {}, items = [], unavailable = []) => ({
  sprint: { stations: [{ ...row, ...changes }] }, builds: { items }, unavailable,
});
const delta = (a, b) => collaboration(b.sprint, b.builds, a).changes;
const event = { id: 'e/project/abc', kind: 'verify', historical: false };
const empty = view();

test('a fresh reader sees pending work, later reads surface only changes', () => {
  const a = view({ action: 'review' }, [event]);
  const initial = collaboration(a.sprint, a.builds);
  assert.deepEqual(initial.items.map(i => i.kind), ['verify', 'review']);
  assert.deepEqual(initial.changes, []);
  assert.deepEqual(delta(a, a), []);
  const b = view({ action: 'accepted' }, [{ ...event, kind: 'sibling-verdict', historical: true }]);
  assert.deepEqual(delta(a, b).map(i => i.kind), ['sibling-verdict', 'accepted']);
  assert.deepEqual(delta(b, b), []);
  assert.deepEqual(delta(empty, view({}, [{ ...event, kind: 'expired', historical: true }])), []);
});

test('only clearing every dependency into available work offers the station', () => {
  for (const action of ['uncommitted', 'held', 'coordinate', 'claimed']) {
    assert.deepEqual(delta(empty, view({ action, waitingOn: [] })), []);
  }
  const ready = view({ action: 'available', waitingOn: [] });
  assert.match(delta(empty, ready)[0].summary, /h\/base/);
  assert.deepEqual(delta(ready, ready), []);
});

test('peer testimony and stale presence never award acceptance or transfer the claim', () => {
  const peer = { bound: true, claimed: true, device: 'sibling', store: 'a', lines: ['claimed'] };
  const a = view({ action: 'coordinate', freshClaim: true, peers: [peer] });
  const b = view({ action: 'coordinate', freshClaim: false, peers: [peer] });
  assert.equal(delta(a, b)[0].kind, 'check-presence');
  const c = view({ action: 'coordinate', peers: [{ ...peer, claimed: false, lines: ['accepted'] }] });
  assert.deepEqual(delta(b, c).map(i => i.kind), ['peer-update']);
  const old = view({ action: 'revalidate', contributions: [{ latest: true, session: 'prior' }] });
  assert.equal(stationAlerts(old.sprint)[0].owner, 'prior');
  assert.deepEqual(delta(old, old), []);
});

test('a temporary outage cannot consume a transition or replay the backlog', async () => {
  const a = view({}, [event]);
  const next = view({ action: 'available', waitingOn: [] }, [event]);
  const sequence = [a, null, view({}, [], ['peer intents']), a, next];
  const read = async () => {
    if (!sequence.length) assert.fail('wait ran past first change');
    const current = sequence.shift();
    if (!current) throw new Error('offline');
    return current;
  };
  const out = await monitor('wait', new AbortController().signal, assert.fail, read, async () => {
    assert.ok(sequence.length);
  });
  assert.deepEqual(out.items.map(i => i.kind), ['unblocked']);
});

test('inbox uses only the session reader dedicated to this wait', async () => {
  const calls = [];
  const result = await inbox({ root: '/root', epr: '/candidate' }, async (cmd, args) => {
    calls.push([cmd, ...args]);
    return { stdout: calls.length === 1 ? 'session=native runtime=codex' : 'UNTRUSTED' };
  });
  assert.equal(result.notice, 'UNTRUSTED');
  assert.deepEqual(calls[1], ['/root/genesis/agentic/bin/berth', 'inbox', '--session', 'native',
    '--reader', 'sprint-wait', '--wait']);
});

test('one Codex callback targets the invoking UUID and never embeds inbox or station content', async () => {
  const thread = '12345678-1234-1234-1234-123456789012';
  assert.throws(() => invokingThread({}));
  const calls = [];
  const exec = async (cmd, args) => { calls.push([cmd, ...args]); return { stderr: 'resume failed' }; };
  const status = await notify(thread, { kind: 'inbox', notice: 'UNTRUSTED' }, exec);
  assert.match(status, /resume unconfirmed/);
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].slice(0, 5), ['codex', 'queue', '--thread', thread, '--message']);
  assert.doesNotMatch(calls[0].join(' '), /UNTRUSTED/);
  await assert.rejects(notify(thread, { kind: 'jenkins', job: 'a\nb', build: 1, result: 'SUCCESS' }, exec));
  assert.equal(calls.length, 1);
  await assert.rejects(wait(['inbox', 'other-session'], {}, assert.fail));
});

test('an unrelated unavailable verdict reader cannot mask a fresh verification or a new Use', async () => {
  const receipt = { kind: 'use', id: 'use/receipt', historical: true };
  const partial = view({}, [event, receipt], ['sibling verdicts']);
  const sequence = [empty, partial];
  const out = await monitor('wait', new AbortController().signal, assert.fail, async () => sequence.shift(),
    async () => assert.ok(sequence.length));
  assert.deepEqual(out.items.map(i => i.kind), ['verify', 'use']);
  assert.deepEqual(delta(partial, partial), []);
});

test('a new technical review wakes a contributor even while the station stays in review', () => {
  const review = ids => view({ action: 'review', contributions: [{ latest: true,
    evidence: { commitment: 'claim', fulfillments: ['work'], technical_reviews: ids } }] });
  assert.equal(delta(review([]), review(['changes-requested']))[0].kind, 'review');
  assert.deepEqual(delta(review(['changes-requested']), review(['changes-requested'])), []);
});
