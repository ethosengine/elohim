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

/** `name=value;...` with encoded values, or null when it is damaged. */
function pairsOf(text) {
  try {
    return Object.fromEntries(text.split(';').filter(Boolean).map(pair => {
      const at = pair.indexOf('=');
      return [pair.slice(0, at), decodeURIComponent(pair.slice(at + 1))];
    }));
  } catch { return null; }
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
  if (pairs === undefined || more.length) return damaged;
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
  const fields = more.length ? null : pairsOf(pairs);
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
 * The fence rows by push: `[{ run, at, commit, tip, ref, changed, gates, asked, repeated, landed, maybe, counts, why }]`,
 * oldest first. `asked` is the second native ask of the push, or null; only one that says `same` gives the push
 * a `ref`. `governed(tip, commit)` says whether that range asks the fence question: true, false, or null when
 * it cannot be read. The option `landed` is what landings() read, and `unreadable` the lines ledgerRows() lost.
 * A push's own `landed` holds the landings it made, and `maybe` those that another push may have made instead.
 *
 * The station asks for landings, so only the push that landed a commit counts, and a commit counts
 * once. A lost line may be any gate's answer of any push, so with one lost none counts. The writer trims
 * the oldest lines without regard to a push, so the push at the head of the ledger may have lost a gate.
 */
export function fencePushes(rows, governed, { landed = [], unreadable = 0 } = {}) {
  const runs = new Map();
  for (const [place, row] of rows.entries()) {
    if (!runs.has(row.run_id)) runs.set(row.run_id, { run: row.run_id, times: [], legs: [], gates: [], asks: [] });
    const run = runs.get(row.run_id);
    run.times.push(Date.parse(row.at));
    if (row.step.startsWith('leg:')) run.legs.push(row.step);
    const again = parseConfirmStep(row.step);
    if (again) run.asks.push({ ...again, at: row.at, place });
    const read = parseFenceStep(row.step);
    if (read) run.gates.push({ ...read, at: row.at, place, outcome: row.outcome, status: row.status });
  }
  // A gate run by hand is no push. The caller of a push may give it an id of any form, but only the hook
  // records legs, and each of them once: a leg twice under one id is two pushes.
  const hooks = [...runs.values()].filter(({ run, legs }) => legs.length || run.startsWith('pre-push-'))
    .map(hook => ({ ...hook, repeated: new Set(hook.legs).size !== hook.legs.length }));
  const pushes = hooks.filter(({ gates }) => gates.length).map(({ run, gates, asks, repeated }) => {
    const { c: commit = null, T: tip = null } = gates.find(gate => gate.fields.T)?.fields ?? gates[0].fields;
    const changed = gates.some(gate => ['would-refuse', 'proposed-admit'].includes(gate.answer)) ? true
      : tip && commit ? governed(tip, commit) : null;
    const asked = secondAsk(gates, asks, { commit, tip });
    return { run, at: gates[0].at, commit, tip, ref: asked?.ok ? asked.fields.ref : null, changed, gates, asked, repeated,
      landed: [], maybe: [], ...pushCounts(gates, changed, asked, repeated) };
  }).sort((a, b) => String(a.at).localeCompare(String(b.at)));
  attribute(landed, hooks, pushes);
  const counted = new Set();
  return pushes.map(push => {
    if (push.counts !== 'yes') return push;
    const why = unreadable ? `ledger lines that could not be read (${unreadable}) may hold an answer of this push`
      : push.run === rows[0].run_id && rows[0].step !== FIRST_LEG ? 'its first rows may have been trimmed'
      : !push.landed.length ? (push.maybe.length ? 'another push may have landed its commit' : 'no landing by this push is recorded')
        : counted.has(push.commit) ? 'its commit is already counted' : null;
    if (why) return { ...push, counts: 'no', why };
    counted.add(push.commit);
    return push;
  });
}

/**
 * Gives each landing to the last push of its commit before it was settled, in that push's `landed`, or in its
 * `maybe` when it is not certain. The settlement log names a commit and no push, so it is certain only when no other push
 * wrote a row between this one's confirmation and the landing, but for one that is known to be of another
 * commit or of another branch. A row's commit is the runner's HEAD. It is the pushed one only where the row also
 * names a tip (pushDestination), so a row without one says nothing of the commit. A push confirmed only after the landing did not land it.
 */
function attribute(landed, hooks, pushes) {
  const read = new Map(pushes.map(push => [push.run, push]));
  for (const landing of landed) {
    const settled = Date.parse(landing.at);
    const elsewhere = push => Boolean(push?.ref) && push.ref !== `refs/heads/${landing.branch}`;
    const another = ({ run, gates, repeated }) => {
      const commits = gates.filter(gate => gate.fields.T).map(gate => gate.fields.c).filter(Boolean);
      return !repeated && ((commits.length > 0 && !commits.includes(landing.commit)) || elsewhere(read.get(run)));
    };
    const push = pushes.findLast(one => one.commit === landing.commit && !elsewhere(one)
      && Date.parse(one.asked?.ok ? one.asked.at : one.at) <= settled);
    if (!push) continue;
    const since = Date.parse(push.asked?.at ?? push.at);
    const doubt = push.repeated || hooks.some(hook => hook.run !== push.run && !another(hook)
      && hook.times.some(time => !(time <= since) && !(time > settled)));
    (doubt ? push.maybe : push.landed).push(landing);
  }
}

/**
 * What the second native ask says of these gate rows: `{ ok, outcome, fields, at, why }`, or null for none.
 * Only a whole `same` row is `ok`, whatever text another one carries. It confirms only this commit and tip, and
 * only gates that ended before it. The order is the ledger's own, and the times must agree with it.
 */
function secondAsk(gates, asks, { commit, tip }) {
  // One hook asks once more. If a run holds several rows, the one that does not confirm decides.
  const ask = asks.find(({ outcome }) => outcome !== 'same') ?? asks.at(-1);
  if (!ask) return null;
  const { outcome, fields, at, place } = ask;
  const no = why => ({ ok: false, outcome, fields, at, why });
  if (outcome !== 'same') return no(fields.why || [fields.field || 'no cause', fields.paths && `(${fields.paths})`].filter(Boolean).join(' '));
  if (!commit || !tip || fields.c !== commit || fields.T !== tip || !fields.ref) return no('it is about another push');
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
  const blind = gates.find(gate => !READ_ANSWERS.includes(gate.answer) || gate.fields.step === 'read');
  if (blind) return no(`${blind.gate} was not read (${blind.fields.why ?? 'no cause'})`);
  // One gate saw a range that the rule does not judge. A fetch during the push may have hidden it from the next.
  const wide = gates.find(gate => gate.fields.step === 'range');
  if (wide) return no(`${wide.gate} was refused for its range (${wide.fields.why ?? 'no cause'})`);
  if (new Set(gates.filter(({ fields }) => fields.T).map(({ fields: { T, b, c } }) => `${T} ${b} ${c}`)).size > 1) return no('its rows name more than one range');
  if (changed !== true) return no(changed === false ? 'no governance change' : 'its governance change is unknown');
  if (!admitted.length) return no('no gate reads proposed-admit');
  // Without the landed epr's word the push may have changed the script that admitted it.
  const alone = admitted.find(gate => gate.fields.native !== 'judge-unchanged');
  if (alone) return no(`${alone.gate} was admitted without the native answer judge-unchanged`);
  // The first answer is from before the gates; a judge file may have changed while they ran.
  if (!asked) return no('no second native ask confirms its answers');
  if (!asked.ok) return no(`the second native ask does not confirm its answers (${asked.outcome}: ${asked.why})`);
  if (!admitted.some(gate => gate.outcome === 'ran' && gate.status === 'green')) return no('no admission was compared with a paid run');
  return { counts: 'yes', why: 'every gate was read, the native answer held and the commit landed' };
}

/** The landings of this device: `[{ at, commit, branch }]` from .git/landing/settle.log. */
export function landings(text) {
  return [...text.matchAll(/^(\S+) settle ([0-9a-f]{40}|[0-9a-f]{64}) landed (dev|main)=/gm)]
    .map(([, at, commit, branch]) => ({ at, commit, branch }));
}

/** What the branch held before `commit`, by its own reference log, or null when that log does not say. */
export function tipBefore(reflog, commit) {
  const line = reflog.split('\n').findLast(entry => entry.split(' ')[1] === commit);
  const before = line?.split(' ')[0];
  return before && !/^0+$/.test(before) ? before : null;
}

/**
 * The landings with no fence row of their own, by the attribution of fencePushes(): `{ missing, doubtful, unknown, beyond }`.
 * `missing` changed governance, and so did `doubtful`, which another push than the one with the rows may have
 * made; for `unknown` that could not be read; `beyond` counts those older than the oldest row the ledger holds.
 */
export function landingsWithoutRow({ landed, pushes, oldest, before, governed }) {
  const found = { missing: [], doubtful: [], unknown: [], beyond: 0 };
  for (const landing of landed) {
    if (pushes.some(push => push.landed.includes(landing))) continue;
    if (!oldest || Date.parse(landing.at) < Date.parse(oldest)) { found.beyond += 1; continue; }
    const tip = before(landing);
    const changed = tip ? governed(tip, landing.commit) : null;
    if (changed === true) (pushes.some(push => push.maybe.includes(landing)) ? found.doubtful : found.missing).push(landing);
    else if (changed === null) found.unknown.push(landing);
  }
  return found;
}

/** Whether a range asks the fence question, by the table at its tip: true, false, or null. */
export function governedRange({ root, spawn = spawnSync }) {
  return (tip, commit) => {
    const read = (...args) => {
      const said = spawn('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
      return said.status === 0 ? said.stdout : null;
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
  for (const { at, commit, branch } of without.missing) lines.push(`landing without a fence row: ${at} ${short(commit)} on ${branch} changed governance (no gate asked the fence, or its row was lost)`);
  for (const { at, commit, branch } of without.doubtful) lines.push(`landing of an uncertain push: ${at} ${short(commit)} on ${branch} changed governance, and another push than the one with a fence row may have made it`);
  for (const { at, commit, branch } of without.unknown) lines.push(`landing without a fence row: ${at} ${short(commit)} on ${branch}, governance change unknown`);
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
