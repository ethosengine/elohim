import assert from 'node:assert/strict';
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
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
// byte budgets for serialized lines, not JS object sizes; native measurement is required.
// Days abbreviate RFC3339 UTC days.
// Lives normally start in a migrated, sufficiently sized store; admission probes also
// exercise explicit legacy bounds and the initialized-format flag.
// It does not emulate locking, disk failures or the native CID codec.
// Rust scans the whole serialized record (detail included) for content-address-shaped values;
// this model takes explicit refs. Rust compares address bytes; symbolic addresses here use
// plain JS code-unit order, not localeCompare. Rust fails reclaim if the flow log cannot be
// read (generation.rs:232-236); this model assumes readable flowRefs. Capacity lives model
// append-triggered reclaim. Drain shares append admission; raw spool parsing remains outside.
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
// Reclaim projects aggregates and their evidence into the same dependency graph,
// using fixture-supplied line-byte measurements, and removes a selected group whole.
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
// Designer decision: old lives default to the prospective FC-12 selection they already run.
// Capacity lives explicitly choose current-code: every commitment protects; no fulfilment read.
// Selection also protects unknown references: retention.rs:81-82 marks a reference absent
// from both retained entries and flow_refs; :100-104 protects its entire dependency group.
// unknown-reference-holds exercises this, killed by removing protection with ignore-unknown.
const selectionModes = new WeakMap();
export function start(life = {}) {
  const s = { records: [], links: [], receipts: [], spool: {}, clock: 0,
    aggregates: [], interpretations: [], releaseLinks: [], notes: [] };
  selectionModes.set(s, life.selectionMode ?? 'prospective-fulfilled');
  if (life.capacity) {
    assert.equal(life.selectionMode, 'current-code');
    s.capacity = { policy: copy(life.capacity), checkpoint: null, observations: 0 };
    checkpoint(s, false);
  }
  oracle.set(s, []);
  flow.set(s, []);
  return s;
}
export function read(s, fault = null) {
  if (fault === 'read-validation') return { ...copy(s), addresses: s.records.map(e => e.address), count: s.records.length };
  const prefix = { ...s, records: [], links: [] };
  for (const e of s.records) {
    validateLinks(prefix, e.record, fault);
    prefix.records.push(e);
  }
  for (const e of [...s.aggregates, ...s.notes, ...s.interpretations, ...s.releaseLinks, ...s.links])
    validateLinks(s, e.record ?? (e.source ? { kind: 'occurrence', ...e } : e), fault);
  const { capacity: _capacity, ...stock } = copy(s);
  return { ...stock, addresses: s.records.map(e => e.address), count: s.records.length };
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
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: 'self.append_protected(record, deliberate, false)' },
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: 'for cid in occurrences {\n                occurrence(entries, cid)?;\n            }' },
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: '            occurrence(entries, target)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: 'let original = occurrence(entries, target)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: 'let recovered = occurrence(entries, evidence)?;' },
  { path: 'elohim/epr-rea/src/feedback_store.rs',
    quote: 'validate_links(&entries, &entry.record)?;\n        entries.push(entry);' },
];
// Numeric days stand for already parsed RFC3339 UTC dates. The spelling/parser rule
// cannot be proved by this model; malformed day values are refused, not parsed as dates.
const validationRules = [
  ['observation-time', 'if chrono::DateTime::parse_from_rfc3339(&o.observed_at).is_err() {'],
  ['interpretation-fields', 'if occurrences.is_empty() || author.is_empty() || summary.is_empty() {'],
  ['occurrence-target', '.ok_or_else(|| FabricError::InvalidFeedback("occurrence reference is not retained".into()))'],
  ['commitment-conflict', 'if entries.iter().any(|e| matches!(&e.record, Feedback::CommitmentLink { occurrence, commitment: c } if occurrence == target && c != commitment)) {'],
  ['observer', 'if observer.is_empty() {'],
  ['routine-success', 'if *relation == Relation::RoutineSuccess\n                && (*evidence != *target\n                    || *outcome != Outcome::Passed\n                    || original.outcome != Outcome::Passed\n                    || original.source.producer == "human"\n                    || original.message.is_some())'],
  ['recovery-outcome', 'if *outcome != Outcome::Passed\n                    || recovered.outcome != Outcome::Passed'],
  ['recovery-participant', '|| original.participant.as_deref() != Some(observer)\n                    || recovered.participant.as_deref() != Some(observer)'],
  ['recovery-subject', '|| recovered.subject != original.subject'],
  ['recovery-producer', '|| recovered.source.producer != original.source.producer'],
  ['recovery-run', '|| recovered.source.run == original.source.run'],
  ['accept-earlier-recovery', '|| chrono::DateTime::parse_from_rfc3339(&recovered.observed_at).ok()\n                        < chrono::DateTime::parse_from_rfc3339(&original.observed_at).ok()'],
].map(([fault, quote]) => ({ fault, by: 'code', cite: { path: 'elohim/epr-rea/src/feedback_store.rs', quote } }));
// Policy ids in lives stand for this admitted fixture policy. Acts may override admission
// inputs without changing the retained policy id/address. automatic:null is legacy provenance,
// not a request for automatic authorship; only true requests non-deliberate append.
const admissionPolicy = { producers: ['brit', 'human', 'epr'], deliberateEvidence: true,
  automaticCapture: true, capacity: true, migrated: true, recordBytes: Infinity, maxBytes: Infinity };
const admissionRules = [
  ['policy-deliberate', 'return invalid("policy refuses deliberate evidence");'],
  ['policy-automatic', 'return invalid("policy refuses automatic capture");'],
  ['admission-producer', 'if !self.policy.producers.contains(&o.source.producer)'],
  ['admission-count', '|| o.count == 0'],
  ['admission-run', '|| o.source.run.is_empty()'],
  ['admission-item', '|| o.source.item.is_empty()'],
  ['admission-subject', '|| o.subject.is_empty()'],
  ['admission-observed', '|| o.observed_at.is_empty()'],
  ['automatic-narrative', 'return invalid("automatic narrative capture refused");'],
  ['deliberate-links', 'return invalid("interpretation and linking require deliberate authorship");'],
  ['protected-migration', 'return invalid("protected capture needs capacity format migration");'],
  ['legacy-record-limit', 'return invalid("feedback record retention limit");'],
  ['legacy-migrated', 'return invalid("unsupported feedback format: legacy writer refuses migrated store");'],
  ['legacy-store-limit', 'return invalid("feedback store retention limit; retained evidence preserved");'],
].map(([fault, quote]) => ({ fault, by: 'code', cite: { path: 'elohim/epr-rea/src/feedback_store.rs', quote } }));
const retryRule = { fault: 'retry-protection', by: 'code', cite: {
  path: 'elohim/epr-rea/src/feedback_store/generation.rs',
  quote: 'return invalid("retry cannot change retained protection; author a protection evidence link");' } };
const capacityFormatRule = { fault: 'capacity-format', by: 'code', cite: {
  path: 'elohim/epr-rea/src/feedback_store/generation.rs',
  quote: '"feedback capacity format requires explicit migrate --legacy-writers-quiesced",' } };
