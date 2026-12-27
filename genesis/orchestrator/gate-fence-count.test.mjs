import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { countLines, fencePushes, governedRange, landings, landingsWithoutRow, ledgerRows, parseConfirmStep, parseFenceStep, tipBefore } from './gate-fence-count.mjs';
import { fenceConfirmStep } from './gate-fence-ask.mjs';
import { fenceScopeStep } from './gate-fence-scope.mjs';

const T = 'a'.repeat(40);
const C = 'c'.repeat(40);
const D = 'd'.repeat(40);
const reading = (answer, extra = {}) => ({ answer, step: 'per-gate', reason: 'x', paths: [], tip: T, base: T, head: C, mint: D, reader: 'bafyr', source: D, native: 'judge-unchanged', ...extra });
const row = (gate, read, extra = {}) => ({ run_id: 'pre-push-1', step: fenceScopeStep(gate, read), at: '2026-12-26T10:00:00Z', outcome: 'ran', status: 'green', ...extra });
const again = (said = {}, extra = {}) => ({ run_id: 'pre-push-1', at: '2026-12-26T10:05:00Z', outcome: 'skipped', status: 'none',
  step: fenceConfirmStep({ outcome: 'same', candidate: C, destination: T, ref: 'refs/heads/dev', ...said }), ...extra });
// The first row the hook writes for a push, and a row that says nothing of a fence or a commit.
const leg = (extra = {}) => ({ run_id: 'pre-push-1', step: 'leg:submodules', at: '2026-12-26T09:59:00Z', outcome: 'ran', status: 'green', ...extra });
const governedYes = () => true;
const LANDED = [{ at: '2026-12-26T10:30:00Z', commit: C, branch: 'dev', run: 'pre-push-1' }];
const one = (rows, governed = governedYes, facts = { landed: LANDED }) => fencePushes([leg(), ...rows], governed, facts)[0];

test('a step is read back as the shadow wrote it', () => {
  const paths = ['a b:c,d', 'é'];
  assert.deepEqual(parseFenceStep(fenceScopeStep('g', reading('unobserved', { step: 'unobserved', reason: 'native answer: a;b=c', paths }))), {
    gate: 'g', answer: 'unobserved', paths,
    fields: { step: 'unobserved', T, b: T, c: C, mint: D, reader: 'bafyr', source: D, native: 'judge-unchanged', why: 'native answer: a;b=c' },
  });
  assert.deepEqual(parseFenceStep(fenceScopeStep('g', reading('would-refuse', { step: 'range', reason: 'other: a..b' }))).fields,
    { step: 'range', T, b: T, c: C, mint: D, reader: 'bafyr', source: D, native: 'judge-unchanged', why: 'other: a..b' });
  for (const other of ['leg:brit-advisory', 'g', 'g:grade:x:y:z']) assert.equal(parseFenceStep(other), null, other);
  // A damaged fence row keeps its gate: lost, it would leave the push looking fully read.
  for (const damaged of ['g:fence-scope', 'g:fence-scope:would-refuse', 'g:fence-scope:would-refuse:none:step=read;why=%E0%A4%A', 'g:fence-scope:would-refuse:%:step=read',
    'g:fence-scope:would-refuse:none:T=a', 'g:fence-scope:would-refuse:none:step=range;step=ordinary', 'g:fence-scope:would-refuse:none:step=a;', 'g:fence-scope:would-refuse:none:step=a;;T=b',
    'g:fence-scope:would-refuse:none:step=a;T', 'g:fence-scope:would-refuse:none:step=a;T=', 'g:fence-scope:would-refuse:none:step=a;=b', 'g:fence-scope:would-refuse:none:step=a b', 'g:fence-scope:would-refuse:none:step=a;T=b=c',
    'g:fence-scope:would-refuse:none:step=table:x']) {
    assert.deepEqual([parseFenceStep(damaged).gate, parseFenceStep(damaged).answer], ['g', 'unreadable'], damaged);
  }
});

