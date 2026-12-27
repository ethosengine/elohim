// Every repository here is a throwaway one: an offering device, a judging device and a bare forge.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { carryCandidate, forgeRef, heldRef } from './landing-candidate.mjs';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { britRunner } from './landing-mirror.mjs';
import { git } from './suite-inventory.mjs';

/** A is on both devices. B and C follow it on the offering device only; S is beside them. */
function world(t) {
  const dir = scratchDir(t);
  const [here, there, forge] = ['here', 'there', 'forge.git'].map(name => join(dir, name));
  mkdirSync(here);
  const repo = scratchRepo(here);
  const A = repo.commit(null, { a: '1' });
  const B = repo.commit(A, { a: '2' });
  const C = repo.commit(B, { a: '3' });
  const S = repo.commit(A, { b: '1' });
  git(['init', '-q', '--bare', '--template=', '-b', 'dev', forge], { cwd: dir });
  repo.run(['remote', 'add', 'origin', forge]);
  repo.run(['push', '-q', 'origin', `${A}:refs/heads/dev`]);
  git(['clone', '-q', '--template=', forge, there], { cwd: dir });
  const refs = where => git(['for-each-ref', '--format=%(refname) %(objectname)'], { cwd: where }).trim().split('\n');
  const own = where => refs(where).filter(ref => !ref.startsWith('refs/remotes/'));
  const go = (act, options = {}) => carryCandidate({ act, root: ['put', 'pack'].includes(act) ? here : there, remote: 'origin', predecessor: A, candidate: C, ...options });
  const setForge = (ref, oid) => git(['update-ref', ref, oid], { cwd: forge });
  return { A, B, C, S, dir, here, there, forge, repo, refs, own, go, setForge };
}

test('a candidate is published once, taken and held, and no branch of either device moves', t => {
  const { A, C, here, there, forge, refs, own, go } = world(t);
  const before = [own(here), own(there)];
  assert.equal(go('put').state, 'published');
  assert.deepEqual(refs(forge), [`refs/heads/dev ${A}`, `${forgeRef(C)} ${C}`]);
  assert.equal(go('put').state, 'already-there');
  const w = go('take');
  assert.deepEqual([w.state, w.held], ['here', heldRef(C)]);
  assert.deepEqual([own(here), own(there)], [before[0], [...before[1], `${heldRef(C)} ${C}`]]);
  assert.equal(git(['show', `${heldRef(C)}:a`], { cwd: there }).trim(), '3');
});

test('a stopped take reports the fetch and the held ref read separately, without retrying', t => {
  const { B, C, there, go } = world(t);
  assert.equal(go('put').state, 'published');
  const real = britRunner(there);
  for (const read of [
    { status: null, signal: 'SIGTERM', error: new Error('interrupted'), stderr: 'read failed' },
    { status: 0, stdout: B },
  ]) {
    let reads = 0, fetches = 0;
    const run = args => {
      if (args[0] === 'fetch') {
        fetches++;
        return { status: 0, stderr: '\x1b[2K\rno negotiation was necessary' };
      }
      if (args[0] === 'rev-parse' && ++reads === 2) return read;
      return real(args);
    };
    const result = go('take', { run });
    assert.deepEqual([result.state, reads, fetches], ['stopped', 2, 1]);
    assert.match(result.why, /fetch status=0.*no negotiation was necessary.*rev-parse/);
    assert.doesNotMatch(result.why, /[\x1b\r\n]/);
    if (read.signal) assert.match(result.why, /rev-parse status=null signal=SIGTERM.*interrupted.*read failed/);
    else assert.ok(result.why.includes(`rev-parse status=0 oid=${B}`));
  }
});

test('the held commit still decides when the fetch ends badly after writing it', t => {
  const { C, there, go } = world(t);
  assert.equal(go('put').state, 'published');
  const real = britRunner(there);
  const run = args => {
    const result = real(args);
    if (args[0] !== 'fetch') return result;
    assert.equal(result.status, 0, result.stderr);
    return { ...result, status: 1, stderr: 'late fetch error' };
  };
  const result = go('take', { run });
  assert.deepEqual([result.state, result.held], ['here', heldRef(C)]);
});