function admit(input, policy, fault) {
  const require = (rule, valid, message) => {
    if (fault !== rule && !valid) throw new Error(message);
  };
  const automatic = input.automatic === true, r = input.record;
  require('policy-deliberate', automatic || policy.deliberateEvidence, 'policy refuses deliberate evidence');
  require('policy-automatic', !automatic || policy.automaticCapture, 'policy refuses automatic capture');
  if (r.kind === 'occurrence') {
    const message = 'invalid occurrence or producer outside policy';
    require('admission-producer', policy.producers.includes(r.source.producer), message);
    require('admission-count', r.count !== 0, message);
    require('admission-run', r.source.run !== '', message);
    require('admission-item', r.source.item !== '', message);
    require('admission-subject', r.subject !== '', message);
    require('admission-observed', r.observed_at !== '', message);
    require('automatic-narrative', !automatic || r.message == null, 'automatic narrative capture refused');
  } else require('deliberate-links', !automatic, 'interpretation and linking require deliberate authorship');
  require('protected-migration', policy.capacity || !input.protected, 'protected capture needs capacity format migration');
  require('legacy-record-limit', policy.capacity || input.bytes <= policy.recordBytes, 'feedback record retention limit');
  require('legacy-migrated', policy.capacity || !policy.migrated, 'unsupported feedback format: legacy writer refuses migrated store');
}
function validateLinks(s, r, fault) {
  const require = (rule, valid, message) => {
    if (fault !== rule && !valid) throw new Error(message);
  };
  const occurrence = id => {
    const found = s.records.find(e => e.address === id && e.record.kind === 'occurrence')?.record ??
      [...s.aggregates, ...s.notes].find(e => address(e) === id);
    require('occurrence-target', !!found, 'occurrence reference is not retained');
    return found;
  };
  if (r.kind === 'occurrence') require('observation-time', Number.isFinite(r.observed_at),
    'occurrence needs an RFC3339 observation time');
  if (r.kind === 'interpretation') {
    require('interpretation-fields', r.occurrences.length && r.author.length && r.summary.length,
      'interpretation needs evidence, author and summary');
    for (const id of r.occurrences) occurrence(id);
  }
  if (r.kind === 'commitment-link') {
    occurrence(r.occurrence);
    require('commitment-conflict', ![...s.records.map(e => e.record), ...s.links].some(e =>
      e.kind === 'commitment-link' && e.occurrence === r.occurrence && e.commitment !== r.commitment),
    'occurrence already linked to repair; inspect existing commitment');
  }
  if (r.kind !== 'evidence-link') return;
  const original = occurrence(r.occurrence);
  require('observer', r.observer.length, 'evidence link needs observer');
  if (r.relation === 'routine-success') require('routine-success', r.evidence === r.occurrence &&
    r.outcome === 'passed' && original?.outcome === 'passed' && original?.source.producer !== 'human' &&
    original?.message == null,
  'routine-success classification needs a successful non-human command without narrative, self-reference and deliberate observer');
  if (r.relation !== 'experienced-recovery') return;
  const recovered = occurrence(r.evidence);
  const message = 'recovery needs a later successful experience by the original participant on the same subject';
  require('recovery-outcome', r.outcome === 'passed' && recovered?.outcome === 'passed', message);
  require('recovery-participant', original?.participant === r.observer && recovered?.participant === r.observer, message);
  require('recovery-subject', recovered?.subject === original?.subject, message);
  require('recovery-producer', recovered?.source.producer === original?.source.producer, message);
  require('recovery-run', recovered?.source.run !== original?.source.run, message);
  require('accept-earlier-recovery', recovered?.observed_at >= original?.observed_at, message);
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
// Designer decision: completed commands only. Checkpoints and digests are symbolic,
// never transaction phases. Interrupted writes/recovery remain NOT REPRESENTABLE (G7).
// Capacity expectations live beside holds, preserving the existing short form's stock keys.
// bytes is a requested serialized Entry length INCLUDING newline, not JSON.stringify(input).
// rejectedCapture is a decimal string to preserve the full saturating Rust u64 range.
// Native projection must pad detail and reserialize Entry::captured with its resolved policy
// and CID until that length is measured (feedback_capacity.rs exact_fit test). Never scale
// symbolic lengths into a claim of native execution. All new lives are explicitly not driven.
// The later Rust harness must compare held records, rejectedCapture, retained bytes and all
// receipt fields (policyCid, at, beforeBytes, afterBytes, removedRecords, beforeDigest,
// afterDigest), mapping symbolic identities to native CIDs/digests and days to RFC3339.
// It must preserve the per-life capacity on EVERY reconstructed store and compare checkpoint
// version/cid/active/digest/bytes/rejectedCapture/receipts, plus observation transitions.
// Neither latch serialization nor observation/IO failure is simulated here.
function checkpoint(s, advance = true) {
  const old = s.capacity.checkpoint;
  const next = { version: 2, active: advance ? 1 - (old?.active ?? 0) : 0,
    digest: digest(s.records), bytes: bytes(s.records),
    rejectedCapture: old?.rejectedCapture ?? '0', receipts: copy(s.receipts) };
  s.capacity.checkpoint = { ...next, cid: address(next) };
}
class CommittedRefusal extends Error {}
function capacityAppend(s, e, fault) {
  const c = s.capacity.policy, originalRecords = copy(s.records), originalReceipts = copy(s.receipts);
  const refuse = (message, observe) => {
    if (fault === 'rollback-refused-reclaim') { s.records = originalRecords; s.receipts = originalReceipts; }
    const old = BigInt(s.capacity.checkpoint.rejectedCapture);
    const increment = fault === 'rejection-missing' ? 0n : fault === 'rejection-double' ? 2n : 1n;
    const next = old + increment;
    s.capacity.checkpoint.rejectedCapture = String(next > 18446744073709551615n ? 18446744073709551615n : next);
    checkpoint(s);
    if (observe || fault === 'record-observes-capacity') s.capacity.observations++;
    throw new CommittedRefusal(message);
  };
  if (fault !== 'skip-record-limit' && e.bytes - (fault === 'omit-newline' ? 1 : 0) > c.recordBytes)
    refuse('feedback record retention limit; retained evidence preserved', false);
  if (fault !== 'skip-automatic-trigger' &&
      ((fault !== 'ignore-fitting-trigger' && bytes(s.records) >= c.activeBytes * c.triggerPercent / 100) || bytes(s.records) + e.bytes > c.activeBytes)) {
    reclaim(s, { ...c, target: Math.floor(c.activeBytes * c.resetPercent / 100),
      incoming: fault === 'incoming-unprotected' ? [] : e.refs ?? [],
      reservedBytes: fault === 'skip-incoming-reserve' ? 0 : e.bytes }, fault);
    if (fault === 'receipt-lost') s.receipts = originalReceipts;
    if (s.receipts.length && fault?.startsWith('receipt-field-')) {
      const key = fault.slice('receipt-field-'.length);
      s.receipts.at(-1)[key] = typeof s.receipts.at(-1)[key] === 'number' ? -1 : 'incorrect';
    }
  }
  if (bytes(s.records) + e.bytes > c.activeBytes ||
      fault === 'refuse-exact-fit' && bytes(s.records) + e.bytes === c.activeBytes)
    refuse('feedback store retention limit; protected evidence preserved', true);
  s.records.push(e);
  if (fault === 'success-resets-rejections') s.capacity.checkpoint.rejectedCapture = '0';
  checkpoint(s);
  s.capacity.observations++;
}
// No-effect refusals still throw. A capacity refusal returns its committed state and error;
// drain retains its observed spool note for either kind of refusal.
function expectedAct(s, step, fault, label) {
  if (step.error && !step.committedRefusal) {
    assert.throws(() => apply(s, step.act, fault), { message: step.error }, label);
    return { store: s, result: null };
  }
  const next = apply(s, step.act, fault);
  if (step.committedRefusal) assert.deepEqual(next.result, { error: step.error, committed: true }, label);
  return next;
}
function append(s, input, fault, currentStore = false, act = currentStore ? 'append-current-store' : 'append', policy = admissionPolicy) {
  admit(input, policy, fault);
  if (policy.capacity && !policy.migrated && fault !== 'capacity-format')
    throw new Error('feedback capacity format requires explicit migrate --legacy-writers-quiesced');
  // The proposed store admission applies to every append, before retry or mutation.
  // append-current-store is FeedbackStore::append -> append_protected, not raw decode.
  // feedback_store.rs:62 `self.append_protected(record, deliberate, false)`.
  // closing-interpretation-store-carrier and legacy-captured-close-tie-stays use it
  // to expose today's absence of the proposed participant-only close rule.
  if (!currentStore && input.record.kind === 'interpretation' && input.record.objective === 'close')
    admitClose(s, input.record, fault);
  // Preserve legacy model admission probes; capacity lives follow generation::append ordering.
  if (!s.capacity && fault !== `unheld-${act}`) validateLinks(s, input.record, fault);
  const e = copy(input); e.address = identity(e);
  for (const old of s.records) {
    if (old.address === e.address && !['duplicate-retry', 'duplicate-link'].includes(fault)) {
      if (s.capacity && fault === 'held-capacity-check') capacityAppend(s, e, fault);
      return old.address;
    }
    if (old.record.kind === 'occurrence' && e.record.kind === 'occurrence' &&
        canonical(old.record.source) === canonical(e.record.source) && fault !== 'duplicate-retry') {
      const normalized = { ...e.record, observed_at: old.record.observed_at };
      if (canonical(old.record) !== canonical(normalized)) {
        if (fault !== 'accept-conflict') throw new Error('source identity already retained with different evidence');
      } else {
        if (e.protected && !old.protected && fault !== 'retry-protection') throw new Error('retry cannot change retained protection; author a protection evidence link');
        return old.address;
      }
    }
  }
  if (s.capacity && fault !== `unheld-${act}`) validateLinks(s, input.record, fault);
  if (!policy.capacity && fault !== 'legacy-store-limit' && bytes(s.records) + e.bytes > policy.maxBytes)
    throw new Error('feedback store retention limit; retained evidence preserved');
  if (s.capacity) capacityAppend(s, e, fault);
  else s.records.push(e);
  return e.address;
}
const compare = (a, b) => a < b ? -1 : a > b ? 1 : 0;
const batchAddresses = g => {
  const batch = JSON.parse(g.source.item.slice('compacted:address:'.length))[5];
  return batch ? JSON.parse(batch.slice('address:'.length)) : [];
};
function reclaim(s, a, fault) {
  const prospective = (selectionModes.get(s) ?? 'prospective-fulfilled') === 'prospective-fulfilled';
  const isFulfilled = commitment => prospective && fulfilled(s, commitment);
  // Existing lives supply serialized-line measurements. Projection fixtures must too;
  // no JSON character count pretends to be the native serialized size.
  const project = value => {
    const record = value.record ?? (value.source ? { kind: 'occurrence', ...value } : value);
    const id = value.record ? identity(value) : address(value);
    const size = value.bytes ?? a.projectionBytes?.[id];
    assert.ok(Number.isFinite(size), 'reclaim requires a byte measurement for every projection');
    const refs = record.kind === 'interpretation' ? record.occurrences :
      record.kind === 'evidence-link' ? [record.occurrence, record.evidence] : [];
    return { ...value, record, address: id, bytes: size, refs, automatic: false, protected: value.protected ?? false };
  };
  const projections = [...s.aggregates, ...s.notes, ...s.interpretations, ...s.releaseLinks,
    ...s.links.filter(l => !s.records.some(e => e.address === l.address))].map(project);
  const records = [...s.records, ...projections], groups = records.map(e => [e]);
  // References connect undirected dependency groups, as the Rust union-find does.
  for (const e of records) for (const ref of e.refs ?? []) {
    const left = groups.find(g => g.includes(e)), right = groups.find(g => g.some(r => r.address === ref));
    if (right && left !== right) { left.push(...right); groups.splice(groups.indexOf(right), 1); }
  }
  const groupTime = g => Math.max(...g.filter(e => e.record.kind !== 'commitment-link' &&
    (fault === 'newest-includes-routine' || e.record.relation !== 'routine-success'))
    .map(e => e.record.observed_at ?? e.record.at),
    ...g.filter(e => e.record.kind === 'commitment-link').map(e =>
      isFulfilled(e.record.commitment)?.occurredAt ?? -Infinity));
  const flowProtects = id => fault !== 'ignore-other-flow' && (a.flowReferences ?? []).some(r => r.refs.includes(id) &&
    !isFulfilled(r.id) && !r.fulfills?.some(c => isFulfilled(c)));
  const eligible = groups.filter(g => {
    const recovery = new Set(g.filter(e => e.record.relation === 'experienced-recovery')
      .flatMap(e => [e.record.occurrence, e.record.evidence]));
    for (const e of g) if (e.record.kind === 'commitment-link' && isFulfilled(e.record.commitment))
      recovery.add(e.record.occurrence);
    if (fault === 'close-resolves-retention') for (const e of g)
      if (closed(s, e.address)) recovery.add(e.address);
    const classified = new Set(g.filter(e => e.record.relation === 'routine-success').map(e => e.record.occurrence));
    const protectedGroup = g.some(e => (e.protected && fault !== 'remove-protected') ||
      e.record.kind === 'commitment-link' && !isFulfilled(e.record.commitment) && fault !== 'ignore-commitment' || e.record.relation === 'protected' ||
      (fault !== 'ignore-flow' && ((a.flowRefs ?? []).includes(e.address) || flowProtects(e.address))) || (fault !== 'ignore-incoming' && (a.incoming ?? []).includes(e.address)) ||
      fault !== 'ignore-unknown' && (e.refs ?? []).some(ref => !records.some(r => r.address === ref) && !(a.flowRefs ?? []).includes(ref) && !isFulfilled(ref) && !(a.flowReferences ?? []).some(r => r.id === ref)) ||
      fault !== 'ignore-future' && (e.record.observed_at > s.clock || e.record.at > s.clock));
    const occurrences = g.filter(e => e.record.kind === 'occurrence');
    const routine = occurrences.every(e => (e.automatic === true || classified.has(e.address)) &&
      e.record.outcome === 'passed' && (fault === 'routine-human' || e.record.source.producer !== 'human') && (fault === 'routine-message' || e.record.message === null) && !e.refs?.length) &&
      g.every(e => e.record.kind === 'occurrence' || e.record.relation === 'routine-success');
    const resolved = recovery.size > 0 && occurrences[fault === 'resolved-some' ? 'some' : 'every'](e => recovery.has(e.address));
    const newest = groupTime(g);
    return !protectedGroup && (routine || resolved) && s.clock - newest >=
      (fault === 'reclaim-fulfilled-young' && g.some(e => e.record.kind === 'commitment-link' && isFulfilled(e.record.commitment)) ? 0 : routine ? a.routineDays : a.resolvedDays) - (fault === 'early-reclaim' ? 1 : 0);
  });
  const newest = groupTime;
  eligible.sort((a, b) => newest(a) - newest(b) ||
    compare(a.map(e => e.address).sort()[0], b.map(e => e.address).sort()[0]));
  if (['newest-first', 'capacity-order-reversed'].includes(fault)) eligible.reverse();
  const selected = new Set();
  let remaining = bytes(records);
  for (const g of eligible) {
    if (fault !== 'ignore-reset-target' && remaining <= Math.max(0, a.target - (fault === 'ignore-reserve' ? 0 : (a.reservedBytes ?? 0)))) break;
    for (const e of g) selected.add(e.address);
    remaining -= bytes(g);
  }
  if (!selected.size) return;
  const kept = records.filter(e => !selected.has(e.address));
  s.receipts.push({ policyCid: a.policyCid, at: s.clock, beforeBytes: bytes(records), afterBytes: bytes(kept),
    removedRecords: records.length - kept.length, beforeDigest: digest(records), afterDigest: digest(kept) });
  if (fault !== 'unbounded-receipts') s.receipts = s.receipts.slice(-a.recentReceipts);
  s.records = s.records.filter(e => !selected.has(e.address));
  s.links = s.links.filter(l => !selected.has(l.address ?? address(l)));
  for (const key of ['aggregates', 'notes', 'interpretations', 'releaseLinks'])
    s[key] = s[key].filter(e => !selected.has(e.record ? identity(e) : address(e)));
}
// by: designer; amends compaction-evidence-identity (position act-output).
// Kept separate from native validity: available-release has no native outcome rule.
function validateCompactionInterpretation(s, a, targets, fault, stoodFor = []) {
  if (!targets.length) {
    if (fault !== 'compaction-empty' && (a.interpretation || a.releaseLink || a.releaseLinks?.length))
      throw new Error('compaction with no output must be handed nothing');
    return;
  }
  const r = a.interpretation?.record;
  // by: designer; released-tie-cure amendment: exactly outputs plus their stood-for records.
  const named = r?.occurrences ?? [];
  if (fault !== 'stood-for-record-not-named' && canonical(named.filter(id => stoodFor.includes(id)).sort()) !== canonical(stoodFor.slice().sort()))
    throw new Error('compaction interpretation omits a stood-for record');
  if (stoodFor.length && fault !== 'named-record-not-stood-for' && named.some(id => !targets.includes(id) && !stoodFor.includes(id)))
    throw new Error('compaction interpretation names a record no aggregate stands for');
  if (!['compaction-earlier', 'compaction-subset'].includes(fault) &&
      canonical(named.filter(id => !stoodFor.includes(id) && (fault !== 'named-record-not-stood-for' || targets.includes(id))).sort()) !== canonical(targets.slice().sort()))
    throw new Error('compaction interpretation must name exactly this act output');
  if (fault !== 'compaction-date' && r?.at !== s.clock)
    throw new Error('compaction interpretation must be dated at the act');
}
// by: designer; compaction-release-cardinality, per-aggregate.
const handedReleaseLinks = a => a.releaseLinks ?? (a.releaseLink ? [a.releaseLink] : []);
function validateCompactionRelease(a, targets, fault) {
  const links = handedReleaseLinks(a);
  if (fault !== 'compaction-release-cardinality' &&
      canonical(links.map(l => l.record?.occurrence).sort()) !== canonical(targets.slice().sort()))
    throw new Error('compaction release links must name exactly this act output, one each');
  if (fault !== 'compaction-release' && links.some(l =>
      l.record?.relation !== 'available-release' || l.record?.evidence !== a.cure.name))
    throw new Error('compaction release must name this act output and cure');
}
function compactionTargets(s, a, created) {
  if (created.length) return created.map(address);
  const gs = s.aggregates.filter(g => g.subject === a.claim);
  const latest = s.releaseLinks.filter(l => (l.record ?? l).claim === a.claim ||
    gs.some(g => address(g) === l.record?.occurrence)).at(-1);
  if (!gs.length || latest?.record?.evidence === a.cure.name) return [];
  return [address(gs.at(-1))]; // append order is creation order; RETAIN never rewrites it
}
function checkAggregateFigures(aggregate, represented, removed) {
  assert.equal(aggregate.count, represented.length, 'aggregate represented count');
  assert.equal(aggregate.detail.sessions, new Set(represented.map(e => e.record.source.run)).size, 'aggregate distinct sessions');
  assert.equal(aggregate.detail.dropped, removed.length, 'aggregate actual dropped');
  assert.equal(aggregate.detail.bytes, bytes(removed), 'aggregate removed bytes');
  assert.equal(aggregate.detail['first-day'], Math.min(...represented.map(e => e.record.observed_at)));
  assert.equal(aggregate.detail['last-day'], Math.max(...represented.map(e => e.record.observed_at)));
}
function compact(s, a, fault, inspect) {
  if (a.cure.kind !== 'release') unresolved('condition-instance');
  const unit = s.records.filter(e => e.record.kind === 'occurrence' && e.record.subject === a.claim);
  // A close never releases a commitment's hold. Fulfilment does, but its record stays.
  const tied = e => s.links.some(l => l.kind === 'commitment-link' && l.occurrence === e.address);
  if (unit.some(e => tied(e) && !released(s, e.address) && fault !== 'compact-commitment' ||
    !e.automatic && !closed(s, e.address))) return;
  // Independent of the hold: no commitment link may be left naming a replaced record.
  const covered = unit.filter(e => e.automatic &&
    (!tied(e) || fault === 'compact-commitment' || fault === 'compact-linked-record' || fault === 'compact-released' && released(s, e.address)) &&
    (fault === 'compact-pass' || e.record.outcome !== 'passed'));
  // Compaction never replaces a record a commitment link names.
  // The record is not replaced; an aggregate is written beside it; reclaim removes both.
  const stoodFor = unit.filter(e => released(s, e.address) && !covered.includes(e) &&
    !s.aggregates.some(g => batchAddresses(g).includes(e.address)));
  const represented = [...covered, ...stoodFor];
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
  const beforeAggregates = s.aggregates.map(address);
  const runs = represented.map(e => e.record.source.run);
  if (new Set(runs).size !== runs.length ||
      runs.some(r => r.startsWith('spool-')) && runs.some(r => !r.startsWith('spool-')))
    unresolved('session-selection');
  const groups = new Map();
  for (const e of represented) {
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
      'first-day': Math.min(...times), 'last-day': Math.max(...times), bytes: bytes(group.filter(e => covered.includes(e))),
      dropped: group.filter(e => covered.includes(e)).length }, protected: false };
    if (fault === 'aggregate-held-as-dropped') {
      aggregate.detail.dropped = aggregate.count;
      aggregate.detail.bytes = bytes(group);
    }
    admit({ record: { kind: 'occurrence', ...aggregate }, automatic: false }, admissionPolicy, fault);
    checkAggregateFigures(aggregate, group, group.filter(e => covered.includes(e)));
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
  for (const g of s.aggregates) validateLinks(s, { kind: 'occurrence', ...g }, fault);
  if (fault !== 'retain-covered') s.records = s.records.filter(e => !covered.includes(e));
  // The old projections omit identity-bearing native fields. A caller may supply
  // complete entries as fixture inputs; without them equal projections do not prove
  // equal native addresses (in particular author/time/occurrence refs may differ).
  const created = s.aggregates.filter(g => !beforeAggregates.includes(address(g)));
  const targets = compactionTargets(s, a, created);
  const namedStoodFor = stoodFor.filter(e => created.some(g => batchAddresses(g).includes(e.address))).map(e => e.address);
  if (inspect) return inspect({ created: created.map(address), targets, stoodFor: namedStoodFor, aggregates: s.aggregates });
  if (!a.interpretation?.record && targets.length) unresolved('compaction-evidence-identity');
  if (a.interpretation?.record) admit(a.interpretation, admissionPolicy, fault);
  for (const entry of handedReleaseLinks(a)) admit(entry, admissionPolicy, fault);
  for (const g of created) admit({ record: { kind: 'occurrence', ...g }, automatic: false }, admissionPolicy, fault);
  if (a.interpretation?.record && fault !== 'unheld-compact-interpretation') validateLinks(s, a.interpretation.record, fault);
  for (const link of handedReleaseLinks(a))
    if (link.record && fault !== 'unheld-compact-release') validateLinks(s, link.record, fault);
  validateCompactionInterpretation(s, a, targets, fault, namedStoodFor);
  if (!targets.length && !a.interpretation && !handedReleaseLinks(a).length) return;
  const interpretation = a.interpretation ?? { claim: a.claim, summary: a.cure.sentence };
  const releaseLinks = handedReleaseLinks(a);
  const hold = (list, entry) => {
    if (entry.record) {
      if (!list.some(old => old.record && identity(old) === identity(entry))) list.push(copy(entry));
    } else {
      if (list.some(old => canonical(old) === canonical(entry))) unresolved('compaction-evidence-identity');
      list.push(copy(entry));
    }
  };
  if (fault !== 'unheld-compact-interpretation') validateLinks(s, interpretation.record ?? interpretation, fault);
  for (const link of releaseLinks)
    if (fault !== 'unheld-compact-release') validateLinks(s, link.record ?? link, fault);
  validateCompactionRelease(a, targets, fault);
  hold(s.interpretations, interpretation);
  if (fault !== 'omit-release-link') for (const link of releaseLinks) hold(s.releaseLinks, link);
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
      if (!s.links.some(held => canonical(held) === canonical(link))) {
        validateLinks(s, link, fault);
        s.links.push(link);
      }
  }
  s.notes.push({ source: { producer: a.producer, run: 'retired', item: `retired:${address([a.claim, a.emitter, a.cure])}` },
    subject: a.claim, outcome: 'passed', participant: a.participant, observed_at: s.clock,
    count: gs.reduce((n, g) => n + g.count, 0), duration_ms: null,
    detail: { emitter: a.emitter, cure: a.cure, sessions: gs.reduce((n, g) => n + g.detail.sessions, 0),
      'first-day': Math.min(...gs.map(g => g.detail['first-day'])), 'last-day': Math.max(...gs.map(g => g.detail['last-day'])),
      bytes: gs.reduce((n, g) => n + g.detail.bytes, 0),
      dropped: gs.reduce((n, g) => n + g.detail.dropped, 0) }, protected: fault !== 'unprotected-note' });
  admit({ record: { kind: 'occurrence', ...s.notes.at(-1) }, automatic: false }, admissionPolicy, fault);
  validateLinks(s, { kind: 'occurrence', ...s.notes.at(-1) }, fault);
  return s.notes.at(-1);
}
export function apply(store, act, fault = null) {
  read(store, fault); // generation contents/decode validates the existing generation before a write
  const s = copy(store), ever = copy(oracle.get(store));
  oracle.set(s, ever);
  selectionModes.set(s, selectionModes.get(store));
  flow.set(s, copy(flow.get(store) ?? []));
  if (undecidedActs[act.type]) unresolved(undecidedActs[act.type]);
  s.clock = act.at ?? s.clock;
  let result = null;
  const policy = { ...admissionPolicy, ...act.admission, ...(act.producers ? { producers: act.producers } : {}) };
  try { switch (act.type) {
    // The command gives the same refusal first; append independently enforces it.
    case 'close-kept': {
      validateLinks(s, act.entry.record, fault);
      admitClose(s, act.entry.record, fault);
      result = 'admitted';
      break;
    }
    case 'append-current-store': result = append(s, act.entry, fault, true, act.type, policy); break;
    case 'decode-raw': {
      // A line supplied by another writer: decode verifies links, not append admission.
      const entry = copy(act.entry); entry.address = identity(entry);
      if (fault !== 'read-validation') validateLinks(s, entry.record, fault);
      s.records.push(entry); result = entry.address; break;
    }
    case 'fulfil': {
      const event = act.flowEvent;
      if (!event?.fulfills?.includes(act.commitment)) throw new Error('fulfilment needs a flow event naming the commitment');
      if (!flow.get(s).some(e => canonical(e) === canonical(event))) flow.get(s).push(copy(event));
      result = s.links.filter(l => l.kind === 'commitment-link' && l.commitment === act.commitment).map(l => l.occurrence);
      break;
    }
    case 'append': result = append(s, act.entry, fault, false, act.type, policy); break;
    case 'link': {
      const r = act.entry.record;
      result = append(s, act.entry, fault, false, 'link', policy);
      if (!s.links.some(l => l.address === result)) s.links.push({ ...r, address: result });
      break;
    }
    case 'reclaim': {
      const before = digest(s.records);
      if (s.capacity) s.capacity.observations++;
      reclaim(s, act, fault);
      if (s.capacity) {
        if (digest(s.records) !== before) checkpoint(s);
        s.capacity.observations++;
      }
      break;
    }
    case 'drain': {
      // note is the file observed by this invocation, not an invisible observation history.
      s.spool[act.file] = copy(act.note);
      if (fault === 'remove-before-append') delete s.spool[act.file];
      try {
        result = append(s, act.note, fault, false, 'drain', policy);
      }
      catch (error) { return { store: s, result: { error: error.message, ...(error instanceof CommittedRefusal ? { committed: true } : {}) } }; }
      if (act.remove) delete s.spool[act.file];
      break;
    }
    case 'compact': compact(s, act, fault); break;
    case 'retire': case 'note': result = retire(s, act, fault); break;
    case 'read': read(s, fault); break;
    default: throw new Error(`not modelled: ${act.type}`);
  } } catch (error) {
    if (!(error instanceof CommittedRefusal)) throw error;
    return { store: s, result: { error: error.message, committed: true } };
  }
  for (const e of s.records) if (!ever.includes(e.address)) ever.push(e.address);
  if (fault === 'read-reclaimed' && act.type === 'reclaim') s.leakedHistory = ever;
  return { store: s, result };
}
// The original 47 lives predate judge replay and assert only store stock. Keep their
// original stock-only scope; every later life must explicitly state reading or readingNote.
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
    for (const [index, link] of handedReleaseLinks(step.act).entries()) if (link.record) {
      for (const [patch, message] of [
        [{ observer: '' }, 'evidence link needs observer'],
        [{ relation: 'routine-success' }, 'routine-success classification needs a successful non-human command without narrative, self-reference and deliberate observer'],
        [{ relation: 'attempt' }, 'compaction release must name this act output and cure'],
        [{ evidence: 'another-release' }, 'compaction release must name this act output and cure'],
      ]) {
        const act = copy(step.act); Object.assign(handedReleaseLinks(act)[index].record, patch);
        assert.throws(() => apply(s, act, fault), { message }, `${label}: handed release validation`);
      }
      // validate_links does NOT require a successful outcome for available-release.
      // Read as the store's intended rule, not as a fault in it: the link's outcome is data, and the
      // store's own reader counts an available release only when that outcome is passed
      // (elohim/epr-rea/src/feedback.rs, `view.available_release |= *outcome == Outcome::Passed`).
      // A link with another outcome is valid and counts for nothing, as a workaround's or a verified
      // fix's does. This is this model's reading of the code; nothing states the intent in words.
      const permitted = copy(step.act); handedReleaseLinks(permitted)[index].record.outcome = 'failed';
      assert.doesNotThrow(() => apply(s, permitted), `${label}: do not invent an available-release outcome rule`);
    }
    for (const field of ['interpretation', ...handedReleaseLinks(step.act).map((_, i) => i)]) {
      const act = copy(step.act), entry = field === 'interpretation' ? act.interpretation : handedReleaseLinks(act)[field];
      if (!entry?.record) continue; // legacy projections have no occurrence address
      if (field === 'interpretation') entry.record.occurrences = ['address:unheld'];
      else entry.record.occurrence = 'address:unheld';
      refuse(act);
    }
  }
}
// Every life runs these admission/read probes. Independent concrete input, with one
// predicate changed at a time; expected errors are the native validate_links messages.
function probeValidation(fault, label) {
  const entry = record => ({ policy: 'probe@1', automatic: false, protected: false,
    bytes: 10, refs: [], record });
  const original = { kind: 'occurrence', source: { producer: 'brit', run: 'probe-old', item: 'x' },
    observed_at: 1, participant: 'alice', subject: 'probe', outcome: 'failed',
    count: 1, duration_ms: null, message: null, detail: {} };
  let s = start();
  const first = apply(s, { type: 'append', entry: entry(original) }); s = first.store;
  const later = { ...copy(original), source: { ...original.source, run: 'probe-new' }, observed_at: 2, outcome: 'passed' };
  const second = apply(s, { type: 'append', entry: entry(later) }); s = second.store;
  const interpretation = { kind: 'interpretation', occurrences: [first.result], author: 'alice', summary: 'Observed', at: 3, objective: null };
  const recovery = { kind: 'evidence-link', occurrence: first.result, evidence: second.result,
    relation: 'experienced-recovery', observer: 'alice', outcome: 'passed', at: 3 };
  const probes = [];
  const add = (rule, record, error, state = s) => probes.push({ rule, record, error, state });
  add('observation-time', { ...original, observed_at: null }, 'occurrence needs an RFC3339 observation time');
  for (const patch of [{ occurrences: [] }, { author: '' }, { summary: '' }])
    add('interpretation-fields', { ...interpretation, ...patch }, 'interpretation needs evidence, author and summary');
  add('occurrence-target', { ...interpretation, occurrences: ['address:missing'] }, 'occurrence reference is not retained');
  const commitment = { kind: 'commitment-link', occurrence: first.result, commitment: 'external:repair-one' };
  const linked = apply(s, { type: 'link', entry: entry(commitment) }).store;
  add('commitment-conflict', { ...commitment, commitment: 'external:repair-two' },
    'occurrence already linked to repair; inspect existing commitment', linked);
  add('observer', { ...recovery, observer: '' , relation: 'available-release' }, 'evidence link needs observer');
  const routineError = 'routine-success classification needs a successful non-human command without narrative, self-reference and deliberate observer';
  const routine = { ...recovery, occurrence: second.result, evidence: second.result, relation: 'routine-success' };
  for (const patch of [{ evidence: first.result }, { outcome: 'failed' }, { occurrence: first.result, evidence: first.result }])
    add('routine-success', { ...routine, ...patch }, routineError);
  for (const patch of [{ source: { ...later.source, producer: 'human' } }, { message: '' }]) {
    const state = copy(s); state.records[1].record = { ...later, ...patch };
    add('routine-success', routine, routineError, state);
  }
  const recoveryError = 'recovery needs a later successful experience by the original participant on the same subject';
  add('recovery-outcome', { ...recovery, outcome: 'failed' }, recoveryError);
  add('recovery-participant', { ...recovery, observer: 'someone-else' }, recoveryError);
  for (const [rule, patch] of [
    ['recovery-outcome', { outcome: 'failed' }],
    ['recovery-participant', { participant: null }],
    ['recovery-subject', { subject: 'another' }],
    ['recovery-producer', { source: { ...later.source, producer: 'epr' } }],
    ['recovery-run', { source: { ...later.source, run: original.source.run } }],
    ['accept-earlier-recovery', { observed_at: 0 }],
  ]) {
    const state = copy(s); state.records[1].record = { ...later, ...patch };
    add(rule, recovery, recoveryError, state);
  }
  // Self evidence is specifically refused by the distinct-run predicate even for a pass.
  add('recovery-run', { ...recovery, occurrence: second.result }, recoveryError);
  for (const { rule, record, error, state } of probes) {
    if (fault && fault !== rule && fault !== 'read-validation') continue;
    oracle.set(state, []); flow.set(state, []);
    const input = entry(record);
    assert.throws(() => validateLinks(state, record, fault), { message: error }, `${label}: ${rule}`);
    for (const type of ['append', 'append-current-store', 'link', 'drain']) {
      if (type === 'drain') assert.deepEqual(apply(state, { type, file: 'probe', note: input }, fault).result,
        { error }, `${label}: ${rule}/${type}`);
      else assert.throws(() => apply(state, { type, entry: input }, fault), { message: error }, `${label}: ${rule}/${type}`);
    }
    const corrupt = copy(state);
    corrupt.records.push({ ...input, address: identity(input) });
    assert.throws(() => read(corrupt, fault), { message: error }, `${label}: ${rule}/read`);
  }
}