test('a push counts only when every gate was read and an admission was paid for', () => {
  const admit = reading('proposed-admit');
  const cases = [
    ['yes', /the native answer held and the commit landed/, [row('g', admit), again()]],
    ['yes', /landed/, [row('g', admit), row('h', reading('would-refuse')), again()]],
    ['no', /h was not read \(native answer: x\)/, [row('g', admit), row('h', reading('unobserved', { step: 'unobserved', reason: 'native answer: x' }))]],
    ['no', /h was not read/, [row('g', admit), row('h', reading('would-refuse', { step: 'read', reason: 'cut' }))]],
    ['no', /h was not read \(its row is damaged\)/, [row('g', admit), { ...row('h', admit), step: 'h:fence-scope:unobserved:none:step=unobserved;why=%E0%A4%A' }]],
    ['no', /h was not read/, [row('g', admit), row('h', reading('garbage'))]],
    // Without the native word the candidate's own scripts judged themselves, as before that word was asked for.
    ['no', /g was admitted without the native answer/, [row('g', reading('proposed-admit', { native: undefined }))]],
    ['no', /g was admitted without the native answer/, [row('g', reading('proposed-admit', { native: 'whole-push' }))]],
    ['no', /h was admitted without the native answer/, [row('g', admit), row('h', reading('proposed-admit', { native: undefined }))]],
    ['no', /no gate reads proposed-admit/, [row('g', reading('would-refuse'))]],
    // A push the range check refuses was read, and one whose ranges could not be read was not.
    ['no', /g was refused for its range \(other range\)/, [row('g', reading('would-refuse', { step: 'range', reason: 'other range' }))]],
    // A fetch between two gates: the first saw another range, and the next one no longer could.
    ['no', /h was refused for its range \(other range\)/, [row('h', reading('would-refuse', { step: 'range', reason: 'other range' })), row('g', admit), again()]],
    ['no', /h was refused for its range \(other range\)/, [row('g', admit), row('h', reading('would-refuse', { step: 'range', reason: 'other range' })), again()]],
    ['no', /do not all name one whole range/, [row('h', reading('would-refuse', { base: D })), row('g', admit), again()]],
    ['no', /h was not read \(a range: cut\)/, [row('g', admit), row('h', reading('unobserved', { step: 'unobserved', reason: 'a range: cut' }))]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'reused' }), again()]],
    // One paid run does not speak for another gate's admission.
    ...[{ outcome: 'reused' }, { outcome: 'skipped', status: 'none' }].flatMap(unpaid => [[row('g', admit), row('h', admit, unpaid), again()], [row('h', admit, unpaid), row('g', admit), again()]]
      .map(rows => ['no', /^the admission of h was not compared with a paid run$/, rows])),
    ['yes', /landed/, [row('g', admit), row('h', admit), row('i', reading('would-refuse'), { outcome: 'reused' }), again()]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'skipped', status: 'none' }), again()]],
    ['no', /do not all name one whole range/, [row('g', admit), row('h', { ...admit, head: D })]],
    // An admission names the whole range, its row's commit and its reader. What another gate names does not stand in.
    ...['tip', 'base', 'head'].flatMap(name => [undefined, 'x'].map(value => ['no', /do not all name one whole range/, [row('g', { ...admit, [name]: value }), again()]])),
    ['no', /do not all name one whole range/, [row('g', { ...admit, tip: undefined, head: D }), row('h', reading('would-refuse')), again()]],
    ['no', /do not all name one whole range/, [row('g', admit), row('h', reading('would-refuse', { base: undefined })), again()]],
    ...[{ mint: undefined }, { mint: 'x' }, { reader: undefined }, { source: undefined }].map(part =>
      ['no', /the admission of g does not name its row's commit and its reader/, [row('g', { ...admit, ...part }), again()]]),
    ['no', /h was not read/, [row('g', admit), row('h', admit, { status: 'grün' }), again()]],
    ['no', /h was read by the live rule/, [row('g', admit), row('h', reading('proposed-admit', { mode: 'live' }), { outcome: 'reused' }), again()]],
    // A red under an admission is the failure the station looks for, also in a push that does not count.
    ['different', /g would have been admitted and its own run was red/, [row('g', admit, { status: 'red' }), row('h', reading('unobserved'))]],
  ];
  for (const [counts, why, rows] of cases) {
    const push = one(rows);
    assert.equal(push.counts, counts, push.why);
    assert.match(push.why, why);
  }
});

