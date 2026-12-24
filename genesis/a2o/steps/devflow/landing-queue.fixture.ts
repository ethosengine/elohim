import assert from 'node:assert/strict';
import {
  accessSync,
  chmodSync,
  constants,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { networkInterfaces } from 'node:os';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

import {
  DEV,
  type Device,
  env,
  EPR,
  type Fixture,
  git,
  household,
  type Label,
  leases,
  must,
  other,
  type Outcome,
  peerStatus,
  repository,
  runSync,
  spawnTracked,
  startDaemon,
  stopDaemon,
  type TrackedOutcome,
  waitFor,
} from './devices-share-one-berth.fixture.js';
import { seedGateClosure, stubTools } from './gate-closure.seed.js';

export const TAG = '@concern:sprint-lands-each-closure-once';
const CHANGE_ID_SHIM_MISSING =
  'no .husky/commit-msg on this tree — the Change-Id shim lands in S4 (R-G)';

export interface LandingFixture extends Fixture {
  worktrees: Partial<Record<'wt-a' | 'wt-b', string>>;
  pendingPushes: Set<Promise<TrackedOutcome>>;
  lastPush?: TrackedOutcome;
  lastChild?: ReturnType<typeof spawnTracked>['child'];
  changeId?: string;
  intent?: string;
}

interface FlowRow {
  cid: string;
  record: {
    kind: string;
    classifiedAs?: string[];
    resourceSpec?: { classifiedAs?: string[] };
    resource?: string;
  };
}

interface Marker {
  re: RegExp;
  format: (...args: string[]) => string;
}
type MarkerSet = Record<string, Marker>;

interface IntentSettlement {
  kind?: string;
  landedAs?: string;
  regatedS?: number;
  commit?: string;
}

export interface LandingIntent {
  change?: string;
  intent?: string;
  device?: string;
  own?: boolean;
  verified?: boolean;
  closures: Record<string, string>;
  state?: string;
  settled?: IntentSettlement[];
  supersedes?: string;
  rebase?: { from: string; commit: string; regatedS: number };
}

interface AdvisoryIntent {
  kind?: string;
}

export interface LandingIntentView {
  store?: unknown;
  intents: LandingIntent[];
  advisory: AdvisoryIntent[];
}

export function seedLanding(seed: string): void {
  seedGateClosure(seed, {
    reuse: ['app'],
    channel: { max_skew_s: 5, freshness_s: 20 },
  });
  writeFileSync(join(seed, '.gitignore'), '.claude/\nnode_modules\n/.eprfs/status/*\n');
  writeFileSync(join(seed, '.ci-ignore'), '.eprfs/status/participants/\ndocs/\n');
}

export function installLandingHooks(d: Device): void {
  const hook = join(d.repo, '.husky/commit-msg');
  if (!existsSync(hook)) throw new Error(CHANGE_ID_SHIM_MISSING);
  chmodSync(join(d.repo, '.husky/pre-push'), 0o755);
  chmodSync(hook, 0o755);
  must(
    git(d.repo, ['config', 'core.hooksPath', join(d.repo, '.husky')]),
    `configure core.hooksPath on device ${d.label}`
  );
}

export async function landingHousehold(): Promise<LandingFixture> {
  if (!existsSync(join(repository, '.husky/commit-msg'))) throw new Error(CHANGE_ID_SHIM_MISSING);
  const f = (await household({
    prefix: 'landing-queue-',
    seed: seedLanding,
    policy: {
      A: 'genesis/agentic/pool-policy.json',
      B: 'genesis/agentic/pool-policy.json',
    },
    deviceEnv: stubTools,
  })) as LandingFixture;
  f.worktrees = {};
  f.pendingPushes = new Set();
  for (const d of Object.values(f.devices)) prepareLandingDevice(d);
  return f;
}

export function prepareLandingDevice(d: Device): void {
  installLandingHooks(d);
  d.extraEnv = {
    ...d.extraEnv,
    TMPDIR: d.dir,
    // The fixture HOME hides a toolchain kept under the host's; the gate looks for its pin.
    ...(process.env.RUSTUP_HOME ? { RUSTUP_HOME: process.env.RUSTUP_HOME } : {}),
    BRIT_STUB_AGENT: `${'a'.repeat(63)}${d.label === 'A' ? 'a' : 'b'}`,
  };
  symlinkSync(join(repository, 'node_modules'), join(d.dir, 'node_modules'));
  symlinkSync('../node_modules', join(d.repo, 'node_modules'));
}

export function identity(label: Label): Record<string, string> {
  const name = `fixture-${label}`;
  const email = `${label.toLowerCase()}@fixture.invalid`;
  return {
    GIT_AUTHOR_NAME: name,
    GIT_AUTHOR_EMAIL: email,
    GIT_COMMITTER_NAME: name,
    GIT_COMMITTER_EMAIL: email,
  };
}

function executable(path: string): boolean {
  try {
    accessSync(path, constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export function pathWithout(tool: string): string {
  const path = (process.env.PATH ?? '')
    .split(':')
    .filter(Boolean)
    .filter(dir => !executable(join(dir, tool)))
    .join(':');
  for (const kept of ['node', 'git', 'just']) {
    const found = path.split(':').some(dir => executable(join(dir, kept)));
    assert.ok(found, `hiding ${tool} also hid required executable ${kept}`);
  }
  assert.ok(!path.split(':').some(dir => executable(join(dir, tool))), `${tool} remains on PATH`);
  return path;
}

export function eprWrapper(base: string, mode: 'no-intents' | 'non-json'): string {
  const path = join(base, 'bin', `epr-${mode}`);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(
    path,
    String.raw`#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
const args = process.argv.slice(2);
if (args[0] === 'peer' && args[1] === 'intents') {
  if (${JSON.stringify(mode)} === 'no-intents') {
    process.stderr.write("unrecognized subcommand 'intents'\n");
    process.exit(2);
  }
  process.stdout.write('not json\n');
  process.exit(0);
}
const child = spawnSync(${JSON.stringify(EPR)}, args, { env: process.env, stdio: 'inherit' });
process.exit(child.status ?? 1);
`
  );
  chmodSync(path, 0o755);
  return path;
}

export function addWorktree(d: Device, name: string): string {
  const path = join(d.dir, `wt-${name}`);
  must(
    git(d.repo, ['worktree', 'add', '-q', path, '-b', name, 'origin/dev']),
    `add worktree ${name}`
  );
  mkdirSync(join(path, '.claude'), { recursive: true });
  symlinkSync(join(repository, '.claude/hooks'), join(path, '.claude/hooks'));
  symlinkSync(join(repository, '.claude/epr-meta'), join(path, '.claude/epr-meta'));
  symlinkSync(join(repository, '.claude/scripts'), join(path, '.claude/scripts'));
  symlinkSync('../node_modules', join(path, 'node_modules'));
  return path;
}

export function commitChange(
  cwd: string,
  options: {
    path: string;
    body: string;
    message: string;
    verify?: boolean;
    label?: Label;
  }
): string {
  mkdirSync(dirname(join(cwd, options.path)), { recursive: true });
  writeFileSync(join(cwd, options.path), options.body);
  must(git(cwd, ['add', options.path], identity(options.label ?? 'A')), `add ${options.path}`);
  const args = ['commit', '-q', '-m', options.message];
  if (options.verify === false) args.push('--no-verify');
  must(git(cwd, args, identity(options.label ?? 'A')), `commit ${options.path}`);
  return must(git(cwd, ['rev-parse', 'HEAD']), 'read committed sha').stdout.trim();
}

export function moveBase(f: LandingFixture, path: string | null): string {
  if (path === null) {
    must(
      git(
        f.seed,
        ['commit', '-q', '--allow-empty', '-m', 'move dev without changing its tree'],
        identity('A')
      ),
      'empty base commit'
    );
  } else {
    commitChange(f.seed, {
      path,
      body: `base move at ${Date.now()}\n`,
      message: `move dev with ${path}`,
    });
  }
  must(git(f.seed, ['push', '--no-verify', f.origin, 'HEAD:dev']), 'move dev');
  return must(git(f.seed, ['rev-parse', 'HEAD']), 'read moved dev').stdout.trim();
}

export async function push(
  d: Device,
  cwd: string,
  session: string,
  extra: Record<string, string> = {}
): Promise<TrackedOutcome> {
  const tracked = spawnTracked(['git', 'push', 'origin', 'HEAD:dev'], {
    cwd,
    env: env(d, {
      ELOHIM_SESSION_ID: session,
      ELOHIM_SESSION_OWNER_PID: String(process.pid),
      ...identity(d.label),
      ...extra,
    }),
  });
  const timeout = new Promise<never>((_, reject) => {
    const timer = setTimeout(
      () => {
        if (tracked.child.pid) process.kill(-tracked.child.pid, 'SIGKILL');
        reject(new Error(`push hung for 30 minutes: ${cwd}`));
      },
      30 * 60 * 1000
    );
    tracked.outcome.finally(() => clearTimeout(timer)).catch(() => undefined);
  });
  const outcome = await Promise.race([tracked.outcome, timeout]);
  assertClean(d);
  return outcome;
}

export function assertClean(d: Device): void {
  const paths = [d.repo];
  for (const name of readdirSync(d.dir)) {
    if (name.startsWith('wt-')) paths.push(join(d.dir, name));
  }
  const dirty = paths.flatMap(path => {
    const status = git(path, ['status', '--porcelain']).stdout.trim();
    return status ? [`${path}:\n${status}`] : [];
  });
  assert.deepEqual(dirty, [], `fixture checkouts are dirty:\n${dirty.join('\n')}`);
}

function commonDir(d: Device): string {
  return must(
    git(d.repo, ['rev-parse', '--path-format=absolute', '--git-common-dir']),
    'resolve common dir'
  ).stdout.trim();
}

export function gateCalls(d: Device): { ns: bigint; tree: string; cwd: string }[] {
  const path = join(commonDir(d), 'gate-calls.log');
  if (!existsSync(path)) return [];
  return readFileSync(path, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map(line => {
      const [ns, tree, ...cwd] = line.split(' ');
      return { ns: BigInt(ns), tree, cwd: cwd.join(' ') };
    });
}

export function intents(d: Device, { all = false } = {}): LandingIntentView {
  return JSON.parse(
    must(
      runSync([EPR, 'peer', 'intents', '--json', ...(all ? ['--all'] : [])], {
        cwd: d.repo,
        env: env(d),
      }),
      `read landing intents on ${d.label}`
    ).stdout
  ) as LandingIntentView;
}

function flowRows(d: Device): FlowRow[] {
  const root = String(leases(d).store ?? d.repo);
  const path = join(root, '.eprfs/status/flows.jsonl');
  if (!existsSync(path)) return [];
  return readFileSync(path, 'utf8')
    .split('\n')
    .filter(Boolean)
    .map(line => JSON.parse(line));
}

export function landingRows(
  d: Device,
  kind: 'atom' | 'raise' | 'intent' | 'landed' | 'withdraw' | 'dismiss'
): FlowRow[] {
  return flowRows(d).filter(row => {
    if (kind === 'atom') {
      return (
        row.record.kind === 'intent' &&
        row.record.resourceSpec?.classifiedAs?.[0] === 'dev-landing:intent'
      );
    }
    const slots = row.record.classifiedAs ?? [];
    return slots.includes('measure:dev-landing@1') && slots.includes(`reason:${kind}`);
  });
}

export async function markers(output: TrackedOutcome): Promise<Record<string, RegExpMatchArray[]>> {
  const { MARKERS } = (await import(
    pathToFileURL(join(repository, 'genesis/orchestrator/gate-landing-markers.mjs')).href
  )) as { MARKERS: MarkerSet };
  const text = `${output.stdout}\n${output.stderr}`;
  return Object.fromEntries(
    Object.entries(MARKERS).map(([key, marker]) => [
      key,
      [...text.matchAll(new RegExp(marker.re.source, 'gm'))],
    ])
  );
}

export async function holdSeconds(output: TrackedOutcome): Promise<number> {
  const found = await markers(output);
  const held = found.held.at(-1);
  assert.ok(held, `push has no held marker:\n${output.stdout}\n${output.stderr}`);
  return Number(held[1]);
}

// ---------------------------------------------------------------- partition recovery

/** The lease limit these landings use. It must exceed the 30-second fence margin to confirm at all. */
export const LANDING_TTL_S = 60;

/** Refuse to start daemons or kill anything where this host's network or processes are in reach. */
export function assertConfined(): void {
  const links = Object.keys(networkInterfaces()).filter(name => name !== 'lo');
  const first = readFileSync('/proc/1/comm', 'utf8').trim();
  assert.ok(
    links.length === 0 && first === 'bwrap',
    `not confined (links: ${links.join(' ') || 'none'}, pid 1: ${first}); run it through scripts/f3/confined.sh`
  );
}

/** Refuse to kill anything unless this process table is a bwrap box's own. */
export function assertOwnProcesses(): void {
  const first = readFileSync('/proc/1/comm', 'utf8').trim();
  assert.equal(first, 'bwrap', `not in a box of its own (pid 1: ${first})`);
}

/** The path of a tool the fixture runs for real, not through a stand-in. */
export function realTool(name: string): string {
  return must(runSync(['bash', '-c', `command -v ${name}`]), `find ${name} on PATH`).stdout.trim();
}

// Loaded into the daemons alone. While $LINK_CUT exists what they send over IP vanishes and the
// sender sees success, as with an unplugged cable. TCP is covered because a relay is reached over it.
// The file grows one byte per send dropped.
const LINK_SHIM = String.raw`#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>
static int cut(int fd) {
  const char *flag = getenv("LINK_CUT");
  int type = 0, dom = 0;
  socklen_t n = sizeof type, m = sizeof dom;
  if (!flag || access(flag, F_OK)) return 0;
  getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &n);
  getsockopt(fd, SOL_SOCKET, SO_DOMAIN, &dom, &m);
  if (type != SOCK_DGRAM && type != SOCK_STREAM) return 0;
  if (dom != AF_INET && dom != AF_INET6) return 0;
  int log = open(flag, O_WRONLY | O_APPEND);
  if (log >= 0) { (void)!write(log, ".", 1); close(log); }
  return 1;
}
ssize_t sendmsg(int fd, const struct msghdr *msg, int flags) {
  static ssize_t (*real)(int, const struct msghdr *, int);
  if (!real) real = dlsym(RTLD_NEXT, "sendmsg");
  if (!cut(fd)) return real(fd, msg, flags);
  ssize_t sent = 0;
  for (size_t i = 0; i < msg->msg_iovlen; i++) sent += msg->msg_iov[i].iov_len;
  return sent;
}
ssize_t sendto(int fd, const void *b, size_t len, int flags, const struct sockaddr *to, socklen_t tl) {
  static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
  if (!real) real = dlsym(RTLD_NEXT, "sendto");
  return cut(fd) ? (ssize_t)len : real(fd, b, len, flags, to, tl);
}
ssize_t send(int fd, const void *b, size_t len, int flags) {
  static ssize_t (*real)(int, const void *, size_t, int);
  if (!real) real = dlsym(RTLD_NEXT, "send");
  return cut(fd) ? (ssize_t)len : real(fd, b, len, flags);
}
ssize_t writev(int fd, const struct iovec *iov, int n) {
  static ssize_t (*real)(int, const struct iovec *, int);
  if (!real) real = dlsym(RTLD_NEXT, "writev");
  if (!cut(fd)) return real(fd, iov, n);
  ssize_t sent = 0;
  for (int i = 0; i < n; i++) sent += iov[i].iov_len;
  return sent;
}
ssize_t write(int fd, const void *b, size_t len) {
  static ssize_t (*real)(int, const void *, size_t);
  if (!real) real = dlsym(RTLD_NEXT, "write");
  return cut(fd) ? (ssize_t)len : real(fd, b, len);
}
int sendmmsg(int fd, struct mmsghdr *msgs, unsigned int n, int flags) {
  static int (*real)(int, struct mmsghdr *, unsigned int, int);
  if (!real) real = dlsym(RTLD_NEXT, "sendmmsg");
  if (!cut(fd)) return real(fd, msgs, n, flags);
  for (unsigned int i = 0; i < n; i++) {
    msgs[i].msg_len = 0;
    for (size_t j = 0; j < msgs[i].msg_hdr.msg_iovlen; j++)
      msgs[i].msg_len += msgs[i].msg_hdr.msg_iov[j].iov_len;
  }
  return n;
}
`;

const linkFlag = (f: Fixture) => join(f.base, 'link-cut');

/** Build the shim; returns what a daemon's environment needs for its link to be cut later. */
export function linkEnv(f: Fixture): Record<string, string> {
  const source = join(f.base, 'link.c');
  const shim = join(f.base, 'link.so');
  writeFileSync(source, LINK_SHIM);
  must(runSync(['cc', '-shared', '-fPIC', '-O2', '-o', shim, source, '-ldl']), 'build link shim');
  return { LD_PRELOAD: shim, LINK_CUT: linkFlag(f) };
}

/** Restart both daemons behind a link this fixture can cut while they keep running. */
export async function wireLink(f: Fixture): Promise<void> {
  const daemonEnv = linkEnv(f);
  for (const d of Object.values(f.devices)) {
    await stopDaemon(d);
    d.daemonEnv = daemonEnv;
    startDaemon(f, d);
  }
}

export function cutLink(f: Fixture): void {
  writeFileSync(linkFlag(f), '');
}

/** Restore the link; returns how many sends the cut dropped. */
export function joinLink(f: Fixture): number {
  const dropped = statSync(linkFlag(f)).size;
  rmSync(linkFlag(f));
  return dropped;
}

/** Give device `d` its own bare copy of dev, as the `origin` its pushes land on. */
export function privateRemote(f: Fixture, d: Device): string {
  const bare = join(d.dir, 'isolated.git');
  must(git(f.base, ['clone', '-q', '--bare', f.origin, bare]), 'copy dev');
  must(git(d.repo, ['remote', 'set-url', 'origin', bare]), 'land on the copy');
  return bare;
}

export function devOf(bare: string): string {
  return must(git(bare, ['rev-parse', 'refs/heads/dev']), `read dev of ${bare}`).stdout.trim();
}

/**
 * Hold whoever moves dev in `bare`, after the ref has moved and before the pusher hears of it.
 * `committed` runs before receive-pack reports. A post-receive hook runs after, and brit leaves it.
 * Git runs it for a refused update in a batch too, so only the first mover is held.
 */
export function holdAfterMove(bare: string): { moved: () => boolean; lift: () => void } {
  const hook = join(bare, 'hooks/reference-transaction');
  const moved = join(bare, 'moved');
  writeFileSync(
    hook,
    `#!/bin/bash
while read -r _ _ ref; do
  if [ "$1" = committed ] && [ "$ref" = refs/heads/dev ] && [ ! -e '${moved}' ]; then
    : > '${moved}'
    while [ -e '${moved}' ]; do sleep 1; done
  fi
done
`
  );
  chmodSync(hook, 0o755);
  return { moved: () => existsSync(moved), lift: () => rmSync(hook) };
}

function signal(pid: string, name: 'SIGSTOP' | 'SIGKILL'): void {
  try {
    process.kill(Number(pid), name);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ESRCH') throw error;
  }
}

function procStrings(pid: string, what: 'environ' | 'cmdline'): string[] {
  try {
    return readFileSync(`/proc/${pid}/${what}`, 'utf8').split('\0').filter(Boolean);
  } catch {
    return []; // It has exited, or belongs to another user.
  }
}

/** The live processes of device `d`, by the home each was started with. */
export function processesOf(d: Device): string[] {
  const home = `HOME=${join(d.dir, 'home')}`;
  return readdirSync('/proc').filter(
    pid =>
      /^\d+$/.test(pid) && pid !== String(process.pid) && procStrings(pid, 'environ').includes(home)
  );
}

/**
 * Kill every process of device `d` at once: its pusher, hook, landing agent and daemon. Each is
 * stopped before any is killed, so none can act on another's death. Returns their command lines.
 */
export function killDevice(f: Fixture, d: Device, guard = assertConfined): string[] {
  const home = join(d.dir, 'home');
  assert.ok(home.startsWith(`${f.base}/`), `refused: ${home} is outside the fixture ${f.base}`);
  guard();
  const stopped = new Map<string, string>();
  const next = () => processesOf(d).filter(pid => !stopped.has(pid));
  for (let found = next(); found.length > 0; found = next()) {
    for (const pid of found) {
      stopped.set(pid, procStrings(pid, 'cmdline').join(' '));
      signal(pid, 'SIGSTOP');
    }
  }
  for (const pid of stopped.keys()) signal(pid, 'SIGKILL');
  return [...stopped.values()];
}

/** A push to `bare` that has read its dev and waits; `send` lets it go on with what it decided. */
export async function rivalPush(f: Fixture, bare: string) {
  const dir = join(f.base, 'rival');
  const [read, go] = ['rival-read', 'rival-go'].map(name => join(f.base, name));
  for (const path of [dir, read, go]) rmSync(path, { recursive: true, force: true });
  must(git(f.base, ['clone', '-q', '-b', 'dev', bare, dir]), 'rival clone');
  commitChange(dir, { path: 'app/rival.txt', body: 'rival\n', message: 'rival' });
  // Git reads the advertised refs, then runs this hook, then sends the update it already decided.
  // The hook ends with the fixture, so a failed scenario leaves nothing waiting.
  writeFileSync(
    join(dir, '.git/hooks/pre-push'),
    `#!/bin/sh\n: > ../rival-read\nwhile [ -e ../rival-read ] && [ ! -e ../rival-go ]; do sleep 0.1; done\n`
  );
  chmodSync(join(dir, '.git/hooks/pre-push'), 0o755);
  const push = spawnTracked(['git', 'push', 'origin', 'HEAD:refs/heads/dev'], {
    cwd: dir,
    env: { PATH: process.env.PATH, HOME: dir },
  });
  await waitFor('rival read dev', 20_000, () => existsSync(read));
  return {
    send: () => {
      writeFileSync(go, '');
      return push.outcome;
    },
    /** End a rival that was never sent, with its hook. */
    stop: () => {
      if (push.child.exitCode === null) process.kill(-Number(push.child.pid), 'SIGKILL');
    },
  };
}

/** The server itself refused this push, because dev had moved since the pusher read it. */
export function lostRace(push: Outcome): boolean {
  const why = /\[remote rejected\].*(incorrect old value|cannot lock ref)/;
  return push.status !== 0 && why.test(push.stderr);
}

/** Push HEAD to dev with either tool, through the real hook. */
export function startLanding(
  d: Device,
  tool: 'git' | 'brit',
  session: string,
  extra: Record<string, string> = {}
): ReturnType<typeof spawnTracked> {
  return spawnTracked([tool, 'push', 'origin', 'HEAD:refs/heads/dev'], {
    cwd: d.repo,
    env: env(d, {
      ELOHIM_SESSION_ID: session,
      ELOHIM_SESSION_OWNER_PID: String(process.pid),
      BERTH_PREPUSH_TTL_S: String(LANDING_TTL_S),
      ...identity(d.label),
      ...extra,
    }),
  });
}

/** Device `d`'s own record of the change `commit` carries. */
export function ownIntent(d: Device, commit: string): LandingIntent {
  const change = /^Change-Id: (I[0-9a-f]{40})$/m.exec(
    must(git(d.repo, ['log', '-1', '--format=%B', commit]), 'read change').stdout
  )?.[1];
  const row = intents(d, { all: true }).intents.find(x => x.own && x.change === change);
  assert.ok(row, `device ${d.label} holds no intent for ${commit}`);
  return row;
}

/** Record by hand that `commit` landed. The command takes his word; it does not read the server. */
export function settleByHand(d: Device, commit: string, session: string): Outcome {
  const row = ownIntent(d, commit);
  return runSync(
    [
      'node',
      'genesis/orchestrator/landing-intent.mjs',
      ...['--head', commit, '--root', d.repo],
      ...['--settle', String(row.intent), '--change', String(row.change)],
    ],
    {
      cwd: d.repo,
      env: env(d, {
        ...identity(d.label),
        ELOHIM_SESSION_ID: session,
        ELOHIM_SESSION_OWNER_PID: String(process.pid),
      }),
    }
  );
}

export interface Receipt {
  state: string;
  node?: { commit: string; epoch: number; inputsHash: string; success: boolean; agentId: string };
}

/** Read signed verdicts of the check from `owner`'s notes, in a clone with no key of its own. */
export async function receiptsOf(f: Fixture, owner: Device) {
  const { readBuildNote } = (await import(
    pathToFileURL(join(repository, 'genesis/orchestrator/scripts/brit-attest.mjs')).href
  )) as { readBuildNote: (step: string, commit: string, options: object) => Receipt };
  const reader = join(f.base, `reader-${owner.label}`);
  if (!existsSync(reader)) must(git(f.base, ['init', '-q', reader]), 'receipt reader');
  must(
    git(reader, ['fetch', '-q', owner.repo, `+HEAD:refs/heads/seen`, '+refs/notes/*:refs/notes/*']),
    'carry receipts'
  );
  const read = (at: string) =>
    readBuildNote('gate:app', at, {
      buildRefBin: realTool('brit-build-ref'),
      root: reader,
      env: env(f.devices[other(owner.label)]),
    });
  /** Copy every note of `from` onto `to`, as someone passing off a receipt would. */
  const copy = (from: string, to: string) => {
    const refs = must(git(reader, ['for-each-ref', '--format=%(refname)', 'refs/notes']), 'notes');
    const holding = refs.stdout
      .split('\n')
      .filter(ref => ref && git(reader, ['notes', '--ref', ref, 'show', from]).status === 0);
    assert.ok(holding.length > 0);
    for (const ref of holding) {
      must(git(reader, ['notes', '--ref', ref, 'copy', '-f', from, to]), 'copy receipt');
    }
  };
  return { read, copy };
}

export const PIN = 'tools/fixture-pin';
export const ANY_FILE = ['-c', 'protocol.file.allow=always'];

/** Check out the pinned submodule of `commit` afresh, with its source gone; returns the pin. */
export async function pinOffline(d: Device, commit: string): Promise<string> {
  const { pinOf, submoduleCommand } = (await import(
    pathToFileURL(join(repository, 'genesis/orchestrator/worktree-prep.mjs')).href
  )) as {
    pinOf: (root: string, module: string) => string | null;
    submoduleCommand: (module: string, from: { main: string }) => string[];
  };
  const tree = join(d.dir, `pin-${commit.slice(0, 12)}`);
  must(git(d.repo, ['worktree', 'add', '-q', '--detach', tree, commit]), 'fresh worktree');
  const run = (argv: string[]) => runSync(argv, { cwd: tree, env: env(d) });
  const plain = run(['git', ...ANY_FILE, 'submodule', 'update', '--init', '--', PIN]);
  assert.notEqual(plain.status, 0, 'the source of the pin is still reachable');
  must(run(submoduleCommand(PIN, { main: d.repo })), 'check out the pin offline');
  const pinned = String(pinOf(tree, PIN));
  assert.match(pinned, /^[0-9a-f]{40}$/);
  assert.equal(must(git(join(tree, PIN), ['rev-parse', 'HEAD']), 'pin').stdout.trim(), pinned);
  return pinned;
}

export interface MirrorView {
  /** Seconds since this device last folded its sibling's head; null when it never has. */
  siblingAgeS: number | null;
  intents: LandingIntent[];
}

/** The commits this view records as landed, by a change that needed no check too. */
export function landedTips(rows: LandingIntent[]): string[] {
  return rows
    .filter(row => row.state === 'landed')
    .flatMap(row => row.settled ?? [])
    .filter(row => row.kind === 'landed')
    .map(row => String(row.commit))
    .sort((a, b) => a.localeCompare(b));
}

/**
 * Why `candidate` may not be mirrored, or null when it may. A silent sibling cannot land under an
 * override before the lease limit, skew and margin have all passed since it last heard this device.
 * This view is timed from when it last heard the sibling. The two agree only if a break stops both
 * directions, which is assumed here: a one-way break is not covered.
 *
 * Any open intent stops the mirror, checked or not: a change that selects no project moves dev with
 * `verified` unset. The hook tells no sibling of such a landing, so only its own device stops on it.
 */
export function mirrorRefusal(
  view: MirrorView,
  candidate: string,
  head: string,
  contains: (tip: string) => boolean
): string | null {
  if (view.siblingAgeS === null || view.siblingAgeS > LANDING_TTL_S) return 'sibling not heard';
  // A rebase replaces an intent; the first closes once its device lands the replacement.
  const open = view.intents.find(
    row =>
      (row.state === 'live' || row.state === 'superseded') &&
      !view.intents.some(
        next => next.state === 'landed' && next.change === row.change && next.device === row.device
      )
  );
  if (open) return `landing not settled: ${open.intent}`;
  const tips = landedTips(view.intents);
  if (!tips.includes(candidate)) return 'candidate not landed';
  const missing = tips.find(tip => !contains(tip));
  if (missing) return `landed tip not contained: ${missing}`;
  return contains(head) ? null : `mirror head not contained: ${head}`;
}

/** A clone of its own: a push to dev from a device checkout would run the hook as a landing. */
function mirrorWriter(f: Fixture): string {
  const writer = join(f.base, 'mirror-writer');
  if (!existsSync(writer)) must(git(f.base, ['init', '-q', writer]), 'mirror writer');
  for (const d of Object.values(f.devices)) {
    must(git(writer, ['fetch', '-q', d.repo, `+HEAD:refs/from/${d.label}`]), 'read candidates');
  }
  return writer;
}

/** The bare mirror push, with no guard: a fast-forward from `head`, or nothing. */
export function pushMirror(f: Fixture, mirror: string, candidate: string, head: string): Outcome {
  assert.ok(mirror.startsWith(`${f.base}/`), `refused: ${mirror} is outside the fixture`);
  const lease = `--force-with-lease=refs/heads/dev:${head}`;
  return runSync(['brit', 'push', '--ff-only', lease, mirror, `${candidate}:refs/heads/dev`], {
    cwd: mirrorWriter(f),
    env: env(f.devices.A),
  });
}

/** Mirror `candidate` if device `d`'s own records allow it; returns the refusal, or null once moved. */
export function mirrorOnce(
  f: Fixture,
  d: Device,
  mirror: string,
  candidate: string
): string | null {
  const writer = mirrorWriter(f);
  const head = devOf(mirror);
  must(git(writer, ['fetch', '-q', mirror, '+refs/heads/dev:refs/from/mirror']), 'read mirror');
  const view = {
    siblingAgeS: peerStatus(d).devices[0]?.ageS ?? null,
    intents: intents(d, { all: true }).intents,
  };
  const refusal = mirrorRefusal(
    view,
    candidate,
    head,
    tip => git(writer, ['merge-base', '--is-ancestor', tip, candidate]).status === 0
  );
  if (refusal === null) must(pushMirror(f, mirror, candidate, head), 'mirror push');
  return refusal;
}

/** A copy of `mirror` that gained a commit of its own on top of `old`. */
export function divergedMirror(f: Fixture, mirror: string, old: string) {
  const copy = join(f.base, 'diverged.git');
  must(git(f.base, ['clone', '-q', '--bare', mirror, copy]), 'copy mirror');
  const foreign = must(
    git(copy, ['commit-tree', `${old}^{tree}`, '-p', old, '-m', 'foreign'], identity('B')),
    'foreign commit'
  ).stdout.trim();
  must(git(copy, ['update-ref', 'refs/heads/dev', foreign]), 'diverge');
  return { copy, foreign };
}

export interface LeaseHold {
  session: string;
  claimedAt: number;
  /** Claim to release, override wait included; null when no release was ever written. */
  seconds: number | null;
  overrode: boolean;
}

/** Every claim a landing made on dev, from the berth ledger. A claim with no release stays listed. */
export function leaseHolds(rows: Record<string, unknown>[]): LeaseHold[] {
  const dev = rows.filter(
    row => row.resource === DEV && String(row.session).startsWith('pre-push-')
  );
  return dev
    .filter(row => row.kind === 'claim')
    .map(claim => {
      const same = dev.filter(
        row => row.session === claim.session && row.claimed_at === claim.claimed_at
      );
      const release = same.find(row => row.kind === 'release');
      return {
        session: String(claim.session),
        claimedAt: Number(claim.claimed_at),
        seconds: release ? Number(release.at) - Number(claim.claimed_at) : null,
        overrode: same.some(row => row.kind === 'override'),
      };
    });
}

/** Nearest-rank 90th percentile: the ninth of ten. */
export function p90(values: number[]): number {
  assert.ok(values.length >= 10, `p90 needs ten values, got ${values.length}`);
  return [...values].sort((a, b) => a - b)[Math.ceil(values.length * 0.9) - 1];
}
