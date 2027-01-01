// Every repository here is a throwaway one: a main checkout, the worktree of a session, and a bare forge. `berth`,
// `just` and the hook are small stand-ins. brit is the device's own.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { test } from 'node:test';
import { readStat } from './gate-stop.mjs';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { git } from './suite-inventory.mjs';

const DEV = 'refs/heads/dev';
const CLAIM = 'echo "[pre-push] Phase L: claiming dev-integration (ttl 600s)"';
const LANE_NO = `${CLAIM}\necho "[pre-push] REFUSED: this push needs dev-integration (reason above). Your gates are recorded; push again when it is free."\nexit 1`;
const RED = 'echo "=== gate doorway"\necho "step-failed test 101"\necho "  PRE-PUSH GATE: FAILED (4s)"\necho "  Failed: doorway"\nexit 1';

/** `hook`, `agent` and `prep` are shell text. `hooks` holds texts for the first pushes, one each, before `hook`. */
function world(t, { hooks = [], hook, agent, prep = '', husky = true, lease = false } = {}) {
  const dir = scratchDir(t);
  const [root, forge, bin, log, mine] = ['root', 'forge.git', 'bin', 'log', 'mine'].map(name => join(dir, name));
  for (const made of [root, bin]) mkdirSync(made);
  const repo = scratchRepo(root);
  const A = repo.commit(null, { a: '1', '.gitignore': '.husky/_\n.worktrees\n', justfile: '', '.husky/pre-push': '' });
  const B = repo.commit(A, { a: '2' });
  const other = repo.commit(A, { b: '1' });
  repo.run(['update-ref', '--no-deref', 'HEAD', A]);
  git(['init', '-q', '--bare', '--template=', '-b', 'dev', forge], { cwd: dir });
  repo.run(['remote', 'add', 'origin', forge]);
  repo.run(['push', '-q', 'origin', `${A}:${DEV}`, `${other}:refs/heads/other`]);
  git(['worktree', 'add', '-q', '--detach', mine, B], { cwd: root });
  writeFileSync(log, '');
  const program = (path, text) => { writeFileSync(path, `#!/bin/bash\n${text}\n`); chmodSync(path, 0o755); };
  program(join(bin, 'berth'), `echo '${JSON.stringify({ mooring: { session: 's' }, leases: lease ? { 'dev-integration': { claimed_at: 1 } } : {} })}'`);
  const settled = join(root, '.git/landing/settle.log');
  // What the landing agent does: it waits for the transfer, and then writes its line.
  const settles = agent ?? `( for i in $(seq 200); do [ "$(git --git-dir='${forge}' rev-parse ${DEV})" = "$sent" ] && { echo "T settle $sent landed dev=\${sent:0:12} tool=brit held=1s released=ok" >> '${settled}'; break; }; sleep .05; done ) </dev/null >/dev/null 2>&1 &`;
  const passes = hook ?? `echo "[pre-push] a check"\n${CLAIM}\necho "[pre-push] Phase L: landing \${sent:0:12} on x as a fast-forward"\n${settles}`;
  const text = `read -r _ sent to _\necho "push $sent $to" >> '${log}'\nn=$(grep -c ^push '${log}')\n${hooks.map((one, at) => `if [ "$n" = ${at + 1} ]; then\n${one}\nfi`).join('\n')}\n${passes}`;
  const ready = join(dir, 'hook');
  program(ready, text);
  program(join(bin, 'just'), `echo "prep $4" >> '${log}'\n${prep}\n${husky ? `mkdir -p "$4/.husky/_" && cp '${ready}' "$4/.husky/_/pre-push"` : ''}`);
  const setDev = oid => git(['update-ref', DEV, oid], { cwd: forge });
  /** Starts the program as a session does. `during(child, said)` runs beside it. */
  const go = async ({ during, env = {} } = {}) => {
    const child = spawn(process.execPath, [resolve(import.meta.dirname, 'landing-handoff.mjs')], { cwd: mine, stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, HUSKY: '', PATH: `${bin}:${process.env.PATH}`, LANDING_HANDOFF_RETRY_S: '0.05', LANDING_HANDOFF_SETTLE_S: '5', ...env } });
    t.after(() => child.kill('SIGKILL'));
    let out = '';
    for (const stream of [child.stdout, child.stderr]) stream.setEncoding('utf8').on('data', more => { out += more; });
    const ended = new Promise(done => { child.on('close', done); });
    await during?.(child, () => out);
    const code = await ended;
    const calls = readFileSync(log, 'utf8').trim().split('\n').filter(Boolean);
    return { code, out, last: out.trim().split('\n').at(-1), pushes: calls.filter(call => call.startsWith('push')), preps: calls.filter(call => call.startsWith('prep')) };
  };
  return { A, B, other, dir, root, forge, mine, log, repo, go, setDev, dev: () => git(['rev-parse', DEV], { cwd: forge }).trim(),
    kept: () => (existsSync(join(root, '.worktrees')) ? readdirSync(join(root, '.worktrees')).sort() : []), queue: join(root, '.git/landing/handoff-queue') };
}
const until = async what => { for (const end = Date.now() + 30_000; !what();) { assert.ok(Date.now() < end, 'waited in vain'); await pause(20); } };

