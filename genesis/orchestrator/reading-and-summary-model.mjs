import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Keep the mapping lazy, as in the schema test; importing this module reads no fixtures.
const mapping = () => JSON.parse(readFileSync(new URL(
  '../docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/reading-to-state.json', import.meta.url), 'utf8'));

// Decision 10 of the lifecycle design's section 16. Ruled by the steward on 2026-11-29: true
// (section 16, item 13). The other value stays, for the lives that show what was turned down.
// true: authored reports hold until closed; commitments hold until fulfilled.
// false retains the historical rejected posture for regression lives.
const KEPT_REPORT_HOLDS_A_CLAIM_OPEN = true;
export function read(f, closedPrecedence = "counter-evidence-first") {
  if (f.failed && f.closed && closedPrecedence === "close-first") return "closed";
  if (!f.failed) return null;
  if (f.recurred && !f.curedAgain) return 'reopened';
  if (f.pinLag && !f.laterHead) return 'stale-emitter';
  if (!f.keptRecordHolds && f.curePresent && (f.coveredRecords ||
      (f.aggregates && f.currentCureCountedAgainst && f.differentCure))) return 'cure-available';
  if (!f.keptRecordHolds && f.aggregates && !f.retireMet && !f.note && !f.currentCureCountedAgainst) return 'on-watch';
  if (!f.keptRecordHolds && (f.retireMet || f.note) && !f.currentCureCountedAgainst) return 'retired';
  if (f.closed) return 'closed'; // designer: closed-reading, after R14 and before R15.
  if (f.superseded) return 'superseded';
  if (f.horizonNoCure) return 'review-due';
  if (f.unknownRelease) return 'unrecorded';
  return 'open';
}
// R1–R4: event order is time; numeric releases abbreviate MAJOR.0.0 in lives.
export function start(keptReportHoldsOpen = KEPT_REPORT_HOLDS_A_CLAIM_OPEN, closedPrecedence = "counter-evidence-first") {
  return { keptReportHoldsOpen, closedPrecedence, tick: 0, session: 0, emitter: null, head: null, landed: 0, known: true,
    records: [], observations: [], aggregates: [], cures: [], declaration: [], notes: [], current: null, currentAt: 0, currentSession: 0,
    condition: null, holding: false, watch: 0, superseded: false, horizon: false };
}
// SemVer precedence ignores build metadata; numeric identifiers compare without precision loss.
const compareRelease = (a, b) => {
  const parts = v => String(typeof v === 'number' ? `${v}.0.0` : v).split('+')[0].split('-');
  const [ac, ...ap] = parts(a), [bc, ...bp] = parts(b);
  const cmp = (x, y) => x < y ? -1 : x > y ? 1 : 0;
  const aa = ac.split('.'), bb = bc.split('.');
  for (let i = 0; i < 3; i++) {
    const order = cmp(BigInt(aa[i]), BigInt(bb[i]));
    if (order) return order;
  }
  if (!ap.length || !bp.length) return cmp(!ap.length, !bp.length);
  const ax = ap.join('-').split('.'), bx = bp.join('-').split('.');
  for (let i = 0; i < Math.max(ax.length, bx.length); i++) {
    if (ax[i] === undefined || bx[i] === undefined) return cmp(ax.length, bx.length);
    const an = /^\d+$/.test(ax[i]), bn = /^\d+$/.test(bx[i]);
    const order = an && bn ? cmp(BigInt(ax[i]), BigInt(bx[i])) :
      an !== bn ? (an ? -1 : 1) : cmp(ax[i], bx[i]);
    if (order) return order;
  }
  return 0;
};
const latestEntry = u => [...u.declaration].sort((a, b) => compareRelease(a.release, b.release)).at(-1);
const latestCured = (u, release) => u.declaration
  .filter(c => c.state === 'cured' && compareRelease(c.release, release) <= 0)
  .sort((a, b) => compareRelease(a.release, b.release)).at(-1);
const releasePresent = u => latestEntry(u)?.state === 'cured' ? latestEntry(u) : undefined;
const present = u => releasePresent(u) ??
  (u.holding ? u.cures.filter(c => c.kind === 'condition').at(-1) : undefined);
