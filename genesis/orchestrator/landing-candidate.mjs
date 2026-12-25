#!/usr/bin/env node
// Bring the commit of a landing offer from the device that offers it to the devices that judge it.
// (Station F3-ready-off.)
//
// A landing offer names its commit and does not carry it. This does, over the forge, on a branch of
// its own: refs/heads/self/landing-<commit id>. The pre-push hook knows refs/heads/self/ as a
// hand-over: it runs its seconds checks and no project gate. The branch is no landing and no judgement.
//
//   put   on the offering device: publish the commit, and read the branch back.
//   take  on a judging device: fetch it and keep it under refs/landing/candidate/<commit id>, so that
//         a gate can check it out and garbage collection leaves it alone.
//
// Both answer only for the exact commit, and only when it descends from the predecessor that the
// offer names. Anything else stops and is named: an absent branch, one that is at another commit, a
// predecessor this repository does not hold. Neither forces, deletes, or moves a branch of this
// repository.
//
// While the forge is unreachable no candidate travels. Devices do not yet hand each other commits.
// The branches stay on the forge until someone deletes them.
//
// By hand: node genesis/orchestrator/landing-candidate.mjs [--root <repo>] put|take <remote> <predecessor> <candidate>
// prints one JSON object: { act, remote, ref, predecessor, candidate, state, held?, why? }. Exit 0:
// `here`, `published` or `already-there`. 3: `stopped`. Nothing calls this by default.
import { realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { britRunner } from './landing-mirror.mjs';

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const line = text => String(text ?? '').trim().split('\n').filter(Boolean).slice(-2).join(' | ').slice(0, 400);

export const forgeRef = candidate => `refs/heads/self/landing-${candidate}`;
export const heldRef = candidate => `refs/landing/candidate/${candidate}`;

export function carryCandidate({ act, root, remote, predecessor, candidate, run = britRunner(root) }) {
  const base = { act, remote, predecessor, candidate };
  const stop = why => ({ ...base, state: 'stopped', why });
  if (!['put', 'take'].includes(act)) return stop('say put or take');
  if (!remote || remote.startsWith('-')) return stop('name one remote');
  if (![predecessor, candidate].every(oid => OID.test(oid ?? ''))) return stop('name the predecessor and the candidate by their full commit ids');
  if (predecessor === candidate) return stop('the candidate is the predecessor, so there is nothing to land');
  const ref = forgeRef(candidate);
  base.ref = ref;

  const commitAt = name => { const r = run(['rev-parse', '--verify', `${name}^{commit}`]); return r.status === 0 ? r.stdout.trim() : null; };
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
  if (commitAt(held) !== candidate) {
    const there = readForge();
    if (there.why) return stop(there.why);
    if (!there.tip) return stop('the forge holds no such branch: the offering device has not published it');
    if (there.tip !== candidate) return stop(elsewhere(there.tip));
    // By its id, not by the branch: a branch that moves after it was read cannot bring another commit.
    const fetched = run(['fetch', remote, `${candidate}:${held}`]);
    if (commitAt(held) !== candidate) return stop(`the candidate did not arrive: ${fetched.error?.message ?? line(fetched.stderr)}`);
  }
  const why = unfit();
  return why ? stop(why) : { ...base, held, state: 'here' };
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const args = process.argv.slice(2);
  const root = resolve(args[0] === '--root' ? args.splice(0, 2)[1] ?? '' : resolve(import.meta.dirname, '../..'));
  const [act, remote, predecessor, candidate] = args;
  const answer = args.length === 4
    ? carryCandidate({ act, root, remote, predecessor, candidate })
    : { state: 'stopped', why: 'usage: landing-candidate.mjs [--root <repo>] put|take <remote> <predecessor> <candidate>' };
  process.stdout.write(`${JSON.stringify(answer)}\n`);
  process.exitCode = answer.state === 'stopped' ? 3 : 0;
}