test('a landed commit counts once, by the push whose id stands with its landing', () => {
  const push = (run, at, answer = 'proposed-admit', extra) => row('g', reading(answer, extra), { run_id: `pre-push-${run}`, at: `2026-12-26T${at}:00Z` });
  const confirmed = rows => rows.flatMap(gate => [gate, again({ candidate: parseFenceStep(gate.step).fields.c }, { run_id: gate.run_id, at: gate.at })]);
  const counts = (rows, landed, facts) => fencePushes([leg(), ...confirmed(rows)], governedYes, { landed, ...facts }).map(({ counts: said, why }) => [said, why]);
  const by = (run, extra) => ({ ...LANDED[0], run: run && `pre-push-${run}`, ...extra });
  const ruled = ['yes', 'every gate was read, the native answer held and the commit landed'];
  const other = ['no', 'no landing on dev by this push is recorded'];
  const three = [push(1, '10:00'), push(2, '10:10'), push(3, '10:40')];
  // The times decide nothing.
  for (const at of ['2026-12-26T09:00:00Z', '2026-12-26T12:00:00Z']) assert.deepEqual(counts(three, [by(2, { at })]), [other, ruled, other]);
  // No landing, one that names no push, one of another commit, and one on main.
  for (const landed of [[], [by(null)], [by(1, { commit: D })], [by(1, { branch: 'main' })]]) assert.deepEqual(counts([push(1, '10:00')], landed), [other]);
  // The push that landed was not read, so another one of the same commit does not stand in for it.
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:10', 'unobserved')], [by(2)])[0], other);
  assert.deepEqual(counts(three, [by(1), by(3)]), [ruled, other, ['no', 'its commit is already counted']]);
  // A lost line may hold any gate's answer. A red under an admission is said all the same.
  assert.match(counts([push(1, '10:00')], LANDED, { unreadable: 1 })[0].join(), /^no,ledger lines that could not be read \(1\)/);
  assert.equal(one([row('g', reading('proposed-admit'), { status: 'red' })], governedYes, { unreadable: 1 }).counts, 'different');
});

test('an id that holds two pushes never counts, and any id the hook used is a push', () => {
  const attempt = [leg(), row('g', reading('proposed-admit')), again()];
  const said = rows => fencePushes(rows, governedYes, { landed: LANDED }).map(({ counts, why }) => [counts, why]);
  assert.deepEqual(said([...attempt, leg()]), [['no', 'its rows are those of more than one push']]);
  assert.equal(said([leg(), row('g', reading('proposed-admit'), { status: 'red' }), leg()])[0][0], 'different');
  const mine = attempt.map(each => ({ ...each, run_id: 'mine' }));
  assert.equal(fencePushes(mine, governedYes, { landed: [{ ...LANDED[0], run: 'mine' }] })[0].counts, 'yes');
});

test('a push counts only when the native answer was heard again after its last gate, and was the same', () => {
  const gate = row('g', reading('proposed-admit'));
  const cases = [
    ['no', /^no second native ask confirms its answers$/, [gate]],
    ['no', /\(changed: reader\.cid\)$/, [gate, again({ outcome: 'changed', field: 'reader.cid', paths: [] })]],
    ['no', /\(changed: answer \(a, b\)\)$/, [gate, again({ outcome: 'changed', field: 'answer', paths: ['a', 'b'] })]],
    ['no', /\(unobserved: cut\)$/, [gate, again({ outcome: 'unobserved', why: 'cut' })]],
    // Whatever a damaged row carries, only a whole `same` confirms.
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: 'fence-confirm:unobserved:why=' })]],
    ['no', /\(unobserved: no cause\)$/, [gate, again({}, { step: again().step.replace(':same:', ':unobserved:') })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: `${again().step.replace(':same:', ':changed:')};field=;why=` })]],
    ['no', /\(garbage: no cause\)$/, [gate, again({}, { step: again().step.replace(':same:', ':garbage:') })]],
    ['no', /\(same: it also names a cause\)$/, [gate, again({}, { step: `${again().step};why=cut` })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: 'fence-confirm:same:T=%' })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: 'fence-confirm:same' })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: `${again().step}:x` })]],
    ['no', /it is about another push/, [gate, again({ candidate: D })]],
    ['no', /it is about another push/, [gate, again({ destination: D })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: again().step.replace('T=', `T=${D};T=`) })]],
    ['no', /it is not about dev/, [gate, again({ ref: undefined })]],
    ['no', /it is not about dev/, [gate, again({ ref: 'refs/heads/main' })]],
    ['no', /a gate row is later than it/, [gate, again(), row('h', reading('would-refuse'))]],
    ['no', /a gate row is later than it/, [gate, again({}, { at: '2026-12-26T09:59:00Z' })]],
    // Exactly one row confirms, whichever of several would.
    ...[again({ outcome: 'unobserved', why: 'cut' }), again({}, { step: 'fence-confirm:same:ref=x' }), again()].flatMap(second =>
      [[gate, second, again()], [gate, again(), second]].map(rows => ['no', /the push has 2 such rows/, rows])),
    // The word of another push is not this push's.
    ['no', /^no second native ask/, [gate, again({}, { run_id: 'pre-push-2' })]],
    ['yes', /landed/, [gate, again()]],
    ['different', /own run was red/, [row('g', reading('proposed-admit'), { status: 'red' }), again()]],
  ];
  for (const [counts, why, rows] of cases) {
    const push = one(rows);
    assert.equal(push.counts, counts, push.why);
    assert.match(push.why, why);
  }
  assert.equal(parseConfirmStep('g:fence-scope:x:none:step=read'), null);
  assert.deepEqual(fencePushes([again()], governedYes), [], 'the second ask alone is no push that was read');
});

