#!/usr/bin/env node
// Bring the commit of a landing offer from the device that offers it to the devices that judge it.
// (Station F3-ready-off.)
//
// A landing offer names its commit and does not carry it. This does, over the forge, on a branch of
// its own: refs/heads/self/landing-<commit id>. The pre-push hook knows refs/heads/self/ as a
// hand-over: it runs its seconds checks and no project gate. The branch is no landing and no judgement,
// so it also asks no other device to run the gates that the hand-over left out (HANDOVER_MISSES=off).
//
//   put   on the offering device: publish the commit, and read the branch back.
//   take  on a judging device: fetch it and keep it under refs/landing/candidate/<commit id>, so that
//         a gate can check it out and garbage collection leaves it alone.
//
// Both answer only for the exact commit, and only when it descends from the predecessor that the
// offer names. Anything else stops and is named: an absent branch, one that is at another commit, a
// predecessor this repository does not hold, a remote that is pushed to another repository than it is
// read from. Neither forces, deletes, or moves a branch of this
// repository.
//
// While the forge is unreachable, the same commit goes by file, and any way of handing over a file
// will do, because the receiver asks for the exact commit id:
//
//   pack    on the offering device: write a Git bundle of what follows the predecessor. It keeps the
//           candidate under the same refs/landing/candidate/ name, because a bundle carries refs.
//   unpack  on a judging device: read the bundle, and keep the commit as `take` does.
//   held    ask whether it was kept here already. No forge is read.
//
// Whether the predecessor is still the tip of the receiver's branch is asked by the landing itself.
// The branches stay on the forge, and the kept refs on the devices, until someone deletes them.
//
// By hand: node genesis/orchestrator/landing-candidate.mjs [--root <repo>] put|take <remote> <predecessor> <candidate>
//          node genesis/orchestrator/landing-candidate.mjs [--root <repo>] pack|unpack <file> <predecessor> <candidate>
// prints one JSON object: { act, remote or file, predecessor, candidate, state, ref?, held?, why? }.
// Exit 0: `here`, `published`, `already-there` or `packed`. 3: `stopped`. Nothing calls this by default.
import { spawnSync } from 'node:child_process';
import { existsSync, realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { britRunner, twoAddresses } from './landing-mirror.mjs';
import { gitEnv } from './suite-inventory.mjs';

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const line = text => String(text ?? '').trim().split('\n').filter(Boolean).slice(-2).join(' | ').slice(0, 400);
const quoted = text => JSON.stringify(line(text)).replace(/[\p{C}\p{Zl}\p{Zp}]/gu, ch => `\\u{${ch.codePointAt(0).toString(16)}}`);

function report(command, result, oid) {
  const fields = [command, `status=${result.status}`];
  if (oid) fields.push(`oid=${OID.test(oid) ? oid : 'invalid'}`);
  if (result.signal) fields.push(`signal=${result.signal}`);
  if (result.error) fields.push(`error=${quoted(result.error.message)}`);
  if (result.stderr) fields.push(`stderr=${quoted(result.stderr)}`);
  return fields.join(' ');
}

export const forgeRef = candidate => `refs/heads/self/landing-${candidate}`;
export const heldRef = candidate => `refs/landing/candidate/${candidate}`;

export function carryCandidate({ act, root, remote, predecessor, candidate, file, run = britRunner(root, { HANDOVER_MISSES: 'off' }) }) {
  const byFile = ['pack', 'unpack'].includes(act);
  const base = { act, ...(byFile ? { file } : { remote }), predecessor, candidate };
  const stop = why => ({ ...base, state: 'stopped', why });
  if (!byFile && !['put', 'take', 'held'].includes(act)) return stop('say put, take, held, pack or unpack');
  if (byFile && !file) return stop('name one file');
  if (!byFile && (!remote || remote.startsWith('-'))) return stop('name one remote');
  if (![predecessor, candidate].every(oid => OID.test(oid ?? ''))) return stop('name the predecessor and the candidate by their full commit ids');
  if (predecessor === candidate) return stop('the candidate is the predecessor, so there is nothing to land');
  const ref = forgeRef(candidate);
  if (!byFile) base.ref = ref;

  const readCommit = name => run(['rev-parse', '--verify', `${name}^{commit}`]);
  const commitOf = r => r.status === 0 ? r.stdout.trim() : null;
  const commitAt = name => commitOf(readCommit(name));
  /** Why the candidate, held here, is not a landing on the predecessor, or null. */
  const unfit = () => {
    if (commitAt(predecessor) !== predecessor) return 'this repository does not hold the predecessor';
    const r = run(['merge-base', '--is-ancestor', predecessor, candidate]);
    if (r.status === 0) return null;
    return r.status === 1 ? 'the candidate does not descend from the predecessor' : `the descent could not be read: ${r.error?.message ?? line(r.stderr)}`;
  };
  /** The forge's tip of the candidate's branch: `{ tip }`, with null for no branch, or `{ why }`. */
  const readForge = () => {
    const r = run(['--format', 'json', 'remote', '--name', remote, 'refs']);
    if (r.error || r.status !== 0) return { why: `the forge could not be read: ${r.error?.message ?? line(r.stderr)}` };
    let found;
    // Each entry is `{ <kind>: { path, object, target? } }`.
    try { found = JSON.parse(r.stdout).flatMap(entry => Object.entries(entry)).filter(([, { path }]) => path === ref); } catch { return { why: 'the forge gave an answer that could not be read' }; }
    if (!found.length) return { tip: null };
    const [[kind, { object }]] = found;
    return found.length === 1 && kind === 'Direct' && OID.test(object) ? { tip: object } : { why: 'the branch on the forge is not a plain one' };
  };
  const elsewhere = tip => `the branch on the forge is at ${tip}, not at the candidate`;

  if (act === 'put') {
    if (commitAt(candidate) !== candidate) return stop('this repository does not hold the candidate');
    const why = unfit();
    if (why) return stop(why);
    const split = twoAddresses(run, remote);
    if (split) return stop(split);
    const before = readForge();
    if (before.why) return stop(before.why);
    if (before.tip) return before.tip === candidate ? { ...base, state: 'already-there' } : stop(elsewhere(before.tip));
    const pushed = run(['push', remote, `${candidate}:${ref}`]);
    const after = readForge();
    if (after.tip === candidate) return { ...base, state: 'published' };
    const said = pushed.status === 0 ? 'the push reported success' : `the push did not go through: ${pushed.error?.message ?? line(pushed.stderr)}`;
    return stop(`${said}; ${after.why ?? (after.tip ? elsewhere(after.tip) : 'the forge holds no such branch')}`);
  }

  const held = heldRef(candidate);
  // The held ref decides even when the transfer and its read-back disagree.
  const checkArrival = fetch => {
    const read = readCommit(held);
    const oid = commitOf(read);
    if (oid !== candidate) return stop(`the candidate did not arrive: ${report('fetch', fetch)} | ${report('rev-parse', read, oid)}`);
    return null;
  };
  // brit has no bundle verb.
  const bundle = (...args) => spawnSync('git', args, { cwd: root, encoding: 'utf8', timeout: 600_000, env: gitEnv() });
  // Writing to a link would move the branch it leads to.
  if (bundle('symbolic-ref', '-q', held).status !== 1) return stop(`${held} here is a link to another ref, or could not be read`);
  const failure = r => r.error?.message ?? line(r.stderr);

  if (act === 'pack') {
    if (commitAt(candidate) !== candidate) return stop('this repository does not hold the candidate');
    const why = unfit();
    if (why) return stop(why);
    if (existsSync(file)) return stop('the file is there already, and nothing is overwritten');
    const kept = bundle('update-ref', '--no-deref', held, candidate);
    if (kept.status !== 0) return stop(`the candidate could not be kept: ${failure(kept)}`);
    const made = bundle('bundle', 'create', '--quiet', resolve(file), `^${predecessor}`, held);
    return made.status === 0 ? { ...base, held, state: 'packed' } : stop(`the bundle was not made: ${failure(made)}`);
  }
  if (act === 'unpack' && commitAt(held) !== candidate) {
    const listed = bundle('bundle', 'list-heads', resolve(file));
    if (listed.status !== 0) return stop(`the file is not a bundle that can be read: ${failure(listed)}`);
    if (listed.stdout.trim() !== `${candidate} ${held}`) return stop('the bundle does not carry this candidate, and it alone');
    const read = bundle('-c', 'fetch.fsckObjects=true', 'fetch', '--quiet', '--no-tags', '--no-write-fetch-head', resolve(file), `${held}:${held}`);
    const refused = checkArrival(read);
    if (refused) return refused;
  }
  if (act === 'held' && commitAt(held) !== candidate) return stop('it is not held here: unpack reads it from a file');
  if (act === 'take' && commitAt(held) !== candidate) {
    const there = readForge();
    if (there.why) return stop(there.why);
    if (!there.tip) return stop('the forge holds no such branch: the offering device has not published it');
    if (there.tip !== candidate) return stop(elsewhere(there.tip));
    // By its id, not by the branch: a branch that moves after it was read cannot bring another commit.
    const fetched = run(['fetch', remote, `${candidate}:${held}`]);
    const refused = checkArrival(fetched);
    if (refused) return refused;
  }
  const why = unfit();
  return why ? stop(why) : { ...base, held, state: 'here' };
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const args = process.argv.slice(2);
  const root = resolve(args[0] === '--root' ? args.splice(0, 2)[1] ?? '' : resolve(import.meta.dirname, '../..'));
  const [act, where, predecessor, candidate] = args;
  const answer = args.length === 4
    ? carryCandidate({ act, root, remote: where, file: where, predecessor, candidate })
    : { state: 'stopped', why: 'usage: landing-candidate.mjs [--root <repo>] put|take|held <remote> or pack|unpack <file>, then <predecessor> <candidate>' };
  process.stdout.write(`${JSON.stringify(answer)}\n`);
  process.exitCode = answer.state === 'stopped' ? 3 : 0;
}
