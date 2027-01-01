// The supervisor and the requester's shadow reading, end to end over throwaway keys (sponsored-carry-fixture.mjs).
import assert from 'node:assert/strict';
import test from 'node:test';
import { spawnSync } from 'node:child_process';
import { createPrivateKey, createPublicKey, sign } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gateChangeOf, keyFileSigner } from './scripts/jenkins-supervisor.mjs';
import { rawCid } from './scripts/brit-attest.mjs';
import { grantRefs, seal, transcript, unseal, verdictOf, wantedMisses } from './sponsored-carry.mjs';
import { ENVIRONMENT, EVENT, GRANT, carry, closureOf, didOf, material, missRow, newKey } from './sponsored-carry-fixture.mjs';

const HERE = import.meta.dirname;

test('a return binds the miss, claim, grant, service, project, commit, closure, execution root, exit and time', async t => {
  const f = carry(t);
  const answer = await f.run();
  assert.equal(answer.state, 'returned', JSON.stringify(answer));
  const { startedAt, exitedAt, ...record } = f.record(answer.return);
  const miss = { record: rawCid(f.missRecord), device: f.pins.device, event: EVENT, ref: 'refs/heads/self/one' };
  assert.deepEqual(record, {
    type: 'sponsored-carry@1', kind: 'return', service: f.service.did, grant: GRANT, claim: answer.claim,
    worker: { provider: 'jenkins', sponsor: 'human:someone', runId: 'gate-worker#7', sourceRef: 'refs/heads/self/one' },
    miss, project: 'tool', commit: 'c'.repeat(40), closure: closureOf('tool'), execRootCommit: 'd'.repeat(40),
    machinery: 'exec-root', gateChanged: false, environment: ENVIRONMENT, exitObservedBy: 'container-runtime', exitStatus: 0,
  });
  for (const time of [startedAt, exitedAt]) assert.match(time, /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/);
  assert.deepEqual(f.record(answer.claim).miss, miss);
  assert.deepEqual(f.kinds(), ['claim', 'return']);
  for (const name of f.files()) assert.equal(name, `${rawCid(readFileSync(join(f.dir, 'box', name)))}.carry`);
  assert.deepEqual(f.calls, ['miss-verify', 'verify-grant', 'measure', 'verify-grant', 'launch', 'outcome', 'verify-grant']);
});

test('the signature is epr\'s transcript v1: a vector of elohim/epr/tests/signature_vectors.rs', () => {
  const key = createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32)]), format: 'der', type: 'pkcs8' });
  const bytes = transcript(Buffer.from('brit'), didOf(createPublicKey(key)), 'elohim:test:v0:', 0);
  assert.equal(sign(null, bytes, key).toString('hex'),
    '3bc702a9d3c6f52708854881d6df8caa55b2a6baee839d447faedef6e28735d36055578e45969ed395434b910269355e054dcecad516a96f6f6d7d4e49cfd504');
});

test('a miss, grant or execution root that does not match is declined: nothing launched, claimed or written', async t => {
  for (const [why, over, more] of [
    [/did not verify the miss/, { missStatus: 1 }],
    [/does not hold that miss/, { misses: [missRow('tool', { event: `bafyrei${'f'.repeat(52)}` })] }],
    [/no live grant/, { grant: { projects: ['other'] } }],
    [/no live grant/, { grant: { refs: ['self/two'] } }],
    [/no live grant/, { grant: { runner: newKey().did } }],
    [/no live grant/, { grant: { steward: 'human:other' } }],
    [/no live grant/, { grant: { validUntil: '2026-02-01T00:00:00Z' } }],
    [/no live grant/, { grant: { service: 'service:other' } }],
    [/no live grant/, { pins: { provider: 'other' } }],
    // A provider that epr has no reader for, though its grant names it.
    [/no live grant/, { pins: { provider: 'other' }, grant: { service: 'service:other' } }],
    [/no live grant/, {}, { sourceRef: 'refs/pull/9/head' }],
    [/no live grant/, { misses: [missRow('tool', { ref: 'refs/heads/dev' })], grant: { refs: ['dev'] } }],
    [/execution root: machinery differs/, {}, { execRootCheck: () => 'machinery differs' }],
    [/no capacity: full/, { adapter: { admit: () => ({ admitted: false, reason: 'full' }) } }],
  ]) {
    const f = carry(t, over);
    const answer = await f.run(more);
    assert.equal(answer.state, 'declined', JSON.stringify(answer));
    assert.match(answer.why, why);
    assert.deepEqual(f.files(), []);
    assert.deepEqual(readdirSync(join(f.dir, 'state')), []);
    assert.ok(!f.calls.some(call => ['measure', 'launch'].includes(call)), f.calls.join());
  }
  const f = carry(t);
  await assert.rejects(f.run({ pins: { ...f.pins, execRoot: 'dev' } }), /pin execRoot/);
});

