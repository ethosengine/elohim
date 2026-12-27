import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { countLines, fencePushes, governedRange, landings, landingsWithoutRow, ledgerRows, parseConfirmStep, parseFenceStep, tipBefore } from './gate-fence-count.mjs';
import { fenceConfirmStep } from './gate-fence-ask.mjs';
import { fenceScopeStep } from './gate-fence-scope.mjs';

const T = 'a'.repeat(40);
const C = 'c'.repeat(40);
const D = 'd'.repeat(40);
const reading = (answer, extra = {}) => ({ answer, step: 'per-gate', reason: 'x', paths: [], tip: T, base: T, head: C, native: 'judge-unchanged', ...extra });
const row = (gate, read, extra = {}) => ({ run_id: 'pre-push-1', step: fenceScopeStep(gate, read), at: '2026-12-26T10:00:00Z', outcome: 'ran', status: 'green', ...extra });
const again = (said = {}, extra = {}) => ({ run_id: 'pre-push-1', at: '2026-12-26T10:05:00Z', outcome: 'skipped', status: 'none',
  step: fenceConfirmStep({ outcome: 'same', candidate: C, destination: T, ref: 'refs/heads/dev', ...said }), ...extra });
// The first row the hook writes for a push, and a row that says nothing of a fence or a commit.
const leg = (extra = {}) => ({ run_id: 'pre-push-1', step: 'leg:submodules', at: '2026-12-26T09:59:00Z', outcome: 'ran', status: 'green', ...extra });
const governedYes = () => true;
const LANDED = [{ at: '2026-12-26T10:30:00Z', commit: C, branch: 'dev' }];
const one = (rows, governed = governedYes, facts = { landed: LANDED }) => fencePushes([leg(), ...rows], governed, facts)[0];

test('a step is read back as the shadow wrote it', () => {
  const paths = ['a b:c,d', 'é'];
  assert.deepEqual(parseFenceStep(fenceScopeStep('g', reading('unobserved', { step: 'unobserved', reason: 'native answer: a;b=c', paths }))), {
    gate: 'g', answer: 'unobserved', paths,
    fields: { step: 'unobserved', T, b: T, c: C, native: 'judge-unchanged', why: 'native answer: a;b=c' },
  });
  assert.deepEqual(parseFenceStep(fenceScopeStep('g', reading('would-refuse', { step: 'range', reason: 'other: a..b' }))).fields,
    { step: 'range', T, b: T, c: C, native: 'judge-unchanged', why: 'other: a..b' });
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
    ['no', /more than one range/, [row('h', reading('would-refuse', { base: D })), row('g', admit), again()]],
    ['no', /h was not read \(a range: cut\)/, [row('g', admit), row('h', reading('unobserved', { step: 'unobserved', reason: 'a range: cut' }))]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'reused' }), again()]],
    ['no', /compared with a paid run/, [row('g', admit, { outcome: 'skipped', status: 'none' }), again()]],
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
  // Each push here was confirmed in its own minute, so only the landing decides.
  const confirmed = (rows, refs) => rows.flatMap((gate, i) => [gate,
    again({ candidate: parseFenceStep(gate.step).fields.c, ref: refs[i] ?? 'refs/heads/dev' }, { run_id: gate.run_id, at: gate.at })]);
  const counts = (rows, facts, refs = []) => fencePushes([leg(), ...confirmed(rows, refs)], governedYes, facts).map(({ counts: said, why }) => [said, why]);
  const ruled = ['yes', 'every gate was read, the native answer held and the commit landed'];
  const other = ['no', 'no landing by this push is recorded'];
  const facts = { landed: LANDED };
  assert.deepEqual(counts([push(1, '10:00')], { landed: [] }), [other]);
  assert.deepEqual(counts([push(1, '10:00', 'proposed-admit', { head: D })], facts), [other]);
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:10'), push(3, '10:40')], facts), [other, ruled, other]);
  // The push that landed was not read, so an earlier one that was read does not stand in for it.
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:10', 'unobserved')], facts)[0], other);
  const both = { landed: [...LANDED, { at: '2026-12-26T11:00:00Z', commit: C, branch: 'main' }] };
  assert.deepEqual(counts([push(1, '10:00'), push(2, '10:40')], both, ['refs/heads/dev', 'refs/heads/main']), [ruled, ['no', 'its commit is already counted']]);
  // A lost line may hold any gate's answer. A red under an admission is said all the same.
  assert.match(counts([push(1, '10:00')], { ...facts, unreadable: 1 })[0].join(), /^no,ledger lines that could not be read \(1\)/);
  assert.equal(one([row('g', reading('proposed-admit'), { status: 'red' })], governedYes, { unreadable: 1 }).counts, 'different');
});

