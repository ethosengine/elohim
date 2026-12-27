// Late news against a throwaway device: a real repository with a forge beside it, a flow log, and a
// stand-in epr that appends notes, says who is admitted and what is signed, and counts its own calls.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BASIS_MEASURE, conflictGuard, conflictKey, MARK_MEASURE, readConflictLog, writeMark } from './gate-conflicts.mjs';
import { runEnrichSample } from './enrich-sample.mjs';
import { rosterDigest } from './gate-push-record.mjs';
import { judge, readState, run, show, startLateNews } from './gate-late-news.mjs';

const SELF = fileURLToPath(new URL('./gate-late-news.mjs', import.meta.url));
const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');
const [A, B, OWN] = ['did:key:z6MkAAAAAAAA', 'did:key:z6MkBBBBBBBB', null];
const X = '1'.repeat(64);
const DAY = 24 * 3600 * 1000;
const cidOf = value => `baf${createHash('sha256').update(value).digest('hex').replace(/[0189]/g, digit => 'wxyz'['0189'.indexOf(digit)])}`;

const facts = (more = {}) => ({ device: A, project: 'eprfs', closure: X, commit: 'c'.repeat(40), observedAt: '2026-12-26T10:00:00Z', seconds: 40, success: true, ...more });
const GREEN = facts();
const RED = facts({ device: B, success: false });
/** A verdict as the flow log holds it. */
function verdict(row, { noteSuccess, runId } = {}) {
  const slots = ['run:observation', '.', 'reason:verdict', 'measure:gate-verdict@1', 'value:1',
    ...['project', 'closure', 'commit', 'observedAt', 'seconds', 'success'].map(name => `env:${name}=${row[name]}`),
    ...(noteSuccess === undefined ? [] : [`env:buildNote=${Buffer.from(JSON.stringify({ body: { success: noteSuccess } })).toString('base64url')}`]),
    ...(runId ? [`env:runId=${runId}`] : []), ...(row.device ? [`via:${row.device}`] : [])];
  return `${JSON.stringify({ cid: cidOf(JSON.stringify(slots)), record: { kind: 'event', classifiedAs: slots } })}\n`;
}

function device(t) {
  const dir = mkdtempSync(join(tmpdir(), 'late-news-')), root = join(dir, 'repo');
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));
  const git = (...args) => {
    const said = spawnSync('git', ['-c', 'user.name=F', '-c', 'user.email=f@example.test', '-C', root, ...args], { encoding: 'utf8' });
    assert.equal(said.status, 0, `${args.join(' ')}: ${said.stderr}`);
    return said.stdout.trim();
  };
  spawnSync('git', ['init', '-q', '--bare', join(dir, 'forge.git')]);
  spawnSync('git', ['init', '-q', '-b', 'dev', root]);
  const commit = () => { git('commit', '-q', '--allow-empty', '-m', 'x'); return git('rev-parse', 'HEAD'); };
  git('remote', 'add', 'origin', join(dir, 'forge.git'));
  const base = commit();
  git('push', '-q', 'origin', 'HEAD:dev');
  for (const made of ['store/bafyr', 'repo/.claude/epr-meta', 'repo/.eprfs/status/participants', 'repo/.git/landing/push-record']) mkdirSync(join(dir, made), { recursive: true });
  writeFileSync(join(dir, 'store/current.json'), JSON.stringify({ cid: 'bafyr' }));
  writeFileSync(join(root, '.claude/epr-meta/measures.yaml'), '');
  const log = join(root, '.eprfs/status/flows.jsonl'), roster = join(root, '.eprfs/status/participants/a.jsonl');
  writeFileSync(log, '');
  writeFileSync(roster, '1\n');
  const at = name => join(dir, name);
  writeFileSync(at('calls'), '');
  writeFileSync(at('admitted'), JSON.stringify([A, B]));
  writeFileSync(at('signed'), '[]');
  writeFileSync(join(dir, 'store/bafyr/epr'), `#!${process.execPath}
const fs = require('node:fs'), { createHash } = require('node:crypto');
const args = process.argv.slice(2), at = name => ${JSON.stringify(dir)} + '/' + name;
const all = flag => args.flatMap((arg, i) => (arg === flag ? [args[i + 1]] : []));
fs.appendFileSync(at('calls'), args.slice(0, 2).join(' ') + (args[1] === 'note' ? ' ' + all('--measure')[0] : '') + '\\n');
if (fs.existsSync(at('fails'))) { console.error('epr: no'); process.exit(1); }
if (fs.existsSync(at('hold'))) { fs.writeFileSync(at('held'), String(process.pid)); while (fs.existsSync(at('hold'))) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20); }
if (args[1] === 'status') console.log(JSON.stringify({ device: 'did:key:own', devices: JSON.parse(fs.readFileSync(at('admitted'))).map(device => ({ device })) }));
if (args[1] === 'verdicts') process.stdout.write(fs.readFileSync(at('signed')));
if (args[1] === 'note') {
  const slots = ['run:observation', '.', 'measure:' + all('--measure')[0], ...all('--env').map(pair => 'env:' + pair)];
  const cid = 'baf' + createHash('sha256').update(JSON.stringify(slots)).digest('hex').replace(/[0189]/g, d => 'wxyz'['0189'.indexOf(d)]);
  fs.appendFileSync(all('--root')[0] + '/.eprfs/status/flows.jsonl', JSON.stringify({ cid, record: { kind: 'event', classifiedAs: slots } }) + '\\n');
}
`, { mode: 0o755 });
  const env = { PATH: process.env.PATH, HOME: dir, EPR_STORE: join(dir, 'store'), GATE_CONFLICTS: 'shadow' };
  let clock = 1000;
  const said = [];
  const fx = {
    dir, root, log, roster, env, git, commit, base, at, said, landing: join(root, '.git/landing'),
    /** The basis of a reuse, as the push record holds it. */
    basis: (more = {}) => ({ v: 1, rule: 'ordinary', project: 'eprfs', closure: X, commit: base, row: GREEN, attestationId: 'baf',
      view: { takenAt: clock += 1, devices: { [A]: { seq: 1, root: 'r', foldedAt: 1 } }, unsettled: [], partsUnread: [] }, roster: null, policy: null, ...more }),
    record: (name, { commit: pushed = base, landed = true, bases = [fx.basis({ commit: pushed })], ageMs = 0 } = {}) => {
      const path = join(fx.landing, 'push-record', name);
      writeFileSync(path, [`push - ${JSON.stringify({ v: 1, commit: pushed, ref: 'refs/heads/dev', tip: base, fence: false })}`,
        ...bases.map(basis => `reused ${basis.project} ${JSON.stringify(basis)}`), ...(landed ? [`landed - ${JSON.stringify({ commit: pushed })}`] : []), ''].join('\n'));
      if (ageMs) utimesSync(path, new Date(Date.now() - ageMs), new Date(Date.now() - ageMs));
    },
    records: () => readdirSync(join(fx.landing, 'push-record')),
    add: (...lines) => appendFileSync(log, lines.join('')),
    judge: (more = {}) => judge({ root, env, say: line => said.push(line), ...more }),
    show: (held = true) => { const lines = []; show({ root, env, held, say: line => lines.push(line) }); return lines; },
    calls: name => readFileSync(at('calls'), 'utf8').split('\n').filter(line => line.startsWith(name)).length,
    read: () => readConflictLog(log),
  };
  return fx;
}
const words = state => state.conflicts.map(({ word, kind, device: from, owed }) => [word, kind, from, owed]);

