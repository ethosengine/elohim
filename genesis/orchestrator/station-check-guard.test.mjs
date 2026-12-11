// station-check-guard.mjs: a push to dev or main whose range changes a stations file asks
// `epr flow station check <base>..<tip>` and turns its answer into rows: exit 0 an `ok` row, exit 3
// one REFUSED row per printed line. A verb that cannot run is red when the range changes a
// stations file or removes or moves a habit atom, and a WARN saying the check is unmeasured only
// when git cannot say whether it does. A push whose range has nothing to judge (an atom's content
// edited, an atom added) asks nothing, and a range it cannot judge prints why and passes. Push cases use real git repositories; `epr` is a fake that records how it was asked.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  CHECK, EXIT_REFUSED, checkStationHistory, modeOf, rangeTouchesStations, rowsFromRun, stationCheckMarkHonoured,
} from './station-check-guard.mjs';

const cleanEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_') || k.startsWith('GIT_CONFIG_')));
const FAKE = 'fake-epr';
const STATIONS = 'a/.epr-meta/alpha.stations.md';
const ATOM = 'a/.epr-meta/alpha.habit.md';

function repo(t) {
  const dir = mkdtempSync(join(tmpdir(), 'station-check-'));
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

/** A spawn that answers `fake-epr` with `answer` and records each call; git runs for real. */
function fakeEpr(answer) {
  const calls = [];
  const spawn = (cmd, args, opts) => {
    if (cmd !== FAKE) return spawnSync(cmd, args, { ...opts, env: cleanEnv });
    calls.push(args);
    return { status: 0, stdout: '', stderr: '', ...answer };
  };
  return { spawn, calls };
}

function pushed(t) {
  const r = repo(t);
  const base = r.commit({ [ATOM]: 'atom\n', 'README.md': 'x\n' }, 'root');
  const tip = r.commit({ [STATIONS]: 'stations\n' }, 'declare');
  return { ...r, base, tip, env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` } };
}

test('a dev push whose range declares a stations file asks the verb for exactly that range', (t) => {
  const { dir, base, tip, env } = pushed(t);
  const { spawn, calls } = fakeEpr({ status: 0, stdout: `station check ${base}..${tip}: 1 revision(s) judged, nothing refused\n` });
  const rows = checkStationHistory({ env, root: dir, spawn, epr: FAKE });
  assert.deepEqual(calls, [['flow', 'station', 'check', `${base}..${tip}`, '--root', dir]]);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].check, CHECK);
  assert.equal(rows[0].level, 'ok');
  assert.equal(rows[0].why, '1 revision(s) read, nothing refused');
});

test('exit 0 gives one ok row counting the revisions read, and none when the verb read none', () => {
  const run = stdout => rowsFromRun({ result: { status: 0, stdout }, range: 'a..b', target: 'dev', command: FAKE, mode: 'refuse' });
  assert.deepEqual(run('station check a..b: 3 revision(s) judged, nothing refused\n').map(r => [r.level, r.why]),
    [['ok', '3 revision(s) read, nothing refused']]);
  assert.deepEqual(run('station check a..b: 0 revision(s) judged, nothing refused\n'), []);
  const unread = run('something else\n');
  assert.deepEqual(unread.map(r => r.level), ['WARN']);
  assert.match(unread[0].why, /^push to dev: the station check is unmeasured: .* exited 0 and printed no summary this guard reads: something else$/);
});

test('exit 0 reads only the whole summary line for the range asked, with an unsigned count', () => {
  const run = stdout => rowsFromRun({ result: { status: 0, stdout }, range: 'a..b', target: 'dev', command: FAKE, mode: 'refuse' });
  for (const stdout of [
    'station check a..b: -1 revision(s) judged, nothing refused\n',
    'example: 1 revision(s) judged, nothing refused is the old format\n',
    'station check c..d: 1 revision(s) judged, nothing refused\n',
    'station check a..b: 01 revision(s) judged, nothing refused\n',
    'station check a..b: 1 revision(s) judged, nothing refused\nstation check a..b: 2 revision(s) judged, nothing refused\n',
  ]) {
    const rows = run(stdout);
    assert.deepEqual(rows.map(r => r.level), ['WARN'], stdout);
    assert.match(rows[0].why, /the station check is unmeasured: .* exited 0 and printed no summary this guard reads/, stdout);
  }
});

test('exit 0 with empty output is unmeasured, never an ok row', () => {
  const rows = rowsFromRun({ result: { status: 0, stdout: '' }, range: 'a..b', target: 'dev', command: FAKE, mode: 'refuse' });
  assert.deepEqual(rows.map(r => r.level), ['WARN']);
  assert.match(rows[0].why, /unmeasured: .* exited 0 and printed nothing$/);
});

test('exit 3 gives one REFUSED row per printed line, each naming its cure', (t) => {
  const { dir, env } = pushed(t);
  const lines = [
    `abcdef012345 ${STATIONS}:4: refusal 3: the structure differs from the parent's and \`version\` 1 is not higher than the parent's 1 — raise \`version\` to 2 or higher`,
    `abcdef012345 ${STATIONS}: refusal 4: name \`B\` was live in the parent and is gone — list it under \`## Retired\``,
  ];
  const { spawn } = fakeEpr({ status: EXIT_REFUSED, stdout: `${lines.join('\n')}\n` });
  const rows = checkStationHistory({ env, root: dir, spawn, epr: FAKE });
  assert.deepEqual(rows.map(r => r.level), ['REFUSED', 'REFUSED']);
  assert.equal(rows[0].why, `push to dev: ${lines[0]}`);
  assert.match(rows[1].cure, /the line names its cure; fake-epr flow station check [0-9a-f]+\.\.[0-9a-f]+ reads it again/);
});

