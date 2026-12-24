/**
 * The inside of one role's box: it takes the commands two-machines.sh leaves in <dir>/queue, one at
 * a time, and prints one JSON line of evidence for each. The devices, landings, cut and mirror rule
 * are the ones the `@confined` scenario of landing-queue.feature uses.
 *
 *   init [file]           this role's keys, checkout, berth, private dev and mirror; b needs a's a-1.txt
 *   import <file>         take a file the other role exported
 *   serve [listen] [peer] start this role's peer daemon; with no addresses, through the relay alone
 *   status                wait until the other role was heard lately
 *   cut | join            stop, or restore, everything this daemon sends
 *   land [--die]          commit a change and push it to this role's own dev; --die is for a only
 *   restart               start the daemon again
 *   settle                a: record by hand that the landing took place
 *   tips <n>              wait until n landings are recorded here; check this role's dev and its pin
 *   mirror <own|other|merge>   move this role's mirror there, if its own records allow it
 *   conflict              a: offer the merge to a mirror that gained another commit
 *   merge                 a: merge b's landing and land the merge
 *   follow                b: fast-forward b's dev to the merge
 *   receipt               export this role's landings and signed receipts
 *   verify-receipt        verify the other role's receipts, and that a copied one does not verify
 *   report | down
 */
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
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
  mirrorOnce,
  ownIntent,
  PIN,
  pinOffline,
  prepareLandingDevice,
  privateRemote,
  pushMirror,
  realTool,
  receiptsOf,
  seedLanding,
  settleByHand,
  startLanding,
} from '../../steps/devflow/landing-queue.fixture.js';

type Facts = Record<string, unknown>;
interface State {
  base: string;
  /** The commit both roles start from. */
  old: string;
  me: Device;
  /** The other role: its name and keys' public halves, and a bare copy of what it landed. */
  far: Device;
  tip?: string;
  farTip?: string;
  merge?: string;
}