function probeAdmission(fault, label) {
  const base = { policy: 'probe@1', automatic: false, protected: false, bytes: 10,
    record: { kind: 'occurrence', source: { producer: 'brit', run: 'probe', item: 'one' },
      observed_at: 0, count: 1, subject: 'probe', participant: null, message: null, outcome: 'passed' } };
  const probes = [];
  const add = (rule, change, error, admission = {}, state = start()) => {
    const input = copy(base); change(input); probes.push({ rule, input, error, admission, state });
  };
  add('policy-deliberate', () => {}, 'policy refuses deliberate evidence', { deliberateEvidence: false });
  add('policy-automatic', e => { e.automatic = true; }, 'policy refuses automatic capture', { automaticCapture: false });
  for (const [rule, change] of [
    ['admission-producer', e => { e.record.source.producer = 'unlisted'; }],
    ['admission-count', e => { e.record.count = 0; }],
    ['admission-run', e => { e.record.source.run = ''; }],
    ['admission-item', e => { e.record.source.item = ''; }],
    ['admission-subject', e => { e.record.subject = ''; }],
    ['admission-observed', e => { e.record.observed_at = ''; }],
  ]) add(rule, change, 'invalid occurrence or producer outside policy');
  for (const message of ['', 'narrative']) add('automatic-narrative', e => {
    e.automatic = true; e.record.message = message;
  }, 'automatic narrative capture refused');
  add('capacity-format', () => {}, 'feedback capacity format requires explicit migrate --legacy-writers-quiesced', { migrated: false });
  const held = apply(start(), { type: 'append', entry: base });
  for (const record of [
    { kind: 'interpretation', occurrences: [held.result], author: 'alice', summary: 'Seen', objective: null, at: 1 },
    { kind: 'commitment-link', occurrence: held.result, commitment: 'external:repair' },
    { kind: 'evidence-link', occurrence: held.result, evidence: 'external:release', relation: 'available-release', observer: 'alice', outcome: 'passed', at: 1 },
  ]) add('deliberate-links', e => { e.automatic = true; e.record = record; },
    'interpretation and linking require deliberate authorship', {}, held.store);
  add('protected-migration', e => { e.protected = true; }, 'protected capture needs capacity format migration', { capacity: false, migrated: false });
  add('legacy-record-limit', () => {}, 'feedback record retention limit', { capacity: false, migrated: false, recordBytes: 9 });
  add('legacy-migrated', () => {}, 'unsupported feedback format: legacy writer refuses migrated store', { capacity: false });
  add('legacy-store-limit', e => { e.record.source.run = 'second'; },
    'feedback store retention limit; retained evidence preserved', { capacity: false, migrated: false, maxBytes: 19 }, held.store);
  add('retry-protection', e => { e.protected = true; },
    'retry cannot change retained protection; author a protection evidence link', {}, held.store);
  for (const { rule, input, error, admission, state } of probes) {
    if (fault && fault !== rule) continue;
    // Removing the empty-time predicate alone reaches validate_links next. Isolate the
    // admission stage too, so a second legitimate refusal cannot hide a missing rule.
    if (admissionRules.some(r => r.fault === rule) && rule !== 'legacy-store-limit')
      assert.throws(() => admit(input, { ...admissionPolicy, ...admission }, fault), { message: error }, `${label}: ${rule}`);
    for (const type of ['append', 'append-current-store', 'link', 'drain']) {
      const before = read(state);
      if (type === 'drain') {
        const next = apply(state, { type, file: 'admission-probe', note: input, admission }, fault);
        assert.deepEqual(next.result, { error }, `${label}: ${rule}/${type}`);
        assert.deepEqual(read(next.store), { ...before, spool: { ...before.spool, 'admission-probe': input } });
      } else assert.throws(() => apply(state, { type, entry: input, admission }, fault), { message: error }, `${label}: ${rule}/${type}`);
      assert.deepEqual(read(state), before, `${label}: refusal preserves original state`);
    }
  }
  if (!fault) {
    // Both flags matter only to their respective authorship mode; empty narrative is still Some.
    assert.doesNotThrow(() => apply(start(), { type: 'append', entry: base, admission: { automaticCapture: false } }));
    assert.doesNotThrow(() => apply(start(), { type: 'append', entry: { ...base, automatic: true }, admission: { deliberateEvidence: false } }));
    assert.doesNotThrow(() => apply(start(), { type: 'append', entry: base, admission: { capacity: false, migrated: false, recordBytes: 10, maxBytes: 10 } }));
  }
}