test('the commit that was handed over lands, a later commit of the session is not sent, and only its own worktree goes', async t => {
  const w = world(t, { prep: 'touch "$LATER"; while [ ! -e "$LATER.done" ]; do sleep .02; done' });
  const later = join(w.dir, 'later');
  git(['worktree', 'add', '-q', '--detach', join(w.root, '.worktrees/handoff-of-another'), w.A], { cwd: w.root });
  const C = w.repo.commit(w.B, { a: '3' });
  const r = await w.go({ env: { LATER: later }, during: async () => {
    await until(() => existsSync(later));
    git(['checkout', '-q', '--detach', C], { cwd: w.mine });
    writeFileSync(`${later}.done`, '');
  } });
  assert.equal(r.code, 0, r.out);
  assert.match(r.last, /^handoff: LANDED: /);
  assert.equal(w.dev(), w.B);
  assert.deepEqual(r.pushes, [`push ${w.B} ${DEV}`]);
  assert.equal(git(['rev-parse', 'HEAD'], { cwd: w.mine }).trim(), C);
  assert.deepEqual(w.kept(), ['handoff-of-another']);
  assert.deepEqual(readdirSync(w.queue), []);
});

test('a red gate is told by name, does not land, is not tried again, and its worktree stays', async t => {
  const w = world(t, { hook: RED });
  const r = await w.go();
  assert.equal(r.code, 4, r.out);
  assert.match(r.last, /^handoff: RED: did not land: .*Failed: doorway.*Worktree kept: /);
  assert.deepEqual([w.dev(), r.pushes.length, w.kept().length], [w.A, 1, 1]);

  const late = world(t, { hook: `git --git-dir="$FORGE" update-ref ${DEV} "$TO"\n${RED}` });
  const s = await late.go({ env: { FORGE: late.forge, TO: late.other } });
  assert.equal(s.code, 4, s.out);
  assert.ok(s.last.includes(late.other), s.last);
});

test('a dev that moved stops it before the worktree, and during the preparation before the push', async t => {
  const before = world(t);
  before.setDev(before.other);
  const first = await before.go();
  assert.equal(first.code, 5, first.out);
  assert.ok(first.last.includes(before.other), first.last);
  assert.deepEqual([first.pushes, first.preps, before.kept()], [[], [], []]);

  const w = world(t, { prep: 'git --git-dir="$FORGE" update-ref refs/heads/dev "$TO"' });
  const r = await w.go({ env: { FORGE: w.forge, TO: w.other } });
  assert.equal(r.code, 5, r.out);
  assert.match(r.last, /nothing was pushed/);
  assert.deepEqual([r.pushes, w.dev()], [[], w.other]);
});

test('a push that was refused only the lane is made again, three pushes at most', async t => {
  const w = world(t, { hooks: [LANE_NO] });
  const r = await w.go();
  assert.equal(r.code, 0, r.out);
  assert.deepEqual([w.dev(), r.pushes.length], [w.B, 2]);

  const never = world(t, { hook: LANE_NO });
  const s = await never.go();
  assert.equal(s.code, 3, s.out);
  assert.deepEqual([never.dev(), s.pushes.length], [never.A, 3]);
});

test('a refusal that is not about the lane is not tried again', async t => {
  const w = world(t, { hook: `${CLAIM}\necho "[pre-push] REFUSED: alpha-fleet is held by a watcher (above); dev-integration is released. Nothing was pushed."\nexit 1` });
  const r = await w.go();
  assert.equal(r.code, 3, r.out);
  assert.deepEqual([w.dev(), r.pushes.length], [w.A, 1]);
});

