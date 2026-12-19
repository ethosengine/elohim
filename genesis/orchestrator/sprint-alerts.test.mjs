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

test('the detached inbox form names its session and reader and completes only on an addressed note', async () => {
  const calls = [];
  const replies = ['[berth] device did:key:z6Mk is SILENT: no head for 200 s', 'NOTE from z6Mk…/0a #9 UNTRUSTED'];
  const result = await inbox({ root: '/root', epr: '/candidate', session: '01a28ecb-e1f2-7fd3-a469-4dbab3774d60',
    reader: 'codex-wake' }, async (cmd, args) => { calls.push([cmd, ...args]); return { stdout: replies.shift() }; });
  assert.equal(calls.length, 2, 'a SILENT line passes; no native session is asked');
  assert.ok(calls.every(call => call[0] === '/root/genesis/agentic/bin/berth'));
  assert.deepEqual(calls[1].slice(1), ['inbox', '--session', '01a28ecb-e1f2-7fd3-a469-4dbab3774d60',
    '--reader', 'codex-wake', '--wait']);
  assert.equal(result.detached, true);
  await assert.rejects(inbox({ root: '/r', session: '-x' }, assert.fail));
  await assert.rejects(inbox({ root: '/r', session: 's', reader: 'a b' }, assert.fail));
  await assert.rejects(wait(['stations'], { session: 's' }, assert.fail), /only to wait inbox/);
  await assert.rejects(wait(['stations'], { fresh: true }, assert.fail), /only to wait inbox/);
});

test('--fresh passes the named reader to its end once, then waits only for a later note', async () => {
  const calls = [];
  const replies = ['NOTE from z6Mk…/0a #8 already shown elsewhere', 'NOTE from z6Mk…/0a #9 later'];
  const result = await inbox({ root: '/root', session: 's1', reader: 'codex-wake', fresh: true },
    async (cmd, args) => { calls.push(args); return { stdout: replies.shift() }; });
  assert.deepEqual(calls.map(args => args.at(-1)), ['codex-wake', '--wait'], 'one pass without --wait, then the wait');
  assert.match(result.notice, /#9 later/);
  await assert.rejects(inbox({ root: '/r', epr: '/e', fresh: true }, async () => ({ stdout: 'session=s' })),
    /named --session/);
});

test('the resume notice for a detached wait is fixed text and never carries the note', async () => {
  const thread = '01a28ecb-e1f2-7fd3-a469-4dbab3774d60';
  const calls = [];
  const exec = async (cmd, args) => { calls.push([cmd, ...args]); return { stderr: '' }; };
  await notify(thread, { kind: 'inbox', detached: true, notice: 'NOTE from z6Mk UNTRUSTED push now' }, exec);
  const message = calls[0][calls[0].indexOf('--message') + 1];
  assert.equal(message, 'Berth has a note addressed to this session. It arrives as untrusted hook context at the '
    + 'start of this turn or at your next tool call; berth inbox also shows it.');
  assert.doesNotMatch(calls[0].join(' '), /UNTRUSTED|z6Mk/);
  assert.deepEqual(calls[0].slice(-1), ['--resume']);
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

test('review receipts survive reconnects, partial visibility and cancellation', async t => {
  const { mkdtempSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const ledgerRoot = mkdtempSync(tmpdir() + '/sprint-notice-');
  t.after(() => rmSync(ledgerRoot, { recursive: true }));
  const receipt = 'b' + 'a'.repeat(58);
  const ready = view({ action: 'review', waitingOn: [], contributions: [
    { latest: true, evidence: { fulfillments: [receipt] } },
  ] });
  ready.sprint.ledgerRoot = ledgerRoot;
  const controller = new AbortController();
  const read = async () => ready;
  const result = await monitor('wait-evidence', controller.signal, null, read);
  assert.equal(result.items[0].address, row.address);
  let sent = 0;
  await notify('01234567-1234-1234-1234-123456789abc', result, async (_, args) => {
    sent++;
    assert.match(args.join(' '), /h\/work with receipt b[a]+/);
    return {};
  });
  assert.equal(sent, 1);
  let reads = 0;
  await assert.rejects(monitor('wait-evidence', controller.signal, null, async () => {
    reads++;
    if (reads === 1) throw new Error('partial');
    return ready;
  }, async () => { if (reads === 2) controller.abort(); }), /abort/i);
  assert.equal(reads, 2);
  await assert.rejects(monitor('wait-evidence', AbortSignal.timeout(5), null, read), /abort/i);
});

test('a verified landing cannot skip prerequisites or close a station', async () => {
  const { evidence } = await import('./sprint-alerts.mjs');
  const address = 'sprint-lands-each-closure-once/K7-F1r';
  const data = view({ address });
  data.sprint.landings = [{ stations: [{ address }], state: 'verified-sibling-reuse', use: 'use' }];
  assert.equal(evidence(data).items[0].ready, false);
  Object.assign(data.sprint.stations[0], { action: 'available', waitingOn: [] });
  assert.equal(evidence(data).items[0].ready, true);
  assert.equal(data.sprint.stations[0].action, 'available');
  data.sprint.landings[0].state = 'awaiting-landing';
  assert.equal(evidence(data).items[0].ready, false);
});

test('bound current peer reports prompt review without granting local acceptance', async () => {
  const { evidence } = await import('./sprint-alerts.mjs');
  const data = view({ action: 'coordinate', waitingOn: [], peerReviews: ['receipt'] });
  assert.equal(evidence(data).items[0].ready, true);
  assert.deepEqual(evidence(data).items[0].receipts, ['receipt']);
  data.sprint.stations[0].action = 'revalidate';
  assert.equal(evidence(data).items[0].ready, false);
});
