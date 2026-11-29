import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import test from 'node:test';
import { expand, write } from './feedback-store-lives-form.mjs';
import { start as judgeStart, apply as judgeApply, read as judgeRead, facts as judgeFacts } from './reading-and-summary-model.mjs';

const root = resolve(import.meta.dirname, '../..');
const directory = 'genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc11';
const load = name => JSON.parse(readFileSync(resolve(root, directory, name), 'utf8'));
// lives.json stores explicit changes between steps for review. To read one life written
// out in full:  node genesis/orchestrator/feedback-store-lives-form.mjs show <life name>
// After adding or changing a life:  node genesis/orchestrator/feedback-store-lives-form.mjs write
const lives = expand(load('lives.json')), undecided = load('undecided.json'), cases = load('cases.json');
const copy = structuredClone;
// Injective symbolic addresses stand for atom_cid, not its binary codec. Bytes are fixture
// measurements of serialized lines, not JS object sizes. Days abbreviate RFC3339 UTC days.
// This model covers admitted records in an already migrated, sufficiently sized store;
// it does not emulate locking, disk failures, general capacity admission or the native CID codec.
// Rust scans the whole serialized record (detail included) for content-address-shaped values;
// this model takes explicit refs. Rust compares address bytes; symbolic addresses here use
// plain JS code-unit order, not localeCompare. Rust fails reclaim if the flow log cannot be
// read (generation.rs:232-236); this model assumes readable flowRefs. Append-triggered
// reclaim is not modelled. Drain models only the producer-policy admission refusal.
// Two inputs of the `reclaim` act, `incoming` and `reservedBytes`, exist in Rust only when an
// append triggers the reclaim (an explicit reclaim passes none and zero). The lives hand them to
// an explicit act to pin the rule they feed, not the trigger.
// Aggregates and retirement notes are occurrence projections held outside `records`;
// their symbolic addresses participate in the same occurrence-reference check.
// A step is fixed by code, by the spec, or `by: designer`: a rule the designer decided in these
// lives that the spec does not yet say. A designer step names its positioned question id
// in `amends`, or the spec words it changes for a legacy RULES entry. The two rules decided on 2026-11-28 are now in the design, so their
// steps are `by: spec`. Until 2026-11-29 the design stated them on its author's decision alone and
// each such step said so in `decidedBy`; the steward then ruled that they stand, and the marks
// came off (see UNRULED below, which is how a rule is marked again).
// The batch rule (2026-11-28): a compaction's `source.item` ends with a batch part,
// the address of the sorted addresses of the records it replaces. A later batch then appends
// its own aggregate, and the same batch compacted again is the one already held
// (generation.rs:406-421 unchanged). RETAIN (2026-11-28): held aggregates never change
// or gain successors on a move; their source.item keeps the cure of their compaction.
// Nor does `reclaim` select aggregates, so the reclaim of a retired unit's aggregates
// (the design's section 7) is not modelled here; it is for this station's Rust test.
// Legacy direct amendments of design words. Current working positions live in undecided.json;
// their designer steps name the question id instead of inventing a spec amendment.
const RULES = {};
// Rules the design states on its author's decision, which the steward has not ruled on: each
// entry gives the design's words for the rule (`quote`) and, where only one kind of act rests
// on it, that act (`onlyAct`). A step that rests on one carries `decidedBy`, so a reader of a
// life can tell it from a step that the steward's design fixes; the check below requires the
// mark on exactly those steps. None today. Two stood here until the steward ruled on
// 2026-11-29 that they stand (the design's section 16, item 12): the batch part of a
// compaction's `source.item` (section 7's field table, for a `compact` act) and the sentence of
// R5 by which a held aggregate is never rewritten. To mark a rule again, put its entry back.
const DECIDED_BY = "the design's author; the steward has not ruled";
const UNRULED = [];
const canonical = value => JSON.stringify(value, (_, v) => v && typeof v === 'object' && !Array.isArray(v)
  ? Object.fromEntries(Object.keys(v).sort().map(k => [k, v[k]])) : v);
export const address = value => `address:${canonical(value)}`;
const identity = e => address([e.policy, e.record, e.automatic, e.protected || null]);
const bytes = records => records.reduce((n, e) => n + e.bytes, 0);
const digest = records => address(records.map(e => e.address));
const oracle = new WeakMap();
// Flow input belongs to the flow log, never to the feedback store's read.
const flow = new WeakMap();
const fulfilled = (s, commitment) => (flow.get(s) ?? []).find(e => e.fulfills?.includes(commitment));
const closed = (s, id) => s.records.some(e => e.record.kind === 'interpretation' &&
  e.record.objective === 'close' && e.record.occurrences.includes(id));
const released = (s, id) => s.links.some(l => l.kind === 'commitment-link' &&
  l.occurrence === id && fulfilled(s, l.commitment));
