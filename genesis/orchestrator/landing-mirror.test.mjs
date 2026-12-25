// Every repository here is a throwaway one, and the forge is a bare repository beside it.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { britEnv, britRunner, mirror, twoAddresses } from './landing-mirror.mjs';
import { git, gitEnv } from './suite-inventory.mjs';

const REF = 'refs/heads/trial';

/** A local line A, B, C and a side commit S from A, with the forge at `at`. */
function world(t, at = 'A') {
  const dir = scratchDir(t);
  const [local, forge] = [join(dir, 'local'), join(dir, 'forge.git')];
  mkdirSync(local);
  const repo = scratchRepo(local);
  const A = repo.commit(null, { a: '1' });
  const B = repo.commit(A, { a: '2' });
  const C = repo.commit(B, { a: '3' });
  const S = repo.commit(A, { b: '1' });
  const tips = { A, B, C, S };
  git(['init', '-q', '--bare', '--template=', '-b', 'dev', forge], { cwd: dir });
  repo.run(['remote', 'add', 'origin', forge]);
  repo.run(['push', '-q', 'origin', `${A}:refs/heads/seed`, `${C}:refs/heads/line`, `${S}:refs/heads/side`]);
  const setForge = oid => git(['update-ref', ...(oid ? [REF, oid] : ['-d', REF])], { cwd: forge });
  setForge(tips[at]);
  repo.run(['update-ref', REF, C]);
  const refs = where => git(['for-each-ref', '--format=%(refname) %(objectname)'], { cwd: where });
  /** Runs the mirror and says what moved, on both sides. */
  const go = (options = {}) => {
    const before = [refs(local), refs(forge)];
    const answer = mirror({ root: local, remote: 'origin', ref: REF, ...options });
    return { ...answer, moved: [refs(local) !== before[0], refs(forge) !== before[1]], tip: git(['for-each-ref', '--format=%(objectname)', REF], { cwd: forge }).trim() };
  };
  /** The real tool, with the forge moved just before the push. */
  const racing = oid => args => { if (args[0] === 'push') setForge(oid); return britRunner(local)(args); };
  return { ...tips, dir, local, forge, repo, setForge, go, racing };
}

test('no setting of Git\'s own reaches brit, from this process or from a caller', t => {
  process.env.GIT_DIR = '/elsewhere';
  t.after(() => { delete process.env.GIT_DIR; });
  const env = britEnv({ GIT_SSH_COMMAND: 'another', GIT_TERMINAL_PROMPT: '1', KEPT: 'yes' });
  assert.deepEqual(Object.entries(env).filter(([name]) => name.startsWith('GIT_')).sort(), [['GIT_NO_REPLACE_OBJECTS', '1'], ['GIT_TERMINAL_PROMPT', '0']]);
  assert.equal(env.KEPT, 'yes');
});

test('a forge at the local tip is left alone', t => {
  const { C, go, local } = world(t, 'C');
  const asked = [];
  const w = go({ run: args => { asked.push(args[0]); return britRunner(local)(args); } });
  assert.deepEqual([w.state, w.local, w.forge, w.moved, asked.includes('push')], ['unchanged', C, C, [false, false], false]);
});

test('a forge that is behind is fast-forwarded, and nothing else moves', t => {
  const { A, C, go, forge } = world(t, 'A');
  const side = git(['rev-parse', 'refs/heads/side'], { cwd: forge });
  const w = go();
  assert.deepEqual([w.state, w.from, w.tip, w.moved], ['forwarded', A, C, [false, true]]);
  assert.equal(git(['rev-parse', 'refs/heads/side'], { cwd: forge }), side);
  assert.equal(go().state, 'unchanged');
});

