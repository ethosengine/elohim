import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { countLines, fencePushes, governedRange, landings, landingsWithoutRow, ledgerRows, parseFenceStep, tipBefore } from './gate-fence-count.mjs';
import { fenceScopeStep } from './gate-fence-scope.mjs';

const T = 'a'.repeat(40);
const C = 'c'.repeat(40);
const D = 'd'.repeat(40);
const reading = (answer, extra = {}) => ({ answer, step: 'per-gate', reason: 'x', paths: [], tip: T, base: T, head: C, native: 'judge-unchanged', ...extra });
const row = (gate, read, extra = {}) => ({ run_id: 'pre-push-1', step: fenceScopeStep(gate, read), at: '2026-12-26T10:00:00Z', outcome: 'ran', status: 'green', ...extra });
const governedYes = () => true;
const LANDED = [{ at: '2026-12-26T10:30:00Z', commit: C, branch: 'dev' }];
const one = (rows, governed = governedYes, facts = { landed: LANDED }) => fencePushes(rows, governed, facts)[0];

test('a step is read back as the shadow wrote it', () => {
  const paths = ['a b:c,d', 'é'];
  assert.deepEqual(parseFenceStep(fenceScopeStep('g', reading('unobserved', { step: 'unobserved', reason: 'native answer: a;b=c', paths }))), {
    gate: 'g', answer: 'unobserved', paths,
    fields: { step: 'unobserved', T, b: T, c: C, native: 'judge-unchanged', why: 'native answer: a;b=c' },
  });
  for (const other of ['leg:brit-advisory', 'g', 'g:grade:x:y:z']) assert.equal(parseFenceStep(other), null, other);
  // A damaged fence row keeps its gate: lost, it would leave the push looking fully read.
  for (const damaged of ['g:fence-scope', 'g:fence-scope:would-refuse', 'g:fence-scope:would-refuse:none:step=read;why=%E0%A4%A', 'g:fence-scope:would-refuse:%:step=read',
    'g:fence-scope:would-refuse:none:T=a', 'g:fence-scope:would-refuse:none:step=table:x']) {
    assert.deepEqual([parseFenceStep(damaged).gate, parseFenceStep(damaged).answer], ['g', 'unreadable'], damaged);
  }
});

test('a push counts only when every gate was read and an admission was paid for', () => {
  const admit = reading('proposed-admit');
  const cases = [
    ['once ruled', /once the machinery definition is ruled/, [row('g', admit)]],
    ['once ruled', /ruled/, [row('g', admit), row('h', reading('would-refuse'))]],
    ['no', /h was not read \(native answer: x\)/, [row('g', admit), row('h', reading('unobserved', { step: 'unobserved', reason: 'native answer: x' }))]],
    ['no', /h was not read/, [row('g', admit), row('h', reading('would-refuse', { step: 'read', reason: 'cut' }))]],
    ['no', /h was not read \(its row is damaged\)/, [row('g', admit), { ...row('h', admit), step: 'h:fence-scope:unobserved:none:step=unobserved;why=%E0%A4%A' }]],
    ['no', /h was not read/, [row('g', admit), row('h', reading('garbage'))]],
    // Without the native word the candidate's own scripts judged themselves, as before that word was asked for.
    ['no', /g was admitted without the native answer/, [row('g', reading('proposed-admit', { native: undefined }))]],
    ['no', /g was admitted without the native answer/, [row('g', reading('proposed-admit', { native: 'whole-push' }))]],
    ['no', /h was admitted without the native answer/, [row('g', admit), row('h', reading('proposed-admit', { native: undefined }))]],
    ['no', /no gate reads proposed-admit/, [row('g', reading('would-refuse'))]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'reused' })]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'skipped', status: 'none' })]],
    ['no', /more than one range/, [row('g', admit), row('h', { ...admit, head: D })]],
    // A red under an admission is the failure the station looks for, also in a push that does not count.
    ['different', /g would have been admitted and its own run was red/, [row('g', admit, { status: 'red' }), row('h', reading('unobserved'))]],
  ];
  for (const [counts, why, rows] of cases) {
    const push = one(rows);
    assert.equal(push.counts, counts, push.why);
    assert.match(push.why, why);
  }
});

test('a landed commit counts once, by the push that landed it', () => {
  const push = (run, at, answer = 'proposed-admit', extra) => row('g', reading(answer, extra), { run_id: `pre-push-${run}`, at: `2026-12-26T${at}:00Z` });
  const counts = (rows, facts) => fencePushes(rows, governedYes, facts).map(({ counts: said, why }) => [said, why]);
  const ruled = ['once ruled', 'counts only once the machinery definition is ruled'];
  const other = ['no', 'no landing by this push is recorded'];
  const facts = { landed: LANDED };
  assert.deepEqual(counts([push(1, '10:00')], { landed: [] }), [other]);
  assert.deepEqual(counts([push(1, '10:00', 'proposed-admit', { head: D })], facts), [other]);
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:10'), push(3, '10:40')], facts), [other, ruled, other]);
  // The push that landed was not read, so an earlier one that was read does not stand in for it.
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:10', 'unobserved')], facts)[0], other);
  const both = { landed: [...LANDED, { at: '2026-12-26T11:00:00Z', commit: C, branch: 'main' }] };
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:40')], both), [ruled, ['no', 'its commit is already counted']]);
  // A lost line may hold any gate's answer. A red under an admission is said all the same.
  assert.match(counts([push(1, '10:00')], { ...facts, unreadable: 1 })[0].join(), /^no,ledger lines that could not be read \(1\)/);
  assert.equal(one([row('g', reading('proposed-admit'), { status: 'red' })], governedYes, { unreadable: 1 }).counts, 'different');
});