test('a push at the head of the ledger counts only when its rows begin with the first leg', () => {
  const push = [row('g', reading('proposed-admit')), again()];
  const said = rows => fencePushes(rows, governedYes, { landed: LANDED }).map(({ counts, why }) => `${counts}: ${why}`);
  assert.match(said([leg(), ...push])[0], /^yes/);
  assert.deepEqual(said(push), ['no: its first rows may have been trimmed']);
  assert.deepEqual(said([leg({ step: 'leg:ci-ignore' }), ...push]), ['no: its first rows may have been trimmed']);
  // The cut takes the oldest lines, so a push behind another one is whole.
  assert.match(said([leg({ run_id: 'pre-push-0', step: 'leg:ci-ignore' }), ...push])[0], /^yes/);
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
  assert.deepEqual(landed.map(({ commit, branch, run }) => [commit, branch, run]), [[C, 'dev', null], [D, 'main', null]]);
  const facts = { landed, pushes: [], oldest: '2026-12-26T00:00:00Z', before: () => T, governed: governedYes };
  assert.deepEqual(landingsWithoutRow(facts), { missing: [landed[1]], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, governed: () => false }), { missing: [], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, before: () => null }), { missing: [], unknown: [landed[1]], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, oldest: undefined }), { missing: [], unknown: [], beyond: 2 });
  // The id decides, and not that some push names the commit.
  const named = { ...landed[1], run: 'pre-push-2' };
  const by = run => landingsWithoutRow({ ...facts, landed: [named], pushes: [{ commit: D, run }] });
  assert.deepEqual(by('pre-push-2'), { missing: [], unknown: [], beyond: 0 });
  assert.deepEqual(by('pre-push-1'), { missing: [named], unknown: [], beyond: 0 });
  assert.match(countLines({ pushes: [], without: by('pre-push-1') }).join('\n'), /landing without a fence row: 2026-12-26T12:00:00Z d{12} on main changed governance/);
  const said = countLines({ pushes: [], without: landingsWithoutRow(facts) }).join('\n');
  assert.match(said, /landing that names no push: 2026-12-26T12:00:00Z d{12} on main changed governance/);
  assert.match(said, /older than the oldest ledger row: 1, not judged/);
  const reflog = `${T} ${C} n <m> 1 -0600\tfetch\n${C} ${D} n <m> 2 -0600\tfetch\n${'0'.repeat(40)} ${T} n <m> 0 -0600\tfetch\n`;
  assert.deepEqual([tipBefore(reflog, D), tipBefore(reflog, C), tipBefore(reflog, T), tipBefore('', D)], [C, T, null, null]);
});

test('a landing is of the nearest push named before it for its commit, and of no other', () => {
  const settle = `2026-12-26T12:00:00Z settle ${C} landed dev=${C.slice(0, 12)} tool=brit held=1s released=ok\n`;
  const run = text => landings(text).map(landing => landing.run);
  assert.deepEqual(run(`x\npush pre-push-1 landed ${C}\n${settle}`), ['pre-push-1']);
  for (const text of [settle, `push pre-push-1 landed ${D}\n${settle}`, `push  landed ${C}\n${settle}`, `${settle}push pre-push-1 landed ${C}\n`,
    `push pre-push-1 landed ${C} \n${settle}`]) assert.deepEqual(run(text), [null], text);
  // Agents of other worktrees write to the same log, so their lines may stand between the two.
  const other = `push pre-push-2 landed ${D}\n`;
  assert.deepEqual(run(`push pre-push-1 landed ${C}\n2026-12-26T12:00:00Z refused claim rc=3\n${other}${settle}${settle.replaceAll(C, D)}`), ['pre-push-1', 'pre-push-2']);
  assert.deepEqual(run(`push pre-push-1 landed ${C}\npush pre-push-2 landed ${C}\n${settle}${settle}`), ['pre-push-2', 'pre-push-1'], 'both pushes are named');
  assert.deepEqual(run(`push pre-push-1 landed ${C}\n${settle}${settle}`), ['pre-push-1', null], 'one line names one landing');
  assert.deepEqual(run(`push pre-push-1 landed ${C}\n`), [], 'the name alone is no landing');
});