// R10 (D4): release evidence takes priority over compacted condition cures; failures use the head declaration, including curing releases never taken.
const recurrences = u => {
  const observations = u.observations.filter(o => !o.passed).flatMap(o => {
    const release = latestCured(u, o.release);
    const conditions = u.cures.filter(c => c.kind === 'condition' &&
      c.compactedAt < o.at);
    return (release ? [release] : conditions).map(c => ({ o, c }));
  });
  // R18: withdrawal invalidates the current cure without creating a session record.
  // Keep that counter-evidence when a later cure ends reopening (R13/R14).
  const withdrawals = u.declaration.filter(e => e.state === 'withdrawn').flatMap(e => {
    const c = latestCured(u, e.release);
    return c && c.id === u.current ? [{ o: null, c }] : [];
  });
  return [...observations, ...withdrawals];
};
// Authorship survives tying. These are local projections of held occurrence addresses,
// not new store kinds; missing closed/fulfilled bits mean false in older lives.
const authored = r => r.kind === 'kept' || r.authored === true;
const recordId = r => r.id ?? `session:${r.session}`;
const represented = (u, r) => u.aggregates.some(a => a.standsFor?.includes(recordId(r)));
const compactable = (u, r) => r.kind === 'covered' ||
  r.kind === 'tied' && r.fulfilled && !represented(u, r);
