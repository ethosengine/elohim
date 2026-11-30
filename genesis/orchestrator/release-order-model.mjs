// FB-2d: a pure projection of one producer's bin-store evidence, with other stores beside it.
// Symbolic addresses stand for already validated CIDs, seconds for parsed timestamps, and
// process-start snapshots for procfs. This is not an ingest/admission, CID or clock parser.
// Stores are migrated, readable snapshots with current.json or no head; legacy symlink-only
// heads, filesystem failures, locking, health/admission and ancestry checks are outside scope.
// GC needs last ingest, .used and session pins in addition to the release-order fields.
// Its result models artifact/record removal and pin removal, not physical filesystem effects.
// read().behind would replace compareRelease(last.release, u.head) < 0 in pinLag;
// read().head would replace o.release === u.head in laterHead. Their observation-time
// conditions remain unchanged. The cure comparison keeps using the label, not the address.

export const GRACE = 14 * 86400;
export const start = (stores = {}) => structuredClone(stores);
const own = (o, k) => Object.hasOwn(o, k);

// Exact string branch of judge::Release::parse: arbitrary-length ASCII digit core,
// leading zeros accepted; optional nonempty ASCII alphanumeric/hyphen prerelease parts.
// Everything starting with the first '+' is ignored for validation, even empty metadata.
// Retain the original spelling as the label. Numeric JSON releases are not record versions.
export function label(version) {
  if (typeof version !== 'string') return null;
  const text = version.split('+', 1)[0];
  return /^[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*)?$/.test(text)
    ? version : null;
}

export function published(store, record) {
  return own(record, 'headPublishedAt') || store.current?.cid === record.cid
    || store.current?.previous === record.cid;
}

export function read(stores, tool, emitter) {
  const unknown = why => ({ known: false, why, head: false, behind: false, label: null });
  if (emitter == null || emitter === '') return unknown('absent');
  if (typeof emitter !== 'string' || !emitter.startsWith('release:'))
    return unknown(typeof emitter === 'string' && emitter.startsWith('unrecorded:')
      ? 'unrecorded' : 'missing-release-kind');
  const cid = emitter.slice('release:'.length);
  const store = stores[tool];
  const record = store && own(store.records, cid) ? store.records[cid] : null;
  if (!record || record.tool !== tool) {
    const other = Object.values(stores).some(s => own(s.records, cid) && s.records[cid].tool !== tool);
    return unknown(other ? 'other-tool' : 'no-record');
  }
  const head = store.current?.cid === cid;
  return { known: true, why: 'own-store-address', head,
    behind: !head && published(store, record), label: label(record.version) };
}

// Each event returns a new state. land.stop names the last completed write: record or current.
// All landing preconditions have already passed. A same-CID/same-commit call is maintenance.
export function apply(stores, event) {
  const next = structuredClone(stores);
  const s = next[event.tool] ??= { tool: event.tool, records: {}, current: null, pins: [] };
  switch (event.type) {
    case 'ingest': {
      const r = s.records[event.cid] ??= { cid: event.cid, tool: event.tool,
        version: event.version ?? null };
      r.lastIngestedAt = Math.max(r.lastIngestedAt ?? 0, event.at);
      break;
    }
    case 'land': {
      const r = s.records[event.cid];
      if (!r) throw new Error(`candidate absent: ${event.cid}`);
      const old = s.current;
      if (old?.cid === event.cid && old.commit === event.commit) break;
      r.landedAt = event.at;
      if (event.stop === 'record') break;
      s.current = { cid: event.cid, landedAt: event.at, commit: event.commit,
        previous: old?.cid === event.cid ? old.previous : old?.cid ?? null };
      if (event.stop === 'current') break;
      r.headPublishedAt = event.at;
      break;
    }
    case 'gc': {
      const recent = at => typeof at === 'number' && Math.max(0, event.at - at) < GRACE;
      const keep = new Set([s.current?.cid, s.current?.previous].filter(Boolean));
      for (const r of Object.values(s.records))
        if (recent(r.lastIngestedAt) || recent(r.usedAt)) keep.add(r.cid);
      s.pins = s.pins.filter(pin => {
        if (pin.validCid === false) return false;
        const retain = pin.ownerPid != null && pin.ownerStart != null
          ? event.processes?.[pin.ownerPid] === pin.ownerStart : recent(pin.pinnedAt);
        if (retain) keep.add(pin.cid);
        return retain;
      });
      const removed = Object.keys(s.records).filter(cid => !keep.has(cid)).sort();
      for (const cid of removed) delete s.records[cid];
      return { stores: next, gc: { kept: [...keep].sort(), removed } };
    }
    default: throw new Error(`unsupported event: ${event.type}`);
  }
  return { stores: next };
}