test('whether governance changed is read from the answers, else from the range, else unknown', () => {
  assert.equal(one([row('g', reading('would-refuse'))], () => assert.fail('the answer says it')).changed, true);
  const still = [row('g', reading('not-applicable', { step: 'trigger' }))];
  assert.deepEqual([one(still, () => false).changed, one(still, () => false).why], [false, 'no governance change']);
  assert.deepEqual([one(still, () => null).changed, one(still, () => null).why], [null, 'its governance change is unknown']);
  assert.equal(one([row('g', reading('unobserved', { step: 'unobserved', tip: null }))], () => assert.fail('no range to read')).changed, null);
  const asked = [];
  one(still, (...range) => { asked.push(range); return true; });
  assert.deepEqual(asked, [[T, C]]);
});

test('rows are grouped by push, and a gate run by hand is none', () => {
  const pushes = fencePushes([
    row('g', reading('would-refuse'), { run_id: 'pre-push-2', at: '2026-12-26T11:00:00Z' }), row('g', reading('would-refuse')), row('h', reading('would-refuse')),
    row('g', reading('would-refuse'), { run_id: 'just-3' }), { ...row('g', reading('would-refuse')), step: 'g' },
  ], governedYes);
  assert.deepEqual(pushes.map(push => [push.run, push.gates.length]), [['pre-push-1', 2], ['pre-push-2', 1]]);
});

test('a governance landing without a fence row is named, and one the ledger no longer reaches is not', () => {
  const log = `${'x'.repeat(5)}\n[pre-push] landing intent: recorded\n2026-12-25T10:00:00Z settle ${C} landed dev=${C.slice(0, 12)} tool=brit held=1s released=ok
2026-12-26T12:00:00Z settle ${D} landed main=${D.slice(0, 12)} tool=brit held=1s released=ok\n2026-12-26T12:00:00Z settle ${T} refused dev=x\n`;
  const landed = landings(log);
  assert.deepEqual(landed.map(({ commit, branch }) => [commit, branch]), [[C, 'dev'], [D, 'main']]);
  const facts = { landed, pushes: [], oldest: '2026-12-26T00:00:00Z', before: () => T, governed: governedYes };
  assert.deepEqual(landingsWithoutRow(facts), { missing: [landed[1]], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, governed: () => false }), { missing: [], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, before: () => null }), { missing: [], unknown: [landed[1]], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, oldest: undefined }), { missing: [], unknown: [], beyond: 2 });
  assert.deepEqual(landingsWithoutRow({ ...facts, pushes: [{ commit: D }] }), { missing: [], unknown: [], beyond: 1 });
  const said = countLines({ pushes: [], without: landingsWithoutRow(facts) }).join('\n');
  assert.match(said, /landing without a fence row: 2026-12-26T12:00:00Z d{12} on main changed governance/);
  assert.match(said, /older than the oldest ledger row: 1, not judged/);
  const reflog = `${T} ${C} n <m> 1 -0600\tfetch\n${C} ${D} n <m> 2 -0600\tfetch\n${'0'.repeat(40)} ${T} n <m> 0 -0600\tfetch\n`;
  assert.deepEqual([tipBefore(reflog, D), tipBefore(reflog, C), tipBefore(reflog, T), tipBefore('', D)], [C, T, null, null]);
});

test('a range is governed by the governance list or a pin, and an unreadable one is unknown', () => {
  const answer = (diff, table = 1) => governedRange({ root: `/count-${diff}-${table}`, spawn: (_, args) =>
    (args[0] === 'merge-base' ? { status: 0, stdout: `${T}\n` } : args[0] === 'diff' ? { status: diff === null ? 128 : 0, stdout: diff ?? '' } : { status: table, stdout: '' }) })(T, C);
  const raw = (path, mode = '100644') => `:${mode} ${mode} ${'1'.repeat(40)} ${'2'.repeat(40)} M\0${path}\0`;
  assert.equal(answer(raw('genesis/orchestrator/gate-runner.mjs')), true);
  assert.equal(answer(raw('elohim/brit', '160000')), true);
  assert.equal(answer(null), null);
  assert.equal(answer(raw('docs/a.md')), null, 'no table was read, so nothing says that the path is outside it');
});

test('the report shows each gate, the native word and its causes, and no control character', () => {
  const pushes = fencePushes([row('g', reading('unobserved', { step: 'unobserved', reason: 'native answer: \u001b[2J', native: undefined }))], governedYes);
  const said = countLines({ pushes, without: { missing: [], unknown: [], beyond: 0 }, unreadable: 1 });
  assert.match(said[0], /c{12} onto a{12}: governance changed: yes; counts: no/);
  assert.match(said[1], /^ {2}g: unobserved \[unobserved\] native=none ran\/green \(native answer: \\u\{1b\}\[2J\)$/);
  assert.match(said.at(-1), /could not be read: 1/);
  assert.deepEqual(ledgerRows(`${JSON.stringify(row('g', reading('x')))}\n{"a"\n{}\n`).unreadable, 2);
});