test('nothing against a reuse says nothing, and its basis names the devices it never heard', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  fx.record('run');
  const state = fx.judge();
  assert.deepEqual([state.conflicts, state.reds, state.unsaid, state.closed], [[], [], [], {}]);
  assert.deepEqual(fx.read().bases.map(({ basis }) => [basis.project, basis.view.neverHeard]), [['eprfs', [B]]]);
  assert.deepEqual(fx.records(), []);
  assert.deepEqual(readState(fx.landing), state);
  assert.deepEqual(fx.show(), []);
  assert.deepEqual(readdirSync(fx.landing).filter(name => name.startsWith('late-news.json')), ['late-news.json'], 'no draft is left');
});

test('the same records give the same word and one conflict, in whatever order they came', t => {
  const orders = [[GREEN, RED], [RED, GREEN]].map(rows => {
    const fx = device(t);
    fx.record('run');
    // One came before the basis was taken in, the other long after. The red was folded twice, with a new note.
    fx.add(verdict(rows[0]));
    fx.judge();
    fx.add(verdict(rows[1]), verdict(RED, { noteSuccess: false }));
    return fx.judge();
  });
  assert.deepEqual(words(orders[0]), [['contradicted', 'red', B, true]]);
  assert.deepEqual(words(orders[1]), words(orders[0]));
  assert.deepEqual(orders.map(state => state.conflicts.map(({ key }) => key)), [[conflictKey('red', RED)], [conflictKey('red', RED)]]);
});

test('a red of this device itself speaks against a reuse too', t => {
  const fx = device(t);
  fx.add(verdict(GREEN), verdict(facts({ device: OWN, success: false })), verdict(facts({ device: B, closure: '2'.repeat(64), success: false })));
  fx.record('run');
  assert.deepEqual(words(fx.judge()), [['contradicted', 'red', null, true]]);
  assert.match(fx.show()[0], /a red of this device at c{9} speaks against it/);
});

test('a signed note that says red counts only when epr has checked it', t => {
  const fx = device(t);
  fx.add(verdict(GREEN, { noteSuccess: false }));
  fx.record('run');
  assert.deepEqual(words(fx.judge()), [], 'a claim that epr does not confirm');
  writeFileSync(fx.at('signed'), JSON.stringify([{ ...GREEN, signedBuildRefused: 'signed-red: a note says "FAILED"' }]));
  assert.deepEqual(words(fx.judge()), [['contradicted', 'signed-red', A, true]]);
  writeFileSync(fx.at('signed'), 'damaged');
  const state = fx.judge();
  assert.match(state.unsaid[0].line, /unknown .* a signed note that says red could not be checked/);
  // Verified once, it stays open until a run answers it, also when a later answer does not have it.
  assert.deepEqual(words(state), [['contradicted', 'signed-red', A, true]]);
  writeFileSync(fx.at('signed'), '[]');
  assert.deepEqual(words(fx.judge()), [['contradicted', 'signed-red', A, true]]);
  const [{ key }] = readState(fx.landing).conflicts;
  assert.equal(writeMark({ key, outcome: 'green', closure: X, commit: fx.base, runId: 'r' }, { root: fx.root, env: fx.env }).ok, true);
  assert.deepEqual(words(fx.judge()), []);
  const plain = device(t);
  plain.add(verdict(GREEN));
  plain.record('run');
  plain.judge();
  assert.equal(plain.calls('peer verdicts'), 0, 'nothing to check, so epr is not asked');
});

test('a device that is no longer admitted withdraws its green, and its red still counts', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  fx.record('run');
  writeFileSync(fx.at('admitted'), JSON.stringify([B]));
  assert.deepEqual(words(fx.judge()), [['basis withdrawn', 'withdrawn', A, true]]);
  assert.match(fx.show()[0], /eprfs: basis withdrawn: .* and z6MkAAAA…, which recorded it, is no longer admitted .*shadow: the gate would run once$/);
  // The green of an admitted device, and a red of the withdrawn one.
  const other = device(t);
  other.add(verdict(facts({ device: B })), verdict(facts({ success: false })));
  other.record('run', { bases: [other.basis({ row: facts({ device: B }) })] });
  writeFileSync(other.at('admitted'), JSON.stringify([B]));
  assert.deepEqual(words(other.judge()), [['contradicted', 'red', A, true]]);
});

test('a signer that is contested after the reuse withdraws its green though its device stays admitted', t => {
  const signer = `ed01${'cd'.repeat(32)}`, own = { answer: 'one-device', device: A, rowCid: 'bafyreirow' };
  const signs = (fx, signerRead, more = {}) => writeFileSync(fx.at('signed'), JSON.stringify([{ ...GREEN, signedBuild: { note: 'bafyreinote', signer, signerRead }, ...more }]));
  const changed = fx => appendFileSync(fx.roster, '2\n');
  const rested = () => {
    const fx = device(t);
    fx.add(verdict(GREEN));
    fx.record('run', { bases: [fx.basis({ rule: 'fence', roster: rosterDigest(fx.root), fence: { reader: 'r', note: 'bafyreinote', signer, rosterRow: 'bafyreirow' } })] });
    assert.deepEqual([words(fx.judge()), fx.calls('peer verdicts')], [[], 0], 'the roster of the reuse itself needs no question');
    return fx;
  };
  for (const contested of [{ answer: 'contested', devices: [A, B], rowCids: ['a', 'b'] }, { answer: 'unbound-signer' }, { ...own, device: B }, { ...own, answer: 'new' }]) {
    const fx = rested();
    changed(fx);
    signs(fx, contested);
    const state = fx.judge();
    assert.deepEqual([words(state), state.conflicts[0].key], [[['basis withdrawn', 'withdrawn', A, true]], conflictKey('withdrawn', GREEN)]);
    assert.match(fx.show()[0], /basis withdrawn: .*, and the key that signed it is no longer read as that of z6MkAAAA… alone /);
    assert.deepEqual([words(fx.judge()), fx.calls('peer verdicts')], [words(state), 1], 'one question for one roster');
  }
  // A roster that changed for another reason is silent, and asks once.
  const fx = rested();
  for (let roster = 1; roster <= 2; roster += 1) {
    changed(fx);
    signs(fx, own);
    for (let start = 0; start < 2; start += 1) assert.deepEqual([words(fx.judge()), fx.show(), fx.calls('peer verdicts')], [[], [], roster]);
  }
  // What epr does not say is unknown, and is asked again.
  for (const [answer, why] of [['damaged', /could not be read \(sibling read failed/], ['[]', /the signed note is not on the record/]]) {
    const other = rested();
    changed(other);
    writeFileSync(other.at('signed'), answer);
    assert.deepEqual(words(other.judge()), []);
    assert.match(other.show()[0], why);
    signs(other, { answer: 'unbound-signer' });
    assert.deepEqual(words(other.judge()), [['basis withdrawn', 'withdrawn', A, true]]);
  }
  // Another signer's note on the same record says nothing about the one that the reuse stood on.
  const replaced = rested();
  changed(replaced);
  signs(replaced, own, { signedBuild: { note: 'bafyreiother', signer: `ed01${'ef'.repeat(32)}`, signerRead: own } });
  assert.deepEqual(words(replaced.judge()), []);
  assert.match(replaced.show()[0], /unknown whether .*the signed note is not on the record/);
  // A basis without a signer is not asked about.
  const plain = device(t);
  plain.add(verdict(GREEN));
  plain.record('run');
  plain.judge();
  changed(plain);
  plain.judge();
  assert.equal(plain.calls('peer verdicts'), 0);
});

test('a record that is not in the log is unknown: one mark, said once in three starts, and no run', t => {
  const fx = device(t);
  fx.record('run');
  const shown = [];
  for (let start = 0; start < 3; start += 1) { fx.judge(); shown.push(...fx.show()); }
  assert.equal(shown.length, 1);
  assert.match(shown[0], /^eprfs: unknown whether the green reused at .* still stands: the record it was reused on is not in the flow log$/);
  const { marks, bases } = fx.read();
  assert.deepEqual(marks.map(({ key, outcome, closure }) => [key, outcome, closure]), [[bases[0].cid, 'unknown', null]]);
  assert.deepEqual(readState(fx.landing).conflicts, []);
});

test('a line that nobody has read yet is still there after more starts', t => {
  const fx = device(t);
  fx.record('run');
  fx.judge();
  fx.judge();
  assert.deepEqual(fx.show(false), [], 'without the lock it is left for the next push');
  assert.equal(fx.show().length, 1);
  assert.deepEqual(fx.show(), []);
});

test('a log that cannot be read is unknown, said once, and what was open stays open', t => {
  for (const damage of [fx => fx.add('{"cid":'), fx => { rmSync(fx.log); mkdirSync(fx.log); }]) {
    const fx = device(t);
    fx.add(verdict(GREEN), verdict(RED));
    fx.record('run');
    fx.judge();
    damage(fx);
    const shown = [];
    let state;
    for (let start = 0; start < 3; start += 1) { state = fx.judge(); shown.push(...fx.show().filter(line => /unknown/.test(line))); }
    assert.equal(shown.length, 1, shown.join('\n'));
    assert.deepEqual([state.closed, words(state)], [null, [['contradicted', 'red', B, false]]]);
    assert.equal(fx.calls(`flow note ${MARK_MEASURE}`), 0, 'epr takes no note into a damaged log');
  }
});

test('a push record that a killed agent left is taken in once dev has its commit', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  const pushed = fx.commit();
  fx.record('run', { commit: pushed, landed: false });
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases], [['run'], []], 'not landed, as far as this device knows');
  fx.git('push', '-q', 'origin', 'HEAD:dev');
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.map(({ basis }) => basis.commit)], [[], [pushed]]);
});

