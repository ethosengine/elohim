import assert from 'node:assert/strict';
import test from 'node:test';
import { compareJenkins, jenkinsShadowMode, jenkinsLine } from './gate-jenkins-shadow.mjs';

const local = { project: 'doorway', commit: 'a'.repeat(40), key: 'b'.repeat(64), method: 'local method' };
const green = { ...local, gateOnly: true, grantVerified: true, result: 'SUCCESS' };

test('only a matching gate-only service observation can print green', () => {
  assert.equal(jenkinsShadowMode({}), 'shadow');
  assert.equal(jenkinsShadowMode({ GATE_JENKINS_SHADOW: 'on' }), 'shadow');
  assert.equal(jenkinsShadowMode({ GATE_JENKINS_SHADOW: 'off' }), 'off');
  assert.match(compareJenkins(local, green), /holds a green/);
  assert.match(compareJenkins(local, null), /no gate-only/);
  for (const [change, reason] of [
    [{ key: 'other' }, /different closure/], [{ method: 'other' }, /method/],
    [{ project: 'storage' }, /project/], [{ commit: 'another' }, /commit/],
    [{ gateOnly: false }, /gate-only/], [{ grantVerified: 'true' }, /grant/],
    [{ result: 'FAILURE' }, /holds a red/], [{ result: 'UNSTABLE' }, /no completed/],
    ...['ABORTED', 'REFUSED', 'NOT_BUILT'].map(result => [{ result }, /no verdict/]),
  ]) assert.match(compareJenkins(local, { ...green, ...change }), reason);
});

test('exhaustion and unavailable reads stay advisory and end accounting', () => {
  for (const exhausted of [true, false]) {
    const events = [];
    const budget = {
      check() { if (exhausted) throw new Error('budget'); },
      spentMs: () => 0, begin: () => events.push('begin'), end: () => events.push('end'),
      recordSpent: () => events.push('record'),
    };
    const line = jenkinsLine({ project: { name: 'fixture' }, evidence: { key: 'k', dirty: false, buildRefBin: 'reader' } }, budget);
    assert.match(line, /observation unavailable .*shadow; not admitted for reuse/);
    assert.deepEqual(events, exhausted ? [] : ['begin', 'end', 'record']);
  }
});

import { generateKeyPairSync, sign } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { planAttestations } from './scripts/brit-attest.mjs';
import { jenkinsMethod, jenkinsReading } from './gate-jenkins-shadow.mjs';