export function facts(u) {
  const failures = u.observations.filter(o => !o.passed), last = failures.at(-1);
  const recurrence = recurrences(u), note = u.notes.find(n => n.cure === u.current);
  const cured = ({ o, c }) => c.kind === 'condition'
    ? Boolean(releasePresent(u)) || u.cures.some(n => n.kind === 'condition' && n.at > o.at) // R10 (D4)
    : u.declaration.some(n => n.state === 'cured' && compareRelease(n.release, c.release) > 0); // R4, R10: condition instances count too.
  const retireMet = u.aggregates.length > 0 && u.aggregates.every(a => a.participant !== null &&
    u.observations.some(o => o.passed && o.participant === a.participant && o.session > u.currentSession &&
      u.watch > o.at && !failures.some(f => f.at > o.at))); // R6
  return {
    failed: failures.length > 0, coveredRecords: u.records.some(r => compactable(u, r)),
    curePresent: Boolean(present(u)), differentCure: Boolean(present(u) && present(u).id !== u.current), // R12 (D5)
    aggregates: u.aggregates.length > 0, retireMet,
    note: Boolean(note), recurred: recurrence.length > 0,
    curedAgain: recurrence.length > 0 && recurrence.every(cured),
    currentCureCountedAgainst: recurrence.some(({ c }) => c.id === u.current),
    keptRecordHolds: u.keptReportHoldsOpen && u.records.some(r =>
      authored(r) && !r.closed || r.kind === 'tied' && !r.fulfilled), // R1, section 16 items 13–14
    closed: !u.aggregates.length && u.records.length > 0 && u.records.every(r =>
      authored(r) && r.closed && (r.kind !== 'tied' || r.fulfilled)), // designer: closed-reading; both holds must end
    pinLag: Boolean(last && u.head !== null && compareRelease(last.release, u.head) < 0 && last.afterHead && last.at > u.landed),
    laterHead: Boolean(last && u.observations.some(o => o.release === u.head && o.at > last.at)),
    unknownRelease: !u.known, horizonNoCure: u.known && u.horizon && !present(u), superseded: u.superseded,
  }; // R9–R16
}
export function apply(unit, event) {
  const u = structuredClone(unit), e = event;
  const reading = read(facts(u), u.closedPrecedence);
  if (e.type === 'retire') { // R5, R7, R8: refused acts leave the entire unit unchanged.
    if (!['cure-available', 'retired'].includes(reading) && !(reading === 'on-watch' && e.ruling)) return u;
    if (reading === 'retired' && facts(u).note) return u;
  }
  if (e.type === 'close') { // closure-admission: validate the whole act before writing anything.
    if (!e.author || !e.records?.length || e.records.some(id => {
      const matches = u.records.filter(r => recordId(r) === id), r = matches[0];
      return matches.length !== 1 || !r || !authored(r) || r.automatic === true || r.participant !== e.author;
    })) return unit;
  }
  u.tick++;
  const condition = holds => { // R4: each false-to-true edge is a distinct cure.
    if (holds && !u.holding) u.cures.push({ id: `condition:${u.tick}`, kind: 'condition', at: u.tick });
    u.holding = holds;
  };
  switch (e.type) {
    case 'fail':
    case 'pass': { // R1, R4: observations survive compaction; only covered records are replaced.
      if (e.newSession !== false) u.session++;
      if (e.clears) u.condition = e.clears;
      const o = { at: u.tick, session: u.session, release: e.release ?? u.head,
        participant: e.participant ?? null, record: e.record, passed: e.type === 'pass', afterHead: e.afterHead ?? false };
      u.observations.push(o);
      if (!o.passed) {
        u.emitter ??= o.release;
        const coveredBefore = u.observations.slice(0, -1).some(x =>
          !x.passed && x.record === 'covered' && x.session === u.session);
        const measurement = { session: u.session, day: e.day ?? '2026-11-01', bytes: e.bytes ?? 10 };
        if (e.record === 'kept') u.records.push({ session: u.session, kind: 'kept', measurement, participant: o.participant, at: o.at,
          ...(e.id ? { id: e.id } : {}), ...(e.automatic !== undefined ? { automatic: e.automatic } : {}) });
        else if (!coveredBefore) u.records.push({ session: u.session, kind: e.record, measurement, participant: o.participant,
          ...(e.id ? { id: e.id } : {}) });
      }
      if (u.condition === 'observed') condition(o.passed);
      break;
    }
    case 'commit': { // R1: retain the same occurrence, without another observation.
      if (e.session === undefined && e.recordId === undefined) throw new Error('not modelled: a commitment names its record');
      const session = e.session;
      const record = e.recordId !== undefined ? u.records.find(r => recordId(r) === e.recordId) :
        u.records.find(r => r.session === session && r.kind === 'covered') ??
        u.records.find(r => r.session === session);
      if (record?.kind === 'kept' && e.recordId === undefined) return unit;
      if (!record) throw new Error('not modelled: commitment without a session record');
      // feedback_store.rs validate_links: a second differing commitment is refused.
      if (record.kind === 'tied') return unit;
      if (record.kind === 'kept') record.authored = true;
      record.kind = 'tied';
      record.commitment = e.commitment ?? `session:${session}`;
      break;
    }
    case 'close':
      for (const r of u.records) if (e.records.includes(recordId(r))) r.closed = true;
      break;
    case 'fulfil':
      for (const r of u.records) if (r.kind === 'tied' && r.commitment === e.commitment) r.fulfilled = true;
      break;
    case 'reclaim': { // selected whole group supplied by retention; released-tie-reclaim-boundary.
      const ids = new Set(e.records ?? []);
      u.records = u.records.filter(r => !ids.has(recordId(r)));
      u.aggregates = u.aggregates.filter(a => !a.standsFor?.some(id => ids.has(id)));
      // reclaimed-unit: a protected retirement note survives; without any stock, no unit.
      if (!u.records.length && !u.aggregates.length && !u.notes.length) {
        // R4: reclaiming this unit does not withdraw the device's declaration.
        const fresh = start(u.keptReportHoldsOpen, u.closedPrecedence);
        for (const key of ['tick', 'session', 'head', 'landed', 'known', 'declaration', 'superseded', 'horizon']) fresh[key] = u[key];
        return fresh;
      }
      break;
    }
    case 'release': // R4: replace the declaration, including on downgrade.
      u.head = e.release; u.landed = u.tick;
      u.declaration = e.entries.filter(([release]) => compareRelease(release, e.release) <= 0).map(([release, state]) =>
        ({ id: `release:${release}`, kind: 'release', release, state }));
      break;
    case 'condition': // R4: non-observed conditions are explicit events.
      assert.notEqual(e.name, 'observed'); u.condition = e.name; condition(e.holds); break;
    case 'retire':
      if (reading === 'cure-available') { // R2, R3, R5: advance the current cure; retain held aggregates and notes.
        const cure = present(u);
        if (cure.kind === 'condition') cure.compactedAt ??= u.tick;
        u.current = cure.id; u.currentAt = u.tick; u.currentSession = u.session;
        const selected = u.records.filter(r => compactable(u, r));
        const participants = new Set(selected.map(r => r.participant));
        for (const participant of participants) {
          const group = selected.filter(r => r.participant === participant);
          const ties = group.filter(r => r.kind === 'tied');
          u.aggregates.push({ cure: u.current, participant, at: u.tick, session: u.session,
            count: group.length, detail: measureRecords(group),
            ...(ties.length ? { standsFor: ties.map(recordId) } : {}) });
        }
        // Compaction never replaces a record a commitment link names.
        // The record is not replaced; an aggregate is written beside it; reclaim removes both.
        u.records = u.records.filter(r => r.kind === 'kept' || r.kind === 'tied');
      } else u.notes.push({ cure: u.current, at: u.tick,
        count: u.aggregates.reduce((n, a) => n + a.count, 0),
        detail: combineMeasures(u.aggregates.map(a => a.detail)),
      }); // Positive represented count; immutable removal totals, no session keys.
      break;
    case 'watch': u.watch = u.tick; break; // R6: an elapsed period, not a clock.
    case 'supersede': u.superseded = true; break; // R15
    case 'horizon': u.horizon = true; break; // R15
    case 'known': u.known = e.value; break; // R15
    default: throw new Error(`Unknown event ${e.type}`);
  }
  for (const record of [...u.aggregates, ...u.notes]) validateSummaryRecord(record);
  return u;
}
const summaryState = (reading, f) => {
  const state = reading === null || f.unknownRelease ? null : mapping()[reading].state;
  return state && typeof state === 'object' ? (f.note ? state.then : state.untilNoteWritten) : state;
}; // R17: unknown emitters send nothing; retired sends cured until the current cure's note exists.