test('a candidate that is held is read again without the forge', t => {
  const { C, there, go } = world(t);
  go('put');
  go('take');
  const asked = [];
  const run = args => { asked.push(args[0]); return britRunner(there)(args); };
  assert.equal(go('take', { run }).state, 'here');
  assert.deepEqual(asked.filter(name => !['rev-parse', 'merge-base'].includes(name)), []);
  assert.equal(go('take', { predecessor: C }).state, 'stopped');
});

test('an unpublished candidate and a branch at another commit are named, and nothing is fetched', t => {
  const { B, there, refs, go, setForge, C } = world(t);
  const before = refs(there);
  assert.match(go('take').why, /holds no such branch/);
  go('put', { candidate: B });
  setForge(forgeRef(C), B);
  assert.match(go('take').why, new RegExp(`is at ${B}`));
  assert.match(go('put').why, new RegExp(`is at ${B}`));
  assert.deepEqual(refs(there), before);
});

test('a branch that moves between the read and the fetch brings no other commit', t => {
  const { B, C, there, own, go, setForge } = world(t);
  go('put', { candidate: B });
  go('put');
  const before = own(there);
  const run = args => { if (args[0] === 'fetch') setForge(forgeRef(C), B); return britRunner(there)(args); };
  const w = go('take', { run });
  const held = own(there).filter(ref => !before.includes(ref));
  // The forge may still serve the exact commit, or refuse it. It is never another one.
  assert.deepEqual(held, w.state === 'here' ? [`${heldRef(C)} ${C}`] : []);
  setForge(forgeRef(C), C);
  assert.equal(go('take').state, 'here');
});

test('a candidate beside its predecessor is not published, and not called ready where it is held', t => {
  const { B, S, forge, refs, go } = world(t);
  const before = refs(forge);
  assert.match(go('put', { predecessor: B, candidate: S }).why, /does not descend/);
  assert.deepEqual(refs(forge), before);
  go('put', { candidate: S });
  assert.equal(go('take', { candidate: S }).state, 'here');
  assert.match(go('take', { predecessor: B, candidate: S }).why, /does not hold the predecessor/);
  go('put');
  go('take');
  assert.match(go('take', { predecessor: B, candidate: S }).why, /does not descend/);
});

test('a candidate goes by file while the forge is not asked at all', t => {
  const { A, C, dir, here, there, own, go } = world(t);
  const file = join(dir, 'candidate.bundle');
  const before = own(there);
  const offline = where => args => (['push', 'fetch', 'remote'].some(verb => args.includes(verb)) ? assert.fail(`asked the forge: ${args}`) : britRunner(where)(args));
  assert.equal(go('pack', { file, run: offline(here) }).state, 'packed');
  assert.match(go('pack', { file }).why, /nothing is overwritten/);
  const w = go('unpack', { file, run: offline(there) });
  assert.deepEqual([w.state, w.held], ['here', heldRef(C)]);
  assert.deepEqual(own(there), [...before, `${heldRef(C)} ${C}`]);
  assert.match(go('unpack', { file, predecessor: C, candidate: A }).why, /does not carry this candidate/);
});

test('a bundle of another commit, a damaged one and one whose predecessor is not held bring nothing', t => {
  const { A, B, C, S, dir, there, own, go } = world(t);
  const [other, damaged, ahead] = ['other', 'damaged', 'ahead'].map(name => join(dir, name));
  const before = own(there);
  assert.equal(go('pack', { file: other, candidate: S }).state, 'packed');
  assert.match(go('unpack', { file: other }).why, /does not carry this candidate/);
  writeFileSync(damaged, `# v2 git bundle\n-${A} \n${C} ${heldRef(C)}\n\nPACK is not here`);
  assert.match(go('unpack', { file: damaged }).why, /did not arrive: fetch status=[1-9].*rev-parse status=/);
  assert.match(go('unpack', { file: join(dir, 'absent') }).why, /cannot be read|can be read/);
  assert.equal(go('pack', { file: ahead, predecessor: B }).state, 'packed');
  assert.match(go('unpack', { file: ahead, predecessor: B }).why, /did not arrive/);
  assert.match(go('pack', { file: join(dir, 'beside'), predecessor: B, candidate: S }).why, /does not descend/);
  assert.deepEqual(own(there), before);
});