test('an archived supervisor receipt survives harvest, requires a separate scoped audit, and stays advisory', t => {
  const root = mkdtempSync(join(tmpdir(), 'jenkins-shadow-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const manifest = '{"pipeline":"elohim-edge"}';
  writeFileSync(join(root, 'build-manifest.json'), manifest);
  mkdirSync(join(root, 'current'));
  writeFileSync(join(root, 'current/epr'), '', { mode: 0o700 });
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const x = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
  let runner = '';
  for (let n = BigInt('0xed01' + x.toString('hex')); n; n /= 58n) {
    runner = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'[Number(n % 58n)] + runner;
  }
  runner = 'did:key:z' + runner;
  const { commit, key, project } = local;
  const material = JSON.stringify({ v: 3, project, run: { recipe: 'test' }, runner: 'driver', recipeFile: 'file', manifest });
  const grant = 'b' + 'a'.repeat(58), branch = 'review', build = 73;
  const steward = 'human:fixture';
  const env = { GATE_JENKINS_SPONSOR: steward, GATE_JENKINS_GRANT: grant, GATE_JENKINS_SERVICE: runner, EPR_STORE: root };
  const bound = { kind: 'service-grant@1', service: 'service:jenkins', mode: 'gate-only', steward,
    runner, projects: [project], refs: [branch], validFrom: '2026-01-01T00:00:00Z', validUntil: '2100-01-01T00:00:00Z' };
  function read({ pipeline = 'elohim-edge', noted = pipeline, change, scope, sponsoredGate, status = 0, checks = [{ passed: true }], pins, success = true, corrupt = false } = {}) {
    const payload = Buffer.from(JSON.stringify({
      ...green, method: jenkinsMethod(material), type: 'jenkins-gate-execution@1', pipeline,
      runner, grant, branch, build, validFrom: bound.validFrom, validUntil: bound.validUntil, startedAt: bound.validFrom, exitedAt: '2026-01-02T00:00:00Z', ...change,
    }));
    const signature = sign(null, payload, privateKey);
    if (corrupt) signature[0] ^= 1;
    const receipt = payload.toString('base64url') + '.' + signature.toString('base64url');
    const graph = { commitSha: commit, buildNumber: 52, results: {
      [noted]: { result: 'SUCCESS', buildNumber: build, sponsoredGate, gateExecution: { branch, receipt } },
    } };
    const { planned: [{ args }] } = planAttestations(graph, { commit, manifestBytes: () => manifest, tree: 'c'.repeat(40) });
    const node = {
      epoch: 3, scheme: 0, key: [237, 1], sig: [1, 2], commit, stepName: `ci:${noted}`, success,
      hardwareProfile: args[args.indexOf('--hardware') + 1],
    };
    writeFileSync(join(root, 'build-manifest.json'), JSON.stringify({ pipeline: noted }));
    const spawn = (command, argv) => {
      if (command === 'brit') return { status: 0, stdout: JSON.stringify(node) };
      if (command === 'git') return { status: 0, stdout: join(root, '.git') };
      assert.equal(command, join(root, 'current/epr'));
      assert.deepEqual(argv, ['flow', 'carry', 'verify-grant', grant, '--jenkins-runner', runner, '--json', '--root', root]);
      return { status, stdout: JSON.stringify({ status: 'verified', commitment: grant, checks, verifiedBound: { ...bound, ...scope } }) };
    };
    return jenkinsReading({ root, spawn, commit, env: { ...env, ...pins },
      project: { name: project, manifestPath: 'build-manifest.json' }, evidence: { key, material, dirty: false, buildRefBin: 'brit' } });
  }
  assert.match(read(), /holds a green/);
  assert.match(read({ pipeline: 'gate-worker' }), /holds a green/);
  assert.match(read({ pipeline: 'gate-worker', noted: 'elohim-edge' }), /execution binding unavailable/);
  const sponsoredGate = { branch, receipt: JSON.stringify({ ...green, branch, build, pipeline: 'elohim-edge',
    type: 'jenkins-sponsored-gate@1', method: jenkinsMethod(material), result: 'FAILURE' }) };
  assert.match(read({ sponsoredGate }), /holds a green.*counted zero.*exact closure red/);
  assert.match(read({ sponsoredGate, corrupt: true }), /signature unverified.*counted zero.*exact closure red/);
  assert.equal(read({ sponsoredGate: { branch, receipt: '{' } }), read());
  assert.match(read({ success: false }), /gate-only build #73: Jenkins holds a green/);
  for (const input of [
    { pins: { GATE_JENKINS_GRANT: '' } }, { corrupt: true }, { status: 1 }, { checks: [] },
    { scope: { kind: undefined, service: undefined, mode: undefined } },
    { scope: { kind: 'device-grant@1' } }, { scope: { service: 'other' } },
    { scope: { mode: 'publish' } }, { scope: { steward: 'human:other' } }, { checks: [{ passed: false }] },
    { scope: { refs: ['dev'] } }, { scope: { runner: 'other' } }, { scope: { projects: ['other'] } },
    { scope: { validUntil: '2026-01-01T00:00:00Z' } },
    ...['key', 'method', 'project', 'commit', 'gateOnly', 'grant', 'runner', 'build', 'branch', 'result', 'startedAt', 'validUntil', 'validFrom'].map(field => ({ change: { [field]: 'wrong' } })),
  ]) assert.doesNotMatch(read(input), /holds a green/);
});

import { createHash, verify } from 'node:crypto';
import { exportExecution, superviseGate } from './scripts/jenkins-supervisor.mjs';

test('trusted executor must return fresh matching material before signing', async t => {
  const root = mkdtempSync(join(tmpdir(), 'supervisor-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'current'));
  writeFileSync(join(root, 'current/epr'), '', { mode: 0o700 });
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const x = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
  let runner = '';
  for (let n = BigInt('0xed01' + x.toString('hex')); n; n /= 58n) {
    runner = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'[Number(n % 58n)] + runner;
  }
  runner = 'did:key:z' + runner;
  const material = JSON.stringify({ v: 3, project: local.project, run: {}, runner: 'driver', recipeFile: 'file', manifest: 'manifest' });
  const request = { ...local, material, key: createHash('sha256').update(material).digest('hex'),
    method: jenkinsMethod(material), branch: 'review', build: 2, gateOnly: true };
  const grant = 'b' + 'a'.repeat(58), steward = 'human:test';
  const bound = { kind: 'service-grant@1', service: 'service:jenkins', mode: 'gate-only', runner, steward,
    projects: [local.project], refs: ['review'], validFrom: new Date(Date.now() - 1000).toISOString(),
    validUntil: new Date(Date.now() + 60000).toISOString() };
  const options = { root, request, env: { EPR_STORE: root, GATE_JENKINS_SERVICE: runner,
    GATE_JENKINS_SPONSOR: steward, GATE_JENKINS_GRANT: grant },
    spawn: command => ({ status: 0, stdout: command === 'git' ? join(root, '.git') :
      JSON.stringify({ status: 'verified', commitment: grant, checks: [{ passed: true }], verifiedBound: bound }) }),
    sign: bytes => sign(null, bytes, privateKey) };
  const execute = job => ({ ...job, material, reused: false, exitCode: 0 });
  await assert.rejects(exportExecution({ ...options, execute, sign: () => Buffer.alloc(64) }, root));
  await exportExecution({ ...options, execute }, root);
  assert.match(readFileSync(join(root, 'gate-execution.txt'), 'utf8'), /^[\w-]+\.[\w-]{86}$/);
  await assert.rejects(exportExecution({ ...options, execute }, root), /EEXIST/);
  const run = change => superviseGate({ ...options, execute: job => ({ ...job, material, reused: false, exitCode: 0, ...change }) });
  for (const change of [{ reused: true }, { material: '{}' }, { exitCode: 2 }, { gateOnly: false }]) await assert.rejects(run(change));
  const worker = await superviseGate({ ...options, execute, request: { ...request, pipeline: 'gate-worker' } });
  assert.equal(JSON.parse(Buffer.from(worker.split('.')[0], 'base64url')).pipeline, 'gate-worker');
  await assert.rejects(superviseGate({ ...options, execute, request: { ...request, pipeline: '' } }), /invalid gate request/);
  for (const exitCode of [0, 1]) {
    const [body, signature] = (await run({ exitCode })).split('.').map(part => Buffer.from(part, 'base64url'));
    assert.ok(verify(null, body, publicKey, signature));
    assert.equal(JSON.parse(body).result, exitCode ? 'FAILURE' : 'SUCCESS');
  }
});

import { sponsoredReceipt, sponsoredReading } from './gate-jenkins-shadow.mjs';

test('unsigned Doorway execution has zero standing', () => {
  const material = JSON.stringify({ v: 3, project: 'doorway', run: {}, runner: 'r', recipeFile: 'f', manifest: 'm' });
  const evidence = { dirty: false, material, key: createHash('sha256').update(material).digest('hex') };
  const env = { BRANCH_NAME: 'self/proof', BUILD_NUMBER: '28', JENKINS_GATE_OBSERVATION: 'doorway' };
  const request = { ...local, evidence, env, status: 0 };
  const row = sponsoredReceipt(request);
  const read = change => sponsoredReading(row, { row: { ...row, grantVerified: true, ...change }, build: 28, branch: 'self/proof' });
  assert.match(read({}), /counted zero.*exact closure green/);
  assert.match(read({ result: 'FAILURE' }), /exact closure red/);
  for (const field of ['commit', 'project', 'method', 'key', 'build', 'branch', 'gateOnly', 'result']) {
    assert.doesNotMatch(read({ [field]: null }), /exact closure/);
  }
  assert.equal(sponsoredReceipt({ ...request, evidence: { ...evidence, key: 'fake' } }), null);
  assert.equal(sponsoredReceipt({ ...request, env: { ...env, BRANCH_NAME: 'dev' } }), null);
});

test('the pipeline is a field of both receipts, and a note of another pipeline does not carry them', () => {
  const material = JSON.stringify({ v: 3, project: 'storage', run: {}, runner: 'r', recipeFile: 'f', manifest: 'm' });
  const evidence = { dirty: false, material, key: createHash('sha256').update(material).digest('hex') };
  const env = { BRANCH_NAME: 'self/one', BUILD_NUMBER: '3', JENKINS_GATE_OBSERVATION: 'storage', JENKINS_GATE_PIPELINE: 'gate-worker' };
  const ask = more => sponsoredReceipt({ project: 'storage', commit: local.commit, evidence, status: 0, env: { ...env, ...more } });
  const row = ask();
  assert.equal(row.pipeline, 'gate-worker');
  assert.equal(ask({ JENKINS_GATE_PIPELINE: 'a b' }), null);
  assert.equal(ask({ JENKINS_GATE_PIPELINE: '' }).pipeline, 'elohim-edge');
  const gate = { row, build: 3, branch: 'self/one' };
  assert.match(sponsoredReading(row, gate, 'gate-worker'), /exact closure green/);
  assert.match(sponsoredReading(row, gate), /invalid build binding/);

  const receipt = 'abc.' + 'a'.repeat(86);
  const graph = { commitSha: local.commit, buildNumber: 1, results: { 'gate-worker': { result: 'SUCCESS', buildNumber: 3,
    gateExecution: { branch: 'self/one', receipt }, sponsoredGate: { branch: 'self/one', receipt: JSON.stringify(row) } } } };
  const { planned: [{ args }] } = planAttestations(graph, { commit: local.commit, manifestBytes: () => '{}', tree: 'c'.repeat(40) });
  const hardware = JSON.parse(args[args.indexOf('--hardware') + 1]);
  assert.equal(hardware.gateExecution.receipt, receipt);
  assert.deepEqual(hardware.sponsoredGate, { row, build: 3, branch: 'self/one' });
});