test('a push that the forge has is taken in by its landed line, though origin/dev here is old and the forge is away', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  const pushed = fx.commit();
  fx.git('remote', 'set-url', 'origin', join(fx.dir, 'away.git'));
  fx.record('run', { commit: pushed });
  fx.record('cut', { commit: fx.commit(), landed: false });
  // The line follows one that was cut, as the hook writes it.
  appendFileSync(join(fx.landing, 'push-record/cut'), `reused epr {"v":1,\nlanded - ${JSON.stringify({ commit: fx.git('rev-parse', 'HEAD') })}\n`);
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.map(({ basis }) => basis.commit)], [[], [fx.git('rev-parse', 'HEAD'), pushed]]);
});

test('a fetch brings dev and nothing else, and a record is kept when Git cannot say after it', t => {
  const fx = device(t), spawned = [];
  fx.record('run', { commit: fx.commit(), landed: false, ageMs: 2 * DAY });
  const judged = mute => judge({ root: fx.root, env: fx.env, say: () => {}, spawn: (command, args, options) => {
    spawned.push(args);
    if (mute && args.includes('merge-base') && spawned.some(said => said.includes('fetch'))) return { status: null, error: new Error('ETIMEDOUT') };
    return spawnSync(command, args, options);
  } });
  judged(true);
  assert.deepEqual(fx.records(), ['run']);
  assert.deepEqual(spawned.find(args => args.includes('fetch')), ['-C', fx.root, '-c', 'gc.auto=0', '-c', 'maintenance.auto=false', 'fetch', '--quiet',
    '--no-tags', '--no-recurse-submodules', '--no-write-fetch-head', 'origin', '+refs/heads/dev:refs/remotes/origin/dev']);
  judged(false);
  assert.deepEqual(fx.records(), []);
  // A commit that is not here is no answer about dev.
  fx.record('unknown', { commit: 'e'.repeat(40), landed: false, ageMs: 2 * DAY });
  judged(false);
  assert.deepEqual(fx.records(), ['unknown']);
});

test('an old push record goes only when a fetch has shown that dev lacks its commit', t => {
  const fx = device(t), forge = join(fx.dir, 'forge.git');
  fx.add(verdict(GREEN));
  const pushed = fx.commit();
  // It landed, and this device has not seen it: its origin/dev is old.
  spawnSync('git', ['-C', fx.root, 'push', '-q', forge, 'HEAD:dev']);
  fx.record('landed', { commit: pushed, landed: false, ageMs: 2 * DAY });
  fx.git('checkout', '-q', '-b', 'other', fx.base);
  const never = spawnSync('git', ['-c', 'user.name=F', '-c', 'user.email=f@example.test', '-C', fx.root, 'commit', '-q', '--allow-empty', '-m', 'never'], { encoding: 'utf8' });
  assert.equal(never.status, 0, never.stderr);
  fx.record('never', { commit: fx.git('rev-parse', 'HEAD'), landed: false, ageMs: 2 * DAY });
  fx.git('remote', 'set-url', 'origin', join(fx.dir, 'away.git'));
  fx.judge();
  assert.deepEqual([fx.records().sort(), fx.read().bases], [['landed', 'never'], []], 'offline: both are kept');
  fx.git('remote', 'set-url', 'origin', forge);
  writeFileSync(join(fx.root, '.git/FETCH_HEAD'), 'a push reads this\n');
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.map(({ basis }) => basis.commit)], [[], [pushed]]);
  assert.equal(readFileSync(join(fx.root, '.git/FETCH_HEAD'), 'utf8'), 'a push reads this\n');
});

test('a young push record that is not on dev asks the forge nothing', t => {
  const fx = device(t);
  fx.git('remote', 'set-url', 'origin', join(fx.dir, 'away.git'));
  fx.record('run', { commit: fx.commit(), landed: false });
  const spawned = [];
  judge({ root: fx.root, env: fx.env, say: () => {}, spawn: (command, args, options) => { spawned.push(args); return spawnSync(command, args, options); } });
  assert.equal(spawned.some(args => args.includes('fetch')), false);
  assert.deepEqual(fx.records(), ['run']);
});

test('a basis that could not be written keeps its record for the next start', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  fx.record('run');
  writeFileSync(fx.at('fails'), '');
  fx.judge();
  assert.deepEqual(fx.records(), ['run']);
  assert.match(fx.said.join('\n'), /the basis of eprfs could not be written: epr: no/);
  rmSync(fx.at('fails'));
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.length], [[], 1]);
});

const basisLine = basis => `${JSON.stringify({ cid: cidOf(JSON.stringify(basis)), record: { classifiedAs: ['run:observation', '.', `measure:${BASIS_MEASURE}`, `env:basis=${typeof basis === 'string' ? basis : JSON.stringify(basis)}`] } })}\n`;

test('a basis note that cannot be read, or that is not whole, is unknown and said once', t => {
  for (const damaged of ['{"v":1,', { v: 1, project: 'eprfs', closure: X, row: GREEN }]) {
    const fx = device(t);
    fx.add(verdict(GREEN), basisLine(damaged));
    const [{ cid }] = fx.read().bases, shown = [];
    for (let start = 0; start < 3; start += 1) { fx.judge(); shown.push(...fx.show()); }
    assert.deepEqual(shown, [`unknown what a reuse knew: the basis note ${cid} cannot be read`]);
  }
});