test('a push whose end is not known is not made again', async t => {
  const refused = world(t);
  mkdirSync(join(refused.forge, 'hooks'), { recursive: true });
  writeFileSync(join(refused.forge, 'hooks/pre-receive'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
  const r = await refused.go();
  assert.equal(r.code, 6, r.out);
  assert.deepEqual([refused.dev(), r.pushes.length], [refused.A, 1]);

  // The lane is refused, which alone would be tried again, and then the forge gives no answer.
  const away = world(t, { hook: `mv "$FORGE" "$FORGE.away"\n${LANE_NO}` });
  const s = await away.go({ env: { FORGE: away.forge } });
  assert.equal(s.code, 6, s.out);
  assert.equal(s.pushes.length, 1);
});

test('it is not called landed without a line of the hook, or without its settle line', async t => {
  const settle = world(t, { agent: '' });
  const r = await settle.go({ env: { LANDING_HANDOFF_SETTLE_S: '1' } });
  assert.equal(r.code, 6, r.out);
  assert.match(r.last, /no settle line/);
  assert.equal(settle.kept().length, 1);

  const silent = world(t, { hook: 'mkdir -p "${SETTLED%/*}"\necho "T settle $sent landed dev=x" >> "$SETTLED"' });
  const s = await silent.go({ env: { SETTLED: join(silent.root, '.git/landing/settle.log') } });
  assert.equal(s.code, 6, s.out);
  assert.match(s.last, /hook said nothing/);
  assert.equal(silent.dev(), silent.B);
});

test('a commit that another push lands meanwhile is not called landed by this one', async t => {
  const meanwhile = 'git push -q "$FORGE" "$sent:refs/heads/dev"\nmkdir -p "${SETTLED%/*}"\necho "T settle $sent landed dev=x" >> "$SETTLED"';
  for (const [no, code, says] of [[RED, 4, /^handoff: RED: dev has the commit, but not by this push.*Failed: doorway/], [LANE_NO, 6, /another push landed it/]]) {
    const w = world(t, { hook: `echo "[pre-push] a check"\n${meanwhile}\n${no}` });
    const r = await w.go({ env: { FORGE: w.forge, SETTLED: join(w.root, '.git/landing/settle.log') } });
    assert.equal(r.code, code, r.out);
    assert.match(r.last, says);
    assert.deepEqual([w.dev(), r.pushes.length, w.kept().length], [w.B, 1, 1]);
  }
});

test('a candidate that is red on the moved base is told as red', async t => {
  const w = world(t, { hook: `git --git-dir="$FORGE" update-ref ${DEV} "$TO"\n${CLAIM}\necho "[pre-push] REFUSED: candidate rebased to abc is red on the moved base"\nexit 1` });
  const r = await w.go({ env: { FORGE: w.forge, TO: w.other } });
  assert.equal(r.code, 4, r.out);
  assert.ok(r.last.includes(w.other), r.last);
});

test('a commit that dev holds under a tip that is not here yet is told as there already', async t => {
  const w = world(t);
  const away = join(w.dir, 'away');
  git(['clone', '-q', w.forge, away], { cwd: w.dir });
  git(['fetch', '-q', w.root, w.B], { cwd: away });
  git(['checkout', '-q', '--detach', w.B], { cwd: away });
  git(['-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '--allow-empty', '-m', 'next'], { cwd: away });
  git(['push', '-q', 'origin', `HEAD:${DEV}`], { cwd: away });
  const r = await w.go();
  assert.equal(r.code, 3, r.out);
  assert.match(r.last, /dev has this commit already/);
  assert.deepEqual([r.pushes, r.preps], [[], []]);
});

test('a setting of the caller that runs fewer checks does not reach the hook, and one that asks for more does', async t => {
  const w = world(t, { hook: `env | grep -E '^(GATE_|SKIP_)' | sort > "$SEEN"\n${RED}` });
  const seen = join(w.dir, 'seen');
  await w.go({ env: { SEEN: seen, GATE_RECIPE_SELECT: 'on', GATE_NARROW: 'on', GATE_ORACLE: 'path', SKIP_SWEETTEST: '1', GATE_CONFLICTS: 'on' } });
  const names = readFileSync(seen, 'utf8');
  assert.doesNotMatch(names, /RECIPE_SELECT|NARROW|ORACLE|SKIP_/);
  assert.match(names, /^GATE_CONFLICTS=on$/m);
  assert.match(names, /^GATE_EVIDENCE=reuse$/m);
});

test('a worktree without the hook does not push', async t => {
  // brit itself refuses a missing directory, and sends without a word when only the hook is missing.
  const w = world(t, { husky: false, prep: 'mkdir -p "$4/.husky/_"' });
  const r = await w.go();
  assert.equal(r.code, 3, r.out);
  assert.match(r.last, /pre-push/);
  assert.deepEqual([w.dev(), r.pushes], [w.A, []]);

  const off = world(t);
  mkdirSync(join(off.dir, 'config/husky'), { recursive: true });
  writeFileSync(join(off.dir, 'config/husky/init.sh'), 'export HUSKY=0\n');
  const s = await off.go({ env: { XDG_CONFIG_HOME: join(off.dir, 'config') } });
  assert.equal(s.code, 3, s.out);
  assert.deepEqual([off.dev(), s.pushes], [off.A, []]);
});

test('changes that are not committed, HUSKY=0 and a lane held by hand refuse', async t => {
  const w = world(t);
  assert.equal((await w.go({ env: { HUSKY: '0' } })).code, 2);
  writeFileSync(join(w.mine, 'a'), 'mine');
  assert.equal((await w.go()).code, 3);
  const held = world(t, { lease: true });
  const r = await held.go();
  assert.equal(r.code, 3, r.out);
  assert.match(r.last, /by hand/);
  assert.deepEqual([held.dev(), r.pushes], [held.A, []]);
});

test('the one before it is waited for, and one that is gone is passed over', async t => {
  const w = world(t);
  mkdirSync(w.queue, { recursive: true });
  const before = spawn('sleep', ['60']);
  t.after(() => before.kill('SIGKILL'));
  // The process id of the living one with another start time: a number that was given out again.
  writeFileSync(join(w.queue, `1000000000000-${before.pid}-1-deadbeef0000`), '');
  writeFileSync(join(w.queue, `1000000000001-${before.pid}-${readStat(before.pid).start}-cafecafe0000`), '');
  const r = await w.go({ during: async (child, said) => {
    await until(() => said().includes('waiting for') || child.exitCode !== null);
    assert.match(said(), /before this one: cafecafe0000\n/);
    await pause(700);
    assert.equal(readFileSync(w.log, 'utf8'), '', 'nothing is prepared before its turn');
    before.kill('SIGKILL');
  } });
  assert.equal(r.code, 0, r.out);
  assert.equal(w.dev(), w.B);
  assert.deepEqual(readdirSync(w.queue), []);
});

test('two at once take turns', async t => {
  const w = world(t, { prep: 'sleep 1' });
  const both = await Promise.all([w.go(), w.go()]);
  assert.deepEqual(both.map(r => r.code).sort(), [0, 3], both.map(r => r.out).join('\n'));
  assert.ok(both.some(r => r.out.includes('waiting for the hand-over before this one')));
  assert.equal(readFileSync(w.log, 'utf8').match(/^prep/gm).length, 1, 'the second finds its commit on dev and prepares nothing');
});

test('a signal ends the push that it started and nothing else', async t => {
  const w = world(t, { hook: 'echo $$ > "$PID"\nsleep 60 &\necho $! >> "$PID"\nwait' });
  const file = join(w.dir, 'pid');
  const bystander = spawn('sleep', ['60'], { cwd: w.mine });
  t.after(() => bystander.kill('SIGKILL'));
  const r = await w.go({ env: { PID: file }, during: async child => {
    await until(() => existsSync(file) && readFileSync(file, 'utf8').split('\n').length === 3);
    child.kill('SIGTERM');
  } });
  assert.equal(r.code, 143, r.out);
  assert.match(r.last, /^handoff: STOPPED: /);
  for (const pid of readFileSync(file, 'utf8').trim().split('\n')) assert.ok([undefined, 'Z'].includes(readStat(pid)?.state), `${pid} still runs`);
  assert.equal(readStat(bystander.pid)?.ppid, process.pid);
  assert.equal(w.dev(), w.A);
});