test('a push counts only when the native answer was heard again after its last gate, and was the same', () => {
  const gate = row('g', reading('proposed-admit'));
  const cases = [
    ['no', /^no second native ask confirms its answers$/, [gate]],
    ['no', /\(changed: reader\.cid\)$/, [gate, again({ outcome: 'changed', field: 'reader.cid', paths: [] })]],
    ['no', /\(changed: answer \(a, b\)\)$/, [gate, again({ outcome: 'changed', field: 'answer', paths: ['a', 'b'] })]],
    ['no', /\(unobserved: cut\)$/, [gate, again({ outcome: 'unobserved', why: 'cut' })]],
    // Whatever a damaged row carries, only a whole `same` confirms.
    ['no', /\(unobserved: no cause\)$/, [gate, again({}, { step: 'fence-confirm:unobserved:why=' })]],
    ['no', /\(unobserved: no cause\)$/, [gate, again({}, { step: again().step.replace(':same:', ':unobserved:') })]],
    ['no', /\(changed: no cause\)$/, [gate, again({}, { step: `${again().step.replace(':same:', ':changed:')};field=;why=` })]],
    ['no', /\(garbage: no cause\)$/, [gate, again({}, { step: again().step.replace(':same:', ':garbage:') })]],
    ['no', /\(same: it also names a cause\)$/, [gate, again({}, { step: `${again().step};why=cut` })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: 'fence-confirm:same:T=%' })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: 'fence-confirm:same' })]],
    ['no', /\(unreadable: no cause\)$/, [gate, again({}, { step: `${again().step}:x` })]],
    ['no', /it is about another push/, [gate, again({ candidate: D })]],
    ['no', /it is about another push/, [gate, again({ destination: D })]],
    ['no', /it is about another push/, [gate, again({ ref: undefined })]],
    ['no', /a gate row is later than it/, [gate, again(), row('h', reading('would-refuse'))]],
    ['no', /a gate row is later than it/, [gate, again({}, { at: '2026-12-26T09:59:00Z' })]],
    // One that does not confirm is not outweighed by one that does.
    ['no', /\(unobserved: cut\)$/, [gate, again({ outcome: 'unobserved', why: 'cut' }), again()]],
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

test('a push of the landed commit to another branch does not stand for the landing', () => {
  const second = { run_id: 'pre-push-2', at: '2026-12-26T10:10:00Z' };
  const rows = [leg(), row('g', reading('proposed-admit')), again(), row('g', reading('proposed-admit'), second)];
  const counts = said => fencePushes([...rows, again(said, second)], governedYes, { landed: LANDED }).map(push => push.counts);
  assert.deepEqual(counts({ ref: 'refs/heads/feat' }), ['yes', 'no']);
  // Only a confirmed branch is believed. Otherwise the later push may be the one that landed.
  assert.deepEqual(counts({ ref: 'refs/heads/feat', outcome: 'unobserved', why: 'cut' }), ['no', 'no']);
  assert.deepEqual(fencePushes(rows, governedYes, { landed: LANDED }).map(push => push.counts), ['no', 'no']);
});

test('a landing that another push without a commit may have made is given to none', () => {
  const push = [leg(), row('g', reading('proposed-admit')), again()];
  const other = (at, extra) => leg({ run_id: 'pre-push-2', step: 'g', at: `2026-12-26T${at}Z`, ...extra });
  const said = (rows, landed = LANDED) => { const { counts, why } = fencePushes(rows, governedYes, { landed })[0]; return [counts, why]; };
  const doubt = ['no', 'another push may have landed its commit'];
  assert.deepEqual(said([...push, other('10:11:00')]), doubt, 'its fence was off');
  assert.deepEqual(said([...push, other('10:11:00', { step: fenceScopeStep('g', reading('unobserved', { tip: null, head: null, step: 'unobserved' })) })]), doubt, 'its fence row names no commit');
  // A push of C from a checkout whose HEAD is D: its rows carry the HEAD, and no tip because that is not what was pushed.
  assert.deepEqual(said([...push, other('10:11:00', { step: fenceScopeStep('g', reading('unobserved', { tip: null, base: null, head: D, step: 'unobserved' })) })]), doubt, 'its fence row names only the HEAD');
  // One id with the same leg twice holds two pushes, and the commit of one says nothing of the other.
  const twice = ['10:11:00', '10:12:00'].map(at => other(at, { step: 'leg:submodules' }));
  assert.deepEqual(said([...push, ...twice, other('10:13:00', { step: fenceScopeStep('g', reading('would-refuse', { head: D })) })]), doubt, 'its id holds two pushes');
  // One that ended before the confirmation, or began after the landing, or was run by hand, did not land it.
  for (const row of [other('10:04:00'), other('10:31:00'), other('10:11:00', { run_id: 'just-2' }), other('10:11:00', { step: fenceScopeStep('g', reading('would-refuse', { head: D })) })]) {
    assert.equal(said([...push, row])[0], 'yes', JSON.stringify(row));
  }
  // A push is confirmed before it claims the lane, so one confirmed after the landing did not make it.
  assert.deepEqual(said(push, [{ ...LANDED[0], at: '2026-12-26T10:03:00Z' }]), ['no', 'no landing by this push is recorded']);
});

