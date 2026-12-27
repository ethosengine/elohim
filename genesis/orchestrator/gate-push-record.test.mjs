// The push record: its lines, what a basis holds, and the hook's block that makes and removes it.
// The gate's own line is tested where the gate is (gate-runner.test.mjs), the landing agent's in
// prepush-landing.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  appendPushRecord, basisClock, conflictsMode, oldDevices, parsePushRecord, peerView, reuseBasis, rosterDigest,
} from './gate-push-record.mjs';

const HOOK = readFileSync(fileURLToPath(new URL('../../.husky/pre-push.bash', import.meta.url)), 'utf8');
const BLOCK = HOOK.slice(HOOK.indexOf('# ── Push record ──'), HOOK.indexOf('# ── Push record: end ──'));
const id = letter => letter.repeat(40);
const ROW = { device: 'did:key:zB', project: 'eprfs', closure: 'c'.repeat(64), commit: id('a'), observedAt: null, seconds: 9, success: true, attestationId: 'baf1' };

function folder(t) {
  const root = mkdtempSync(join(tmpdir(), 'push-record-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return root;
}
function heads(root, value) {
  mkdirSync(join(root, '.config/epr/peer'), { recursive: true });
  writeFileSync(join(root, '.config/epr/peer/heads.json'), typeof value === 'string' ? value : JSON.stringify(value));
}
const head = (seq, foldedAt) => ({ seq, root: `r${seq}`, folded_at: foldedAt, other: 1 });

test('the switch is on for shadow and on alone', () => {
  assert.deepEqual([undefined, '', 'off', 'ON', '1', 'shadow', 'on'].map(value => conflictsMode({ GATE_CONFLICTS: value })),
    ['off', 'off', 'off', 'off', 'off', 'shadow', 'on']);
});

test('the view says what is folded of each device, and why when it cannot', t => {
  const root = folder(t);
  heads(root, { version: 1, devices: { 'did:key:zB': head(7, 1000) }, channel: { unsettled: ['x'], parts_unread: [] } });
  const { takenAt, ...view } = peerView({ env: { HOME: root } });
  assert.deepEqual(view, { devices: { 'did:key:zB': { seq: 7, root: 'r7', foldedAt: 1000 } }, unsettled: ['x'], partsUnread: [] });
  assert.ok(takenAt <= basisClock());
  assert.deepEqual(Object.keys(peerView({ env: { HOME: '/nonexistent', XDG_CONFIG_HOME: join(root, '.config') } })), Object.keys({ takenAt, ...view }), 'as epr finds it');
  heads(root, { version: 1, devices: {} });
  assert.deepEqual({ ...peerView({ env: { HOME: root } }), takenAt: 0 }, { takenAt: 0, devices: {}, unsettled: null, partsUnread: null }, 'nothing said is not "none"');
  for (const damaged of ['{"version":1,', '{"version":2,"devices":{}}']) {
    heads(root, damaged);
    assert.ok(peerView({ env: { HOME: root } }).why);
  }
  assert.match(peerView({ env: { HOME: join(root, 'none') } }).why, /ENOENT/);
  assert.match(peerView({ env: {} }).why, /no peer directory/);
  rmSync(join(root, '.config/epr/peer/heads.json'));
  spawnSync('mkfifo', [join(root, '.config/epr/peer/heads.json')]);
  assert.ok(peerView({ env: { HOME: root } }).why, 'a pipe does not hold the gate');
});

test('a device whose newest record is older than the channel allows is named', t => {
  const root = folder(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  const view = { devices: { a: { foldedAt: 0 }, b: { foldedAt: 60_000 }, c: {} } };
  assert.deepEqual(oldDevices(view, { root, now: 100_000 }), [['a', 100], ['c', NaN]]);
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ berth: { channel: { freshness_s: 30 } } }));
  assert.deepEqual(oldDevices(view, { root, now: 100_000 }).map(([did]) => did), ['a', 'b', 'c']);
  assert.deepEqual(oldDevices({ why: 'x' }, { root }), []);
});

test('a view that was taken after the rows makes no basis, nor does a row that is no verdict', () => {
  const asked = { project: 'eprfs', closure: ROW.closure, commit: id('e'), row: ROW, rowsAskedAt: 5 };
  assert.throws(() => reuseBasis({ ...asked, view: { takenAt: 6, devices: {} } }), /not older than the rows/);
  assert.throws(() => reuseBasis({ ...asked, view: {} }), /not older than the rows/);
  assert.throws(() => reuseBasis({ ...asked, view: { takenAt: 4 }, row: { ...ROW, success: 'yes' } }), /no whole verdict/);
  const { attestationId, ...facts } = ROW;
  assert.deepEqual(reuseBasis({ ...asked, view: { takenAt: 4, devices: {} } }), { v: 1, rule: 'ordinary', project: 'eprfs', closure: ROW.closure,
    commit: id('e'), row: facts, attestationId, view: { takenAt: 4, devices: {} }, roster: null, policy: null });
  assert.deepEqual(reuseBasis({ ...asked, rule: 'fence', fence: { reader: 'r' }, view: { takenAt: 4 } }).fence, { reader: 'r' });
});

