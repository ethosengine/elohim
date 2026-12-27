import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import fs, { appendFileSync, closeSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, statSync, writeFileSync, writeSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  BASIS_MEASURE, closedClosures, conflictGuard, conflictKey, conflictLogReader, MARK_MEASURE, mayReuse, owesRun, readConflictLog, rowFacts, writeLocalNote,
  wholeConflict, wholeRed, writeMark, writesWithin,
} from './gate-conflicts.mjs';

const X = '1'.repeat(64);
const Y = '2'.repeat(64);
const C = 'c'.repeat(40);
const D = 'd'.repeat(40);
const SIBLING = 'did:key:z6MkSibling';
const FACTS = Object.freeze({
  device: SIBLING, project: 'eprfs', closure: X, commit: C, observedAt: '2026-12-26T10:00:00Z', seconds: 40, success: false,
});

/** One flow log line, as epr stores it. */
const line = (slots, cid = 'bafyrow') => `${JSON.stringify({ cid, record: { kind: 'event', classifiedAs: slots } })}\n`;
const verdictSlots = (facts, extra = []) => ['run:observation', '.', 'reason:verdict', 'measure:gate-verdict@1', 'value:1', 'unit:verdicts',
  ...['project', 'closure', 'commit', 'observedAt', 'seconds', 'success'].filter(name => facts[name] !== null).map(name => `env:${name}=${facts[name]}`),
  ...extra, ...(facts.device ? [`via:${facts.device}`] : [])];
const raw = (facts, extra) => JSON.parse(line(verdictSlots(facts, extra)));
const markSlots = mark => ['run:observation', '.', `measure:${MARK_MEASURE}`, ...Object.entries(mark).map(([name, value]) => `env:${name}=${value}`)];
const note = success => `env:buildNote=${Buffer.from(JSON.stringify({ body: { success } })).toString('base64url')}`;

/**
 * A device with a flow log of its own and a stand-in epr. Like the real one it refuses an undeclared
 * measure, and two equal notes are one row.
 */
