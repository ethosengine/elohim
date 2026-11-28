import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';

const root = resolve(import.meta.dirname, '../..');
const directory = 'genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11';
const load = name => JSON.parse(readFileSync(resolve(root, directory, name), 'utf8'));
const lives = load('lives.json'), undecided = load('undecided.json'), cases = load('cases.json');
const copy = structuredClone;
// Injective symbolic addresses stand for atom_cid, not its binary codec. Bytes are fixture
// measurements of serialized lines, not JS object sizes. Days abbreviate RFC3339 UTC days.
// This model covers admitted records in an already migrated, sufficiently sized store;
// it does not emulate locking, disk failures, capacity admission or the native CID codec.
const canonical = value => JSON.stringify(value, (_, v) => v && typeof v === 'object' && !Array.isArray(v)
  ? Object.fromEntries(Object.keys(v).sort().map(k => [k, v[k]])) : v);
export const address = value => `address:${canonical(value)}`;
const identity = e => address([e.policy, e.record, e.automatic, e.protected || null]);
const bytes = records => records.reduce((n, e) => n + e.bytes, 0);
const digest = records => address(records.map(e => e.address));
const oracle = new WeakMap();
export function start() {
  const s = { records: [], links: [], receipts: [], spool: {}, clock: 0,
    aggregates: [], interpretations: [], releaseLinks: [], notes: [] };
  oracle.set(s, []);
  return s;
}
export function read(s) { return { ...copy(s), addresses: s.records.map(e => e.address), count: s.records.length }; }
const unresolved = id => { throw new Error(`undecided: ${id}`); };
export const undecidedActs = {
  'select-session': 'session-selection', 'attribute-authored': 'authored-session',
  'compact-linked-neighbor': 'linked-neighbor', 'reconstruct': 'read-back',
  'move': 'aggregate-collision', 'condition-instance': 'condition-instance',
  'summary-cure': 'summary-cure', 'watch-origin': 'watch-origin', 'summary-class': 'summary-class',
  'old-declaration': 'old-declaration', 'fulfil': 'fulfilled-link', 'close-kept': 'kept-closure',
};
function append(s, input, fault) {
  const e = copy(input); e.address = identity(e);
  for (const old of s.records) {
    if (old.address === e.address && fault !== 'duplicate-retry') return old.address;
    if (old.record.kind === 'occurrence' && e.record.kind === 'occurrence' &&
        canonical(old.record.source) === canonical(e.record.source) && fault !== 'duplicate-retry') {
      const normalized = { ...e.record, observed_at: old.record.observed_at };
      if (canonical(old.record) !== canonical(normalized)) {
        if (fault !== 'accept-conflict') throw new Error('source identity already retained with different evidence');
      } else {
        if (e.protected && !old.protected) throw new Error('retry cannot change retained protection');
        return old.address;
      }
    }
  }
  s.records.push(e);
  return e.address;
}
function reclaim(s, a, fault) {
  const records = s.records, groups = records.map(e => [e]);
  // References connect undirected dependency groups, as the Rust union-find does.
  for (const e of records) for (const ref of e.refs ?? []) {
    const left = groups.find(g => g.includes(e)), right = groups.find(g => g.some(r => r.address === ref));
    if (right && left !== right) { left.push(...right); groups.splice(groups.indexOf(right), 1); }
  }
  const eligible = groups.filter(g => {
    const recovery = new Set(g.filter(e => e.record.relation === 'experienced-recovery')
      .flatMap(e => [e.record.occurrence, e.record.evidence]));
    const classified = new Set(g.filter(e => e.record.relation === 'routine-success').map(e => e.record.occurrence));
    const protectedGroup = g.some(e => (e.protected && fault !== 'remove-protected') ||
      e.record.kind === 'commitment-link' && fault !== 'ignore-commitment' || e.record.relation === 'protected' ||
      (a.flowRefs ?? []).includes(e.address) || (a.incoming ?? []).includes(e.address) ||
      (e.refs ?? []).some(ref => !records.some(r => r.address === ref) && !(a.flowRefs ?? []).includes(ref)) ||
      e.record.observed_at > s.clock || e.record.at > s.clock);
    const occurrences = g.filter(e => e.record.kind === 'occurrence');
    const routine = occurrences.every(e => (e.automatic === true || classified.has(e.address)) &&
      e.record.outcome === 'passed' && e.record.source.producer !== 'human' && e.record.message === null && !e.refs?.length) &&
      g.every(e => e.record.kind === 'occurrence' || e.record.relation === 'routine-success');
    const resolved = recovery.size > 0 && occurrences.every(e => recovery.has(e.address));
    const newest = Math.max(...g.filter(e => e.record.relation !== 'routine-success')
      .map(e => e.record.observed_at ?? e.record.at));
    return !protectedGroup && (routine || resolved) && s.clock - newest >=
      (routine ? a.routineDays : a.resolvedDays) - (fault === 'early-reclaim' ? 1 : 0);
  });
  const newest = g => Math.max(...g.filter(e => e.record.relation !== 'routine-success').map(e => e.record.observed_at ?? e.record.at));
  eligible.sort((a, b) => newest(a) - newest(b) ||
    a.map(e => e.address).sort()[0].localeCompare(b.map(e => e.address).sort()[0]));
  if (fault === 'newest-first') eligible.reverse();
  const selected = new Set();
  let remaining = bytes(records);
  for (const g of eligible) {
    if (remaining <= Math.max(0, a.target - (a.reservedBytes ?? 0))) break;
    for (const e of g) selected.add(e.address);
    remaining -= bytes(g);
  }
  if (!selected.size) return;
  const kept = records.filter(e => !selected.has(e.address));
  s.receipts.push({ policyCid: a.policyCid, at: s.clock, beforeBytes: bytes(records), afterBytes: bytes(kept),
    removedRecords: records.length - kept.length, beforeDigest: digest(records), afterDigest: digest(kept) });
  if (fault !== 'unbounded-receipts') s.receipts = s.receipts.slice(-a.recentReceipts);
  s.records = kept;
  s.links = s.links.filter(l => kept.some(e => e.address === l.address));
}
function compact(s, a, fault) {
  if (a.cure.kind !== 'release') unresolved('condition-instance');
  if (s.aggregates.some(g => g.subject === a.claim)) unresolved('aggregate-collision');
  const unit = s.records.filter(e => e.record.kind === 'occurrence' && e.record.subject === a.claim);
  // Decision 10's current default, not a ruling on author closure.
  if (unit.some(e => !e.automatic || e.protected || s.links.some(l => l.kind === 'commitment-link' && l.occurrence === e.address))) return;
  const groups = new Map();
  for (const e of unit) {
    const r = e.record, key = fault === 'one-aggregate' ? 'unit' : canonical([r.participant, r.outcome, r.detail.emitter]);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(e);
  }
  for (const group of groups.values()) {
    const r = group[0].record, times = group.map(e => e.record.observed_at);
    s.aggregates.push({ source: { producer: r.source.producer, run: 'compacted',
      item: `compacted:${address([a.claim, r.outcome, r.participant, r.detail.emitter, a.cure.name])}` },
    subject: a.claim, outcome: r.outcome, participant: r.participant, observed_at: Math.max(...times),
    count: group.length, duration_ms: null,
    detail: { emitter: r.detail.emitter, sessions: new Set(group.map(e => e.record.source.run)).size,
      'first-day': Math.min(...times), 'last-day': Math.max(...times), bytes: bytes(group) }, protected: false });
  }
  if (fault !== 'retain-covered') s.records = s.records.filter(e => !unit.includes(e));
  s.interpretations.push({ claim: a.claim, summary: a.cure.sentence });
  if (fault !== 'omit-release-link') s.releaseLinks.push({ claim: a.claim, relation: 'available-release', evidence: a.cure.name });
}
function retire(s, a, fault) {
  if (s.notes.some(n => n.subject === a.claim && n.detail.cure === a.cure)) return;
  // The life supplies the person's ruling. Natural recovery needs the separately
  // undecided watch origin; this act does not infer it from lost observations.
  if (!a.ruling) unresolved('watch-origin');
  const gs = s.aggregates.filter(g => g.subject === a.claim);
  s.notes.push({ source: { producer: a.producer, run: 'retired', item: `retired:${address([a.claim, a.emitter, a.cure])}` },
    subject: a.claim, outcome: 'passed', participant: a.participant, observed_at: s.clock,
    count: gs.reduce((n, g) => n + g.count, 0), duration_ms: null,
    detail: { emitter: a.emitter, cure: a.cure, sessions: gs.reduce((n, g) => n + g.detail.sessions, 0),
      'first-day': Math.min(...gs.map(g => g.detail['first-day'])), 'last-day': Math.max(...gs.map(g => g.detail['last-day'])),
      bytes: gs.reduce((n, g) => n + g.detail.bytes, 0) }, protected: fault !== 'unprotected-note' });
}
export function apply(store, act, fault = null) {
  const s = copy(store), ever = copy(oracle.get(store));
  oracle.set(s, ever);
  if (undecidedActs[act.type]) unresolved(undecidedActs[act.type]);
  s.clock = act.at ?? s.clock;
  let result = null;
  switch (act.type) {
    case 'append': result = append(s, act.entry, fault); break;
    case 'link': {
      const r = act.entry.record;
      if (!s.records.some(e => e.address === r.occurrence && e.record.kind === 'occurrence'))
        throw new Error('occurrence reference is not retained');
      const original = s.records.find(e => e.address === r.occurrence).record;
      if (r.relation === 'experienced-recovery') {
        const recovered = s.records.find(e => e.address === r.evidence)?.record;
        if (!recovered || r.outcome !== 'passed' || recovered.outcome !== 'passed' ||
            !r.observer || original.participant !== r.observer || recovered.participant !== r.observer ||
            original.subject !== recovered.subject || original.source.producer !== recovered.source.producer ||
            original.source.run === recovered.source.run || recovered.observed_at < original.observed_at)
          throw new Error('recovery needs a later successful experience by the original participant on the same subject');
      }
      result = append(s, act.entry, fault);
      if (!s.links.some(l => l.address === result)) s.links.push({ ...r, address: result });
      break;
    }
    case 'reclaim': reclaim(s, act, fault); break;
    case 'drain': {
      // note is the file observed by this invocation, not an invisible observation history.
      s.spool[act.file] = copy(act.note);
      if (fault === 'remove-before-append') delete s.spool[act.file];
      try { result = append(s, act.note, fault); }
      catch (error) { return { store: s, result: { error: error.message } }; }
      if (act.remove) delete s.spool[act.file];
      break;
    }
    case 'compact': compact(s, act, fault); break;
    case 'retire': case 'note': retire(s, act, fault); break;
    case 'read': break;
    default: throw new Error(`not modelled: ${act.type}`);
  }
  for (const e of s.records) if (!ever.includes(e.address)) ever.push(e.address);
  if (fault === 'read-reclaimed' && act.type === 'reclaim') s.leakedHistory = ever;
  return { store: s, result };
}
function replay(life, fault = null) {
  let s = start();
  for (const [i, step] of life.steps.entries()) {
    const label = `${life.name} step ${i + 1}`, before = read(s);
    let next;
    if (step.error) {
      assert.throws(() => apply(s, step.act, fault), { message: step.error }, label);
      next = { store: s, result: null };
    } else next = apply(s, step.act, fault);
    assert.deepEqual(read(s), before, `${label}: input mutated`);
    s = next.store;
    assert.deepEqual(read(s), step.holds, label);
    if ('result' in step) assert.deepEqual(next.result, step.result, `${label}: result`);
    if (step.oracle) assert.deepEqual(oracle.get(s), step.oracle.everHeld, `${label}: oracle`);
  }
  return s;
}
for (const life of lives) test(`store life: ${life.name}`, () => replay(life));
// A cite is pinned by its quoted words, not by its line: a line that only moved is not a change
// of behaviour, and a quote that is gone is one somebody must look at. `line` is where it was.
const text = path => readFileSync(resolve(root, path), 'utf8');
const SPEC = 'genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md';
test('every cite quotes words its source still holds, and every row of the decay table is cited', () => {
  const quoted = [];
  for (const life of lives) for (const step of life.steps) {
    assert.ok(['code', 'spec'].includes(step.by));
    for (const c of step.cite) {
      assert.ok(c.quote.length > 0);
      assert.ok(text(c.path).includes(c.quote), `${life.name}: ${c.path} no longer holds "${c.quote}" (was line ${c.line})`);
      if (step.by === 'code') assert.match(c.path, /^elohim\/.*\.rs$/);
      else { assert.equal(c.path, SPEC); assert.ok(c.section); quoted.push(c.quote); }
    }
  }
  // The table of section 7 that says what compaction and retirement write, one row for each field.
  const spec = text(SPEC), section = spec.slice(spec.indexOf('\n## 7. '), spec.indexOf('\n## 7a. '));
  const lines = section.split('\n'), head = lines.findIndex(l => l.startsWith('| Field |'));
  assert.ok(head >= 0, 'the field table of section 7 is gone');
  const rows = [];
  for (const l of lines.slice(head + 2)) { if (!l.startsWith('|')) break; rows.push(l); }
  assert.equal(rows.length, 12, 'rows of the field table of section 7');
  for (const row of rows) assert.ok(quoted.some(q => row.includes(q)), `no life cites the table row: ${row.slice(0, 60)}`);
});
test('case accounting is total, exclusive, bidirectional, and has no orphan', () => {
  const ids = [...Array.from({ length: 18 }, (_, i) => `C${i + 1}`), 'N1', 'N2', 'N4', 'N5', 'N7', 'N8', 'N10',
    ...Array.from({ length: 15 }, (_, i) => `H${i + 1}`), 'X'];
  assert.deepEqual(cases.map(c => c.id).sort(), ids.sort());
  for (const c of cases) {
    assert.equal(['lives', 'undecided', 'outside'].filter(k => k in c).length, 1, c.id);
    assert.ok(['a', 'b', 'c', 'd'].includes(c.kind));
    if (c.outside) assert.ok(['c', 'd'].includes(c.kind) && c.outside.length > 10);
    for (const name of c.lives ?? []) assert.ok(lives.some(l => l.name === name && l.cases.includes(c.id)), name);
    for (const id of c.undecided ?? []) assert.ok(undecided.some(u => u.id === id && u.cases.includes(c.id)), id);
    // A case comes from the design, quoted, or from a review, named.
    if (c.spec) { assert.equal(c.spec.path, SPEC); assert.ok(text(SPEC).includes(c.spec.quote), `${c.id}: the design no longer holds "${c.spec.quote}"`); }
    else assert.ok(c.review && c.review.length > 20, c.id);
  }
  for (const l of lives) assert.ok(cases.some(c => c.lives?.includes(l.name)), l.name);
  for (const u of undecided) {
    assert.equal(u.whoDecides, 'steward'); assert.ok(u.options.length >= 2 && u.options.every(o => o.holds));
    assert.ok(cases.some(c => c.undecided?.includes(u.id)), u.id);
  }
});
test('unresolved acts stop at registered questions', () => {
  for (const [type, id] of Object.entries(undecidedActs)) {
    assert.ok(undecided.some(u => u.id === id));
    assert.throws(() => apply(start(), { type }), { message: `undecided: ${id}` });
  }
  // Also exercise context-dependent guards, not just explicit question acts.
  const s = replay(lives.find(l => l.name === 'release-compaction'));
  assert.throws(() => apply(s, { type: 'compact', claim: 'claim', cure: { kind: 'release' } }), /undecided: aggregate-collision/);
  assert.throws(() => apply(start(), { type: 'compact', cure: { kind: 'condition' } }), /undecided: condition-instance/);
  assert.throws(() => apply(s, { type: 'retire', claim: 'claim' }), /undecided: watch-origin/);
  const thrown = [...readFileSync(new URL(import.meta.url), 'utf8').matchAll(/unresolved\('([^']+)'\)/g)].map(m => m[1]);
  for (const id of thrown) assert.ok(undecided.some(u => u.id === id), id);
});
test('a bounded read cannot distinguish never-held from reclaimed history', () => {
  const a = replay(lives.find(l => l.name === 'forgotten-address'));
  const b = replay(lives.find(l => l.name === 'never-held-control'));
  assert.deepEqual(read(a), read(b));
  assert.notDeepEqual(oracle.get(a), oracle.get(b));
  assert.ok(!Object.hasOwn(read(a), 'everHeld'));
});
export const faults = [
  ['duplicate-retry', 'held-retry'], ['accept-conflict', 'conflicting-evidence'],
  ['remove-protected', 'protected-record'], ['read-reclaimed', 'forgotten-address'],
  ['one-aggregate', 'release-compaction'], ['remove-before-append', 'spool-refusal'],
  ['early-reclaim', 'age-and-order'], ['newest-first', 'age-and-order'],
  ['unbounded-receipts', 'forgotten-address'], ['retain-covered', 'release-compaction'],
  ['omit-release-link', 'release-compaction'], ['unprotected-note', 'archival-note'],
];
for (const [fault, name] of faults) test(`fault killed: ${fault} by ${name}`, () => {
  assert.throws(() => replay(lives.find(l => l.name === name), fault), assert.AssertionError);
});
