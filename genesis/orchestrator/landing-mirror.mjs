#!/usr/bin/env node
// Publish a branch that a landing already moved here to a forge remote. (Station F3-ready-off.)
//
// The landing is decided before this runs. The mirror only copies the result, by fast-forward:
//   the forge is at the local tip      nothing changes
//   the forge is behind it             it is fast-forwarded, and read back
//   the push fails, yet the forge is
//   at the local tip afterwards        `already-there`: the same commit got there another way
//   anything else                      it stops, changes nothing and names both tips
//   a push was sent, and the forge
//   cannot be read afterwards          `unknown`: the forge may have changed, so a person looks
// It never forces, never creates or deletes a branch, never fetches and never moves a local ref. It
// does not ask about a stop: a landing that a stop should have held was held before the ref moved.
//
// It also stops, with nothing sent, when the names do not mean one plain branch in one repository:
//   the remote is pushed to another repository than it is read from, or to more than one address. Reading
//   by https and pushing by ssh is one repository on github.com, when the path is the same. Elsewhere both
//   must be ssh, with the same user and the same kind of path too, or both https (sameRepository)
//   the branch, here or on the forge, is a symbolic ref, so a push would publish or move another one
// It refuses dev and main. The repository's pre-push hook, which is not bypassed, may rebase the
// checked-out branch when dev moves while it runs, and would pay again for the gates of a landing that
// was already judged. Both are for the steward to decide when landings are switched on. The hook
// rebases for no other branch (phase_l_moved in .husky/pre-push.bash).
// A forge that speaks only the first Git protocol does not say that a branch is symbolic. There the
// mirror cannot see it.
//
// The forge can move between the read and the push. The push names the tip that was read
// (--force-with-lease=<ref>:<tip>, which brit pairs with the fast-forward rule), so the forge refuses
// it, and the mirror stops with the tips as they are then. It does not try again: a forge that moved
// without a landing is for a person to look at.
//
// By hand: node genesis/orchestrator/landing-mirror.mjs [--root <repo>] <remote> <refs/heads/branch>
// prints one JSON object: { ref, remote, state, local, forge, why? }. Exit 0: `unchanged`,
// `forwarded` or `already-there`. 3: `stopped`. 4: `unknown`. Nothing calls this by default.
import { spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const line = text => String(text ?? '').trim().split('\n').filter(Boolean).slice(-2).join(' | ').slice(0, 400);

/** This process's environment for a program that must work on the repository it is told, with the push hook on. */
export function britEnv(more = {}) {
  // One of Git's own could aim it at another repository than `root`, or at another forge than the one that the
  // checks have read: they go without all of these too.
  const env = Object.fromEntries(Object.entries({ ...process.env, ...more }).filter(([name]) => !name.startsWith('GIT_')));
  Object.assign(env, { GIT_TERMINAL_PROMPT: '0', GIT_NO_REPLACE_OBJECTS: '1' });
  delete env.HUSKY; // With `HUSKY=0` the push hook lets everything through.
  // Each can load other code into a program than the one that was compared. The checks go without them too.
  for (const name of ['NODE_OPTIONS', 'NODE_PATH']) delete env[name];
  return env;
}

/** `run(args)` answers like spawnSync, and ends brit after one hour. A test passes its own to move the forge between two steps. */
export function britRunner(root, more = {}) {
  const env = britEnv(more);
  return args => spawnSync('brit', args, { cwd: root, encoding: 'utf8', timeout: 3_600_000, killSignal: 'SIGKILL', env });
}

/** The forge's one tip for the ref, or `{ why }`. `ls-remote` would not say that a branch is symbolic. */
export function forgeTip(run, remote, ref) {
  const r = run(['--format', 'json', 'remote', '--name', remote, 'refs']);
  if (r.error || r.status !== 0) return { why: `the forge could not be read: ${r.error?.message ?? line(r.stderr)}` };
  const unread = { why: 'the forge gave an answer that could not be read' };
  let entries;
  // Each entry is `{ <kind>: { path, object, target? } }`.
  try { entries = JSON.parse(r.stdout).flatMap(entry => Object.entries(entry)).filter(([, { path }]) => path === ref); } catch { return unread; }
  if (!entries.length) return { why: 'the forge holds no such branch, and this creates none' };
  const [[kind, { object, target }]] = entries;
  if (target) return { why: `the branch on the forge is a symbolic ref to ${target}` };
  return entries.length === 1 && kind === 'Direct' && OID.test(object) ? { tip: object } : unread;
}

/**
 * What an https or ssh address names, or null for any other address: `place`, whoever asks for it, and
 * `login`, the user and where the path starts, for ssh alone.
 * Not with URL(), which would rewrite a path before it is compared. A second `@` is no path here: it can
 * be part of a password.
 */
function repositoryAt(address) {
  const url = /^(https|ssh):\/\/(?:([^/\s]*)@)?([a-z\d.-]+)(?::(\d+))?\/([^\s?#%@\\]+)$/i.exec(address);
  const short = !url && /^(?:([^@/:\s]+)@)?([a-z\d.-]+):(?!\/\/)(\/?)([^\s?#%@\\]+)$/i.exec(address);
  if (!url && !short) return null;
  const [scheme, user, name, port, path] = url ? [url[1].toLowerCase(), ...url.slice(2)] : ['ssh', short[1], short[2], undefined, short[4]];
  const host = name.toLowerCase();
  // Another port can be another server, and there https and ssh are not the same one.
  const service = port && Number(port) !== { https: 443, ssh: 22 }[scheme] ? `${scheme}:${Number(port)}` : '';
  // The path of an ssh URL starts at the root, unless it starts with `~`. The short form starts at the user's home, unless a `/` leads it.
  const start = (url ? !path.startsWith('~') : short[3]) ? '/' : '';
  const [, bare, git] = /^(.*?)(\.git)?\/?$/.exec(path);
  return { host, git, place: [host, service, bare].join(' '), ...(scheme === 'ssh' && { login: `${user ?? ''} ${start}` }) };
}

/**
 * Whether two addresses name one repository. An address that is neither https nor ssh is only the same as
 * itself. Elsewhere than on github.com an ssh address can name another repository than the https one, and so can
 * another user or a path from another start, and a server of one's own can hold both `r` and `r.git`.
 */
export function sameRepository(a, b) {
  if (a === b) return Boolean(a);
  const [one, two] = [a, b].map(repositoryAt);
  if (!one || one.place !== two?.place) return false;
  return one.host === 'github.com' || (one.login === two.login && one.git === two.git);
}

/** An address without what may be secret in it: all before the last `@`, and all after a `?` or `#`. */
const shown = address => address.replace(/^([a-z][a-z\d+.-]*:\/\/)?.*@/i, '$1').replace(/[?#].*$/, '');

/** Why the remote is not one repository for reading and pushing; or nothing. */
export function twoAddresses(run, remote) {
  const addresses = (...option) => { const r = run(['remote', '--name', remote, 'url', '--all', ...option]); return r.status === 0 ? r.stdout.split('\n').filter(Boolean) : []; };
  const [from, to] = [addresses(), addresses('--push')];
  if (from.length === 1 && to.length === 1 && sameRepository(from[0], to[0])) return;
  return `the remote is read from ${from.map(shown).join(', ') || 'no address'} and pushed to ${to.map(shown).join(', ') || 'no address'}, and both must be one address of the same repository`;
}

export function mirror({ root, remote, ref, run = britRunner(root) }) {
  const base = { ref, remote };
  const stop = (why, local = null, forge = null) => ({ ...base, state: 'stopped', local, forge, why });
  if (!/^refs\/heads\/[^\s:+*?[\\^~]+$/.test(ref) || !remote || remote.startsWith('-')) return stop('name one remote and one full branch ref');
  if (/^refs\/heads\/(dev|main)$/i.test(ref)) return stop("dev and main are not mirrored yet: the push hook may rebase this checkout, and whether an already judged landing pays for the gates again is the steward's decision");

  const readForge = () => forgeTip(run, remote, ref);
  const own = run(['rev-parse', '--verify', `${ref}^{commit}`]);
  const local = own.status === 0 ? own.stdout.trim() : '';
  if (!OID.test(local)) return stop(`the local branch could not be read: ${line(own.stderr)}`);
  // For a symbolic ref this prints the name of the branch it leads to.
  const short = ref.slice('refs/heads/'.length);
  const named = run(['rev-parse', '--abbrev-ref', ref]);
  if (named.status !== 0 || ![short, `heads/${short}`].includes(named.stdout.trim())) {
    return stop(`the local branch is not a plain one: it leads to ${named.stdout?.trim() || 'a ref that could not be read'}`, local);
  }
  const split = twoAddresses(run, remote);
  if (split) return stop(split, local);
  const before = readForge();
  if (before.why) return stop(before.why, local);
  if (before.tip === local) return { ...base, state: 'unchanged', local, forge: local };

  const older = run(['merge-base', '--is-ancestor', before.tip, local]);
  if (older.status !== 0) {
    // 1 is a plain no. Anything else, such as a tip this repository does not hold, is not known.
    const ahead = older.status === 1 && run(['merge-base', '--is-ancestor', local, before.tip]).status === 0;
    const how = ahead ? 'is ahead of the local branch' : older.status === 1 ? 'and the local branch have diverged' : 'is at a commit this repository cannot place';
    return stop(`the forge ${how}`, local, before.tip);
  }

  const pushed = run(['push', '--ff-only', `--force-with-lease=${ref}:${before.tip}`, remote, `${local}:${ref}`]);
  const after = readForge();
  const failed = pushed.status !== 0 && `the push did not go through: ${pushed.error?.message ?? line(pushed.stderr)}`;
  if (after.tip === local) return { ...base, state: failed ? 'already-there' : 'forwarded', local, forge: local, from: before.tip, ...(failed && { why: failed }) };
  const said = failed || 'the push reported success, but the forge is not at the local tip';
  const answer = stop([said, after.why].filter(Boolean).join('; '), local, after.tip ?? null);
  return after.why ? { ...answer, state: 'unknown' } : answer;
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const args = process.argv.slice(2);
  const root = resolve(args[0] === '--root' ? args.splice(0, 2)[1] ?? '' : resolve(import.meta.dirname, '../..'));
  const answer = args.length === 2
    ? mirror({ root, remote: args[0], ref: args[1] })
    : { state: 'stopped', why: 'usage: landing-mirror.mjs [--root <repo>] <remote> <refs/heads/branch>' };
  process.stdout.write(`${JSON.stringify(answer)}\n`);
  process.exitCode = { stopped: 3, unknown: 4 }[answer.state] ?? 0;
}