test('a forge that is ahead, diverged or unknown stops it, and both tips are named', t => {
  const { A, C, S, go, repo, setForge, forge } = world(t, 'S');
  const diverged = go();
  assert.deepEqual([diverged.state, diverged.local, diverged.forge, diverged.moved], ['stopped', C, S, [false, false]]);
  assert.match(diverged.why, /diverged/);
  setForge(C);
  repo.run(['update-ref', REF, A]);
  const ahead = go();
  assert.deepEqual([ahead.state, ahead.local, ahead.forge, ahead.moved], ['stopped', A, C, [false, false]]);
  assert.match(ahead.why, /ahead/);
  const env = { ...gitEnv(), GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' };
  const foreign = git(['commit-tree', `${C}^{tree}`, '-p', C, '-m', 'made on the forge'], { cwd: forge, env }).trim();
  setForge(foreign);
  const unknown = go();
  assert.deepEqual([unknown.state, unknown.forge, unknown.moved], ['stopped', foreign, [false, false]]);
  assert.match(unknown.why, /cannot place/);
});

test('a forge that cannot be read, or lacks the branch, stops it', t => {
  const { C, go, setForge, dir } = world(t);
  const lost = go({ remote: join(dir, 'nowhere.git') });
  assert.deepEqual([lost.state, lost.local, lost.forge, lost.moved], ['stopped', C, null, [false, false]]);
  assert.match(lost.why, /could not be read/);
  setForge(null);
  const absent = go();
  assert.equal(absent.state, 'stopped');
  assert.match(absent.why, /creates none/);
});

test('a remote that is pushed to another address than it is read from stops it', t => {
  const { A, C, go, dir, forge, repo } = world(t);
  const other = join(dir, 'other.git');
  git(['clone', '-q', '--bare', forge, other], { cwd: dir });
  const tipOf = where => git(['rev-parse', REF], { cwd: where }).trim();
  const held = why => {
    const w = go();
    assert.deepEqual([w.state, w.local, w.moved, tipOf(other)], ['stopped', C, [false, false], A]);
    assert.match(w.why, why);
  };
  repo.run(['config', 'remote.origin.pushurl', other]);
  held(/pushed to .*other\.git/);
  // The address it was read from, and a second one.
  repo.run(['config', 'remote.origin.pushurl', forge]);
  repo.run(['config', '--add', 'remote.origin.pushurl', other]);
  held(/forge\.git, .*other\.git/);
  repo.run(['config', '--unset-all', 'remote.origin.pushurl']);
  repo.run(['config', `url.${other}.pushInsteadOf`, forge]);
  held(/pushed to .*other\.git/);
  repo.run(['config', '--unset', `url.${other}.pushInsteadOf`]);
  assert.equal(go().state, 'forwarded');
});

test('a branch that is a symbolic ref stops it, here and on the forge', t => {
  const { A, C, go, repo, forge, setForge } = world(t);
  const symbolic = (cwd, target) => git(['symbolic-ref', REF, target], { cwd });
  symbolic(forge, 'refs/heads/seed');
  const there = go();
  assert.deepEqual([there.state, there.local, there.forge, there.moved], ['stopped', C, null, [false, false]]);
  assert.match(there.why, /on the forge is a symbolic ref to refs\/heads\/seed/);
  git(['symbolic-ref', '--delete', REF], { cwd: forge });
  setForge(A);
  repo.run(['update-ref', 'refs/heads/main', C]);
  symbolic(repo.dir, 'refs/heads/main');
  const here = go();
  assert.deepEqual([here.state, here.forge, here.moved], ['stopped', null, [false, false]]);
  assert.match(here.why, /leads to main/);
  // A tag of the same name is no reason to stop.
  repo.run(['symbolic-ref', '--delete', REF]);
  repo.run(['update-ref', REF, C]);
  repo.run(['update-ref', 'refs/tags/trial', A]);
  assert.equal(go().state, 'forwarded');
});

test('a forge that moves between the read and the push is not overwritten', t => {
  const { B, C, S, go, racing, setForge, A } = world(t);
  // Still behind the local tip, so only the named tip in the push stops this one.
  const forward = go({ run: racing(B) });
  assert.deepEqual([forward.state, forward.local, forward.forge, forward.tip], ['stopped', C, B, B]);
  assert.match(forward.why, /did not go through/);
  setForge(A);
  const sideways = go({ run: racing(S) });
  assert.deepEqual([sideways.state, sideways.forge, sideways.tip], ['stopped', S, S]);
  // The very commit got there another way first: the end is right, and this push did not do it.
  setForge(A);
  const same = go({ run: racing(C) });
  assert.deepEqual([same.state, same.forge, same.from, same.tip], ['already-there', C, A, C]);
  assert.match(same.why, /did not go through/);
});

test('dev and main are refused before anything is read', t => {
  const { go } = world(t);
  for (const ref of ['refs/heads/dev', 'refs/heads/main', 'refs/heads/Dev']) {
    const w = go({ ref, run: () => assert.fail('nothing is run') });
    assert.deepEqual([w.state, w.moved], ['stopped', [false, false]]);
    assert.match(w.why, /rebase this checkout/);
  }
});

test('a push that says it worked is believed only when the forge is at the tip', t => {
  const { A, go, local } = world(t);
  const run = args => (args[0] === 'push' ? { status: 0, stdout: '', stderr: '' } : britRunner(local)(args));
  const w = go({ run });
  assert.deepEqual([w.state, w.forge], ['stopped', A]);
});

test('a push whose result cannot be read is unknown, and not a stop that changed nothing', t => {
  const { C, go, local, dir } = world(t);
  let pushed = false;
  const run = args => {
    if (pushed) return { status: 128, stdout: '', stderr: 'no route' };
    pushed = args[0] === 'push';
    return britRunner(local)(args);
  };
  const w = go({ run });
  assert.deepEqual([w.state, w.local, w.forge, w.tip, w.moved], ['unknown', C, null, C, [false, true]]);
  assert.match(w.why, /could not be read: no route/);
  // By hand, with a brit that loses the forge once it has pushed.
  mkdirSync(join(dir, 'bin'));
  const answers = { 'rev-parse --verify': C, 'rev-parse --abbrev-ref': 'trial', remote: 'forge' };
  writeFileSync(join(dir, 'bin/brit'), `#!${process.execPath}
const [fs, argv, answers] = [require('node:fs'), process.argv.slice(2), ${JSON.stringify(answers)}];
const flag = ${JSON.stringify(join(dir, 'pushed'))};
if (argv[0] === 'push') fs.writeFileSync(flag, '');
else if (argv[0] !== '--format') console.log(answers[argv.slice(0, 2).join(' ')] ?? answers[argv[0]] ?? '');
else if (fs.existsSync(flag)) process.exit(1);
else console.log(JSON.stringify([{ Direct: { path: '${REF}', object: '${'0'.repeat(40)}' } }]));
`, { mode: 0o755 });
  const r = spawnSync(process.execPath, [join(import.meta.dirname, 'landing-mirror.mjs'), '--root', local, 'origin', REF],
    { encoding: 'utf8', env: { ...process.env, PATH: `${join(dir, 'bin')}:${process.env.PATH}` } });
  assert.deepEqual([r.status, JSON.parse(r.stdout).state], [4, 'unknown']);
});

test('the repository\'s own pre-push hook still decides', t => {
  const { A, go, local } = world(t);
  const hooks = join(local, '.git/hooks');
  mkdirSync(hooks, { recursive: true });
  writeFileSync(join(hooks, 'pre-push'), '#!/bin/sh\n[ "$HUSKY" = 0 ] && exit 0\necho held by the hook >&2\nexit 1\n');
  const before = process.env.HUSKY;
  process.env.HUSKY = '0'; // The hook's own way out does not reach it from here.
  t.after(() => { if (before === undefined) delete process.env.HUSKY; else process.env.HUSKY = before; });
  chmodSync(join(hooks, 'pre-push'), 0o755);
  const w = go();
  assert.deepEqual([w.state, w.forge, w.tip], ['stopped', A, A]);
});

test('only a full branch ref and a plain remote are taken', t => {
  const { local, go } = world(t);
  for (const ref of ['dev', 'refs/tags/x', '+refs/heads/dev', 'refs/heads/*', 'refs/heads/a:refs/heads/dev']) assert.equal(go({ ref }).why, 'name one remote and one full branch ref', ref);
  assert.equal(go({ remote: '--force' }).why, 'name one remote and one full branch ref');
  const cli = (...args) => { const r = spawnSync(process.execPath, [join(import.meta.dirname, 'landing-mirror.mjs'), '--root', local, ...args], { encoding: 'utf8' }); return [r.status, JSON.parse(r.stdout).state]; };
  assert.deepEqual([cli('origin'), cli('origin', REF), cli('origin', REF)], [[3, 'stopped'], [0, 'forwarded'], [0, 'unchanged']]);
  assert.deepEqual(cli('--timeout', '5', 'origin', REF), [3, 'stopped']);
});

/** What is said of a remote with these addresses to read from and to push to. */
const said = (from, to) => twoAddresses(args => ({ status: 0, stdout: [].concat(args.includes('--push') ? to : from).join('\n') }), 'origin');
const HTTPS = 'https://github.com/o/r.git';

for (const [form, from, to] of [
  ['https and the short ssh form', HTTPS, 'git@github.com:o/r.git'],
  ['https and an ssh URL', HTTPS, 'ssh://git@github.com/o/r'],
  ['an ssh URL and the short form', 'ssh://git@github.com/o/r', 'git@github.com:o/r.git'],
  ['the short form without a user', HTTPS, 'github.com:o/r'],
  ['a short form with a leading slash', HTTPS, 'git@github.com:/o/r.git'],
  ['a path that ends in a slash', HTTPS, 'https://github.com/o/r/'],
  ['a host in capitals', HTTPS, 'git@GitHub.com:o/r.git'],
  ['default ports that are named', 'https://github.com:443/o/r', 'ssh://git@github.com:22/o/r'],
  ['a user and a token on one side', 'https://me:tok@github.com/o/r', HTTPS],
  ['another user on GitHub', 'alice@github.com:o/r', 'ssh://git@github.com/o/r.git'],
  ['a leading slash on GitHub', 'git@github.com:/o/r', 'git@github.com:o/r'],
  ['the same other port of the same service', 'ssh://a@h.org:2222/o/r', 'ssh://a@h.org:2222/o/r/'],
  ['two ssh forms of a path from the root', 'ssh://git@h.org/o/r.git', 'git@h.org:/o/r.git'],
  ['two ssh forms of a path from a home', 'ssh://git@h.org/~x/r', 'git@h.org:~x/r'],
  ['two https forms on another host', 'https://h.org/o/r.git', 'https://me@h.org/o/r.git'],
  ['one address that cannot be parsed, twice', '/srv/r.git', '/srv/r.git'],
]) test(`one repository: ${form}`, () => assert.equal(said(from, to), undefined));

for (const [form, from, to] of [
  ['another host', HTTPS, 'git@gitlab.com:o/r.git'],
  ['another path', HTTPS, 'git@github.com:o/other.git'],
  ['a path in other letters', HTTPS, 'git@github.com:O/r.git'],
  ['https and ssh on another host', 'https://h.org/o/r', 'alice@h.org:/o/r'],
  ['another ssh user', 'git@h.org:o/r', 'alice@h.org:o/r'],
  ['another user on the same other port', 'ssh://a@h.org:2222/o/r', 'ssh://b@h.org:2222/o/r'],
  ['an ssh user on one side only', 'git@h.org:o/r', 'h.org:o/r'],
  ['a path from the root and one from the home', 'git@h.org:o/r', 'git@h.org:/o/r'],
  ['an ssh URL and the short form of another path', 'ssh://git@h.org/o/r', 'git@h.org:o/r'],
  ['a home and a directory of that name', 'ssh://git@h.org/~x/r', 'git@h.org:/~x/r'],
  ['a host whose name ends like GitHub', 'git@notgithub.com:o/r', 'alice@notgithub.com:o/r'],
  ['`r` and `r.git` on another host', 'git@h.org:o/r', 'git@h.org:o/r.git'],
  ['another port', HTTPS, 'ssh://git@github.com:2222/o/r'],
  ['one other port for two services', 'https://h.org:8443/o/r', 'ssh://h.org:8443/o/r'],
  ['two addresses to read from', [HTTPS, HTTPS], HTTPS],
  ['two addresses to push to', HTTPS, ['git@github.com:o/r.git', 'git@github.com:o/r.git']],
  ['no address to push to', HTTPS, []],
  ['two that cannot be parsed', '/srv/r', '/srv/r.git'],
  ['a scheme that is not taken for another', 'http://github.com/o/r', HTTPS],
]) test(`not one repository: ${form}`, () => assert.match(said(from, to), /must be one address of the same repository/));

test('a refusal shows the host and the path, and no user, password or token', () => {
  for (const secret of ['https://me:s3cret@github.com/o/r', 'https://s3cret@github.com/o/r', 'https://me:s3cret@x@github.com/o/r', 'https://me:12/s3cret@github.com/o/r',
    'me:s3cret@github.com:o/r', 'http://me:s3cret@github.com/o/r', 'https://github.com/o/r?token=s3cret']) {
    for (const why of [said(secret, 'https://gitlab.com/o/r'), said('https://gitlab.com/o/r', secret), said([secret, secret], secret)]) {
      assert.match(why, /github\.com[/:]o\/r/);
      assert.doesNotMatch(why, /s3cret|me:/);
    }
  }
});