test('the newest basis is the one that was written last, whatever a clock said, and records are taken in by run', t => {
  const fx = device(t), old = '3'.repeat(64);
  fx.add(verdict(GREEN), verdict(facts({ closure: old })), verdict(facts({ closure: old, device: B, success: false })));
  // The clock was set back between the two pushes.
  const basis = (closure, takenAt) => ({ bases: [fx.basis({ closure, row: facts({ closure }), view: { takenAt, devices: {} } })] });
  fx.record('pre-push-20261226T110000000000000Z-1', basis(X, 1));
  fx.record('pre-push-20261226T100000000000000Z-9', basis(old, 9e9));
  assert.deepEqual([fx.judge().conflicts, fx.read().bases.map(entry => entry.basis.closure)], [[], [old, X]]);
});

test('of two landed bases the one nearest to the tip of dev is judged, whatever the clock and the order in the log', t => {
  const fx = device(t), old = '3'.repeat(64), commits = [fx.commit(), fx.commit()];
  fx.git('push', '-q', 'origin', 'HEAD:dev');
  fx.git('fetch', '-q', 'origin');
  const bases = [old, X].map((closure, n) => fx.basis({ closure, commit: commits[n], row: facts({ closure }) }));
  fx.add(verdict(GREEN), verdict(facts({ closure: old })), verdict(facts({ closure: old, device: B, success: false })), ...bases.toReversed().map(basisLine));
  assert.deepEqual(words(fx.judge()), []);
  // One whose commit is not here does not hide the order of the others.
  fx.add(basisLine(fx.basis({ project: 'epr', commit: 'e'.repeat(40), row: facts({ project: 'epr' }) })));
  assert.deepEqual(words(fx.judge()), []);
});

test('a push that is taken in late does not hide the basis of a push that landed on it', t => {
  const fx = device(t), old = '3'.repeat(64);
  fx.add(verdict(GREEN), verdict(facts({ closure: old })));
  const first = fx.commit(), second = fx.commit();
  fx.record('run-1', { commit: first, landed: false, bases: [fx.basis({ commit: first, closure: old, row: facts({ closure: old }) })] });
  fx.record('run-2', { commit: second });
  // The forge has both. origin/dev here is still the old one.
  fx.git('push', '-q', join(fx.dir, 'forge.git'), 'HEAD:dev');
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.map(({ basis }) => basis.closure)], [['run-1'], [X]]);
  fx.git('fetch', '-q', 'origin');
  fx.judge();
  assert.deepEqual([fx.records(), fx.read().bases.map(({ basis }) => basis.closure)], [[], [X, old]]);
  fx.add(verdict(RED));
  assert.deepEqual(words(fx.judge()), [['contradicted', 'red', B, true]]);
});

test('200 old bases and a changed roster: admission is read once, one basis a project is judged, and none is read again', t => {
  const fx = device(t);
  // The old ones stand on closures that a red speaks against. Only the newest of each project is open.
  const old = '3'.repeat(64);
  const newest = ['eprfs', 'epr'].map(project => fx.basis({ project, closure: X, row: facts({ project }) }));
  fx.add(verdict(facts({ project: 'eprfs' })), verdict(facts({ project: 'epr' })), verdict(facts({ closure: old, success: false })));
  fx.add(...Array.from({ length: 200 }, (_, n) => basisLine(fx.basis({ project: n % 2 ? 'eprfs' : 'epr', closure: old, row: facts({ closure: old }) }))), ...newest.map(basisLine));
  const before = fx.judge();
  assert.deepEqual([before.conflicts, before.unsaid, fx.calls('peer status')], [[], [], 1]);
  fx.judge();
  assert.equal(fx.calls('peer status'), 1, 'the same roster is not asked about again');
  appendFileSync(fx.roster, '2\n');
  writeFileSync(fx.at('admitted'), JSON.stringify([B]));
  assert.deepEqual(fx.judge().conflicts.map(({ project }) => project).sort(), ['epr', 'eprfs']);
  assert.equal(fx.calls('peer status'), 2);
  assert.equal(fx.judge().conflicts.length, 2);
  assert.equal(fx.calls('peer status'), 2);
});

test('a basis that is taken in after another start judged the new roster is held against its devices too', t => {
  const fx = device(t);
  fx.add(verdict(GREEN), verdict(facts({ project: 'epr', device: B })));
  fx.record('first', { bases: [fx.basis({ project: 'epr', row: facts({ project: 'epr', device: B }) })] });
  writeFileSync(fx.at('admitted'), JSON.stringify([B]));
  assert.deepEqual(words(fx.judge()), []);
  fx.record('second');
  assert.deepEqual(words(fx.judge()), [['basis withdrawn', 'withdrawn', A, true]]);
  assert.equal(fx.calls('peer status'), 1);
});

test('admission that cannot be read is unknown, never admitted and never withdrawn, and is asked again', t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  fx.record('run');
  writeFileSync(fx.at('admitted'), 'damaged');
  const state = fx.judge();
  assert.deepEqual([state.conflicts, state.roster, fx.read().bases[0].basis.view.neverHeard], [[], null, null]);
  assert.match(fx.show()[0], /the admitted devices could not be read$/);
  assert.equal(fx.calls('peer status'), 1, 'once in a start');
  writeFileSync(fx.at('admitted'), JSON.stringify([B]));
  assert.deepEqual(words(fx.judge()), [['basis withdrawn', 'withdrawn', A, true]]);
});

test('an answered conflict is not open, a red answer is shown until a newer green takes its place, and the closure stays closed', t => {
  const fx = device(t), key = conflictKey('red', RED), Y = '2'.repeat(64);
  fx.add(verdict(GREEN), verdict(RED));
  fx.record('run');
  fx.judge();
  const mark = (outcome, closure, runId) => assert.deepEqual(writeMark({ key, outcome, closure, commit: fx.base, runId }, { root: fx.root, env: fx.env }), { ok: true });
  mark('red', Y, 'r1');
  let state = fx.judge();
  assert.deepEqual([state.conflicts, state.closed, state.reds], [[], { [Y]: [key] }, [{ key, closure: Y, project: 'eprfs', commit: fx.base, runId: 'r1' }]]);
  for (let push = 0; push < 2; push += 1) assert.match(fx.show().join('\n'), /^eprfs: the late run was red for closure 2{12} at/);
  mark('superseded', X, 'r2');
  state = fx.judge();
  assert.deepEqual([state.reds, state.closed, fx.show()], [[], { [Y]: [key] }, []]);
});

test('an open conflict is printed at each push until it is answered', t => {
  const fx = device(t);
  fx.add(verdict(GREEN), verdict(RED));
  fx.record('run');
  fx.judge();
  const run = mode => spawnSync(process.execPath, [SELF, 'show', '--root', fx.root], { env: { ...fx.env, GATE_CONFLICTS: mode }, encoding: 'utf8' });
  for (let push = 0; push < 2; push += 1) {
    const said = run('shadow');
    assert.deepEqual([said.status, said.stderr], [0, '']);
    assert.match(said.stdout, /^\[late-news\] eprfs: contradicted: a green was reused for closure 1{12}, and a red of z6MkBBBB… at c{9} speaks against it \(conflict [0-9a-f]{12}\); shadow: the gate would run once\n$/);
  }
  assert.match(run('on').stdout, /; one run is owed\n$/);
  assert.equal(run('off').stdout, '');
  writeFileSync(join(fx.landing, 'late-news.json'), '{"v":1');
  assert.deepEqual([run('on').status, run('on').stdout], [0, ''], 'a damaged state is no state, and the next judge makes a new one');
});

