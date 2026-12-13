import { test } from 'node:test';
import { spawnSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { findLandingIntent, settleOrdinary, verifyOrdinary } from './landing-intent.mjs';

const HEAD = 'a'.repeat(40);
const CHANGE = `I${'b'.repeat(40)}`;
const ONE = 'bafyreiintentone';
const TWO = 'bafyreiintenttwo';

function intent(id, change = CHANGE) {
  return { intent: id, change, state: 'live' };
}

function fixture({ intents = [intent(ONE)], misses = [], message = `subject\n\nChange-Id: ${CHANGE}\n`, peer = null } = {}) {
  const calls = [];
  const env = { PATH: process.env.PATH, EPR_BIN: process.execPath };
  const output = peer ?? { intents, misses, error: null };
  const spawn = (command, args, options) => {
    calls.push({ command, args, options });
    if (command === 'git' && args[0] === 'rev-parse') return { status: 1, stdout: '', stderr: '' };
    if (command === 'git' && args[0] === 'show') return { status: 0, stdout: message, stderr: '' };
    if (args[0] === 'peer') {
      return { status: 0, stdout: typeof output === 'string' ? output : JSON.stringify(output), stderr: '' };
    }
    throw new Error(`unexpected spawn: ${command} ${args.join(' ')}`);
  };
  return { calls, env, spawn };
}

function find(overrides = {}) {
  const fx = fixture(overrides);
  return { ...findLandingIntent({ head: HEAD, root: '/checkout', env: fx.env, spawn: fx.spawn }), fx };
}

test('an open miss naming the pushed head wins before Change-Id', () => {
  const { intent: found, reason, fx } = find({
    intents: [intent(ONE, `I${'1'.repeat(40)}`), intent(TWO, CHANGE)],
    misses: [{ intent: ONE, commit: HEAD }],
  });
  assert.equal(found, ONE);
  assert.match(reason, /matched pushed head/);
  assert.equal(fx.calls.filter(call => call.args[0] === 'peer').length, 1);
  assert.equal(fx.calls.some(call => call.args[0] === 'show'), false);
});

test('Change-Id matches when no open miss names the head', () => {
  const { intent: found, reason, fx } = find();
  assert.equal(found, ONE);
  assert.equal(reason, `matched Change-Id ${CHANGE}`);
  assert.equal(fx.calls.filter(call => call.args[0] === 'peer').length, 1);
});

test('a native queue larger than one MiB can still resolve the pushed Change-Id', () => {
  const fx = fixture();
  const spawn = (command, args, options) => {
    if (args[0] !== 'peer') return fx.spawn(command, args, options);
    const projection = { intents: [intent(ONE)], misses: [], settledMisses: [] };
    // The native projection on Ethosengine exceeded one MiB with retained settled misses.
    const emit = `const view = ${JSON.stringify(projection)};
      view.settledMisses = Array(18000).fill({ miss: 'bafy' + 'a'.repeat(56) });
      process.stdout.write(JSON.stringify(view));`;
    return spawnSync(process.execPath, ['-e', emit], { ...options, cwd: process.cwd() });
  };
  const found = findLandingIntent({ head: HEAD, root: process.cwd(), env: fx.env, spawn });
  assert.equal(found.intent, ONE, found.reason);
});

test('a queue over the reader limit reports the limit and supplies no intent', () => {
  const fx = fixture();
  const spawn = (command, args, options) => {
    if (args[0] !== 'peer') return fx.spawn(command, args, options);
    assert.equal(options.maxBuffer, 16 * 1024 * 1024);
    return { error: Object.assign(new Error('output too large'), { code: 'ENOBUFS' }) };
  };
  const found = findLandingIntent({ head: HEAD, root: '/checkout', env: fx.env, spawn });
  assert.deepEqual(found, { intent: null, reason: 'intent read failed: native queue output exceeded 16777216 bytes' });
});

test('more than one candidate at the same rank is ambiguous', () => {
  const { intent: found, reason } = find({
    intents: [intent(ONE), intent(TWO)],
    misses: [{ intent: ONE, commit: HEAD }, { intent: TWO, commit: HEAD }],
  });
  assert.equal(found, null);
  assert.match(reason, /^2 open intents match pushed head/);
});

test('no head or Change-Id candidate returns null', () => {
  const other = `I${'c'.repeat(40)}`;
  const { intent: found, reason } = find({ intents: [intent(ONE, other)] });
  assert.equal(found, null);
  assert.equal(reason, `no open intent matches pushed head or Change-Id ${CHANGE}`);
});

test('only an ordinary landing with an absent trailer gets the no-Change-Id recovery line', () => {
  for (const [message, base, expected] of [
    ['legacy commit', BASE, true],
    ['legacy commit', undefined, false],
    ['subject\n\nChange-Id: invalid', BASE, false],
    [`subject\n\nChange-Id: ${CHANGE}\nChange-Id: I${'c'.repeat(40)}`, BASE, false],
  ]) {
    const fx = fixture({ message });
    const found = findLandingIntent({ head: HEAD, base, root: '/checkout', env: fx.env, spawn: fx.spawn });
    assert.equal(found.intent, null);
    if (expected) assert.match(found.marker, /no Change-Id on a{12} .*git commit --amend$/);
    else assert.equal(found.marker, undefined);
    assert.ok(fx.calls.every(call => !['flow', 'update-ref'].includes(call.args[0])));
  }
});

test('a timed-out intent read returns null and uses the configured bound', () => {
  const fx = fixture();
  fx.env.LANDING_INTENT_TIMEOUT_S = '2';
  fx.spawn = (command, args, options) => {
    fx.calls.push({ command, args, options });
    if (command === 'git') return { status: 1, stdout: '', stderr: '' };
    return { status: null, stdout: '', stderr: '', error: Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' }) };
  };
  const found = findLandingIntent({ head: HEAD, root: '/checkout', env: fx.env, spawn: fx.spawn });
  assert.equal(found.intent, null);
  assert.match(found.reason, /timed out after 2 s/);
  assert.equal(fx.calls.find(call => call.args[0] === 'peer').options.timeout, 2000);
});

test('a non-zero intent read returns null', () => {
  const fx = fixture();
  fx.spawn = (command, args, options) => {
    fx.calls.push({ command, args, options });
    if (command === 'git') return { status: 1, stdout: '', stderr: '' };
    return { status: 7, stdout: '', stderr: 'peer store unavailable\n' };
  };
  const found = findLandingIntent({ head: HEAD, root: '/checkout', env: fx.env, spawn: fx.spawn });
  assert.deepEqual(found, { intent: null, reason: 'intent read failed: peer store unavailable' });
});

test('unparseable intent JSON returns null', () => {
  const { intent: found, reason } = find({ peer: '{broken' });
  assert.equal(found, null);
  assert.equal(reason, 'intent read returned unparseable JSON');
});

const BASE = 'c'.repeat(40);
const TREE = 'd'.repeat(40);
const BASE_TREE = 'e'.repeat(40);

test('verification only announces the exact live own set of checked closures', () => {
  const keys = { app: 'e'.repeat(64) };
  const row = { ...intent(ONE), tree: TREE, own: true, closures: keys };
  const fx = fixture({ intents: [row] });
  let head = HEAD;
  const calls = [];
  const spawn = (cmd, args, opts) => {
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (args[0] === 'peer') return fx.spawn(cmd, args, opts);
    if (args[0] === 'rev-parse') {
      if (args[1] === '--verify') return ok(args[2] === 'HEAD' ? head : HEAD);
      return ok(args[1] === HEAD + '^{tree}' ? TREE : '/checkout/.git');
    }
    calls.push(args);
    return ok(JSON.stringify({ mode: 'verified', change: CHANGE, intent: ONE, event: TWO }));
  };
  const verify = keysFor => verifyOrdinary({ head: HEAD, change: CHANGE, intent: ONE, projects: ['app'],
    root: '/checkout', env: fx.env, spawn, keysFor });
  for (const changed of [{}, { app: 'f'.repeat(64) }, { ...keys, extra: keys.app }]) {
    assert.throws(() => verify(() => changed), /closures differ/);
  }
  assert.throws(() => verify(() => { head = BASE; return keys; }), /checkout moved/);
  head = HEAD;
  row.own = false;
  assert.throws(() => verify(() => keys), /unavailable/);
  row.own = true;
  assert.deepEqual(calls, []);
  verify(() => keys);
  assert.deepEqual(calls, [['flow', 'intend', '--verified', ONE, '--root', '/checkout', '--json']]);
});

test('interruption withdraws only the live own candidate and leaves its resume ref intact', () => {
  const candidate = { ...intent(ONE), own: true, tree: TREE };
  const receipt = { mode: 'withdraw', change: CHANGE, intent: ONE, event: TWO };
  const calls = [];
  function interrupt(row, ref = HEAD, record = receipt) {
    const fx = fixture({ intents: [row] });
    const spawn = (command, args) => {
      const ok = stdout => ({ status: 0, stdout, stderr: '' });
      if (args[0] === 'peer') return ok(JSON.stringify({ intents: [row] }));
      if (args[0] === 'rev-parse') {
        if (args[1] === '--verify') {
          assert.equal(args[2], 'refs/landing/' + CHANGE);
          return ok(ref);
        }
        return ok(args[1] === HEAD + '^{tree}' ? TREE : '/checkout/.git');
      }
      calls.push(args);
      return ok(JSON.stringify(record));
    };
    settleOrdinary({ root: '/checkout', change: CHANGE, intent: ONE, head: HEAD, withdraw: true, env: fx.env, spawn });
  }
  for (const mismatch of [{ own: false }, { tree: BASE_TREE }, { state: 'landed' },
    { state: 'superseded' }, { intent: TWO }, { rebase: { commit: BASE, regatedS: 0 } }]) {
    assert.throws(() => interrupt({ ...candidate, ...mismatch }), /unavailable|landed|rebase/);
  }
  assert.throws(() => interrupt(candidate, BASE), /resume point changed/);
  assert.deepEqual(calls, []);
  interrupt(candidate);
  assert.deepEqual(calls, [['flow', 'intend', '--withdraw', ONE, '--why', 'interrupted', '--root', '/checkout', '--json']]);
  assert.throws(() => interrupt(candidate, HEAD, { ...receipt, intent: TWO }), /unconfirmed withdrawal/);
});

function prepare({ intents = [], misses = [], priorRef = null, raisedState = 'live', base = BASE, checkedOut = () => HEAD,
  baseTrees = {}, projects = [], keysFor, projection, objectStatus = 1 } = {}) {
  const fx = fixture({ intents, misses, peer: projection && { intents, misses, ...projection } });
  const calls = [];
  const spawn = (command, args, options) => {
    calls.push(args);
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === 'git') {
      if (args[0] === 'show' && args[1] === BASE + ':genesis/agentic/pool-policy.json') {
        return ok(JSON.stringify({ berth: { channel: { freshness_s: 20, max_skew_s: 5 } } }));
      }
      if (args[0] === 'cat-file' && args[1] === '-e') return { status: objectStatus };
      if (args[0] === 'cat-file') {
        return ok(options.input.trimEnd().split('\n').map(query => {
          const id = query.slice(0, -7);
          const tree = Object.hasOwn(baseTrees, id) ? baseTrees[id] : id;
          return tree ? tree + ' tree' : query + ' missing';
        }).join('\n'));
      }
      if (args.join(' ') === 'rev-parse --verify HEAD') return ok(checkedOut());
      if (args[0] === 'merge-base') return ok(BASE);
      if (args[0] === 'diff') return ok('app/change.txt\n');
      if (args[0] === 'rev-parse' && args[1] === HEAD + '^{tree}') return ok(TREE);
      if (args[0] === 'rev-parse' && args[1] === base + '^{tree}') return ok(BASE_TREE);
      if (args[0] === 'show-ref') return priorRef ? ok(priorRef) : { status: 1 };
      if (args[0] === 'update-ref') return ok('');
    }
    if (args[0] === 'flow') {
      return ok(JSON.stringify({ intent: ONE, change: CHANGE, state: raisedState, appended: true }));
    }
    return fx.spawn(command, args, options);
  };
  const result = findLandingIntent({ head: HEAD, base, root: '/checkout', env: fx.env, spawn, projects, keysFor });
  return { result, calls };
}

test('ordinary dev intent binds the checked trees and creates the resume ref by compare-and-set', () => {
  const { result, calls } = prepare();
  assert.equal(result.ownChange, CHANGE);
  const raise = calls.find(args => args[0] === 'flow');
  assert.equal(raise[raise.indexOf('--tree') + 1], TREE);
  assert.equal(raise[raise.indexOf('--base') + 1], BASE_TREE);
  assert.deepEqual(calls.at(-1), ['update-ref', 'refs/landing/' + CHANGE, HEAD, '0'.repeat(40)]);
});

test('a foreign matching intent remains a carrier hint without ownership', () => {
  const { result, calls } = prepare({ intents: [intent(TWO)] });
  assert.equal(result.intent, TWO);
  assert.equal(result.ownChange, undefined);
  assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
});

test('a keyed ordinary retry requires the same immutable candidate and can upgrade its older unkeyed record', () => {
  const projects = ['app'];
  const keys = { app: '3'.repeat(64) };
  const keysFor = (names, head) => {
    assert.deepEqual(names, projects);
    assert.equal(head, HEAD);
    return keys;
  };
  const held = { ...intent(ONE), own: true, tree: TREE, base: BASE_TREE, chainLen: 0, class: '0', closures: keys };
  for (const existing of [null, held, { ...held, closures: {} }]) {
    const { result, calls } = prepare({ projects, keysFor, priorRef: existing && HEAD, intents: existing ? [existing] : [] });
    assert.equal(result.ownChange, CHANGE, result.reason);
    const raise = calls.find(args => args[0] === 'flow');
    assert.equal(raise[raise.indexOf('--closure') + 1], 'app=' + keys.app);
    if (existing && !existing.closures.app) assert.equal(raise[raise.indexOf('--supersedes') + 1], ONE);
    else assert.ok(!raise.includes('--supersedes'));
  }
  for (const options of [
    { intents: [held] },
    { intents: [{ ...held, closures: { app: '4'.repeat(64) } }], priorRef: HEAD },
    { intents: [held], priorRef: HEAD, misses: [{ intent: ONE, commit: BASE }] },
  ]) {
    const { result, calls } = prepare({ projects, keysFor, ...options });
    assert.equal(result.ownChange, undefined);
    assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
  }
});

test('a verified refusal keeps its resume point for the exact commit until explicit retirement', () => {
  const keys = { app: '3'.repeat(64) };
  const verified = { ...intent(ONE), own: true, verified: true, tree: TREE, base: BASE_TREE,
    chainLen: 0, class: '0', closures: keys };
  const options = { intents: [verified], projects: ['app'], keysFor: () => keys };
  const retry = prepare({ ...options, priorRef: HEAD });
  assert.equal(retry.result.ownChange, CHANGE);
  assert.equal(retry.result.intent, ONE);
  assert.ok(retry.calls.every(args => !args.includes('--supersedes') && args[0] !== 'update-ref'));
  const amended = prepare({ ...options, priorRef: '9'.repeat(40) });
  assert.match(amended.result.reason, /another candidate owns the resume point/);
  assert.equal(amended.result.ownChange, undefined);
  assert.ok(amended.calls.every(args => !['flow', 'update-ref'].includes(args[0])));
});

test('a selected gate without a resolvable key leaves no partial ordinary intent', () => {
  const { result, calls } = prepare({ projects: ['app'], keysFor() { throw new Error('app closure unavailable'); } });
  assert.match(result.reason, /app closure unavailable/);
  assert.equal(result.intent, null);
  assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
});

test('the checkout moves while ordinary inputs are keyed, so no intent or resume ref is written', () => {
  let current = HEAD;
  const { result, calls } = prepare({
    projects: ['app'], checkedOut: () => current,
    keysFor: () => { current = BASE; return { app: '3'.repeat(64) }; },
  });
  assert.equal(result.intent, null);
  assert.match(result.reason, /checked-out HEAD differs/);
  assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
});

test('a retry completes the compare-and-set interrupted after the native rebase batch', () => {
  const keys = { app: '3'.repeat(64) };
  const row = { ...intent(ONE), own: true, tree: TREE, base: BASE_TREE, chainLen: 0, class: '0', closures: keys,
    rebase: { from: BASE, commit: HEAD, regatedS: 7 } };
  const options = { intents: [row], keysFor: () => keys, projects: ['app'] };
  const retry = prepare({ ...options, priorRef: BASE });
  assert.equal(retry.result.ownChange, CHANGE, retry.result.reason);
  assert.deepEqual(retry.calls.at(-1), ['update-ref', 'refs/landing/' + CHANGE, HEAD, BASE]);
  for (const priorRef of [null, '5'.repeat(40)]) {
    const other = prepare({ ...options, priorRef });
    assert.equal(other.result.ownChange, undefined);
    assert.ok(other.calls.every(args => !['flow', 'update-ref'].includes(args[0])));
  }
});

test('an intent on an older base does not precede an ordinary push on current dev', () => {
  const older = { ...intent(TWO, 'I' + 'e'.repeat(40)), base: 'f'.repeat(40) };
  const { result, calls } = prepare({ intents: [older] });
  assert.equal(result.ownChange, CHANGE, result.reason);
  const raise = calls.find(args => args[0] === 'flow');
  assert.equal(raise[raise.indexOf('--base') + 1], BASE_TREE);
  assert.equal(raise[raise.indexOf('--chain-len') + 1], '0');
  assert.deepEqual(calls.at(-1), ['update-ref', 'refs/landing/' + CHANGE, HEAD, '0'.repeat(40)]);
});

test('only an explicit sibling skip allows the hook to announce a zero-length chain', () => {
  const projection = { device: 'did:key:zlocal', siblingsRead: true, now: 500_000 };
  const sibling = {
    ...intent(TWO, 'I' + '1'.repeat(40)), base: BASE_TREE, tree: '7'.repeat(40),
    device: 'did:key:zpeer', own: false, verified: true, raisedAt: 1, verifiedAt: 400_000, deviceFoldedAt: 499_000, class: '0',
  };
  // Exactly 20 seconds is still fresh. One millisecond later it is dormant.
  for (const [deviceFoldedAt, why] of [[480_000, 'bytes not on this device'], [479_999, 'dormant']]) {
    const { result, calls } = prepare({ projection, intents: [{ ...sibling, deviceFoldedAt }] });
    assert.ok(calls.some(args => args[0] === 'show' && args[1] === BASE + ':genesis/agentic/pool-policy.json'));
    assert.equal(result.ownChange, CHANGE, result.reason);
    assert.equal(result.marker.split('\n')[0], '[pre-push] Phase V: skipped intent ' + TWO + ' — ' + why);
    assert.match(result.marker, /chain 0: dev/);
  }
  for (const options of [
    { objectStatus: 0 }, { objectStatus: 128 }, { projection: { ...projection, siblingsRead: false } },
    ...[{ own: true }, { verified: false }, { deviceFoldedAt: null }, { device: projection.device },
      { tree: 'invalid' }, { class: 'governance' }].map(patch => ({ intents: [{ ...sibling, ...patch }] })),
  ]) {
    const { result, calls } = prepare({ projection, intents: [sibling], ...options });
    assert.equal(result.ownChange, undefined);
    assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
  }
});

test('a possible predecessor, another resume point, and a moved classification base each preserve the existing state', () => {
  for (const options of [
    { intents: [{ ...intent(TWO, 'I' + 'e'.repeat(40)), base: BASE }], baseTrees: { [BASE]: BASE_TREE } },
    { intents: [{ ...intent(TWO, 'I' + 'e'.repeat(40)), base: BASE }], baseTrees: { [BASE]: null } },
    { intents: [{ ...intent(TWO, 'I' + 'e'.repeat(40)), base: BASE_TREE }] },
    { intents: [intent(TWO, 'I' + 'e'.repeat(40))] },
    { priorRef: 'f'.repeat(40) },
    { base: '9'.repeat(40) },
  ]) {
    const { result, calls } = prepare(options);
    assert.equal(result.ownChange, undefined);
    assert.ok(calls.every(args => !['flow', 'update-ref'].includes(args[0])));
  }
});

test('an already settled native raise never acquires a resume ref or settlement authority', () => {
  const { result, calls } = prepare({ raisedState: 'landed' });
  assert.equal(result.intent, null);
  assert.ok(calls.every(args => args[0] !== 'update-ref'));
});