test('GATE_STATION_CHECK=warn turns each refusal into a WARN, and off asks nothing', (t) => {
  const { dir, env } = pushed(t);
  const { spawn, calls } = fakeEpr({ status: EXIT_REFUSED, stdout: 'x refusal 4: gone — retire it\n' });
  const warned = checkStationHistory({ env: { ...env, GATE_STATION_CHECK: 'warn' }, root: dir, spawn, epr: FAKE });
  assert.deepEqual(warned.map(r => r.level), ['WARN']);
  assert.deepEqual(checkStationHistory({ env: { ...env, GATE_STATION_CHECK: 'off' }, root: dir, spawn, epr: FAKE }), []);
  assert.equal(calls.length, 1, 'off spawns nothing');
  assert.deepEqual(modeOf({ GATE_STATION_CHECK: 'loud' }), { mode: 'refuse', unknown: 'loud' });
});

test('an epr that predates the verb is red when the range changes a stations file', (t) => {
  const { dir, env } = pushed(t);
  const { spawn } = fakeEpr({ status: 2, stderr: 'epr flow: unknown subcommand `station`\n' });
  const rows = checkStationHistory({ env, root: dir, spawn, epr: FAKE });
  assert.deepEqual(rows.map(r => r.level), ['REFUSED']);
  assert.match(rows[0].why, /the station check could not run on a range that changes a stations file .* exited 2: epr flow: unknown subcommand `station`$/);
  const warned = checkStationHistory({ env: { ...env, GATE_STATION_CHECK: 'warn' }, root: dir, spawn, epr: FAKE });
  assert.deepEqual(warned.map(r => r.level), ['WARN'], 'warn turns it into a WARN');
});

test('a timeout on a range with something to judge is red, naming the budget', () => {
  const rows = rowsFromRun({ result: { error: { code: 'ETIMEDOUT' } }, range: 'a..b', target: 'dev', command: FAKE, mode: 'refuse', touched: true });
  assert.equal(rows[0].level, 'REFUSED');
  assert.match(rows[0].why, /timed out after 60s$/);
});