test('a forge that cannot be read and a push that fails stop it', t => {
  const { here, go } = world(t);
  const failing = verb => args => args.includes(verb) ? { status: 1, stdout: '', stderr: 'no route' } : britRunner(here)(args);
  assert.match(go('put', { run: failing('refs') }).why, /could not be read: no route/);
  assert.match(go('put', { run: failing('push') }).why, /did not go through: no route; the forge holds no such branch/);
});

test('the push hook runs, sees the candidate and not the checked-out commit, asks no device for gates, and can refuse', t => {
  const { B, C, dir, here, go, repo } = world(t);
  repo.run(['update-ref', 'HEAD', B]);
  const hooks = join(here, '.git/hooks');
  const seen = join(dir, 'seen');
  const hook = end => { mkdirSync(hooks, { recursive: true }); writeFileSync(join(hooks, 'pre-push'), `#!/bin/sh\nread line\necho "$HANDOVER_MISSES $line" > '${seen}'\n${end}\n`); chmodSync(join(hooks, 'pre-push'), 0o755); };
  hook('echo held by the hook >&2; exit 1');
  assert.match(go('put').why, /did not go through/);
  hook('exit 0');
  assert.equal(go('put').state, 'published');
  const [misses, , sent, to] = readFileSync(seen, 'utf8').trim().split(' ');
  assert.deepEqual([misses, sent, to], ['off', C, forgeRef(C)]);
});

test('a remote that is pushed to another repository than it is read from gets nothing', t => {
  const { dir, here, forge, refs, go } = world(t);
  const other = join(dir, 'other.git');
  git(['init', '-q', '--bare', '--template=', other], { cwd: dir });
  git(['remote', 'set-url', '--push', 'origin', other], { cwd: here });
  const before = refs(forge);
  assert.match(go('put').why, /must be one address of the same repository/);
  assert.deepEqual([refs(forge), refs(other)], [before, ['']]);
});

test('a link in the place where the candidate is held moves no other branch', t => {
  const { A, C, dir, here, there, go } = world(t);
  go('put');
  const file = join(dir, 'candidate.bundle');
  assert.equal(go('pack', { file }).state, 'packed');
  const at = where => git(['rev-parse', 'refs/heads/other'], { cwd: where }).trim();
  for (const [act, where] of [['take', there], ['unpack', there], ['pack', here]]) {
    git(['update-ref', 'refs/heads/other', A], { cwd: where });
    git(['symbolic-ref', heldRef(C), 'refs/heads/other'], { cwd: where });
    assert.match(go(act, { file: act === 'pack' ? join(dir, 'again') : file }).why, /is a link to another ref/, act);
    assert.equal(at(where), A, act);
  }
});

test('short ids, an option in place of a remote, and a candidate equal to its predecessor are refused unread', t => {
  const { A, go } = world(t);
  const run = () => assert.fail('nothing may run');
  for (const options of [{ candidate: 'abc' }, { predecessor: 'dev' }, { remote: '--all' }, { candidate: A }]) assert.equal(go('take', { ...options, run }).state, 'stopped');
  assert.equal(go('drop', { run }).state, 'stopped');
});

test('by hand it prints one JSON object, and its exit code says whether it stopped', t => {
  const { A, C, here, there } = world(t);
  const hand = (...args) => { const r = spawnSync(process.execPath, [resolve(import.meta.dirname, 'landing-candidate.mjs'), ...args], { encoding: 'utf8' }); return [r.status, JSON.parse(r.stdout).state]; };
  assert.deepEqual(hand('--root', there, 'take', 'origin', A, C), [3, 'stopped']);
  assert.deepEqual(hand('--root', here, 'put', 'origin', A, C), [0, 'published']);
  assert.deepEqual(hand('--root', there, 'take', 'origin', A, C), [0, 'here']);
  assert.deepEqual(hand('take'), [3, 'stopped']);
});
