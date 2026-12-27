import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { FENCE_ANSWER_SCHEMA, FENCE_FILE_SCHEMA, installedRelease, malformedAnswer, readFenceAnswer, unboundAnswer } from './gate-fence-answer.mjs';
import { FENCE_SCOPE_TABLE, NO_NATIVE_ANSWER } from './gate-fence-scope.mjs';

const id = letter => letter.repeat(40);
const facts = { head: id('c'), ref: 'refs/heads/dev', tip: id('a'), reader: { cid: 'bafyr', commit: id('e') }, tableBlob: id('b') };
const unchanged = (patch = {}) => ({
  schema: FENCE_ANSWER_SCHEMA, candidate: facts.head, destination: facts.tip, ref: facts.ref, base: id('d'),
  table: { path: FENCE_SCOPE_TABLE, blob: facts.tableBlob, version: 2 }, reader: { ...facts.reader, onDestination: true },
  answer: 'judge-unchanged', step: 'none', why: '', judge: [], verifier: [], grant: [], substrate: ['s'], checkout: [], ...patch,
});
const whole = (step, patch = {}) => unchanged({ answer: 'whole-push', step, why: 'because', ...patch });
const read = (text, patch = {}, env = {}) => readFenceAnswer({
  env: { GATE_FENCE_ANSWER: '/f', GATE_FENCE_ANSWER_SHA256: createHash('sha256').update(text).digest('hex'), ...env },
  readFile: () => Buffer.from(text), ...facts, ...patch,
});
const file = (answer, patch, env) => read(JSON.stringify({ schema: FENCE_FILE_SCHEMA, answer }), patch, env);

test('an answer about exactly this push is read', () => {
  assert.deepEqual(file(unchanged()), { answer: unchanged() });
  const early = whole('table', { table: { path: FENCE_SCOPE_TABLE, blob: null, version: null } });
  assert.deepEqual(file(early, { tableBlob: null }), { answer: early });
  assert.deepEqual(file(unchanged(), { tableBlob: null }), { why: 'table.blob differs' });
});

test('every binding is checked, and the one that differs is named', () => {
  for (const [name, patch] of Object.entries({
    candidate: { head: id('9') }, destination: { tip: id('9') }, ref: { ref: 'refs/heads/main' },
    'reader.cid': { reader: { ...facts.reader, cid: 'other' } }, 'reader.commit': { reader: { ...facts.reader, commit: id('9') } }, 'table.blob': { tableBlob: id('9') },
  })) assert.deepEqual(file(unchanged(), patch), { why: `${name} differs` });
  // A gate with no destination or no reader of its own has nothing to bind to.
  for (const [name, patch] of [['destination', { tip: null }], ['reader.cid', { reader: null }]]) assert.deepEqual(file(unchanged(), patch), { why: `${name} differs` });
  assert.equal(unboundAnswer(unchanged(), facts), null);
});

test('a hand-over that is absent, half, unread or altered is a cause', () => {
  const text = JSON.stringify({ schema: FENCE_FILE_SCHEMA, answer: unchanged() });
  assert.deepEqual(readFenceAnswer({ env: {}, ...facts }), { why: NO_NATIVE_ANSWER });
  assert.deepEqual(read(text, {}, { GATE_FENCE_ANSWER_SHA256: '' }), { why: 'half of the hand-over is missing' });
  assert.deepEqual(read(text, {}, { GATE_FENCE_ANSWER: undefined }), { why: 'half of the hand-over is missing' });
  assert.deepEqual(read(text, {}, { GATE_FENCE_ANSWER_SHA256: '0'.repeat(64) }), { why: 'digest differs' });
  assert.deepEqual(read(text, { readFile: () => { throw new Error('gone'); } }), { why: 'file unreadable' });
  assert.deepEqual(read('{'), { why: 'file is not JSON' });
  assert.deepEqual(read('[]'), { why: 'file schema' });
  assert.deepEqual(read(JSON.stringify({ schema: 'gate-fence-file@2', answer: unchanged() })), { why: 'file schema' });
  assert.deepEqual(read(JSON.stringify({ schema: FENCE_FILE_SCHEMA, why: 'no verb' })), { why: 'no verb', told: true });
  assert.deepEqual(read(JSON.stringify({ schema: FENCE_FILE_SCHEMA, why: 'no verb', answer: unchanged() })), { why: 'file holds neither an answer nor a cause' });
  assert.deepEqual(file({ ...unchanged(), step: 'reader' }), { why: 'malformed step' });
});