test('when git cannot say whether the range has anything to judge, a verb that cannot run is a WARN', (t) => {
  const r = repo(t);
  const base = r.commit({ [ATOM]: 'atom\n' }, 'root');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${'1'.repeat(40)}` }), null);
  const rows = rowsFromRun({ result: { status: 2, stderr: 'no\n' }, range: 'a..b', target: 'dev', command: FAKE, mode: 'refuse', touched: null });
  assert.deepEqual(rows.map(x => x.level), ['WARN']);
  assert.match(rows[0].why, /the station check is unmeasured: .* exited 2: no$/);
});

test('an edit to an atom\'s content asks nothing and is never blocked, even by an epr without the verb', (t) => {
  const r = repo(t);
  const base = r.commit({ [ATOM]: 'atom\n', [STATIONS]: 'stations\n' }, 'root');
  const tip = r.commit({ [ATOM]: 'atom with a ledger delta\n', 'README.md': 'y\n' }, 'a habit delta');
  const { spawn, calls } = fakeEpr({ status: 2, stderr: 'epr flow: unknown subcommand `station`\n' });
  const rows = checkStationHistory({ env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` }, root: r.dir, spawn, epr: FAKE });
  assert.deepEqual(rows, []);
  assert.equal(calls.length, 0);
  assert.equal(rangeTouchesStations({ spawn, root: r.dir, range: `${base}..${tip}` }), false);
});

test('a range that only adds a habit atom asks nothing', (t) => {
  const r = repo(t);
  const base = r.commit({ 'README.md': 'x\n' }, 'root');
  const tip = r.commit({ [ATOM]: 'atom\n' }, 'a habit is born');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), false);
});

test('a range that moves a habit atom is asked about, keyed on the delete', (t) => {
  const r = repo(t);
  const base = r.commit({ [ATOM]: 'atom\n', [STATIONS]: 'stations\n' }, 'root');
  mkdirSync(join(r.dir, 'z/.epr-meta'), { recursive: true });
  r.git('mv', ATOM, 'z/.epr-meta/alpha.habit.md');
  r.git('commit', '--quiet', '-m', 'atom moved');
  const tip = r.git('rev-parse', 'HEAD');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
});

test('a stations file under a directory whose name holds a tab is read (paths are NUL-delimited)', (t) => {
  const r = repo(t);
  const base = r.commit({ 'README.md': 'x\n' }, 'root');
  const tip = r.commit({ 't\tab/.epr-meta/alpha.habit.md': 'atom\n', 't\tab/.epr-meta/alpha.stations.md': 'stations\n' }, 'declare');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
  const { spawn, calls } = fakeEpr({ status: 0, stdout: 'nothing refused\n' });
  checkStationHistory({ env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` }, root: r.dir, spawn, epr: FAKE });
  assert.equal(calls.length, 1);
});

test('a stations file created in a directory whose name is not UTF-8 is selected (paths are read as bytes)', (t) => {
  const r = repo(t);
  const base = r.commit({ 'README.md': 'x\n' }, 'root');
  const dir = Buffer.concat([Buffer.from(`${r.dir}/r`), Buffer.from([0xfe]), Buffer.from('s/.epr-meta')]);
  mkdirSync(dir, { recursive: true });
  writeFileSync(Buffer.concat([dir, Buffer.from('/gamma.stations.md')]), 'stations\n');
  r.git('add', '-A');
  r.git('commit', '--quiet', '-m', 'gamma declared under 0xfe, nothing else');
  const tip = r.git('rev-parse', 'HEAD');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
  const { spawn, calls } = fakeEpr({ status: EXIT_REFUSED, stdout: 'x refusal 1: the path is not UTF-8 — rename it\n' });
  const rows = checkStationHistory({ env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` }, root: r.dir, spawn, epr: FAKE });
  assert.equal(calls.length, 1);
  assert.deepEqual(rows.map(row => row.level), ['REFUSED']);
});

test('an atom added at a path that is not UTF-8 is selected, since the verb refuses it under 1', (t) => {
  const r = repo(t);
  const base = r.commit({ 'README.md': 'x\n' }, 'root');
  const dir = Buffer.concat([Buffer.from(`${r.dir}/r`), Buffer.from([0xff]), Buffer.from('s/.epr-meta')]);
  mkdirSync(dir, { recursive: true });
  writeFileSync(Buffer.concat([dir, Buffer.from('/gamma.habit.md')]), 'atom\n');
  r.git('add', '-A');
  r.git('commit', '--quiet', '-m', 'an atom under 0xff');
  const tip = r.git('rev-parse', 'HEAD');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
});

