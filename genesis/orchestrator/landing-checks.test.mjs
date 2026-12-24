import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { CHECKS, fromGuard, hookSites, runChecks, unnamedSites } from './landing-checks.mjs';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';

const HERE = import.meta.dirname;
const TOP = join(HERE, '../..');
const HOOK = readFileSync(join(TOP, '.husky/pre-push.bash'), 'utf8');
const PREFLIGHT = readFileSync(join(HERE, 'gate-preflight.mjs'), 'utf8');

test('every place the push can turn a change away is named by the list', () => {
  assert.deepEqual(unnamedSites(HOOK, PREFLIGHT), []);
  const { sites } = hookSites(HOOK, PREFLIGHT);
  assert.deepEqual(CHECKS.flatMap(check => check.sites).filter(site => !sites.has(site)), [], 'the list names a place the push no longer has');
  assert.equal(new Set(CHECKS.map(check => check.id)).size, CHECKS.length);
  for (const check of CHECKS) assert.ok(Boolean(check.skip) !== Boolean(check.run), check.id);
});

test('a check the push gains is found, however it refuses', () => {
  const gains = (hook, preflight = PREFLIGHT) => unnamedSites(hook, preflight);
  const add = text => HOOK.replace('# ── Fleet roll end', `${text}\n# ── Fleet roll end`);
  assert.deepEqual(gains(HOOK.replace("GATE_READING_LEGS=$'", () => String.raw`GATE_READING_LEGS=$'new-leg\ttoggle\tthe diff\n`)), ['leg:new-leg']);
  assert.deepEqual(gains(add('  leg_red new-check "why"')), ['leg:new-check']);
  assert.deepEqual(gains(add('  gate_step_reading "$NEW_STATUS" new-reading ran \\')), ['leg:new-reading']);
  assert.match(gains(add('  exit 7')).join(), /statements end the push/);
  assert.deepEqual(gains(add('# ── A new section ───\n  exit 1')), ['exit:A new section']);
  assert.deepEqual(gains(HOOK, PREFLIGHT.replace('...timed(() => checkEprBin({ env })),', '$&\n    ...timed(() => checkNew({ env })),')), ['preflight:checkNew']);
  assert.throws(() => gains(HOOK.replace('GATE_READING_LEGS=', 'OTHER=')), /could not be read/);
});

test('the paths that select a check are the push\'s own', () => {
  for (const { id, trigger } of CHECKS.filter(check => check.trigger)) assert.ok(HOOK.includes(trigger), id);
  assert.ok(HOOK.includes(String.raw`\[build:[a-z,-]+\]`), 'the dispatch tag');
  // Left out because it does not refuse by itself: hold the reason to the file that makes it true.
  assert.match(readFileSync(join(TOP, '.claude/scripts/dependabot-paydown.py'), 'utf8'), /get\("SECURITY_PAYDOWN", "warn"\)/);
});

test('a guard that did not decide is no pass', () => {
  assert.equal(fromGuard(null).status, 'pass');
  assert.equal(fromGuard([{ level: 'ok', why: '' }]).status, 'pass');
  assert.deepEqual(fromGuard([{ level: 'ok', why: '' }, { level: 'WARN', why: 'unread' }]), { status: 'cannot-run', cause: 'unread' });
  assert.deepEqual(fromGuard([{ level: 'WARN', why: 'unread' }, { level: 'REFUSED', why: 'cut' }]), { status: 'refuse', cause: 'cut' });
});

const long = 'line\n'.repeat(400);
const SAYS = name => `import os, sys\nrow = os.path.join('genesis/data', '${name}')\nif os.path.exists(row):\n    sys.stderr.write(open(row).read()); sys.exit(int(open(row).read().split()[0]))\n`;