test('only a regular file is read, and a pipe with no writer is no wait', t => {
  const root = mkdtempSync(join(tmpdir(), 'fence-file-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const text = JSON.stringify({ schema: FENCE_FILE_SCHEMA, answer: unchanged() });
  writeFileSync(join(root, 'f'), text);
  assert.equal(spawnSync('mkfifo', [join(root, 'p')]).status, 0);
  // In a program of its own, so that a reader that waits is ended and does not hold this test.
  const module = new URL('./gate-fence-answer.mjs', import.meta.url).href;
  writeFileSync(join(root, 'say.mjs'), `import { readFenceFile } from ${JSON.stringify(module)};\nconst { why, answer } = readFenceFile(process.env);\nprocess.stdout.write(why ?? answer.answer);\n`);
  const say = name => {
    const env = { ...process.env, GATE_FENCE_ANSWER: join(root, name), GATE_FENCE_ANSWER_SHA256: createHash('sha256').update(text).digest('hex') };
    return spawnSync(process.execPath, [join(root, 'say.mjs')], { env, encoding: 'utf8', timeout: 5000 }).stdout;
  };
  assert.deepEqual(['f', 'p', '.', 'none'].map(say), ['judge-unchanged', 'file unreadable', 'file unreadable', 'file unreadable']);
});

test('every field of the answer is checked for form', () => {
  assert.equal(malformedAnswer(unchanged()), null);
  for (const step of ['destination', 'table', 'reader']) assert.equal(malformedAnswer(whole(step)), null, step);
  for (const [step, list] of [['shared-judge', 'judge'], ['verifier', 'verifier'], ['grant', 'grant'], ['checkout', 'checkout']]) {
    assert.equal(malformedAnswer(whole(step, { [list]: ['p'] })), null, step);
    assert.equal(malformedAnswer(whole(step)), list, `${step} names its paths`);
    assert.equal(malformedAnswer(unchanged({ [list]: ['p'] })), list, `an unchanged judge names no ${list}`);
  }
  assert.equal(malformedAnswer(whole('destination', { base: null, table: { path: FENCE_SCOPE_TABLE, blob: '', version: 0 } })), null);
  const table = patch => ({ table: { path: FENCE_SCOPE_TABLE, blob: id('b'), version: 2, ...patch } });
  const reader = patch => ({ reader: { ...facts.reader, onDestination: true, ...patch } });
  for (const [field, patch] of [
    ['schema', { schema: 'gate-fence@2' }], ['candidate', { candidate: 'c'.repeat(39) }], ['candidate', { candidate: '0'.repeat(40) }], ['destination', { destination: id('A') }],
    ['ref', { ref: 'refs/tags/x' }], ['ref', { ref: 'refs/heads/a b' }], ['base', { base: null }], ['answer', { answer: 'fine' }], ['step', { step: 'table' }],
    ['why', { why: 'x' }], ['table.path', table({ path: 'x' })], ['table.path', table({ more: 1 })], ['table.blob', table({ blob: null })], ['table.version', table({ version: 3 })],
    ['reader.cid', reader({ cid: '' })], ['reader.commit', reader({ commit: 'x' })], ['reader.onDestination', reader({ onDestination: false })], ['reader.onDestination', reader({ onDestination: 'true' })],
    ['substrate', { substrate: 'x' }], ['substrate', { substrate: [1] }], ['substrate', { substrate: [''] }], ['field this reader does not know', { extra: 1 }],
  ]) assert.equal(malformedAnswer(unchanged(patch)), field, JSON.stringify(patch));
  for (const [field, patch] of [['step', { step: 'none' }], ['why', { why: '' }], ['why', { why: 'a\nb' }], ['base', { base: '' }]]) assert.equal(malformedAnswer(whole('reader', patch)), field);
  for (const name of Object.keys(unchanged())) { const { [name]: _, ...rest } = unchanged(); assert.equal(malformedAnswer(rest), name); }
  for (const value of [null, [], 'x', 1]) assert.equal(malformedAnswer(value), 'schema');
});

test('the release is the device head with its own clean record, or nothing', t => {
  const root = mkdtempSync(join(tmpdir(), 'fence-release-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'bafyr'));
  writeFileSync(join(root, 'bafyr/epr'), '', { mode: 0o755 });
  writeFileSync(join(root, 'current.json'), JSON.stringify({ cid: 'bafyr' }));
  const release = record => { writeFileSync(join(root, 'bafyr/record.json'), JSON.stringify(record)); return installedRelease({ EPR_STORE: root }); };
  const clean = { cid: 'bafyr', tool: 'epr', treeClean: true, sourceCommit: id('e') };
  assert.deepEqual(release(clean), { path: join(root, 'bafyr/epr'), cid: 'bafyr', commit: id('e') });
  for (const patch of [{ cid: 'other' }, { tool: 'ark' }, { treeClean: false }]) assert.equal(release({ ...clean, ...patch }), null);
  assert.throws(() => installedRelease({ EPR_STORE: join(root, 'none') }));
});
