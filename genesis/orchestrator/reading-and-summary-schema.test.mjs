import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import test from 'node:test';
import Ajv2020 from 'ajv/dist/2020.js';
import { read, start, facts, apply, summaryState, summaryFigures, stockProjection, KEPT_REPORT_HOLDS_A_CLAIM_OPEN } from './reading-and-summary-model.mjs';
const root = resolve(import.meta.dirname, '../..');
const sprint = join(root, 'genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4');
const load = path => JSON.parse(readFileSync(path, 'utf8'));
const fixturePath = (group, kind, name = '') => join(sprint, 'fixtures', group, kind, name);
const names = (group, kind) => readdirSync(fixturePath(group, kind)).sort();
const schemas = () => ({
  reading: load(join(sprint, 'term-reading.draft.schema.json')),
  summary: load(join(sprint, 'claim-summary.draft.schema.json')),
});
const mapping = () => load(join(sprint, 'reading-to-state.json'));
const cases = () => load(join(sprint, 'precedence-cases.json'));
function compile() {
  const ajv = new Ajv2020({ strict: true, allErrors: true });
  ajv.addFormat('date', { type: 'string', validate: value => {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
    const [y, m, d] = value.split('-').map(Number);
    const days = [31, y % 4 === 0 && (y % 100 !== 0 || y % 400 === 0) ? 29 : 28,
      31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    return m >= 1 && m <= 12 && d >= 1 && d <= days[m - 1];
  }});
  return Object.fromEntries(Object.entries(schemas()).map(([kind, schema]) => [kind, ajv.compile(schema)]));
}
function declaredRequired(node, path) {
  if (!node || typeof node !== 'object') return;
  for (const key of node.required ?? []) {
    assert.ok(Object.hasOwn(node.properties ?? {}, key), `${path}: required ${key} lacks adjacent properties`);
  }
  for (const [key, value] of Object.entries(node)) declaredRequired(value, `${path}/${key}`);
}
const errors = {
  reading: {
    'reading-outside-nine': ['enum', '/reading'],
    'unknown-field': ['additionalProperties', '', 'unknown'],
    'claim-id-grammar': ['pattern', '/claim'],
    'emitter-characters': ['pattern', '/emitter'],
    'claim-id-too-long': ['maxLength', '/claim'],
    'emitter-too-long': ['maxLength', '/emitter'],
    'emitter-wrong-type': ['type', '/emitter'],
    'missing-claim': ['required', '', 'claim'],
    'missing-reading': ['required', '', 'reading'],
  },
  summary: {
    'state-outside-list': ['enum', '/state'],
    'class-outside-list': ['enum', '/class'],
    'unknown-field': ['additionalProperties', '', 'unknown'],
    'negative-count': ['minimum', '/sessions'],
    'fractional-count': ['type', '/bytes'],
    'timestamp-not-day': ['format', '/first-day'],
    'invalid-calendar-day': ['format', '/last-day'],
    'claim-id-grammar': ['pattern', '/claim'],
    'emitter-characters': ['pattern', '/emitter'],
    'private-message': ['additionalProperties', '', 'message'],
    'private-about': ['additionalProperties', '', 'about'],
    'severity-outside-list': ['enum', '/severity'],
    'polarity-outside-list': ['enum', '/polarity'],
    'missing-class': ['required', '', 'class'],
    'open-dropped': ['not', ''],
    'open-cure': ['not', ''],
    'open-bytes': ['not', ''],
    'severity-error': ['enum', '/severity'],
    'missing-claim': ['required', '', 'claim'],
    'missing-emitter': ['required', '', 'emitter'],
    'missing-polarity': ['required', '', 'polarity'],
    'missing-severity': ['required', '', 'severity'],
    'missing-state': ['required', '', 'state'],
  },
};
test('both schemas compile in strict mode', () => {
  for (const [kind, schema] of Object.entries(schemas())) declaredRequired(schema, kind);
  assert.doesNotThrow(compile, `schemas must exist and compile at ${sprint}`);
});
test('every accepted reading and summary fixture passes its schema', () => {
  for (const [kind, validate] of Object.entries(compile())) {
    const files = names('accepted', kind);
    assert.ok(files.length >= 3, `insufficient fixtures at ${fixturePath('accepted', kind)}`);
    for (const name of files) {
      assert.equal(validate(load(fixturePath('accepted', kind, name))), true,
        `${kind}/${name}: ${JSON.stringify(validate.errors)}`);
    }
  }
});
test('every refused fixture fails exactly once for its named reason', () => {
  for (const [kind, validate] of Object.entries(compile())) {
    for (const name of names('refused', kind)) {
      const ok = validate(load(fixturePath('refused', kind, name)));
      const actual = validate.errors ?? [];
      const want = errors[kind][name.replace(/\.json$/, '')];
      const message = `${kind}/${name}: ${JSON.stringify(actual)}`;
      assert.ok(want, `no expected reason for ${kind}/${name}`);
      assert.equal(ok, false, message);
      assert.equal(actual.length, 1, message);
      assert.equal(actual[0].keyword, want[0], message);
      assert.equal(actual[0].instancePath, want[1], message);
      if (want[2]) assert.equal(actual[0].params.additionalProperty ?? actual[0].params.missingProperty, want[2], message);
    }
  }
});
test('each refused directory and the refusal table name exactly the same files', () => {
  for (const kind of Object.keys(errors)) {
    assert.deepEqual(names('refused', kind), Object.keys(errors[kind]).map(name => `${name}.json`).sort(),
      fixturePath('refused', kind));
  }
});
test('the ten readings agree with the mapping and its states and display words', () => {
  const tableStates = {open:'open', 'stale-emitter':null, unrecorded:null,
    'cure-available':'open', 'on-watch':'cured', retired:{untilNoteWritten:'cured',then:'retired'},
    reopened:'reopened', 'review-due':'open', superseded:null, closed:null};
  const schema = schemas();
  const entries = mapping();
  assert.deepEqual([...schema.reading.properties.reading.enum].sort(), Object.keys(tableStates).sort());
  assert.deepEqual(Object.keys(entries).sort(), Object.keys(tableStates).sort());
  for (const [reading, entry] of Object.entries(entries)) {
    const values = entry.state && typeof entry.state === 'object' ? Object.values(entry.state) : [entry.state];
    for (const state of values) {
      assert.ok(state === null || schema.summary.properties.state.enum.includes(state), `${reading}: unknown state ${state}`);
    }
    const shown = { 'stale-emitter': 'behind', 'cure-available': 'cure available', 'on-watch': 'on watch' }[reading] ?? reading;
    assert.equal(entry.shownAs, shown, `${reading}: shownAs`);
    assert.deepEqual(entry.state, tableStates[reading], `${reading}: state differs from R17`);
    assert.equal(entry.unknownEmitterState, null, `${reading}: R17 unknown emitter`);
  }
});
test('every precedence case uses declared facts and returns its expected reading', () => {
  const vocabulary = new Set(Object.keys(load(join(sprint, 'facts.json')).facts));
  const readings = schemas().reading.properties.reading.enum;
  const seen = new Set();
  const entries = cases();
  assert.ok(entries.length > 0, `no cases at ${join(sprint, 'precedence-cases.json')}`);
  for (const c of entries) {
    assert.equal(Object.hasOwn(c, 'open'), false, `case ${c.name}: open field is forbidden`);
    assert.ok(!seen.has(c.name), `case ${c.name}: duplicate name`);
    seen.add(c.name);
    assert.doesNotMatch(`${c.rule ?? ''} ${c.because ?? ''}`, /D\d/, `case ${c.name}: working name`);
    assert.ok(/\bR(?:[1-9]|1[0-8])\b/.test(c.because ?? ''), `case ${c.name}: missing citation`);
    assert.ok(c.facts && typeof c.facts === 'object' && !Array.isArray(c.facts), `case ${c.name}: malformed facts`);
    for (const [key, value] of Object.entries(c.facts)) {
      assert.ok(vocabulary.has(key) && typeof value === 'boolean', `case ${c.name}: invalid fact ${key}`);
    }
    assert.ok(c.expect === null || readings.includes(c.expect), `case ${c.name}: unknown expectation`);
    assert.equal(read(c.facts), c.expect, `case ${c.name}`);
  }
});
test('every combination of the declared facts gives exactly one reading, or none only when nothing failed', () => {
  const names = Object.keys(load(join(sprint, 'facts.json')).facts);
  const readings = new Set(schemas().reading.properties.reading.enum);
  assert.ok(names.includes('failed') && names.length <= 17, `facts.json must declare failed and at most 17 facts, has ${names.length}`);
  const reached = new Set();
  for (let bits = 0; bits < 2 ** names.length; bits++) {
    const facts = Object.fromEntries(names.map((name, i) => [name, Boolean(bits & (1 << i))]));
    const reading = read(facts);
    if (!facts.failed) assert.equal(reading, null, `nothing failed, yet ${JSON.stringify(facts)} reads ${reading}`);
    else assert.ok(readings.has(reading), `no reading for ${JSON.stringify(facts)}`);
    if (reading) reached.add(reading);
  }
  assert.deepEqual([...reached].sort(), [...readings].sort(), 'every one of the ten readings must be reachable');
});
test('the cases include every step of one unit in order', () => {
  assert.deepEqual(cases().filter(c => c.sequence === 'one-unit').map(c => c.step),
    [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 'one-unit must contain all ten steps in order');
});
test('the story uses only declared reading and state words', () => {
  const storyPath = join(root, 'genesis/a2o/features/devflow/feedback-drains-when-cured.feature');
  const story = readFileSync(storyPath, 'utf8');
  const words = new Set();
  const stateWords = new Set();
  const glossary = story.match(/gives each claim a READING:([\s\S]*?)\. "Behind"/);
  assert.ok(glossary, `${storyPath}: reading glossary not found`);
  for (const m of glossary[1].matchAll(/"([^"]+)"/g)) words.add(m[1]);
  for (const line of story.split('\n')) {
    if (/judge.*reads|claim.*read "/.test(line)) {
      for (const m of line.matchAll(/(?:reads(?: the claim)?|read) "([^"]+)"/g)) words.add(m[1]);
    }
    if (/summary saying/.test(line)) {
      const m = line.match(/claim (?:was|is) ([a-z-]+)/);
      assert.ok(m, `${storyPath}: unparsed summary state: ${line.trim()}`);
      stateWords.add(m[1]);
    }
  }
  const shown = Object.values(mapping()).map(entry => entry.shownAs);
  const states = schemas().summary.properties.state.enum;
  for (const word of words) assert.ok(shown.includes(word), `${storyPath}: unknown reading ${word}`);
  for (const word of stateWords) assert.ok(states.includes(word), `${storyPath}: unknown state ${word}`);
});
// R1–R16: each life asserts both projections after every event, independently of static cases.
const lives = load(join(sprint, 'lives.json'));
for (const life of lives) test(`life: ${life.name}`, () => {
  let unit = start(life.decision10 === 'machine-may-close' ? false : KEPT_REPORT_HOLDS_A_CLAIM_OPEN, life.closedPrecedence);
  for (const [index, step] of life.steps.entries()) {
    const label = `${life.name} step ${index + 1} (${step.event.type}): ${step.rule}`;
    assert.equal(Object.hasOwn(step, 'open'), false, `${label}: ${step.open}`);
    assert.doesNotMatch(`${step.rule ?? ''} ${step.because ?? ''}`, /D\d/, `${label}: working name`);
    assert.match(step.rule, /\bR(?:[1-9]|1[0-8])\b/, label);
    const before = structuredClone(unit);
    const next = apply(unit, step.event);
    if (step.event.type === 'commit' && step.event.recordId === undefined && !unit.records.some(r => r.session === step.event.session && r.kind === 'covered')) assert.deepEqual(next, unit, `${label}: kept-only commit changed the unit`);
    assert.deepEqual(unit, before, `${label}: apply mutated its input (R1)`);
    assert.deepEqual(next, apply(unit, step.event), `${label}: apply is not deterministic (R1)`);
    if (step.event.type === 'retire') { // R1, R2, R5, R7, R8
      const prior = read(facts(before));
      if ((prior === 'retired' && facts(before).note) ||
          (!['cure-available', 'retired'].includes(prior) && !(prior === 'on-watch' && step.event.ruling)))
        assert.deepEqual(next, before, `${label}: refused retire changed the unit`);
      assert.deepEqual(next.records.filter(r => r.kind === 'kept'),
        before.records.filter(r => r.kind === 'kept'), `${label}: kept records changed`);
      assert.deepEqual(next.aggregates.slice(0, before.aggregates.length),
        before.aggregates,
        `${label}: R5: a retire leaves the aggregates already held exactly as they were`);
      assert.deepEqual(next.notes.slice(0, before.notes.length), before.notes, `${label}: old notes changed`);
    }
    if (step.event.type === 'fail') {
      const kept = next.records.filter(r => r.kind === 'kept');
      const beforeKept = before.records.filter(r => r.kind === 'kept');
      assert.deepEqual(kept.slice(0, beforeKept.length), beforeKept, `${label}: existing kept records changed`);
      assert.equal(kept.length, beforeKept.length + Number(step.event.record === 'kept'),
        `${label}: every kept failure adds exactly one record`);
      if (step.event.record === 'kept') assert.deepEqual(next.records.filter(r => r.kind === 'covered'),
        before.records.filter(r => r.kind === 'covered'), `${label}: kept failure changed covered records`);
    }
    if (step.unchanged) assert.deepEqual(next, before, `${label}: refused act changed stock`);
    unit = next;
    const f = facts(unit), reading = read(f, unit.closedPrecedence);
    assert.deepEqual(Object.keys(f).sort(), Object.keys(load(join(sprint, 'facts.json')).facts).sort(), label);
    if (step.stock) for (const [key, value] of Object.entries(step.stock))
      assert.deepEqual(stockProjection(unit[key]), value, `${label}: ${key}`);
    assert.equal(reading, step.reading, label);
    assert.equal(summaryState(reading, f), step.state, label);
    if (step.figures !== undefined) assert.deepEqual(summaryFigures(unit), step.figures, `${label}: figures`);
  }
});
test('f-only-kept remains open under both decision-10 postures', () => {
  const life = lives.find(l => l.name === 'f-only-kept');
  for (const posture of [true, false]) {
    let unit = start(posture);
    for (const step of life.steps) {
      unit = apply(unit, step.event);
      assert.equal(read(facts(unit)), 'open');
      assert.equal(summaryState(read(facts(unit)), facts(unit)), 'open');
    }
  }
});
test('commit without a session record is not modelled, including after compaction', () => {
  let compacted = apply(start(), { type: 'fail', release: 0, record: 'covered' });
  compacted = apply(compacted, { type: 'release', release: 1, entries: [[1, 'cured']] });
  compacted = apply(compacted, { type: 'retire' });
  for (const unit of [start(), compacted])
    for (const event of [{ type: 'commit' }, { type: 'commit', session: 1 }, { type: 'commit', session: 99 }])
      assert.throws(() => apply(unit, event), /^Error: not modelled:/);
  const kept = apply(apply(start(), { type: 'fail', release: 0, record: 'covered' }), { type: 'commit', session: 1 });
  assert.deepEqual(apply(kept, { type: 'commit', session: 1 }), kept);
  assert.throws(() => apply(kept, { type: 'commit' }), /^Error: not modelled: a commitment names its record$/);
});
test('commitment lives follow each decision-10 posture and change only the record kind', () => {
  for (const life of lives.filter(l => l.name.startsWith('a-commitment-'))) for (const posture of [true, false]) {
    let unit = start(posture);
    const expectedLife = lives.find(l => l.name === life.name.replace(/-if-decision-10-lets-the-machine-close$/, '') + (posture ? '' : '-if-decision-10-lets-the-machine-close')) ?? life;
    for (const step of expectedLife.steps) {
      const next = apply(unit, step.event);
      if (step.event.type === 'commit') {
        const expected = structuredClone(unit);
        expected.tick++;
        const record = expected.records.find(r => r.session === step.event.session && r.kind === 'covered');
        record.kind = 'tied'; record.commitment = `session:${step.event.session}`;
        assert.deepEqual(next, expected, life.name);
      }
      unit = next;
      assert.equal(read(facts(unit)), step.reading, `${life.name}: posture ${posture}`);
      assert.equal(summaryState(read(facts(unit)), facts(unit)), step.state, life.name);
    }
  }
});
test('R9–R16: scripted lives reach all ten readings', () => {
  const seen = new Set();
  for (const life of lives) {
    let unit = start(life.decision10 === 'machine-may-close' ? false : KEPT_REPORT_HOLDS_A_CLAIM_OPEN, life.closedPrecedence);
    for (const step of life.steps) {
      assert.equal(Object.hasOwn(step, 'open'), false, `${life.name}: ${step.open}`);
      unit = apply(unit, step.event);
      const reading = read(facts(unit));
      if (reading !== null) seen.add(reading);
    }
  }
  assert.deepEqual([...seen].sort(), [...schemas().reading.properties.reading.enum].sort());
});
test('R9–R16: facts declare exactly the predicates read uses, with rule citations', () => {
  const declared = load(join(sprint, 'facts.json')).facts;
  const used = [...new Set([...read.toString().matchAll(/f\.(\w+)/g)].map(m => m[1]))];
  assert.deepEqual(Object.keys(declared).sort(), used.sort());
  for (const text of Object.values(declared)) assert.match(text, /\bR(?:[1-9]|1[0-8])\b/);
});
// Each mutant must disagree with a fixed scripted expectation, including retained stocks.
test('rule mutations are killed by scripted lives', () => {
  const source = readFileSync(new URL('./reading-and-summary-model.mjs', import.meta.url), 'utf8');
  const model = source.slice(source.indexOf('const KEPT_REPORT_HOLDS_A_CLAIM_OPEN'), source.indexOf('\nexport {'))
    .replaceAll('export function ', 'function ').replaceAll('export const ', 'const ');
  const mutations = [
    ['decision10-i-hold-before-stale', "if (f.pinLag", "if (f.keptRecordHolds) return 'open'; if (f.pinLag", ['reviewer4-N3-held-then-stale-emitter']],
    ['decision10-j-hold-masks-superseded', "if (f.superseded)", "if (!f.keptRecordHolds && f.superseded)", ['reviewer4-N2-held-then-superseded']],
    ['decision10-k-hold-masks-review', "if (f.horizonNoCure)", "if (!f.keptRecordHolds && f.horizonNoCure)", ['reviewer4-N4-held-review-due-no-cure']],
    ['decision10-l-hold-masks-unrecorded', "if (f.unknownRelease)", "if (!f.keptRecordHolds && f.unknownRelease)", ['reviewer4-N5-held-unrecorded']],
    ['decision10-m-commit-first-kind', "u.records.find(r => r.session === session && r.kind === 'covered')", "u.records.find(r => r.session === session)", ['commit-on-a-session-with-a-persons-record-and-a-covered-one-if-decision-10-lets-the-machine-close']],
    ['decision10-n-commit-only-kept-throws', "if (record?.kind === 'kept' && e.recordId === undefined) return unit;", "if (record?.kind === 'kept' && e.recordId === undefined) throw new Error('not modelled: kept only');", ['commit-on-only-kept-records-changes-nothing']],
    ['decision10-a-second-branch-only', 'if (!f.keptRecordHolds && f.curePresent && (f.coveredRecords ||\n      (f.aggregates && f.currentCureCountedAgainst && f.differentCure)))', 'if (f.curePresent && (f.coveredRecords || (f.aggregates && f.currentCureCountedAgainst && f.differentCure && !f.keptRecordHolds)))', ['same-session-covered-then-kept']],
    ['decision10-b-watch-unguarded', '!f.keptRecordHolds && f.aggregates', 'f.aggregates', ['a-persons-report-arrives-during-the-watch']],
    ['decision10-c-retired-unguarded', '!f.keptRecordHolds && (f.retireMet', '(f.retireMet', ['a-persons-report-arrives-during-the-watch']],
    ['decision10-d-commitment-ignored', "u.records.some(r =>\n      authored(r) && !r.closed || r.kind === 'tied' && !r.fulfilled)", "u.records.some(r => r.kind === 'kept' && r.at !== undefined)", ['a-commitment-keeps-one-of-two-records']],
    ['decision10-e-counted-against-only', "u.records.some(r =>\n      authored(r) && !r.closed || r.kind === 'tied' && !r.fulfilled)", "recurrence.some(({ o }) => o && u.records.some(r => r.kind === 'kept' && r.session === o.session))", ['a-persons-report-before-the-cure-beside-a-covered-record']],
    ['decision10-f-kept-suppresses-covered', "!x.passed && x.record === 'covered' && x.session", '!x.passed && x.session', ['reviewer3-X2-kept-then-covered-same-session-if-decision-10-lets-the-machine-close']],
    ['decision10-g-commit-ignores-session', 'const session = e.session;', 'const session = Math.max(...u.records.map(r => r.session));', ['named-commit-keeps-older-participant-if-decision-10-lets-the-machine-close']],
    ['r1-commit-adds-record', "record.kind = 'tied';", "u.records.push({ ...record, kind: 'kept' });",
      ['a-commitment-makes-the-only-record-tied']],
    ['r1-commit-no-op', "record.kind = 'tied';", '',
      ['a-commitment-tied-while-the-cure-waits']],
    ['r1-second-failure-adds-record', '!coveredBefore', 'true',
      ['reviewer5-default-second-covered-participant']],
    ['r1-kept-never-added', "if (e.record === 'kept')", "if (e.record === 'kept') return u; else if (false)",
      ['same-session-covered-then-kept']],
    ['r1-two-kept-collapse', "if (e.record === 'kept')", "if (e.record === 'kept' && u.records.some(r => r.kind === 'kept' && r.session === u.session)) return u; else if (e.record === 'kept')",
      ['reviewer5-default-second-kept-observed']],
    ['r1-kept-replaces-covered', "if (e.record === 'kept')", "if (e.record === 'kept' && u.records.some(r => r.kind === 'covered' && r.session === u.session)) u.records.splice(u.records.findIndex(r => r.kind === 'covered' && r.session === u.session), 1); if (e.record === 'kept')",
      ['same-session-covered-then-kept']],
    ['r1-kept-dropped-after-compaction', "if (e.record === 'kept')", "if (e.record === 'kept' && coveredBefore && !u.records.some(r => r.kind === 'covered' && r.session === u.session)) return u; else if (e.record === 'kept')",
      ['witness-r1-kept-dropped-after-compaction-under-the-default']],
    ['decision10-machine-closes-ordinary-lives', 'const KEPT_REPORT_HOLDS_A_CLAIM_OPEN = true;',
      'const KEPT_REPORT_HOLDS_A_CLAIM_OPEN = false;',
      ['c-false-retired', 'reviewer-B5-kept-during-watch-from-head', 'reviewer-C1-kept-reopen-during-watch-then-watch-met']],
    ['d4-condition-also-counted-against', '(release ? [release] : conditions)',
      '(release ? [release, ...conditions] : conditions)', ['reviewer5-default-release-before-condition']],
    ['future-entries-read', '.filter(([release]) => compareRelease(release, e.release) <= 0)', '',
      ['entries-newer-than-the-head-are-ignored']],
    ['d4-release-does-not-end-condition-reopening', 'Boolean(releasePresent(u)) || ', ''],
    ['d5-no-aggregate-branch', '(f.aggregates && f.currentCureCountedAgainst && f.differentCure)', 'false'],
    ['d5-moves-notes', 'u.current = cure.id;',
      'u.current = cure.id; for (const note of u.notes) note.cure = u.current;', ['a-release-life']],
    ['r5-rewrites-aggregate-cure', 'u.current = cure.id;',
      'u.current = cure.id; for (const aggregate of u.aggregates) aggregate.cure = u.current;',
      ['a-move-leaves-the-aggregate-as-it-was']],
    ['a', 'a.participant !== null &&', 'true &&'],
    ['b', 'last.afterHead && last.at > u.landed', 'true'],
    ['c', 'u.known && u.horizon && !present(u)', 'u.known && u.horizon'],
    ['d', "selected.map", 'u.records.map'],
    ['e', "!(reading === 'on-watch' && e.ruling)", '!e.ruling', ['witness-e-under-the-default']],
    ['f-current-cure-only', 'recurrence.some(({ c }) => c.id === u.current)', 'recurrence.length > 0'],
    ['h-head-bound', 'u.declaration = e.entries.filter(([release]) => compareRelease(release, e.release) <= 0).map',
      'u.declaration = (e.entries.length ? e.entries.filter(([release]) => compareRelease(release, e.release) <= 0) : u.declaration.map(c => [c.release, c.state])).map'],
    ['i-release-precedence', "releasePresent(u) ??\n  (u.holding ? u.cures.filter(c => c.kind === 'condition').at(-1) : undefined)",
      "u.holding ? u.cures.filter(c => c.kind === 'condition').at(-1) : releasePresent(u)"],
    ['r18-dropped', "e.state === 'withdrawn'", 'false'],
    ['r4-any-cured', "latestEntry(u)?.state === 'cured'", "u.declaration.some(e => e.state === 'cured')"],
    ['r10-withdrawn-cures-again', "n.state === 'cured' &&", 'true &&'],
    ['j-quiet-watch', '!failures.some(f => f.at > o.at)', 'true'],
    ['g', '!coveredBefore', 'true'],
    ['commit-kept-falls-back-to-newest', "if (record?.kind === 'kept' && e.recordId === undefined) return unit;",
      "if (record?.kind === 'kept' && e.recordId === undefined) { const newest = u.records.find(r => r.session === Math.max(...u.records.map(r => r.session)) && r.kind === 'covered'); if (newest) newest.kind = 'kept'; return u; }",
      ['reviewer5-named-kept-older-than-covered-if-decision-10-lets-the-machine-close', ['witness-commit-kept-falls-back-to-newest-under-the-default', 'stock check']]],
    ['commit-compacted-with-person-throws', "if (record?.kind === 'kept' && e.recordId === undefined) return unit;",
      "if (record?.kind === 'kept' && e.recordId === undefined) { if (u.aggregates.length) throw new Error('not modelled: compacted'); return unit; }",
      ['reviewer5-U3-named-after-compaction-with-kept-if-decision-10-lets-the-machine-close', 'witness-commit-compacted-with-person-throws-under-the-default']],
  ];
  mutations.push(
    ['fc13-one-release-bit', 'r.closed = true;', 'r.closed = true; for (const r of u.records) if (r.closed) r.fulfilled = true;'],
    ['fc13-close-releases-tie', "r.kind === 'tied' && !r.fulfilled", "r.kind === 'tied' && !r.fulfilled && !r.closed"],
    ['fc13-fulfil-closes-report', 'r.fulfilled = true;', 'r.fulfilled = true; for (const r of u.records) if (r.fulfilled) r.closed = true;'],
    ['fc13-closed-survives-failure', 'u.records.every(r =>', 'u.records.some(r =>', ['close-then-later-failure']],
    ['fc13-closed-with-unclosed-record', 'authored(r) && r.closed &&', 'authored(r) &&', ['close-one-of-two-kept-reports']],
    ['fc13-retire-drops-tie', "r.kind === 'kept' || r.kind === 'tied'", "r.kind === 'kept'", ['released-tie-only-through-retirement']],
    ['fc13-tie-compacted-twice', '!represented(u, r)', 'true'],
    ['fc13-stood-for-counted-twice', 'count: group.length,', 'count: group.length + ties.length,'],
    ['fc13-closed-sends-state', "const state = reading === null", "if (reading === 'closed') return 'retired'; const state = reading === null"],
  );
  mutations.push(
    ['figures-session-double-count', 'const records = u.records.filter(r => !represented(u, r));\n  const stoodForSessions = new Set(u.records.filter(r => represented(u, r)).map(r => r.measurement.session));', 'const records = u.records;\n  const stoodForSessions = new Set();', ['days-stood-for-excluded-beside-distinct-session']],
    ['figures-dropped-from-count', 'const aggregates = u.aggregates.map(a => a.detail);', 'const aggregates = u.aggregates.map(a => ({ ...a.detail, dropped: a.count }));', ['released-tie-only-through-retirement']],
    ['figures-note-dropped-from-count', '[note.detail, ...u.aggregates', '[{ ...note.detail, dropped: note.count }, ...u.aggregates', ['released-tie-only-through-retirement']],
    ['figures-bytes-held-record', "records.filter(r => r.kind === 'covered').reduce", 'records.reduce', ['released-tie-only-through-retirement']],
    ['figures-non-native-field', 'const aggregates = u.aggregates.map(a => a.detail);', 'const aggregates = u.aggregates.map(a => ({ ...a.detail, sessions: a.detail.occurrences?.length ?? 0 }));'],
    ['figures-held-stood-for-session', '!stoodForSessions.has(r.measurement.session)', 'true', ['stood-for-session-counted-once-with-held-report']],
    ['figures-later-batches-omitted', 'a.at > note.at', 'false', ['note-beside-two-later-batches']],
    ['figures-note-batches-counted-again', 'a.at > note.at', 'true', ['note-beside-two-later-batches']],
    ['figures-open-carries-dropped', "state !== 'open' &&", 'true &&'],
  );
  const expectedKinds = Object.fromEntries(mutations.map(([name]) => [name, 'reading']));
  for (const [name] of mutations.filter(([n]) => n.startsWith('figures-'))) expectedKinds[name] = 'figures';
  expectedKinds['fc13-stood-for-counted-twice'] = 'stock check';
  expectedKinds['fc13-closed-sends-state'] = 'summary state';
  expectedKinds['fc13-retire-drops-tie'] = 'stock check';
  for (const name of ['r1-commit-adds-record', 'r1-kept-replaces-covered', 'r5-rewrites-aggregate-cure']) expectedKinds[name] = 'stock check';
  for (const name of ['decision10-n-commit-only-kept-throws', 'commit-compacted-with-person-throws', 'd', 'e']) expectedKinds[name] = 'throw';
  for (const [name, from, to, required = []] of mutations) {
    assert.ok(model.includes(from), `mutation ${name}: missing target`);
    const m = new Function('assert', 'mapping', model.replace(from, to) +
      ';return {start,apply,facts,read,summaryState,summaryFigures,stockProjection};')(assert, mapping);
    const killed = lives.flatMap(life => {
      let u = m.start(life.decision10 === 'machine-may-close' ? false : undefined, life.closedPrecedence);
      const hits = [];
      for (const [i, step] of life.steps.entries()) {
        const before = structuredClone(u);
        try { u = m.apply(u, step.event); } catch (error) {
          assert.match(error.message, /^(not modelled:|native occurrence needs)/);
          if (step.reading !== null) hits.push({ life: life.name, kind: 'throw', step: i + 1 });
          break;
        }
        const f = m.facts(u), r = m.read(f, u.closedPrecedence);
        assert.equal(Object.hasOwn(step, 'open'), false);
        const kind = r !== step.reading ? 'reading' : m.summaryState(r, f) !== step.state ? 'summary state' :
          (step.unchanged && JSON.stringify(before) !== JSON.stringify(u) || step.event.type === 'retire' && before.records.some(r => r.kind === 'tied' && !u.records.some(n => JSON.stringify(n) === JSON.stringify(r)))) ? 'stock check' :
          Object.entries(step.stock ?? {}).some(([k, v]) => JSON.stringify(m.stockProjection(u[k])) !== JSON.stringify(v)) ? 'stock check' : step.figures !== undefined && JSON.stringify(m.summaryFigures(u)) !== JSON.stringify(step.figures) ? 'figures' : null;
        if (kind) hits.push({ life: life.name, kind, step: i + 1 });
      }
      return hits;
    });
    assert.ok(killed.length, `mutation ${name} survived`);
    const retained = { 'r1-kept-dropped-after-compaction': 'kept-failure-in-an-already-compacted-session', 'e': 'mutation-e-ruling-on-open', 'r1-second-failure-adds-record': 'mutation-g-one-record-per-session', 'r1-two-kept-collapse': 'two-kept-reports-in-one-session', 'd4-condition-also-counted-against': 'release-cure-qualifies-before-the-condition-if-decision-10-lets-the-machine-close' };
    if (retained[name]) assert.ok(killed.some(k => k.life === retained[name]), `mutation ${name}: original witness survived`);
    if (['e', 'r1-kept-dropped-after-compaction'].includes(name)) assert.ok(killed.some(k => k.life === retained[name] && k.kind === (name === 'e' ? 'throw' : 'stock check')), `mutation ${name}: original stock/admission witness survived`);
    const kind = expectedKinds[name];
    assert.ok(kind, `mutation ${name}: expected kill kind missing`);
    const witnesses = required.length ? required : [killed.find(k => k.kind === kind)?.life];
    for (const [life, by] of witnesses.map(w => (Array.isArray(w) ? w : [w, kind]))) {
      const hit = killed.find(k => k.life === life && k.kind === by);
      assert.ok(hit, `mutation ${name} must die by ${by} in ${life}`);
      if (life.startsWith('reviewer5-default-') || life.startsWith('witness-')) assert.equal(lives.find(l => l.name === life).decision10, undefined);
      console.log(`${name}: ${hit.kind} killed by ${hit.life} step ${hit.step}`);
    }
  }
});

test('figure coverage and positioned sources are explicit', t => {
  let frozen = 0, derived = 0, stopped = 0;
  for (const life of lives) {
    let u = start(life.decision10 === 'machine-may-close' ? false : undefined, life.closedPrecedence);
    for (const step of life.steps) {
      u = apply(u, step.event);
      if (step.state !== null) assert.ok(Object.hasOwn(step, 'figures'), life.name);
      if (step.figures?.stopped) {
        assert.equal(step.figures.stopped, 'note-beside-later-aggregates'); stopped++;
      } else if (step.figuresSource?.startsWith('Frozen')) frozen++;
      else if (step.figuresSource?.startsWith('Derived')) derived++;
      assert.equal(step.provisional, undefined, life.name);
      const sources = step.positions ?? [];
      const register = load(join(sprint, '../fc11/undecided.json'));
      for (const id of sources) {
        assert.equal(step.by, 'designer');
        assert.ok(step.amends);
        assert.ok(register.find(q => q.id === id)?.position, id);
      }
      if (step.by === 'designer') assert.ok(register.find(q => q.id === step.amends)?.position, life.name);
      for (const cite of step.cite ?? []) {
        const source = readFileSync(join(root, cite.path), 'utf8');
        assert.equal(source.split(cite.quote).length, 2, life.name + ': unique current spec quote');
      }
      if (step.reading === 'closed') assert.ok(sources.includes('closed-summary'), life.name);
      if (u.aggregates.some(a => a.standsFor)) assert.ok(sources.includes('stood-for-figures'), life.name);
      if (step.event.type === 'close' && ['reopened', 'stale-emitter'].includes(step.reading))
        assert.ok(sources.includes('closed-precedence'), life.name);
    }
  }
  t.diagnostic(`figures: ${frozen} frozen regression pins; ${derived} derived steps; ${stopped} stopped figures`);
  t.diagnostic(`judge lives: ${lives.length}; steps: ${lives.reduce((n, l) => n + l.steps.length, 0)}`);
});

test('figures read only section 7 native aggregate and note fields', t => {
  const fields = ['dropped', 'sessions', 'first-day', 'last-day', 'bytes'];
  let checked = 0;
  for (const life of lives) {
    let u = start(life.decision10 === 'machine-may-close' ? false : undefined, life.closedPrecedence);
    for (const step of life.steps) {
      u = apply(u, step.event);
      const guarded = structuredClone(u);
      for (const record of [...guarded.aggregates, ...guarded.notes]) {
        assert.deepEqual(Object.keys(record.detail).sort(), [...fields].sort());
        record.detail = new Proxy(record.detail, { get(target, key) {
          assert.ok(fields.includes(key), `non-native figure field: ${String(key)}`);
          return target[key];
        } });
      }
      assert.deepEqual(summaryFigures(guarded), summaryFigures(u));
      checked++;
    }
  }
  t.diagnostic(`native figure field boundary: ${checked} steps checked; no occurrence lists retained`);
});

test('native occurrence values and positive counts hold across every judge life', t => {
  let scanned = 0;
  for (const life of lives) {
    let u = start(life.decision10 === 'machine-may-close' ? false : undefined, life.closedPrecedence);
    for (const step of life.steps) {
      u = apply(u, step.event);
      for (const record of [...u.aggregates, ...u.notes]) {
        assert.ok(Number.isSafeInteger(record.count) && record.count > 0);
        assert.ok(Number.isFinite(record.at));
        assert.ok(Number.isInteger(record.detail.dropped) && record.detail.dropped >= 0);
        scanned++;
      }
    }
  }
  t.diagnostic(`judge aggregate/note scan: ${scanned} record snapshots; zero count: 0`);
});

test('zero-count aggregate and note acceptance faults are killed', t => {
  const source = readFileSync(new URL('./reading-and-summary-model.mjs', import.meta.url), 'utf8');
  const body = source.slice(source.indexOf('const KEPT_REPORT_HOLDS_A_CLAIM_OPEN'), source.indexOf('\nexport {'))
    .replaceAll('export function ', 'function ').replaceAll('export const ', 'const ');
  for (const [kind, key] of [['aggregate', 'aggregates'], ['note', 'notes']]) {
    let witness;
    for (const life of lives) {
      let u = start(life.decision10 === 'machine-may-close' ? false : undefined, life.closedPrecedence);
      for (const step of life.steps) {
        u = apply(u, step.event);
        if (u[key].length) { witness = structuredClone(u); break; }
      }
      if (witness) break;
    }
    assert.ok(witness, `${kind} witness`);
    witness[key][0].count = 0;
    const event = { type: 'known', value: true };
    assert.throws(() => apply(witness, event), /positive count/);
    const mutant = new Function('assert', 'mapping', body.replace('record.count > 0', 'record.count >= 0') + ';return apply;')(assert, mapping);
    assert.throws(() => assert.throws(() => mutant(witness, event)), /Missing expected exception/);
    t.diagnostic(`${kind}-zero-count-accepted: killed by native occurrence admission probe`);
  }
});