test('the roster digest moves with any participant file', t => {
  const root = folder(t), at = join(root, '.eprfs/status/participants');
  assert.equal(rosterDigest(root), null);
  mkdirSync(at, { recursive: true });
  writeFileSync(join(at, 'a.jsonl'), '1\n');
  const first = rosterDigest(root);
  assert.match(first, /^[0-9a-f]{64}$/);
  writeFileSync(join(at, 'note.txt'), 'x');
  assert.equal(rosterDigest(root), first);
  writeFileSync(join(at, 'b.jsonl'), '');
  assert.notEqual(rosterDigest(root), first);
});

test('a line is appended whole or not at all, and one cut line costs only itself', t => {
  const path = join(folder(t), 'run');
  assert.throws(() => appendPushRecord(path, 'reused', 'eprfs', {}), /ENOENT/);
  assert.equal(existsSync(path), false, 'a record that is gone is not made again');
  writeFileSync(path, 'push - {"v":1}\nreused epr {"cut":');
  appendPushRecord(path, 'reused', 'eprfs', { a: 'two\nlines' });
  appendPushRecord(path, 'second', '-', { outcome: 'same' });
  assert.deepEqual(parsePushRecord(readFileSync(path, 'utf8')), { damaged: 1, lines: [
    { word: 'push', project: '-', value: { v: 1 } }, { word: 'reused', project: 'eprfs', value: { a: 'two\nlines' } },
    { word: 'second', project: '-', value: { outcome: 'same' } }] });
  rmSync(path);
  spawnSync('mkfifo', [path]);
  assert.throws(() => appendPushRecord(path, 'reused', 'eprfs', {}), 'a pipe does not hold the gate');
});

/** The hook's block, then what a gate sees, then the exit handlers with the hook's exit status. */
function hook(t, { mode = 'shadow', dev = id('e'), projects = 'eprfs', rc = 0, before = '', inherited } = {}) {
  const root = folder(t);
  spawnSync('git', ['init', '-q', root]);
  const said = spawnSync('bash', ['-c', `set -euo pipefail
HOOK_ON_EXIT=first; first() { :; }
GATE_READING_RUN_ID=pre-push-1; LIVE_DEV_SHA=${dev}; LIVE_DEV_BASE=${dev && id('b')}; PROJECTS="${projects}"
${before}
${BLOCK}
env | grep '^GATE_PUSH_RECORD=' || echo unset
[ -z "\${GATE_PUSH_RECORD:-}" ] || cat "$GATE_PUSH_RECORD"
HOOK_EXIT_RC=${rc}
for handler in $HOOK_ON_EXIT; do "$handler"; done
echo "end $HOOK_ON_EXIT"`], { cwd: root, encoding: 'utf8',
    env: { PATH: process.env.PATH, HOME: root, ...(mode ? { GATE_CONFLICTS: mode } : {}), ...(inherited ? { GATE_PUSH_RECORD: inherited } : {}) } });
  const records = join(root, '.git/landing/push-record');
  return { root, status: said.status, stderr: said.stderr, lines: said.stdout.trim().split('\n'), left: statSync(records, { throwIfNoEntry: false })?.isDirectory() ? readdirSync(records) : null };
}

test('a push of dev gets one record, and it stays when the hook lets the push go', t => {
  const pushed = hook(t);
  assert.deepEqual([pushed.status, pushed.stderr, pushed.left], [0, '', ['pre-push-1']]);
  assert.equal(pushed.lines[0], `GATE_PUSH_RECORD=${join(pushed.root, '.git/landing/push-record/pre-push-1')}`);
  assert.deepEqual(parsePushRecord(pushed.lines[1]), { damaged: 0, lines: [{ word: 'push', project: '-',
    value: { v: 1, commit: id('e'), ref: 'refs/heads/dev', tip: id('b'), fence: false } }] });
});

test('a push that the hook ends leaves no record', t => {
  for (const rc of [1, 130]) assert.deepEqual(hook(t, { rc }).left, [], `exit ${rc}`);
});

test('a record that the hook ends is gone before late news, a later handler, looks for one', t => {
  const before = 'late_news_on_exit() { ls .git/landing/push-record | wc -l; }; HOOK_ON_EXIT="$HOOK_ON_EXIT late_news_on_exit"';
  for (const [rc, left] of [[1, '0'], [0, '1']]) assert.equal(hook(t, { rc, before }).lines.at(-2), left, `exit ${rc}`);
});

test('a push of another branch, one without a gate, and the switch off make nothing', t => {
  for (const made of [{ dev: '' }, { projects: '' }, { mode: null }, { mode: 'off' }]) {
    const pushed = hook(t, { ...made, inherited: '/another/push' });
    assert.deepEqual([pushed.status, pushed.stderr, pushed.lines, pushed.left], [0, '', ['unset', 'end first'], null], JSON.stringify(made));
  }
});

test('a record that cannot be made costs one line and not the push', t => {
  const pushed = hook(t, { before: 'mkdir .git/landing; echo x >.git/landing/push-record' });
  assert.deepEqual([pushed.status, pushed.lines], [0, ['unset', 'end first']]);
  assert.match(pushed.stderr, /^\[pre-push\] push record: it could not be made, .*\n$/);
});

test('the record is made before the first gate can write in it', () => {
  assert.ok(BLOCK.length > 0 && HOOK.indexOf(BLOCK) < HOOK.indexOf('# ── Run Gates'));
});
