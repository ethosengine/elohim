// station-tick: a seconds check that warns when a push ticks a station's box (`- [ ]` → `- [x]`)
// that this checkout's flow ledger does not read as fulfilled. A box means fulfilled by a
// registered actor (station-identity design §6, "Typed ticks"): `epr flow fulfill` writes `[x]` on
// the station's line, so a box typed by hand with no fulfilment behind it is a claim with no record.
// Habit `careless-reds-cost-seconds`.
//
// WARN ONLY. Until records cross devices (design §14) this check cannot tell "no record" from "a
// record on a sibling or in another store", so it never refuses. `GATE_STATION_TICK=warn|off`,
// default `warn`; `off` adds no read and no spawn. A `refuse` setting is §14's to add, once crossing
// is proven on two devices.
//
// WHAT IS JUDGED. Only ticks the pushed commits add: a ticked checkbox line the push range adds to a
// document under the roots `epr`'s one declaration lookup walks (STATION_ROOTS), and whose text was
// not a ticked line the same range removed (a moved line). A box ticked at both ends is not in the
// diff and is not judged; a removed tick is not judged. A tick whose line `epr` does not read as a
// station (an unnamed box, a named line it could not place, a collision) is not judged.
//
// A HABIT WITH A STATIONS FILE (design 2026-12-10 §8): its plan lines are listed under
// `reconciliation.lines` by class. A reference is judged by the state of the station it refers to;
// a proposal and every other class warns with its reading, since no station stands behind the box.
//
// WHERE STATE COMES FROM. Never a parse of plan state here: one `epr flow context <doc> --json` per
// touched document (`epr` resolved as device-epr.mjs resolves a device act) gives each station's
// address, declaring line and state computed from the ledger (`reconciliation.assertions[].station`
// and `authored_state`). `fulfilled` and `accepted` pass; any other state warns. `epr` reads the
// working tree, so a document whose checkout bytes are not the pushed blob is unmeasured, not judged.
// An `epr` that cannot read stations (one older than station identity, an error, a timeout, a
// declaration walk it reports incomplete) gives one WARN saying the check is unmeasured.
//
// COST. One `git diff -U0` per pushed ref, then per document with an added tick one `git rev-parse`,
// one `git hash-object` and one `epr` call, each with a timeout, at most MAX_DOCUMENTS documents and
// DEADLINE_MS in all. Outside a push (no GATE_PUSH_REFS) it does not run: it judges pushed commits.

import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { deviceEpr } from './device-epr.mjs';
import { parseRefs } from './doc-cut-guard.mjs';

export const CHECK = 'station-tick';
export const MEANING = 'a box means fulfilled by a registered actor';
// The documents `epr`'s declaration lookup walks (elohim/eprfs/epr-cli/src/flow/stations.rs
// `station_documents`): the `architecture-seed`, `spec` and `plan` stages of
// .claude/epr-meta/recipes.yaml, plus the held directory flow/scope.rs ZONES pairs with each live one.
// Used only to skip documents that cannot declare a station; `epr` decides what a station is.
export const STATION_ROOTS = Object.freeze([
  'genesis/docs/content/elohim-protocol/architecture/*.md',
  'genesis/docs/architecture/*.md',
  'genesis/docs/superpowers/specs/*.md',
  'genesis/docs/superpowers/held/specs/*.md',
  'genesis/docs/superpowers/plans/*.md',
  'genesis/docs/superpowers/held/plans/*.md',
  'genesis/docs/plans/*.md',
  'genesis/docs/held/plans/*.md',
  'genesis/a2o/walks/*.md',
]);
export const MAX_DOCUMENTS = 12;
export const EPR_TIMEOUT_MS = 15_000;
export const DEADLINE_MS = 45_000;
const BUFFER = 64 * 1024 * 1024;
const GIT_TIMEOUT_MS = 20_000;
// gaps.rs `checkbox`: `^\s*[-*]\s*\[([ xX])\]\s+(.*\S)\s*$`.
const CHECKBOX = /^\s*[-*][ \t]*\[([ xX])\][ \t]+(.*\S)\s*$/;
const isZero = sha => /^0+$/.test(String(sha ?? ''));
const short = sha => String(sha ?? '').slice(0, 12);
const row = (level, why, cure = '') => ({ check: CHECK, level, why, cure });