const DIR = String(process.env.F3_DIR);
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
  for (const path of ['/', '/usr', repository, dirname(EPR)]) {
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

/** Write a text file for the other machine, unless this device's key material is in it. */
function exportFile(step: string, facts: Facts): string {
  const body = `${JSON.stringify({ kind: 'f3-two-machines@1', from: role, step, ...facts })}\n`;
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

function readFile(name: string, step: string): Record<string, string> {
  const facts = JSON.parse(readFileSync(join(DIR, 'in', basename(name)), 'utf8')) as Record<
    string,
    string
  >;
  assert.deepEqual([facts.kind, facts.step], ['f3-two-machines@1', step], 'not the expected file');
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
async function setUp(base: string, old: string): Promise<void> {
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
  s = { base, old, me, far: { ...me, label: role === 'a' ? 'B' : 'A', dir, repo: dir, port: 0 } };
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
  await setUp(base, baseSha);
  renameSync(join(seed, PIN), join(base, 'pin-source.gone'));
  if (given) {
    Object.assign(s.far, { did: given.did, node: given.node });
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
  assert.equal(given.from, farRole, 'this file came from this role');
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
  s.farTip = given.tip;
  s.merge ??= given.merge;
  return { tip: given.tip, merge: given.merge, dev: devOf(s.far.repo) };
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

async function land(flag?: string): Promise<Facts> {
  const die = flag === '--die';
  assert.ok(!die || role === 'a', 'refused: role b never kills its processes');
  const cut = existsSync(join(s.base, 'link-cut'));
  const tip = commitChange(s.me.repo, {
    path: `app/${label}${s.tip ? '-again' : ''}.txt`,
    body: `${label}\n`,
    message: `split ${label}`,
    label,
  });
  s.tip ??= tip;
  const parent = must(git(s.me.repo, ['rev-parse', `${tip}^`]), 'parent').stdout.trim();
  const hold = die ? holdAfterMove(barePath()) : undefined;
  const push = startLanding(s.me, role === 'a' ? 'brit' : 'git', session);
  let early = '';
  void push.outcome.then(o => (early = `the push ended first:\n${o.stdout}\n${o.stderr}`));
  let killed: string[] = [];
  if (hold) {
    await waitFor('dev moves', 300_000, () => hold.moved() || early !== '');
    assert.equal(early, '');
    killed = killDevice(fixture(), s.me, assertOwnProcesses);
    hold.lift();
  }
  const outcome = await push.outcome;
  assert.equal(outcome.status === 0, !die, `${outcome.stdout}\n${outcome.stderr}`);
  return {
    tip,
    fromOld: parent === s.old,
    cut,
    override: ledger(s.me).some(
      x => x.kind === 'override' && x.resource === DEV && x.overrode === s.far.did
    ),
    dev: devOf(barePath()),
    seconds: outcome.ms / 1000,
    killed: killed.length,
    killedParts: ['peer serve', 'brit push', 'pre-push'].filter(x =>
      killed.some(line => line.includes(x))
    ),
  };
}

function settle(): Facts {
  const tip = String(s.tip);
  assert.equal(devOf(barePath()), tip, 'dev does not hold the landing');
  const { state: before } = ownIntent(s.me, tip);
  must(settleByHand(s.me, tip, session), 'settle');
  const again = settleByHand(s.me, tip, session).status === 0 ? 'taken' : 'refused';
  return { tip, before, again };
}

async function tips(count: string): Promise<Facts> {
  const enough = () => landedTips(rows()).length === Number(count);
  await waitFor(`${count} landings are recorded here`, 150_000, enough);
  must(git(barePath(), ['fsck', '--strict', '--connectivity-only', 'refs/heads/dev']), 'fsck');
  // Each commit's pin is checked out once; a second ask for the same commit finds it done.
  const head = must(git(s.me.repo, ['rev-parse', 'HEAD']), 'head').stdout.trim();
  const done = existsSync(join(s.me.dir, `pin-${head.slice(0, 12)}`));
  const pin = done ? 'checked before' : await pinOffline(s.me, head);
  return { landed: landedTips(rows()), own: s.tip, dev: devOf(barePath()), pin };
}

function mirror(which: string): Facts {
  const landed = rows().find(x => !x.own)?.settled?.[0]?.commit;
  const candidate = { own: s.tip, other: s.farTip ?? landed, merge: s.merge }[which] ?? 'unknown';
  const before = devOf(mirrorPath());
  const refusal = mirrorOnce(fixture(), s.me, mirrorPath(), candidate);
  const after = devOf(mirrorPath());
  return { which, candidate, refusal, moved: after !== before, mirror: after };
}

function conflict(): Facts {
  const { copy, foreign } = divergedMirror(fixture(), mirrorPath(), s.old);
  const refusal = mirrorOnce(fixture(), s.me, copy, String(s.merge));
  const pushed = pushMirror(fixture(), copy, String(s.merge), foreign).status === 0;
  return { refusal, barePush: pushed ? 'taken' : 'refused', kept: devOf(copy) === foreign };
}

async function merge(): Promise<Facts> {
  assert.ok(role === 'a' && s.farTip, "a merges, once it has imported b's landing");
  const { repo } = s.me;
  must(git(repo, ['fetch', '-q', s.far.repo, 'refs/heads/dev']), "read b's landing");
  const join2 = ['merge', '-q', '--no-ff', '-m', 'Join both landings', 'FETCH_HEAD'];
  must(git(repo, join2, identity(label)), 'merge');
  s.merge = must(git(repo, ['rev-parse', 'HEAD']), 'merge').stdout.trim();
  const { refusal: beforeLanding } = mirror('merge');
  const { status: exit, stdout, stderr } = await startLanding(s.me, 'brit', session).outcome;
  assert.equal(exit, 0, `${stdout}\n${stderr}`);
  const hold = leaseHolds(ledger(s.me)).at(-1);
  const parents = must(git(repo, ['log', '-1', '--format=%P']), 'parents').stdout.trim();
  return { merge: s.merge, parents, beforeLanding, hold, dev: devOf(barePath()) };
}

function follow(): Facts {
  // No plus sign, so this refuses anything but a fast-forward.
  must(git(barePath(), ['fetch', '-q', mirrorPath(), 'dev:dev']), 'follow');
  return { dev: devOf(barePath()), isMerge: devOf(barePath()) === s.merge };
}

function receipt(): Facts {
  const landings = bundle(s.me.repo, [`^${s.old}`, 'dev', '--glob=refs/notes/*']);
  const wrote = exportFile(`${role}-3`, { tip: s.tip, merge: s.merge, landings });
  return { tip: s.tip, merge: s.merge, wrote };
}

async function verifyReceipt(): Promise<Facts> {
  assert.ok(s.farTip, "import the other role's landings first");
  const { read, copy } = await receiptsOf(fixture(), s.far);
  const verified = [s.farTip, ...(role === 'b' && s.merge ? [s.merge] : [])].map(commit => {
    const { state, node } = read(commit);
    const row = rows().find(x => x.settled?.some(y => y.commit === commit));
    // The receipt is for this commit, and for the closure this device was told of over the link.
    const bound =
      node?.success === true &&
      node.commit === commit &&
      row?.device === s.far.did &&
      row.closures.app === node.inputsHash;
    return { commit, state, bound, signer: node?.agentId };
  });
  copy(s.farTip, s.old);
  return { verified, copied: read(s.old).state };
}

// ---------------------------------------------------------------- the report

/* eslint-disable @typescript-eslint/no-explicit-any */
/** Each clause of the Verify text, from this role's own evidence lines. */
function report(): Facts {
  const text = readFileSync(evidencePath, 'utf8').trim();
  const lines = text.split('\n').map(line => JSON.parse(line) as any);
  const some = (step: string, test: (x: any) => boolean) =>
    lines.some(x => x.step === step && !x.error && test(x));
  const refused = (why: string) => some('mirror', x => String(x.refusal).startsWith(why));
  const landed = (x: any) => x.cut && x.fromOld && x.override && x.dev === x.tip;
  const seen: Record<string, boolean> = {
    'the cut dropped what this role sent': some('join', x => x.dropped > 0),
    'it landed while cut apart, on the shared old commit': some('land', landed),
    'the pinned submodule checks out without its source': some('tips', x => x.pin.length === 40),
    'both tips survive': some('tips', x => x.landed.length > 1 && x.landed.includes(x.own)),
    'no mirror that lacks the other landing': refused('landed tip not contained'),
    'the mirror fast-forwards to the merge': some('mirror', x => x.which === 'merge' && x.moved),
    "the other role's receipts verify and a copied one does not": some(
      'verify-receipt',
      x =>
        x.copied === 'misplaced' && x.verified.every((y: any) => y.state === 'verified' && y.bound)
    ),
  };
  if (role === 'a') {
    seen['killed after its dev moved'] = some('land', x => landed(x) && x.killedParts.length === 3);
    seen['no mirror before the landing is settled'] = refused('landing not settled');
    seen['a conflicting mirror stops'] = some(
      'conflict',
      x => x.kept && x.barePush === 'refused' && x.refusal?.startsWith('mirror head not contained')
    );
  } else {
    seen["b's dev follows to the merge"] = some('follow', x => x.isMerge);
  }
  const digest = (path: string) => createHash('sha256').update(readFileSync(path)).digest('hex');
  const facts = {
    from: lines[0].at,
    to: lines.at(-1).at,
    box: process.env.F3_BOX,
    checkout: process.env.F3_COMMIT,
    epr: digest(EPR),
    brit: digest(realTool('brit')),
    britBuildRef: digest(realTool('brit-build-ref')),
    verify: Object.fromEntries(
      Object.entries(seen).map(([clause, yes]) => [clause, yes ? 'shown' : 'NOT SHOWN'])
    ),
    failed: lines.filter(x => x.error).map(x => `${x.step}: ${x.error.split('\n')[0]}`),
    notInThisRun: 'p90 over ten lease holds, measured before',
  };
  const path = join(DIR, 'out', `report-${role}.json`);
  writeFileSync(path, `${JSON.stringify({ ...facts, lines }, null, 1)}\n`);
  return facts;
}
/* eslint-enable @typescript-eslint/no-explicit-any */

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
  const base = join(DIR, 'queue', basename(file, '.ask'));
  const [step, ...args] = readFileSync(`${base}.ask`, 'utf8').split('\0').slice(0, -1);
  renameSync(`${base}.ask`, `${base}.taken`);
  let line: Facts = { at: new Date().toISOString(), role, step };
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
if (existsSync(statePath)) s = JSON.parse(readFileSync(statePath, 'utf8')) as State;
assertDisposable();
process.stdout.write('ready\n');
for (;;) {
  const asked = readdirSync(join(DIR, 'queue')).filter(name => name.endsWith('.ask'));
  for (const file of asked) await answer(file);
  await sleep(200);
}