function probeCompaction(fault, label) {
  // Direct probes of the designer rule isolate it from the separate native rules
  // and exercise exact release coverage independently of native link validity.
  const s = { clock: 8 }, targets = ['address:new-one', 'address:new-two'];
  const a = { interpretation: { record: { occurrences: targets, at: 8 } }, releaseLink: {} };
  const release = { cure: { name: 'brit:2' }, releaseLinks: targets.map(occurrence =>
    ({ record: { occurrence, relation: 'available-release', evidence: 'brit:2' } })) };
  if (!fault || fault === 'compaction-release-cardinality') {
    for (const links of [release.releaseLinks.slice(0, 1),
      [release.releaseLinks[0], release.releaseLinks[0]],
      [...release.releaseLinks, release.releaseLinks[0]]])
      assert.throws(() => validateCompactionRelease({ ...release, releaseLinks: links }, targets, fault),
        { message: 'compaction release links must name exactly this act output, one each' }, `${label}: release cardinality`);
    validateCompactionRelease(release, targets);
  }
  const extra = 'address:tied';
  if (!fault || fault === 'stood-for-record-not-named')
    assert.throws(() => validateCompactionInterpretation(s, a, targets, fault, [extra]),
      /omits a stood-for record/, `${label}: stood-for-record-not-named`);
  if (!fault) assert.throws(() => validateCompactionInterpretation(s,
    { ...a, interpretation: { record: { occurrences: [...targets, extra, extra], at: 8 } } }, targets, null, [extra]),
    /omits a stood-for record/, `${label}: duplicate stood-for record`);
  if (!fault || fault === 'named-record-not-stood-for')
    assert.throws(() => validateCompactionInterpretation(s,
      { ...a, interpretation: { record: { occurrences: [...targets, extra, 'address:unrepresented'], at: 8 } } }, targets, fault, [extra]),
      /names a record no aggregate stands for/, `${label}: named-record-not-stood-for`);
  for (const [removed, act, expected, message] of [
    ['compaction-earlier', { ...a, interpretation: { record: { occurrences: ['address:earlier'], at: 8 } } }, targets,
      'compaction interpretation must name exactly this act output'],
    ['compaction-subset', { ...a, interpretation: { record: { occurrences: [targets[0]], at: 8 } } }, targets,
      'compaction interpretation must name exactly this act output'],
    ['compaction-empty', a, [], 'compaction with no output must be handed nothing'],
    ['compaction-date', { ...a, interpretation: { record: { occurrences: targets, at: 7 } } }, targets,
      'compaction interpretation must be dated at the act'],
  ]) {
    if (!fault || fault === removed)
      assert.throws(() => validateCompactionInterpretation(s, act, expected, fault), { message }, `${label}: ${removed}`);
  }
}
function compareCompaction(s, act) {
  const probe = copy(s);
  flow.set(probe, copy(flow.get(s) ?? []));
  probe.clock = act.at ?? s.clock;
  let comparison;
  compact(probe, act, null, result => { comparison = result; });
  return comparison;
}