/** A small predecessor with the real hook and preflight, and stand-ins for the programs that walk a tree. */
function world(t) {
  const dir = scratchDir(t);
  mkdirSync(join(dir, 'repo'));
  mkdirSync(join(dir, 'tmp'));
  const repo = scratchRepo(join(dir, 'repo'));
  const base = repo.commit(null, {
    '.husky/pre-push.bash': HOOK, 'genesis/orchestrator/gate-preflight.mjs': PREFLIGHT, '.gitmodules': '',
    '.claude/scripts/epr-meta-git-gate.py': SAYS('compose'), '.claude/scripts/habits-project.py': SAYS('habits'),
    '.claude/scripts/ci-ignore-projector.py': SAYS('ignore'),
    'genesis/orchestrator/scripts/t2-receipt.sh': '[ "$(cat "$4")" = refs/heads/dev ] || exit 9\n[ "$(cat "$6")" = "$(git rev-parse HEAD)" ] || exit 8\n! grep -q serving "$2"\n',
    'elohim/holochain/build-manifest.json': JSON.stringify({ pipeline: 'elohim-edge', jenkinsPath: 'e', steps: { 'build-edge-image': { inputs: { sources: ['app/edge/**'] } } } }),
    'genesis/data/long.md': long, 'genesis/data/plain.md': 'plain\n', 'genesis/docs/.epr-meta/x.habit.md': 'habit\n',
  });
  const ask = (changes, { from = base, message, env } = {}) => {
    const candidate = repo.commit(from, changes, message);
    const answer = runChecks({ root: repo.dir, predecessor: base, candidate, env: { ...process.env, TMPDIR: join(dir, 'tmp'), ...env } });
    assert.deepEqual(readdirSync(join(dir, 'tmp')), [], 'the scratch tree is gone');
    return { ...answer, bad: Object.fromEntries(answer.rows.filter(row => row.status !== 'pass').map(row => [row.check, row.status])) };
  };
  return { repo, base, ask };
}

test('a document edit passes every check, and one row each says so', t => {
  const { ask } = world(t);
  const answer = ask({ 'genesis/data/plain.md': 'more\n', 'genesis/docs/.epr-meta/x.habit.md': 'habit, and a line\n' });
  assert.deepEqual([answer.bad, answer.ok], [{}, true]);
  assert.deepEqual(answer.rows.map(row => row.check), CHECKS.filter(check => check.run).map(check => check.id));
  assert.deepEqual(answer.notApplicable.map(row => row.check), CHECKS.filter(check => check.skip).map(check => check.id));
});

test('each check that can run on the pair refuses what it is for', t => {
  const { repo, base, ask } = world(t);
  const refused = (changes, options) => { const answer = ask(changes, options); assert.equal(answer.ok, false); return answer.bad; };
  assert.deepEqual(refused({ 'genesis/data/long.md': 'line\n' }), { 'doc-cut': 'refuse' });
  assert.deepEqual(refused({ 'genesis/data/compose': '1 refused' }), { 'epr-meta-compose': 'refuse' });
  assert.deepEqual(refused({ 'genesis/data/habits': '1 stale', 'genesis/docs/.epr-meta/x.habit.md': 'more\n' }), { 'habit-register': 'refuse' });
  assert.deepEqual(refused({ 'genesis/data/ignore': '1 stale', 'genesis/docs/.epr-meta/x.habit.md': 'more\n' }), { 'ci-ignore-freshness': 'refuse' });
  assert.deepEqual(refused({ 'app/edge/x.ts': 'x' }), { 'fleet-roll': 'refuse' });
  assert.deepEqual(ask({ 'app/edge/x.ts': 'x' }, { message: 'x [edge:roll] asked for' }).bad, {});
  // The station check asks this device's epr for exactly the pair.
  const bin = scratchDir(t);
  writeFileSync(join(bin, 'epr'), '#!/bin/sh\necho "refused: $*"\nexit 3\n', { mode: 0o755 });
  const answer = ask({ 'genesis/docs/.epr-meta/x.stations.md': 'x\n' }, { env: { EPR_STORE: join(bin, 'none'), PATH: `${bin}:${process.env.PATH}` } });
  assert.deepEqual(answer.bad, { 'station-check': 'refuse' });
  assert.ok(answer.rows.find(row => row.check === 'station-check').cause.includes(`${base}..${answer.candidate}`));
  const beside = repo.commit(null, { 'genesis/data/plain.md': 'other\n' });
  assert.equal(runChecks({ root: repo.dir, predecessor: base, candidate: beside }).rows.find(row => row.check === 'fast-forward').status, 'refuse');
});

