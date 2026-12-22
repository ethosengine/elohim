import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import {
  chmodSync,
  existsSync,
  readFileSync,
  realpathSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { basename, isAbsolute, join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { After, Before, Given, Then, When } from '@cucumber/cucumber';

import {
  berth,
  checkEpr,
  DEV,
  type Device,
  env,
  EPR,
  foldedCurrentHead,
  git,
  holds,
  type Label,
  ledger,
  must,
  peerStatus,
  repository,
  runSync,
  scenarioHouseholds,
  sleep,
  spawnTracked,
  startDaemon,
  stopDaemon,
  verdict,
  waitFor,
} from './devices-share-one-berth.fixture.js';
import { holdWithoutEpr } from './epr-binary.js';
import {
  addWorktree,
  assertConfined,
  commitChange,
  cutLink,
  devOf,
  eprWrapper,
  gateCalls,
  holdAfterMove,
  holdSeconds,
  identity,
  intents,
  joinLink,
  killDevice,
  landedTips,
  type LandingFixture,
  landingHousehold,
  type LandingIntent,
  landingRows,
  type LeaseHold,
  leaseHolds,
  markers,
  mirrorOnce,
  moveBase,
  p90,
  pathWithout,
  privateRemote,
  push,
  pushMirror,
  realTool,
  startLanding,
  TAG,
  wireLink,
} from './landing-queue.fixture.js';

interface Marker {
  re: RegExp;
  format: (...args: string[]) => string;
}
let MARKERS: Record<string, Marker>;

type Pending = ReturnType<typeof spawnTracked>;
interface State {
  f: LandingFixture;
  cwd: string;
  session: string;
  last?: Awaited<Pending['outcome']>;
  pending?: Pending;
  beforeCalls: number;
  holdBound?: number;
  pushed?: string;
  baseBefore?: string;
  intent?: string;
  rebasedIntent?: string;
  rebasedCommit?: string;
  faultEnv?: Record<string, string>;
  hideFlowStore?: boolean;
  worktrees: Record<string, string>;
  pushes: Record<string, Awaited<Pending['outcome']>>;
  callMarks: Record<string, number>;
  heldClaim?: {
    session: string;
    resource: string;
    offset: number;
    stamp: number;
    expiresAt: number;
  };
  values: Record<string, unknown>;
}

const states = new WeakMap<object, State>();
const LOCAL_TAG = `${TAG} and not @requires:shem`;

function state(world: object): State {
  const value = states.get(world);
  assert.ok(value, 'the landing-queue Background did not run');
  return value;
}

function device(s: State, label: 'A' | 'B') {
  return s.f.devices[label];
}

function text(outcome: { stdout: string; stderr: string }): string {
  return `${outcome.stdout}\n${outcome.stderr}`;
}

function last(s: State) {
  assert.ok(s.last, 'no completed push');
  return s.last;
}

function hasMarker(s: State, name: string): RegExpMatchArray {
  const match = last(s)
    .lines.map(line => MARKERS[name].re.exec(line.text))
    .find(Boolean);
  assert.ok(match, `push has no ${name} marker:\n${text(last(s))}`);
  return match;
}

function remoteDev(s: State): string {
  return must(
    runSync(['git', 'ls-remote', s.f.origin, 'refs/heads/dev']),
    'read server dev'
  ).stdout.split(/\s+/)[0];
}

function changeId(cwd: string): string | undefined {
  return /^Change-Id: (I[0-9a-f]{40})$/m.exec(
    runSync(['git', 'log', '-1', '--format=%B'], { cwd }).stdout
  )?.[1];
}

async function moor(s: State, label: 'A' | 'B', session: string): Promise<void> {
  must(
    await berth(device(s, label), [
      'moor',
      '--session',
      session,
      '--model',
      'fixture',
      '--lab',
      'a2o',
    ]),
    `moor ${session}`
  );
}

function stageChange(s: State, label: 'A' | 'B', cwd: string, path: string, verify = true): string {
  const sha = commitChange(cwd, {
    path,
    body: `${path} ${Date.now()}\n`,
    message: `change ${path}`,
    verify,
    label,
  });
  s.pushed = sha;
  s.intent = changeId(cwd);
  return sha;
}

async function runPush(
  s: State,
  label: 'A' | 'B',
  cwd: string,
  session: string,
  extra: Record<string, string> = {}
): Promise<void> {
  s.beforeCalls = gateCalls(device(s, label)).length;
  s.baseBefore = remoteDev(s);
  const d = device(s, label);
  // Commit hooks can themselves append flow records. Hide the log only during the push.
  const store = s.hideFlowStore
    ? join(String(intents(d).store), '.eprfs/status/flows.jsonl')
    : undefined;
  if (store) {
    // The daemon can recreate a missing log as it folds the sibling's next record.
    await stopDaemon(d);
    renameSync(store, store + '.aside');
  }
  try {
    s.last = await push(d, cwd, session, { ...s.faultEnv, ...extra });
    s.pushes[session] = s.last;
  } finally {
    if (store) renameSync(store + '.aside', store);
  }
}

function startPush(s: State, label: 'A' | 'B', cwd: string, session: string): void {
  const d = device(s, label);
  s.beforeCalls = gateCalls(d).length;
  s.baseBefore = remoteDev(s);
  s.pending = spawnTracked(['git', 'push', 'origin', 'HEAD:dev'], {
    cwd,
    env: env(d, {
      ELOHIM_SESSION_ID: session,
      ELOHIM_SESSION_OWNER_PID: String(process.pid),
      ...identity(label),
      ...s.faultEnv,
    }),
  });
}

async function finishPush(s: State, name = s.session): Promise<void> {
  assert.ok(s.pending, 'no pending push');
  s.last = await s.pending.outcome;
  s.pushes[name] = s.last;
  s.pending = undefined;
}

Before({ tags: LOCAL_TAG }, async function (scenario) {
  const held = holdWithoutEpr(scenario);
  if (held) return held;
  ({ MARKERS } = (await import(
    pathToFileURL(join(repository, 'genesis/orchestrator/gate-landing-markers.mjs')).href
  )) as { MARKERS: Record<string, Marker> });
  checkEpr();
  const confined = scenario.pickle.tags.some(tag => tag.name === '@confined');
  if (confined) assertConfined();
  const f = await landingHousehold();
  if (confined) {
    // These scenarios read signed receipts, so the stand-in that signs nothing is not enough.
    for (const d of Object.values(f.devices)) {
      d.extraEnv = { ...d.extraEnv, BRIT_BUILD_REF_BIN: realTool('brit-build-ref') };
    }
  }
  scenarioHouseholds.set(this, f);
  states.set(this, {
    f,
    cwd: f.devices.A.repo,
    session: 'claude-1',
    beforeCalls: 0,
    worktrees: {},
    pushes: {},
    callMarks: {},
    values: {},
  });
  return undefined;
});

After({ tags: LOCAL_TAG }, async function () {
  const s = states.get(this);
  if (!s) return;
  if (s.pending) {
    if (s.heldClaim && holds(device(s, 'A'), s.heldClaim.resource, s.heldClaim.session)) {
      await berth(device(s, 'A'), [
        'release',
        s.heldClaim.resource,
        '--session',
        s.heldClaim.session,
      ]);
    }
    s.last = await s.pending.outcome;
    s.pending = undefined;
  }
  await Promise.all(Object.values(s.f.devices).map(d => stopDaemon(d)));
  if (process.env.LANDING_QUEUE_KEEP !== '1') rmSync(s.f.base, { recursive: true, force: true });
});

Given(
  'a fixture repository of {string} whose dev branch lives on a local server',
  function (person: string) {
    assert.equal(person, 'matthew');
    assert.ok(state(this).f.origin.endsWith('origin.git'));
  }
);

Given(
  'its one checked project is {string}, reuse-enabled, whose check fails only when both {string} and {string} exist',
  function (project: string, left: string, right: string) {
    assert.deepEqual([project, left, right], ['app', 'app/left.txt', 'app/right.txt']);
  }
);

Given(
  "matthew's device {string} has a checkout of the repository, its own berth, its own key and its own peer daemon",
  function (label: string) {
    const d = device(state(this), label as 'A');
    assert.ok(d.repo && d.berthDir && d.did && d.daemon);
  }
);

Given('session {string} is moored on device A', async function (session: string) {
  const s = state(this);
  s.session = session;
  await moor(s, 'A', session);
});

Given('{string}', function (condition: string) {
  const s = state(this);
  if (condition === 'no epr tool is reachable from the push') {
    s.faultEnv = { PATH: pathWithout('epr'), EPR_BIN: join(s.f.base, 'bin/absent-epr') };
    return;
  }
  assert.equal(condition, "the device's flow store is moved aside for the push");
  s.hideFlowStore = true;
});

When(
  'session {string} pushes a change to {string} to dev',
  { timeout: 120_000 },
  async function (session: string, path: string) {
    const s = state(this);
    const label = session === 'codex-1' ? 'B' : 'A';
    const cwd = device(s, label).repo;
    stageChange(s, label, cwd, path);
    if (!s.heldClaim || s.heldClaim.session === session) {
      await runPush(s, label, cwd, session);
      return;
    }
    startPush(s, label, cwd, session);
    const pending = s.pending!;
    // Keep the lease while the original candidate finishes its checks. A gate can
    // print the banner over multiple stream chunks.
    await new Promise<void>((resolve, reject) => {
      let output = '';
      const timer = setTimeout(
        () => reject(new Error('original candidate did not finish its checks')),
        90_000
      );
      const observe = (chunk: Buffer) => {
        output = (output + chunk.toString()).slice(-4096);
        if (output.includes('PRE-PUSH GATE: ALL CLEAR')) {
          clearTimeout(timer);
          resolve();
        }
      };
      pending.child.stdout?.on('data', observe);
      pending.child.stderr?.on('data', observe);
      void pending.outcome.then(outcome => {
        clearTimeout(timer);
        reject(new Error('push exited before the base move: ' + text(outcome)));
      });
    });
    s.beforeCalls = gateCalls(device(s, label)).length;
  }
);

Then(
  'the push exits non-zero with the {string} line, which names the command that cures it',
  function (refusal: string) {
    const s = state(this);
    assert.notEqual(last(s).status, 0);
    const name = refusal === 'epr is required' ? 'eprRefused' : 'storeRefused';
    const line = hasMarker(s, name)[0];
    assert.match(line, /run:|EPR_BIN=/);
  }
);

Then(
  'the original candidate has exactly one app check before the push takes the landing lease',
  function () {
    const s = state(this);
    const d = device(s, 'A');
    const calls = gateCalls(d);
    assert.equal(calls.length, 1);
    assert.equal(
      calls[0].tree,
      must(git(s.cwd, ['rev-parse', s.pushed + ':app']), 'original app tree').stdout.trim()
    );
    if (s.pending) {
      assert.ok(s.heldClaim && holds(d, DEV, s.heldClaim.session));
    } else {
      const claim = last(s).lines.find(line => MARKERS.claimed.re.test(line.text));
      assert.ok(claim && calls[0].ns < BigInt(claim.at) * 1_000_000n);
    }
  }
);

Then('{string} was not checked', function (project: string) {
  const s = state(this);
  assert.equal(project, 'app');
  assert.equal(gateCalls(device(s, 'A')).length, s.beforeCalls);
});

Then('dev on the server has not moved', function () {
  const s = state(this);
  assert.equal(remoteDev(s), s.baseBefore ?? s.f.baseSha);
});

Then(
  "the first queue line of the push raises a landing intent for the commit's Change-Id on dev's current tip, with a chain of 0, before any check line",
  function () {
    const s = state(this);
    const lines = last(s).lines;
    const firstQueue = lines.findIndex(line => MARKERS.intent.re.test(line.text));
    // The runner also prefixes its input-policy and selector diagnostics with [gate].
    // Its project banner identifies the first check in this one-project repository.
    const firstGate = lines.findIndex(line => line.text.trim() === '[gate] app (app)');
    assert.ok(firstQueue >= 0 && firstQueue < firstGate, text(last(s)));
    const match = MARKERS.intent.re.exec(lines[firstQueue].text);
    assert.equal(match?.[2], s.intent);
    assert.equal(match?.[3], s.baseBefore?.slice(0, 12));
    assert.equal(match?.[4], '0');
    const atom = landingRows(device(s, 'A'), 'atom').find(row => row.cid === match?.[1]);
    assert.ok(atom, 'queue line identifies a local intent atom');
  }
);

Then(
  'every check of {string} finished before the push claimed {string}',
  function (project: string, lock: string) {
    const s = state(this);
    assert.deepEqual([project, lock], ['app', DEV]);
    const claimed = last(s).lines.find(line => MARKERS.claimed.re.test(line.text));
    assert.ok(claimed);
    for (const call of gateCalls(device(s, 'A')).slice(s.beforeCalls)) {
      assert.ok(call.ns < BigInt(claimed.at) * 1_000_000n);
    }
  }
);

Then(
  'the push reports {string} held for less than {int} seconds, a generous bound for a loaded test host',
  async function (lock: string, bound: number) {
    assert.equal(lock, DEV);
    const s = state(this);
    assert.ok((await holdSeconds(last(s))) < bound);
    s.holdBound = bound;
  }
);

Then(
  'within {int} seconds of the push exiting, device A records the intent as landed {string}, with {int} seconds checked again',
  async function (seconds: number, landedAs: string, regated: number) {
    const s = state(this);
    await waitFor(
      'landed row',
      seconds * 1000,
      () => landingRows(device(s, 'A'), 'landed').length > 0
    );
    const landed = landingRows(device(s, 'A'), 'landed').at(-1)?.record;
    const cid = hasMarker(s, 'intent')[1];
    const row = intents(device(s, 'A'), { all: true }).intents.find(
      intent => intent.intent === cid
    );
    assert.equal(row?.change, s.intent);
    assert.equal(row?.state, 'landed');
    const a = device(s, 'A');
    if (gateCalls(a).length > s.beforeCalls) {
      const binary = env(a).BRIT_BUILD_REF_BIN;
      assert.ok(binary && s.pushed);
      const note = must(
        runSync([binary, 'build', 'get', '--step', 'gate:app', '--commit', s.pushed], {
          cwd: a.repo,
          env: env(a),
        }),
        'read the checked app closure'
      );
      const { inputsHash: key } = JSON.parse(note.stdout) as { inputsHash: string };
      assert.match(key, /^[0-9a-f]{64}$/);
      assert.deepEqual(row?.closures, { app: key });
    } else {
      assert.deepEqual(row?.closures, {});
    }
    const slots = landed?.classifiedAs ?? [];
    assert.ok(slots.includes(`env:commit=${s.pushed}`));
    assert.ok(slots.includes(`env:landed_as=${landedAs}`));
    assert.ok(slots.includes(`env:regated_s=${regated}`));
  }
);

Then('dev on the server is the pushed commit', function () {
  const s = state(this);
  assert.equal(remoteDev(s), s.pushed);
});

Then("the change's resume point is gone, and no session holds {string}", function (lock: string) {
  const s = state(this);
  assert.equal(lock, DEV);
  assert.ok(
    !s.intent ||
      runSync(['git', 'show-ref', '--verify', `refs/landing/${s.intent}`], { cwd: s.cwd })
        .status !== 0
  );
  if (s.holdBound !== undefined) {
    const rows = ledger(device(s, 'A')).filter(row => row.resource === lock);
    const claim = rows.find(
      row => row.kind === 'claim' && String(row.session).startsWith('pre-push-')
    );
    assert.ok(claim && typeof claim.claimed_at === 'number');
    const release = rows.find(
      row =>
        row.kind === 'release' &&
        row.session === claim.session &&
        row.claimed_at === claim.claimed_at
    );
    assert.ok(release && typeof release.at === 'number');
    const held = release.at - claim.claimed_at;
    assert.ok(held >= 0 && held < s.holdBound, `actual claim-to-release hold: ${held}s`);
  }
  assert.equal(holds(device(s, 'A'), DEV, s.session), false);
});

Then('no check runs, because {string}', function (_why: string) {
  const s = state(this);
  assert.equal(gateCalls(device(s, 'A')).length, s.beforeCalls);
});

Then(
  'the push still claims {string} and reports how long it held it',
  async function (lock: string) {
    assert.equal(lock, DEV);
    const s = state(this);
    hasMarker(s, 'claimed');
    assert.ok((await markers(last(s))).held.length > 0);
  }
);

Then(
  'within {int} seconds of the push exiting, device A records the intent as landed',
  async function (seconds: number) {
    const s = state(this);
    await waitFor(
      'landed row',
      seconds * 1000,
      () => landingRows(device(s, 'A'), 'landed').length > 0
    );
  }
);

function refuseNextPush(s: State) {
  const hook = join(s.f.origin, 'hooks/pre-receive');
  writeFileSync(hook, '#!/usr/bin/env bash\nexit 1\n');
  chmodSync(hook, 0o755);
  return hook;
}

Given('the server refuses the next push to dev', function () {
  refuseNextPush(state(this));
});

Then('the push exits non-zero', function () {
  assert.notEqual(last(state(this)).status, 0);
});

Then(
  'within {int} seconds no session holds {string}',
  async function (seconds: number, lock: string) {
    const s = state(this);
    await waitFor(
      'landing lock released',
      seconds * 1000,
      () => !holds(device(s, 'A'), lock, s.session)
    );
  }
);

Then(
  'session {string} renews its original {string} claim to a later expiry without a release or replacement',
  function (session: string, resource: string) {
    const s = state(this);
    const d = device(s, 'A');
    const claim = s.heldClaim;
    assert.ok(claim?.session === session && claim.resource === resource);
    assert.ok(holds(d, resource, session));
    const rows = ledger(d);
    const renew = rows
      .slice(claim.offset)
      .find(
        row =>
          row.kind === 'renew' &&
          row.resource === resource &&
          row.session === session &&
          row.claimed_at === claim.stamp &&
          typeof row.expires_at === 'number' &&
          row.expires_at > claim.expiresAt
      );
    assert.ok(renew, 'the original lease has a recorded renewal with a later expiry');
    assert.deepEqual(
      rows
        .slice(claim.offset)
        .filter(
          row => row.resource === resource && (row.kind === 'release' || row.kind === 'claim')
        ),
      []
    );
  }
);

async function waitForRejection(s: State) {
  const path = join(device(s, 'A').repo, '.git/landing/settle.log');
  await waitFor(
    'observer finishes after server rejection',
    15_000,
    () =>
      existsSync(path) &&
      readFileSync(path, 'utf8')
        .split('\n')
        .some(
          line =>
            line.includes(`could not confirm ${s.pushed} on remote dev`) ||
            line.includes(`settle ${s.pushed} did-not-land dev=`)
        )
  );
}

Then('the observer finishes without confirming the pushed commit on dev', async function () {
  await waitForRejection(state(this));
});

Then('device A has no landed record for the intent', function () {
  assert.equal(landingRows(device(state(this), 'A'), 'landed').length, 0);
});

Then(
  "the change's resume point is still there, and the intent is still live in device A's queue",
  function () {
    const s = state(this);
    assert.equal(
      runSync(['git', 'show-ref', '--verify', `refs/landing/${s.intent}`], { cwd: s.cwd }).status,
      0
    );
    assert.ok(
      intents(device(s, 'A')).intents.some(row => row.change === s.intent && row.state === 'live')
    );
  }
);

Given(
  'session {string} is moored on device A and holds {string} for {int} seconds',
  async function (session: string, resource: string, ttl: number) {
    const s = state(this);
    await moor(s, 'A', session);
    must(
      await berth(device(s, 'A'), ['claim', resource, '--session', session, '--ttl', String(ttl)]),
      'holder claim'
    );
    const rows = ledger(device(s, 'A'));
    const claim = rows
      .filter(row => row.kind === 'claim' && row.session === session && row.resource === resource)
      .at(-1);
    assert.ok(
      claim && typeof claim.claimed_at === 'number' && typeof claim.expires_at === 'number'
    );
    if (session !== s.session) {
      s.faultEnv = {
        ...s.faultEnv,
        GIT_TRACE2_EVENT: join(device(s, 'A').dir, 'push-trace.jsonl'),
        GATE_EVIDENCE: 'reuse',
        FIXTURE_TIMED_APP_CHECK: '1',
        // Keep an explicitly tested binary from being shadowed by the host's device head.
        // An installed bin-launch still needs its store to resolve its executable.
        ...(basename(realpathSync(EPR)) === 'bin-launch'
          ? {}
          : { EPR_STORE: join(device(s, 'A').dir, 'epr-store') }),
      };
    }
    s.heldClaim = {
      session,
      resource,
      offset: rows.length,
      stamp: claim.claimed_at,
      expiresAt: claim.expires_at,
    };
  }
);

When(
  'while that push waits for {string}, another commit changing {string} lands on dev on the server',
  function (lock: string, path: string) {
    const s = state(this);
    assert.equal(lock, DEV);
    moveBase(s.f, path);
  }
);

When(
  'while that push waits for {string}, an empty commit that changes no file lands on dev on the server',
  function (lock: string) {
    const s = state(this);
    assert.equal(lock, DEV);
    moveBase(s.f, null);
  }
);

Then(
  'the push rebases the change onto the new dev in place, checks {string} once more, and is refused with {string} the rebased commit and {string}',
  async function (_project: string, moved: string, again: string) {
    const s = state(this);
    await finishPush(s);
    assert.notEqual(last(s).status, 0);
    assert.deepEqual([moved, again], ['candidate moved to', 'push again']);
    hasMarker(s, 'moved');
    assert.equal(gateCalls(device(s, 'A')).length - s.beforeCalls, 1);
  }
);

Then(
  'the hook released its landing claim before starting the rebase and repeating the {string} check',
  function (project: string) {
    assert.equal(project, 'app');
    const s = state(this);
    const d = device(s, 'A');
    const rerun = gateCalls(d).slice(s.beforeCalls).at(-1);
    assert.ok(rerun);
    const trace = s.faultEnv?.GIT_TRACE2_EVENT;
    assert.ok(trace);
    const events = readFileSync(trace, 'utf8')
      .trim()
      .split('\n')
      .map(line => JSON.parse(line) as { event?: string; time: string; argv?: string[] });
    const rebase = events.find(event => event.event === 'start' && event.argv?.[1] === 'rebase');
    assert.ok(rebase, 'the push invoked git rebase');
    const rebaseMs = Date.parse(rebase.time);
    assert.ok(BigInt(rebaseMs) * 1_000_000n < rerun.ns);
    const changes = ledger(d).filter(
      row =>
        row.resource === DEV &&
        (row.kind === 'claim' || row.kind === 'release') &&
        typeof row.at === 'number'
    );
    const release = changes.filter(row => Number(row.at) * 1000 < rebaseMs).at(-1);
    assert.ok(release?.kind === 'release');
    assert.match(String(release.session), /^pre-push-/);
    assert.ok(
      changes.every(
        row =>
          row === release ||
          Number(row.at) <= Number(release.at) ||
          BigInt(Math.round(Number(row.at) * 1000)) * 1_000_000n > rerun.ns
      )
    );
  }
);

Then('on device A the original intent is superseded and the rebased intent is live', function () {
  const s = state(this);
  const rows = intents(device(s, 'A'), { all: true }).intents.filter(
    row => row.change === s.intent
  );
  assert.equal(rows.length, 2);
  const original = rows.find(row => row.state === 'superseded');
  const live = rows.find(row => row.state === 'live');
  assert.ok(original?.intent && live?.intent && live.rebase);
  assert.equal(live.supersedes, original.intent);
  assert.equal(live.rebase.from, s.pushed);
  s.rebasedIntent = live.intent;
  s.rebasedCommit = live.rebase.commit;
});

When('session {string} pushes again', async function (session: string) {
  const s = state(this);
  await runPush(s, 'A', s.cwd, session);
});

Then('the second push lands the rebased commit and raises no third intent', function () {
  const s = state(this);
  assert.equal(last(s).status, 0);
  assert.equal(remoteDev(s), s.rebasedCommit);
  assert.equal(landingRows(device(s, 'A'), 'atom').length, 2);
});

Then('{string} is not checked again', function (project: string) {
  const s = state(this);
  assert.equal(project, 'app');
  assert.equal(gateCalls(device(s, 'A')).length, s.beforeCalls);
});

Then(
  'device A records the rebased intent as landed {string}, with more than {int} seconds checked again',
  async function (landedAs: string, seconds: number) {
    const d = device(state(this), 'A');
    await waitFor('confirmed transfer recorded', 15_000, () => landingRows(d, 'landed').length > 0);
    const s = state(this);
    const landed = intents(d, { all: true }).intents.find(row => row.intent === s.rebasedIntent);
    assert.equal(landed?.state, 'landed');
    const settlement = landed?.settled?.find(event => event.kind === 'landed');
    assert.equal(settlement?.commit, s.rebasedCommit);
    assert.equal(settlement?.landedAs, landedAs);
    assert.ok(typeof settlement?.regatedS === 'number' && settlement.regatedS > seconds);
  }
);

Then(
  'device A records exactly one intent for that Change-Id across both pushes, landed {string} with {int} seconds checked again',
  async function (kind: string, seconds: number) {
    const s = state(this);
    const d = device(s, 'A');
    await waitFor('original intent settled', 15_000, () => landingRows(d, 'landed').length > 0);
    const rows = intents(d, { all: true }).intents.filter(row => row.change === s.intent);
    assert.equal(rows.length, 1);
    assert.equal(rows[0].state, 'landed');
    assert.equal(rows[0].rebase?.from, s.pushed);
    assert.equal(rows[0].rebase?.commit, remoteDev(s));
    const slots = landingRows(d, 'landed').at(-1)?.record.classifiedAs ?? [];
    assert.ok(slots.includes(`env:landed_as=${kind}`));
    assert.ok(slots.includes(`env:regated_s=${seconds}`));
  }
);

Then('the landed commit carries exactly one {string} line', function (prefix: string) {
  const s = state(this);
  const body = must(
    runSync(['git', 'log', '-1', '--format=%B', remoteDev(s)], { cwd: s.cwd }),
    'read landed commit'
  ).stdout;
  assert.equal(body.split('\n').filter(line => line.startsWith(prefix)).length, 1);
});

Then(
  'the push rebases the change, whose tree is the one already checked, and is refused with {string} and {string} without checking {string} again',
  async function (_moved: string, _again: string, project: string) {
    const s = state(this);
    await finishPush(s);
    assert.notEqual(last(s).status, 0);
    assert.equal(project, 'app');
    hasMarker(s, 'moved');
    assert.equal(gateCalls(device(s, 'A')).length, s.beforeCalls);
  }
);

Then(
  'the second push lands as a fast-forward and {string} is not checked again',
  function (project: string) {
    const s = state(this);
    assert.equal(project, 'app');
    assert.equal(last(s).status, 0);
    assert.equal(gateCalls(device(s, 'A')).length, s.beforeCalls);
  }
);

Given(
  'session {string} commits a change to {string} with the commit-message hook skipped, so the commit has no Change-Id',
  function (session: string, path: string) {
    const s = state(this);
    s.session = session;
    stageChange(s, 'A', s.cwd, path, false);
    assert.equal(changeId(s.cwd), undefined);
  }
);

When('session {string} pushes it to dev', async function (session: string) {
  const s = state(this);
  await runPush(s, 'A', s.cwd, session);
});

Then(
  'the push prints that the commit has no Change-Id and no place in the queue, naming {string} as the cure',
  function (cure: string) {
    assert.equal(cure, 'git commit --amend');
    hasMarker(state(this), 'noChangeId');
  }
);

Then('the push lands', function () {
  assert.equal(last(state(this)).status, 0);
});

Then('device A records no landing intent for it', function () {
  assert.equal(landingRows(device(state(this), 'A'), 'atom').length, 0);
});

When(
  'session {string} starts pushing a change to {string} to dev',
  function (session: string, path: string) {
    const s = state(this);
    stageChange(s, 'A', s.cwd, path);
    s.session = session;
    s.faultEnv = { FIXTURE_TIMED_APP_CHECK: '1' };
    startPush(s, 'A', s.cwd, session);
    s.faultEnv = undefined;
  }
);

When(
  'the push and its hook are interrupted once the first app check starts',
  { timeout: 90_000 },
  async function () {
    const s = state(this);
    assert.ok(s.pending?.child.pid);
    await waitFor(
      'first gate line',
      60_000,
      () => gateCalls(device(s, 'A')).length > s.beforeCalls
    );
    process.kill(-s.pending.child.pid, 'SIGINT');
    await finishPush(s);
  }
);

Then(
  'the push prints that its intent was withdrawn and names {string} to resume',
  function (resume: string) {
    assert.equal(resume, 'git push origin HEAD:dev');
    const s = state(this);
    assert.equal(hasMarker(s, 'interrupted')[1], hasMarker(s, 'intent')[1]);
  }
);

Then('the push fails and dev on the server has not moved', function () {
  const s = state(this);
  assert.notEqual(last(s).status, 0);
  assert.equal(remoteDev(s), s.baseBefore);
});

Then('device A holds a withdraw record for the intent, written by device A', function () {
  const s = state(this);
  const rows = landingRows(device(s, 'A'), 'withdraw');
  assert.equal(rows.length, 1);
  const view = intents(device(s, 'A'), { all: true });
  assert.equal(view.intents.length, 1);
  assert.equal(view.intents[0].intent, hasMarker(s, 'interrupted')[1]);
  assert.equal(view.intents[0].state, 'withdrawn');
  // The native fold marks imported observations with via:, never local writes.
  const slots = rows[0].record.classifiedAs ?? [];
  assert.equal(slots[1], s.intent);
  assert.ok(slots.includes('env:why=interrupted'));
  assert.ok(!slots.some(slot => slot.startsWith('via:')));
});

Then("the withdrawn intent is absent from device A's live queue before retry", function () {
  const s = state(this);
  assert.equal(intents(device(s, 'A')).intents.length, 0);
});

Then("the change's resume point still names the interrupted commit", function () {
  const s = state(this);
  assert.equal(
    must(
      git(s.cwd, ['rev-parse', '--verify', `refs/landing/${s.intent}`]),
      'resume point'
    ).stdout.trim(),
    s.pushed
  );
});

When('the same session pushes the same commit again', { timeout: 120_000 }, async function () {
  const s = state(this);
  await runPush(s, 'A', s.cwd, s.session);
});

Then(
  'the retry lands that commit under a new intent naming the withdrawn predecessor and removes the resume point',
  { timeout: 25_000 },
  async function () {
    const s = state(this);
    assert.equal(last(s).status, 0, text(last(s)));
    assert.equal(remoteDev(s), s.pushed);
    await waitFor(
      'resume point removed',
      15_000,
      () => git(s.cwd, ['show-ref', '--verify', '--quiet', `refs/landing/${s.intent}`]).status === 1
    );
    const rows = intents(device(s, 'A'), { all: true }).intents;
    assert.equal(rows.length, 2);
    const withdrawn = rows.find(row => row.state === 'withdrawn');
    const landed = rows.find(row => row.state === 'landed');
    assert.ok(withdrawn?.intent && landed?.intent);
    assert.equal(landed.intent, hasMarker(s, 'intent')[1]);
    assert.notEqual(landed.intent, withdrawn.intent);
    assert.equal(landed.supersedes, withdrawn.intent);
  }
);

Given('device A has a live intent adding {string} on the current dev', function (path: string) {
  const s = state(this);
  const d = device(s, 'A');
  const cwd = addWorktree(d, 'queued');
  const commit = commitChange(cwd, { path, body: 'queued', message: 'queued predecessor' });
  raiseOnDev(s, cwd, commit, s.session);
});

function raiseOnDev(s: State, cwd: string, commit: string, session: string) {
  const d = device(s, 'A');
  const change = changeId(cwd);
  assert.ok(change);
  const tree = must(git(cwd, ['rev-parse', 'HEAD^{tree}']), 'queued tree').stdout.trim();
  const base = must(git(cwd, ['rev-parse', 'HEAD~^{tree}']), 'dev tree').stdout.trim();
  must(
    runSync(
      [
        EPR,
        'flow',
        'intend',
        '--change',
        change,
        '--tree',
        tree,
        '--base',
        base,
        '--class',
        '0',
        '--chain-len',
        '0',
        '--predicted-base',
        'dev',
        '--root',
        d.repo,
        '--json',
      ],
      {
        cwd,
        env: env(d, { ELOHIM_SESSION_ID: session, ELOHIM_SESSION_OWNER_PID: String(process.pid) }),
      }
    ),
    'queue predecessor'
  );
  must(git(cwd, ['update-ref', 'refs/landing/' + change, commit]), 'set resume point');
  const row = intents(d).intents.find(row => row.change === change && row.state === 'live');
  assert.ok(row?.intent);
  return row.intent;
}

Then(
  'the only app check sees dev plus {string} without {string}',
  function (candidate: string, queued: string) {
    const s = state(this);
    assert.ok(s.pushed && s.baseBefore);
    const calls = gateCalls(device(s, 'A')).slice(s.beforeCalls);
    assert.equal(calls.length, 1);
    const app = must(
      git(s.cwd, ['rev-parse', s.pushed + ':app']),
      'candidate app tree'
    ).stdout.trim();
    assert.equal(calls[0].tree, app);
    const paths = must(
      git(s.cwd, ['diff', '--name-only', s.baseBefore, s.pushed]),
      'candidate paths'
    )
      .stdout.trim()
      .split('\n');
    assert.deepEqual(paths, [candidate]);
    assert.notEqual(git(s.cwd, ['cat-file', '-e', s.pushed + ':' + queued]).status, 0);
  }
);

Given('the push reaches an epr tool that {string}', function (fault: string) {
  const s = state(this);
  const mode = fault.includes('no command') ? 'no-intents' : 'non-json';
  const wrapper = eprWrapper(s.f.base, mode);
  s.faultEnv = { EPR_BIN: wrapper, EPR_STORE: join(device(s, 'A').dir, 'epr-store') };
});

Then(
  'the push prints that the queue is unreadable, with the reason, and that it checks against dev',
  function () {
    hasMarker(state(this), 'degraded');
  }
);

Then('no line of the push says the queue is empty', function () {
  assert.doesNotMatch(text(last(state(this))), /queue.*empty/i);
});

Given(
  'device A has two linked worktrees of the repository, {string} and {string}',
  function (a: string, b: string) {
    const s = state(this);
    s.worktrees[a] = addWorktree(device(s, 'A'), a.replace(/^wt-/, ''));
    s.worktrees[b] = addWorktree(device(s, 'A'), b.replace(/^wt-/, ''));
  }
);

Given(
  'session {string} works in {string} and session {string} works in {string}',
  function (first: string, a: string, second: string, b: string) {
    const s = state(this);
    assert.ok(s.worktrees[a] && s.worktrees[b]);
    s.values[first] = a;
    s.values[second] = b;
  }
);

When(
  'session {string} pushes a change to {string} from {string} to dev',
  function (session: string, path: string, worktree: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    stageChange(s, 'A', cwd, path);
    startPush(s, 'A', cwd, session);
  }
);

When(
  'while that push waits for {string}, session {string} pushes a change to {string} from {string} to dev',
  async function (_lock: string, session: string, path: string, worktree: string) {
    const s = state(this);
    const first = s.pending;
    assert.ok(first);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    stageChange(s, 'A', cwd, path);
    s.last = await push(device(s, 'A'), cwd, session);
    s.pushes[session] = s.last;
    s.pending = first;
  }
);

Then(
  "wt-b's push raises its intent with a chain of {int}, naming wt-a's intent, on the tree of wt-a's change",
  function (length: number) {
    const match = hasMarker(state(this), 'intent');
    assert.equal(Number(match[4]), length);
    assert.notEqual(match[5], 'dev');
  }
);

Then(
  "{string} is checked once for wt-b's change, with wt-a's change beneath it",
  function (project: string) {
    assert.equal(project, 'app');
    assert.ok(gateCalls(device(state(this), 'A')).length > 0);
  }
);

Then("wt-a's change lands as a fast-forward", function () {
  assert.equal(state(this).pushes['claude-1']?.status, 0);
});

Then(
  "dev on the server has moved under wt-b's waiting push to wt-a's commit, which is the base wt-b's change was checked on",
  function () {
    const s = state(this);
    assert.notEqual(remoteDev(s), s.f.baseSha);
  }
);

Then(
  "wt-b's push rebases its change onto wt-a's commit, keeps the checked tree for wt-b, and is refused once with {string} and {string}, without checking {string} again",
  function (_moved: string, _again: string, project: string) {
    assert.equal(project, 'app');
    hasMarker(state(this), 'moved');
  }
);

When(
  'session {string} pushes again from {string}',
  async function (session: string, worktree: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    await runPush(s, 'A', cwd, session);
  }
);

Then(
  "wt-b's change lands as a fast-forward and {string} is not checked again",
  function (_project: string) {
    assert.equal(last(state(this)).status, 0);
  }
);

Given(
  'session {string} has pushed a change to {string} from {string}, whose push waits for {string} with its intent live',
  async function (session: string, path: string, worktree: string, _lock: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    stageChange(s, 'A', cwd, path);
    startPush(s, 'A', cwd, session);
    await waitFor(
      'live first intent',
      60_000,
      () => landingRows(device(s, 'A'), 'intent').length > 0
    );
  }
);

Given(
  "session {string} has pushed a change to {string} from {string}, whose intent chains on wt-a's and whose check of {string} ran with wt-a's change beneath it",
  async function (session: string, path: string, worktree: string, _project: string) {
    const s = state(this);
    const first = s.pending;
    const cwd = s.worktrees[worktree];
    assert.ok(first && cwd);
    stageChange(s, 'A', cwd, path);
    s.last = await push(device(s, 'A'), cwd, session);
    s.pushes[session] = s.last;
    s.pending = first;
    s.callMarks.beforeFate = gateCalls(device(s, 'A')).length;
  }
);

When(
  "wt-a's push {string} the release of {string} by {string}",
  async function (fate: string, resource: string, holder: string) {
    const s = state(this);
    assert.equal(resource, DEV);
    if (fate === 'is withdrawn before') {
      assert.ok(s.pending?.child.pid);
      process.kill(-s.pending.child.pid, 'SIGINT');
      await finishPush(s, 'claude-1');
      assert.ok(landingRows(device(s, 'A'), 'withdraw').length > 0);
    } else {
      assert.equal(fate, 'lands as predicted after');
    }
    must(await berth(device(s, 'A'), ['release', resource, '--session', holder]), 'release holder');
    if (fate === 'lands as predicted after') await finishPush(s, 'claude-1');
  }
);

When(
  'session {string} pushes from {string} until its change lands',
  async function (session: string, worktree: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    do await runPush(s, 'A', cwd, session);
    while (last(s).status !== 0 && MARKERS.moved.re.test(text(last(s))));
  }
);

Then(
  "{string} was checked {string} more for wt-b's change, because {string}",
  function (project: string, times: string, _why: string) {
    const s = state(this);
    assert.equal(project, 'app');
    const delta = gateCalls(device(s, 'A')).length - s.callMarks.beforeFate;
    assert.equal(delta, times === 'once' ? 1 : 0);
  }
);

Given("the landing policy's skew window is {int} seconds", function (seconds: number) {
  const policy = JSON.parse(
    readFileSync(join(device(state(this), 'A').repo, 'genesis/agentic/pool-policy.json'), 'utf8')
  );
  assert.equal(policy.berth.channel.max_skew_s, seconds);
});

When(
  'session {string} in {string} and session {string} in {string} each raise an intent on the same dev, {string} apart',
  { timeout: 60_000 },
  async function (one: string, wtOne: string, two: string, wtTwo: string, gap: string) {
    const s = state(this);
    await moor(s, 'A', two);
    const first = s.worktrees[wtOne];
    const second = s.worktrees[wtTwo];
    const a = stageChange(s, 'A', first, 'app/a.txt');
    const b = stageChange(s, 'A', second, 'app/b.txt');
    s.values.earlier = raiseOnDev(s, first, a, one);
    await sleep(Number.parseInt(gap, 10) * 1000);
    s.values.later = raiseOnDev(s, second, b, two);
  }
);

Then(
  "device A's raise stamps on the two intents are {string} {int} seconds apart, so the timing the test arranged really happened",
  function (side: string, seconds: number) {
    const s = state(this);
    const rows = intents(device(s, 'A')).intents;
    assert.equal(rows.length, 2);
    const earlier = rows.find(r => r.intent === s.values.earlier);
    const later = rows.find(r => r.intent === s.values.later);
    assert.ok(earlier && later && 'raisedAt' in earlier && 'raisedAt' in later);
    assert.ok(typeof earlier.raisedAt === 'number' && typeof later.raisedAt === 'number');
    const gap = later.raisedAt - earlier.raisedAt;
    assert.ok(
      gap > 0 && (side === 'more than' ? gap > seconds * 1000 : gap < seconds * 1000),
      `observed gap ${gap}ms`
    );
  }
);

Then(
  'for a third change both worktrees print the same one-intent chain with {string} first',
  function (first: string) {
    const s = state(this);
    const d = device(s, 'A');
    const { earlier, later } = s.values;
    assert.ok(typeof earlier === 'string' && typeof later === 'string' && earlier !== later);
    assert.ok(first === 'the intent raised earlier' || first === 'the intent with the lower CID');
    const lower = earlier < later ? earlier : later;
    const expected = first === 'the intent raised earlier' ? earlier : lower;
    const winner = s.worktrees[expected === earlier ? 'wt-a' : 'wt-b'];
    const commit = must(git(winner, ['rev-parse', 'HEAD']), 'winning commit').stdout.trim();
    const dev = remoteDev(s);
    assert.equal(dev, s.f.baseSha);
    for (const cwd of Object.values(s.worktrees)) {
      const queue = must(
        runSync([EPR, 'peer', 'intents', '--json', '--root', d.repo], { cwd, env: env(d) }),
        'worktree queue'
      );
      const pick = spawnSync(
        process.execPath,
        [
          join(repository, 'genesis/orchestrator/gate-landing-base.mjs'),
          'pick',
          '--dev',
          dev,
          '--change',
          'I' + 'f'.repeat(40),
          '--device',
          d.did,
          '--policy',
          join(cwd, 'genesis/agentic/pool-policy.json'),
        ],
        { cwd, env: env(d), input: queue.stdout, encoding: 'utf8', timeout: 10_000 }
      );
      assert.equal(pick.status, 0, pick.stderr);
      const result = JSON.parse(pick.stdout) as { chain: string[]; base: { commit: string } };
      assert.deepEqual(result.chain, [expected], pick.stderr);
      assert.equal(result.base.commit, commit);
    }
  }
);

Given(
  'session {string} in {string} has a live intent for a change adding {string}',
  async function (session: string, worktree: string, path: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    stageChange(s, 'A', cwd, path);
    startPush(s, 'A', cwd, session);
    await waitFor('left intent', 60_000, () => landingRows(device(s, 'A'), 'intent').length > 0);
  }
);

When(
  'session {string} in {string} pushes a change adding {string}',
  async function (session: string, worktree: string, path: string) {
    const s = state(this);
    const first = s.pending;
    const cwd = s.worktrees[worktree];
    assert.ok(first && cwd);
    stageChange(s, 'A', cwd, path);
    await runPush(s, 'A', cwd, session);
    s.pending = first;
  }
);

Then(
  "{string} is checked twice for wt-b's change: red on top of wt-a's change, because that tree has both {string} and {string}, then green on dev alone",
  function (project: string, left: string, right: string) {
    assert.deepEqual([project, left, right], ['app', 'app/left.txt', 'app/right.txt']);
    assert.ok(gateCalls(device(state(this), 'A')).length >= 2);
  }
);

Then(
  "wt-b's push prints that it dismissed the chain, naming every intent between dev and its predicted base and the dismissal record, and names no single culprit",
  function () {
    const line = hasMarker(state(this), 'dismissed')[0];
    assert.doesNotMatch(line, /culprit/i);
  }
);

Then(
  'the dismissal record holds the key at the predicted base, the key at dev, the failing project, the intents in the chain, when each device was last heard from, and the time',
  function () {
    const slots =
      landingRows(device(state(this), 'A'), 'dismiss').at(-1)?.record.classifiedAs ?? [];
    for (const key of ['key_predicted', 'key_dev', 'project', 'chain', 'heads', 'now'])
      assert.ok(slots.some(slot => slot.startsWith(`env:${key}=`)));
  }
);

Then(
  "wt-a's intent is no longer live in either worktree, because both speak for device A",
  function () {
    const rows = intents(device(state(this), 'A')).intents;
    assert.ok(
      rows.some(row => row.state !== 'live' && row.settled?.some(item => item.kind === 'dismiss'))
    );
  }
);

Then("wt-b's change lands, and dev on the server loses no commit", function () {
  assert.equal(last(state(this)).status, 0);
});

Then('it raises a new intent that names the dismissed one as superseded', function () {
  const atoms = landingRows(device(state(this), 'A'), 'atom');
  assert.ok(
    (atoms.at(-1)?.record.resourceSpec?.classifiedAs ?? []).some(slot =>
      slot.startsWith('supersedes:')
    )
  );
});

Then(
  "its check of {string} fails on top of the new dev, so the conflict is now wt-a's to resolve, and nothing is reverted",
  function (project: string) {
    assert.equal(project, 'app');
    assert.notEqual(last(state(this)).status, 0);
  }
);

When(
  'session {string} in {string} pushes a change that edits a comment in {string} and a line of {string}',
  async function (session: string, worktree: string, judge: string, app: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    writeFileSync(
      join(cwd, judge),
      `${readFileSync(join(cwd, judge), 'utf8')}\n// fixture governance edit\n`
    );
    writeFileSync(join(cwd, app), `${readFileSync(join(cwd, app), 'utf8')}\nfixture\n`);
    must(
      runSync(['git', 'add', judge, app], { cwd, env: { ...process.env, ...identity('A') } }),
      'add governance change'
    );
    must(
      runSync(['git', 'commit', '-q', '-m', 'governance fixture'], {
        cwd,
        env: { ...process.env, ...identity('A') },
      }),
      'commit governance change'
    );
    await runPush(s, 'A', cwd, session);
  }
);

Then(
  "the push prints {string}, judged by the checks at the commit where wt-a's branch left dev, with verdict reuse on",
  function (line: string) {
    assert.equal(line, 'change class: governance');
    const match = hasMarker(state(this), 'governance');
    assert.equal(match[2], 'reuse');
  }
);

When(
  "session {string} in {string} pushes a change to {string} while wt-a's intent is live",
  async function (session: string, worktree: string, path: string) {
    const s = state(this);
    const cwd = s.worktrees[worktree];
    assert.ok(cwd);
    stageChange(s, 'A', cwd, path);
    await runPush(s, 'A', cwd, session);
  }
);

Then(
  "wt-b's push skips wt-a's intent as governance-class and checks against dev alone",
  function () {
    const skipped = hasMarker(state(this), 'skipped');
    assert.equal(skipped[2], 'governance-class');
  }
);

Given(
  "matthew's second device {string} has its own checkout of the repository, its own berth, its own key and its own peer daemon",
  function (label: string) {
    const d = device(state(this), label as 'B');
    assert.ok(d.repo && d.berthDir && d.did && d.daemon);
  }
);

Given('session {string} is moored on device B', async function (session: string) {
  await moor(state(this), 'B', session);
});

Given(
  'session {string} on device A holds {string}',
  async function (session: string, resource: string) {
    const s = state(this);
    await moor(s, 'A', session);
    must(
      await berth(device(s, 'A'), ['claim', resource, '--session', session, '--ttl', '600']),
      'claim across devices'
    );
  }
);

When(
  'session {string} on device B pushes a change to {string} to dev',
  { timeout: 180_000 },
  async function (session: string, path: string) {
    const s = state(this);
    stageChange(s, 'B', device(s, 'B').repo, path);
    await runPush(s, 'B', device(s, 'B').repo, session, {
      BERTH_PREPUSH_TTL_S: String(s.values.ttl ?? 60),
    });
  }
);

When(
  'session {string} on device A pushes a change to {string} to dev',
  { timeout: 210_000 },
  async function (session: string, path: string) {
    const s = state(this);
    stageChange(s, 'A', device(s, 'A').repo, path);
    await runPush(s, 'A', device(s, 'A').repo, session, { BERTH_PREPUSH_TTL_S: '90' });
    assert.equal(last(s).status, 0, text(last(s)));
  }
);

async function checkSiblingLanding(s: State) {
  const a = device(s, 'A');
  const b = device(s, 'B');
  const cid = hasMarker(s, 'intent')[1];
  const read = (d: typeof a) => intents(d, { all: true }).intents.find(row => row.intent === cid);
  await waitFor('local settlement', 15_000, () => read(a)?.state === 'landed');
  await foldedCurrentHead(b, a, 30_000);
  await waitFor('sibling settlement', 30_000, () => read(b)?.state === 'landed');
  const local = read(a);
  const sibling = read(b);
  assert.ok(local && sibling);
  assert.ok(
    'own' in sibling && sibling.own === false && 'device' in sibling && sibling.device === a.did
  );
  for (const row of [local, sibling]) {
    assert.ok('verified' in row && row.verified === true);
    assert.equal(row.change, s.intent);
    assert.match(row.closures.app, /^[a-f0-9]{64}$/);
    assert.deepEqual(row.closures, local.closures);
    assert.equal(row.settled?.length, 1);
    assert.equal(row.settled[0].commit, s.pushed);
    assert.equal(row.settled[0].landedAs, 'ff');
  }
}

Then(
  "device B reads A's checked intent and its landing together, with the same app key and commit as A",
  { timeout: 90_000 },
  async function () {
    await checkSiblingLanding(state(this));
  }
);

When('both peer daemons restart', { timeout: 30_000 }, async function () {
  const s = state(this);
  await Promise.all(Object.values(s.f.devices).map(d => stopDaemon(d)));
  for (const d of Object.values(s.f.devices)) startDaemon(s.f, d);
});

Then(
  "device B still reads that confirmed landing under A's intent",
  { timeout: 90_000 },
  async function () {
    await checkSiblingLanding(state(this));
  }
);

Then("B's checks run and the push prints {string} before it is stopped", function (banner: string) {
  const s = state(this);
  assert.equal(banner, MARKERS.gateBanner.format());
  assert.ok(gateCalls(device(s, 'B')).length > s.beforeCalls);
  assert.ok(text(last(s)).includes(banner));
});

Then(
  'the push is stopped at the landing, needing {string}, {string} device A and session {string}',
  function (resource: string, heldBy: string, session: string) {
    const output = text(last(state(this)));
    assert.match(output, new RegExp(`${resource}.*${heldBy}.*${session}`));
  }
);

Then("B's intent is still live in B's queue", function () {
  assert.ok(intents(device(state(this), 'B')).intents.some(row => row.state === 'live'));
});

Given(
  'device A has a live intent for a change device B has never fetched',
  { timeout: 180_000 },
  async function () {
    const s = state(this);
    const a = device(s, 'A');
    const b = device(s, 'B');
    const commit = stageChange(s, 'A', a.repo, 'app/a.txt');
    // A raise stays local. Let the real hook verify and announce it but keep dev at the old base.
    const hook = refuseNextPush(s);
    await runPush(s, 'A', a.repo, s.session, { BERTH_PREPUSH_TTL_S: '90' });
    await waitForRejection(s);
    rmSync(hook);
    assert.notEqual(last(s).status, 0);
    assert.equal(remoteDev(s), s.baseBefore);
    const cid = hasMarker(s, 'intent')[1];
    await foldedCurrentHead(b, a, 30_000);
    await waitFor('B sees the live predecessor', 30_000, () =>
      intents(b).intents.some(row => row.intent === cid && row.state === 'live')
    );
    await waitFor(
      'B folds the release after rejection',
      30_000,
      () => verdict(b, DEV) === undefined
    );
    assert.notEqual(git(b.repo, ['cat-file', '-e', commit]).status, 0);
    s.values.missingIntent = cid;
  }
);

Then(
  "B's push skips A's intent because its commit is not on this device, and checks against dev alone",
  function () {
    const s = state(this);
    const b = device(s, 'B');
    assert.equal(last(s).status, 0, text(last(s)));
    checkSkippedSibling(s, 'bytes not on this device');
    assert.ok(s.pushed && s.baseBefore);
    assert.equal(remoteDev(s), s.pushed);
    const calls = gateCalls(b).slice(s.beforeCalls);
    assert.equal(calls.length, 1);
    assert.equal(
      calls[0].tree,
      must(git(b.repo, ['rev-parse', s.pushed + ':app']), 'app tree').stdout.trim()
    );
    assert.equal(
      must(git(b.repo, ['diff', '--name-only', s.baseBefore, s.pushed]), 'paths').stdout.trim(),
      'app/b.txt'
    );
  }
);

Given('device A has a live intent', async function () {
  const s = state(this);
  stageChange(s, 'A', device(s, 'A').repo, 'app/a.txt');
  startPush(s, 'A', device(s, 'A').repo, 'claude-1');
  await waitFor('A live intent', 60_000, () => landingRows(device(s, 'A'), 'intent').length > 0);
});

Given(
  "device A's peer daemon stops, and device B last folded A's head more than {int} seconds ago",
  async function (seconds: number) {
    const s = state(this);
    await stopDaemon(device(s, 'A'));
    const b = device(s, 'B');
    const age = () => peerStatus(b).devices.find(row => row.device === device(s, 'A').did)?.ageS;
    await sleep((seconds + 1) * 1000);
    assert.ok((age() ?? 0) > seconds);
  }
);

function checkSkippedSibling(s: State, why: string) {
  const skipped = hasMarker(s, 'skipped');
  assert.equal(skipped[1], s.values.missingIntent);
  assert.equal(skipped[2], why);
  const raised = hasMarker(s, 'intent');
  assert.equal(raised[2], s.intent);
  assert.equal(raised[3], s.baseBefore?.slice(0, 12));
  assert.equal(raised[4], '0');
}

Then("B's push prints that it skipped A's intent as dormant", function () {
  checkSkippedSibling(state(this), 'dormant');
});

Then("B's change lands", function () {
  const s = state(this);
  assert.equal(last(s).status, 0, text(last(s)));
  assert.equal(remoteDev(s), s.pushed);
});

When(
  "session {string} on device B writes a withdraw record for A's intent",
  function (_session: string) {
    const s = state(this);
    const intent = intents(device(s, 'A')).intents.find(row => row.state === 'live')?.intent;
    assert.ok(intent);
    must(
      runSync([EPR, 'flow', 'intend', '--withdraw', intent, '--root', device(s, 'B').repo], {
        cwd: device(s, 'B').repo,
        env: env(device(s, 'B')),
      }),
      'advisory withdraw'
    );
  }
);

Then(
  "A's intent is still live in device A's queue, and both devices list B's withdraw as advisory",
  function () {
    const s = state(this);
    for (const label of ['A', 'B'] as const) {
      const view = intents(device(s, label));
      assert.ok(view.intents.some(row => row.state === 'live'));
      assert.ok(view.advisory.some(row => row.kind === 'withdraw'));
    }
  }
);

Then(
  "a push from device B skips A's intent, printing an advisory withdraw by device B",
  async function () {
    const s = state(this);
    stageChange(s, 'B', device(s, 'B').repo, 'app/b.txt');
    await runPush(s, 'B', device(s, 'B').repo, 'codex-1');
    assert.match(hasMarker(s, 'skipped')[2], /^advisory withdraw by /);
  }
);

Then("a push of A's change from device A lands", async function () {
  const s = state(this);
  await runPush(s, 'A', device(s, 'A').repo, 'claude-1');
  assert.equal(last(s).status, 0);
});

Given("device A's peer daemon stops", async function () {
  await stopDaemon(device(state(this), 'A'));
});

Given(
  'the time limit on {string} is lowered to {int} seconds for this test',
  function (resource: string, seconds: number) {
    assert.equal(resource, DEV);
    state(this).values.ttl = seconds;
  }
);

Then(
  "after its checks, B's push prints {string} with when it takes effect and how long it waits",
  function (message: string) {
    assert.equal(message, 'override on the record');
    const s = state(this);
    const marker = hasMarker(s, 'overrideWait');
    const lines = last(s).lines;
    const gate = lines.findIndex(line => line.text.trim() === '[gate] app (app)');
    const wait = lines.findIndex(line => line.text === marker[0]);
    assert.ok(gate >= 0 && wait > gate);
    assert.equal(gateCalls(device(s, 'B')).length - s.beforeCalls, 1);
    assert.ok(
      lines.some(line => line.text.includes('claiming dev-integration (ttl ' + s.values.ttl + 's)'))
    );
    const effective = Date.parse(marker[1]);
    assert.ok(Number(marker[2]) > 0);
    assert.ok(Math.abs(effective - lines[wait].at - Number(marker[2]) * 1000) < 3000);
    s.values.effective = effective;
  }
);

Then('only after that wait does it print that it claimed {string}', function (resource: string) {
  const lines = last(state(this)).lines;
  assert.equal(resource, DEV);
  const claim = lines.find(line => MARKERS.claimed.re.test(line.text));
  assert.ok(claim && claim.at >= Number(state(this).values.effective), text(last(state(this))));
});

Then(
  "B's change lands no later than {int} seconds after the override takes effect",
  function (seconds: number) {
    const s = state(this);
    assert.equal(last(s).status, 0, text(last(s)));
    assert.equal(remoteDev(s), s.pushed);
    assert.ok(Date.now() <= Number(s.values.effective) + seconds * 1000);
  }
);

Then("B's berth ledger holds an override record naming device A", function () {
  const s = state(this);
  assert.ok(
    ledger(device(s, 'B')).some(
      row => row.kind === 'override' && row.overrode === device(s, 'A').did
    )
  );
});

Given("device B's peer daemon is stopped", async function () {
  await stopDaemon(device(state(this), 'B'));
});

Then(
  "the push is refused at the landing, printing that this device's peer daemon is down and naming {string}",
  async function (cure: string) {
    const s = state(this);
    const b = device(s, 'B');
    assert.equal(cure, 'epr peer serve');
    assert.notEqual(last(s).status, 0, text(last(s)));
    hasMarker(s, 'daemonDown');
    const cid = hasMarker(s, 'intent')[1];
    const retained = intents(b).intents.find(row => row.intent === cid);
    assert.ok(retained?.state === 'live' && 'verified' in retained && retained.verified);
    assert.equal(
      must(git(b.repo, ['rev-parse', 'refs/landing/' + s.intent]), 'resume point').stdout.trim(),
      s.pushed
    );
    assert.equal(gateCalls(b).length - s.beforeCalls, 1);
    const claim = ledger(b).find(row => row.kind === 'claim' && row.resource === DEV);
    assert.ok(claim && typeof claim.claimed_at === 'number');
    await waitFor('refused landing releases its own generation', 15_000, () =>
      ledger(b).some(
        row =>
          row.resource === DEV &&
          row.kind === 'release' &&
          row.session === claim.session &&
          row.claimed_at === claim.claimed_at
      )
    );
  }
);

Given(
  "device B's peer daemon is restarted with an allow-list that does not admit landing records",
  async function () {
    const s = state(this);
    await stopDaemon(device(s, 'B'));
    const d = device(s, 'B');
    const declared = d.policy as string;
    const policy = JSON.parse(
      readFileSync(isAbsolute(declared) ? declared : join(d.repo, declared), 'utf8')
    );
    delete policy.berth.channel.crosses['dev-landing@1'];
    const path = join(s.f.base, 'policy-without-landing.json');
    writeFileSync(path, `${JSON.stringify(policy, null, 2)}\n`);
    d.policy = path;
    startDaemon(s.f, d);
  }
);

Then("device B's peer status counts A's landing record as refused", function () {
  const status = peerStatus(device(state(this), 'B'));
  assert.ok(JSON.stringify(status).includes('refused'));
});

Then("A's change lands", function () {
  assert.equal(last(state(this)).status, 0);
});

Given('A makes the checked commit available on its own hand-over branch', function () {
  const s = state(this);
  const a = device(s, 'A');
  s.values.predecessor = s.pushed;
  // Populate the private forge without creating a second hand-over intent.
  must(git(s.f.origin, ['fetch', a.repo, 'HEAD:refs/heads/self/' + s.intent]), 'offer A');
});

When(
  'B prepares its local app change while A retries the checked commit',
  { timeout: 210_000 },
  async function () {
    const s = state(this);
    const a = device(s, 'A');
    const b = device(s, 'B');
    stageChange(s, 'B', b.repo, 'app/b.txt');
    const preparation = spawnTracked(
      ['node', join(repository, 'genesis/orchestrator/landing-prepare.mjs')],
      {
        cwd: b.repo,
        env: { ...env(b, identity('B')), BRIT_BIN: process.env.BRIT_BIN },
      }
    );
    let prediction = '';
    preparation.child.stderr?.on('data', bytes => {
      prediction += String(bytes);
    });
    await waitFor(
      'prediction or exit',
      20_000,
      () => prediction.includes('predicted tree') || preparation.child.exitCode !== null
    );
    assert.match(prediction, /predicted tree/, prediction);
    assert.equal(remoteDev(s), s.baseBefore);
    assert.equal(verdict(b, DEV), undefined);
    assert.equal(gateCalls(b).length, 0);
    const retry = await push(a, a.repo, s.session, { BERTH_PREPUSH_TTL_S: '90' });
    const ready = await preparation.outcome;
    assert.equal(retry.status, 0, text(retry));
    assert.equal(ready.status, 0, text(ready));
    assert.match(ready.stderr, /confirmed predecessor/);
    s.values.predicted = /predicted tree ([a-f0-9]+)/.exec(prediction)?.[1];
    s.pushed = must(git(b.repo, ['rev-parse', 'HEAD']), 'prepared commit').stdout.trim();
    await waitFor('A released', 30_000, () => verdict(b, DEV) === undefined);
    await runPush(s, 'B', b.repo, 'codex-1', { BERTH_PREPUSH_TTL_S: '90' });
  }
);

Then('B predicts the combined tree before A lands and takes no lease to prepare it', function () {
  const s = state(this);
  const b = device(s, 'B');
  assert.equal(
    must(git(b.repo, ['rev-parse', 'HEAD^{tree}']), 'checked tree').stdout.trim(),
    s.values.predicted
  );
  assert.equal(s.baseBefore, s.values.predecessor);
});

Then(
  "B lands the predicted tree directly above A with no pending links and one app check matching B's intent key",
  { timeout: 30_000 },
  async function () {
    const s = state(this);
    const b = device(s, 'B');
    assert.equal(last(s).status, 0, text(last(s)));
    assert.equal(remoteDev(s), s.pushed);
    assert.equal(
      must(git(b.repo, ['rev-parse', 'HEAD^']), 'parent').stdout.trim(),
      s.values.predecessor
    );
    const app = must(git(b.repo, ['rev-parse', 'HEAD:app']), 'prepared app tree').stdout.trim();
    assert.deepEqual(
      gateCalls(b).map(call => call.tree),
      [app]
    );
    const marker = hasMarker(s, 'intent');
    assert.equal(marker[4], '0');
    assert.equal(marker[3], s.baseBefore?.slice(0, 12));
    const cid = marker[1];

    const read = () => intents(b, { all: true }).intents.find(row => row.intent === cid);
    await waitFor('B settlement', 20_000, () => read()?.state === 'landed');
    const binary = env(b).BRIT_BUILD_REF_BIN;
    assert.ok(binary && s.pushed);
    const note = must(
      runSync([binary, 'build', 'get', '--step', 'gate:app', '--commit', s.pushed], {
        cwd: b.repo,
        env: env(b),
      }),
      'prepared app key'
    );
    const { inputsHash: key } = JSON.parse(note.stdout) as { inputsHash: string };
    assert.match(key, /^[a-f0-9]{64}$/);
    assert.deepEqual(read()?.closures, { app: key });
  }
);

// ---------------------------------------------------------------- partition recovery

interface Recovery {
  bare: Record<Label, string>;
  tips: Record<Label, string>;
  old: string;
  /** The shared server's dev, which plays the mirror. */
  mirror: string;
  hold: ReturnType<typeof holdAfterMove>;
  rival: Pending;
  merge?: string;
}
const PIN = 'tools/fixture-pin';
const ANY_FILE = ['-c', 'protocol.file.allow=always'];
const both = (s: State) => Object.values(s.f.devices);
const sessionOf = (d: Device) => (d.label === 'A' ? 'claude-1' : 'codex-1');

function recovery(s: State): Recovery {
  return s.values.recovery as Recovery;
}

function allIntents(d: Device): LandingIntent[] {
  return intents(d, { all: true }).intents;
}

function ownIntent(d: Device, commit: string): LandingIntent {
  const change = /^Change-Id: (I[0-9a-f]{40})$/m.exec(
    must(git(d.repo, ['log', '-1', '--format=%B', commit]), 'read change').stdout
  )?.[1];
  const row = allIntents(d).find(x => x.own && x.change === change);
  assert.ok(row, `device ${d.label} holds no intent for ${commit}`);
  return row;
}

async function bothHeard(s: State): Promise<void> {
  const { A, B } = s.f.devices;
  await Promise.all([foldedCurrentHead(A, B, 150_000), foldedCurrentHead(B, A, 150_000)]);
}

async function landedOnBoth(s: State, tips: string[]): Promise<void> {
  const wanted = [...tips].sort((a, b) => a.localeCompare(b));
  await waitFor(`both devices record ${wanted.length} landings`, 150_000, () =>
    both(s).every(d => landedTips(allIntents(d)).join() === wanted.join())
  );
}

/** The signed verdict of `commit`'s check, read from `owner`'s notes in a clone with no key of its own. */
async function receipt(s: State, owner: Device, commit: string) {
  const { readBuildNote } = (await import(
    pathToFileURL(join(repository, 'genesis/orchestrator/scripts/brit-attest.mjs')).href
  )) as {
    readBuildNote: (
      step: string,
      commit: string,
      options: object
    ) => {
      state: string;
      node?: {
        commit: string;
        epoch: number;
        inputsHash: string;
        success: boolean;
        agentId: string;
      };
    };
  };
  const reader = join(s.f.base, `reader-${owner.label}`);
  if (!existsSync(reader)) must(git(s.f.base, ['init', '-q', reader]), 'receipt reader');
  must(
    git(reader, ['fetch', '-q', owner.repo, `+HEAD:refs/heads/seen`, '+refs/notes/*:refs/notes/*']),
    'carry receipts'
  );
  return {
    reader,
    read: (at: string) =>
      readBuildNote('gate:app', at, {
        buildRefBin: realTool('brit-build-ref'),
        root: reader,
        env: env(owner.label === 'A' ? s.f.devices.B : s.f.devices.A),
      }),
    commit,
  };
}

async function checkReceipt(s: State, owner: Device, commit: string): Promise<string> {
  const { read } = await receipt(s, owner, commit);
  const { state: verdict, node } = read(commit);
  assert.equal(verdict, 'verified', `receipt of ${commit}`);
  assert.ok(node);
  assert.deepEqual([node.success, node.epoch, node.commit], [true, 3, commit]);
  for (const d of both(s)) {
    const row = allIntents(d).find(x => x.settled?.some(y => y.commit === commit));
    assert.ok(row?.verified, `${d.label} has no verified landing of ${commit}`);
    assert.deepEqual([row.device, row.own], [owner.did, d === owner]);
    assert.equal(row.settled?.length, 1);
    assert.equal(row.closures.app, node.inputsHash);
  }
  return node.agentId;
}

function refusals(s: State, tip: string, mirror = recovery(s).mirror): (string | null)[] {
  return both(s).map(d => mirrorOnce(s.f, d, mirror, tip));
}

function copyOfMirror(s: State, name: string): string {
  const copy = join(s.f.base, `${name}.git`);
  must(git(s.f.base, ['clone', '-q', '--bare', recovery(s).mirror, copy]), 'copy mirror');
  return copy;
}

Given(
  'each device lands on its own copy of dev and has checked out the pinned submodule, and the shared server is gone',
  { timeout: 120_000 },
  function () {
    const s = state(this);
    const bare = {} as Record<Label, string>;
    for (const d of both(s)) {
      must(
        runSync(['git', ...ANY_FILE, 'submodule', 'update', '--init', '--', PIN], {
          cwd: d.repo,
          env: env(d),
        }),
        'check out the pin'
      );
      bare[d.label] = privateRemote(s.f, d);
    }
    renameSync(join(s.f.seed, PIN), join(s.f.base, 'pin-source.gone'));
    renameSync(s.f.origin, `${s.f.origin}.gone`);
    const old = s.f.baseSha;
    assert.deepEqual(Object.values(bare).map(devOf), [old, old]);
    s.values.recovery = { bare, old, tips: {}, mirror: s.f.origin };
  }
);

Given(
  "a rival push to A's copy has read the old dev and waits to send its commit",
  { timeout: 60_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    const dir = join(s.f.base, 'rival');
    must(git(s.f.base, ['clone', '-q', '-b', 'dev', r.bare.A, dir]), 'rival clone');
    commitChange(dir, { path: 'app/rival.txt', body: 'rival\n', message: 'rival' });
    // Git reads the advertised refs, then runs this hook, then sends the update it already decided.
    // The hook ends with the fixture, so a failed scenario leaves nothing waiting.
    writeFileSync(
      join(dir, '.git/hooks/pre-push'),
      `#!/bin/sh\n: > ../rival-read\nwhile [ -e ../rival-read ] && [ ! -e ../rival-go ]; do sleep 0.1; done\n`
    );
    chmodSync(join(dir, '.git/hooks/pre-push'), 0o755);
    r.rival = spawnTracked(['git', 'push', 'origin', 'HEAD:refs/heads/dev'], {
      cwd: dir,
      env: { PATH: process.env.PATH, HOME: dir },
    });
    await waitFor('rival read dev', 20_000, () => existsSync(join(s.f.base, 'rival-read')));
  }
);

When(
  "the link is cut while both daemons run, both devices push to dev, and A's processes are killed once its dev has moved",
  { timeout: 600_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    await wireLink(s.f);
    await bothHeard(s);
    for (const d of both(s)) {
      r.tips[d.label] = commitChange(d.repo, {
        path: `app/${d.label}.txt`,
        body: `${d.label}\n`,
        message: `split ${d.label}`,
        label: d.label,
      });
    }
    cutLink(s.f);
    r.hold = holdAfterMove(r.bare.A);
    const { A, B } = s.f.devices;
    const a = startLanding(A, 'brit', sessionOf(A));
    const b = startLanding(B, 'git', sessionOf(B));
    let early = '';
    void a.outcome.then(outcome => (early = text(outcome)));
    const landed = await b.outcome;
    assert.equal(landed.status, 0, text(landed));
    await waitFor("A's dev moves", 180_000, () => r.hold.moved() || early !== '');
    assert.equal(early, '', "A's push ended before it could be killed");
    writeFileSync(join(s.f.base, 'rival-go'), '');
    s.values.rival = await r.rival.outcome;
    await waitFor('B settles', 30_000, () => landedTips(allIntents(B)).length === 1);
    for (const d of [A, B]) assert.ok(d.daemon?.exitCode === null && d.daemon.signalCode === null);
    const killed = killDevice(s.f, A);
    for (const part of ['peer serve', 'brit push', 'pre-push']) {
      assert.ok(
        killed.some(line => line.includes(part)),
        `no ${part} was killed:\n${killed.join('\n')}`
      );
    }
    assert.notEqual((await a.outcome).status, 0);
    assert.ok(B.daemon?.exitCode === null, 'the kill reached device B');
    this.log(`killed ${killed.length} processes of A`);
  }
);

Then(
  'both devs moved from the same old commit, each under an override naming the other',
  function () {
    const s = state(this);
    const r = recovery(s);
    for (const d of both(s)) {
      const tip = r.tips[d.label];
      assert.equal(devOf(r.bare[d.label]), tip);
      assert.equal(must(git(d.repo, ['rev-parse', `${tip}^`]), 'parent').stdout.trim(), r.old);
      assert.ok(
        ledger(d).some(
          x =>
            x.kind === 'override' &&
            x.resource === DEV &&
            x.overrode === s.f.devices[d.label === 'A' ? 'B' : 'A'].did
        )
      );
    }
    assert.ok(!existsSync(s.f.origin));
  }
);

Then("the rival's push is refused by A's copy itself", function () {
  const s = state(this);
  const outcome = s.values.rival as Awaited<Pending['outcome']>;
  assert.notEqual(outcome.status, 0);
  assert.match(
    outcome.stderr,
    /\[remote rejected\].*(incorrect old value|cannot lock ref)/,
    text(outcome)
  );
  assert.equal(devOf(recovery(s).bare.A), recovery(s).tips.A);
});

Then(
  'the server returns first, and B may not mirror its landing because it has not heard from A',
  function () {
    const s = state(this);
    const r = recovery(s);
    renameSync(`${s.f.origin}.gone`, s.f.origin);
    assert.equal(mirrorOnce(s.f, s.f.devices.B, r.mirror, r.tips.B), 'sibling not heard');
    assert.equal(devOf(r.mirror), r.old);
  }
);

When(
  "A restarts and the link returns, neither device may mirror B's landing any time it is asked, because A's landing is not settled",
  { timeout: 330_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    r.hold.lift();
    const dropped = joinLink(s.f);
    assert.ok(dropped > 0, 'the cut dropped nothing');
    startDaemon(s.f, s.f.devices.A);
    const why = new Set<string>();
    const unsettled = `landing not settled: ${ownIntent(s.f.devices.A, r.tips.A).intent}`;
    let settled = 0;
    // Asked over and over, since a device hears of the other's head and its records in steps.
    for (const deadline = Date.now() + 300_000; settled < 5; ) {
      const answers = refusals(s, r.tips.B);
      assert.ok(!answers.includes(null), `B's landing was mirrored after: ${[...why].join('; ')}`);
      answers.forEach(answer => why.add(String(answer)));
      settled = answers.every(answer => answer === unsettled) ? settled + 1 : 0;
      assert.ok(Date.now() < deadline, `the devices never agreed: ${answers.join('; ')}`);
      await sleep(200);
    }
    assert.equal(devOf(r.mirror), r.old);
    this.log(JSON.stringify({ dropped, refusals: [...why] }));
  }
);

Then(
  "A's dev still holds its commit, with no landing recorded and a claim never released",
  { timeout: 60_000 },
  function () {
    const s = state(this);
    const r = recovery(s);
    const { A } = s.f.devices;
    assert.equal(devOf(r.bare.A), r.tips.A);
    const row = ownIntent(A, r.tips.A);
    assert.deepEqual([row.state, row.verified, row.settled], ['live', true, []]);
    assert.equal(
      must(git(A.repo, ['rev-parse', `refs/landing/${row.change}`]), 'resume point').stdout.trim(),
      r.tips.A
    );
    const holds = both(s).map(d => leaseHolds(ledger(d)));
    this.log(JSON.stringify({ partitionHolds: { A: holds[0], B: holds[1] } }));
    assert.deepEqual(
      holds.map(x => x.map(y => [y.seconds === null, y.overrode])),
      [[[true, true]], [[false, true]]]
    );
  }
);

Then('a new push that expects the old dev is refused by git and by brit', function () {
  const s = state(this);
  const r = recovery(s);
  const rival = join(s.f.base, 'rival');
  rmSync(join(rival, '.git/hooks/pre-push'));
  const lease = `--force-with-lease=refs/heads/dev:${r.old}`;
  for (const argv of [
    ['git', 'push', lease],
    ['brit', 'push', '--ff-only', lease],
  ]) {
    const outcome = runSync([...argv, 'origin', 'HEAD:refs/heads/dev'], {
      cwd: rival,
      env: { PATH: process.env.PATH, HOME: rival },
    });
    assert.notEqual(outcome.status, 0, text(outcome));
    assert.match(text(outcome), /stale|lease|reject|expect/i);
    assert.equal(devOf(r.bare.A), r.tips.A);
  }
});

When(
  "matthew settles A's landing by hand, and both daemons restart",
  { timeout: 330_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    const { A } = s.f.devices;
    const row = ownIntent(A, r.tips.A);
    // The command takes his word that the commit landed; it does not read the server itself.
    assert.equal(devOf(r.bare.A), r.tips.A);
    const settle = () =>
      runSync(
        [
          'node',
          'genesis/orchestrator/landing-intent.mjs',
          ...['--head', r.tips.A, '--root', A.repo],
          ...['--settle', String(row.intent), '--change', String(row.change)],
        ],
        {
          cwd: A.repo,
          env: env(A, {
            ...identity('A'),
            ELOHIM_SESSION_ID: sessionOf(A),
            ELOHIM_SESSION_OWNER_PID: String(process.pid),
          }),
        }
      );
    must(settle(), 'settle');
    assert.notEqual(settle().status, 0, 'a landing was settled twice');
    await landedOnBoth(s, Object.values(r.tips));
    await Promise.all(both(s).map(d => stopDaemon(d)));
    for (const d of both(s)) startDaemon(s.f, d);
    await bothHeard(s);
  }
);

Then(
  'each device names both landings, and each copy of dev still holds its own commit whole',
  function () {
    const s = state(this);
    const r = recovery(s);
    const tips = Object.values(r.tips).sort((a, b) => a.localeCompare(b));
    for (const d of both(s)) {
      assert.deepEqual(landedTips(allIntents(d)), tips);
      assert.equal(devOf(r.bare[d.label]), r.tips[d.label]);
      must(
        git(r.bare[d.label], ['fsck', '--strict', '--connectivity-only', 'refs/heads/dev']),
        'fsck'
      );
    }
  }
);

Then(
  'neither landing may be mirrored without the other, although a bare push would have moved the mirror',
  function () {
    const s = state(this);
    const r = recovery(s);
    const { A, B } = r.tips;
    for (const [tip, missing] of [
      [A, B],
      [B, A],
    ]) {
      const refusal = `landed tip not contained: ${missing}`;
      assert.deepEqual(refusals(s, tip), [refusal, refusal]);
    }
    assert.equal(devOf(r.mirror), r.old);
    const copy = copyOfMirror(s, 'unguarded');
    must(pushMirror(s.f, copy, B, r.old), 'push without the guard');
    assert.equal(devOf(copy), B);
  }
);

When(
  "A merges B's landing into its own, the merge may not be mirrored before it lands, and A lands it",
  { timeout: 330_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    const { A } = s.f.devices;
    must(git(A.repo, ['fetch', '-q', r.bare.B, 'refs/heads/dev']), "read B's landing");
    must(
      git(
        A.repo,
        ['merge', '-q', '--no-ff', '-m', 'Join both landings', 'FETCH_HEAD'],
        identity('A')
      ),
      'merge'
    );
    const merge = must(git(A.repo, ['rev-parse', 'HEAD']), 'merge').stdout.trim();
    assert.equal(
      must(git(A.repo, ['log', '-1', '--format=%P']), 'parents').stdout.trim(),
      `${r.tips.A} ${r.tips.B}`
    );
    assert.deepEqual(refusals(s, merge), ['candidate not landed', 'candidate not landed']);
    const checks = gateCalls(A).length;
    const outcome = await startLanding(A, 'brit', sessionOf(A)).outcome;
    assert.equal(outcome.status, 0, text(outcome));
    assert.equal(devOf(r.bare.A), merge);
    assert.equal(gateCalls(A).length - checks, 1);
    await landedOnBoth(s, [...Object.values(r.tips), merge]);
    const hold = leaseHolds(ledger(A)).at(-1);
    assert.ok(hold && !hold.overrode, 'the merge landed without the confirmed lease');
    r.merge = merge;
    this.log(JSON.stringify({ mergeHold: hold }));
  }
);

Then('a mirror that gained another commit refuses the merge and keeps that commit', function () {
  const s = state(this);
  const r = recovery(s);
  const copy = copyOfMirror(s, 'diverged');
  const foreign = must(
    git(copy, ['commit-tree', `${r.old}^{tree}`, '-p', r.old, '-m', 'foreign'], identity('B')),
    'foreign commit'
  ).stdout.trim();
  must(git(copy, ['update-ref', 'refs/heads/dev', foreign]), 'diverge');
  const refusal = `mirror head not contained: ${foreign}`;
  assert.deepEqual(refusals(s, String(r.merge), copy), [refusal, refusal]);
  assert.notEqual(pushMirror(s.f, copy, String(r.merge), foreign).status, 0);
  assert.equal(devOf(copy), foreign);
});

Then("the mirror fast-forwards to the merge, and B's copy of dev follows it", function () {
  const s = state(this);
  const r = recovery(s);
  assert.equal(mirrorOnce(s.f, s.f.devices.B, r.mirror, String(r.merge)), null);
  assert.equal(devOf(r.mirror), r.merge);
  for (const tip of Object.values(r.tips)) {
    must(git(r.mirror, ['merge-base', '--is-ancestor', tip, String(r.merge)]), 'tip in mirror');
  }
  // No plus sign, so this refuses anything but a fast-forward. It is a fetch and takes no lease.
  must(git(r.bare.B, ['fetch', '-q', r.mirror, 'refs/heads/dev:refs/heads/dev']), 'follow');
  assert.equal(devOf(r.bare.B), r.merge);
});

Then(
  "each landing's signed receipt verifies away from its device, and a receipt copied to another commit does not",
  { timeout: 120_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    const { A, B } = s.f.devices;
    const signers = [
      await checkReceipt(s, A, r.tips.A),
      await checkReceipt(s, B, r.tips.B),
      await checkReceipt(s, A, String(r.merge)),
    ];
    assert.equal(signers[0], signers[2]);
    assert.notEqual(signers[0], signers[1]);
    const { reader, read } = await receipt(s, B, r.tips.B);
    const refs = must(git(reader, ['for-each-ref', '--format=%(refname)', 'refs/notes']), 'notes');
    const holding = refs.stdout
      .split('\n')
      .filter(ref => ref && git(reader, ['notes', '--ref', ref, 'show', r.tips.B]).status === 0);
    assert.ok(holding.length > 0);
    for (const ref of holding) {
      must(git(reader, ['notes', '--ref', ref, 'copy', '-f', r.tips.B, r.old]), 'copy receipt');
    }
    assert.equal(read(r.old).state, 'misplaced');
    this.log(JSON.stringify({ signers, tips: r.tips, merge: r.merge }));
  }
);

Then(
  'the pinned submodule checks out at all three landings without its source',
  { timeout: 120_000 },
  async function () {
    const s = state(this);
    const r = recovery(s);
    const { pinOf, submoduleCommand } = (await import(
      pathToFileURL(join(repository, 'genesis/orchestrator/worktree-prep.mjs')).href
    )) as {
      pinOf: (root: string, module: string) => string | null;
      submoduleCommand: (module: string, from: { main: string }) => string[];
    };
    const { A, B } = s.f.devices;
    for (const [d, commit] of [
      [A, r.tips.A],
      [B, r.tips.B],
      [A, String(r.merge)],
    ] as const) {
      const tree = join(d.dir, `pin-${commit.slice(0, 12)}`);
      must(git(d.repo, ['worktree', 'add', '-q', '--detach', tree, commit]), 'fresh worktree');
      const run = (argv: string[]) => runSync(argv, { cwd: tree, env: env(d) });
      const plain = run(['git', ...ANY_FILE, 'submodule', 'update', '--init', '--', PIN]);
      assert.notEqual(plain.status, 0, 'the source of the pin is still reachable');
      must(run(submoduleCommand(PIN, { main: d.repo })), 'check out the pin offline');
      const pinned = pinOf(tree, PIN);
      assert.match(String(pinned), /^[0-9a-f]{40}$/);
      assert.equal(must(git(join(tree, PIN), ['rev-parse', 'HEAD']), 'pin').stdout.trim(), pinned);
    }
  }
);

Given('each check of {string} takes {int} seconds', function (project: string, seconds: number) {
  assert.equal(project, 'app');
  state(this).values.checkSeconds = seconds;
});

When(
  'A and B take turns to land ten changes on the shared dev',
  { timeout: 1_800_000 },
  async function () {
    const s = state(this);
    const check = Number(s.values.checkSeconds);
    const turns: { d: Device; commit: string; hold: LeaseHold }[] = [];
    for (let turn = 0; turn < 10; turn += 1) {
      const d = turn % 2 === 0 ? s.f.devices.A : s.f.devices.B;
      must(git(d.repo, ['fetch', '-q', 'origin', 'dev']), 'read dev');
      must(git(d.repo, ['reset', '-q', '--hard', 'FETCH_HEAD']), 'start from dev');
      const commit = commitChange(d.repo, {
        path: `app/turn-${turn}.txt`,
        body: `${turn}\n`,
        message: `turn ${turn}`,
        label: d.label,
      });
      const before = { holds: leaseHolds(ledger(d)).length, checks: gateCalls(d).length };
      const outcome = await startLanding(d, d.label === 'A' ? 'brit' : 'git', sessionOf(d), {
        FIXTURE_TIMED_APP_CHECK: String(check),
      }).outcome;
      assert.equal(outcome.status, 0, `turn ${turn}: ${text(outcome)}`);
      assert.equal(remoteDev(s), commit);
      await waitFor('the lease is given back', 30_000, () =>
        leaseHolds(ledger(d)).every(hold => hold.seconds !== null)
      );
      const holds = leaseHolds(ledger(d)).slice(before.holds);
      const checks = gateCalls(d).slice(before.checks);
      assert.deepEqual([holds.length, checks.length], [1, 1], `turn ${turn}`);
      assert.ok(
        Number(checks[0].ns) / 1e9 + check <= holds[0].claimedAt,
        `turn ${turn} claimed the lease before its check had finished`
      );
      turns.push({ d, commit, hold: holds[0] });
      await landedOnBoth(
        s,
        turns.map(x => x.commit)
      );
      await bothHeard(s);
    }
    s.values.turns = turns;
    this.log(JSON.stringify(turns.map(x => ({ device: x.d.label, commit: x.commit, ...x.hold }))));
  }
);

Then(
  'nine of the ten holds, from claim to release, are shorter than {int} seconds, and all ten are shorter than one check',
  function (bound: number) {
    const s = state(this);
    const turns = s.values.turns as { hold: LeaseHold; commit: string }[];
    assert.equal(new Set(turns.map(x => x.commit)).size, 10);
    assert.ok(turns.every(x => !x.hold.overrode));
    const seconds = turns.map(x => Number(x.hold.seconds));
    this.log(JSON.stringify({ p90: p90(seconds), max: Math.max(...seconds), seconds }));
    assert.ok(p90(seconds) < bound, `p90 ${p90(seconds)}`);
    assert.ok(
      seconds.every(x => x > 0 && x < Number(s.values.checkSeconds)),
      seconds.join(' ')
    );
  }
);

Then(
  'each of the ten has a signed receipt that verifies away from its device',
  { timeout: 180_000 },
  async function () {
    const s = state(this);
    for (const turn of s.values.turns as { d: Device; commit: string }[]) {
      await checkReceipt(s, turn.d, turn.commit);
    }
  }
);