test('a landing on another remote does not count, and the report says that it is one', () => {
  const settle = `2026-12-26T12:00:00Z settle ${C} landed dev=${C.slice(0, 12)} tool=brit held=1s released=ok\n`;
  const landed = landings(`push pre-push-1 landed ${C} elsewhere\n${settle}push pre-push-2 landed ${C}\n${settle}`);
  const rows = [leg(), row('g', reading('proposed-admit')), again()];
  const both = [...rows, ...rows.map(one => ({ ...one, run_id: 'pre-push-2', at: '2026-12-26T11:00:00Z' }))];
  assert.deepEqual(fencePushes(both, governedYes, { landed }).map(({ run, counts }) => [run, counts]), [['pre-push-1', 'no'], ['pre-push-2', 'yes']]);
  const said = (pushes, before = () => null) => countLines({ pushes: [], without: landingsWithoutRow({ landed, pushes, oldest: '2026-12-26T00:00:00Z', before, governed: governedYes }) }).slice(1);
  assert.deepEqual(said([{ run: 'pre-push-1' }, { run: 'pre-push-2' }]), []);
  assert.deepEqual(said([{ run: 'pre-push-2' }]), ['landing without a fence row: 2026-12-26T12:00:00Z cccccccccccc on dev of a remote not named origin, governance change unknown']);
});

test('a range is governed by the governance list or a pin, and an unreadable one is unknown', () => {
  const answer = (diff, table = 1) => governedRange({ root: `/count-${diff}-${table}`, spawn: (_, args) =>
    (args[0] === 'merge-base' ? { status: 0, stdout: `${T}\n` } : args[0] === 'diff' ? { status: diff === null ? 128 : 0, stdout: diff ?? '' } : { status: table, stdout: '' }) })(T, C);
  const raw = (path, mode = '100644') => `:${mode} ${mode} ${'1'.repeat(40)} ${'2'.repeat(40)} M\0${path}\0`;
  assert.equal(answer(raw('genesis/orchestrator/gate-runner.mjs')), true);
  assert.equal(answer(raw('elohim/brit', '160000')), true);
  assert.equal(answer(null), null);
  const cut = governedRange({ root: '/count-cut', spawn: (_, args) => ({ status: 0, stdout: args[0] === 'diff' ? raw('elohim/brit', '160000') : `${T}\n`, ...(args[0] === 'diff' ? { error: { code: 'ENOBUFS' } } : {}) }) });
  assert.equal(cut(T, C), null, 'what a cut read printed is no range');
  assert.equal(answer(raw('docs/a.md')), null, 'no table was read, so nothing says that the path is outside it');
});

test('the report shows each gate, the native word and its causes, and no control character', () => {
  const pushes = fencePushes([row('g', reading('unobserved', { step: 'unobserved', reason: 'native answer: \u001b[2J', native: undefined }))], governedYes);
  const said = countLines({ pushes, without: { missing: [], unknown: [], beyond: 0 }, unreadable: 1 });
  assert.match(said[0], /c{12} onto a{12}: governance changed: yes; counts: no/);
  assert.match(said[1], /^ {2}g: unobserved \[unobserved\] native=none ran\/green \(native answer: \\u\{1b\}\[2J\)$/);
  assert.equal(said[2], '  second native ask: none');
  const changed = fencePushes([row('g', reading('would-refuse')), again({ outcome: 'changed', field: 'reader.cid', paths: [] })], governedYes);
  assert.ok(countLines({ pushes: changed, without: { missing: [], unknown: [], beyond: 0 } }).includes('  second native ask: changed (reader.cid)'));
  assert.match(said.at(-1), /could not be read: 1/);
  assert.deepEqual(ledgerRows(`${JSON.stringify(row('g', reading('x')))}\n{"a"\n{}\n`).unreadable, 2);
});
