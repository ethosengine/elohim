/**
 * The inside of one role's box: it takes the commands two-machines.sh leaves in the box's queue, one
 * at a time, and prints one JSON line of evidence for each. two-machines-report.mts judges them. The
 * devices, landings, cut and mirror rule are the ones the `@confined` scenario of
 * landing-queue.feature uses.
 *
 *   init [file]           this role's keys, checkout, berth, private dev and mirror; b needs a's a-1.txt
 *   import <file>         take a file the other role exported
 *   serve [listen] [peer] start this role's peer daemon; with no addresses, through the relay alone
 *   status                wait until the other role was heard lately
 *   cut | join            stop, or restore, everything this daemon sends
 *   land [--die]          commit a change and push it to this role's own dev; --die is for a only: a
 *                         rival push loses to it, then every process of a is killed
 *   restart               start the daemon again
 *   settle                a: record by hand that the landing took place
 *   tips <n>              wait until n landings are recorded here; check out the pin at this role's own
 *   mirror <own|other|merge>   move this role's mirror there, if its own records allow it
 *   conflict              a: offer the merge to a mirror that gained another commit
 *   merge                 a: merge b's landing and land the merge
 *   follow                b: fast-forward b's dev to the merge
 *   receipt               export this role's landings and signed receipts
 *   verify-receipt        verify the receipts of all landings, and that a copied one does not verify
 *   report | down
 *
 * A step that failed may be repeated. Do not repeat one that succeeded: the report judges the last try.
 */
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import {
  accessSync,
  appendFileSync,
  constants,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { basename, dirname, isAbsolute, join } from 'node:path';

import {
  checkEpr,
  DEV,
  type Device,
  env,
  EPR,
  epr,
  eprJson,
  type Fixture,
  freePort,
  git,
  HANDLE,
  ledger,
  makeDevice,
  must,
  peerStatus,
  repository,
  ROSTER,
  runSync,
  seedRepository,
  sleep,
  startDaemon,
  stopDaemon,
  waitFor,
} from '../../steps/devflow/devices-share-one-berth.fixture.js';
import { stubTools } from '../../steps/devflow/gate-closure.seed.js';
import {
  ANY_FILE,
  assertOwnProcesses,
  commitChange,
  cutLink,
  devOf,
  divergedMirror,
  holdAfterMove,
  identity,
  intents,
  joinLink,
  killDevice,
  landedTips,
  leaseHolds,
  linkEnv,
  lostRace,
  mirrorOnce,
  ownIntent,
  PIN,
  pinOffline,
  prepareLandingDevice,
  privateRemote,
  processesOf,
  pushMirror,
  realTool,
  receiptsOf,
  rivalPush,
  seedLanding,
  settleByHand,
  startLanding,
} from '../../steps/devflow/landing-queue.fixture.js';
import { judge } from './two-machines-report.mjs';

type Facts = Record<string, unknown>;
/** Digests and versions, by tool. */
type Tools = Record<string, string>;
interface State {
  /** What `init` ran with. A box with anything else refuses to start. */
  checkout: string;
  tools: Tools;
  /** Made by a at `init`, and carried in every file that crosses. */
  run: string;
  base: string;
  /** The commit both roles start from. */
  old: string;
  me: Device;
  /** The other role: its name and keys' public halves, and a bare copy of what it landed. */
  far: Device;
  farTools?: Tools;
  tip?: string;
  /** The pin found at each of this role's landings. */
  pins: Record<string, string>;
  farTip?: string;
  merge?: string;
}

const DIR = String(process.env.F3_DIR);
/** This box's own folder in it, with `queue` and `in`. */
const NOW = String(process.env.F3_NOW);
const checkout = String(process.env.F3_COMMIT);
const role = process.env.F3_ROLE === 'a' ? 'a' : 'b';
const farRole = role === 'a' ? 'b' : 'a';
const label = role === 'a' ? 'A' : 'B';
const session = `f3-two-machines-${role}`;
const statePath = join(DIR, 'state.json');
const evidencePath = join(DIR, 'evidence.jsonl');
let s: State; // Unset until `init`.

// ---------------------------------------------------------------- the walls

/** Refuse unless `path`, with every link in it followed, is in the fixture directory. */
function inside(path: string, what: string): void {
  let real = path;
  while (!existsSync(real)) {
    const link = lstatSync(real, { throwIfNoEntry: false })?.isSymbolicLink();
    assert.ok(!link, `refused: ${what} is a link to nowhere: ${real}`);
    real = dirname(real);
  }
  real = realpathSync(real);
  assert.ok(real === DIR || real.startsWith(`${DIR}/`), `refused: ${what} is outside: ${real}`);
}

const READ_ONLY = [
  'EPR_BIN',
  'BRIT_BUILD_REF_BIN',
  'CLAUDE_PROJECT_DIR',
  'RUSTUP_HOME',
  'PWD',
  '_',
];
const XDG = ['XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME', 'XDG_CACHE_HOME'];
const OURS = ['HOME', 'TMPDIR', 'XDG_RUNTIME_DIR', ...XDG];
const DEVICE = ['BIN_STORE', 'ELOHIM_STATE_DIR', 'BERTH_DIR', 'CLAUDE_CONFIG_DIR'];
const KEYS = ['elohim/device/ed25519.seed', 'epr/peer/iroh.key'];

function checkEnv(vars: NodeJS.ProcessEnv, required: string[]): void {
  for (const name of required) assert.ok(vars[name], `refused: ${name} is not set`);
  for (const [name, value] of Object.entries(vars)) {
    if (value && isAbsolute(value) && name !== 'PATH' && !READ_ONLY.includes(name)) {
      inside(value, name);
    }
  }
}

/** Run at the start and before every command: refuse if a write could reach anything real. */
function assertDisposable(): void {
  if (process.env.F3_BOX === 'bwrap') assertOwnProcesses();
  else assert.ok(existsSync('/run/.containerenv'), 'refused: not in a podman box');
  checkEnv(process.env, OURS);
  for (const hidden of ['.git', '.eprfs']) {
    assert.ok(!existsSync(join(repository, hidden)), `refused: the checkout's ${hidden} is here`);
  }
  for (const path of ['/', '/usr', join(repository, 'genesis/a2o/steps'), dirname(EPR)]) {
    assert.throws(() => accessSync(path, constants.W_OK), /EROFS|EACCES/, `${path} is writable`);
  }
  if (!s) return;
  for (const d of [s.me, s.far]) checkEnv(env(d), [...OURS, ...DEVICE]);
  const { config, repo } = s.me;
  for (const key of KEYS) inside(join(config, key), 'a key');
  for (const own of ['.git', ROSTER, '.eprfs/status/flows.jsonl']) inside(join(repo, own), own);
  const listed = git(repo, ['config', '--get-regexp', String.raw`^remote\..*url$`]);
  for (const line of must(listed, 'read the remotes').stdout.trim().split('\n')) {
    const url = line.slice(line.indexOf(' ') + 1);
    assert.ok(isAbsolute(url), `refused: a remote is not a local path: ${url}`);
    inside(url, 'a remote');
  }
}

// ---------------------------------------------------------------- files that cross

const digest = (path: string) => createHash('sha256').update(readFileSync(path)).digest('hex');
const version = (tool: string) =>
  must(runSync([tool, '--version']), `${tool} version`)
    .stdout.split('\n')[0]
    .trim();
// brit-build-ref has no --version.
const tools: Tools = {
  epr: digest(EPR),
  brit: digest(realTool('brit')),
  'brit-build-ref': digest(realTool('brit-build-ref')),
  'epr version': (JSON.parse(version(EPR)) as Tools).version,
  'brit version': version('brit'),
  'node version': process.version,
};

/** Write a text file for the other machine, unless this device's key material is in it. */
function exportFile(step: string, facts: Facts): string {
  const head = { kind: 'f3-two-machines@1', run: s.run, from: role, step, tools };
  const body = `${JSON.stringify({ ...head, ...facts })}\n`;
  for (const name of KEYS.filter(x => existsSync(join(s.me.config, x)))) {
    const key = readFileSync(join(s.me.config, name));
    for (const form of ['hex', 'base64', 'base64url', 'latin1'] as const) {
      const text = key.toString(form).replace(/[=\s]+$/, '');
      assert.ok(!body.includes(text), `refused: ${step} would carry a key`);
    }
  }
  writeFileSync(join(DIR, 'out', `${step}.txt`), body);
  return `out/${step}.txt, ${body.length} bytes`;
}

type Crossing = Record<string, string> & { tools: Tools };
function readFile(name: string, step: string): Crossing {
  const facts = JSON.parse(readFileSync(join(NOW, 'in', basename(name)), 'utf8')) as Crossing;
  assert.deepEqual([facts.kind, facts.step], ['f3-two-machines@1', step], 'not the expected file');
  assert.equal(facts.from, farRole, 'this file came from this role');
  assert.ok(facts.run, 'the file names no run');
  if (s) assert.equal(facts.run, s.run, 'this file is of another run');
  assert.equal(facts.tools.epr, tools.epr, 'refused: the other role has a different epr');
  return facts;
}

/** Commits of `repo` as text, and back to a file that can be fetched from. */
function bundle(repo: string, refs: string[]): string {
  const path = join(s.base, 'crossing.bundle');
  must(git(repo, ['bundle', 'create', '-q', path, ...refs]), 'bundle');
  return readFileSync(path, 'base64');
}

function unbundle(text: string, name: string): string {
  const path = join(DIR, 'tmp', `${name}.bundle`);
  writeFileSync(path, Buffer.from(text, 'base64'));
  return path;
}

// ---------------------------------------------------------------- setting up

const roster = () => join(s.me.repo, ROSTER);
const mirrorPath = () => join(s.base, 'origin.git');
const barePath = () => join(s.me.dir, 'isolated.git');
const rows = () => intents(s.me, { all: true }).intents;

/** Both roles as the shared fixture functions expect them. */
function fixture(): Fixture {
  return {
    base: s.base,
    seed: join(s.base, 'seed'),
    origin: mirrorPath(),
    baseSha: s.old,
    devices: role === 'a' ? { A: s.me, B: s.far } : { A: s.far, B: s.me },
    pending: {},
    outcomes: {},
  };
}

function actor(...args: string[]): string {
  return must(epr(s.me, ['actor', ...args, '--root', s.me.repo]), `actor ${args[1]}`).stdout;
}

function takeRoster(text: string): void {
  mkdirSync(dirname(roster()), { recursive: true });
  writeFileSync(roster(), text);
}

function nameSelf(): void {
  s.me.node = must(epr(s.me, ['peer', 'id']), 'peer id').stdout.trim();
  actor('device', 'endpoint', '--node-id', s.me.node);
  s.me.did = String(eprJson(s.me, ['peer', 'status', '--json', '--root', s.me.repo]).device);
}

/** This role's device, on a copy of dev whose shared server is gone but for the mirror. */
async function setUp(run: string, base: string, old: string): Promise<void> {
  const mirror = join(base, 'origin.git');
  assert.equal(devOf(mirror), old);
  const made = makeDevice(base, role, mirror);
  const home = join(made.dir, 'home');
  const me: Device = {
    ...made,
    label,
    did: '',
    node: '',
    port: await freePort(),
    policy: 'genesis/agentic/pool-policy.json',
    extraEnv: {
      ...stubTools(base),
      XDG_DATA_HOME: join(home, 'data'),
      XDG_STATE_HOME: join(home, 'state'),
      XDG_CACHE_HOME: join(home, 'cache'),
      XDG_RUNTIME_DIR: join(home, 'run'),
      EPR_PEER_RELAYS: String(process.env.EPR_PEER_RELAYS),
    },
  };
  prepareLandingDevice(me);
  me.extraEnv = { ...me.extraEnv, BRIT_BUILD_REF_BIN: realTool('brit-build-ref') };
  const checkOut = ['git', ...ANY_FILE, 'submodule', 'update', '--init', '--', PIN];
  must(runSync(checkOut, { cwd: me.repo, env: env(me) }), 'check out the pin');
  const dir = join(base, `from-${farRole}`);
  must(git(base, ['clone', '-q', '--bare', mirror, dir]), 'room for what the other role lands');
  must(git(dir, ['symbolic-ref', 'HEAD', 'refs/heads/dev']), 'name its head');
  const far: Device = { ...me, label: role === 'a' ? 'B' : 'A', dir, repo: dir, port: 0 };
  s = { checkout, tools, run, base, old, me, far, pins: {} };
  me.daemonEnv = linkEnv(fixture());
  privateRemote(fixture(), me);
}

async function init(file?: string): Promise<Facts> {
  assert.ok(!existsSync(statePath), 'this directory already has a device');
  const given = role === 'b' ? readFile(String(file), 'a-1') : undefined;
  // The first commit is too big to carry as text, so each role builds it from its own checkout, at a
  // fixed date. Equal files give an equal commit, and b goes on with nothing else.
  const date = '2026-01-01T00:00:00Z';
  Object.assign(process.env, { GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date });
  const { base, seed, baseSha } = seedRepository({ prefix: `${role}-`, seed: seedLanding });
  delete process.env.GIT_AUTHOR_DATE;
  delete process.env.GIT_COMMITTER_DATE;
  assert.equal(baseSha, given?.old ?? baseSha, "this checkout's files are not the ones a has");
  await setUp(given?.run ?? randomUUID(), base, baseSha);
  renameSync(join(seed, PIN), join(base, 'pin-source.gone'));
  if (given) {
    Object.assign(s.far, { did: given.did, node: given.node });
    s.farTools = given.tools;
    takeRoster(given.roster);
    const request = actor('device', 'enroll', '--handle', HANDLE);
    return { old: s.old, wrote: exportFile('b-1', { request }) };
  }
  actor(
    ...['witness', '--subject', `human:${HANDLE}`, '--as', 'agent:fixture@claude-opus-5-5'],
    ...['--session', session, '--basis', 'the two-machine rehearsal fixture']
  );
  nameSelf();
  const { did, node } = s.me;
  const facts = { old: s.old, did, node, roster: readFileSync(roster(), 'utf8') };
  return { old: s.old, wrote: exportFile('a-1', facts) };
}

function importFile(name: string): Facts {
  const step = basename(name, '.txt');
  const given = readFile(name, step);
  s.farTools = given.tools;
  const paper = join(s.base, `${step}.json`);
  if (step === 'b-1') {
    writeFileSync(paper, given.request);
    return { wrote: exportFile('a-2', { authorization: actor('device', 'authorize', paper) }) };
  }
  if (step === 'a-2') {
    writeFileSync(paper, given.authorization);
    actor('device', 'bind', paper);
    nameSelf();
    const facts = { did: s.me.did, node: s.me.node, roster: readFileSync(roster(), 'utf8') };
    return { wrote: exportFile('b-2', facts) };
  }
  if (step === 'b-2') {
    takeRoster(given.roster);
    Object.assign(s.far, { did: given.did, node: given.node });
    return { admitted: given.did };
  }
  assert.equal(step, `${farRole}-3`, `unknown file: ${step}`);
  const refs = ['+refs/heads/dev:refs/heads/dev', '+refs/notes/*:refs/notes/*'];
  must(git(s.far.repo, ['fetch', '-q', unbundle(given.landings, step), ...refs]), 'take landings');
  const dev = devOf(s.far.repo);
  const parents = must(git(s.far.repo, ['log', '-1', '--format=%P', dev]), 'parents').stdout.trim();
  assert.equal(dev, given.merge ?? given.tip, 'the landings are not the ones the file names');
  s.farTip = given.tip;
  s.merge ??= given.merge;
  return { tip: given.tip, intent: given.intent, merge: given.merge, dev, parents };
}

// ---------------------------------------------------------------- the link

const alive = () => s.me.daemon?.exitCode === null && s.me.daemon.signalCode === null;

function serve(listen?: string, peer?: string): Facts {
  assert.ok(!alive(), 'the daemon is already running');
  s.me.address = listen ?? s.me.address;
  s.far.address = peer ?? s.far.address;
  startDaemon(fixture(), s.me);
  return { port: s.me.port, listenGiven: Boolean(listen), peerGiven: Boolean(peer) };
}

async function restart(): Promise<Facts> {
  if (alive()) await stopDaemon(s.me);
  startDaemon(fixture(), s.me);
  return { starts: s.me.daemonStarts };
}

async function status(): Promise<Facts> {
  const seen = () => peerStatus(s.me).devices.find(x => x.device === s.far.did);
  const started = Date.now();
  const fresh = () => (seen()?.ageS ?? Infinity) <= 20;
  const heard = await waitFor('the other role is heard', 150_000, fresh).then(
    () => true,
    () => false
  );
  const waitedS = (Date.now() - started) / 1000;
  return { heard, waitedS, ownSeq: peerStatus(s.me).ownSeq, ...seen() };
}

// ---------------------------------------------------------------- landing and joining

/** Push HEAD through the real hook, and wait for what the hook leaves to finish: the release. */
async function push(tool: 'git' | 'brit'): Promise<void> {
  const { status: exit, stdout, stderr } = await startLanding(s.me, tool, session).outcome;
  assert.equal(exit, 0, `${stdout}\n${stderr}`);
  const released = () => leaseHolds(ledger(s.me)).at(-1)?.seconds != null;
  await waitFor('the lease is released', 60_000, released);
}

/** The hold of the one claim this landing made; there were `before` claims until then. */
function newHold(before: number) {
  const made = leaseHolds(ledger(s.me)).slice(before);
  assert.equal(made.length, 1, 'this landing made not one claim');
  return made[0];
}

async function land(flag?: string): Promise<Facts> {
  const die = flag === '--die';
  assert.ok(!die || role === 'a', 'refused: role b never kills its processes');
  const bare = barePath();
  assert.equal(devOf(bare), s.old, 'this role has landed already');
  // A second try pushes the same commit.
  s.tip ??= commitChange(s.me.repo, {
    path: `app/${label}.txt`,
    body: `${label}\n`,
    message: `split ${label}`,
    label,
  });
  const parent = must(git(s.me.repo, ['rev-parse', `${s.tip}^`]), 'parent').stdout.trim();
  const claims = leaseHolds(ledger(s.me)).length;
  let crash: Facts = {};
  if (die) crash = await crashAfterMove(bare);
  else await push('git');
  const hold = newHold(claims);
  const override = ledger(s.me).find(
    x => x.kind === 'override' && x.resource === DEV && x.session === hold.session
  );
  return { tip: s.tip, parent, dev: devOf(bare), hold, overrides: override?.overrode, ...crash };
}

/** Land; once dev has moved, let a rival push lose, then kill every process of this device. */
async function crashAfterMove(bare: string): Promise<Facts> {
  const rival = await rivalPush(fixture(), bare);
  const hold = holdAfterMove(bare);
  try {
    const landing = startLanding(s.me, 'brit', session);
    let early = '';
    void landing.outcome.then(o => (early = `the push ended first:\n${o.stdout}\n${o.stderr}`));
    await waitFor('dev moves', 300_000, () => hold.moved() || early !== '');
    assert.equal(early, '');
    const devBeforeKill = devOf(bare);
    const rivalLost = lostRace(await rival.send());
    const killed = killDevice(fixture(), s.me, assertOwnProcesses);
    await waitFor('every process of a is gone', 10_000, () => processesOf(s.me).length === 0);
    assert.notEqual((await landing.outcome).status, 0);
    const parts = ['peer serve', 'brit push', 'pre-push'];
    const killedParts = parts.filter(x => killed.some(line => line.includes(x)));
    return { devBeforeKill, rivalLost, killedParts, left: processesOf(s.me).length };
  } finally {
    rival.stop();
    hold.lift();
  }
}

function settle(): Facts {
  const tip = String(s.tip);
  assert.equal(devOf(barePath()), tip, 'dev does not hold the landing');
  const { intent, state: before, settled } = ownIntent(s.me, tip);
  must(settleByHand(s.me, tip, session), 'settle');
  const again = settleByHand(s.me, tip, session).status === 0 ? 'taken' : 'refused';
  const settledAfter = ownIntent(s.me, tip).settled?.length;
  return { tip, intent, before, settledBefore: settled?.length, again, settledAfter };
}

async function tips(count: string): Promise<Facts> {
  const enough = () => landedTips(rows()).length === Number(count);
  await waitFor(`${count} landings are recorded here`, 150_000, enough);
  must(git(barePath(), ['fsck', '--strict', '--connectivity-only', 'refs/heads/dev']), 'fsck');
  const head = must(git(s.me.repo, ['rev-parse', 'HEAD']), 'head').stdout.trim();
  if (!s.pins[head]) {
    // From an earlier try, if there is one.
    git(s.me.repo, ['worktree', 'remove', '--force', join(s.me.dir, `pin-${head.slice(0, 12)}`)]);
    s.pins[head] = await pinOffline(s.me, head);
  }
  return { landed: landedTips(rows()), dev: devOf(barePath()), pins: s.pins };
}

function mirror(which: string): Facts {
  const candidate = { own: s.tip, other: s.farTip, merge: s.merge }[which];
  assert.ok(candidate, `there is no such commit here yet: ${which}`);
  const before = devOf(mirrorPath());
  const refusal = mirrorOnce(fixture(), s.me, mirrorPath(), candidate);
  return { candidate, refusal, before, mirror: devOf(mirrorPath()) };
}

function conflict(): Facts {
  const candidate = String(s.merge);
  rmSync(join(s.base, 'diverged.git'), { recursive: true, force: true }); // From an earlier try.
  const { copy, foreign } = divergedMirror(fixture(), mirrorPath(), s.old);
  const refusal = mirrorOnce(fixture(), s.me, copy, candidate);
  const push = pushMirror(fixture(), copy, candidate, foreign);
  const why = `${push.stdout}\n${push.stderr}`.trim();
  const barePush = push.status !== 0 && /fast-forward/i.test(why) ? 'not a fast-forward' : why;
  return { candidate, foreign, refusal, barePush, mirror: devOf(copy) };
}

async function merge(): Promise<Facts> {
  assert.ok(role === 'a' && s.farTip, "a merges, once it has imported b's landing");
  const { repo } = s.me;
  must(git(repo, ['fetch', '-q', s.far.repo, 'refs/heads/dev']), "read b's landing");
  const join2 = ['merge', '-q', '--no-ff', '-m', 'Join both landings', 'FETCH_HEAD'];
  must(git(repo, join2, identity(label)), 'merge');
  s.merge = must(git(repo, ['rev-parse', 'HEAD']), 'merge').stdout.trim();
  const { refusal: beforeLanding } = mirror('merge');
  const claims = leaseHolds(ledger(s.me)).length;
  await push('brit');
  const hold = newHold(claims);
  const parents = must(git(repo, ['log', '-1', '--format=%P']), 'parents').stdout.trim();
  return { merge: s.merge, parents, beforeLanding, hold, dev: devOf(barePath()) };
}

function follow(): Facts {
  const before = devOf(barePath());
  // No plus sign, so this refuses anything but a fast-forward.
  must(git(barePath(), ['fetch', '-q', mirrorPath(), 'dev:dev']), 'follow');
  return { before, dev: devOf(barePath()) };
}

function receipt(): Facts {
  const landings = bundle(s.me.repo, [`^${s.old}`, 'dev', '--glob=refs/notes/*']);
  const { tip } = s;
  const { intent } = ownIntent(s.me, String(tip));
  const merge = role === 'a' ? s.merge : undefined;
  assert.ok(role === 'b' || merge, 'merge first');
  return { tip, merge, wrote: exportFile(`${role}-3`, { tip, intent, merge, landings }) };
}

/** The checks the simulated scenario makes of each receipt, as far as one device can make them. */
async function verifyReceipt(): Promise<Facts> {
  assert.ok(s.farTip && s.merge, "import the other role's landings first");
  const { A, B } = fixture().devices;
  const ofA = await receiptsOf(fixture(), A);
  const ofB = await receiptsOf(fixture(), B);
  const [a, b] = role === 'a' ? [s.tip, s.farTip] : [s.farTip, s.tip];
  const receipts = [
    { by: A, read: ofA.read, commit: String(a) },
    { by: B, read: ofB.read, commit: String(b) },
    { by: A, read: ofA.read, commit: s.merge },
  ].map(({ by, read, commit }) => {
    const { state, node } = read(commit);
    const row = rows().find(x => x.settled?.some(y => y.commit === commit));
    // It is for this commit, of this kind, and for the closure of the one landing recorded here.
    const bound =
      node?.success === true &&
      node.epoch === 3 &&
      node.commit === commit &&
      row?.verified === true &&
      row.settled?.length === 1 &&
      row.device === by.did &&
      row.own === (by === s.me) &&
      row.closures.app === node.inputsHash;
    return { by: by.label.toLowerCase(), commit, state, bound, signer: node?.agentId };
  });
  const { read, copy } = role === 'a' ? ofB : ofA;
  copy(s.farTip, s.old);
  return { receipts, copied: read(s.old).state };
}

// ---------------------------------------------------------------- the report

function report(): Facts {
  const text = readFileSync(evidencePath, 'utf8').trim();
  const lines = text.split('\n').map(line => JSON.parse(line) as Facts);
  const far = s.farTools ?? {};
  const differ = Object.keys(tools).filter(name => s.tools[name] !== far[name]);
  const facts = {
    role,
    ...judge(role, text),
    from: lines[0].at,
    to: lines.at(-1)?.at,
    box: process.env.F3_BOX,
    checkout: s.checkout,
    tools: { [role]: s.tools, [farRole]: far },
    toolsCompared: differ.length ? `THE TWO SIDES DIFFER: ${differ.join(', ')}` : 'the same',
    notInThisRun: 'p90 over ten lease holds, measured before',
  };
  const path = join(DIR, 'out', `report-${role}.json`);
  writeFileSync(path, `${JSON.stringify({ ...facts, lines }, null, 1)}\n`);
  return facts;
}

// ---------------------------------------------------------------- the box

const commands: Record<string, (...args: string[]) => Facts | Promise<Facts>> = {
  init,
  import: importFile,
  serve,
  restart,
  status,
  cut: () => {
    cutLink(fixture());
    return { cut: true };
  },
  join: () => ({ dropped: joinLink(fixture()) }),
  land,
  settle,
  tips,
  mirror,
  conflict,
  merge,
  follow,
  receipt,
  'verify-receipt': verifyReceipt,
  report,
  down: async () => {
    if (s && alive()) await stopDaemon(s.me);
    return {};
  },
};

async function answer(file: string): Promise<void> {
  const base = join(NOW, 'queue', basename(file, '.ask'));
  const [step, ...args] = readFileSync(`${base}.ask`, 'utf8').split('\0').slice(0, -1);
  renameSync(`${base}.ask`, `${base}.taken`);
  // The addresses given to `serve` stay out of the evidence.
  const shown = step === 'serve' ? [] : args;
  let line: Facts = { at: new Date().toISOString(), role, step, args: shown };
  try {
    assertDisposable();
    assert.ok(Object.hasOwn(commands, step), `no such command: ${step}`);
    assert.ok(s || ['init', 'down'].includes(step), 'init first');
    line = { ...line, ...(await commands[step](...args)) };
  } catch (error) {
    const text = String((error as Error).message);
    line = {
      ...line,
      error: text.length > 2500 ? `${text.slice(0, 500)} … ${text.slice(-2000)}` : text,
    };
  }
  line = { run: s?.run, ...line };
  if (step !== 'report') appendFileSync(evidencePath, `${JSON.stringify(line)}\n`);
  if (s) {
    // The daemon is a process of this box, not a fact that outlives it.
    const kept = JSON.stringify(s, (key, value: unknown) => (key === 'daemon' ? undefined : value));
    writeFileSync(statePath, kept);
  }
  writeFileSync(`${base}.out`, `${JSON.stringify(line)}\n`);
  writeFileSync(`${base}.new`, line.error ? '1' : '0');
  renameSync(`${base}.new`, `${base}.code`);
  if (step === 'down' && !line.error) process.exit(0);
}

checkEpr();
if (existsSync(statePath)) {
  s = JSON.parse(readFileSync(statePath, 'utf8')) as State;
  const then = { checkout: s.checkout, tools: s.tools };
  assert.deepEqual({ checkout, tools }, then, 'refused: not the checkout and tools of `init`');
}
assertDisposable();
process.stdout.write('ready\n');
for (;;) {
  const asked = readdirSync(join(NOW, 'queue')).filter(name => name.endsWith('.ask'));
  for (const file of asked) await answer(file);
  await sleep(200);
}