function device(t, { measures = [MARK_MEASURE, BASIS_MEASURE], body = '' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'conflicts-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const dir of ['store/bafyr', '.claude/epr-meta', '.eprfs/status']) mkdirSync(join(root, dir), { recursive: true });
  writeFileSync(join(root, 'store/current.json'), JSON.stringify({ cid: 'bafyr' }));
  writeFileSync(join(root, '.claude/epr-meta/measures.yaml'), measures.join('\n'));
  const log = join(root, '.eprfs/status/flows.jsonl');
  writeFileSync(log, '');
  writeFileSync(join(root, 'store/bafyr/epr'), `#!${process.execPath}
const fs = require('node:fs');
${body}
const args = process.argv.slice(2);
const all = flag => args.flatMap((arg, at) => (arg === flag ? [args[at + 1]] : []));
fs.writeFileSync(${JSON.stringify(join(root, 'argv'))}, JSON.stringify(args));
const [measure] = all('--measure');
if (!fs.readFileSync(all('--measures')[0], 'utf8').split('\\n').includes(measure)) { console.error('epr flow: invalid arguments: unknown measure'); process.exit(2); }
const slots = ['run:observation', '.', 'measure:' + measure, ...all('--env').map(pair => 'env:' + pair)];
const line = JSON.stringify({ cid: 'bafyrow', record: { kind: 'event', classifiedAs: slots } }) + '\\n';
const log = all('--root')[0] + '/.eprfs/status/flows.jsonl';
if (!fs.readFileSync(log, 'utf8').includes(line)) fs.appendFileSync(log, line);
`, { mode: 0o755 });
  const env = { PATH: process.env.PATH, HOME: root, EPR_STORE: join(root, 'store') };
  return {
    root, log, env, read: () => readConflictLog(log), argv: () => JSON.parse(readFileSync(join(root, 'argv'), 'utf8')),
    mark: (key, outcome, closure, runId, commit = C) => writeMark({ key, outcome, closure, commit, runId }, { root, env }),
  };
}
const read = (t, text) => {
  const { log } = device(t);
  writeFileSync(log, text);
  return readConflictLog(log);
};

test('one verdict has one key, from the raw log row, from the native reader and from its own facts', () => {
  const key = conflictKey('red', raw(FACTS));
  assert.match(key, /^[0-9a-f]{64}$/);
  const native = { ...FACTS, at: '2026-12-26T09:00:00Z', headSeq: 7, attestationId: 'bafyn', signedBuildRefused: 'signed-red: x', source: 'sibling' };
  assert.equal(conflictKey('red', native), key);
  assert.equal(conflictKey('red', rowFacts(raw(FACTS))), key);
  assert.deepEqual(rowFacts(raw(FACTS)), FACTS);
  // The log holds 40 or 40.0; the native reader prints 40.0.
  assert.equal(conflictKey('red', raw({ ...FACTS, seconds: '40.0' })), key);
  assert.equal(conflictKey('red', JSON.parse(JSON.stringify(native).replace('"seconds":40', '"seconds":40.0'))), key);
  // A row without a run time: the native reader prints null.
  const old = { ...FACTS, observedAt: null };
  assert.equal(conflictKey('red', raw(old)), conflictKey('red', { ...native, observedAt: null }));
  // The native reader cuts a long text; the same cut is made here.
  assert.equal(rowFacts(raw({ ...FACTS, observedAt: 'é'.repeat(241) })).observedAt, `${'é'.repeat(237)}...`);
  assert.equal(rowFacts(raw({ ...FACTS, observedAt: 'é'.repeat(240) })).observedAt, 'é'.repeat(240));
  // An own row has no device in the log.
  assert.equal(rowFacts(raw({ ...FACTS, device: null })).device, null);
});

test('the key names the row and not its note', () => {
  const key = conflictKey('signed-red', raw({ ...FACTS, success: true }));
  assert.equal(conflictKey('signed-red', raw({ ...FACTS, success: true }, [note(false)])), key);
  const others = [
    { commit: D }, { device: 'did:key:z6MkOther' }, { observedAt: '2026-12-26T10:00:01Z' }, { seconds: 41 }, { closure: Y }, { project: 'ark' }, { success: false },
  ].map(other => conflictKey('signed-red', raw({ ...FACTS, success: true, ...other })));
  assert.equal(new Set([key, ...others, conflictKey('withdrawn', raw({ ...FACTS, success: true }))]).size, others.length + 2);
});

test('a row that is no whole verdict has no key, as the native reader leaves it out', () => {
  const slots = verdictSlots(FACTS);
  const without = prefix => slots.filter(item => !item.startsWith(prefix));
  for (const cut of [without('env:commit='), without('env:success='), without('env:seconds='), without('reason:'), [...without('measure:'), 'measure:gate-verdict@2'],
    [...slots, 'env:closure=x'], [...slots, 'via:did:key:z6MkTwo'], [...without('env:seconds='), 'env:seconds=0x10'], [...without('env:commit='), 'env:commit=abc']]) {
    assert.equal(conflictKey('red', JSON.parse(line(cut))), null, cut.join(' '));
  }
  for (const no of [null, undefined, {}, { ...FACTS, device: undefined }, { ...FACTS, seconds: '40' }]) assert.equal(conflictKey('red', no), null);
  assert.throws(() => conflictKey('green', FACTS), TypeError);
});

test('the tag and the subject of a row are no slots, as for the native reader', t => {
  const key = conflictKey('red', FACTS);
  for (const subject of [`via:${SIBLING}`, 'env:closure=1', 'env:success=true', 'reason:q', 'measure:q']) {
    const slots = verdictSlots(FACTS);
    slots[1] = subject;
    const said = read(t, line(slots));
    assert.deepEqual([said.verdicts.length, conflictKey('red', JSON.parse(line(slots)))], [1, key], subject);
  }
  assert.deepEqual(read(t, line(['run:observation', `measure:${MARK_MEASURE}`])).marks, []);
});

test('a number of seconds is one the native reader takes: a zero below nothing is, a negative is not', () => {
  const zero = conflictKey('red', { ...FACTS, seconds: 0 });
  for (const seconds of ['-0', '-0.0', '-1e-400']) assert.equal(conflictKey('red', raw({ ...FACTS, seconds })), zero, seconds);
  for (const seconds of ['-1', '-0.5', '--0']) assert.equal(rowFacts(raw({ ...FACTS, seconds })), null, seconds);
});

test('green, red, green under one closure: three rows, and the last one counts', t => {
  const at = device(t);
  const key = conflictKey('signed-red', { ...FACTS, success: true });
  const said = [];
  for (const [outcome, runId] of [['green', 'r1'], ['red', 'r2'], ['green', 'r3']]) {
    assert.deepEqual(at.mark(key, outcome, X, runId), { ok: true });
    said.push(mayReuse(at.read(), X, [key]).reuse);
  }
  assert.deepEqual(said, [true, false, true]);
  assert.deepEqual(at.read().marks.map(mark => mark.runId), ['r1', 'r2', 'r3']);
  assert.deepEqual(at.read().marks[0], { key, outcome: 'green', closure: X, commit: C, runId: 'r1' });
});

test('an answer under another closure ends the late run and never opens this one', () => {
  for (const [outcome, closure] of [['superseded', Y], ['green', Y], ['superseded', X]]) {
    const log = { marks: [{ key: 'a'.repeat(64), outcome, closure }], unread: [] };
    assert.equal(owesRun(log, 'a'.repeat(64)), false, outcome);
    const said = mayReuse(log, X, ['a'.repeat(64)]);
    assert.deepEqual([said.reuse, said.key], [false, 'a'.repeat(64)], outcome);
  }
});

test('a red ends the late run and closes the closure that ran, also for a push with no conflict in front', () => {
  const [a, b] = ['a'.repeat(64), 'b'.repeat(64)];
  const log = { marks: [{ key: a, outcome: 'red', closure: Y }], unread: [] };
  assert.equal(owesRun(log, a), false);
  assert.equal(mayReuse(log, X, [a]).reuse, false);
  assert.deepEqual([mayReuse(log, Y, []).reuse, mayReuse(log, Y, []).key], [false, a]);
  assert.deepEqual([...closedClosures(log)], [[Y, [a]]]);
  assert.deepEqual(mayReuse(log, X, []), { reuse: true });
  // A green for one conflict does not answer the red of another.
  log.marks.push({ key: b, outcome: 'green', closure: Y });
  assert.equal(mayReuse(log, Y, [b]).key, a);
  log.marks.push({ key: a, outcome: 'green', closure: Y });
  assert.deepEqual(mayReuse(log, Y, [a, b]), { reuse: true });
  assert.equal(closedClosures(log).size, 0);
});

test('every conflict in front needs its own green', () => {
  const [a, b] = ['a'.repeat(64), 'b'.repeat(64)];
  const log = { marks: [{ key: a, outcome: 'green', closure: X }], unread: [] };
  assert.deepEqual(mayReuse(log, X, [a]), { reuse: true });
  assert.equal(mayReuse(log, X, [a, b]).key, b);
  assert.equal(owesRun(log, b), true);
  for (const missing of [undefined, null]) assert.equal(mayReuse(log, X, [a, missing]).reuse, false);
});

test('three runs that could not be compared are enough, and unknown answers nothing', () => {
  const key = 'a'.repeat(64);
  const log = { marks: [{ key, outcome: 'unknown', closure: X }], unread: [] };
  let runs = 0;
  while (owesRun(log, key) && runs < 9) { runs += 1; log.marks.push({ key, outcome: 'not-comparable', closure: null }); }
  assert.equal(runs, 3);
  assert.equal(mayReuse(log, X, [key]).reuse, false);
  assert.equal(owesRun({ marks: [], unread: [] }, null), false, 'a row without a key can hold no mark');
});

/** The guard of a gate with the key X over the flow log at `path`, without a state. */
const guardOf = path => conflictGuard({ mode: 'on', closure: X, readState: () => null, readLog: () => readConflictLog(path) });

test('two runs with the same facts are two conflicts, and one run is one, however often it is folded', t => {
  const { log } = device(t), run = (id, ...more) => line(verdictSlots(FACTS, [...(id ? [`env:runId=${id}`] : []), ...more]));
  const add = (...lines) => appendFileSync(log, lines.join('')), guard = guardOf(log);
  const answer = keys => add(...keys.map(key => line(markSlots({ key, outcome: 'green', closure: X, commit: C, runId: 'r' }))));
  add(run('one'));
  const [first, ...none] = guard.open([]);
  assert.deepEqual([first, none], [conflictKey('red', FACTS), []]);
  answer([first]);
  assert.equal(guard.against([], { own: true }), null);
  add(run('one', note(false)));
  assert.equal(guard.against([], { own: true }), null, 'the same run with a new note');
  // It comes after the answer, and the native row beside it, which names no run, is the first one.
  add(run('two'));
  assert.match(guard.against([FACTS], { own: true }), /^no green run under this closure has answered the conflict/);
  const both = guard.open([FACTS]);
  assert.deepEqual([both.length, both.includes(first)], [2, true]);
  // A third that comes while a run answers these two stays open.
  add(run('three'));
  answer(both);
  assert.match(guard.against([], { own: true }), /^no green run/);
  answer(guard.open([]));
  assert.equal(guard.against([], { own: true }), null);
  // A record that names no run is told from another by the rest of it.
  add(run(null), run(null, note(false)));
  assert.deepEqual(readConflictLog(log).verdicts.map(({ nth }) => nth), [1, 1, 2, 3, 4, 4]);
  assert.equal(conflictKey('withdrawn', { ...FACTS, nth: 2 }), conflictKey('withdrawn', FACTS));
});

test('an answered red frees this device\'s own green and no other device\'s, wherever the red is known', t => {
  for (const from of [SIBLING, 'did:key:z6MkWithdrawn', null]) {
    const { log } = device(t), red = { ...FACTS, device: from }, guard = guardOf(log), key = conflictKey('red', red);
    writeFileSync(log, line(verdictSlots(red)) + line(markSlots({ key, outcome: 'green', closure: X, commit: C, runId: 'r' })));
    // The present answer of the native reader does not have it.
    assert.equal(guard.against([], { own: true }), null);
    assert.match(guard.against([], { own: false }), /^a red under this closure is answered for this device's own green alone; the record is of /);
    assert.match(guard.against([red], { own: false }), /own green alone/);
  }
});

test('an entry of the state whose key is no text is no conflict and no red', () => {
  const conflict = { key: 'a'.repeat(64), closure: X, project: 'eprfs', kind: 'red', device: null, commit: C };
  assert.deepEqual([wholeConflict(conflict), wholeRed(conflict)], [true, true]);
  for (const [field, no] of [['key', ['a'.repeat(64)]], ['closure', [X]]]) {
    assert.deepEqual([wholeConflict({ ...conflict, [field]: no }), wholeRed({ ...conflict, [field]: no })], [false, false], field);
  }
  assert.equal(wholeConflict({ ...conflict, commit: [C] }), false);
});

test('only a regular file is read, no further than it was, and what is not whole keeps every green out', t => {
  const { root, log } = device(t), good = line(markSlots({ key: 'a'.repeat(64), outcome: 'green', closure: X, commit: C, runId: 'r' }));
  const pipe = join(root, 'pipe');
  assert.equal(spawnSync('mkfifo', [pipe]).status, 0);
  for (const path of [pipe, root]) assert.match(readConflictLog(path).unread[0].why, /no regular file/);
  assert.match(guardOf(pipe).against([], { own: true }), /^the marks could not be read/);
  // The file changes between its size and its first byte.
  const during = change => {
    const real = fs.readSync;
    let once = true;
    fs.readSync = (...args) => { if (once) { once = false; change(); } return real(...args); };
    syncBuiltinESMExports();
    try { return readConflictLog(log); } finally { fs.readSync = real; syncBuiltinESMExports(); }
  };
  writeFileSync(log, good);
  const grown = during(() => appendFileSync(log, `${good}{"cut`));
  assert.deepEqual([grown.marks.length, grown.unread], [1, []]);
  writeFileSync(log, good.repeat(3));
  assert.match(during(() => writeFileSync(log, good)).unread[0].why, /became shorter/);
});

test('the log is read again only when it has changed, and a failed read is never kept', t => {
  const { log } = device(t), read = conflictLogReader(log), good = line(markSlots({ key: 'a'.repeat(64), outcome: 'green', closure: X, commit: C, runId: 'r' }));
  const before = read();
  assert.equal(read(), before);
  appendFileSync(log, good);
  assert.deepEqual([read() === before, read().marks.length], [false, 1]);
  appendFileSync(log, '{"cut');
  assert.equal(read().unread.length, 1);
  assert.notEqual(read(), read(), 'an unread log is asked again');
});

test('the marks of one answer have one common limit', () => {
  let now = 0;
  const calls = [], within = writesWithin({ root: '/r', env: {}, spawn: (command, args, options) => {
    if (!args.includes('note')) return { status: 0, stdout: '/r\n' };
    calls.push(options.timeout);
    now += 25_000;
    return { status: null, signal: 'SIGKILL' };
  } }, { clock: () => now });
  const said = ['a', 'b', 'c', 'd'].map(key => writeMark({ key: key.repeat(64), outcome: 'unknown', commit: C, runId: 'r' }, within()).why);
  assert.deepEqual(calls, [60_000, 35_000, 10_000]);
  assert.match(said[3], /the time for the answers \(60 s\) is over/);
});

test('a log over 64 MiB is read to its end, also where a line crosses a chunk', t => {
  const { log } = device(t);
  const key = 'a'.repeat(64);
  const fd = openSync(log, 'w');
  // An odd length of two-byte letters puts the chunk ends inside letters and lines.
  const filler = line([`reason:${'é'.repeat(700_001)}`]);
  writeSync(fd, line(markSlots({ key, outcome: 'red', closure: X, commit: C, runId: 'r1' })));
  for (let i = 0; i < 48; i += 1) writeSync(fd, filler);
  writeSync(fd, line(verdictSlots(FACTS), 'bafylast'));
  writeSync(fd, line(markSlots({ key, outcome: 'green', closure: X, commit: C, runId: 'r2' })));
  closeSync(fd);
  assert.ok(statSync(log).size > 64 * 1024 * 1024);
  const said = readConflictLog(log);
  assert.deepEqual(said.unread, []);
  assert.deepEqual(said.marks.map(mark => mark.runId), ['r1', 'r2']);
  assert.deepEqual(said.verdicts, [{ cid: 'bafylast', noteSaysRed: false, nth: 1, ...FACTS }]);
});

test('a letter cut by a chunk end stays whole, and a short last chunk ends where it ends', t => {
  const short = line(['reason:short']);
  const named = line(verdictSlots({ ...FACTS, project: 'é' }));
  // The first byte of the letter is the last one of the first 1 MiB chunk.
  const before = (1 << 20) - 1 - Buffer.from(named).indexOf('é');
  const rows = Math.floor(before / short.length) - 1;
  const pad = line([`reason:${'x'.repeat(before - rows * short.length - line(['reason:']).length)}`]);
  const said = read(t, `${short.repeat(rows)}${pad}${named}`);
  assert.deepEqual([said.unread, said.verdicts.map(row => row.project)], [[], ['é']]);
});

test('what cannot be read is said, and then nothing is reused and no run is owed', t => {
  const key = 'a'.repeat(64);
  const good = line(markSlots({ key, outcome: 'green', closure: X, commit: C, runId: 'r1' }));
  const whole = read(t, `${good}\n${line(['reason:a line\u2028and a \u2029paragraph'])}`);
  assert.deepEqual([whole.unread, mayReuse(whole, X, [key])], [[], { reuse: true }]);
  // One bad byte in the measure of a red mark: decoded, the row would be of no measure and pass unseen.
  const badByte = Buffer.from(line(markSlots({ key, outcome: 'red', closure: X, commit: C, runId: 'r2' })));
  badByte[badByte.indexOf(MARK_MEASURE) + 5] = 0xff;
  const cases = [
    [`${good}${good.slice(0, 80)}`, 2, /last line is cut/],
    // The bytes are whole and only the newline is missing: epr refuses that too.
    [good.trimEnd(), 1, /last line is cut/],
    [`${good}${good.slice(0, 80)}\n${good}`, 2, /line is damaged/],
    [`${good}{}\n`, 2, /no flow record/],
    [Buffer.concat([Buffer.from(good), badByte]), 2, /not UTF-8/],
  ];
  for (const [text, at, why] of cases) {
    const said = read(t, text);
    assert.equal(said.unread[0]?.line, at, text.slice(-90));
    assert.match(said.unread[0].why, why);
    assert.match(mayReuse(said, X, [key]).why, /could not be read/);
    assert.equal(owesRun(said, 'b'.repeat(64)), false);
    assert.equal(closedClosures(said), null);
  }
  const none = readConflictLog(join(tmpdir(), 'no-such-dir/flows.jsonl'));
  assert.equal(none.unread[0].line, 0);
  assert.equal(mayReuse(none, X, []).reuse, false);
});

test('a malformed mark counts only for the key and the closure it names, and a later green ends it', t => {
  const [a, b] = ['a'.repeat(64), 'b'.repeat(64)];
  const cid = `baf${'c'.repeat(56)}`;
  const mark = (key, outcome, closure) => line(markSlots({ key, outcome, closure, commit: C, runId: 'r' }));
  const good = mark(a, 'green', X) + mark(b, 'green', Y);
  const reuse = said => [mayReuse(said, X, [a]).reuse, mayReuse(said, Y, [b]).reuse];

  // The note anyone can write by hand, without one env slot.
  const bare = read(t, good + line(['run:observation', '.', `measure:${MARK_MEASURE}`, 'value:1'], cid));
  assert.deepEqual([bare.unread, reuse(bare), owesRun(bare, 'c'.repeat(64)), closedClosures(bare).size], [[], [true, true], true, 0]);
  assert.deepEqual([bare.marks[2].key, bare.marks[2].outcome], [cid, 'malformed']);

  const both = markSlots({ key: a, outcome: 'green', closure: X, commit: C, runId: 'r' });
  for (const [slots, key] of [
    [markSlots({ key: a, outcome: 'purple', closure: X, commit: C, runId: 'r' }), a],
    [[...both, 'env:outcome=red'], a],
    // Without a closure it stands wherever its key was answered.
    [markSlots({ key: a, outcome: 'red', commit: C, runId: 'r' }), a],
    // Without a key it is named by its row.
    [markSlots({ outcome: 'red', closure: X, commit: C, runId: 'r' }), cid],
  ]) {
    const said = read(t, good + line(slots, cid));
    assert.deepEqual([said.unread, reuse(said), [...closedClosures(said)]], [[], [false, true], [[X, [key]]]], slots.join(' '));
    assert.equal(mayReuse(said, X, []).key, key);
    assert.deepEqual(reuse(read(t, good + line(slots, cid) + mark(key, 'green', X))), [true, true]);
  }
  // It ends no owed run and is no answer to one.
  assert.equal(owesRun(read(t, line(markSlots({ key: a, outcome: 'red', commit: C, runId: 'r' }))), a), true);

  const whole = { v: 1, project: 'eprfs', closure: X, commit: C, row: FACTS };
  const without = [{ v: 2 }, { project: null }, { closure: undefined }, { commit: C.slice(1) }, { row: { ...FACTS, success: 'yes' } }, { row: null }]
    .map(part => `env:basis=${JSON.stringify({ ...whole, ...part })}`);
  for (const bad of ['env:basis={"v":', 'env:basis=1', 'env:basis=null', 'env:other=1', ...without]) {
    const said = read(t, good + line(['run:observation', '.', `measure:${BASIS_MEASURE}`, bad], cid));
    assert.deepEqual([said.unread, said.bases, reuse(said)], [[], [{ cid, basis: null }], [true, true]], bad);
  }
});

test('the reader gives bases and verdicts, and no mark or basis of another device', t => {
  const key = 'a'.repeat(64);
  const basis = { v: 1, project: 'eprfs', closure: X, commit: C, row: FACTS, why: 'a=b; "c"' };
  const mark = markSlots({ key, outcome: 'red', closure: X, commit: C, runId: 'r1' });
  const said = read(t, [
    line(['run:observation', '.', `measure:${BASIS_MEASURE}`, `env:basis=${JSON.stringify(basis)}`], 'bafybasis'),
    line(['run:observation', '.', `measure:${BASIS_MEASURE}`, 'env:basis={}', `via:${SIBLING}`]),
    line([...mark, `via:${SIBLING}`]),
    line(verdictSlots({ ...FACTS, success: true }, [note(false)]), 'bafya'),
    line(verdictSlots({ ...FACTS, success: true }, [note(true)]), 'bafyb'),
    line(verdictSlots(FACTS, [note(false)]), 'bafyc'),
    line(verdictSlots({ ...FACTS, success: true }, ['env:buildNote=%%']), 'bafyd'),
  ].join(''));
  assert.deepEqual(said.bases, [{ cid: 'bafybasis', basis }]);
  assert.deepEqual([said.marks, said.unread], [[], []]);
  assert.deepEqual(said.verdicts.map(row => [row.cid, row.noteSaysRed]), [['bafya', true], ['bafyb', false], ['bafyc', false], ['bafyd', false]]);
});

test('a mark goes to the device log with the registry of this checkout, and a bad one is never written', t => {
  const at = device(t);
  const key = 'a'.repeat(64);
  assert.deepEqual(at.mark(key, 'not-comparable', null, 'r1'), { ok: true });
  assert.deepEqual(at.argv(), ['flow', 'note', '--kind', 'observation', '--measure', MARK_MEASURE, '--subject', '.', '--value', '1',
    '--env', `key=${key}`, '--env', 'outcome=not-comparable', '--env', `commit=${C}`, '--env', 'runId=r1',
    '--measures', join(at.root, '.claude/epr-meta/measures.yaml'), '--root', at.root]);
  assert.deepEqual(at.mark(`baf${'a'.repeat(56)}`, 'unknown', X, 'r2'), { ok: true });
  const before = readFileSync(at.log, 'utf8');
  for (const bad of [['short', 'green', X, 'r'], [key, 'purple', X, 'r'], [key, 'green', null, 'r'], [key, 'red', null, 'r'], [key, 'superseded', null, 'r'],
    [key, 'green', 'x', 'r'], [key, 'green', X, undefined], [key, 'green', X, 'a b'], [key, 'green', X, 'r', 'HEAD']]) {
    const said = at.mark(...bad);
    assert.equal(said.ok, false, bad.join(' '));
    assert.ok(said.why);
  }
  assert.equal(readFileSync(at.log, 'utf8'), before);
});

test('a note that carries a whole basis comes back as it was written, dated by its commit', t => {
  const at = device(t);
  const basis = { v: 1, project: 'eprfs', closure: X, commit: C, row: FACTS, view: { devices: { [SIBLING]: { seq: 1, root: '"x=y"\n' } } } };
  assert.deepEqual(writeLocalNote(BASIS_MEASURE, { basis: JSON.stringify(basis) }, { root: at.root, env: at.env, datedBy: C }), { ok: true });
  assert.deepEqual(at.read().bases, [{ cid: 'bafyrow', basis }]);
  assert.equal(at.argv()[at.argv().indexOf('--dated-by') + 1], C);
});

test('a write that fails says why and never throws', t => {
  const key = 'a'.repeat(64);
  assert.match(device(t, { measures: [] }).mark(key, 'green', X, 'r').why, /unknown measure/);
  assert.equal(device(t, { body: 'process.exit(3);' }).mark(key, 'green', X, 'r').why, 'exit 3');
  // Also an epr that does not hear the first signal.
  const slow = device(t, { body: "process.on('SIGTERM', () => {}); const end = Date.now() + 6_000; const wait = () => (Date.now() < end ? setTimeout(wait, 50) : process.exit(1)); wait(); return;" }), begun = Date.now();
  assert.match(writeMark({ key, outcome: 'green', closure: X, commit: C, runId: 'r' }, { root: slow.root, env: slow.env, timeout: 1_000 }).why, /append is unconfirmed/);
  assert.ok(Date.now() - begun < 5_000, 'the limit holds');
  const broken = { root: slow.root, env: slow.env, spawn: () => { throw new Error('no process'); } };
  assert.match(writeMark({ key, outcome: 'green', closure: X, commit: C, runId: 'r' }, broken).why, /no process/);
});

test('the registry declares both measures and neither crosses', () => {
  const registry = readFileSync(new URL('../../.claude/epr-meta/measures.yaml', import.meta.url), 'utf8');
  const { crosses } = JSON.parse(readFileSync(new URL('../agentic/pool-policy.json', import.meta.url), 'utf8')).berth.channel;
  for (const [measure, slots] of [[MARK_MEASURE, 'key, outcome, closure, commit, runId'], [BASIS_MEASURE, 'basis']]) {
    const row = registry.split(/\n(?= {2}- id: )/).find(item => item.startsWith(`  - id: ${measure.split('@')[0]}\n    version: 1\n`));
    assert.ok(row?.includes(`env-sensitivity: [${slots}]`) && row.includes('status: active'), measure);
    assert.equal(crosses[measure], undefined);
  }
});
