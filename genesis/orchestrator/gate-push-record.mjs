// The record of one push of dev, and what a reuse knew when it was made: its basis.
//
// With GATE_CONFLICTS=shadow|on the hook makes one scratch file for a push of dev and names it in
// GATE_PUSH_RECORD. Each line is one word, one gate project (or `-`) and one JSON object:
//   push - {v,commit,ref,tip,fence}   the hook, first line
//   reused <project> <basis>          a sibling's green stood in for the gate
//   admitted <project> <basis>        the same, let in by the live fence
//   prove <project> <basis>           a reuse of a proving push, which then runs in full
//   unread <project> {why}            a read that the live fence needed has failed
//   asked <project> {ms}              a fence reading that ended in a no
//   done <project> {outcome}          in an armed push, any gate that wrote none of the first three
//   second - {outcome}                the hook, after the last gate
//   landed - {commit}                 the landing agent, after its own read of the forge says so
// The hook reads the first two words and never the JSON. A push that the hook ends itself leaves no
// file; the others are taken in and removed by gate-late-news.mjs.
//
// It is scratch of one push on this device. The record is the note that a basis becomes once the push has
// landed, and epr writes that. Nothing here decides a gate, and an ordinary reuse stands also when its line cannot be written.

import { createHash } from 'node:crypto';
import { closeSync, constants, fstatSync, openSync, readdirSync, readSync, writeSync } from 'node:fs';
import { isAbsolute, join } from 'node:path';
import { rowFacts } from './gate-conflicts.mjs';
import { readRegular } from './gate-fence-answer.mjs';

export const PUSH_RECORD_ENV = 'GATE_PUSH_RECORD';
export const POOL_POLICY = 'genesis/agentic/pool-policy.json';
const FRESHNESS_S = 90;

/** GATE_CONFLICTS: `shadow` or `on`; anything else is `off`. */
export function conflictsMode(env = process.env) {
  return ['shadow', 'on'].includes(env.GATE_CONFLICTS) ? env.GATE_CONFLICTS : 'off';
}

/** Unix milliseconds that never step back within one process, so two readings of it can be ordered. */
export const basisClock = () => performance.timeOrigin + performance.now();

/**
 * What this device has folded of each sibling, from the peer daemon's head table (`peer_dir` in peer.rs,
 * field names in head_table.rs): `{ takenAt, devices, unsettled, partsUnread }`, or `{ takenAt, why }`.
 * It starts no program and never throws. A device never heard is not in the table; gate-late-news.mjs
 * adds it by name.
 */
export function peerView({ env = process.env, readFile = readRegular } = {}) {
  const takenAt = basisClock();
  try {
    const xdg = env.XDG_CONFIG_HOME;
    if (!isAbsolute(xdg || '') && !env.HOME) throw new Error('no peer directory: XDG_CONFIG_HOME and HOME are both unset');
    const config = isAbsolute(xdg || '') ? xdg : join(env.HOME, '.config');
    const table = JSON.parse(readFile(join(config, 'epr/peer/heads.json')).toString('utf8'));
    if (table.version !== 1 || !table.devices || typeof table.devices !== 'object') throw new Error('heads.json has another form');
    const devices = Object.fromEntries(Object.entries(table.devices)
      .map(([did, head]) => [did, { seq: head.seq, root: head.root, foldedAt: head.folded_at }]));
    // Null where the table says nothing of it, which is not "none".
    return { takenAt, devices, unsettled: table.channel?.unsettled ?? null, partsUnread: table.channel?.parts_unread ?? null };
  } catch (error) { return { takenAt, why: String(error?.message || error).split('\n')[0] }; }
}

/** The devices this one has folded nothing of for longer than the channel's freshness limit, as `[did, seconds]`. */
export function oldDevices(view, { root, now = Date.now(), readFile = readRegular }) {
  let limit = FRESHNESS_S;
  try { limit = JSON.parse(readFile(join(root, POOL_POLICY)).toString('utf8')).berth.channel.freshness_s ?? limit; } catch { /* the default */ }
  return Object.entries(view.devices ?? {}).map(([did, head]) => [did, Math.round((now - head.foldedAt) / 1000)])
    .filter(([, age]) => !(age <= limit));
}

/** The SHA-256 over the participant roster that epr reads in the device's checkout, or null. */
export function rosterDigest(device, readFile = readRegular) {
  try {
    const directory = join(device, '.eprfs/status/participants');
    const hash = createHash('sha256');
    for (const name of readdirSync(directory).filter(entry => entry.endsWith('.jsonl')).sort()) {
      const bytes = readFile(join(directory, name));
      hash.update(`${name}\0${bytes.length}\0`).update(bytes);
    }
    return hash.digest('hex');
  } catch { return null; }
}

/**
 * What the deciding device knew when it reused `row`. `row` is a row as rowFacts takes it. The view has to
 * be older than the question for the rows: then it can say too little, and never that a device was heard
 * whose newest record the decision did not see. Throws when there is no whole basis.
 */
export function reuseBasis({ rule = 'ordinary', project, closure, commit, row, view, rowsAskedAt, roster = null, policy = null, fence }) {
  if (!Number.isFinite(view?.takenAt) || !(view.takenAt <= rowsAskedAt)) throw new Error('the view of the siblings is not older than the rows');
  const facts = rowFacts(row);
  if (!facts) throw new Error('the reused row is no whole verdict');
  return {
    v: 1, rule, project, closure, commit, row: facts, attestationId: row.attestationId ?? null, view, roster, policy,
    ...(fence ? { fence } : {}),
  };
}

/**
 * Appends one line in one write, and throws when it is not there whole. A record that is gone is never made
 * again: the hook reads a missing one as "unknown". After a line that was cut the next one starts afresh.
 */
export function appendPushRecord(path, word, project, value) {
  const file = openSync(path, constants.O_RDWR | constants.O_APPEND | constants.O_NONBLOCK);
  try {
    const { size } = fstatSync(file);
    if (!fstatSync(file).isFile()) throw new Error('the push record is not a regular file');
    const last = Buffer.alloc(1);
    const cut = size > 0 && readSync(file, last, 0, 1, size - 1) === 1 && last[0] !== 10;
    const line = Buffer.from(`${cut ? '\n' : ''}${word} ${project} ${JSON.stringify(value)}\n`);
    if (writeSync(file, line) !== line.length) throw new Error('the line was cut');
  } finally { closeSync(file); }
}

/** The lines of a record as `{ word, project, value }`, and how many could not be read. */
export function parsePushRecord(text) {
  const lines = [];
  let damaged = 0;
  for (const line of text.split('\n')) {
    if (line === '') continue;
    const [, word, project, json] = /^([a-z]+) (\S+) (\{.*\})$/.exec(line) ?? [];
    try { lines.push({ word, project, value: JSON.parse(json) }); } catch { damaged += 1; }
  }
  return { lines, damaged };
}