/** The body of a ticked checkbox line, or null for any other line. */
export function tickedBody(line) {
  const m = CHECKBOX.exec(String(line));
  return m && m[1] !== ' ' ? m[2] : null;
}

/** The knob: 'warn' (default) or 'off'; any other value reads as warn and says so. */
export function modeOf(env = process.env) {
  const value = String(env.GATE_STATION_TICK ?? '').trim();
  if (value === '' || value === 'warn') return { mode: 'warn' };
  if (value === 'off') return { mode: 'off' };
  return { mode: 'warn', unknown: value };
}

/**
 * Added ticks in a `git diff -U0` text: `[{ path, line, body }]`, the added ticked checkbox lines
 * whose body no removed ticked line in the same diff carries (a moved line keeps its tick).
 */
export function addedTicks(diffText) {
  const added = [];
  const removed = new Set();
  let path = null;
  let next = 0;
  let header = false;
  for (const line of String(diffText).split('\n')) {
    // A file's header runs from `diff --git` to its first hunk, so a content line that happens to
    // begin `+++ ` is never read as a path.
    if (line.startsWith('diff --git ')) { header = true; path = null; continue; }
    if (header && line.startsWith('+++ ')) {
      const target = line.slice(4);
      path = target === '/dev/null' ? null : target.replace(/^b\//, '');
      continue;
    }
    const hunk = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (hunk) { header = false; next = Number(hunk[1]); continue; }
    if (header) continue;
    if (line.startsWith('+')) {
      const body = tickedBody(line.slice(1));
      if (body !== null && path) added.push({ path, line: next, body });
      next++;
    } else if (line.startsWith('-')) {
      const body = tickedBody(line.slice(1));
      if (body !== null) removed.add(body);
    }
  }
  return added.filter(t => !removed.has(t.body));
}

/** The verdict for one judged tick, given the station `epr` reads at its line. */
export function tickRow({ target, path, line, station, where = '' }) {
  const state = String(station.state ?? 'open');
  const at = `${path}:${line}`;
  if (/^(fulfilled|accepted)\b/.test(state)) {
    return row('ok', `push to ${target}: ${station.address} ticked at ${at} is ${state}${where ? ` ${where}` : ''}`);
  }
  if (station.command || /^(proposal|unreadable declaration|refers to)/.test(state)) {
    return row('WARN',
      `push to ${target}: ${at} ticks ${station.address}, which reads as ${state}${where ? ` ${where}` : ''}; ${MEANING}, and this line names no declared station`,
      station.command
        ? `leave the box unticked; declare the station with ${station.command}, commit it, then claim and fulfil it`
        : 'leave the box unticked; a box is ticked by epr flow fulfill on a declared station');
  }
  return row('WARN',
    `push to ${target}: ${at} ticks station ${station.address}, which this checkout's ledger reads as ${state}${where ? ` ${where}` : ''}; ${MEANING}`,
    `record the fulfilment: epr flow fulfill --on ${station.address} --report <report> --status DONE --session <id> (from the session that claimed it), or leave the box unticked; this check only warns until records cross devices`);
}

/** The one row saying the check could not judge some ticks, with every reason it met. */
export function unmeasuredRow(reasons) {
  const unique = [...new Set(reasons)];
  return row('WARN',
    `the station-tick check is unmeasured: ${unique[0]}${unique.length > 1 ? ` (and ${unique.length - 1} more: ${unique.slice(1).join('; ')})` : ''}`,
    'the ticks this push adds were not read against the ledger; epr flow context <document> shows each station\'s state');
}

/** Stations `epr flow context --json` reads in `path`, by declaring line: `{ ok, stations?, why? }`. */
export function stationsFromContext(text, path) {
  let parsed;
  try { parsed = JSON.parse(String(text)); } catch (error) {
    return { ok: false, why: `epr flow context ${path} --json printed no JSON (${String(error?.message || error).split('\n')[0]})` };
  }
  const reconciliation = parsed?.reconciliation;
  // `unplaced` is serialized on every reconciliation by an epr that reads stations (landing 1).
  if (!reconciliation || !Array.isArray(reconciliation.unplaced)) {
    return { ok: false, why: 'this epr reads no stations (it predates station identity), so a tick cannot be read against the ledger', older: true };
  }
  if (reconciliation.stations_unavailable) {
    return { ok: false, why: `epr could not read the station declarations: ${reconciliation.stations_unavailable}` };
  }
  const stations = new Map();
  const byAddress = new Map();
  for (const a of reconciliation.assertions ?? []) {
    if (!a?.station || !a.gap_id) continue;
    byAddress.set(a.gap_id, a.authored_state);
    if (a.station.path !== path) continue;
    stations.set(Number(a.station.line), { address: a.gap_id, state: a.authored_state });
  }
  // A habit with a stations file (design 2026-12-10 §8): its named plan lines are read by class.
  // A reference is judged by its declared station's state; a proposal, a line under a file that
  // does not parse, or a line naming a retired or removed station has no station to fulfil, so its
  // reading is the state it warns with.
  for (const l of reconciliation.lines ?? []) {
    if (!l || l.path !== path) continue;
    const station = l.class === 'reference'
      ? { address: l.address, state: byAddress.get(l.address) ?? 'open' }
      : { address: l.address, state: l.reading, command: l.command };
    stations.set(Number(l.line), station);
  }
  return { ok: true, stations };
}

function git(spawn, root, args, { allowFail = false } = {}) {
  const r = spawn('git', ['-C', root, '-c', 'core.quotePath=false', ...args], { encoding: 'utf8', maxBuffer: BUFFER, timeout: GIT_TIMEOUT_MS });
  if (r.error || r.status !== 0) {
    if (allowFail) return null;
    throw new Error(`git ${args.slice(0, 2).join(' ')} exited ${r.status ?? r.error?.code}: ${String(r.stderr || r.error?.message || '').trim().split('\n')[0]}`);
  }
  return String(r.stdout);
}

/** The base a pushed ref is compared with, or null with why. */
function baseOf({ ref, root, spawn, remoteName }) {
  if (!isZero(ref.remote) && git(spawn, root, ['rev-parse', '--verify', '--quiet', `${ref.remote}^{commit}`], { allowFail: true }) !== null) return { base: ref.remote };
  const base = git(spawn, root, ['merge-base', `${remoteName}/dev`, ref.local], { allowFail: true })?.trim();
  if (base) return { base };
  return { why: `the destination tip ${short(ref.remote)} of ${ref.branch ?? ref.ref} is not in this clone and ${remoteName}/dev shares no base with it` };
}

/** The station-tick doc-cut-shaped entry: rows for every pushed ref in GATE_PUSH_REFS. */
export function checkStationTick({ env = process.env, root = process.cwd(), spawn = spawnSync, epr = null, now = Date.now } = {}) {
  const { mode, unknown } = modeOf(env);
  if (mode === 'off') return [];
  if (env.GATE_PUSH_REFS === undefined) return [];
  const rows = [];
  if (unknown) rows.push(row('WARN', `GATE_STATION_TICK=${unknown} is not warn or off, so it reads as warn`, 'set GATE_STATION_TICK=warn or off'));
  const remoteName = env.GATE_PUSH_REMOTE || 'origin';
  const unmeasured = [];
  // Ticks to judge, keyed by document, with the pushed tip and destination each came from.
  const byDocument = new Map();
  for (const ref of parseRefs(env.GATE_PUSH_REFS)) {
    if (!ref.local || isZero(ref.local)) continue; // a deletion adds no tick
    const target = ref.branch ?? ref.ref;
    try {
      const { base, why } = baseOf({ ref, root, spawn, remoteName });
      if (!base) { unmeasured.push(why); continue; }
      const diff = git(spawn, root, ['diff', '-U0', '--no-color', '--no-ext-diff', '--no-renames', '--src-prefix=a/', '--dst-prefix=b/', '--ignore-submodules=all', '--no-relative', base, ref.local, '--', ...STATION_ROOTS.map(p => `:(glob)${p}`)]);
      for (const tick of addedTicks(diff)) {
        const key = `${ref.local}\0${tick.path}`;
        if (!byDocument.has(key)) byDocument.set(key, { tip: ref.local, path: tick.path, target, ticks: [] });
        byDocument.get(key).ticks.push(tick);
      }
    } catch (error) {
      unmeasured.push(`push to ${target}: ${String(error?.message || error).split('\n')[0]}`);
    }
  }
  if (!byDocument.size) return unmeasured.length ? [...rows, unmeasuredRow(unmeasured)] : rows;

  const command = epr ?? deviceEpr({ env });
  const started = now();
  let where = null;
  let documents = 0;
  let olderEpr = false;
  for (const { tip, path, target, ticks } of byDocument.values()) {
    const skip = olderEpr ? 'this epr reads no stations (it predates station identity), so a tick cannot be read against the ledger'
      : documents >= MAX_DOCUMENTS ? `more than ${MAX_DOCUMENTS} documents carry added ticks; ${path} and later ones were not read`
        : now() - started > DEADLINE_MS ? `the ${DEADLINE_MS / 1000}s budget ran out before ${path} was read`
          : null;
    if (skip) { unmeasured.push(skip); continue; }
    documents++;
    try {
      const pushed = git(spawn, root, ['rev-parse', '--verify', '--quiet', `${tip}:${path}`], { allowFail: true })?.trim();
      const checkout = git(spawn, root, ['hash-object', '--', path], { allowFail: true })?.trim();
      if (!pushed || pushed !== checkout) {
        unmeasured.push(`this checkout's ${path} is not the pushed one (${short(tip)}), and epr reads the checkout`);
        continue;
      }
      const r = spawn(command, ['flow', 'context', path, '--json', '--root', root], { cwd: root, encoding: 'utf8', maxBuffer: BUFFER, timeout: EPR_TIMEOUT_MS });
      if (r.error || r.status !== 0) {
        const what = r.error?.code === 'ETIMEDOUT' ? `timed out after ${EPR_TIMEOUT_MS / 1000}s` : `exited ${r.status ?? r.error?.code}: ${String(r.stderr || r.error?.message || '').trim().split('\n')[0]}`;
        unmeasured.push(`${command} flow context ${path} ${what}`);
        continue;
      }
      const read = stationsFromContext(r.stdout, path);
      if (!read.ok) { olderEpr ||= Boolean(read.older); unmeasured.push(read.why); continue; }
      for (const tick of ticks) {
        const station = read.stations.get(tick.line);
        if (!station) continue; // not a station: an unnamed box, or a named line epr could not place
        if (where === null) where = provenance(spawn, root);
        rows.push(tickRow({ target, path, line: tick.line, station, where }));
      }
    } catch (error) {
      unmeasured.push(String(error?.message || error).split('\n')[0]);
    }
  }
  return unmeasured.length ? [...rows, unmeasuredRow(unmeasured)] : rows;
}

/** `in worktree <name>` when the checkout is a linked worktree (its own store), else ''. */
function provenance(spawn, root) {
  const dir = git(spawn, root, ['rev-parse', '--path-format=absolute', '--git-dir'], { allowFail: true })?.trim();
  const common = git(spawn, root, ['rev-parse', '--path-format=absolute', '--git-common-dir'], { allowFail: true })?.trim();
  return dir && common && dir !== common ? `in worktree ${basename(root)}` : '';
}

/** The early hook block's mark, as doc-cut's: the run writes the ref list it judged to this file. */
export function stationTickMarkHonoured(env = process.env) {
  if (!env.GATE_STATION_TICK_MARK || !env.GATE_PUSH_REFS) return false;
  try { return readFileSync(env.GATE_STATION_TICK_MARK, 'utf8') === env.GATE_PUSH_REFS; } catch { return false; }
}

// By hand: GATE_PUSH_REFS='refs/heads/dev <tip> <base>' node station-tick-guard.mjs [root]
if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  const rows = checkStationTick({ root: process.argv[2] || process.cwd() });
  for (const r of rows) process.stdout.write(`${r.level} ${r.check}: ${r.why}${r.cure ? `\n  cure: ${r.cure}` : ''}\n`);
  if (!rows.length) process.stdout.write('clear: no added station tick to judge\n');
}