test('a closure or execution root that the runner measures otherwise releases the claim before the launch', async t => {
  const measure = more => ({ measure: job => ({ material: material(job.project), execRootCommit: job.execRootCommit, environment: ENVIRONMENT, gateChanged: false, ...more }) });
  for (const [why, over] of [
    [/another closure/, { adapter: measure({ material: material('tool').replace('"r"', '"x"') }) }],
    // The key of another project's material, wanted under this project's name.
    [/another closure/, { adapter: measure({ material: material('other') }), misses: [missRow('tool', { closure: closureOf('other') })] }],
    [/another execution root/, { adapter: measure({ execRootCommit: 'e'.repeat(40) }) }],
    ...[undefined, null, 'false', 0].map(gateChanged => [/does not say whether/, { adapter: measure({ gateChanged }) }]),
    [/differs on whether/, { adapter: measure({ gateChanged: true }) }],
    [/expired before the launch/, { expiresAtMs: Date.now() - 1 }],
  ]) {
    const f = carry(t, over);
    const answer = await f.run();
    assert.equal(answer.state, 'released', JSON.stringify(answer));
    assert.match(answer.why, why);
    assert.ok(!f.calls.includes('launch'), f.calls.join());
    assert.deepEqual(f.kinds(), ['claim', 'release'], 'no verdict, failed or other');
    assert.deepEqual(readdirSync(join(f.dir, 'state')), [], 'the miss is free again');
    const reading = await f.wait();
    assert.equal(reading.code, 3);
    assert.match(reading.said.join(), /no verdict: .*The gate is this device's/);
    assert.doesNotMatch(reading.said.join(), /\b(?:red|green)\b/);
  }
});

test('a commit that changes what judges it is bound as such and is not usable, green or red', async t => {
  for (const exitCode of [0, 101]) {
    const f = carry(t);
    const adapter = { ...f.adapter, measure: job => ({ ...f.adapter.measure(job), gateChanged: true }),
      outcome: ({ runId }) => ({ runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode, gateChanged: false }) };
    assert.match((await f.run({ adapter: { ...adapter, measure: f.adapter.measure }, gateChange: () => true })).why, /differs on whether/, 'a runner that hides it');
    const { return: cid } = await f.run({ adapter, gateChange: () => true });
    assert.equal(f.record(cid).gateChanged, true);
    const reading = f.readCid(cid);
    assert.equal(reading.state, 'unusable');
    assert.match(reading.line, /not usable: the commit changes what judges it/);
    assert.doesNotMatch(reading.line, /\b(?:red|green)\b/);
    assert.equal((await f.wait()).code, 3);
  }
  // Signed by the service key, and still refused when it does not say, or names another observer or service.
  const f = carry(t);
  const { return: cid } = await f.run();
  for (const [why, more] of [
    ...[undefined, null, 'false', 0].map(gateChanged => [/form not known/, { gateChanged }]),
    [/form not known/, { exitObservedBy: 'jenkins-log' }],
    [/another service/, { service: carry(t).service.did }],
  ]) {
    const body = Buffer.from(JSON.stringify({ ...f.record(cid), ...more }));
    const text = `${body.toString('base64url')}.${f.service.sign(transcript(body, f.service.did)).toString('base64url')}`;
    assert.match(f.read(`${rawCid(Buffer.from(text))}.carry`, text).why, why);
  }
});

test('whether a commit changes what judges it comes from its changed paths', () => {
  const asked = (paths, status = 0) => gateChangeOf({ root: '/', commit: 'c'.repeat(40),
    spawn: (_, [verb]) => ({ status, stdout: verb === 'merge-base' ? `${'b'.repeat(40)}\n` : paths.join('\n') }) });
  const gate = 'genesis/orchestrator/gate-runner.mjs';
  const dna = 'elohim/holochain/dna/elohim/dna.yaml';
  assert.equal(asked(['README.md']), false);
  assert.equal(asked([dna]), false);
  assert.equal(asked(['README.md', gate]), true);
  assert.equal(asked([dna, gate]), true, 'a higher class does not hide it');
  assert.equal(asked([], 1), true, 'unreadable');
});

test('the grant is read again before the launch and after the exit', async t => {
  for (const [at, over] of [
    ['before the launch', f => ({ measure: job => { f().grantStatus = 1; return { material: material(job.project), execRootCommit: job.execRootCommit, environment: ENVIRONMENT, gateChanged: false }; } })],
    ['during the run', f => ({ outcome: ({ runId }) => { f().bound = { ...f().bound, validUntil: '2099-01-01T00:00:00Z' }; return { runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 0 }; } })],
  ]) {
    const f = carry(t, { adapter: over(() => f) });
    const answer = await f.run();
    assert.equal(answer.why, `the grant changed ${at}`);
    assert.deepEqual(f.kinds(), ['claim', 'release']);
  }
});

test('an exit counts only from the container runtime, for the launched run and the measured image', async t => {
  for (const [why, more] of [
    [/not read from the container runtime/, { observedBy: 'workspace' }],
    [/not read from the container runtime/, { observedBy: undefined }],
    [/another run or image/, { runId: 'gate-worker#8' }],
    [/another run or image/, { environment: `sha256:${'2'.repeat(64)}` }],
    [/without a verdict/, { ended: 'signaled', exitCode: 0 }],
    ...[75, 124, 137, null, '0'].map(exitCode => [/without a verdict/, { exitCode }]),
  ]) {
    const f = carry(t, { adapter: { outcome: ({ runId }) => ({ runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 0, ...more }) } });
    const answer = await f.run();
    assert.equal(answer.state, 'released', JSON.stringify(more));
    assert.match(answer.why, why);
    assert.deepEqual(f.stopped, { claim: answer.claim, runId: 'gate-worker#7' });
    assert.deepEqual(f.kinds(), ['claim', 'release']);
  }
  assert.deepEqual([0, 1, 101, 123].map(verdictOf), ['green', 'red', 'red', 'red']);
});

test('what an answer says about project, commit, closure or time is not taken from it', async t => {
  const lie = { project: 'other', commit: 'f'.repeat(40), closure: '0'.repeat(64), exitedAt: '2000-01-01T00:00:00.000Z', grant: 'x' };
  const f = carry(t, { adapter: { outcome: ({ runId }) => ({ ...lie, runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 1 }) } });
  const record = f.record((await f.run()).return);
  assert.deepEqual([record.project, record.commit, record.closure, record.exitStatus], ['tool', 'c'.repeat(40), closureOf('tool'), 1]);
  assert.ok(Date.now() - Date.parse(record.exitedAt) < 10_000);
});

test('the adapter is handed a job and no way to sign', async t => {
  const f = carry(t);
  await f.run();
  const names = ['project', 'commit', 'ref', 'sourceRef', 'closure', 'execRootCommit', 'claim'];
  assert.deepEqual(Object.keys(f.job), names);
  assert.deepEqual(Object.keys(f.launched), [...names, 'environment']);
  assert.ok(Object.isFrozen(f.launched) && Object.values(f.launched).every(value => typeof value === 'string'));
});

test('a run that fails to start or outlives its claim is stopped and leaves no verdict', async t => {
  const broken = carry(t, { adapter: { launch: () => { throw new Error('secret detail'); } } });
  const failed = await broken.run();
  assert.equal(failed.why, 'the run failed');
  assert.deepEqual(broken.stopped, { claim: failed.claim, runId: null });
  const slow = carry(t, { adapter: { outcome: () => new Promise(() => {}) } });
  const late = await slow.run({ limitMs: 60 });
  assert.match(late.why, /time of the claim was up/);
  assert.equal(slow.stopped.runId, 'gate-worker#7');
  assert.deepEqual(slow.kinds(), ['claim', 'release']);
});

test('one live claim per miss; it lapses with its time, and a returned miss is not run again', async t => {
  let finish;
  const f = carry(t, { adapter: { outcome: ({ runId }) => new Promise(done => { finish = () => done({ runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 0 }); }) } });
  const first = f.run();
  while (!finish) await new Promise(done => setTimeout(done, 5));
  assert.match((await f.run()).why, /another attempt holds/);
  finish();
  assert.equal((await first).state, 'returned');
  assert.match((await f.run()).why, /already has a return/);
  // Not run again once its claim has lapsed either.
  const [name] = readdirSync(join(f.dir, 'state'));
  const held = JSON.parse(readFileSync(join(f.dir, 'state', name), 'utf8'));
  writeFileSync(join(f.dir, 'state', name), JSON.stringify({ ...held, until: 1 }));
  assert.match((await f.run()).why, /already has a return/);
  writeFileSync(join(f.dir, 'state', `${EVENT}.json`), JSON.stringify({ until: Date.now() - 1 }));
  finish = null;
  const again = f.run();
  while (!finish) await new Promise(done => setTimeout(done, 5));
  finish();
  assert.equal((await again).state, 'returned');
});

test('the requester says what it would say, and that it counts for nothing', async t => {
  const f = carry(t);
  const { return: cid } = await f.run();
  const reading = f.readCid(cid);
  assert.equal(reading.state, 'green', reading.why);
  assert.match(reading.line, /^\[sponsored\] tool ccccccccc jenkins \(human:someone\) run gate-worker#7: green for this exact closure, exit 0 at .*carrier: jenkins; basis: under-grant; independence: none \(shadow; counts for nothing, the gate is still owed\)$/);
  const inbox = f.files();
  assert.equal((await f.wait()).code, 0);
  assert.deepEqual(f.files(), inbox, 'it writes nothing');
});

test('a record forged from the candidate\'s side is refused and ends no wait', async t => {
  const f = carry(t);
  const { claim, return: real } = await f.run({ adapter: { ...f.adapter, outcome: ({ runId }) => ({ runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 1 }) } });
  const red = f.record(real);
  const forger = newKey();
  const line = (body, key) => `${Buffer.from(body).toString('base64url')}.${key.sign(transcript(Buffer.from(body), key.did)).toString('base64url')}`;
  const [body, signature] = f.text(real).split('.');
  const green = JSON.stringify({ ...red, exitStatus: 0 });
  const forged = {
    'its own key under the service\'s name': line(green, forger),
    'its own key under its own name': line(JSON.stringify({ ...red, exitStatus: 0, service: forger.did }), forger),
    'the red\'s signature on a green': `${Buffer.from(green).toString('base64url')}.${signature}`,
    'the claim\'s signature on a green': `${Buffer.from(green).toString('base64url')}.${f.text(claim).split('.')[1]}`,
    'no signature': `${body}.${'A'.repeat(86)}`,
    'a plain claim of success': JSON.stringify({ result: 'SUCCESS', exitStatus: 0 }),
    // The service key's own signature over the same bytes, made for another purpose.
    'a signature for another purpose': `${Buffer.from(green).toString('base64url')}.${f.service.sign(Buffer.from(green)).toString('base64url')}`,
  };
  const only = carry(t);
  for (const [how, text] of Object.entries(forged)) {
    const name = `${rawCid(Buffer.from(text))}.carry`;
    const reading = f.read(name, text);
    assert.equal(reading.state, 'refused', how);
    assert.match(reading.why, /did not sign|not a sponsored-carry record/, how);
    writeFileSync(join(only.dir, 'box', name), text);
  }
  assert.match(f.read(`${real}.carry`, line(green, forger)).why, /not its address/);
  const waited = await only.wait();
  assert.equal(waited.code, 124, 'only forgeries: the wait goes on to its end');
  assert.equal(waited.said.length, Object.keys(forged).length + 1);
});

test('a genuine record is refused for any other work, grant, runner, time or standing', async t => {
  const f = carry(t);
  const { claim, return: cid } = await f.run();
  const record = f.record(cid);
  const boxed = f.record(claim);
  const resign = async (change, base = record) => {
    const { cid: name, text } = await seal({ ...base, ...change }, f.service.sign);
    writeFileSync(join(f.dir, 'box', `${name}.carry`), text);
    return name;
  };
  const wanted = change => ({ wanted: wantedMisses(f.missRecord, f.pins.device).map(one => ({ ...one, ...change })) });
  for (const field of ['commit', 'closure', 'project']) {
    const other = { commit: '9'.repeat(40), closure: '9'.repeat(64), project: 'other' }[field];
    assert.match(f.readCid(cid, wanted({ [field]: other })).why, new RegExp(`claim is for another ${field}`));
    assert.match(f.readCid(await resign({ [field]: other })).why, new RegExp(`^another ${field}`));
  }
  const elsewhere = { ...record.miss, record: rawCid(Buffer.from('another export')) };
  assert.match(f.readCid(await resign({ miss: elsewhere })).why, /^another miss/);
  const at = ms => new Date(ms).toISOString();
  const began = Date.parse(record.startedAt);
  for (const [why, change, more] of [
    [/another grant/, { grant: `bafyrei${'h'.repeat(52)}` }],
    [/another execution root/, { execRootCommit: 'e'.repeat(40) }],
    [/another provider or sponsor/, { worker: { ...record.worker, provider: 'other' } }],
    [/another provider or sponsor/, { worker: { ...record.worker, sponsor: 'human:other' } }],
    [/times do not hold/, { startedAt: at(began - 3_600_000) }],
    [/times do not hold/, { exitedAt: at(began - 1) }],
    [/times do not hold/, { exitedAt: at(Date.now() + 3_600_000) }],
    [/no live grant/, { worker: { ...record.worker, sourceRef: 'refs/pull/9/head' } }],
    [/claim is not here/, { claim: `bafkrei${'a'.repeat(52)}` }],
    [/claim does not hold/, { claim: await resign({}) }],
    [/execution root: outside dev/, {}, { execRootCheck: () => 'outside dev' }],
  ]) {
    const reading = f.readCid(await resign(change), more);
    assert.equal(reading.state, 'refused', String(why));
    assert.match(reading.why, why);
  }
  const short = await resign({ until: at(Date.parse(record.exitedAt) - 1), claimedAt: at(began - 1000) }, boxed);
  assert.match(f.readCid(await resign({ claim: short })).why, /times do not hold/, 'an exit after the claim ended');
  await assert.rejects(resign({ exitStatus: 137 }), /not a sponsored-carry record/);
  await assert.rejects(resign({ note: 'x' }), /not a sponsored-carry record/);

  f.bound = { ...f.bound, validFrom: at(Date.now()) };
  assert.match(f.readCid(cid).why, /outside the grant/);
  f.grantStatus = 1;
  assert.match(f.readCid(cid).why, /no live grant/);
});

test('one text per record: another spelling of a signed record is refused', async t => {
  const f = carry(t);
  const { return: cid } = await f.run();
  const spaced = Buffer.from(JSON.stringify(f.record(cid), null, 1));
  const text = `${spaced.toString('base64url')}.${f.service.sign(transcript(spaced, f.service.did)).toString('base64url')}`;
  assert.match(unseal(text, f.service.did).why, /form not known/);
  await assert.rejects(seal(f.record(cid), newKey().sign), /does not hold the pinned service key/);
});

test('the wait ends once: at the first red, at the last answer, or at its time', async t => {
  const second = `bafyrei${'f'.repeat(52)}`;
  const exit = exitCode => ({ outcome: ({ runId }) => ({ runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode }) });
  const f = carry(t, { misses: [missRow('tool'), missRow('other', { event: second })] });
  const waiting = f.wait({ deadline: Date.now() + 20_000 });
  await f.run({ adapter: { ...f.adapter, ...exit(101) } });
  const red = await waiting;
  assert.equal(red.code, 1, 'the other gate is still open');
  assert.match(red.said.at(-1), /tool .*: red for this exact closure, exit 101/);

  const g = carry(t, { misses: [missRow('tool'), missRow('other', { event: second })] });
  await g.run();
  assert.equal((await g.wait()).code, 124, 'one green is not the end');
  const both = g.wait({ deadline: Date.now() + 20_000 });
  await g.run({ event: second });
  const end = await both;
  assert.equal(end.code, 0);
  assert.equal(end.said.length, 2);

  // The claim can arrive after its return, and a grant can be unreadable for a while.
  const h = carry(t);
  const { claim } = await h.run();
  const held = h.text(claim);
  spawnSync('rm', [join(h.dir, 'box', `${claim}.carry`)]);
  const later = h.wait({ deadline: Date.now() + 20_000 });
  await new Promise(done => setTimeout(done, 60));
  writeFileSync(join(h.dir, 'box', `${claim}.carry`), held);
  const came = await later;
  assert.equal(came.code, 0);
  assert.deepEqual(came.said.map(line => /claim is not here/.test(line)), [true, false], 'a refusal that lasts is said once');
});

test('provider, sponsor, run id and source ref are fields, and the record knows no provider', async t => {
  const f = carry(t, { grant: { refs: ['self/one', 'pull/9/head'] }, adapter: { launch: () => ({ runId: 'runs/12/attempts/1' }) } });
  const { return: cid } = await f.run({ sourceRef: 'refs/pull/9/head' });
  assert.deepEqual(f.record(cid).worker, { provider: 'jenkins', sponsor: 'human:someone', runId: 'runs/12/attempts/1', sourceRef: 'refs/pull/9/head' });
  assert.equal(f.readCid(cid).state, 'green');
  const other = await seal({ ...f.record(cid), worker: { ...f.record(cid).worker, provider: 'another-ci' } }, f.service.sign);
  assert.equal(unseal(other.text, f.service.did).record.worker.provider, 'another-ci');
  assert.deepEqual(grantRefs('refs/heads/self/one', 'refs/pull/9/head'), ['self/one', 'pull/9/head']);
  const code = readFileSync(join(HERE, 'sponsored-carry.mjs'), 'utf8').split('\n').filter(line => !/^\s*(?:\/\/|\*)/.test(line) && !line.startsWith('import ')).join('\n');
  assert.doesNotMatch(code, /jenkins|github|\bPR-/i);
});

test('no gate reads these records', () => {
  const programs = readdirSync(HERE).filter(name => /\.(mjs|sh|groovy)$|^Jenkinsfile$|^justfile$/.test(name) && !name.startsWith('sponsored-carry'));
  assert.ok(programs.includes('gate-runner.mjs') && programs.includes('gate-grant.mjs'));
  for (const name of programs) assert.doesNotMatch(readFileSync(join(HERE, name), 'utf8'), /sponsored-carry/, name);
});

test('the service key file is private to its user and outside the checkout', t => {
  const f = carry(t);
  const root = join(f.dir, 'checkout');
  mkdirSync(root);
  const pem = f.service.privateKey.export({ type: 'pkcs8', format: 'pem' });
  const at = (path, mode) => { writeFileSync(path, pem); chmodSync(path, mode); return path; };
  const good = keyFileSigner(at(join(f.dir, 'key'), 0o600), root);
  assert.deepEqual(good(Buffer.from('x')), f.service.sign(Buffer.from('x')));
  assert.throws(() => keyFileSigner(at(join(f.dir, 'open'), 0o640), root), /readable by others/);
  assert.throws(() => keyFileSigner(at(join(root, 'key'), 0o600), root), /inside the checkout/);
});

test('both programs refuse a start without what they need', () => {
  for (const args of [['sponsored-carry.mjs'], ['sponsored-carry.mjs', 'wait', '--inbox', '/nowhere'], ['scripts/jenkins-supervisor.mjs', '--event', 'x']]) {
    const r = spawnSync(process.execPath, [join(HERE, args[0]), ...args.slice(1)], { encoding: 'utf8', timeout: 20_000 });
    assert.deepEqual([r.status, r.stdout], [2, '']);
    assert.match(r.stderr, /usage/);
  }
  assert.ok(existsSync(join(HERE, 'sponsored-carry.mjs')));
});
