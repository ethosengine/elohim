// station-tick-guard.mjs: a push that ticks a station's box which the ledger does not read as
// fulfilled gives a WARN naming the station and the fulfil verb; it never refuses (station-identity
// design §6, §11 "Tick guard"). Push cases use real git repositories; `epr` is a fake that answers
// `flow context --json` as an epr with station identity does, so no ledger is read.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  MEANING, STATION_ROOTS, addedTicks, checkStationTick, modeOf, stationTickMarkHonoured, stationsFromContext, tickedBody,
} from './station-tick-guard.mjs';

const cleanEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_') || k.startsWith('GIT_CONFIG_')));
const PLAN = 'genesis/docs/superpowers/plans/2026-12-09-example-plan.md';
const FAKE = 'fake-epr';

function repo(t) {
  const dir = mkdtempSync(join(tmpdir(), 'station-tick-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...args) => {
    const r = spawnSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], { encoding: 'utf8', env: cleanEnv });
    assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const commit = (files, message = 'change') => {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(join(dir, path, '..'), { recursive: true });
      writeFileSync(join(dir, path), text);
    }
    git('add', '-A');
    git('commit', '--quiet', '--allow-empty', '-m', message);
    return git('rev-parse', 'HEAD');
  };
  git('init', '--quiet', '-b', 'dev');
  return { dir, git, commit };
}

const plan = ({ a = ' ', b = ' ', loose = ' ' } = {}) => [
  '---', 'serves: careless-reds-cost-seconds', '---', '# Plan', '',
  `- [${a}] **A** — the first station`, '',
  `- [${b}] **B** — the second station`, '',
  `- [${loose}] an unnamed working item`, '',
].join('\n');
// 1-based lines of the plan above.
const LINE = { A: 6, B: 8, loose: 10 };