const cli = (fx, verb, extra = {}) => new Promise(done => {
  const child = spawn(process.execPath, [SELF, verb, '--root', fx.root], { env: { ...fx.env, ...extra }, stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  for (const stream of [child.stdout, child.stderr]) stream.on('data', chunk => { out += chunk; });
  child.on('close', status => done({ status, out }));
});
async function until(what, ms = 15_000) {
  for (const end = Date.now() + ms; !what();) {
    assert.ok(Date.now() < end, `not in time: ${what}`);
    await new Promise(done => setTimeout(done, 20));
  }
}

test('of two starts at once the second waits, a killed owner frees the lock, and a run does not hold up a judge', async t => {
  const fx = device(t);
  fx.add(verdict(GREEN), verdict(RED));
  fx.record('run');
  writeFileSync(fx.at('hold'), '');
  const first = cli(fx, 'judge');
  await until(() => existsSync(fx.at('held')));
  const second = await cli(fx, 'judge');
  assert.deepEqual([second.status, second.out], [0, '[late-news] another start is at work; what this one would take in is taken in by the next\n']);
  assert.deepEqual(fx.records(), ['run']);
  // The kernel gives the lock back when flock, its only holder, dies.
  const owner = spawnSync('pgrep', ['-f', `^flock .*${join(fx.landing, 'late-news.lock')}`], { encoding: 'utf8' }).stdout.trim().split('\n').map(Number);
  assert.equal(owner.length, 1, 'one flock of this device is at work');
  process.kill(owner[0], 'SIGKILL');
  await until(() => spawnSync('flock', ['-n', join(fx.landing, 'late-news.lock'), 'true']).status === 0);
  rmSync(fx.at('hold'));
  await first;
  // The lock of a run that lasts is another file.
  const run = spawn('flock', ['-o', join(fx.landing, 'late-news-run.lock'), 'sleep', '30'], { stdio: 'ignore' });
  t.after(() => run.kill());
  const third = await cli(fx, 'judge');
  assert.match(third.out, /judged: 1 open conflict/);
  assert.equal(third.status, 0);
});

test('the log of late news is cut when it is over its size', async t => {
  const fx = device(t), log = join(fx.landing, 'late-news.log');
  for (const [size, left] of [[1 << 20, 1 << 20], [(1 << 20) + 1, 0]]) {
    writeFileSync(log, Buffer.alloc(size, 'x'));
    await cli(fx, 'judge');
    assert.equal(statSync(log).size, left);
  }
});

test('without flock a judge says so and works, and nothing makes a start fail', async t => {
  const fx = device(t), bin = fx.at('bin');
  mkdirSync(bin);
  writeFileSync(join(bin, 'git'), `#!/bin/sh\nexec ${spawnSync('sh', ['-c', 'command -v git'], { encoding: 'utf8' }).stdout.trim()} "$@"\n`);
  chmodSync(join(bin, 'git'), 0o755);
  fx.add(verdict(GREEN));
  fx.record('run');
  const said = await cli(fx, 'judge', { PATH: bin });
  assert.match(said.out, /^\[late-news\] no `flock` on this device: judged without a lock\n[^]*judged: 0 open/);
  for (const verb of ['judge', 'show', 'start', 'other']) {
    const nowhere = spawnSync(process.execPath, [SELF, verb, '--root', '/nonexistent'], { env: fx.env, encoding: 'utf8' });
    assert.equal(nowhere.status, 0);
    assert.match(nowhere.stdout, /^\[late-news\] (stopped|not started): .*\n$/);
  }
});

// ── A late run ───────────────────────────────────────────────────────────────────────────────
const Y = '2'.repeat(64);
/** A start with GATE_CONFLICTS=on, as the program makes it: judge, at most one run, judge. Its answer is `outcome`. */
async function start(fx, { outcome = 'green', closure = X, green = null, busy = null, during = () => {}, mode = 'on', sample = null, more = {} } = {}) {
  const runs = [], asked = [], env = { ...fx.env, GATE_CONFLICTS: mode }, say = line => fx.said.push(line);
  judge({ root: fx.root, env, say });
  const marked = await run({
    root: fx.root, env, say, busy: () => busy, green: async project => { asked.push(project); return green; },
    sample: sample ?? (async options => { runs.push(options); during(); return { outcome, closure, reason: null, logPath: 'log' }; }), ...more,
  });
  judge({ root: fx.root, env, say });
  return { runs, asked, marked };
}
/** The answers. The note that a run begins with is none. */
const marks = fx => fx.read().marks.filter(({ runId }) => !runId.startsWith('late-news-begin-')).map(({ key, outcome, closure, commit }) => [key, outcome, closure, commit]);
/** A checkout that is not at dev's tip, as after more landings. */
const behind = fx => { fx.commit(); return fx; };
function contradicted(t, ...rows) {
  const fx = behind(device(t));
  fx.add(verdict(GREEN), ...rows.map(row => verdict(row)));
  fx.record('run');
  return fx;
}

test('a second failed run with the same facts is owed a run of its own, also after the first was answered', async t => {
  const fx = behind(device(t));
  fx.add(verdict(GREEN), verdict(RED, { runId: 'one' }));
  fx.record('run');
  assert.equal((await start(fx)).runs.length, 1);
  assert.deepEqual(readState(fx.landing).conflicts, []);
  fx.add(verdict(RED, { runId: 'one', noteSuccess: false }));
  assert.equal((await start(fx)).runs.length, 0, 'the same run again');
  fx.add(verdict(RED, { runId: 'two' }));
  assert.deepEqual(words(fx.judge()), [['contradicted', 'red', B, true]]);
  assert.equal((await start(fx)).runs.length, 1);
  assert.deepEqual(readState(fx.landing).conflicts, []);
});

test('a state with an entry that cannot be read is made again from the records, and says so', async t => {
  const broken = { key: 'x', closure: X, project: 'eprfs', word: 'contradicted', kind: 'red', device: null, commit: 'c'.repeat(40), owed: true };
  for (const [field, entry] of [['conflicts', broken], ['conflicts', null], ['reds', broken], ['unsaid', { id: 'a' }], ['said', 1]]) {
    const fx = behind(device(t));
    fx.add(verdict(GREEN));
    fx.record('run');
    const whole = fx.judge();
    writeFileSync(join(fx.landing, 'late-news.json'), JSON.stringify({ ...whole, [field]: [entry] }));
    assert.equal(readState(fx.landing), null, field);
    const guard = conflictGuard({ mode: 'on', closure: X, readState: () => readState(fx.landing), readLog: fx.read });
    assert.equal(guard.against([], { own: true }), null, 'no gate waits for an answer that no run can give');
    assert.deepEqual([(await start(fx)).runs, readState(fx.landing)[field]], [[], []]);
    assert.match(fx.said.join('\n'), /late-news\.json could not be read; it is made again from the records/);
  }
});

test('two bases that lie too deep for the list are placed by ancestry, and where that says nothing both count', t => {
  const fx = device(t), Z = '2'.repeat(64), older = fx.base, newer = fx.commit();
  fx.git('push', '-q', 'origin', 'HEAD:dev');
  fx.git('fetch', '-q', 'origin');
  fx.add(verdict(GREEN), verdict(facts({ closure: Z })), verdict(RED), verdict(facts({ device: B, closure: Z, success: false })));
  // The newer basis is written first: the order in the log says nothing.
  fx.record('a', { commit: newer, bases: [fx.basis({ commit: newer, closure: Z, row: facts({ closure: Z }) })] });
  fx.record('b', { commit: older });
  const judged = blind => judge({ root: fx.root, env: fx.env, say: () => {}, spawn: (command, args, options) => {
    if (args.includes('rev-list')) return { status: 0, stdout: '' };
    if (blind && args.includes('--is-ancestor') && !args.at(-1).startsWith('refs/')) return { status: 128 };
    return spawnSync(command, args, options);
  } }).conflicts.map(({ closure }) => closure[0]).sort();
  assert.deepEqual(judged(false), ['2']);
  assert.deepEqual(judged(true), ['1', '2']);
});

test('a conflict gets one late run at the tip, also when it is folded again, and a new record gets another', async t => {
  const fx = contradicted(t, RED);
  const first = await start(fx);
  assert.deepEqual(first.runs, [{ project: 'eprfs', commit: fx.base, closure: X, verdict: fx.read().verdicts[0].cid, verdict_commit: GREEN.commit, root: fx.root }]);
  assert.deepEqual(marks(fx), [[conflictKey('red', RED), 'green', X, fx.base]]);
  assert.deepEqual(readState(fx.landing).conflicts, []);
  fx.add(verdict(RED), verdict(RED, { noteSuccess: false }), verdict(facts({ device: B })));
  assert.deepEqual((await start(fx)).runs, []);
  fx.add(verdict(facts({ device: B, success: false, observedAt: '2026-12-26T12:00:00Z' })));
  assert.equal((await start(fx)).runs.length, 1);
  assert.deepEqual((await start(fx)).runs, []);
});

/** A clock and a spawn with which each write of a mark lasts 25 s, and the limits that the writes were given. */
function slowWrites() {
  let now = 0;
  const limits = [];
  return { limits, clock: () => now, spawn: (command, args, options) => {
    if (args.includes(`${MARK_MEASURE}`)) { limits.push(options.timeout); now += 25_000; }
    return spawnSync(command, args, options);
  } };
}
const THREE = [60_000, 35_000, 10_000];
const fourReds = () => [41, 42, 43, 44].map(seconds => facts({ device: B, success: false, seconds }));

test('the marks for what is unknown have one common limit', t => {
  const fx = device(t), { limits, ...slow } = slowWrites();
  fx.record('run', { bases: ['a', 'b', 'c', 'd'].map(project => fx.basis({ project, row: facts({ project }) })) });
  fx.judge(slow);
  assert.deepEqual([limits, fx.read().marks.length], [THREE, 3]);
  assert.match(fx.said.join('\n'), /could not be written: the time for the answers \(60 s\) is over/);
});

test('the notes with which a late run begins have one common limit, and its answers have another', async t => {
  const fx = contradicted(t, ...fourReds()), { limits, ...more } = slowWrites();
  assert.equal((await start(fx, { more })).runs.length, 1);
  assert.deepEqual([limits, marks(fx).length], [[...THREE, ...THREE], 3], 'the fourth conflict is not in the run');
});

test('the marks that a newer green writes have one common limit', async t => {
  const fx = device(t), { limits, ...more } = slowWrites();
  fx.add(verdict(GREEN), ...fourReds().map(row => verdict(row)));
  fx.record('run');
  assert.equal((await start(fx, { green: Y, more })).runs.length, 0);
  assert.deepEqual([limits, marks(fx).map(([, outcome]) => outcome)], [THREE, ['superseded', 'superseded', 'superseded']]);
  assert.match(fx.said.join('\n'), /the mark superseded for conflict [0-9a-f]{12} could not be written: the time for the answers \(60 s\) is over/);
});

test('a red late run is not repeated, at the same tip or at a new one, and every push prints it', async t => {
  const fx = contradicted(t, RED);
  const runs = [];
  for (let at = 0; at < 4; at += 1) {
    if (at === 2) { fx.git('push', '-q', 'origin', 'HEAD:dev'); fx.commit(); }
    runs.push(...(await start(fx, { outcome: 'red' })).runs);
    assert.match(fx.show().join('\n'), /^eprfs: the late run was red for closure 1{12} at/);
  }
  assert.equal(runs.length, 1);
});

test('two reds of one gate get one run and two marks; a red that comes during the run gets none', async t => {
  const other = facts({ device: B, success: false, seconds: 41 }), late = facts({ device: B, success: false, seconds: 42 });
  const fx = contradicted(t, RED, other);
  assert.equal((await start(fx, { during: () => fx.add(verdict(late)) })).runs.length, 1);
  assert.deepEqual(marks(fx).map(([key]) => key).sort(), [conflictKey('red', RED), conflictKey('red', other)].sort());
  assert.deepEqual(readState(fx.landing).conflicts.map(({ key, owed }) => [key, owed]), [[conflictKey('red', late), true]]);
});

test('of two contradicted gates one is run in a start, the one whose record came first', async t => {
  const fx = behind(device(t)), epr = more => facts({ project: 'epr', closure: Y, ...more });
  fx.add(verdict(GREEN), verdict(epr()), verdict(epr({ device: B, success: false })), verdict(RED));
  fx.record('run', { bases: [fx.basis(), fx.basis({ project: 'epr', closure: Y, row: epr() })] });
  const order = [];
  for (let at = 0; at < 3; at += 1) order.push((await start(fx, { outcome: at === 0 ? 'not-comparable' : 'green' })).runs.map(({ project }) => project));
  assert.deepEqual(order, [['epr'], ['eprfs'], ['epr']], 'one that could not be compared goes behind the others');
});

test('a red under the key that the tip really has is reported and marked with that key, and written beside no verdict', async t => {
  const fx = contradicted(t, RED), spawned = [];
  const sample = (options, { env }) => runEnrichSample(options, { env, sleep: async () => {}, spawn: (command, args, more) => {
    spawned.push([command, ...args]);
    if (command === 'pgrep') return { status: 1 };
    if (args.at(-1) === 'HEAD') return { status: 0, stdout: `${fx.base}\n` };
    if (args.includes('ls-tree')) return { status: 0, stdout: `160000 commit ${'d'.repeat(40)}\t${args.at(-1)}\n` };
    if (command === 'nice') {
      writeFileSync(more.env.GATE_SAMPLE_RESULT, JSON.stringify({ v: 1, project: 'eprfs', commit: fx.base, closure: Y, executed: true, status: 1, signal: null, recordable: true }));
      return { status: 1 };
    }
    return { status: 0, stdout: args.includes('status') ? '' : 'x\n' };
  } });
  for (const module of ['elohim/brit', 'elohim/rakia', 'sophia']) mkdirSync(join(fx.root, module, '.git'), { recursive: true });
  await start(fx, { sample });
  assert.deepEqual(marks(fx), [[conflictKey('red', RED), 'red', Y, fx.base]], fx.said.join('\n'));
  assert.equal(spawned.filter(([command]) => command === 'nice').length, 1);
  assert.equal(spawned.some(args => args.includes('enrich')), false);
  assert.match(fx.show().join('\n'), /the late run was red for closure 2{12}/);
  assert.deepEqual(readState(fx.landing).closed, { [Y]: [conflictKey('red', RED)] });
});

test('a withdrawn device gets a mark and no verdict to write beside', async t => {
  const fx = contradicted(t);
  writeFileSync(fx.at('admitted'), JSON.stringify([B]));
  assert.deepEqual((await start(fx)).runs.map(({ verdict: named }) => named), [null]);
  assert.deepEqual(marks(fx), [[conflictKey('withdrawn', GREEN), 'green', X, fx.base]]);
});

test('a good green at the tip under another key answers conflicts and shown reds without a run', async t => {
  const fx = device(t), key = conflictKey('red', RED);
  fx.add(verdict(GREEN), verdict(RED));
  fx.record('run');
  const same = await start(fx, { green: X, outcome: 'red' });
  assert.equal(same.runs.length, 1, 'the green of the contradicted key itself is no answer');
  const next = await start(fx, { green: Y });
  assert.deepEqual([next.runs, marks(fx).at(-1)], [[], [key, 'superseded', Y, fx.base]]);
  assert.deepEqual([readState(fx.landing).reds, readState(fx.landing).closed], [[], { [X]: [key] }]);
  // An owed conflict, in a checkout at the tip and in one that is not.
  for (const [at, runs] of [[fixture => fixture, 0], [behind, 1]]) {
    const other = at(device(t));
    other.add(verdict(GREEN), verdict(RED));
    other.record('run');
    const said = await start(other, { green: Y });
    assert.deepEqual([said.runs.length, said.asked.length, marks(other)[0][1]], [runs, runs ? 0 : 1, runs ? 'green' : 'superseded']);
  }
});

test('offline the run is made at the tip that this device knows', async t => {
  const fx = contradicted(t, RED);
  fx.git('remote', 'set-url', 'origin', join(fx.dir, 'away.git'));
  assert.deepEqual((await start(fx)).runs.map(({ commit }) => commit), [fx.base]);
  // Online the forge's tip counts and not the one this device had.
  const other = contradicted(t, RED), landed = other.git('rev-parse', 'HEAD');
  spawnSync('git', ['-C', other.root, 'push', '-q', join(other.dir, 'forge.git'), 'HEAD:dev']);
  assert.deepEqual((await start(other)).runs.map(({ commit }) => commit), [landed]);
});

test('a busy device runs nothing and still owes; after three runs that could not be compared none is owed', async t => {
  const fx = contradicted(t, RED);
  assert.deepEqual([(await start(fx, { busy: 'device busy: a cargo build' })).runs, marks(fx)], [[], []]);
  assert.match(fx.said.join('\n'), /eprfs: still owed a run: device busy/);
  assert.equal(readState(fx.landing).conflicts[0].owed, true);
  let runs = 0;
  for (let at = 0; at < 5; at += 1) runs += (await start(fx, { outcome: 'not-comparable', closure: null })).runs.length;
  assert.equal(runs, 3);
  assert.match(fx.show()[0], /; no run is owed$/);
});

test('a red late run closes its closure for a push that is already waiting', async t => {
  const fx = contradicted(t, RED);
  const guard = conflictGuard({ mode: 'on', closure: Y, readState: () => readState(fx.landing), readLog: fx.read });
  assert.equal(guard.against([], { own: true }), null);
  await start(fx, { outcome: 'red', closure: Y });
  assert.match(guard.against([], { own: true }), /^the last mark of a conflict under this closure is red/);
  writeFileSync(join(fx.landing, 'late-news.json'), '{');
  assert.match(guard.against([], { own: true }), /^the last mark of a conflict under this closure is red/, 'the log knows it without the state');
});

test('a run follows only a judge that has done its work', async t => {
  const fx = contradicted(t, RED);
  writeFileSync(join(fx.dir, 'pgrep'), `#!/bin/sh\n: > ${fx.at('looked')}\nexit 1\n`, { mode: 0o755 });
  const late = extra => cli(fx, 'run', { GATE_CONFLICTS: 'on', PATH: `${fx.dir}:${fx.env.PATH}`, GATE_ENRICH_SAMPLE_TIMEOUT_SECONDS: '1', ...extra });
  // A judge that cannot write its state, and one whose lock another start keeps.
  fx.judge();
  for (const lock of ['late-news.lock', 'late-news-run.lock']) writeFileSync(join(fx.landing, lock), '');
  // The write fails for any user, and the state of the judge before stays readable.
  writeFileSync(fx.at('full.cjs'), `const fs = require('node:fs'), rename = fs.renameSync;
fs.renameSync = (from, to) => { if (to.endsWith('late-news.json')) throw new Error('no room'); return rename(from, to); };
require('node:module').syncBuiltinESMExports();\n`);
  const failed = await late({ NODE_OPTIONS: `--require=${fx.at('full.cjs')}` });
  assert.match(failed.out, /stopped: no room/);
  assert.equal(readState(fx.landing).conflicts[0].owed, true, 'a run is still owed');
  const other = spawn('flock', [join(fx.landing, 'late-news.lock'), 'sleep', '60'], { stdio: 'ignore', detached: true });
  t.after(() => { try { process.kill(-other.pid, 'SIGKILL'); } catch { /* gone */ } });
  await until(() => spawnSync('flock', ['-n', join(fx.landing, 'late-news.lock'), 'true']).status !== 0);
  const taken = await late();
  assert.match(taken.out, /another start is at work/);
  assert.equal(existsSync(fx.at('looked')), false, 'no run was begun');
  process.kill(-other.pid, 'SIGKILL');
  await late();
  assert.equal(existsSync(fx.at('looked')), true);
});

test('a run whose answer cannot be written is made three times and not more', async t => {
  const fx = contradicted(t, RED, facts({ device: B, success: false, seconds: 41 }));
  let runs = 0;
  for (let at = 0; at < 5; at += 1) {
    runs += (await start(fx, { during: () => writeFileSync(fx.at('fails'), '') })).runs.length;
    rmSync(fx.at('fails'), { force: true });
  }
  assert.equal(runs, 3);
  assert.equal(marks(fx).length, 0);
  fx.judge();
  assert.deepEqual(readState(fx.landing).conflicts.map(({ owed }) => owed), [false, false], 'and none of its conflicts is owed another');
});

test('a gate whose answer cannot be written is not run, at any start', async t => {
  const fx = contradicted(t, RED);
  fx.judge();
  writeFileSync(fx.at('fails'), '');
  for (let at = 0; at < 2; at += 1) assert.deepEqual((await start(fx)).runs, []);
  assert.match(fx.said.join('\n'), /eprfs: still owed a run: its answer could not be written: epr: no/);
  rmSync(fx.at('fails'));
  assert.equal((await start(fx)).runs.length, 1);
});

test('shadow runs nothing, asks nothing and writes no answer', async t => {
  const fx = contradicted(t, RED);
  const { runs, asked, marked } = await start(fx, { mode: 'shadow', green: Y });
  assert.deepEqual([runs, asked, marked, marks(fx)], [[], [], false, []]);
});

test('a state that is older than the marks gives no second run', async t => {
  const fx = contradicted(t, RED);
  fx.judge();
  const old = readFileSync(join(fx.landing, 'late-news.json'));
  await start(fx);
  writeFileSync(join(fx.landing, 'late-news.json'), old);
  let runs = 0;
  await run({ root: fx.root, env: { ...fx.env, GATE_CONFLICTS: 'on' }, say: () => {}, busy: () => null, sample: async () => { runs += 1; } });
  assert.equal(runs, 0);
});

test('the program judges, runs under a lock of its own and judges again', async t => {
  const fx = contradicted(t, RED), on = { GATE_CONFLICTS: 'on' };
  // No repository of gates here: the sampler ends as not comparable, which is an answer like another.
  const bin = fx.at('bin');
  mkdirSync(bin);
  writeFileSync(join(bin, 'pgrep'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  on.PATH = `${bin}:${process.env.PATH}`;
  const holder = spawn('flock', ['-o', join(fx.landing, 'late-news-run.lock'), 'sleep', '30'], { stdio: 'ignore' });
  t.after(() => holder.kill());
  await until(() => spawnSync('flock', ['-n', join(fx.landing, 'late-news-run.lock'), 'true']).status === 1);
  const second = await cli(fx, 'run', on);
  assert.match(second.out, /judged: 1 open conflict[^]*another late run is at work\n$/);
  assert.deepEqual(marks(fx), []);
  holder.kill();
  await until(() => spawnSync('flock', ['-n', join(fx.landing, 'late-news-run.lock'), 'true']).status === 0);
  const said = await cli(fx, 'run', on);
  assert.match(said.out, /judged: 1 [^]*a late run at [^]*the late run was not-comparable[^]*judged: 1 /);
  assert.deepEqual([said.status, marks(fx).map(([, outcome]) => outcome)], [0, ['not-comparable']]);
  const shadow = await cli(fx, 'run');
  assert.doesNotMatch(shadow.out, /late run at/);
});

test('start returns at once and judges in a process that has nothing of the push, and off starts nothing', async t => {
  const fx = device(t);
  fx.add(verdict(GREEN));
  fx.record('run');
  const off = [];
  for (const mode of ['off', undefined]) startLateNews({ root: fx.root, env: { ...fx.env, GATE_CONFLICTS: mode }, spawn: () => off.push(mode), write: line => off.push(line) });
  assert.deepEqual([off, existsSync(join(fx.landing, 'late-news.log'))], [[], false]);
  const seen = [];
  startLateNews({ root: fx.root, env: { ...fx.env, GIT_DIR: '/x', GATE_PUSH_RECORD: '/y', GATE_LIVE_RUN: '/z' }, spawn: (command, args, options) => { seen.push(args.slice(1), options); return { unref() {} }; } });
  assert.deepEqual(seen[0], ['judge', '--root', fx.root]);
  startLateNews({ root: fx.root, env: { ...fx.env, GATE_CONFLICTS: 'on', GATE_COMMIT: fx.base }, spawn: (command, args, options) => { seen.push(args.slice(1), options); return { unref() {} }; } });
  assert.deepEqual([seen[2], seen[3].env.GATE_COMMIT], [['run', '--root', fx.root], undefined]);
  assert.deepEqual([seen[1].detached, seen[1].env], [true, fx.env]);
  const said = spawnSync(process.execPath, [SELF, 'start', '--root', fx.root], { env: fx.env, encoding: 'utf8' });
  assert.deepEqual([said.status, said.stdout, said.stderr], [0, '', '']);
  await until(() => existsSync(join(fx.landing, 'late-news.log')) && /judged: 0 open/.test(readFileSync(join(fx.landing, 'late-news.log'), 'utf8')));
});

// ── The hook ─────────────────────────────────────────────────────────────────────────────────
function slice(from, to) {
  const at = HOOK.indexOf(from), end = HOOK.indexOf(to, at);
  assert.ok(at >= 0 && end > at, `the hook has ${from} .. ${to}`);
  return HOOK.slice(at, end);
}
const START = slice('late_news_start() {', '\n# After a landing on dev');
const BLOCK = slice('# ── Late news ──', '# ── Late news: end ──');

/** The hook's block with a stand-in for this file that writes down its arguments, then the hook's exit. */
function hook(t, { mode, done = '', body = '', file = true }) {
  const root = mkdtempSync(join(tmpdir(), 'late-news-hook-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'genesis/orchestrator'), { recursive: true });
  if (file) {
    writeFileSync(join(root, 'genesis/orchestrator/gate-late-news.mjs'), `import { appendFileSync } from 'node:fs';
appendFileSync('calls', process.argv[2] + ' ' + (process.env.ELOHIM_SESSION_ID ?? '-') + '\\n');\n${body}`);
  }
  const begun = Date.now();
  const said = spawnSync('bash', ['-c', `set -euo pipefail
HOOK_WORK_TREE=${root}; HOOK_ON_EXIT=first; first() { :; }; PHASE_L_DONE=
${START}
${BLOCK}
PHASE_L_DONE=${done}
for handler in $HOOK_ON_EXIT; do "$handler"; done
echo "end $HOOK_ON_EXIT"`], { cwd: root, encoding: 'utf8', env: { PATH: process.env.PATH, HOME: root, ELOHIM_SESSION_ID: 's', ...(mode ? { GATE_CONFLICTS: mode } : {}) } });
  const calls = join(root, 'calls');
  return { status: said.status, stdout: said.stdout, stderr: said.stderr, ms: Date.now() - begun, calls: existsSync(calls) ? readFileSync(calls, 'utf8').trim().split('\n') : [] };
}

test('the hook shows what is open first and starts late news when it ends without a landing agent', t => {
  const kept = hook(t, { mode: 'shadow', done: 'kept', body: "console.log('[late-news] x');" });
  assert.deepEqual([kept.status, kept.calls, kept.stdout], [0, ['show s', 'start s'], 'end first late_news_on_exit\n']);
  assert.match(kept.stderr, /^\[late-news\] x\n/);
  assert.deepEqual(hook(t, { mode: 'on', done: 'handed' }).calls, ['show s'], 'the landing agent does it after the landing');
  assert.deepEqual(hook(t, { mode: 'on', done: 'refused' }).calls, ['show s', 'start s']);
  for (const mode of [undefined, 'off']) {
    const off = hook(t, { mode });
    assert.deepEqual([off.status, off.calls, off.stdout, off.stderr], [0, [], 'end first\n', '']);
  }
  const older = hook(t, { mode: 'on', file: false });
  assert.deepEqual([older.status, older.calls, older.stderr], [0, [], ''], 'a checkout that has no late news yet');
});

test('late news that fails or hangs does not stop a push', t => {
  assert.equal(hook(t, { mode: 'on', body: 'process.exit(3);' }).status, 0);
  const hung = hook(t, { mode: 'on', done: 'handed', body: "process.on('SIGTERM', () => {}); setInterval(() => {}, 1000);" });
  assert.equal(hung.status, 0);
  assert.ok(hung.ms < 20_000, `${hung.ms} ms`);
});

test('a landing under a lease that the session keeps is written into the push record, and late news follows', t => {
  const root = mkdtempSync(join(tmpdir(), 'late-news-kept-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const record = join(root, 'record');
  writeFileSync(record, 'push - {}\n');
  const said = spawnSync('bash', ['-c', `set -uo pipefail
${slice('phase_l_push_record_after() {', '\n# GATE_CONFLICTS=shadow|on: what')}
${slice('phase_l_observe_kept_intent() {', '\nphase_l_handoff() {')}
phase_l_agent_bound() { echo 1; }; phase_l_agent_read_remote() { PHASE_L_REMOTE_SHA=x; }; phase_l_agent_landed() { :; }
phase_l_record_landed_intent() { :; }; phase_l_reexec_after() { echo reexec; }; phase_l_keep_tip() { echo keep; }; late_news_start() { echo news; cat "$GATE_PUSH_RECORD"; }
PHASE_L_PUSH_PID=; phase_l_observe_kept_intent`], { encoding: 'utf8', env: { PATH: process.env.PATH, LIVE_DEV_SHA: 'abc', GATE_PUSH_RECORD: record } });
  assert.equal(said.stdout, 'reexec\nnews\npush - {}\n\nlanded - {"commit":"abc"}\nkeep\n', said.stderr);
});
