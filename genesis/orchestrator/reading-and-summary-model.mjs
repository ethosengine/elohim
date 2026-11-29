import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

// Keep the mapping lazy, as in the schema test; importing this module reads no fixtures.
const mapping = () => JSON.parse(readFileSync(new URL(
  '../docs/superpowers/sprints/2026-11-27-feedback-contract/fc4/reading-to-state.json', import.meta.url), 'utf8'));

// Decision 10 of the lifecycle design's section 16. Ruled by the steward on 2026-11-29: true
// (section 16, item 13). The other value stays, for the lives that show what was turned down.
// true: any kept record holds the unit against compaction, watch and closure.
// false: kept records remain, but hold nothing. No modelled event releases the hold.
const KEPT_REPORT_HOLDS_A_CLAIM_OPEN = true;
export function read(f) {
  if (!f.failed) return null;
  if (f.recurred && !f.curedAgain) return 'reopened';
  if (f.pinLag && !f.laterHead) return 'stale-emitter';
  if (!f.keptRecordHolds && f.curePresent && (f.coveredRecords ||
      (f.aggregates && f.currentCureCountedAgainst && f.differentCure))) return 'cure-available';
  if (!f.keptRecordHolds && f.aggregates && !f.retireMet && !f.note && !f.currentCureCountedAgainst) return 'on-watch';
  if (!f.keptRecordHolds && (f.retireMet || f.note) && !f.currentCureCountedAgainst) return 'retired';
  if (f.superseded) return 'superseded';
  if (f.horizonNoCure) return 'review-due';
  if (f.unknownRelease) return 'unrecorded';
  return 'open';
}
// R1–R4: event order is time; numeric releases abbreviate MAJOR.0.0 in lives.
export function start(keptReportHoldsOpen = KEPT_REPORT_HOLDS_A_CLAIM_OPEN) {
  return { keptReportHoldsOpen, tick: 0, session: 0, emitter: null, head: null, landed: 0, known: true,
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
    failed: failures.length > 0, coveredRecords: u.records.some(r => r.kind === 'covered'),
    curePresent: Boolean(present(u)), differentCure: Boolean(present(u) && present(u).id !== u.current), // R12 (D5)
    aggregates: u.aggregates.length > 0, retireMet,
    note: Boolean(note), recurred: recurrence.length > 0,
    curedAgain: recurrence.length > 0 && recurrence.every(cured),
    currentCureCountedAgainst: recurrence.some(({ c }) => c.id === u.current),
    keptRecordHolds: u.keptReportHoldsOpen && u.records.some(r => r.kind === 'kept'), // R1, R12–R14
    pinLag: Boolean(last && u.head !== null && compareRelease(last.release, u.head) < 0 && last.afterHead && last.at > u.landed),
    laterHead: Boolean(last && u.observations.some(o => o.release === u.head && o.at > last.at)),
    unknownRelease: !u.known, horizonNoCure: u.known && u.horizon && !present(u), superseded: u.superseded,
  }; // R9–R16
}
export function apply(unit, event) {
  const u = structuredClone(unit), e = event;
  const reading = read(facts(u));
  if (e.type === 'retire') { // R5, R7, R8: refused acts leave the entire unit unchanged.
    if (!['cure-available', 'retired'].includes(reading) && !(reading === 'on-watch' && e.ruling)) return u;
    if (reading === 'retired' && facts(u).note) return u;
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
        if (e.record === 'kept') u.records.push({ session: u.session, kind: 'kept', participant: o.participant, at: o.at });
        else if (!coveredBefore) u.records.push({ session: u.session, kind: e.record, participant: o.participant });
      }
      if (u.condition === 'observed') condition(o.passed);
      break;
    }
    case 'commit': { // R1: retain the same occurrence, without another observation.
      if (e.session === undefined) throw new Error('not modelled: a commitment names its record');
      const session = e.session;
      const record = u.records.find(r => r.session === session && r.kind === 'covered') ??
        u.records.find(r => r.session === session);
      if (record?.kind === 'kept') return unit;
      if (!record) throw new Error('not modelled: commitment without a session record');
      record.kind = 'kept';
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
        const participants = new Set(u.records.filter(r => r.kind === 'covered').map(r => r.participant));
        for (const participant of participants)
          u.aggregates.push({ cure: u.current, participant, at: u.tick, session: u.session }); // cure: the cure this batch was compacted under.
        u.records = u.records.filter(r => r.kind === 'kept');
      } else u.notes.push({ cure: u.current, at: u.tick }); // R3, R7, R8
      break;
    case 'watch': u.watch = u.tick; break; // R6: an elapsed period, not a clock.
    case 'supersede': u.superseded = true; break; // R15
    case 'horizon': u.horizon = true; break; // R15
    case 'known': u.known = e.value; break; // R15
    default: throw new Error(`Unknown event ${e.type}`);
  }
  return u;
}
const summaryState = (reading, f) => {
  const state = reading === null || f.unknownRelease ? null : mapping()[reading].state;
  return state && typeof state === 'object' ? (f.note ? state.then : state.untilNoteWritten) : state;
}; // R17: unknown emitters send nothing; retired sends cured until the current cure's note exists.

export { KEPT_REPORT_HOLDS_A_CLAIM_OPEN, summaryState, compareRelease };