/** A spawn that answers FAKE with `contexts[path]` and runs everything else; it records each call. */
function fakeSpawn(contexts, calls = []) {
  return (cmd, args, opts) => {
    calls.push([cmd, ...args]);
    if (cmd !== FAKE) return spawnSync(cmd, args, { ...opts, env: cleanEnv });
    const path = args[2];
    const answer = contexts[path];
    if (answer instanceof Error) return { status: 1, stdout: '', stderr: answer.message };
    return { status: 0, stdout: typeof answer === 'string' ? answer : JSON.stringify(answer), stderr: '' };
  };
}
const context = (stations, extra = {}) => ({
  reconciliation: {
    assertions: stations.map(([name, state]) => ({ gap_id: `careless-reds-cost-seconds/${name}`, authored_state: state, station: { path: PLAN, line: LINE[name] } })),
    unplaced: [],
    ...extra,
  },
});
const push = (dir, tip, base, spawn, extra = {}) => checkStationTick({
  root: dir, spawn, epr: FAKE, env: { GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}`, ...extra },
});

test('pure: a ticked checkbox body, as gaps.rs reads a box', () => {
  assert.equal(tickedBody('- [x] **A** — t'), '**A** — t');
  assert.equal(tickedBody('  * [X] b'), 'b');
  assert.equal(tickedBody('- [ ] **A** — t'), null);
  assert.equal(tickedBody('- [x]'), null, 'an empty box is no checkbox');
  assert.equal(tickedBody('text - [x] a'), null);
});

test('pure: added ticks come from added lines, and a moved ticked line is not one', () => {
  const diff = [
    `diff --git a/${PLAN} b/${PLAN}`, `--- a/${PLAN}`, `+++ b/${PLAN}`,
    '@@ -6 +6 @@', '-- [ ] **A** — first', '+- [x] **A** — first',
    '@@ -20 +20,2 @@', '-- [x] **C** — moved', '++++ a content line that looks like a header',
    '@@ -30,0 +31 @@', '+- [x] **C** — moved',
  ].join('\n');
  assert.deepEqual(addedTicks(diff), [{ path: PLAN, line: 6, body: '**A** — first' }]);
});

test('pure: the knob, and stations read from epr\'s context JSON', () => {
  assert.deepEqual(modeOf({}), { mode: 'warn' });
  assert.deepEqual(modeOf({ GATE_STATION_TICK: 'off' }), { mode: 'off' });
  assert.deepEqual(modeOf({ GATE_STATION_TICK: 'refuse' }), { mode: 'warn', unknown: 'refuse' });
  const read = stationsFromContext(JSON.stringify(context([['A', 'fulfilled']])), PLAN);
  assert.equal(read.ok, true);
  assert.deepEqual(read.stations.get(LINE.A), { address: 'careless-reds-cost-seconds/A', state: 'fulfilled' });
  const older = stationsFromContext(JSON.stringify({ reconciliation: { assertions: [] } }), PLAN);
  assert.equal(older.ok, false);
  assert.match(older.why, /predates station identity/);
  assert.match(stationsFromContext(JSON.stringify(context([], { stations_unavailable: 'x could not be traversed' })), PLAN).why, /x could not be traversed/);
  assert.equal(STATION_ROOTS.includes('genesis/docs/superpowers/plans/*.md'), true);
});

test('a tick on a station the ledger reads as fulfilled passes with an ok row', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x' }) });
  const rows = push(dir, tip, base, fakeSpawn({ [PLAN]: context([['A', 'fulfilled'], ['B', 'open']]) }));
  assert.equal(rows.length, 1, JSON.stringify(rows));
  assert.equal(rows[0].level, 'ok');
  assert.match(rows[0].why, /^push to dev: careless-reds-cost-seconds\/A ticked at .*2026-12-09-example-plan\.md:6 is fulfilled$/);
});

test('a tick on a station with no fulfilment warns, naming the station and the fulfil verb', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ b: 'x' }) });
  const rows = push(dir, tip, base, fakeSpawn({ [PLAN]: context([['A', 'open'], ['B', 'claimed']]) }));
  assert.equal(rows.length, 1, JSON.stringify(rows));
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /ticks station careless-reds-cost-seconds\/B, which this checkout's ledger reads as claimed/);
  assert.ok(rows[0].why.endsWith(MEANING), rows[0].why);
  assert.match(rows[0].cure, /^record the fulfilment: epr flow fulfill --on careless-reds-cost-seconds\/B /);
  assert.equal(rows.some(r => r.level === 'REFUSED'), false, 'warn only');
});

test('an unnamed box is not judged', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ loose: 'x' }) });
  assert.deepEqual(push(dir, tip, base, fakeSpawn({ [PLAN]: context([['A', 'open'], ['B', 'open']]) })), []);
});

test('a removed tick, and a tick present at both ends, are not judged', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan({ a: 'x', b: 'x' }) });
  // B loses its tick; A keeps its tick and a line below it changes.
  const tip = commit({ [PLAN]: `${plan({ a: 'x' })}\nA journal line.\n` });
  const calls = [];
  assert.deepEqual(push(dir, tip, base, fakeSpawn({ [PLAN]: context([['A', 'open'], ['B', 'open']]) }, calls)), []);
  assert.equal(calls.some(([cmd]) => cmd === FAKE), false, 'with no added tick epr is never asked');
});

test('GATE_STATION_TICK=off adds no read and no spawn', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x' }) });
  const calls = [];
  assert.deepEqual(push(dir, tip, base, fakeSpawn({}, calls), { GATE_STATION_TICK: 'off' }), []);
  assert.deepEqual(calls, []);
});

test('an epr that fails, or that reads no stations, gives one WARN saying the check is unmeasured', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x', b: 'x' }) });
  const failed = push(dir, tip, base, fakeSpawn({ [PLAN]: new Error('flow store locked') }));
  assert.equal(failed.length, 1, JSON.stringify(failed));
  assert.equal(failed[0].level, 'WARN');
  assert.match(failed[0].why, /^the station-tick check is unmeasured: fake-epr flow context .* exited 1: flow store locked$/);
  const older = push(dir, tip, base, fakeSpawn({ [PLAN]: { reconciliation: { assertions: [] } } }));
  assert.equal(older.length, 1);
  assert.match(older[0].why, /unmeasured: this epr reads no stations/);
  const garbled = push(dir, tip, base, fakeSpawn({ [PLAN]: 'not json' }));
  assert.match(garbled[0].why, /unmeasured: epr flow context .* printed no JSON/);
});

test('a checkout whose document is not the pushed blob is unmeasured, not judged', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x' }) });
  writeFileSync(join(dir, PLAN), `${plan({ a: 'x' })}\nan uncommitted edit\n`);
  const rows = push(dir, tip, base, fakeSpawn({ [PLAN]: context([['A', 'open']]) }));
  assert.equal(rows.length, 1);
  assert.match(rows[0].why, /unmeasured: this checkout's .* is not the pushed one/);
});

test('a document outside the station roots, and a push outside pre-push, are not read', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ 'genesis/data/timeline/backlog/b.md': plan() });
  const tip = commit({ 'genesis/data/timeline/backlog/b.md': plan({ a: 'x' }) });
  const calls = [];
  assert.deepEqual(push(dir, tip, base, fakeSpawn({}, calls)), []);
  assert.equal(calls.some(([cmd]) => cmd === FAKE), false);
  assert.deepEqual(checkStationTick({ root: dir, spawn: fakeSpawn({}, calls), epr: FAKE, env: {} }), []);
});

test('the mark skips a second run for the same ref list only', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'station-tick-mark-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, 'm'), 'refs/heads/dev a b');
  assert.equal(stationTickMarkHonoured({ GATE_STATION_TICK_MARK: join(dir, 'm'), GATE_PUSH_REFS: 'refs/heads/dev a b' }), true);
  assert.equal(stationTickMarkHonoured({ GATE_STATION_TICK_MARK: join(dir, 'm'), GATE_PUSH_REFS: 'refs/heads/dev a c' }), false);
  assert.equal(stationTickMarkHonoured({}), false);
});

// A habit with a stations file (design 2026-12-10 §8): the plan's named lines arrive under
// `reconciliation.lines`, and the declared station's assertion carries the stations file's path.
const FILE = 'genesis/orchestrator/.epr-meta/careless-reds-cost-seconds.stations.md';
const switched = (lines, assertions = []) => ({
  reconciliation: {
    assertions: assertions.map(([name, state]) => ({ gap_id: `careless-reds-cost-seconds/${name}`, authored_state: state, station: { path: FILE, line: 6 } })),
    unplaced: [],
    lines: lines.map(([name, cls, reading, command]) => ({
      path: PLAN, line: LINE[name], habit: 'careless-reds-cost-seconds', name,
      address: `careless-reds-cost-seconds/${name}`, class: cls, reading, ...(command ? { command } : {}),
    })),
  },
});

test('a tick on a reference line is judged by the declared station it refers to', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x', b: 'x' }) });
  const rows = push(dir, tip, base, fakeSpawn({
    [PLAN]: switched([['A', 'reference', 'reference'], ['B', 'reference', 'reference']], [['A', 'fulfilled'], ['B', 'claimed']]),
  }));
  assert.equal(rows.length, 2, JSON.stringify(rows));
  const [a, b] = rows;
  assert.equal(a.level, 'ok');
  assert.match(a.why, /careless-reds-cost-seconds\/A ticked at .*:6 is fulfilled$/);
  assert.equal(b.level, 'WARN');
  assert.match(b.why, /ticks station careless-reds-cost-seconds\/B, which this checkout's ledger reads as claimed/);
});

test('a tick on a proposal line warns that no declared station stands behind it, naming the declare command', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ a: 'x' }) });
  const declare = "epr flow station add careless-reds-cost-seconds/A --title 'the first station'";
  const rows = push(dir, tip, base, fakeSpawn({ [PLAN]: switched([['A', 'proposal', 'proposal', declare]]) }));
  assert.equal(rows.length, 1, JSON.stringify(rows));
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /ticks careless-reds-cost-seconds\/A, which reads as proposal/);
  assert.match(rows[0].why, /names no declared station/);
  assert.ok(rows[0].cure.includes(declare), rows[0].cure);
  assert.equal(rows.some(r => r.level === 'REFUSED'), false, 'warn only');
});

test('a tick on a line naming a retired station warns with its reading', (t) => {
  const { dir, commit } = repo(t);
  const base = commit({ [PLAN]: plan() });
  const tip = commit({ [PLAN]: plan({ b: 'x' }) });
  const rows = push(dir, tip, base, fakeSpawn({ [PLAN]: switched([['B', 'refers-retired', 'refers to a retired station']]) }));
  assert.equal(rows.length, 1, JSON.stringify(rows));
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /reads as refers to a retired station/);
});