test('a range that removes a habit atom is asked about, since it may leave a file without one', (t) => {
  const r = repo(t);
  const base = r.commit({ [ATOM]: 'atom\n', [STATIONS]: 'stations\n' }, 'root');
  r.git('rm', '--quiet', ATOM);
  r.git('commit', '--quiet', '-m', 'atom removed');
  const tip = r.git('rev-parse', 'HEAD');
  assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
});

for (const [name, byte] of [['0x1e', '\x1e'], ['a newline', '\n']]) {
  test(`a stations file edited under a directory whose name holds ${name} is asked about (records are framed by token shape)`, (t) => {
    const r = repo(t);
    const file = `r${byte}s/.epr-meta/gamma.stations.md`;
    const base = r.commit({ [`r${byte}s/.epr-meta/gamma.habit.md`]: 'atom\n', [file]: 'A\n' }, 'gamma');
    const tip = r.commit({ [file]: 'A dropped\n' }, 'A dropped without a word');
    assert.equal(rangeTouchesStations({ spawn: spawnSync, root: r.dir, range: `${base}..${tip}` }), true);
    const { spawn, calls } = fakeEpr({ status: 0, stdout: 'nothing refused\n' });
    checkStationHistory({ env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` }, root: r.dir, spawn, epr: FAKE });
    assert.equal(calls.length, 1);
  });
}

test('only dev and main are judged', (t) => {
  const { dir, base, tip } = pushed(t);
  const { spawn, calls } = fakeEpr({ status: EXIT_REFUSED, stdout: 'x\n' });
  const rows = checkStationHistory({ env: { GATE_PUSH_REFS: `refs/heads/self/topic ${tip} ${base}` }, root: dir, spawn, epr: FAKE });
  assert.deepEqual(rows, []);
  assert.equal(calls.length, 0);
});

test('a push that names no range it can judge prints why and passes', (t) => {
  const { dir, tip } = pushed(t);
  const { spawn, calls } = fakeEpr({ status: EXIT_REFUSED, stdout: 'x\n' });
  const zero = '0'.repeat(40);
  const cases = [
    [`refs/heads/dev ${tip} ${zero}`, /this push creates dev/],
    [`refs/heads/main ${zero} ${tip}`, /this push deletes it/],
    [`refs/heads/dev ${tip} ${'1'.repeat(40)}`, /the destination tip 111111111111 is not in this clone/],
  ];
  for (const [refs, why] of cases) {
    const rows = checkStationHistory({ env: { GATE_PUSH_REFS: refs }, root: dir, spawn, epr: FAKE });
    assert.equal(rows.length, 1, refs);
    assert.equal(rows[0].level, 'WARN');
    assert.match(rows[0].why, why);
  }
  assert.equal(calls.length, 0);
});

test('outside a push it does not run', (t) => {
  const { dir } = pushed(t);
  const { spawn, calls } = fakeEpr({});
  assert.deepEqual(checkStationHistory({ env: {}, root: dir, spawn, epr: FAKE }), []);
  assert.equal(calls.length, 0);
});

test('the mark holds only for the exact ref list it was written for', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'station-check-mark-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const mark = join(dir, 'mark');
  writeFileSync(mark, 'refs/heads/dev a b');
  assert.equal(stationCheckMarkHonoured({ GATE_STATION_CHECK_MARK: mark, GATE_PUSH_REFS: 'refs/heads/dev a b' }), true);
  assert.equal(stationCheckMarkHonoured({ GATE_STATION_CHECK_MARK: mark, GATE_PUSH_REFS: 'refs/heads/dev a c' }), false);
  assert.equal(stationCheckMarkHonoured({ GATE_PUSH_REFS: 'refs/heads/dev a b' }), false);
});