test('a check that cannot answer for the pair says so, and that is a refusal', t => {
  const { ask } = world(t);
  const held = (changes, options) => { const answer = ask(changes, options); assert.equal(answer.ok, false); return answer.bad; };
  assert.deepEqual(held({ 'genesis/data/plain.md': 'x\n' }, { message: 'x [build:app]' }), { 'dispatch-tags': 'cannot-run' });
  assert.deepEqual(held({ 'genesis/data/compose': '0 internal error, passing' }), { 'epr-meta-compose': 'cannot-run' });
  assert.deepEqual(held({ 'app/serving.ts': 'x' }), { 't2-receipt': 'cannot-run' });
  assert.deepEqual(held({ 'doorway/src/lib.rs': 'x' }), { 'rust-style': 'cannot-run', 'read-sets': 'cannot-run' });
  assert.deepEqual(held({ 'doorway/Cargo.toml': 'x' }), { 'rust-style': 'cannot-run', 'cargo-deny': 'cannot-run', 'cargo-lock': 'cannot-run' });
  assert.deepEqual(held({ 'genesis/data/humans/x.json': '{}' }), { 'humans-presences': 'cannot-run', 'account-packages': 'cannot-run' });
});

test('a candidate that changes the judge is refused, and its own version of a check does not run', t => {
  const { ask } = world(t);
  const mark = join(scratchDir(t), 'ran');
  const { ok, bad } = ask({ '.claude/scripts/epr-meta-git-gate.py': `open(${JSON.stringify(mark)}, 'w')\n` });
  assert.equal(ok, false);
  assert.deepEqual([bad.judge, bad['epr-meta-compose'], bad['t2-receipt']], ['refuse', 'cannot-run', 'cannot-run']);
  assert.equal(existsSync(mark), false);
});

test('a check the predecessor\'s push holds and the list does not name is a row that refuses', t => {
  const { repo, base } = world(t);
  const predecessor = repo.commit(base, { '.husky/pre-push.bash': HOOK.replace('# ── Fleet roll end', '  leg_red new-check "why"\n# ── Fleet roll end') });
  const answer = runChecks({ root: repo.dir, predecessor, candidate: repo.commit(predecessor, { 'genesis/data/plain.md': 'x\n' }) });
  assert.deepEqual([answer.ok, answer.rows[0].check, answer.rows[0].status], [false, 'leg:new-check', 'cannot-run']);
});

test('no switch of the caller, no checkout and no remote-tracking ref changes an answer', t => {
  const { repo, base, ask } = world(t);
  const cut = { 'genesis/data/long.md': 'line\n' };
  repo.run(['update-ref', 'refs/remotes/origin/dev', repo.commit(base, cut)]);
  const env = { GATE_PUSH_REFS: '', GATE_PUSH_TARGETS: 'refs/heads/self/x', GIT_DIR: '/nowhere', EPR_META_ACK: '1', SECURITY_PAYDOWN: 'off', T2_RECEIPT: 'off' };
  assert.deepEqual(ask(cut, { env }).bad, { 'doc-cut': 'refuse' });
  assert.deepEqual(ask({ 'genesis/data/plain.md': 'x\n' }, { env }).bad, {});
});

test('the command answers in JSON, and refuses a pair whose predecessor holds other programs', t => {
  const { repo, base } = world(t);
  const cli = (...args) => {
    const r = spawnSync(process.execPath, [join(HERE, 'landing-checks.mjs'), '--root', repo.dir, ...args], { encoding: 'utf8' });
    return [r.status, JSON.parse(r.stdout)];
  };
  const programs = readdirSync(HERE).filter(name => name.endsWith('.mjs') && !name.endsWith('.test.mjs'));
  const own = repo.commit(base, Object.fromEntries(programs.map(name => [`genesis/orchestrator/${name}`, readFileSync(join(HERE, name), 'utf8')])));
  const plain = repo.commit(own, { 'genesis/data/plain.md': 'x\n' });
  const [ok, answer] = cli(own, plain);
  assert.deepEqual([ok, answer.ok, answer.predecessor, answer.candidate], [0, true, own, plain]);
  assert.equal(cli(own, repo.commit(own, { 'genesis/data/long.md': 'x\n' }))[0], 3);
  const [stale, staleAnswer] = cli(base, repo.commit(base, { 'genesis/data/plain.md': 'x\n' }));
  assert.deepEqual([stale, staleAnswer.ok], [2, false]);
  assert.match(staleAnswer.error, /not the predecessor's/);
});