function replay(life, fault = null) {
  probeCompaction(fault, life.name);
  probeValidation(fault, life.name);
  probeAdmission(fault, life.name);
  let s = start(life), judge = judgeStart();
  for (const [i, step] of life.steps.entries()) {
    const label = `${life.name} step ${i + 1}`, before = read(s), beforeCapacity = copy(s.capacity);
    // Every post-station life must state a reading or a specific missing input.
    if (!storeOnlyLives.has(life.name))
      assert.ok('reading' in step || typeof step.readingNote === 'string' && step.readingNote.trim().length > 0,
        `${label}: state a reading or why the judge cannot read this step`);
    if (step.readingNote) assert.doesNotMatch(step.readingNote, /judge does not yet know/,
      `${label}: closing and fulfilment are modelled now`);
    for (const event of step.judgeEvents ?? []) judge = judgeApply(judge, event);
    if ('reading' in step) assert.equal(judgeRead(judgeFacts(judge)), step.reading, `${label}: judge reading`);
    if (!fault || fault.startsWith('unheld-') || fault === 'compaction-release') probeReferences(s, step, fault, label);
    if (!fault && step.act.type === 'compact' && !step.error) {
      const comparison = compareCompaction(s, step.act);
      if (comparison) validateCompactionInterpretation({ clock: step.act.at ?? s.clock }, step.act, comparison.targets, null, comparison.stoodFor);
    }
    const next = expectedAct(s, step, fault, label);
    assert.deepEqual(read(s), before, `${label}: input mutated`);
    assert.deepEqual(s.capacity, beforeCapacity, `${label}: capacity input mutated`);
    s = next.store;
    if (life.capacity) assert.deepEqual(s.capacity.checkpoint, step.checkpoint, `${label}: checkpoint`);
    if (life.capacity) assert.equal(s.capacity.observations, step.capacityObservations, `${label}: observations`);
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
        assert.ok(undecided.some(u => u.id === step.amends && (u.position || u.provisional)), `${life.name}: positioned question`);
        for (const id of step.positions ?? []) assert.ok(undecided.some(u => u.id === id && (u.position || u.provisional)), id);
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
  for (const c of [...linkCode, ...validationRules.map(r => r.cite), ...admissionRules.map(r => r.cite), retryRule.cite, capacityFormatRule.cite]) {
    assertModelledQuote(text(c.path), c.quote, c.path);
  }
  for (const c of cases) if (c.spec) verifyQuote(c.spec);
  for (const u of undecided) for (const c of u.cite ?? []) verifyQuote(c);
  // The table of section 7 that says what compaction and retirement write, one row for each field.
  const spec = text(SPEC), section = spec.slice(spec.indexOf('\n## 7. '), spec.indexOf('\n## 7a. '));
  const lines = section.split('\n'), head = lines.findIndex(l => l.startsWith('| Field |'));
  assert.ok(head >= 0, 'the field table of section 7 is gone');
  const rows = [];
  for (const l of lines.slice(head + 2)) { if (!l.startsWith('|')) break; rows.push(l); }
  // Thirteen since station FC-13: the row for `detail.dropped` and `detail.bytes` (what an act removed).
  assert.equal(rows.length, 13, 'rows of the field table of section 7');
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
    assert.ok(['the steward', 'steward', 'designer, with a recommendation to the steward', 'designer, in lives'].includes(u.whoDecides)); assert.ok(u.note); assert.ok(u.options.length >= 2 && u.options.every(o => o.holds));
    assert.ok(cases.some(c => c.undecided?.includes(u.id)), u.id);
  }
  // A question the steward has answered carries his pick as he made it. An answer is not a life:
  // the act still stops at the question until lives script it, so "answered" and "designed" stay
  // apart. And an answer is not always a ruling: a pick that names no option leaves the question
  // open by his word, which is why the key says `answer`.
  const delegation = 'not my call, dispatch agents to weigh pros/cons whatever you need to take a working position, and get it done';
  const conferred = ["closed-precedence","closed-summary","stood-for-figures","reclaim-ends-watch","reclaimed-unit","note-beside-later-aggregates","closed-with-cure-present","compaction-partial-effect","recovery-retires-unread-generation"];
  const conferredDelegation = "don't wait on me.. consult and confer with the other session here.";
  for (const id of conferred) {
    const u = undecided.find(u => u.id === id);
    assert.ok(u?.position, id);
    assert.equal(u.whoDecides, 'designer, with a recommendation to the steward', id);
    assert.ok(!('awaiting' in u), id);
  }
  for (const u of undecided) {
    assert.ok(['answer', 'position', 'provisional'].filter(k => k in u).length <= 1, u.id);
    if (u.recommendation !== undefined) {
      assert.ok(u.provisional || conferred.includes(u.id) && u.position, u.id);
      assert.ok(u.options.some(o => o.name === u.recommendation), u.id);
    }
    if (u.provisional) {
      assert.equal(u.whoDecides, 'the steward');
      assert.deepEqual(Object.keys(u.provisional).sort(), ['by','on','option','awaiting','weighed'].sort());
      assert.equal(u.provisional.by, 'designer');
      assert.equal(u.provisional.on, '2026-11-30');
      assert.equal(u.provisional.awaiting, 'the steward');
      assert.ok(u.options.some(o => o.name === u.provisional.option));
      for (const key of ['for','against','why']) assert.ok(u.provisional.weighed[key]?.trim());
    }
    if (u.position) {
      for (const key of ['for', 'against', 'why'])
        assert.ok(typeof u.position.weighed?.[key] === 'string' && u.position.weighed[key].trim(), `${u.id}: weighed.${key}`);
      assert.equal(u.position.by, 'designer', u.id);
      assert.equal(u.position.on, conferred.includes(u.id) ? '2026-12-01' : ['compaction-release-cardinality', 'released-tie-reclaim-boundary', 'released-tie-zero-dropped-count'].includes(u.id) ? '2026-11-30' : '2026-11-29', u.id);
      assert.equal(u.position.delegated, conferred.includes(u.id) ? conferredDelegation : delegation, u.id);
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
  const s = replay(lives.find(l => l.name === 'two-session-count'));
  const missing = replay(lives.find(l => l.name === 'compaction-identity-not-in-projection'));
  assert.throws(() => apply(missing, { type: 'compact', claim: 'claim', cure: { kind: 'release', name: 'brit:2', sentence: 'Identity missing' } }), /undecided: compaction-evidence-identity/);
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
const capacityFaults = [
  ['ignore-fitting-trigger', 'near-bound-success-reclaims'],
  ['ignore-reset-target', 'reset-target-leaves-eligible'],
  ['capacity-order-reversed', 'reset-target-leaves-eligible'],
  ['skip-record-limit', 'oversized-retry'], ['omit-newline', 'oversized-retry'],
  ['skip-automatic-trigger', 'automatic-reclaim-fits'], ['skip-incoming-reserve', 'automatic-reclaim-fits'],
  ['incoming-unprotected', 'incoming-reference-survives'], ['rollback-refused-reclaim', 'reclaim-then-refuse'],
  ['rejection-missing', 'oversized-retry'], ['rejection-double', 'oversized-retry'],
  ['success-resets-rejections', 'refusal-then-smaller-success'], ['receipt-lost', 'automatic-reclaim-fits'],
  ...['policyCid', 'at', 'beforeBytes', 'afterBytes', 'removedRecords', 'beforeDigest', 'afterDigest']
    .map(key => [`receipt-field-${key}`, 'automatic-reclaim-fits']),
  ['refuse-exact-fit', 'exact-fit-held-retry'], ['held-capacity-check', 'exact-fit-held-retry'],
  ['record-observes-capacity', 'oversized-retry'],
];
export const faults = [
  ...capacityFaults,
  ['aggregate-held-as-dropped', 'released-record-is-not-compacted'],
  ['stood-for-record-not-named', 'fulfilled-tied-with-captured-neighbor'],
  ['named-record-not-stood-for', 'fulfilled-tied-with-captured-neighbor'],
  ...[...admissionRules, retryRule, capacityFormatRule].map(r => [r.fault, 'held-retry', 'native admission removed; every life runs entrance probes']),
  ['compaction-release-cardinality', 'release-compaction', 'several aggregates accepted with only one release link'],
  ['compaction-release', 'two-session-count', 'a handed release uses an unrelated relation, target or cure'],
  ['read-validation', 'held-retry', 'decode omits validate_links; per-life corrupted read probe'],
  ...['compaction-earlier', 'compaction-subset', 'compaction-empty', 'compaction-date'].map(f => [f, 'late-batch-appends', 'act-output designer rule removed; per-life probe']),
  ...validationRules.filter(r => r.fault !== 'accept-earlier-recovery').map(r => [r.fault, 'held-retry', 'validate_links rule removed; per-life admission/read probe']),
  ['unheld-compact-interpretation', 'fulfilled-tied-with-captured-neighbor', 'an interpretation naming an unheld address is accepted at compaction'],
  ['unheld-compact-release', 'two-session-count', 'a release link naming an unheld occurrence is accepted at compaction'],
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
  ['compact-linked-record', 'legacy-captured-close-tie-stays', 'compaction replaces a record a commitment link names'],
  ['rewrite-aggregate-cure', 'move-with-new-batch'], ['successor-aggregate-copy', 'move-with-new-batch'],
  ['omit-batch', 'late-batch-appends'], ['merge-batches', 'late-batch-appends'],
  ['duplicate-retry', 'held-retry'], ['accept-conflict', 'conflicting-evidence'],
  ['remove-protected', 'protected-record'], ['read-reclaimed', 'forgotten-address'],
  ['one-aggregate', 'release-compaction'], ['remove-before-append', 'spool-refusal'],
  ['early-reclaim', 'age-and-order'], ['newest-first', 'age-and-order'],
  ['unbounded-receipts', 'forgotten-address'], ['retain-covered', 'two-session-count'],
  ['omit-release-link', 'two-session-count'], ['unprotected-note', 'late-batch-after-note'],
  ['compact-pass', 'captured-pass-stays'], ['wrong-sessions', 'two-session-count'],
  ['compact-commitment', 'commitment-holds-compaction'], ['omit-recovery', 'two-batch-natural-retirement'],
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
    error => error instanceof assert.AssertionError || error.message === 'occurrence reference is not retained' ||
      ['compact-released', 'compact-linked-record', 'compact-commitment'].includes(fault) && error.message === 'undecided: compaction-evidence-identity' ||
      fault === 'compact-pass' && error.message === 'compaction interpretation must name exactly this act output');
  if (fault === 'omit-batch') {
    // Preserve the second-batch collision proof as well as the earlier reference
    // refusal. Inspect aggregate construction without handing native entries to it;
    // this scratch state is not an accepted compaction or a life expectation.
    const steps = lives.find(l => l.name === name).steps;
    let s = start();
    for (const step of steps.slice(0, -1)) {
      if (step.act.type === 'compact') compact(s, step.act, fault, () => {});
      else s = apply(s, step.act).store;
    }
    const before = read(s);
    assert.throws(() => compact(s, steps.at(-1).act, fault, () => {}),
      { message: 'source identity already retained with different evidence' });
    assert.deepEqual(read(s), before);
  }
  if (description) t.diagnostic(description);
});

// WRITE-REFUSAL SWEEP (2026-11-30). A row groups functions sharing a boundary;
// texts are native literals/format strings checked against source; notes are not searched.
// Split by the existing paraphrase/propagation/description annotations, checked against
// source: format-string annotations are stripped, and Rust line continuations preserved. All listed
// functions are reachable before/during a write (some can also fail after commit; see rows).
// NOT REPRESENTABLE means the stated datum is absent, not that native acceptance is trusted.
// NOT MODELLED records an intentionally absent act/transaction, with life dependence stated.
// Read-only exclusions: feedback.rs experiences/addresses; retention references/time/root
// cannot return an error; response propose writes FLOWS, triage only reads; readings.rs and
// judge.rs only project reads. spool remove_if_unchanged reports removal failure AFTER append,
// never refuses that write. main.rs:18 only dispatches feedback::run. Pure helpers (dir, slot,
// now, valid_claim, valid_emitter, session keys, measured_duration) do not return errors.
// Qualification includes later-check failures because they prevent subsequent fixture writes.
// Policy/Entry codec and IO errors propagate through the listed callers; external dependency
// implementations (sidecar, Capacity, atom_cid, flow store, latch) are outside these files.
// File counts ask for a new sweep when the lexical refusal-site count changes.
// These pins are evidence, not a Rust execution claim.
export const refusalInventory = [
  {
    "id": "S1",
    "functions": [
      "elohim/epr-rea/src/feedback_store.rs new",
      "elohim/epr-rea/src/feedback.rs validate",
      "elohim/epr-rea/src/feedback.rs new",
      "elohim/epr-rea/src/feedback.rs captured",
      "elohim/epr-rea/src/feedback.rs address",
      "elohim/epr-rea/src/feedback.rs verify",
      "elohim/epr-rea/src/feedback.rs invalid"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Invalid policy/capacity, mixed legacy limits, missing authority/bounds/producers/sharing; false protection marker; CID mismatch; codec failure. invalid merely wraps the supplied error.",
    "texts": [
      "capacity contract cannot coexist with legacy byte limits",
      "missing policy authority, retention bounds, producers or sharing boundary",
      "unprotected records omit the protection marker"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal.",
      "[paraphrase, not the code's text] the error value FabricError::Integrity { stored, computed }, returned when the computed CID differs"
    ],
    "reason": "Lives carry an admitted symbolic policy id, normalized false/absent protection and symbolic addresses, not native policy/capacity snapshots or serialized atoms. No life outcome depends on malformed policy/codec inputs."
  },
  {
    "id": "S2",
    "functions": [
      "elohim/epr-rea/src/feedback_store.rs append",
      "elohim/epr-rea/src/feedback_store.rs append_protected"
    ],
    "status": "MODELLED",
    "condition": "Authorship policy flags; unlisted producer; zero count; empty run/item/subject/time; automatic narrative/non-occurrence; protected legacy append; legacy record/store limits; migrated legacy writer.",
    "texts": [
      "policy refuses deliberate evidence",
      "policy refuses automatic capture",
      "invalid occurrence or producer outside policy",
      "automatic narrative capture refused",
      "interpretation and linking require deliberate authorship",
      "protected capture needs capacity format migration",
      "feedback record retention limit",
      "unsupported feedback format: legacy writer refuses migrated store",
      "feedback store retention limit; retained evidence preserved"
    ],
    "notes": [],
    "reason": "Admission inputs default to the fixture policy; bytes include line terminator. Full policy/IO validation belongs to S1/S5.",
    "model": "admit and append; probeAdmission on every life",
    "faults": [
      "policy-deliberate",
      "policy-automatic",
      "admission-producer",
      "admission-count",
      "admission-run",
      "admission-item",
      "admission-subject",
      "admission-observed",
      "automatic-narrative",
      "deliberate-links",
      "protected-migration",
      "legacy-record-limit",
      "legacy-store-limit",
      "legacy-migrated"
    ]
  },
  {
    "id": "S3",
    "functions": [
      "elohim/epr-rea/src/feedback_store.rs occurrence",
      "elohim/epr-rea/src/feedback_store.rs validate_links"
    ],
    "status": "MODELLED",
    "condition": "Unheld/wrong-kind target; malformed observation time; incomplete Interpretation; conflicting commitment; empty observer; invalid routine/recovery evidence.",
    "texts": [
      "occurrence reference is not retained",
      "occurrence needs an RFC3339 observation time",
      "interpretation needs evidence, author and summary",
      "occurrence already linked to repair; inspect existing commitment",
      "evidence link needs observer",
      "routine-success classification needs a successful non-human command without narrative, self-reference and deliberate observer",
      "recovery needs a later successful experience by the original participant on the same subject"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "Numeric days represent already parsed timestamps; the native RFC3339 spelling itself is not representable.",
    "model": "validateLinks/probeValidation",
    "faults": [
      "occurrence-target",
      "observation-time",
      "interpretation-fields",
      "commitment-conflict",
      "observer",
      "routine-success",
      "recovery-outcome",
      "recovery-participant",
      "recovery-subject",
      "recovery-producer",
      "recovery-run",
      "accept-earlier-recovery"
    ]
  },
  {
    "id": "S4",
    "functions": [
      "elohim/epr-rea/src/feedback_store.rs decode",
      "elohim/epr-rea/src/feedback_store.rs read",
      "elohim/epr-rea/src/feedback_store.rs read_locked",
      "elohim/epr-rea/src/feedback_store/generation.rs read"
    ],
    "status": "MODELLED",
    "condition": "Retained entries with invalid links refuse decoding before a write.",
    "texts": [],
    "notes": [
      "validate_links and occurrence errors listed in S3, propagated unchanged",
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "Raw decode does not enforce append admission. Serialization/CID faults remain S1/G1.",
    "model": "read/probeValidation; decode-raw",
    "faults": [
      "read-validation"
    ]
  },
  {
    "id": "S5",
    "functions": [
      "elohim/epr-rea/src/feedback_store.rs coordinate",
      "elohim/epr-rea/src/feedback_store.rs coordination",
      "elohim/epr-rea/src/feedback_store.rs read_locked",
      "elohim/epr-rea/src/feedback_store.rs append_protected"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Missing live coordination lock; log creation/locking/bounded read/append IO fails.",
    "texts": [
      "feedback coordination lock missing; store integrity unknown",
      "feedback coordination lock missing; refuse replacement of a live lock"
    ],
    "notes": [
      "Propagated open_log/LockedLog IO, contents_bounded, decode, Entry and serde errors."
    ],
    "reason": "No files, lock inode, IO failures or bounded serialized log in model; all lives assume these succeed."
  },
  {
    "id": "G1",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs address",
      "elohim/epr-rea/src/feedback_store/generation.rs verify",
      "elohim/epr-rea/src/feedback_store/generation.rs capacity",
      "elohim/epr-rea/src/feedback_store/generation.rs capacity",
      "elohim/epr-rea/src/feedback_store/generation.rs json_bytes",
      "elohim/epr-rea/src/feedback_store/generation.rs parse",
      "elohim/epr-rea/src/feedback_store/generation.rs digest",
      "elohim/epr-rea/src/feedback_store/generation.rs write_sync",
      "elohim/epr-rea/src/feedback_store/generation.rs sync",
      "elohim/epr-rea/src/feedback_store/generation.rs remove",
      "elohim/epr-rea/src/feedback_store/generation.rs read_bounded",
      "elohim/epr-rea/src/feedback_store/generation.rs checkpoint",
      "elohim/epr-rea/src/feedback_store/generation.rs contents",
      "elohim/epr-rea/src/feedback_store/generation.rs fault",
      "elohim/epr-rea/src/feedback_store/generation.rs fault"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Missing capacity/checkpoint; invalid version/slot/hash/size/termination; nonregular or oversized file; encode/decode/IO/test-injected StorageFull.",
    "texts": [
      "checkpoint is not an object",
      "unsupported or corrupt feedback checkpoint",
      "version-pinned capacity binding required",
      "feedback file is not regular or exceeds declared allowance",
      "capacity format not initialized; run migrate --legacy-writers-quiesced after stopping old writers",
      "feedback generation integrity mismatch; no reclamation permitted",
      "unterminated feedback generation"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal.",
      "[paraphrase, not the code's text] std::io::ErrorKind::StorageFull, raised by test fault injection; other create/write/sync/remove IO errors are propagated"
    ],
    "reason": "No checkpoint, raw bytes, filesystem or failure injection state. No life depends on these preconditions."
  },
  {
    "id": "G2",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs accounting"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Unknown/nonregular managed files, malformed signal, overflow, footprint over total/control bounds.",
    "texts": [
      "unknown feedback-owned filesystem entry; accounting unmeasured",
      "unknown feedback-owned file; explicit review required",
      "capacity signal state corrupt; measurement unknown",
      "accounting overflow",
      "feedback legacy/control path is not a regular file",
      "managed feedback footprint exceeds resolved capacity; no implicit enlargement"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "Model bytes measure retained records only, not managed filesystem/control bytes; no life depends on these inputs."
  },
  {
    "id": "G3",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs flow_refs",
      "elohim/epr-rea/src/feedback_store/generation.rs selection",
      "elohim/epr-rea/src/feedback_store/retention.rs select"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Flow log unavailable/undecodable, serialization failure, or downstream capacity/decode failure.",
    "texts": [
      "native reference information unavailable: {e}"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "Model has explicit readable flow refs and JSON records; selection semantics themselves are modelled by reclaim faults, but these error paths lack raw bytes/IO."
  },
  {
    "id": "G4",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs capacity",
      "elohim/epr-rea/src/feedback_store/generation.rs capacity",
      "elohim/epr-rea/src/feedback_store/generation.rs reclaim",
      "elohim/epr-rea/src/feedback_store/generation.rs migrate",
      "elohim/epr-rea/src/feedback_store/generation.rs initialize",
      "elohim/epr-rea/src/feedback_store/generation.rs prepare_generation",
      "elohim/epr-rea/src/feedback_store/generation.rs report",
      "elohim/epr-rea/src/feedback_store/generation.rs receipt"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Existing or raced legacy state on first use; quiescence flag absent; missing native reference log with legacy data; invalid policy CID/bound; delegated recovery/report/selection/commit/observe failures.",
    "texts": [
      "version-pinned capacity binding required",
      "migration requires --legacy-writers-quiesced",
      "existing feedback needs inspection and explicit offline migration",
      "legacy writer raced feedback initialization",
      "legacy evidence has no native reference log; restore reference information before migration",
      "invalid policy CID"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "No migration act, quiescence, native policy CID or physical capacity. Reclaim selection and receipts are modelled, but no life claims these refusal inputs."
  },
  {
    "id": "G5",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs append",
      "elohim/epr-rea/src/feedback_store.rs append_protected"
    ],
    "status": "MODELLED",
    "condition": "Source retry differs after time normalization, or retry adds protection.",
    "texts": [
      "source identity already retained with different evidence",
      "retry cannot change retained protection; author a protection evidence link"
    ],
    "notes": [],
    "reason": "Every life also probes the protection refusal.",
    "model": "append/probeAdmission",
    "faults": [
      "accept-conflict",
      "retry-protection"
    ]
  },
  {
    "id": "G6",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs append"
    ],
    "status": "MODELLED",
    "condition": "Capacity writer has no initialized state.json.",
    "texts": [
      "feedback capacity format requires explicit migrate --legacy-writers-quiesced"
    ],
    "notes": [],
    "reason": "The admission migrated flag represents initialization only, not journal integrity.",
    "model": "append/probeAdmission",
    "faults": [
      "capacity-format"
    ]
  },
  {
    "id": "G9",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs append"
    ],
    "status": "MODELLED",
    "condition": "Record exceeds recordBytes; survivors plus incoming line exceed activeBytes; automatic reclaim and rejection checkpoint may mutate even on refusal.",
    "texts": [
      "feedback record retention limit; retained evidence preserved",
      "feedback store retention limit; protected evidence preserved"
    ],
    "notes": [],
    "reason": "Completed capacity commands return symbolic checkpoint state, including committed refusal effects; selection is current-code, never prospective fulfilment.",
    "model": "driven on the real store for 8 of 10 lives; modelled from the code for the rest: capacity-spool-refusal (no drain adapter); refused-after-reclaim-then-retried (steps 1–6 driven; step 7 requires advancing the native clock). Capacity signal observations are driven on the real store for oversized-retry, automatic-reclaim-fits, reclaim-then-refuse, refusal-then-smaller-success, incoming-reference-survives, exact-fit-held-retry, near-bound-success-reclaims, reset-target-leaves-eligible, and steps 1–6 of refused-after-reclaim-then-retried; RECORD refusal leaves the latch unchanged, STORE refusal and new append observe, with file evidence limited to latch transitions (unchanged state does not prove no observation).",
    "faults": capacityFaults.map(([id]) => id)
  },
  {
    "id": "G7",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs commit",
      "elohim/epr-rea/src/feedback_store/generation.rs recover",
      "elohim/epr-rea/src/feedback_store/generation.rs finish"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Active/replacement or transaction reserve exceeded; corrupt/unjoined journal; changed legacy source; delegated integrity/IO failures.",
    "texts": [
      "replacement generation exceeds declared reserve",
      "insufficient declared transaction reserve; evidence preserved",
      "unsupported or corrupt feedback transaction",
      "legacy migration source changed",
      "feedback transaction does not join active checkpoint",
      "legacy source changed during cutover"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "Symbolic completed checkpoints do not represent interrupted writes or recovery. Native generation.rs tests feedback_crash_and_disk_full_at_every_transition_preserve_acknowledged_survivors and feedback_compaction_faults_keep_protected_records_and_recover_receipts cover transition faults, protected survivors and receipt recovery; no life depends on those inputs."
  },
  {
    "id": "G8",
    "functions": [
      "elohim/epr-rea/src/feedback_store/generation.rs observe"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Signal reserve unavailable; latch open/observe/durability failure.",
    "texts": [
      "capacity signal control reserve unavailable"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal.",
      "Latch EprError.to_string() or take_durability_warning() text (InvalidFeedback)"
    ],
    "reason": "No latch state; can refuse reclaim or rejection path, but successful append explicitly swallows postcommit signal failure. No life depends on signals."
  },
  {
    "id": "C1",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/mod.rs run",
      "elohim/eprfs/epr-cli/src/feedback/mod.rs options",
      "elohim/eprfs/epr-cli/src/feedback/mod.rs required"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Invalid/duplicate/unknown/missing options; invalid JSON/CID/enum/numeric input; missing spool directory; calls downstream command entrance.",
    "texts": [
      "unknown feedback option",
      "local policy does not allow automatic Brit feedback",
      "--readings applies only to triage",
      "--producer-view requires triage --readings",
      "triage --readings accepts only --root, --json and --producer-view",
      "--brit and --recorder-only apply only to qualify",
      "duplicate option",
      "expected named option",
      "option requires value: --{key}",
      "--{key} required",
      "no spool directory: set XDG_STATE_HOME or HOME to an absolute path, or pass --dir",
      "unknown feedback command: {command}"
    ],
    "notes": [
      "--{key} required [the code's format string; key is the option's name]",
      "Propagated JSON/CID/enum/parser and called write-entrance errors. Read-only measure/show/triage errors do not refuse writes."
    ],
    "reason": "Lives supply typed store acts rather than argv/stdin/environment. All command cases are here (main.rs:18 dispatches); no separate feedback command implementation."
  },
  {
    "id": "C2",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/mod.rs load_policy",
      "elohim/eprfs/epr-cli/src/feedback/mod.rs policy_root",
      "elohim/eprfs/epr-cli/src/feedback/mod.rs input",
      "elohim/eprfs/epr-cli/src/feedback/capacity.rs resolve"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Policy/root unavailable or invalid, capacity registry resolution fails, stdin exceeds limit/read fails.",
    "texts": [
      "no contextual feedback policy; capture is unmeasured",
      "feedback input limit exceeded",
      "feedback capacity policy unavailable: {e}"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "No policy file, registry, cwd, environment or stdin bytes. No life depends on them."
  },
  {
    "id": "C3",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/mod.rs capture"
    ],
    "status": "NOT MODELLED",
    "condition": "Unregistered automatic adapter, unknown structured operation, invalid opaque invocation, outcome or elapsed-ms parse.",
    "texts": [
      "automatic producer requires a registered adapter",
      "unknown structured operation",
      "invocation must be an opaque alphanumeric token"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "This is the CLI adapter, not universal append: lives hand records directly (claim words need not be operation words). Adding those restrictions to append would reject legal evidence. No capture act exists; no life outcome depends on it."
  },
  {
    "id": "C4",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/claim.rs declared",
      "elohim/eprfs/epr-cli/src/feedback/claim.rs current_emitter",
      "elohim/eprfs/epr-cli/src/feedback/claim.rs capture",
      "elohim/eprfs/epr-cli/src/feedback/mod.rs capture_carry_grant_unverified"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Non-Unicode/invalid claim or emitter, invalid opaque invocation, missing options or invalid outcome; executable IO; downstream append refuses.",
    "texts": [
      "EPR_FEEDBACK_CLAIM is not a claim id",
      "EPR_FEEDBACK_CLAIM must be <producer>/<name>[:<param>] in lowercase \\\n             letters, digits and '-' (param may add '.'), at most 128 characters",
      "EPR_BIN_RECORD is not Unicode",
      "EPR_BIN_RECORD is not a valid emitter identity",
      "invocation must be an opaque alphanumeric token"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "No claim/carry-grant command or env/executable data. Invalid optional emitter is dropped, not refused. No life depends on this adapter."
  },
  {
    "id": "C5",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/genesis.rs identity",
      "elohim/eprfs/epr-cli/src/feedback/genesis.rs count",
      "elohim/eprfs/epr-cli/src/feedback/genesis.rs ingest"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Malformed report/run/time/findings/summary/fingerprint/source/severity/count/declared concern; zero finding count; skipped exceeds pending; CID or append failure.",
    "texts": [
      "invalid Genesis count: {key}",
      "Genesis runId required",
      "Genesis generatedAt required",
      "Genesis findings required",
      "Genesis summary.byConcern required",
      "Genesis report must be an object",
      "Genesis finding fingerprint required",
      "Genesis finding source required",
      "unknown Genesis finding source",
      "Genesis finding severity required",
      "unknown Genesis severity",
      "Genesis finding count must be positive",
      "invalid declared concern",
      "Genesis skipped must remain a subset of pending"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "No raw Genesis report/rollups; occurrence count is independently guarded at append. No ingest act or life depends on adapter parsing."
  },
  {
    "id": "C6",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/response.rs check_commitment"
    ],
    "status": "NOT MODELLED",
    "condition": "No native flow store or requested commitment not present.",
    "texts": [
      "waiting: no existing development commitments",
      "waiting: commitment is not in the existing flow store"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "CLI link/record/repair require a real Commitment. Model link is store.append, which permits external commitment addresses; fulfilment events do not establish native Commitment existence. Applying the CLI rule there would be false. No life calls CLI link."
  },
  {
    "id": "C11",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/response.rs propose"
    ],
    "status": "NOT MODELLED",
    "condition": "The policy's response is report-only or it refuses deliberate evidence; the named occurrence is not in the feedback store; a repair proposal already exists for the occurrence.",
    "texts": [
      "policy does not allow deliberate repair proposals",
      "occurrence not found",
      "repair proposal already exists for this occurrence; inspect it before proposing again"
    ],
    "notes": [],
    "reason": "The `epr feedback propose` verb writes, though not to the feedback store: it appends an REA Intent to the flow store. The model is of the feedback store and has no propose act; no life proposes, and no life's outcome depends on a proposal. Listed so that this table names every feedback command that can refuse a write, whichever store it writes."
  },
  {
    "id": "C7",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/repair.rs handoff"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Policy lacks repair delegation; contract outside workspace/oversize/not local-delivery/missing commitment or intent/not satisfying intent; unsupported runtime; parse/IO/commitment/append errors.",
    "texts": [
      "waiting: contextual policy does not delegate repair",
      "waiting: repair contract must belong to this workspace",
      "repair contract exceeds input limit",
      "waiting: feedback handoff requires explicit local-delivery mode",
      "waiting: contract commitment absent",
      "waiting: contract intent absent",
      "waiting: contract does not name the commitment's intent",
      "unsupported shift runtime",
      "waiting: native shift admission exited {:?}: {}"
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal."
    ],
    "reason": "No handoff contract/runtime/authority data. Native shift failure happens AFTER the link write and is not rollback. No life invokes handoff."
  },
  {
    "id": "C8",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/spool.rs scan",
      "elohim/eprfs/epr-cli/src/feedback/spool.rs read_bounded",
      "elohim/eprfs/epr-cli/src/feedback/spool.rs parse"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Directory IO; unreadable/nonregular/oversize note; invalid JSON/version/cause/claim/time/64-hex session.",
    "texts": [],
    "notes": [
      "[paraphrase, not the code's text] scan propagates directory IO errors; drain prefixes them with the format string spool unreadable: {}: {error}",
      "read_bounded/parse: None, counted skipped, no error text"
    ],
    "reason": "Model drain starts with a supplied record, not a raw note. parse/read_bounded return None and skip (no textual error); scan propagates IO. No life asserts parser acceptance."
  },
  {
    "id": "C9",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/spool.rs drain",
      "elohim/eprfs/epr-cli/src/feedback/spool.rs drain_with_remove"
    ],
    "status": "MODELLED",
    "condition": "Store append refuses; note remains; successful append precedes attempted removal.",
    "texts": [
      "spool unreadable: {}: {error}"
    ],
    "notes": [
      "{path}: {store error}; store errors listed in S2/S3/G5",
      "spool unreadable: {}: {error} [the code's format string; the first slot is the directory] (C8, not modelled)"
    ],
    "reason": "Wrapper prefixes native errors with the path; model reports bare store error. Scan/parser errors are C8; removal errors occur after write, do not refuse it.",
    "model": "apply drain/probeAdmission/probeReferences",
    "faults": [
      "remove-before-append",
      "admission-producer",
      "unheld-drain"
    ]
  },
  {
    "id": "C10",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs run",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs qualify",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs executable",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs prepare",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs invoke",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs feedback",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs brit",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs check_outcomes",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs check_private_bytes",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs check_proposal",
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs check_triage"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Qualification prerequisites/options/policy/executable/fixture/process bounds fail, or earlier probe results fail checks before later fixture writes.",
    "texts": [
      "feedback qualification did not pass",
      "Choose exactly one of --brit PATH or --recorder-only.",
      "Unsupported qualification option.",
      "Contextual feedback policy is unavailable; capture is unmeasured.",
      "Contextual feedback policy or capacity binding is invalid.",
      "Contextual policy does not authorize automatic feedback capture.",
      "Contextual policy does not enable Brit's feedback producer.",
      "Contextual policy does not authorize feedback proposals.",
      "Version-pinned feedback capacity policy is required for qualification.",
      "Recorder executable is unavailable.",
      "Private qualification fixture could not be created.",
      "Reopening changed retained experiences.",
      "Proposal did not identify a native intent.",
      "Proposal improperly admitted repair.",
      "Recorder failure was not visible.",
      "Recorder failure altered retained evidence.",
      "Brit executable is unavailable; capture is unmeasured.",
      "Resolve Brit to its immutable executable before qualification; a launcher can change session pins.",
      "Private qualification fixture could not be prepared.",
      "Selected executable could not be started; coverage is unmeasured.",
      "Selected executable exceeded the qualification boundary; coverage is unmeasured.",
      "Recorder refused the required native feedback interface.",
      "Recorder returned an invalid native response.",
      "Brit did not preserve the expected command exit.",
      "The pair did not retain both command outcomes.",
      "Retained invocation correlation does not match.",
      "Retained command outcome does not match.",
      "Probe capture created a commitment or claimed recovery.",
      "Retained occurrence has no address.",
      "Retained evidence is unavailable.",
      "Retained evidence is unreadable.",
      "Automatic capture retained the private command argument.",
      "Native proposal evidence is unreadable.",
      "Native proposal did not produce exactly one intent scoped to the refused occurrence.",
      "Triage did not retain the measured occurrences.",
      "Feedback proposal improperly admitted repair."
    ],
    "notes": [
      "Propagated callee errors (including IO/Encode/Decode/CID where called); no swallowed error is a refusal.",
      "Retained evidence is unavailable. [two sites in check_private_bytes: the fixture's feedback directory in the device store fails to resolve (flow::plane::feedback_dir), or it resolves and cannot be read]"
    ],
    "reason": "Qualification writes only a private temporary fixture, never the real store. Included for completeness; no life has qualification process/fixture inputs. failed/absent construct errors, command constructs Command (neither returns an error)."
  },
  {
    "id": "C12",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/qualify.rs commit_fixture"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "Pair qualification only: git cannot make the private fixture a repository with one commit (git absent, or `init` or the empty commit exits non-zero), so Brit's pinned probes have no born repository to run in. The witness is skipped, never passed.",
    "texts": [
      "Git could not be run; coverage is unmeasured.",
      "Git could not commit the private qualification repository; coverage is unmeasured."
    ],
    "notes": [
      "Backlog row 170: brit-cli/tests/feedback.rs pins `status --no-write` and `log --unknown-secret-option` in a repository with a commit; an unborn one is pinned only from brit 0.3.19."
    ],
    "reason": "The refused write is git's, into the private temporary qualification fixture, before any feedback is captured; it never reaches the feedback store. The model has no qualification act and no git, and no life's outcome depends on a qualification fixture, as for C10."
  },
  {
    "id": "C13",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/summary.rs collect",
      "elohim/eprfs/epr-cli/src/feedback/summary.rs event",
      "elohim/eprfs/epr-cli/src/feedback/summary.rs publish"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "A missing or mismatched release, unavailable spool, invalid summary or exhausted revision prevents publication to the peer flow ledger.",
    "texts": [
      "no release", "wrong Brit release", "unknown Brit version", "missing landing",
      "no spool", "unknown emitter", "invalid feedback summary", "revision exhausted"
    ],
    "notes": [
      "Read, encoding and append errors propagate. Consent and shape checks can skip publication. Invalid prior events are ignored by latest. The peer report only reads."
    ],
    "reason": "The private store model has no peer ledger. Publishing appends only flow events and leaves feedback and waiting notes intact. No modelled life depends on publication."
  },
  {
    "id": "C14",
    "functions": [
      "elohim/eprfs/epr-cli/src/feedback/deferred.rs occurrence",
      "elohim/eprfs/epr-cli/src/feedback/deferred.rs drain"
    ],
    "status": "NOT REPRESENTABLE",
    "condition": "No local state directory, unreadable queue, wrong checkout, malformed observation or conflicting invocation. A store refusal leaves the original pending.",
    "texts": ["no deferred directory"],
    "notes": ["IO and append failures propagate. Unmatched, changed and invalid files stay in place. Removal happens only after the store holds the observation."],
    "reason": "The model has no per-device deferred files. The ordinary automatic append rules still govern admission."
  }
];
// Lexical refusal-site pattern, across the whole file (including helpers/tests).
// Each match counts once; ok_or_else is one token, not also an ok_or match.
// ?-propagation is not counted: a propagated error is another function's refusal,
// counted where it is raised. This is a sweep alarm, not a Rust control-flow parser.
const refusalSitePattern = /\b(?:invalid\s*\(|Err\s*\(|ok_or(?:_else)?\b|bail!|ensure!)|"waiting:/g;
// Counts and text occurrences are taken over a file's production part: everything before its test
// module, `#[cfg(test)]` followed by `mod tests`. An edit to a file's tests then moves no count. The
// cut is NOT at the first `#[cfg(test)]`: generation.rs has inline `#[cfg(test)]` fault-injection
// blocks near its top that are part of the write path's source.
const productionPart = source => {
  const at = source.search(/#\[cfg\(test\)\]\s*mod tests\b/);
  return at < 0 ? source : source.slice(0, at);
};
const occurrences = (source, quote) => {
  let count = 0;
  for (let at = source.indexOf(quote); at >= 0; at = source.indexOf(quote, at + 1)) count++;
  return count;
};
// A file excluded from the sweep because it refuses no write must contain no write call at all, so a
// write arriving there is caught without a new read error turning this test red.
const writeCallPattern = /\.append\s*\(|\bappend_protected\s*\(|\bfs::write\b|\bremove_file\b|\btx\.append\b/;
const refusalSiteCounts = {
  "elohim/epr-rea/src/feedback_store.rs": 25,
  "elohim/epr-rea/src/feedback_store/generation.rs": 39,
  "elohim/epr-rea/src/feedback_store/retention.rs": 0,
  "elohim/epr-rea/src/feedback.rs": 5,
  "elohim/eprfs/epr-cli/src/feedback/capacity.rs": 3,
  "elohim/eprfs/epr-cli/src/feedback/claim.rs": 3,
  "elohim/eprfs/epr-cli/src/feedback/deferred.rs": 4,
  "elohim/eprfs/epr-cli/src/feedback/genesis.rs": 14,
  "elohim/eprfs/epr-cli/src/feedback/mod.rs": 23,
  "elohim/eprfs/epr-cli/src/feedback/qualify.rs": 30,
  "elohim/eprfs/epr-cli/src/feedback/repair.rs": 16,
  "elohim/eprfs/epr-cli/src/feedback/response.rs": 8,
  "elohim/eprfs/epr-cli/src/feedback/spool.rs": 10,
  "elohim/eprfs/epr-cli/src/feedback/summary.rs": 21
};
const refusalTextCounts = {
  "G5": {
    "source identity already retained with different evidence": 2
  },
  "C1": {
    "unknown feedback option": 2,
    "duplicate option": 2
  },
  "C4": {
    "invocation must be an opaque alphanumeric token": 2
  },
  "C10": {
    "Contextual feedback policy is unavailable; capture is unmeasured.": 2,
    "Brit executable is unavailable; capture is unmeasured.": 3,
    "Retained evidence is unavailable.": 2,
    "Retained evidence is unreadable.": 2
  }
};
const refusalExclusions = {
  'judge.rs': 'No write refusal: reads and judges.',
  'readings.rs': 'No write refusal: reads and judges.',
};
function assertRefusalRow(row, readSource) {
  const sources = new Map();
  for (const location of row.functions) {
    const [, path, name] = location.match(/^(.*) (\w+)$/);
    const source = readSource(path);
    sources.set(path, source);
    assert.match(source, new RegExp(`\\bfn ${name}\\b`), `${row.id}: ${path}: missing fn ${name}`);
  }
  // Each searched text occurs a pinned number of times across its row's files (once, unless
  // refusalTextCounts says otherwise), so removing one of two sites of the same text is caught.
  for (const quote of row.texts) {
    const found = [...sources.values()].reduce((n, source) => n + occurrences(productionPart(source), quote), 0);
    assert.equal(found, refusalTextCounts[row.id]?.[quote] ?? 1, `${row.id}: occurrences of error text changed: ${quote}`);
  }
}
function assertRefusalCount(source, count, path) {
  assert.equal([...productionPart(source).matchAll(refusalSitePattern)].length, count,
    `${path}: refusal count changed; redo refusal sweep`);
}
function assertModelledQuote(source, quote, path) {
  assert.ok(quote.length > 0);
  let count = 0;
  for (let at = source.indexOf(quote); at >= 0; at = source.indexOf(quote, at + 1)) count++;
  assert.equal(count, 1, `${path}: modelled quote must occur exactly once: ${quote}`);
}
// Not pinned, on purpose: elohim/eprfs/epr-cli/src/main.rs. It only hands the `feedback` subcommand to
// feedback::run (mod.rs), no row of the table names a function in it, and every lane edits it: a pin
// there would refuse unrelated work. A new feedback module is caught by the directory comparison.
// This form no longer catches a changed condition whose text is not a modelled quote,
// a swap that keeps the count, a refusal arriving by ?, or a refusal moved between
// functions of one file. These gaps are on rows no life's outcome rests on; the
// modelled rule quotes remain required exactly once.
test('write-refusal inventory is source-pinned and every modelled row names a killed fault', () => {
  const ids = new Set();
  for (const row of refusalInventory) {
    assert.ok(!ids.has(row.id)); ids.add(row.id);
    assert.ok(row.condition && (row.texts.length || row.notes.length) && row.reason && row.functions.length);
    assert.ok(['MODELLED', 'NOT REPRESENTABLE', 'NOT MODELLED'].includes(row.status));
    assertRefusalRow(row, text);
    if (row.status === 'MODELLED') {
      assert.ok(row.model && row.faults.length);
      for (const fault of row.faults) assert.ok(faults.some(([id]) => id === fault), `${row.id}: missing fault ${fault}`);
    }
  }
  assert.deepEqual(readdirSync(resolve(root, 'elohim/eprfs/epr-cli/src/feedback')).filter(p => p.endsWith('.rs')).sort(),
    [...Object.keys(refusalSiteCounts).filter(p => p.startsWith('elohim/eprfs/epr-cli/src/feedback/')).map(p => p.split('/').at(-1)),
      ...Object.keys(refusalExclusions)].sort(),
    'new feedback module requires a refusal sweep');
  for (const [path, count] of Object.entries(refusalSiteCounts))
    assertRefusalCount(text(path), count, path);
  for (const name of Object.keys(refusalExclusions))
    assert.doesNotMatch(productionPart(text(`elohim/eprfs/epr-cli/src/feedback/${name}`)), writeCallPattern,
      `${name}: an excluded file now holds a write call; give it a row and a count`);
});

test('a judge step must state a reading or explain its absence', () => {
  const life = copy(lives.find(l => l.name === 'kept-only-author-closes'));
  delete life.steps[0].reading;
  assert.throws(() => replay(life), /state a reading or why/);
  life.steps[0].reading = 'open';
  life.steps[1].reading = 'closed';
  assert.throws(() => replay(life), /judge reading/);
  delete life.steps[1].reading;
  life.steps[1].readingNote = ' ';
  assert.throws(() => replay(life), /state a reading or why/);
});

test('tie-only represented-count position preserves the native positive count boundary', () => {
  const question = undecided.find(u => u.id === 'released-tie-zero-dropped-count');
  assert.equal(question.position.option, 'represented-count-separate-dropped');
  // The selected position does not relax admission. Even a zero-drop aggregate or
  // note has a positive represented count; zero count remains refused by the store.
  const base = copy(lives.flatMap(l => l.steps).find(step =>
    step.act.type === 'append' && step.act.entry?.record.kind === 'occurrence' &&
    !step.error).act.entry);
  for (const run of ['compacted', 'retired']) {
    const entry = copy(base);
    entry.record.source.run = run;
    entry.record.count = 0;
    entry.automatic = false;
    const store = start(), before = read(store);
    assert.throws(() => apply(store, { type: 'append', entry }),
      { message: 'invalid occurrence or producer outside policy' });
    assert.deepEqual(read(store), before);
  }
});

test('designer step count', t => {
  assert.equal(lives.length, 79);
  assert.equal(lives.flatMap(l => l.steps).length, 355);
  t.diagnostic(`faults: ${faults.length}`);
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
    const provisional = [...new Set(life.steps.flatMap(s => (s.provisional ?? []).map(p => p.source)))];
    if (provisional.length) {
      fixture.notDriven.push({ name: life.name, drivenSteps: 0,
        notDriven: { step: 1, reason: `Provisional, awaiting the steward: ${provisional.join(', ')}. Leave this life out of the Rust port.` } });
      continue;
    }
    let s = start(life), stop;
    if (life.name === 'capacity-spool-refusal') {
      fixture.notDriven.push({ name: life.name, capacity: copy(life.capacity), drivenSteps: 0,
        notDriven: { step: 2, reason: 'Drain requires a native spool parsing/removal adapter; this leg does not drive drain.' } });
      continue;
    }
    const clocks = [...new Set(life.steps.filter(s => s.act.type === 'reclaim').map(s => s.act.at))];
    if (clocks.length > 1) {
      fixture.notDriven.push({ name: life.name, drivenSteps: 0,
        notDriven: { step: 1, reason: `Different reclaim clocks (${clocks.join(', ')}); the real clock cannot move between them.` } });
      continue;
    }
    const reclaimDay = life.capacity ? life.steps[0].act.at : (clocks[0] ?? 0);
    const ordinals = new Map(), steps = [];
    const ref = value => ordinals.has(value) ? { ordinal: ordinals.get(value) } : { external: value };
    const record = r => {
      const out = copy(r);
      if ('observed_at' in out) { out.observedAt = out.observed_at; delete out.observed_at; }
      if ('duration_ms' in out) { out.durationMs = out.duration_ms; delete out.duration_ms; }
      for (const key of ['occurrence', 'evidence', 'commitment']) if (key in out) out[key] = ref(out[key]);
      if (out.occurrences) out.occurrences = out.occurrences.map(ref);
      const detailRefs = v => typeof v === 'string' && ordinals.has(v) ? ref(v)
        : Array.isArray(v) ? v.map(detailRefs)
          : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, detailRefs(x)])) : v;
      if (life.capacity) out.detail = detailRefs(out.detail);
      out.kind = { 'evidence-link': 'evidenceLink', 'commitment-link': 'commitmentLink' }[out.kind] ?? out.kind;
      return out;
    };
    for (const [i, step] of life.steps.entries()) {
      const a = step.act, e = a.entry, r = e?.record;
      let reason;
      if (life.capacity && a.at !== reclaimDay) reason = `Step ${i + 1} needs day ${a.at} after day ${reclaimDay}; the public store uses Utc::now and has no clock injection.`;
      else if (step.by !== 'code') reason = `The first ${step.by} step is outside the code-fixed prefix.`;
      else if (a.type === 'drain') reason = 'The model supplies an admitted record and a removal switch, but native drain parses a 64-hex session note and owns file removal.';
      else if (e?.automatic && r.message != null) reason = 'Native append refuses automatic narrative capture before the admitted-record model runs.';
      else if (e) {
        const actualRefs = ['occurrence', 'evidence', 'commitment'].filter(k => k in r).map(k => r[k]);
        actualRefs.push(...(r.occurrences ?? []));
        if (life.capacity) {
          const collect = v => { if (typeof v === 'string' && ordinals.has(v)) actualRefs.push(v);
            else if (v && typeof v === 'object') Object.values(v).forEach(collect); };
          collect(r.detail);
        }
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
      const observationsBefore = s.capacity?.observations;
      let result;
      { const next = expectedAct(s, step, null, life.name); s = next.store; result = next.result; }
      assert.deepEqual(read(s), step.holds, `${life.name} step ${i + 1}: projected oracle`);
      let returned = null;
      if (e && !step.error) {
        const isNew = !before.includes(result);
        if (!ordinals.has(result)) ordinals.set(result, ordinals.size + 1);
        returned = { ordinal: ordinals.get(result), new: isNew };
      }
      const act = e ? { type: a.type === 'append-current-store' ? 'append' : a.type, entry: { policy: { ...copy(fixture.policy), id: e.policy },
        record: record(r), automatic: e.automatic, protected: !!e.protected,
        ...(life.capacity ? { bytes: e.bytes } : {}) } }
        : a.type === 'reclaim' ? copy(a) : { type: a.type };
      const ordinal = address => { assert.ok(ordinals.has(address), life.name); return ordinals.get(address); };
      steps.push({ step: i + 1, act, expected: { returned,
        refusal: step.error ? `invalid feedback: ${step.error}` : null,
        held: s.records.map(e => ordinal(e.address)), links: s.links.length, receipts: s.receipts.length,
        ...(life.capacity ? { capacityObservation: step.capacityObservations > observationsBefore ? 'observed' : 'not observed',
          retainedBytes: step.checkpoint.bytes,
          rejectedCapture: Number(step.checkpoint.rejectedCapture),
          receiptFields: step.checkpoint.receipts.map(receipt => ({
            beforeBytes: receipt.beforeBytes, afterBytes: receipt.afterBytes, removedRecords: receipt.removedRecords,
            before: JSON.parse(receipt.beforeDigest.slice('address:'.length)).map(ordinal),
            after: JSON.parse(receipt.afterDigest.slice('address:'.length)).map(ordinal),
          })) } : {}),
        ...(a.type === 'reclaim' ? { selected: before.filter(id => !s.records.some(e => e.address === id)).map(ordinal) } : {}) } });
    }
    const row = { name: life.name, reclaimDay, drivenSteps: steps.length, steps,
      ...(life.capacity ? { capacity: copy(life.capacity), sizing: 'pad-detail-to-exact-entry-line-bytes' } : {}) };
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
test('capacity projection drives eight complete lives and pins both remaining boundaries and G9', () => {
  const fixture = projectStoreLives();
  const driven = fixture.driven.filter(l => l.capacity);
  assert.equal(driven.length, 8);
  assert.deepEqual(driven.map(l => l.name).sort(), [
    'oversized-retry', 'automatic-reclaim-fits', 'reclaim-then-refuse',
    'refusal-then-smaller-success', 'incoming-reference-survives', 'exact-fit-held-retry',
    'near-bound-success-reclaims', 'reset-target-leaves-eligible',
  ].sort());
  assert.deepEqual(fixture.partlyDriven.filter(l => l.capacity).map(l => [l.name, l.drivenSteps, l.notDriven.step]),
    [['refused-after-reclaim-then-retried', 6, 7]]);
  assert.deepEqual(fixture.notDriven.filter(l => l.capacity).map(l => l.name), ['capacity-spool-refusal']);
  const g9 = refusalInventory.find(r => r.id === 'G9');
  assert.ok(g9.model.includes(`driven on the real store for ${driven.length} of 10 lives; modelled from the code for the rest`));
  assert.ok(g9.model.includes('Capacity signal observations are driven on the real store'));
  for (const life of driven) assert.ok(g9.model.includes(life.name));
  for (const life of [...fixture.partlyDriven, ...fixture.notDriven].filter(l => l.capacity))
    assert.ok(g9.model.includes(life.name));
  for (const life of [...driven, ...fixture.partlyDriven.filter(l => l.capacity)]) {
    assert.equal(life.sizing, 'pad-detail-to-exact-entry-line-bytes');
    for (const step of life.steps) {
      const source = lives.find(l => l.name === life.name).steps[step.step - 1];
      const previous = step.step === 1 ? 0 : lives.find(l => l.name === life.name).steps[step.step - 2].capacityObservations;
      assert.equal(step.expected.capacityObservation, source.capacityObservations > previous ? 'observed' : 'not observed');
      assert.equal(step.expected.retainedBytes, source.checkpoint.bytes);
      assert.equal(step.expected.rejectedCapture, Number(source.checkpoint.rejectedCapture));
      assert.equal(step.expected.receiptFields.length, source.checkpoint.receipts.length);
      if (step.act.entry) assert.equal(step.act.entry.bytes, source.act.entry.bytes);
    }
  }
});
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
      for (const match of prose.matchAll(/\b(?:record|report|authored|captured|tied|session|run|occurrence) ([A-Z])\b|\b([A-Z]) and its closing Interpretation\b/g)) {
        const label = match[1] ?? match[2];
        assert.ok(labels.has(label), `${life.name} step ${i}: record label ${label} has no source.run`);
      }
}
test('explicit prose record labels name a run in their own life', () => {
  for (const life of lives) checkRecordLabels(life);
  const copied = copy(lives.find(l => l.name === 'fulfilled-tied-with-captured-neighbor'));
  copied.steps[4].readingNote = 'Store compacts only C; K and its closing Interpretation remain.';
  assert.throws(() => checkRecordLabels(copied), /record label K has no source.run/);
  for (const noun of ['session', 'run', 'occurrence']) {
    copied.steps[4].readingNote = `${noun} K`;
    assert.throws(() => checkRecordLabels(copied), /record label K has no source.run/);
  }
});
test('reads recheck interpretation and release-link occurrence targets', () => {
  const held = replay(lives.find(l => l.name === 'two-session-count'));
  for (const field of ['interpretations', 'releaseLinks']) {
    const corrupt = copy(held);
    const r = corrupt[field][0].record;
    if (field === 'interpretations') r.occurrences.push('address:unheld');
    else r.occurrence = 'address:unheld';
    assert.throws(() => read(corrupt), { message: 'occurrence reference is not retained' });
  }
});

// Reviewer-input snapshot: aggregate indices in creation order, before the cure.
// Kept as data so the comparison below recomputes actual creation, never held-membership.
const reviewedCompactions = [
  [
    "release-compaction",
    7,
    [
      0
    ],
    0
  ],
  [
    "archival-note",
    7,
    [
      0
    ],
    0
  ],
  [
    "captured-pass-stays",
    3,
    [
      0
    ],
    0
  ],
  [
    "two-session-count",
    3,
    [
      0
    ],
    0
  ],
  [
    "natural-retirement",
    3,
    [
      0
    ],
    0
  ],
  [
    "retirement-needs-read-back",
    2,
    [
      0
    ],
    0
  ],
  [
    "batch-compaction-retry",
    3,
    [
      0
    ],
    0
  ],
  [
    "batch-compaction-retry",
    4,
    [
      0
    ],
    0
  ],
  [
    "late-batch-appends",
    3,
    [
      0
    ],
    0
  ],
  [
    "late-batch-appends",
    5,
    [
      0
    ],
    0
  ],
  [
    "two-batch-natural-retirement",
    3,
    [
      0
    ],
    0
  ],
  [
    "two-batch-natural-retirement",
    5,
    [
      0
    ],
    0
  ],
  [
    "late-batch-after-note",
    3,
    [
      0
    ],
    0
  ],
  [
    "late-batch-after-note",
    7,
    [
      0
    ],
    0
  ],
  [
    "same-batch-held-aggregate",
    3,
    [
      0
    ],
    0
  ],
  [
    "same-batch-held-aggregate",
    6,
    [
      0
    ],
    0
  ],
  [
    "move-with-new-batch",
    3,
    [
      0
    ],
    0
  ],
  [
    "move-with-new-batch",
    5,
    [
      0
    ],
    0
  ],
  [
    "move-without-covered-record",
    3,
    [
      0
    ],
    0
  ],
  [
    "move-without-covered-record",
    4,
    [
      0
    ],
    0
  ],
  [
    "second-life-retirement",
    3,
    [
      0
    ],
    0
  ],
  [
    "second-life-retirement",
    7,
    [
      0
    ],
    40
  ],
  [
    "move-after-note-without-covered-record",
    3,
    [
      0
    ],
    0
  ],
  [
    "move-after-note-without-covered-record",
    6,
    [
      0
    ],
    40
  ],
  [
    "compaction-changed-entry-time",
    3,
    [
      0
    ],
    0
  ],
  [
    "compaction-changed-entry-time",
    4,
    [
      0
    ],
    10
  ],
  [
    "kept-and-covered-close-cure-compact",
    6,
    [
      0
    ],
    4
  ],
  [
    "fulfilled-tied-with-captured-neighbor",
    5,
    [
      0
    ],
    4
  ]
];

test('reviewed 28 handed interpretations: 13 did not name the aggregates their act created', t => {
  const mismatches = [], dateMismatches = [], cases = { creates: 0, moves: 0, retry: 0 };
  for (const [name, number, indices, at] of reviewedCompactions) {
    const life = lives.find(l => l.name === name), step = life.steps[number - 1];
    const s = number === 1 ? start() : copy(life.steps[number - 2].holds);
    flow.set(s, life.steps.slice(0, number - 1).filter(step => step.act.type === 'fulfil').map(step => step.act.flowEvent));
    const result = compareCompaction(s, step.act);
    assert.ok(result, `${name} ${number}: comparison reached the actual creation`);
    const original = indices.map(i => address(result.aggregates[i]));
    if (canonical(original.slice().sort()) !== canonical(result.created.slice().sort())) mismatches.push(`${name} ${number}`);
    if (at !== (step.act.at ?? s.clock)) dateMismatches.push(`${name} ${number}`);
    cases[result.created.length ? 'creates' : result.targets.length ? 'moves' : 'retry']++;
  }
  assert.equal(reviewedCompactions.length, 28);
  assert.deepEqual(mismatches, [
    'release-compaction 7', 'archival-note 7', 'natural-retirement 3',
    'batch-compaction-retry 4', 'late-batch-appends 5', 'two-batch-natural-retirement 5',
    'late-batch-after-note 7', 'same-batch-held-aggregate 6', 'move-with-new-batch 5',
    'move-without-covered-record 4', 'second-life-retirement 7',
    'move-after-note-without-covered-record 6', 'compaction-changed-entry-time 4',
  ]);
  assert.deepEqual(dateMismatches, ['late-batch-after-note 7', 'compaction-changed-entry-time 4', 'fulfilled-tied-with-captured-neighbor 5']);
  t.diagnostic(`reviewed ${reviewedCompactions.length}; creation mismatches ${mismatches.length}; cases ${JSON.stringify(cases)}; date mismatches ${dateMismatches.length}`);
});


test('capacity rejection saturates at u64::MAX without mutating its input', () => {
  const life = lives.find(l => l.name === 'oversized-retry');
  const s = start(life);
  s.capacity.checkpoint.rejectedCapture = '18446744073709551615';
  const before = copy(s);
  const next = apply(s, life.steps[1].act);
  assert.equal(next.result.committed, true);
  assert.equal(next.store.capacity.checkpoint.rejectedCapture, '18446744073709551615');
  assert.equal(next.store.capacity.observations, 0);
  assert.deepEqual(s, before);
});

test('current-code selection never consumes fulfilment; prospective FC-12 remains separate', () => {
  const life = lives.find(l => l.name === 'fulfil-young-then-old');
  const current = { ...life, selectionMode: 'current-code' };
  let s = start(current);
  for (const step of life.steps) {
    if (step.act.type === 'reclaim') continue;
    s = expectedAct(s, step, null, life.name).store;
  }
  const held = s.records.map(e => e.address);
  const last = life.steps.filter(step => step.act.type === 'reclaim').at(-1).act;
  const after = apply(s, last).store;
  assert.deepEqual(after.records.map(e => e.address), held);
  assert.ok(replay(life).records.length < held.length);
});

test('future compaction partial effects carry the designer atomic-replacement position', () => {
  const question = undecided.find(q => q.id === 'compaction-partial-effect');
  assert.equal(question.whoDecides, 'designer, with a recommendation to the steward');
  assert.equal(question.position.option, 'atomic-replacement');
  assert.deepEqual(question.options.map(o => o.name),
    ['partial-effects-allowed', 'write-before-remove', 'atomic-replacement']);
  for (const key of ['answer', 'provisional', 'provisionalChoice']) assert.ok(!(key in question));
});


test('approaching the bound triggers automatic reclaim even when the incoming record fits', () => {
  const life = copy(lives.find(l => l.name === 'automatic-reclaim-fits'));
  life.capacity = { ...life.capacity, activeBytes: 16000, triggerPercent: 50, resetPercent: 40 };
  let s = start(life);
  for (const step of life.steps.slice(0, 2)) s = apply(s, step.act).store;
  assert.equal(bytes(s.records), 8000);
  assert.ok(bytes(s.records) + life.steps[2].act.entry.bytes < life.capacity.activeBytes);
  const after = apply(s, life.steps[2].act).store;
  assert.deepEqual(after.records.map(e => e.record.source.run), ['protected', 'incoming']);
  assert.equal(after.receipts.length, 1);
  // Explicit reclaim also commits a checkpoint only when it removes something.
  const explicit = apply(s, { type: 'reclaim', at: 20, ...life.capacity, target: 0 }).store;
  assert.equal(explicit.capacity.checkpoint.active, 1 - s.capacity.checkpoint.active);
  assert.equal(explicit.capacity.checkpoint.bytes, 4000);
  assert.deepEqual(explicit.capacity.checkpoint.receipts, explicit.receipts);
});

test('positioned sources name designer questions and steps declare their amendments', () => {
  for (const id of ['closed-precedence', 'closed-summary', 'stood-for-figures', 'reclaim-ends-watch', 'reclaimed-unit'])
    assert.ok(undecided.find(q => q.id === id)?.position, id);
  for (const life of lives) for (const step of life.steps) {
    assert.equal(step.provisional, undefined, life.name);
    for (const id of step.positions ?? []) {
      if (['closed-precedence', 'closed-summary', 'stood-for-figures', 'reclaim-ends-watch', 'reclaimed-unit', 'note-beside-later-aggregates', 'closed-with-cure-present'].includes(id)) {
        assert.equal(step.by, 'designer');
        assert.ok(step.amends);
      }
      assert.ok(undecided.find(q => q.id === id)?.position, id);
    }
    if (step.reading === 'closed') assert.ok(step.positions?.includes('closed-summary'), life.name);
    if (step.holds.aggregates.some(g => g.detail.dropped !== g.count))
      assert.ok(step.positions?.includes('stood-for-figures'), life.name);
  }
});
test('released-tie figures distinguish representation from removal in the reviewed steps', t => {
  for (const [name, steps, count, sessions, dropped, removedBytes] of [
    ['released-record-is-not-compacted', [4], 1, 1, 0, 0],
    ['fulfilled-tied-with-captured-neighbor', [5], 2, 2, 1, 10],
    ['reclaimed-unit-before-note', [4, 5], 1, 1, 0, 0],
  ]) for (const step of steps) {
    const aggregate = lives.find(l => l.name === name).steps[step - 1].holds.aggregates[0];
    assert.deepEqual([aggregate.count, aggregate.detail.sessions, aggregate.detail.dropped, aggregate.detail.bytes],
      [count, sessions, dropped, removedBytes]);
    t.diagnostic(`${name} step ${step}: count=${count}, sessions=${sessions}, dropped=${dropped}, bytes=${removedBytes}`);
  }
});

test('every held aggregate and note has native-admissible occurrence values', t => {
  let scanned = 0;
  for (const life of lives) for (const step of life.steps) {
    for (const record of [...step.holds.aggregates, ...step.holds.notes]) {
      assert.ok(Number.isSafeInteger(record.count) && record.count > 0);
      assert.ok(Number.isInteger(record.detail.dropped) && record.detail.dropped >= 0);
      admit({ record: { kind: 'occurrence', ...record }, automatic: false }, admissionPolicy);
      validateLinks(step.holds, { kind: 'occurrence', ...record });
      scanned++;
    }
  }
  t.diagnostic(`store aggregate/note scan: ${scanned} record snapshots; zero count: 0`);
});