// Fixture defaults are one measured 10-byte record on 2026-11-01; explicit events
// override them. These are supplied measurements, never estimates of JS object size.
// Section 7's native fields alone supply figures. No per-occurrence provenance is
// retained on aggregates or notes. standsFor projects the interpretation's named records.
const combineMeasures = measures => ({
  dropped: measures.reduce((n, m) => n + m.dropped, 0),
  sessions: measures.reduce((n, m) => n + m.sessions, 0),
  'first-day': measures.map(m => m['first-day']).sort()[0],
  'last-day': measures.map(m => m['last-day']).sort().at(-1),
  bytes: measures.reduce((n, m) => n + m.bytes, 0),
});
const measureRecords = records => ({
  dropped: records.filter(r => r.kind === 'covered').length,
  sessions: new Set(records.map(r => r.measurement.session)).size,
  'first-day': records.map(r => r.measurement.day).sort()[0],
  'last-day': records.map(r => r.measurement.day).sort().at(-1),
  bytes: records.filter(r => r.kind === 'covered').reduce((n, r) => n + r.measurement.bytes, 0),
});
// These are projections of Occurrences, not new record kinds. The omitted native
// source/policy/subject fields are fixed by the adapter; at projects its observation time.
export function validateSummaryRecord(record) {
  assert.ok(Number.isSafeInteger(record.count) && record.count > 0, 'native occurrence needs positive count');
  assert.ok(Number.isFinite(record.at), 'native occurrence needs an observation time');
}
export function summaryFigures(u, state = summaryState(read(facts(u), u.closedPrecedence), facts(u))) {
  if (state === null) return null;
  // Designer position note-beside-later-aggregates: the note snapshots batches at its act.
  // Later acts are not covered; existing compaction act times establish membership.
  const note = u.notes.at(-1);
  const aggregates = u.aggregates.map(a => a.detail);
  const records = u.records.filter(r => !represented(u, r));
  const stoodForSessions = new Set(u.records.filter(r => represented(u, r)).map(r => r.measurement.session));
  const held = records.length ? { ...measureRecords(records),
    sessions: new Set(records.filter(r => !stoodForSessions.has(r.measurement.session)).map(r => r.measurement.session)).size } : null;
  const base = note ? [note.detail, ...u.aggregates.filter(a => a.at > note.at).map(a => a.detail)] : aggregates;
  const measures = state === 'open' ? [...base, ...(held ? [held] : [])] :
    state === 'retired' || state === 'cured' ? base : base.length ? base : [measureRecords(records)];
  const total = combineMeasures(measures);
  const result = { sessions: total.sessions,
    'first-day': total['first-day'], 'last-day': total['last-day'] };
  if (state !== 'open' && (state !== 'reopened' || base.length)) {
    result.dropped = total.dropped;
    result.bytes = total.bytes;
  }
  return result;
}
// Existing stock expectations predate measurement provenance; compare their exact
// original projection separately, while figures check the new measured projection.
export const stockProjection = value => JSON.parse(JSON.stringify(value, (key, v) => {
  if (key === 'measurement') return undefined;
  if (v?.detail && 'count' in v) {
    const { count, detail, ...legacy } = v;
    return v.standsFor ? { ...legacy, count, dropped: detail.dropped } : legacy;
  }
  return v;
})); // Historical stock pins omit the subsequently added native figure fields.

export { KEPT_REPORT_HOLDS_A_CLAIM_OPEN, summaryState, compareRelease };
