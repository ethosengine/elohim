#!/usr/bin/env node
// What this device's fence shadow has recorded, push by push, against the counting rule of
// ci-fence-scope.md ("What counts"). It reads the gate-reading ledger, the landing log and the
// repository, writes nothing, and decides nothing: a person counts with it.
//
//   node gate-fence-count.mjs [--root <checkout>]
//
// The ledger is trimmed by its writer, so an old push may be gone from it. A landing older than the
// oldest row left is said to be out of the ledger's reach, and never to have left no row.

import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deviceRoot } from './gate-evidence.mjs';
import { fenceClass, readDestinationFenceScope } from './gate-fence-scope.mjs';
import { isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { rawModes } from './gate-grade.mjs';

/** Where `epr flow gate-reading` keeps its rows, under the device root. */
export const GATE_READING_LEDGER = '.eprfs/status/readings/gate-step.jsonl';

// The hook records this leg before any gate runs, so a push whose rows begin with it lost no gate's row.
const FIRST_LEG = 'leg:submodules';

// The answers that say what the rule read. Any other word leaves the gate unread.
const READ_ANSWERS = ['would-refuse', 'proposed-admit', 'not-applicable'];

// What became of the gate itself, in the runner's words. Any other pair is a damaged row.
const RESULTS = ['ran green', 'ran red', 'reused green', 'skipped none'];

const objectId = value => /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(value);

/** `name=value;...` with values encoded as the writers encode them, each name once, or null when it is anything else. */
function pairsOf(text) {
  const fields = {};
  for (const pair of String(text).split(';')) {
    const [, name, raw] = /^([A-Za-z]+)=([^=]+)$/.exec(pair) ?? [];
    let value = null;
    try { value = decodeURIComponent(raw); } catch { /* damaged */ }
    if (!name || Object.hasOwn(fields, name) || value === null || encodeURIComponent(value) !== raw) return null;
    fields[name] = value;
  }
  return fields;
}

/**
 * A fence row's free-text step (fenceScopeStep writes it), or null when the step is something else.
 * A fence step that is damaged still names its gate, with the answer `unreadable`: dropped, it would
 * leave its push looking fully read.
 */
export function parseFenceStep(text) {
  const [gate, kind, answer, paths, pairs, ...more] = String(text).split(':');
  if (kind !== 'fence-scope') return null;
  const damaged = { gate, answer: 'unreadable', paths: [], fields: { why: 'its row is damaged' } };
  if (!pairs || more.length) return damaged;
  try {
    const fields = pairsOf(pairs);
    // Every reading names its step; without it a cut reading would pass as a refusal.
    return fields?.step ? { gate, answer, paths: paths === 'none' ? [] : paths.split(',').map(decodeURIComponent), fields } : damaged;
  } catch { return damaged; }
}

/**
 * The step of the hook's second native ask (fenceConfirmStep writes it), or null when the step is something
 * else. A damaged one reads `unreadable`, which confirms nothing.
 */
export function parseConfirmStep(text) {
  const [kind, outcome, pairs, ...more] = String(text).split(':');
  if (kind !== 'fence-confirm') return null;
  const fields = more.length || !pairs ? null : pairsOf(pairs);
  return fields ? { outcome, fields } : { outcome: 'unreadable', fields: {} };
}

/** The ledger's rows; a line that is not one row is counted, because a lost row can hide an answer. */
export function ledgerRows(text) {
  const rows = [];
  let unreadable = 0;
  for (const line of text.split('\n').filter(Boolean)) {
    try {
      const row = JSON.parse(line);
      if (typeof row.run_id !== 'string' || typeof row.step !== 'string') throw new Error('no row');
      rows.push(row);
    } catch { unreadable += 1; }
  }
  return { rows, unreadable };
}

/**
 * The fence rows by push: `[{ run, at, commit, tip, changed, gates, asked, repeated, counts, why }]`, oldest first.
 * `asked` is the second native ask of the push, or null. `governed(tip, commit)` says whether that range asks the
 * fence question: true, false, or null when it cannot be read. The option `landed` is what landings() read, and
 * `unreadable` the lines ledgerRows() lost.
 *
 * The station asks for landings on dev, so only the push whose id stands with the landing of its commit counts, and a
 * commit counts once. A lost line may be any gate's answer of any push, so with one lost none counts. The writer trims
 * the oldest lines without regard to a push, so the push at the head of the ledger may have lost a gate.
 */
export function fencePushes(rows, governed, { landed = [], unreadable = 0 } = {}) {
  const runs = new Map();
  for (const [place, row] of rows.entries()) {
    if (!runs.has(row.run_id)) runs.set(row.run_id, { run: row.run_id, legs: [], gates: [], asks: [] });
    const run = runs.get(row.run_id);
    if (row.step.startsWith('leg:')) run.legs.push(row.step);
    const again = parseConfirmStep(row.step);
    if (again) run.asks.push({ ...again, at: row.at, place });
    const read = parseFenceStep(row.step);
    if (read) run.gates.push({ ...read, at: row.at, place, outcome: row.outcome, status: row.status });
  }
  // A gate run by hand is no push: only the hook records legs, and each of them once. A leg twice under one id is
  // two pushes.
  const pushes = [...runs.values()].filter(({ run, legs, gates }) => gates.length && (legs.length || run.startsWith('pre-push-')))
    .map(({ run, legs, gates, asks }) => {
      const repeated = new Set(legs).size !== legs.length;
      const { c: commit = null, T: tip = null } = gates.find(gate => gate.fields.T)?.fields ?? gates[0].fields;
      const changed = gates.some(gate => ['would-refuse', 'proposed-admit'].includes(gate.answer)) ? true
        : tip && commit ? governed(tip, commit) : null;
      const asked = secondAsk(gates, asks, { commit, tip });
      return { run, at: gates[0].at, commit, tip, changed, gates, asked, repeated, ...pushCounts(gates, changed, asked, repeated) };
    }).sort((a, b) => String(a.at).localeCompare(String(b.at)));
  const counted = new Set();
  return pushes.map(push => {
    if (push.counts !== 'yes') return push;
    const why = unreadable ? `ledger lines that could not be read (${unreadable}) may hold an answer of this push`
      : push.run === rows[0].run_id && rows[0].step !== FIRST_LEG ? 'its first rows may have been trimmed'
      : !landed.some(({ run, commit, branch }) => run === push.run && commit === push.commit && branch === 'dev') ? 'no landing on dev by this push is recorded'
        : counted.has(push.commit) ? 'its commit is already counted' : null;
    if (why) return { ...push, counts: 'no', why };
    counted.add(push.commit);
    return push;
  });
}

/**
 * What the second native ask says of these gate rows: `{ ok, outcome, fields, at, why }`, or null for none.
 * Only a whole `same` row for a push of dev is `ok`, whatever text another one carries. It confirms only this commit
 * and tip, and only gates that ended before it. The order is the ledger's own, and the times must agree with it.
 */
function secondAsk(gates, asks, { commit, tip }) {
  const [ask] = asks;
  if (!ask) return null;
  const { outcome, fields, at, place } = ask;
  const no = why => ({ ok: false, outcome, fields, at, why });
  // One hook asks once more, so with several rows none is known to be the push's.
  if (asks.length > 1) return no(`the push has ${asks.length} such rows`);
  if (outcome !== 'same') return no(fields.why || [fields.field || 'no cause', fields.paths && `(${fields.paths})`].filter(Boolean).join(' '));
  if (!commit || !tip || fields.c !== commit || fields.T !== tip) return no('it is about another push');
  if (fields.ref !== 'refs/heads/dev') return no('it is not about dev');
  if (Object.keys(fields).length !== 3) return no('it also names a cause');
  if (!gates.every(gate => gate.place < place && Date.parse(gate.at) <= Date.parse(at))) return no('a gate row is later than it');
  return { ok: true, outcome, fields, at, why: null };
}

/**
 * Whether one push counts, and why not. `counts` is 'different' when an admission's own paid run
 * came out red: that is the result the station fails on, and it must not read as a push left out.
 */
function pushCounts(gates, changed, asked, repeated) {
  const no = why => ({ counts: 'no', why });
  const admitted = gates.filter(gate => gate.answer === 'proposed-admit');
  const red = admitted.find(gate => gate.outcome === 'ran' && gate.status === 'red');
  if (red) return { counts: 'different', why: `${red.gate} would have been admitted and its own run was red` };
  if (repeated) return no('its rows are those of more than one push');
  const live = gates.find(gate => gate.fields.mode === 'live');
  if (live) return no(`${live.gate} was read by the live rule, which is no shadow`);
  const blind = gates.find(gate => !READ_ANSWERS.includes(gate.answer) || gate.fields.step === 'read' || !RESULTS.includes(`${gate.outcome} ${gate.status}`));
  if (blind) return no(`${blind.gate} was not read (${blind.fields.why ?? 'no cause'})`);
  // One gate saw a range that the rule does not judge. A fetch during the push may have hidden it from the next.
  const wide = gates.find(gate => gate.fields.step === 'range');
  if (wide) return no(`${wide.gate} was refused for its range (${wide.fields.why ?? 'no cause'})`);
  const [{ fields: range }] = gates;
  if (new Set(gates.map(({ fields: { T, b, c } }) => `${T} ${b} ${c}`)).size > 1 || ![range.T, range.b, range.c].every(objectId)) {
    return no('its rows do not all name one whole range');
  }
  if (changed !== true) return no(changed === false ? 'no governance change' : 'its governance change is unknown');
  if (!admitted.length) return no('no gate reads proposed-admit');
  // Without the landed epr's word the push may have changed the script that admitted it.
  const alone = admitted.find(gate => gate.fields.native !== 'judge-unchanged');
  if (alone) return no(`${alone.gate} was admitted without the native answer judge-unchanged`);
  const part = admitted.find(({ fields: { mint, reader, source } }) => !objectId(mint) || !reader || !objectId(source));
  if (part) return no(`the admission of ${part.gate} does not name its row's commit and its reader`);
  // The first answer is from before the gates; a judge file may have changed while they ran.
  if (!asked) return no('no second native ask confirms its answers');
  if (!asked.ok) return no(`the second native ask does not confirm its answers (${asked.outcome}: ${asked.why})`);
  const unpaid = admitted.find(gate => gate.outcome !== 'ran');
  if (unpaid) return no(`the admission of ${unpaid.gate} was not compared with a paid run`);
  return { counts: 'yes', why: 'every gate was read, the native answer held and the commit landed' };
}

/**
 * The landings of this device: `[{ at, commit, branch, run }]` from .git/landing/settle.log. The hook writes the id of its
 * push on a line of its own before the settle line, and another worktree's line may stand between them. So a landing
 * takes the nearest id before it that names its commit, and each id is taken once. `run` is null without one, for a line
 * from landing-dev.mjs or an older hook, and such a landing is no push's. A push to another remote than `origin` says
 * `elsewhere`: its `branch` then says so too, and is neither dev nor main.
 */
export function landings(text) {
  const named = [];
  const found = [];
  for (const line of text.split('\n')) {
    const [, run, pushed, elsewhere] = /^push (\S+) landed (\S+)( elsewhere)?$/.exec(line) ?? [];
    if (run) named.push({ run, commit: pushed, elsewhere });
    const [, at, commit, branch] = /^(\S+) settle ([0-9a-f]{40}|[0-9a-f]{64}) landed (dev|main)=/.exec(line) ?? [];
    if (!at) continue;
    const place = named.findLastIndex(push => push.commit === commit);
    const push = place < 0 ? null : named.splice(place, 1)[0];
    found.push({ at, commit, branch: push?.elsewhere ? `${branch} of a remote not named origin` : branch, run: push?.run ?? null });
  }
  return found;
}

/** What the branch held before `commit`, by its own reference log, or null when that log does not say. */
export function tipBefore(reflog, commit) {
  const line = reflog.split('\n').findLast(entry => entry.split(' ')[1] === commit);
  const before = line?.split(' ')[0];
  return before && !/^0+$/.test(before) ? before : null;
}

/**
 * The landings that are not of a push with a fence row, by the id in the log: `{ missing, unknown, beyond }`.
 * `missing` changed governance; for `unknown` that could not be read; `beyond` counts those older than the oldest row the ledger holds.
 */
export function landingsWithoutRow({ landed, pushes, oldest, before, governed }) {
  const found = { missing: [], unknown: [], beyond: 0 };
  for (const landing of landed) {
    if (pushes.some(push => push.run === landing.run)) continue;
    if (!oldest || Date.parse(landing.at) < Date.parse(oldest)) { found.beyond += 1; continue; }
    const tip = before(landing);
    const changed = tip ? governed(tip, landing.commit) : null;
    if (changed === true) found.missing.push(landing);
    else if (changed === null) found.unknown.push(landing);
  }
  return found;
}

/** Whether a range asks the fence question, by the table at its tip: true, false, or null. */
export function governedRange({ root, spawn = spawnSync }) {
  return (tip, commit) => {
    const read = (...args) => {
      const said = spawn('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
      return said.status === 0 && !said.error ? said.stdout : null;
    };
    const base = read('merge-base', tip, commit)?.trim();
    const diff = base && read('diff', '--raw', '--no-abbrev', '--no-renames', '--ignore-submodules=none', '-z', base, commit);
    const modes = typeof diff === 'string' ? rawModes(diff) : null;
    if (!modes) return null;
    const paths = Object.keys(modes);
    if (paths.some(isSiblingGovernancePath) || Object.values(modes).some(pair => pair.includes('160000'))) return true;
    let destination;
    try { destination = readDestinationFenceScope({ root, ref: tip, spawn }); } catch { return null; }
    return destination.table ? paths.some(path => fenceClass(path, destination)) : null;
  };
}

/** The report, one push after another, then the landings the ledger holds nothing for. */
export function countLines({ pushes, without, unreadable = 0 }) {
  const short = id => (id ? id.slice(0, 12) : 'unknown');
  const word = { true: 'yes', false: 'no', null: 'unknown' };
  const lines = pushes.flatMap(push => [
    `${push.at} ${short(push.commit)} onto ${short(push.tip)}: governance changed: ${word[push.changed]}; counts: ${push.counts} (${push.why})`,
    ...push.gates.map(({ gate, answer, outcome, status, fields }) =>
      `  ${gate}: ${answer} [${fields.step ?? '-'}] native=${fields.native ?? 'none'} ${outcome}/${status}${fields.why ? ` (${fields.why})` : ''}`),
    `  second native ask: ${push.asked ? `${push.asked.outcome}${push.asked.why ? ` (${push.asked.why})` : ''}` : 'none'}`,
  ]);
  const of = kind => pushes.filter(push => push.counts === kind).length;
  lines.push(`pushes with a fence row: ${pushes.length}; landings that count: ${of('yes')}; pushes that came out different: ${of('different')}`);
  const which = ({ at, commit, branch, run }) => `${run ? 'landing without a fence row' : 'landing that names no push'}: ${at} ${short(commit)} on ${branch}`;
  for (const landing of without.missing) lines.push(`${which(landing)} changed governance`);
  for (const landing of without.unknown) lines.push(`${which(landing)}, governance change unknown`);
  if (without.beyond) lines.push(`landings older than the oldest ledger row: ${without.beyond}, not judged`);
  if (unreadable) lines.push(`ledger lines that could not be read: ${unreadable}`);
  // Text from a ledger row is data: nothing in it may act on a terminal.
  return lines.map(line => line.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const at = process.argv.indexOf('--root');
  const root = resolve(at > 0 ? process.argv[at + 1] : '.');
  const device = deviceRoot(root);
  // An absent file is an empty record. Any other failure ends the program, so it cannot read as none.
  const text = path => {
    try { return readFileSync(join(device, path), 'utf8'); } catch (error) { if (error.code === 'ENOENT') return ''; throw error; }
  };
  const asked = new Map();
  const range = governedRange({ root });
  const governed = (tip, commit) => {
    const key = `${tip} ${commit}`;
    if (!asked.has(key)) asked.set(key, range(tip, commit));
    return asked.get(key);
  };
  const { rows, unreadable } = ledgerRows(text(GATE_READING_LEDGER));
  const landed = landings(text('.git/landing/settle.log'));
  const pushes = fencePushes(rows, governed, { landed, unreadable });
  const without = landingsWithoutRow({
    landed, pushes, governed,
    oldest: rows.map(row => row.at).filter(Boolean).sort()[0],
    before: ({ branch, commit }) => tipBefore(text(`.git/logs/refs/remotes/origin/${branch}`), commit),
  });
  process.stdout.write(`${countLines({ pushes, without, unreadable }).join('\n')}\n`);
}