test('a retry of the same commit takes the landing from an attempt that failed, whatever id it has', () => {
  const attempt = [leg(), row('g', reading('proposed-admit')), again()];
  const facts = { landed: LANDED };
  const missing = pushes => landingsWithoutRow({ ...facts, pushes, oldest: LANDED[0].at, before: () => T, governed: governedYes });
  // The retry had its fence off. Its caller gave it an id of its own, or it inherited the first attempt's.
  const retry = run_id => ['leg:submodules', 'leg:ci-ignore'].map(step => leg({ run_id, step, at: '2026-12-26T10:11:00Z' }));
  for (const [id, why] of [['retry', 'another push may have landed its commit'], ['pre-push-1', 'its rows are those of more than one push']]) {
    const pushes = fencePushes([...attempt, ...retry(id)], governedYes, facts);
    assert.deepEqual(pushes.map(push => [push.counts, push.why]), [['no', why]], id);
    assert.deepEqual(missing(pushes).doubtful, LANDED, id);
  }
  // Rows of another push of this commit in the same time are no better, whatever its fence said of itself.
  const beside = fencePushes([...attempt, row('g', reading('proposed-admit'), { run_id: 'x', at: '2026-12-26T10:00:30Z' }), leg({ run_id: 'x', at: '2026-12-26T10:06:00Z' }),
    again({}, { run_id: 'x', at: '2026-12-26T10:02:00Z' })], governedYes, facts);
  assert.deepEqual(beside.map(push => push.counts), ['no', 'no']);
  // A gate run by hand has no leg, and a red under an admission is said all the same.
  const alone = fencePushes([...attempt, leg({ run_id: 'retry', step: 'g', at: '2026-12-26T10:11:00Z' })], governedYes, facts);
  assert.deepEqual([alone[0].counts, missing(alone).doubtful, missing(alone).missing], ['yes', [], []]);
  const red = [leg(), row('g', reading('proposed-admit'), { status: 'red' }), ...retry('pre-push-1')];
  assert.equal(fencePushes(red, governedYes, facts)[0].counts, 'different');
  // An id of another form is a push as well, when the hook recorded its legs.
  assert.deepEqual(fencePushes(attempt.map(each => ({ ...each, run_id: 'mine' })), governedYes, facts).map(push => push.counts), ['yes']);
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
  assert.deepEqual(landed.map(({ commit, branch }) => [commit, branch]), [[C, 'dev'], [D, 'main']]);
  const facts = { landed, pushes: [], oldest: '2026-12-26T00:00:00Z', before: () => T, governed: governedYes };
  assert.deepEqual(landingsWithoutRow(facts), { missing: [landed[1]], doubtful: [], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, governed: () => false }), { missing: [], doubtful: [], unknown: [], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, before: () => null }), { missing: [], doubtful: [], unknown: [landed[1]], beyond: 1 });
  assert.deepEqual(landingsWithoutRow({ ...facts, oldest: undefined }), { missing: [], doubtful: [], unknown: [], beyond: 2 });
  // The attribution decides, and not that some push names the commit.
  const by = (own, maybe) => landingsWithoutRow({ ...facts, pushes: [{ commit: D, landed: own, maybe }] });
  assert.deepEqual(by([landed[1]], []), { missing: [], doubtful: [], unknown: [], beyond: 1 });
  assert.deepEqual(by([], [landed[1]]), { missing: [], doubtful: [landed[1]], unknown: [], beyond: 1 });
  assert.deepEqual(by([], []), { missing: [landed[1]], doubtful: [], unknown: [], beyond: 1 });
  assert.match(countLines({ pushes: [], without: by([], [landed[1]]) }).join('\n'), /landing of an uncertain push: 2026-12-26T12:00:00Z d{12} on main changed governance/);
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
  const said = countLines({ pushes, without: { missing: [], doubtful: [], unknown: [], beyond: 0 }, unreadable: 1 });
  assert.match(said[0], /c{12} onto a{12}: governance changed: yes; counts: no/);
  assert.match(said[1], /^ {2}g: unobserved \[unobserved\] native=none ran\/green \(native answer: \\u\{1b\}\[2J\)$/);
  assert.equal(said[2], '  second native ask: none');
  const changed = fencePushes([row('g', reading('would-refuse')), again({ outcome: 'changed', field: 'reader.cid', paths: [] })], governedYes);
  assert.ok(countLines({ pushes: changed, without: { missing: [], doubtful: [], unknown: [], beyond: 0 } }).includes('  second native ask: changed (reader.cid)'));
  assert.match(said.at(-1), /could not be read: 1/);
  assert.deepEqual(ledgerRows(`${JSON.stringify(row('g', reading('x')))}\n{"a"\n{}\n`).unreadable, 2);
});