export function start() {
  const s = { records: [], links: [], receipts: [], spool: {}, clock: 0,
    aggregates: [], interpretations: [], releaseLinks: [], notes: [] };
  oracle.set(s, []);
  flow.set(s, []);
  return s;
}
export function read(s) {
  for (const e of [...s.records, ...s.interpretations, ...s.releaseLinks, ...s.links])
    validateLinks(s, e.record ?? e);
  return { ...copy(s), addresses: s.records.map(e => e.address), count: s.records.length };
}
const unresolved = id => { throw new Error(`undecided: ${id}`); };
export const undecidedActs = {
  'select-session': 'session-selection', 'attribute-authored': 'authored-session',
  'compact-linked-neighbor': 'linked-neighbor', 'reconstruct': 'read-back',
  'condition-instance': 'condition-instance',
  'compact-protected': 'protected-compaction', 'summary-class': 'summary-class',
  'old-declaration': 'old-declaration',
};
// Code citations, checked below just like the lives' `by: code` citations.
const linkCode = [
  { path: 'elohim/epr-rea/src/feedback_store.rs', line: 198,
    quote: 'for cid in occurrences {\n                occurrence(entries, cid)?;\n            }' },
  { path: 'elohim/epr-rea/src/feedback_store.rs', line: 206,
    quote: '            occurrence(entries, target)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs', line: 219,
    quote: 'let original = occurrence(entries, target)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs', line: 233,
    quote: 'let recovered = occurrence(entries, evidence)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs', line: 258,
    quote: 'validate_links(&entries, &entry.record)?;\n        entries.push(entry);' },
];
function occurrenceRefs(r) {
  if (r.kind === 'interpretation') return r.occurrences;
  if (r.kind === 'commitment-link' || r.kind === 'evidence-link')
    return [r.occurrence, ...(r.relation === 'experienced-recovery' ? [r.evidence] : [])];
  return [];
}
function validateLinks(s, r) {
  // Like validate_links, this does not require an external commitment/release or an
  // arbitrary detail/refs value to be a held occurrence.
  for (const id of occurrenceRefs(r)) if (
    !s.records.some(e => e.address === id && e.record.kind === 'occurrence') &&
    ![...s.aggregates, ...s.notes].some(e => address(e) === id))
    throw new Error('occurrence reference is not retained');
}
function admitClose(s, r, fault) {
  if (r.kind !== 'interpretation' || r.objective !== 'close' || !r.summary || !r.occurrences.length)
    throw new Error('closing needs an Interpretation with objective close and the author’s summary');
  if (!r.author || r.occurrences.some(id => {
    const original = s.records.find(e => e.address === id);
    if (!original || original.record.kind !== 'occurrence') return true;
    if (original.automatic === true && fault !== 'close-captured') return true;
    if (!original.record.participant) return fault !== 'close-anonymous';
    return original.record.participant !== r.author && fault !== 'close-non-author';
  })) throw new Error('only the named participant may close every named non-captured record');
}
function append(s, input, fault, currentStore = false, act = currentStore ? 'append-current-store' : 'append') {
  // The proposed store admission applies to every append, before retry or mutation.
  // currentStore is solely the explicitly labelled life of today's permissive Rust store.
  if (!currentStore && input.record.kind === 'interpretation' && input.record.objective === 'close')
    admitClose(s, input.record, fault);
  if (fault !== `unheld-${act}`) validateLinks(s, input.record);
  const e = copy(input); e.address = identity(e);
  for (const old of s.records) {
    if (old.address === e.address && !['duplicate-retry', 'duplicate-link'].includes(fault)) return old.address;
    if (old.record.kind === 'occurrence' && e.record.kind === 'occurrence' &&
        canonical(old.record.source) === canonical(e.record.source) && fault !== 'duplicate-retry') {
      const normalized = { ...e.record, observed_at: old.record.observed_at };
      if (canonical(old.record) !== canonical(normalized)) {
        if (fault !== 'accept-conflict') throw new Error('source identity already retained with different evidence');
      } else {
        if (e.protected && !old.protected) throw new Error('retry cannot change retained protection; author a protection evidence link');
        return old.address;
      }
    }
  }
  s.records.push(e);
  return e.address;
}
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
function reclaim(s, a, fault) {
  const records = s.records, groups = records.map(e => [e]);
  // References connect undirected dependency groups, as the Rust union-find does.
  for (const e of records) for (const ref of e.refs ?? []) {
    const left = groups.find(g => g.includes(e)), right = groups.find(g => g.some(r => r.address === ref));
    if (right && left !== right) { left.push(...right); groups.splice(groups.indexOf(right), 1); }
  }
  const groupTime = g => Math.max(...g.filter(e => e.record.kind !== 'commitment-link' &&
    (fault === 'newest-includes-routine' || e.record.relation !== 'routine-success'))
    .map(e => e.record.observed_at ?? e.record.at),
    ...g.filter(e => e.record.kind === 'commitment-link').map(e =>
      fulfilled(s, e.record.commitment)?.occurredAt ?? -Infinity));
  const flowProtects = id => fault !== 'ignore-other-flow' && (a.flowReferences ?? []).some(r => r.refs.includes(id) &&
    !fulfilled(s, r.id) && !r.fulfills?.some(c => fulfilled(s, c)));
  const eligible = groups.filter(g => {
    const recovery = new Set(g.filter(e => e.record.relation === 'experienced-recovery')
      .flatMap(e => [e.record.occurrence, e.record.evidence]));
    for (const e of g) if (e.record.kind === 'commitment-link' && fulfilled(s, e.record.commitment))
      recovery.add(e.record.occurrence);
    if (fault === 'close-resolves-retention') for (const e of g)
      if (closed(s, e.address)) recovery.add(e.address);
    const classified = new Set(g.filter(e => e.record.relation === 'routine-success').map(e => e.record.occurrence));
    const protectedGroup = g.some(e => (e.protected && fault !== 'remove-protected') ||
      e.record.kind === 'commitment-link' && !fulfilled(s, e.record.commitment) && fault !== 'ignore-commitment' || e.record.relation === 'protected' ||
      (fault !== 'ignore-flow' && ((a.flowRefs ?? []).includes(e.address) || flowProtects(e.address))) || (fault !== 'ignore-incoming' && (a.incoming ?? []).includes(e.address)) ||
      fault !== 'ignore-unknown' && (e.refs ?? []).some(ref => !records.some(r => r.address === ref) && !(a.flowRefs ?? []).includes(ref) && !fulfilled(s, ref) && !(a.flowReferences ?? []).some(r => r.id === ref)) ||
      fault !== 'ignore-future' && (e.record.observed_at > s.clock || e.record.at > s.clock));
    const occurrences = g.filter(e => e.record.kind === 'occurrence');
    const routine = occurrences.every(e => (e.automatic === true || classified.has(e.address)) &&
      e.record.outcome === 'passed' && (fault === 'routine-human' || e.record.source.producer !== 'human') && (fault === 'routine-message' || e.record.message === null) && !e.refs?.length) &&
      g.every(e => e.record.kind === 'occurrence' || e.record.relation === 'routine-success');
    const resolved = recovery.size > 0 && occurrences[fault === 'resolved-some' ? 'some' : 'every'](e => recovery.has(e.address));
    const newest = groupTime(g);
    return !protectedGroup && (routine || resolved) && s.clock - newest >=
      (fault === 'reclaim-fulfilled-young' && g.some(e => e.record.kind === 'commitment-link' && fulfilled(s, e.record.commitment)) ? 0 : routine ? a.routineDays : a.resolvedDays) - (fault === 'early-reclaim' ? 1 : 0);
  });
  const newest = groupTime;
  eligible.sort((a, b) => newest(a) - newest(b) ||
    compare(a.map(e => e.address).sort()[0], b.map(e => e.address).sort()[0]));
  if (fault === 'newest-first') eligible.reverse();
  const selected = new Set();
  let remaining = bytes(records);
  for (const g of eligible) {
    if (remaining <= Math.max(0, a.target - (fault === 'ignore-reserve' ? 0 : (a.reservedBytes ?? 0)))) break;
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
  const unit = s.records.filter(e => e.record.kind === 'occurrence' && e.record.subject === a.claim);
  // A close never releases a commitment's hold. Fulfilment does, but its record stays.
  const tied = e => s.links.some(l => l.kind === 'commitment-link' && l.occurrence === e.address);
  if (unit.some(e => !released(s, e.address) &&
    (tied(e) && fault !== 'compact-commitment' || !e.automatic && !closed(s, e.address)))) return;
  // Independent of the hold: no commitment link may be left naming a replaced record.
  const covered = unit.filter(e => e.automatic &&
    (!tied(e) || fault === 'compact-commitment' || fault === 'compact-linked-record' || fault === 'compact-released' && released(s, e.address)) &&
    (fault === 'compact-pass' || e.record.outcome !== 'passed'));
  if (!covered.length && unit.some(e => released(s, e.address)) && !s.aggregates.some(g => g.subject === a.claim)) return;
  if (covered.some(e => e.protected)) unresolved('protected-compaction');
  // Mutation faults deliberately violate RETAIN; the normal path never reads a cure
  // back from an aggregate's symbolic source.
  if (['rewrite-aggregate-cure', 'successor-aggregate-copy'].includes(fault)) {
    for (const g of [...s.aggregates].filter(g => g.subject === a.claim)) {
      const tuple = JSON.parse(g.source.item.slice('compacted:address:'.length));
      if (tuple[4] === a.cure.name) continue;
      tuple[4] = a.cure.name;
      const moved = copy(g); moved.source.item = `compacted:${address(tuple)}`;
      if (fault === 'rewrite-aggregate-cure') g.source.item = moved.source.item;
      else s.aggregates.push(moved);
    }
  }
  const runs = covered.map(e => e.record.source.run);
  if (new Set(runs).size !== runs.length ||
      runs.some(r => r.startsWith('spool-')) && runs.some(r => !r.startsWith('spool-')))
    unresolved('session-selection');
  const groups = new Map();
  for (const e of covered) {
    const r = e.record, key = fault === 'one-aggregate' ? 'unit' : canonical([r.participant, r.outcome, r.detail.emitter]);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(e);
  }
  for (const group of groups.values()) {
    const r = group[0].record, times = group.map(e => e.record.observed_at);
    const batch = address(group.map(e => e.address).sort());
    const tuple = [a.claim, r.outcome, r.participant, r.detail.emitter, a.cure.name];
    if (fault !== 'omit-batch') tuple.push(batch);
    const aggregate = { source: { producer: r.source.producer, run: 'compacted',
      item: `compacted:${address(tuple)}` },
    subject: a.claim, outcome: r.outcome, participant: r.participant, observed_at: Math.max(...times),
    count: group.length, duration_ms: null,
    detail: { emitter: r.detail.emitter, sessions: fault === 'wrong-sessions' ? 1 : new Set(group.map(e => e.record.source.run)).size,
      'first-day': Math.min(...times), 'last-day': Math.max(...times), bytes: bytes(group) }, protected: false };
    // generation.rs:406-421: held sources return time-normalized equal evidence,
    // and refuse different evidence. The batch discriminator needs no store change.
    const held = s.aggregates.find(g => canonical(g.source) === canonical(aggregate.source));
    if (held) {
      if (canonical(held) !== canonical({ ...aggregate, observed_at: held.observed_at }))
        throw new Error('source identity already retained with different evidence');
    } else if (fault === 'merge-batches' && s.aggregates.some(g => g.subject === a.claim)) {
      const previous = s.aggregates.find(g => g.subject === a.claim);
      previous.count += aggregate.count;
      previous.detail.sessions += aggregate.detail.sessions;
      previous.detail.bytes += aggregate.detail.bytes;
      previous.detail['first-day'] = Math.min(previous.detail['first-day'], aggregate.detail['first-day']);
      previous.detail['last-day'] = Math.max(previous.detail['last-day'], aggregate.detail['last-day']);
      previous.observed_at = Math.max(previous.observed_at, aggregate.observed_at);
    } else s.aggregates.push(aggregate);
  }
  if (fault !== 'retain-covered') s.records = s.records.filter(e => !covered.includes(e));
  // The old projections omit identity-bearing native fields. A caller may supply
  // complete entries as fixture inputs; without them equal projections do not prove
  // equal native addresses (in particular author/time/occurrence refs may differ).
  const interpretation = a.interpretation ?? { claim: a.claim, summary: a.cure.sentence };
  const releaseLink = a.releaseLink ?? { claim: a.claim, relation: 'available-release', evidence: a.cure.name };
  const hold = (list, entry) => {
    if (entry.record) {
      if (!list.some(old => old.record && identity(old) === identity(entry))) list.push(copy(entry));
    } else {
      if (list.some(old => canonical(old) === canonical(entry))) unresolved('compaction-evidence-identity');
      list.push(copy(entry));
    }
  };
  if (fault !== 'unheld-compact-interpretation') validateLinks(s, interpretation.record ?? interpretation);
  if (fault !== 'unheld-compact-release') validateLinks(s, releaseLink.record ?? releaseLink);
  hold(s.interpretations, interpretation);
  if (fault !== 'omit-release-link') hold(s.releaseLinks, releaseLink);
}
function retire(s, a, fault) {
  const held = s.notes.find(n => n.subject === a.claim && n.detail.cure === a.cure);
  // The caller repeats the same note source and evidence; generation's time-normalized
  // same-source rule returns it. This is not the command-level R7 refusal.
  if (held) return held;
  const gs = s.aggregates.filter(g => g.subject === a.claim);
  if (!a.ruling && gs.length) {
    // The judge/caller supplies qualifying sessions. Stored aggregates have no compaction
    // timestamp, so the store cannot reconstruct this boundary from first/last-day.
    if (!a.afterCurrentCure) unresolved('read-back');
    const recoveries = [];
    for (const g of gs) {
      const pass = s.records.filter(e => e.record.kind === 'occurrence' &&
        e.record.subject === g.subject && e.record.outcome === 'passed' && g.participant &&
        e.record.participant === g.participant && e.record.source.producer === g.source.producer &&
        a.afterCurrentCure.includes(e.record.source.run) && e.record.source.run !== g.source.run &&
        e.record.observed_at >= g.observed_at).sort((a, b) => a.record.observed_at - b.record.observed_at)[0];
      // A known boundary with no qualifying pass is on-watch, not missing history.
      if (!pass) return null;
      recoveries.push({ kind: 'evidence-link', occurrence: address(g),
        evidence: pass.address, relation: 'experienced-recovery', observer: g.participant,
        outcome: 'passed', at: pass.record.observed_at });
    }
    // Both addresses come from held occurrences above; no caller-supplied links.
    if (fault !== 'omit-recovery') for (const link of recoveries)
      if (!s.links.some(held => canonical(held) === canonical(link))) s.links.push(link);
  }
  s.notes.push({ source: { producer: a.producer, run: 'retired', item: `retired:${address([a.claim, a.emitter, a.cure])}` },
    subject: a.claim, outcome: 'passed', participant: a.participant, observed_at: s.clock,
    count: gs.reduce((n, g) => n + g.count, 0), duration_ms: null,
    detail: { emitter: a.emitter, cure: a.cure, sessions: gs.reduce((n, g) => n + g.detail.sessions, 0),
      'first-day': Math.min(...gs.map(g => g.detail['first-day'])), 'last-day': Math.max(...gs.map(g => g.detail['last-day'])),
      bytes: gs.reduce((n, g) => n + g.detail.bytes, 0) }, protected: fault !== 'unprotected-note' });
  return s.notes.at(-1);
}
export function apply(store, act, fault = null) {
  const s = copy(store), ever = copy(oracle.get(store));
  oracle.set(s, ever);
  flow.set(s, copy(flow.get(store) ?? []));
  if (undecidedActs[act.type]) unresolved(undecidedActs[act.type]);
  s.clock = act.at ?? s.clock;
  let result = null;
  switch (act.type) {
    // The command gives the same refusal first; append independently enforces it.
    case 'close-kept': {
      admitClose(s, act.entry.record, fault);
      result = 'admitted';
      break;
    }
    case 'append-current-store': result = append(s, act.entry, fault, true); break;
    case 'fulfil': {
      const event = act.flowEvent;
      if (!event?.fulfills?.includes(act.commitment)) throw new Error('fulfilment needs a flow event naming the commitment');
      if (!flow.get(s).some(e => canonical(e) === canonical(event))) flow.get(s).push(copy(event));
      result = s.links.filter(l => l.kind === 'commitment-link' && l.commitment === act.commitment).map(l => l.occurrence);
      break;
    }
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
            original.source.run === recovered.source.run || fault !== 'accept-earlier-recovery' && recovered.observed_at < original.observed_at)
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
      try {
        if (act.producers && !act.producers.includes(act.note.record.source.producer))
          throw new Error('invalid occurrence or producer outside policy');
        result = append(s, act.note, fault, false, 'drain');
      }
      catch (error) { return { store: s, result: { error: error.message } }; }
      if (act.remove) delete s.spool[act.file];
      break;
    }
    case 'compact': compact(s, act, fault); break;
    case 'retire': case 'note': result = retire(s, act, fault); break;
    case 'read': break;
    default: throw new Error(`not modelled: ${act.type}`);
  }
  for (const e of s.records) if (!ever.includes(e.address)) ever.push(e.address);
  if (fault === 'read-reclaimed' && act.type === 'reclaim') s.leakedHistory = ever;
  return { store: s, result };
}
// The original 47 lives predate judge replay and assert only store stock. Keep their
// expanded bytes unchanged; every later life must explicitly state reading or readingNote.
const storeOnlyLives = new Set(lives.slice(0, 47).map(l => l.name));
function probeReferences(s, step, fault, label) {
  if (step.error) return;
  const refuse = act => {
    const before = read(s);
    if (act.type === 'drain') {
      const next = apply(s, act, fault);
      assert.deepEqual(next.result, { error: 'occurrence reference is not retained' }, label);
      assert.deepEqual(read(next.store), { ...before, spool: { ...before.spool, [act.file]: act.note } }, label);
    } else assert.throws(() => apply(s, act, fault), { message: 'occurrence reference is not retained' }, label);
    assert.deepEqual(read(s), before, `${label}: refusal wrote nothing`);
  };
  // link already checked these targets; replay its supplied record through all three
  // append entrances too, so none can bypass admission. External commitments stay legal.
  if (step.act.type === 'link') {
    const original = step.act.entry;
    const wrongKind = s.records.find(e => e.record.kind !== 'occurrence')?.address;
    for (const id of ['address:unheld', ...(wrongKind ? [wrongKind] : [])]) {
      const entries = [
        { ...copy(original), record: { ...copy(original.record), occurrence: id } },
        { ...copy(original), record: { kind: 'interpretation',
          occurrences: [original.record.occurrence, id], author: 'fixture-author',
          summary: 'Reference admission probe', objective: null, at: s.clock } },
      ];
      if (original.record.relation === 'experienced-recovery')
        entries.push({ ...copy(original), record: { ...copy(original.record), evidence: id } });
      for (const entry of entries) for (const type of ['append', 'append-current-store', 'drain'])
        refuse(type === 'drain' ? { type, file: 'reference-probe', note: entry } : { type, entry });
    }
  }
  if (step.act.type === 'compact') {
    // Only probe a compaction that actually reaches admission, not a held-unit no-op.
    const next = apply(s, step.act).store;
    if (next.interpretations.length === s.interpretations.length) return;
    for (const field of ['interpretation', 'releaseLink']) {
      const act = copy(step.act), entry = act[field];
      if (!entry?.record) continue; // legacy projections have no occurrence address
      if (field === 'interpretation') entry.record.occurrences = ['address:unheld'];
      else entry.record.occurrence = 'address:unheld';
      refuse(act);
    }
  }
}
function replay(life, fault = null) {
  let s = start(), judge = judgeStart(), judgeUnsupported = false;
  for (const [i, step] of life.steps.entries()) {
    const label = `${life.name} step ${i + 1}`, before = read(s);
    judgeUnsupported ||= step.act.type === 'close-kept' || step.act.type === 'fulfil' ||
      step.act.entry?.record.objective === 'close';
    // No reading is an explicit form, never permission to omit an expectation silently.
    if (!storeOnlyLives.has(life.name) || judgeUnsupported)
      assert.ok('reading' in step || typeof step.readingNote === 'string' && step.readingNote.trim().length > 0,
      `${label}: state a reading or why the judge cannot read this step`);
    if (judgeUnsupported) {
      assert.ok(!('reading' in step), `${label}: the judge does not know closing or fulfilment`);
      assert.match(step.readingNote, /judge does not yet know/, label);
    }
    for (const event of step.judgeEvents ?? []) judge = judgeApply(judge, event);
    if ('reading' in step) assert.equal(judgeRead(judgeFacts(judge)), step.reading, `${label}: unchanged judge`);
    if (!fault || fault.startsWith('unheld-')) probeReferences(s, step, fault, label);
    let next;
    if (step.error) {
      assert.throws(() => apply(s, step.act, fault), { message: step.error }, label);
      next = { store: s, result: null };
    } else next = apply(s, step.act, fault);
    assert.deepEqual(read(s), before, `${label}: input mutated`);
    s = next.store;
    assert.deepEqual(read(s), step.holds, label);
    // The batch rule sets the source of every aggregate a compaction writes.
    if (!fault && step.act.type === 'compact' && step.holds.aggregates.length > before.aggregates.length) {
      const section = text(SPEC).split('\n## 7. ')[1].split('\n## 7a. ')[0];
      const row = section.split('\n').find(line => line.startsWith('| `source.item` |'));
      assert.ok(row && step.cite.some(c => c.path === SPEC && c.section === '7' && c.quote === row),
        `${label}: a compaction that writes an aggregate cites the whole source.item row`);
    }
    if ('result' in step) assert.deepEqual(next.result, step.result, `${label}: result`);
    if (step.oracle) assert.deepEqual(oracle.get(s), step.oracle.everHeld, `${label}: oracle`);
  }
  return s;
}
for (const life of lives) test(`store life: ${life.name}`, () => replay(life));
// A cite is pinned by its quoted words, not by its line: a line that only moved is not a change
// of behaviour, and a quote that is gone is one somebody must look at. Line numbers are derived from the current source.
const text = path => readFileSync(resolve(root, path), 'utf8');
const SPEC = 'genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md';
test('every cite quotes words its source still holds, and every row of the decay table is cited', () => {
  const quoted = [], tableQuotes = [];
  const verifyQuote = c => {
    assert.ok(c.quote.length > 0);
    const source = text(c.path);
    // Where the words are found now, as line numbers, so a quote that has gained a second
    // occurrence names both places and one that is gone says so.
    const found = [];
    for (let at = source.indexOf(c.quote); at >= 0; at = source.indexOf(c.quote, at + 1))
      found.push(source.slice(0, at).split('\n').length);
    assert.equal(found.length, 1, found.length
      ? `${c.path}: quote occurs ${found.length} times, at lines ${found.join(' and ')}: ${c.quote}`
      : `${c.path}: quote is gone: ${c.quote}`);
  };
  for (const life of lives) for (const step of life.steps) {
    assert.ok(['code', 'spec', 'designer'].includes(step.by));
    if (step.act.type === 'append-current-store') assert.equal(step.by, 'code');
    if (step.act.type === 'append' && step.act.entry?.record.objective === 'close') {
      assert.equal(step.by, 'designer', 'closing admission is not implemented by the real store');
      assert.equal(step.amends, 'closure-admission');
    }
    if (step.by === 'designer') {
      assert.ok(step.amends, 'designer step needs amends');
      if (typeof step.amends === 'string') {
        assert.ok(undecided.some(u => u.id === step.amends && u.position), `${life.name}: positioned question`);
        for (const id of step.positions ?? []) assert.ok(undecided.some(u => u.id === id && u.position), id);
      } else {
      assert.equal(step.amends.path, SPEC);
      verifyQuote(step.amends);
      assert.ok(step.cite.some(c => c.path === SPEC && c.quote === step.amends.quote));
      const rule = Object.values(RULES).find(r => r.amends === step.amends.quote);
      assert.ok(rule, `${life.name}: a designer step amends the words of a declared rule`);
      assert.ok(life.about.includes(rule.says),
        `${life.name}: its about states the rule its designer step rests on`);
      }
    }
    // A step rests on an unruled rule when it cites that rule's words (and, where the entry names
    // one, is that kind of act: a table row can hold another act's cell as well).
    const cites = quote => step.cite.some(c => c.path === SPEC && c.quote === quote);
    const unruled = UNRULED.some(r => (!r.onlyAct || step.act.type === r.onlyAct) && cites(r.quote));
    assert.equal(step.decidedBy, unruled ? DECIDED_BY : undefined,
      `${life.name}: a step that rests on a rule the steward has not ruled on says so, and no other step does`);
    if (unruled) assert.equal(step.by, 'spec');
    for (const c of step.cite) {
      verifyQuote(c);
      if (c.table === 'decay-fields') tableQuotes.push(c.quote);
      assert.ok(c.path === SPEC || /^elohim\/.*\.rs$/.test(c.path));
      if (c.path === SPEC) { assert.ok(c.section); quoted.push(c.quote); }
    }
  }
  for (const c of linkCode) {
    verifyQuote(c);
    assert.equal(text(c.path).slice(0, text(c.path).indexOf(c.quote)).split('\n').length, c.line);
  }
  for (const c of cases) if (c.spec) verifyQuote(c.spec);
  for (const u of undecided) for (const c of u.cite ?? []) verifyQuote(c);
  // The table of section 7 that says what compaction and retirement write, one row for each field.
  const spec = text(SPEC), section = spec.slice(spec.indexOf('\n## 7. '), spec.indexOf('\n## 7a. '));
  const lines = section.split('\n'), head = lines.findIndex(l => l.startsWith('| Field |'));
  assert.ok(head >= 0, 'the field table of section 7 is gone');
  const rows = [];
  for (const l of lines.slice(head + 2)) { if (!l.startsWith('|')) break; rows.push(l); }
  assert.equal(rows.length, 12, 'rows of the field table of section 7');
  // A substring (even '|') cannot pass as a table citation. Stage-table rows are
  // separate citations; every field-table citation must equal a complete field row.
  const stageRows = lines.slice(0, head).filter(l => l.startsWith('|'));
  for (const q of quoted.filter(q => q.startsWith('|')))
    assert.ok(rows.includes(q) || stageRows.includes(q), `not a whole decay-table row: ${q}`);
  for (const q of tableQuotes) assert.ok(rows.includes(q), `not a whole field-table row: ${q}`);
  for (const row of rows) assert.ok(quoted.includes(row.trim()), `no life cites the table row: ${row.slice(0, 60)}`);
});
test('case accounting is total, exclusive, bidirectional, and has no orphan', () => {
  const ids = [...Array.from({ length: 18 }, (_, i) => `C${i + 1}`), 'N1', 'N2', 'N4', 'N5', 'N7', 'N8', 'N10',
    ...Array.from({ length: 15 }, (_, i) => `H${i + 1}`), 'X'];
  assert.deepEqual(cases.map(c => c.id).sort(), ids.sort());
  for (const c of cases) {
    assert.ok(c.outside ? !c.lives && !c.undecided : c.lives || c.undecided, c.id);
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
    assert.ok(['steward', 'designer, with a recommendation to the steward', 'designer, in lives'].includes(u.whoDecides)); assert.ok(u.note); assert.ok(u.options.length >= 2 && u.options.every(o => o.holds));
    assert.ok(cases.some(c => c.undecided?.includes(u.id)), u.id);
  }
  // A question the steward has answered carries his pick as he made it. An answer is not a life:
  // the act still stops at the question until lives script it, so "answered" and "designed" stay
  // apart. And an answer is not always a ruling: a pick that names no option leaves the question
  // open by his word, which is why the key says `answer`.
  const delegation = 'not my call, dispatch agents to weigh pros/cons whatever you need to take a working position, and get it done';
  for (const u of undecided) {
    assert.ok(!('answer' in u && 'position' in u), u.id);
    if (u.position) {
      for (const key of ['for', 'against', 'why'])
        assert.ok(typeof u.position.weighed?.[key] === 'string' && u.position.weighed[key].trim(), `${u.id}: weighed.${key}`);
      assert.equal(u.position.by, 'designer', u.id);
      assert.equal(u.position.on, '2026-11-29', u.id);
      assert.equal(u.position.delegated, delegation, u.id);
      assert.ok(u.options.some(o => o.name === u.position.option), u.id);
    }
  }
  assert.ok(!undecided.find(u => u.id === 'condition-instance').position);
  assert.ok(!undecided.find(u => u.id === 'condition-instance').answer);
  // linked-neighbor retains the steward's explicit open pick, never a designer position.
  assert.ok(!undecided.find(u => u.id === 'linked-neighbor').position);
  const answered = undecided.filter(u => u.answer);
  assert.ok(undecided.every(u => !('ruling' in u)));
  assert.deepEqual(answered.map(u => u.id).sort(), ['fulfilled-link', 'kept-closure', 'linked-neighbor', 'tied-hold-release']);
  for (const u of answered) {
    assert.equal(u.whoDecides, 'steward', u.id); assert.equal(u.answer.by, 'steward', u.id);
    assert.match(u.answer.on, /^\d{4}-\d{2}-\d{2}$/);
    assert.ok(u.answer.offered.length >= 2 && u.answer.offered.includes(u.answer.pick), u.id);
    assert.ok(u.answer.option === null || u.options.some(o => o.name === u.answer.option), u.id);
  }
  assert.deepEqual(answered.filter(u => u.answer.option === null).map(u => u.id), ['linked-neighbor']);
});
test('unresolved acts stop at registered questions', () => {
  for (const [type, id] of Object.entries(undecidedActs)) {
    assert.ok(undecided.some(u => u.id === id));
    assert.throws(() => apply(start(), { type }), { message: `undecided: ${id}` });
  }
  // Also exercise context-dependent guards, not just explicit question acts.
  const s = replay(lives.find(l => l.name === 'release-compaction'));
  const missing = replay(lives.find(l => l.name === 'compaction-identity-not-in-projection'));
  assert.throws(() => apply(missing, { type: 'compact', claim: 'claim', cure: { kind: 'release', name: 'brit:2', sentence: missing.interpretations[0].summary } }), /undecided: compaction-evidence-identity/);
  assert.throws(() => apply(start(), { type: 'compact', cure: { kind: 'condition' } }), /undecided: condition-instance/);
  assert.throws(() => apply(s, { type: 'retire', claim: 'claim' }), /undecided: read-back/);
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
  ['unheld-compact-interpretation', 'fulfilled-tied-with-captured-neighbor', 'an interpretation naming an unheld address is accepted at compaction'],
  ['unheld-compact-release', 'release-compaction', 'a release link naming an unheld occurrence is accepted at compaction'],
  ['unheld-append', 'commitment-group', 'a record naming an unheld occurrence is accepted at append'],
  ['unheld-append-current-store', 'commitment-group', 'a record naming an unheld occurrence is accepted at append-current-store'],
  ['unheld-drain', 'commitment-group', 'a record naming an unheld occurrence is accepted at drain'],
  ['close-non-author', 'other-person-cannot-close'],
  ['reclaim-fulfilled-young', 'fulfil-young-then-old'],
  ['ignore-other-flow', 'fulfilled-other-flow-reference'],
  ['close-resolves-retention', 'kept-only-author-closes'],
  ['compact-released', 'released-record-is-not-compacted'],
  ['close-anonymous', 'anonymous-kept'],
  ['close-captured', 'captured-participant-cannot-close'],
  ['compact-linked-record', 'legacy-captured-close-tie-stays'],
  ['rewrite-aggregate-cure', 'move-with-new-batch'], ['successor-aggregate-copy', 'move-with-new-batch'],
  ['omit-batch', 'late-batch-appends'], ['merge-batches', 'late-batch-appends'],
  ['duplicate-retry', 'held-retry'], ['accept-conflict', 'conflicting-evidence'],
  ['remove-protected', 'protected-record'], ['read-reclaimed', 'forgotten-address'],
  ['one-aggregate', 'release-compaction'], ['remove-before-append', 'spool-refusal'],
  ['early-reclaim', 'age-and-order'], ['newest-first', 'age-and-order'],
  ['unbounded-receipts', 'forgotten-address'], ['retain-covered', 'release-compaction'],
  ['omit-release-link', 'release-compaction'], ['unprotected-note', 'archival-note'],
  ['compact-pass', 'captured-pass-stays'], ['wrong-sessions', 'two-session-count'],
  ['compact-commitment', 'commitment-holds-compaction'], ['omit-recovery', 'natural-retirement'],
  ['duplicate-link', 'link-exact-retry'], ['routine-human', 'routine-human-stays'],
  ['routine-message', 'routine-message-stays'], ['resolved-some', 'every-occurrence-recovered'],
  ['ignore-flow', 'flow-reference-holds'], ['ignore-incoming', 'incoming-reference-holds'],
  ['ignore-unknown', 'unknown-reference-holds'], ['ignore-future', 'future-reference-time-holds'],
  ['ignore-reserve', 'byte-reserve'], ['ignore-commitment', 'resolved-commitment-holds'],
  ['accept-earlier-recovery', 'earlier-recovery-refused'], ['newest-includes-routine', 'routine-link-not-newest'],
];
for (const [fault, name, description] of faults) test(`fault killed: ${fault} by ${name}`, t => {
  // Reference-breaking mutations can now be killed by the store refusal before the
  // expected-stock assertion. Other errors must not masquerade as a killed fault.
  assert.throws(() => replay(lives.find(l => l.name === name), fault),
    error => error instanceof assert.AssertionError || error.message === 'occurrence reference is not retained');
  if (fault === 'omit-batch') {
    // Also retain the original second-batch collision proof. Use the model's legacy
    // projections here: the supplied complete entries name the correct batch and
    // now (properly) refuse the first faulty aggregate before a second can arrive.
    const steps = copy(lives.find(l => l.name === name).steps);
    for (const step of steps) if (step.act.type === 'compact') {
      delete step.act.interpretation;
      delete step.act.releaseLink;
    }
    let s = start();
    for (const step of steps.slice(0, -1)) s = apply(s, step.act, fault).store;
    const before = read(s);
    assert.throws(() => apply(s, steps.at(-1).act, fault),
      { message: 'source identity already retained with different evidence' });
    assert.deepEqual(read(s), before);
  }
  if (description) t.diagnostic(description);
});

test('a judge step must state a reading or explain its absence', () => {
  const life = copy(lives.find(l => l.name === 'kept-only-author-closes'));
  delete life.steps[0].reading;
  assert.throws(() => replay(life), /state a reading or why/);
  life.steps[0].reading = 'open';
  life.steps[1].reading = 'open';
  assert.throws(() => replay(life), /judge does not know/);
  delete life.steps[1].reading;
  life.steps[1].readingNote = ' ';
  assert.throws(() => replay(life), /state a reading or why/);
});

test('designer step count', t => {
  t.diagnostic(`lives: ${lives.length}; steps: ${lives.flatMap(l => l.steps).length}; explicit readingNote without reading: ${lives.flatMap(l => l.steps).filter(s => !('reading' in s) && s.readingNote).length}`);
  for (const { quote } of UNRULED) assert.equal(text(SPEC).split(quote).length, 2, 'an unruled rule quotes words the design holds once');
  t.diagnostic(`steps resting on a rule the steward has not ruled on: ${lives.flatMap(l => l.steps).filter(s => s.decidedBy).length}`);
  t.diagnostic(`designer steps: ${lives.flatMap(l => l.steps).filter(s => s.by === 'designer').length}`);
});

// Generated bridge, not a second oracle: outcomes come from replaying the pinned lives.
// Anchor each single-clock life to one native now and express record times as day offsets, preserving future times.
// Exclude differing reclaim clocks and steps within one day of an outcome-sensitive age boundary because the native clock cannot be injected or stopped.
const fixturePath = 'elohim/eprfs/epr-cli/tests/fixtures/feedback-store-lives.json';
export function projectStoreLives() {
  const fixture = {
    generatedBy: 'feedback-store-model.test.mjs; WRITE_FEEDBACK_STORE_FIXTURE=1',
    policy: { id: 'fixture@1', authority: 'operator-test', participant: null,
      producers: ['brit', 'human', 'epr'], automaticCapture: true, deliberateEvidence: true,
      response: 'report', sharing: 'separately-authorized' },
    capacity: { id: 'fixture', version: 1, established_by: 'operator-test', binding: 'binding-local',
      permits: ['reclaim-eligible-feedback'], 'parameter-bounds': { routineDays: { min: 7 },
        resolvedDays: { min: 30 }, controlBytes: { min: 65536 }, recentReceipts: { min: 1, max: 32 } },
      why: 'Integration fixture with ample admission capacity and zero reclaim target',
      scope: { path: '.eprfs/status/feedback' },
      measure: { totalBytes: 3000000, activeBytes: 1000000, replacementBytes: 1000000,
        controlBytes: 1000000, recordBytes: 65536, triggerPercent: 100, resetPercent: 0,
        routineDays: 7, resolvedDays: 30, recentReceipts: 1, dwellSeconds: 0 },
      'permitted-local-parameters': ['routineDays', 'resolvedDays', 'recentReceipts'] },
    driven: [], partlyDriven: [], notDriven: [],
  };
  for (const life of lives) {
    let s = start(), stop;
    const clocks = [...new Set(life.steps.filter(s => s.act.type === 'reclaim').map(s => s.act.at))];
    if (clocks.length > 1) {
      fixture.notDriven.push({ name: life.name, drivenSteps: 0,
        notDriven: { step: 1, reason: `Different reclaim clocks (${clocks.join(', ')}); the real clock cannot move between them.` } });
      continue;
    }
    const reclaimDay = clocks[0] ?? 0;
    const ordinals = new Map(), steps = [];
    const ref = value => ordinals.has(value) ? { ordinal: ordinals.get(value) } : { external: value };
    const record = r => {
      const out = copy(r);
      if ('observed_at' in out) { out.observedAt = out.observed_at; delete out.observed_at; }
      if ('duration_ms' in out) { out.durationMs = out.duration_ms; delete out.duration_ms; }
      for (const key of ['occurrence', 'evidence', 'commitment']) if (key in out) out[key] = ref(out[key]);
      if (out.occurrences) out.occurrences = out.occurrences.map(ref);
      out.kind = { 'evidence-link': 'evidenceLink', 'commitment-link': 'commitmentLink' }[out.kind] ?? out.kind;
      return out;
    };
    for (const [i, step] of life.steps.entries()) {
      const a = step.act, e = a.entry, r = e?.record;
      let reason;
      if (step.by !== 'code') reason = `The first ${step.by} step is outside the code-fixed prefix.`;
      else if (a.type === 'drain') reason = 'The model supplies an admitted record and a removal switch, but native drain parses a 64-hex session note and owns file removal.';
      else if (e?.automatic && r.message != null) reason = 'Native append refuses automatic narrative capture before the admitted-record model runs.';
      else if (e) {
        const actualRefs = ['occurrence', 'evidence', 'commitment'].filter(k => k in r).map(k => r[k]);
        actualRefs.push(...(r.occurrences ?? []));
        if (canonical([...new Set(actualRefs)].sort()) !== canonical([...new Set(e.refs ?? [])].sort()))
          reason = 'Explicit model refs differ from the addresses present in the serialized native record.';
      }
      if (!reason && a.type === 'reclaim') {
        if (a.target !== 0 || a.reservedBytes || a.incoming?.length)
          reason = 'Fixture byte targets or append-only incoming/reserve inputs cannot drive explicit native reclaim.';
        else if (a.flowRefs?.length)
          reason = 'Model flowRefs are bare addresses rather than authenticated native flow records.';
        else {
          const selection = at => {
            const probe = copy(s); flow.set(probe, copy(flow.get(s) ?? [])); probe.clock = at;
            reclaim(probe, { ...a, at });
            return canonical(probe.records.map(e => e.address));
          };
          const boundaries = [['routine', a.routineDays], ['resolved', a.resolvedDays]]
            .filter(([, days]) => s.records.some(e => {
              const time = e.record.observed_at ?? e.record.at;
              return time != null && Math.abs(a.at - time - days) <= 1;
            }));
          if (boundaries.length && [-1.000001, 1.000001].some(delta => selection(a.at + delta) !== selection(a.at)))
            reason = `Within one day of an outcome-sensitive ${boundaries.map(([kind, days]) => `${kind} ${days}-day`).join(' or ')} age boundary; reclaim day ${a.at}.`;
        }
      }
      if (reason) { stop = { step: i + 1, reason }; break; }
      assert.ok(['append', 'append-current-store', 'link', 'reclaim', 'read'].includes(a.type), `${life.name}: unsupported projection act`);
      const before = s.records.map(e => e.address);
      let result;
      if (step.error) assert.throws(() => apply(s, a), { message: step.error });
      else { const next = apply(s, a); s = next.store; result = next.result; }
      assert.deepEqual(read(s), step.holds, `${life.name} step ${i + 1}: projected oracle`);
      let returned = null;
      if (e && !step.error) {
        const isNew = !before.includes(result);
        if (!ordinals.has(result)) ordinals.set(result, ordinals.size + 1);
        returned = { ordinal: ordinals.get(result), new: isNew };
      }
      const act = e ? { type: a.type === 'append-current-store' ? 'append' : a.type, entry: { policy: { ...copy(fixture.policy), id: e.policy },
        record: record(r), automatic: e.automatic, protected: !!e.protected } }
        : a.type === 'reclaim' ? copy(a) : { type: a.type };
      const ordinal = address => { assert.ok(ordinals.has(address), life.name); return ordinals.get(address); };
      steps.push({ step: i + 1, act, expected: { returned,
        refusal: step.error ? `invalid feedback: ${step.error}` : null,
        held: s.records.map(e => ordinal(e.address)), links: s.links.length, receipts: s.receipts.length,
        ...(a.type === 'reclaim' ? { selected: before.filter(id => !s.records.some(e => e.address === id)).map(ordinal) } : {}) } });
    }
    const row = { name: life.name, reclaimDay, drivenSteps: steps.length, steps };
    if (!stop) fixture.driven.push(row);
    else if (steps.some(s => s.act.type !== 'append' || s.expected.refusal || s.expected.returned?.new === false)) fixture.partlyDriven.push({ ...row, notDriven: stop });
    else fixture.notDriven.push({ name: life.name, drivenSteps: 0, notDriven: { ...stop, reason: `${stop.reason} Omitted prefix contains only plain first-time appends (or is empty).` } });
  }
  const accounted = [...fixture.driven, ...fixture.partlyDriven, ...fixture.notDriven].map(l => l.name);
  assert.equal(new Set(accounted).size, lives.length, 'each life appears exactly once');
  assert.deepEqual(accounted.sort(), lives.map(l => l.name).sort(), 'coverage is total');
  assert.ok(!JSON.stringify(fixture).includes('address:'), 'no symbolic addresses escape the projection');
  return fixture;
}
test('native store fixture equals the code-fixed projection and accounts for every life', () => {
  const expected = `${JSON.stringify(projectStoreLives(), null, 2)}\n`;
  const path = resolve(root, fixturePath);
  // A run that writes the fixture is never a passing run, so a setting left on cannot turn this
  // check into a repair.
  if (process.env.WRITE_FEEDBACK_STORE_FIXTURE === '1') {
    writeFileSync(path, expected);
    assert.fail('the fixture was written; run again without WRITE_FEEDBACK_STORE_FIXTURE to check it');
  }
  let committed;
  try { committed = readFileSync(path, 'utf8'); }
  catch (error) { if (error.code !== 'ENOENT') throw error; }
  assert.equal(committed, expected,
    'the Rust fixture is not the projection of the lives: regenerate with WRITE_FEEDBACK_STORE_FIXTURE=1 node --test --test-isolation=none genesis/orchestrator/feedback-store-model.test.mjs');
});

test('lives.json is in its one short form', () => {
  const path = resolve(root, directory, 'lives.json');
  assert.equal(readFileSync(path, 'utf8'), write(lives),
    'lives.json is not in its short form: run `node genesis/orchestrator/feedback-store-lives-form.mjs write`');
});

// A bounded prose lint, not an English parser: only an explicit record noun or
// "K and its closing Interpretation" declares a record label here. Bare capitals
// are ambiguous (move-with-new-batch calls cures A and B), so do not police those.
function checkRecordLabels(life) {
  const labels = new Set(life.steps.flatMap(s => [s.act.entry, s.act.note])
    .filter(e => e?.record.kind === 'occurrence').map(e => e.record.source.run));
  for (const [i, step] of [{ about: life.about }, ...life.steps].entries())
    for (const prose of [step.about, step.readingNote].filter(Boolean))
      for (const match of prose.matchAll(/\b(?:record|report|authored|captured|tied) ([A-Z])\b|\b([A-Z]) and its closing Interpretation\b/g)) {
        const label = match[1] ?? match[2];
        assert.ok(labels.has(label), `${life.name} step ${i}: record label ${label} has no source.run`);
      }
}
test('explicit prose record labels name a run in their own life', () => {
  for (const life of lives) checkRecordLabels(life);
  const copied = copy(lives.find(l => l.name === 'fulfilled-tied-with-captured-neighbor'));
  copied.steps[4].readingNote = 'Store compacts only C; K and its closing Interpretation remain.';
  assert.throws(() => checkRecordLabels(copied), /record label K has no source.run/);
});
test('reads recheck interpretation and release-link occurrence targets', () => {
  const held = replay(lives.find(l => l.name === 'release-compaction'));
  for (const field of ['interpretations', 'releaseLinks']) {
    const corrupt = copy(held);
    const r = corrupt[field][0].record;
    if (field === 'interpretations') r.occurrences.push('address:unheld');
    else r.occurrence = 'address:unheld';
    assert.throws(() => read(corrupt), { message: 'occurrence reference is not retained' });
  }
});
