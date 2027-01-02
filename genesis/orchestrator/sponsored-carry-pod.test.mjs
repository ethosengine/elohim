// The Kubernetes half of a signed gate run (gate-worker/pod-adapter.mjs) over a stand-in cluster, alone and under the
// real supervisor. What a real cluster does with these pods, its network policy and its rights are not proven here.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, request } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { parse, parseAllDocuments } from 'yaml';
import { endOf, inCluster, NAMESPACE, podAdapter, podName, podOf } from './gate-worker/pod-adapter.mjs';
import { EXITS, exitOf, mayChangeGate, MEASURED, OUTCOMES, readRequest } from './gate-worker/worker.mjs';
import { carry, ENVIRONMENT, material } from './sponsored-carry-fixture.mjs';
import { isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { verdictOf } from './sponsored-carry.mjs';

const read = name => readFileSync(new URL(name, import.meta.url), 'utf8');
const CLAIM = `bafyrei${'c'.repeat(52)}`;
const JOB = { project: 'tool', commit: 'c'.repeat(40), ref: 'refs/heads/self/one', sourceRef: 'refs/heads/self/one', closure: 'a'.repeat(64),
  execRootCommit: 'd'.repeat(40), claim: CLAIM };
const IMAGE = `docker.io/library/rust@${ENVIRONMENT}`;
const ended = (exitCode, more = {}, pod = {}) => ({
  phase: exitCode === 0 ? 'Succeeded' : 'Failed', ...pod,
  containerStatuses: [{ name: 'gate', restartCount: 0, imageID: IMAGE, state: { terminated: { exitCode, reason: exitCode === 0 ? 'Completed' : 'Error', ...more } } }],
});

/** A cluster of one namespace. `ends[kind]` is the status a pod of that kind shows from its second reading on. */
function cluster({ ends = {}, log, before } = {}) {
  const pods = new Map();
  const asked = [];
  const said = [];
  let uid = 0;
  const answer = (status, body) => ({ status, text: typeof body === 'string' ? body : JSON.stringify(body) });
  const api = async (method, path, body) => {
    asked.push(`${method} ${path.replace(/^.*\/pods/, 'pods').replace(/gate-[a-z2-7]+-/, '')}`);
    const early = before?.(method, path, pods);
    if (early) return early;
    const [, name, rest] = /\/pods(?:\/([^/?]+))?(\/log)?/.exec(path);
    if (method === 'POST') {
      if (pods.has(body.metadata.name)) return answer(409, {});
      const pod = { ...body, metadata: { ...body.metadata, uid: `u${++uid}`, creationTimestamp: new Date().toISOString() }, status: { phase: 'Pending' }, reads: 0 };
      pods.set(body.metadata.name, pod);
      return answer(201, pod);
    }
    if (!name) return answer(200, { items: [...pods.values()] });
    const pod = pods.get(name);
    if (!pod) return answer(404, {});
    if (method === 'DELETE') { pods.delete(name); return answer(200, {}); }
    const kind = pod.metadata.labels['gate-worker/kind'];
    if (rest) return answer(200, log ?? `[gate-worker] computing\n${MEASURED}${JSON.stringify({ execRootCommit: JOB.execRootCommit, gateChanged: false, material: material('tool') })}\n`);
    if (++pod.reads > 1) pod.status = ends[kind] ?? ended(0);
    return answer(200, pod);
  };
  return { api, pods, asked, said, adapter: podAdapter({ api, everyMs: 1, offered: ['tool'], misses: 3, say: line => said.push(line) }) };
}

test('only the worker\'s own two codes are a verdict, and no outcome but passed exits 0', () => {
  assert.deepEqual([verdictOf(EXITS.passed), verdictOf(EXITS.failed), verdictOf(EXITS.none)], ['green', 'red', null]);
  for (const outcome of [...Object.keys(OUTCOMES), null, undefined, 'passed ']) {
    assert.equal(exitOf({ outcome, recipeExit: 0 }), outcome === 'passed' ? EXITS.passed : EXITS.none, String(outcome));
    assert.equal(exitOf({ outcome, recipeExit: 101 }), outcome === 'failed' ? EXITS.failed : EXITS.none, String(outcome));
  }
  assert.equal(exitOf(), EXITS.none);
  // A red has to be the recipe's own, and say something about the code: the rule verdictOf has for an exit.
  assert.equal(exitOf({ outcome: 'failed', reason: 'STYLE_FAILED', recipeExit: null }), EXITS.none);
  for (let recipeExit = 1; recipeExit <= 255; recipeExit++) {
    assert.equal(exitOf({ outcome: 'failed', recipeExit }), verdictOf(recipeExit) === 'red' ? EXITS.failed : EXITS.none, String(recipeExit));
  }
  assert.equal(exitOf({ outcome: 'failed', recipeExit: 101 }, false), EXITS.none, 'perhaps a memory kill that nobody saw');
  assert.equal(exitOf({ outcome: 'passed', recipeExit: 0 }, false), EXITS.passed);
  // What node itself exits with is never the code of a red.
  assert.ok(EXITS.failed > 14);
});

test('the worker\'s own process ends with no verdict when it cannot begin, in both modes', t => {
  const out = mkdtempSync(join(tmpdir(), 'gate-worker-pod-'));
  t.after(() => rmSync(out, { recursive: true, force: true }));
  const worker = fileURLToPath(new URL('./gate-worker/worker.mjs', import.meta.url));
  for (const mode of ['verdict', 'measure']) {
    const ran = spawnSync(process.execPath, [worker, mode], { env: { PATH: process.env.PATH, WORKER_OUT: join(out, mode) }, encoding: 'utf8' });
    assert.equal(ran.status, EXITS.none, ran.stderr);
    assert.doesNotMatch(ran.stdout, new RegExp(`^${MEASURED}`, 'm'));
  }
});

test('the exit comes from the gate container\'s status, and a pod that was taken away has none', () => {
  const pod = (status, metadata = {}) => ({ metadata, status });
  const end = (...args) => endOf(pod(ended(...args)));
  assert.deepEqual(end(0), { ended: 'exited', exitCode: 0, environment: ENVIRONMENT });
  assert.deepEqual(end(EXITS.failed), { ended: 'exited', exitCode: EXITS.failed, environment: ENVIRONMENT });
  for (const code of [1, 2, 13, 101, EXITS.none, 126, 137, 143]) assert.equal(end(code).ended, 'Error', String(code));
  assert.equal(end(0, { reason: 'OOMKilled' }).ended, 'OOMKilled');
  assert.equal(end(EXITS.failed, { signal: 9 }).ended, 'Error');
  for (const reason of ['DeadlineExceeded', 'Evicted', 'Preempting']) assert.equal(end(0, {}, { reason }).ended, reason);
  assert.equal(end(0, {}, { conditions: [{ type: 'DisruptionTarget', status: 'True', reason: 'PreemptionByScheduler' }] }).ended, 'PreemptionByScheduler');
  assert.equal(endOf(pod(ended(0), { deletionTimestamp: 'now' })).ended, 'Deleted');
  const again = pod(ended(0));
  again.status.containerStatuses[0].restartCount = 1;
  assert.notEqual(endOf(again).ended, 'exited');
  // Another container's exit is not the gate's.
  const other = pod(ended(0));
  other.status.containerStatuses[0].name = 'sidecar';
  assert.deepEqual(endOf(other), { ended: 'never-started', exitCode: null, environment: null });
  assert.equal(endOf(pod({ phase: 'Running', containerStatuses: [{ name: 'gate', state: { running: {} } }] })), null);
  assert.equal(endOf(pod({ phase: 'Pending' })), null);
});

test('both pods are bounded, hold no credential, and run the worker as their first process from the pinned commit', () => {
  for (const [kind, command] of [['measure', 'measure'], ['gate', 'verdict']]) {
    const { metadata, spec } = podOf(JOB, kind);
    assert.equal(metadata.namespace, NAMESPACE);
    assert.match(metadata.name, /^[a-z0-9-]{1,63}$/);
    assert.deepEqual([spec.automountServiceAccountToken, spec.enableServiceLinks, spec.restartPolicy], [false, false, 'Never']);
    for (const key of ['serviceAccountName', 'serviceAccount', 'hostNetwork', 'hostPID', 'hostIPC', 'imagePullSecrets', 'shareProcessNamespace', 'tolerations']) {
      assert.equal(spec[key], undefined, key);
    }
    for (const volume of spec.volumes) assert.ok(volume.emptyDir.sizeLimit, volume.name);
    for (const box of [...spec.initContainers, ...spec.containers]) {
      assert.match(box.image, /@sha256:[0-9a-f]{64}$/);
      assert.deepEqual([box.securityContext.privileged, box.securityContext.allowPrivilegeEscalation], [false, false]);
      assert.deepEqual([box.securityContext.capabilities.drop, box.securityContext.seccompProfile.type], [['ALL'], 'RuntimeDefault']);
      for (const size of ['cpu', 'memory', 'ephemeral-storage']) assert.ok(box.resources.limits[size] && box.resources.requests[size]);
    }
    assert.equal(spec.containers.length, 1, 'nothing runs beside the candidate');
    const [gate] = spec.containers;
    assert.deepEqual(gate.command, ['/node/node', 'genesis/orchestrator/gate-worker/worker.mjs', command]);
    // The programs are fetched from the forge by the pinned commit, never the candidate's.
    const programs = spec.initContainers.find(one => one.name === 'programs');
    const fetched = Object.fromEntries(programs.env.map(({ name, value }) => [name, value]));
    assert.deepEqual([fetched.EXEC_ROOT, fetched.FORGE], [JOB.execRootCommit, 'https://github.com/ethosengine/elohim.git']);
    assert.match(programs.command[2], /fetch [^;]*"\$FORGE" "\$EXEC_ROOT"; git checkout -q --detach FETCH_HEAD; test "\$\(git rev-parse HEAD\)" = "\$EXEC_ROOT"$/);
    assert.ok(!JSON.stringify(programs).includes(JOB.commit));
    // No part of a request is part of a script.
    const scripts = JSON.stringify([...spec.initContainers, gate].map(box => box.command));
    for (const value of Object.values(JOB)) assert.ok(!scripts.includes(value), value);
    const env = Object.fromEntries(gate.env.map(({ name, value }) => [name, value]));
    const { reason, fields } = readRequest(env, { tool: {} });
    assert.equal(reason, null, 'the worker takes this request');
    assert.deepEqual([fields.commit, fields.closure, fields.gitRef, fields.definition], [JOB.commit, JOB.closure, JOB.sourceRef, JOB.execRootCommit]);
  }
  assert.throws(() => podName('../x', 'gate'), /no CID/);
});

test('the gate pod has the size, images and walls of the Jenkins job\'s pod', () => {
  const source = read('./gate-worker/Jenkinsfile');
  const size = /def gateSize\(\) \{\s+return '(.*)'\s+\}/.exec(source)[1];
  const job = parse(source.slice(source.indexOf('def gatePod(')).split("'''")[1].replace('GATE_SIZE', size)).spec;
  const own = podOf(JOB, 'gate').spec;
  const box = (spec, name) => [...spec.initContainers, ...spec.containers].find(one => one.name === name);
  for (const key of ['nodeSelector', 'priorityClassName', 'activeDeadlineSeconds', 'terminationGracePeriodSeconds']) assert.deepEqual(own[key], job[key], key);
  for (const key of ['image', 'resources', 'securityContext']) assert.deepEqual(box(own, 'gate')[key], box(job, 'gate')[key], key);
  assert.equal(box(own, 'node').image, box(job, 'node').image);
  const closed = /WORKER_CLOSED=([\s\S]*?)"WORKER_OUT/.exec(source)[1].match(/[\w.-]+:\d+/g);
  assert.deepEqual(box(own, 'gate').env.find(one => one.name === 'WORKER_CLOSED').value.split(','), closed);
});

test('the supervisor may manage pods in that one namespace and read their logs, and the worker\'s side cannot use its account', () => {
  const [, , space, account, role, binding] = parseAllDocuments(read('./gate-worker/supervisor.yaml')).map(part => part.toJS());
  assert.deepEqual(role.rules, [
    { apiGroups: [''], resources: ['pods'], verbs: ['create', 'delete', 'get', 'list'] },
    { apiGroups: [''], resources: ['pods/log'], verbs: ['get'] },
  ]);
  assert.deepEqual([role.metadata.namespace, binding.metadata.namespace], [NAMESPACE, NAMESPACE]);
  assert.deepEqual([role.kind, binding.roleRef.kind, binding.roleRef.name], ['Role', 'Role', role.metadata.name]);
  assert.deepEqual(binding.subjects, [{ kind: 'ServiceAccount', name: account.metadata.name, namespace: space.metadata.name }]);
  assert.equal(account.metadata.namespace, space.metadata.name);
  assert.notEqual(space.metadata.name, NAMESPACE);
});

test('the signed run\'s pods have a namespace that Jenkins has no right in and no way to, behind the same network policy', () => {
  const documents = name => parseAllDocuments(read(`./gate-worker/${name}`)).map(part => part.toJS());
  const [space, policy] = documents('supervisor.yaml');
  const [jobSpace, jobPolicy] = documents('network.yaml');
  assert.deepEqual([space.metadata.name, policy.metadata.namespace], [NAMESPACE, NAMESPACE]);
  assert.deepEqual(space.metadata.labels, jobSpace.metadata.labels);
  for (const part of documents('rights.yaml')) assert.ok(![NAMESPACE, 'gate-supervisor'].includes(part.metadata.namespace), part.kind);
  const toJenkins = rule => rule.to.some(to => to.namespaceSelector?.matchLabels['kubernetes.io/metadata.name'] === 'jenkins');
  assert.equal(jobPolicy.spec.egress.filter(toJenkins).length, 1);
  assert.deepEqual(policy.spec, { ...jobPolicy.spec, egress: jobPolicy.spec.egress.filter(rule => !toJenkins(rule)) });
});

test('every offered gate is measured with the pinned compiler, so a commit\'s own toolchain file names no program to run', () => {
  const { gates } = JSON.parse(read('./gate-worker/gates.json'));
  const registry = loadGateRegistry(fileURLToPath(new URL('../..', import.meta.url)));
  for (const name of Object.keys(gates)) {
    // As read-key.mjs runs rustc: the gate's environment, and the cargo settings in it on top.
    const env = gateChildEnv(registry.get(name), {}, undefined, { warn() {} });
    assert.match({ ...env, ...JSON.parse(env.GATE_CARGO_ENV || '{}') }.RUSTUP_TOOLCHAIN ?? '', /^\d+\.\d+\.\d+$/, name);
  }
});

test('under the real supervisor a pass and a red come back signed, each after its own measurement', async t => {
  for (const exitCode of [EXITS.passed, EXITS.failed]) {
    const kube = cluster({ ends: { gate: ended(exitCode) } });
    const fixture = carry(t, { adapter: kube.adapter });
    const answer = await fixture.run();
    assert.deepEqual([answer.state, answer.exitStatus], ['returned', exitCode], answer.why);
    const record = fixture.record(answer.return);
    assert.deepEqual([record.exitObservedBy, record.environment, record.gateChanged], ['container-runtime', ENVIRONMENT, false]);
    assert.match(record.worker.runId, /^gate-[a-z2-7]{24}-gate:u2$/);
    assert.equal(kube.pods.size, 0, 'nothing is left in the cluster');
    assert.deepEqual(kube.asked.filter(line => !line.startsWith('GET pods/')), ['GET pods', 'POST pods', 'DELETE pods/measure', 'POST pods', 'DELETE pods/gate']);
  }
});

test('a pod that ends any other way releases the claim, and its pods are removed', async t => {
  const cases = [
    { ends: { gate: ended(EXITS.none) } },
    { ends: { gate: ended(0, { reason: 'OOMKilled' }) } },
    { ends: { gate: ended(EXITS.failed, {}, { reason: 'Evicted' }) } },
    { ends: { gate: { phase: 'Failed', reason: 'DeadlineExceeded' } } },
    { ends: { measure: ended(EXITS.none) }, unmeasured: true },
    { log: 'nothing\n', unmeasured: true },
    { log: `${MEASURED}{}\n${MEASURED}{}\n`, unmeasured: true },
    { log: `${MEASURED}${JSON.stringify({ execRootCommit: JOB.execRootCommit, gateChanged: false, material: material('other') })}\n`, unmeasured: true },
  ];
  for (const { unmeasured, ...given } of cases) {
    const kube = cluster(given);
    const fixture = carry(t, { adapter: kube.adapter });
    const answer = await fixture.run();
    assert.equal(answer.state, 'released', JSON.stringify(given));
    assert.deepEqual(fixture.kinds(), ['claim', 'release']);
    assert.equal(kube.pods.size, 0);
    assert.equal(kube.asked.filter(line => line.startsWith('POST')).length, unmeasured ? 1 : 2, 'no gate starts unmeasured');
  }
});

test('a change that only the worker\'s list knows is returned and marked, never released', async t => {
  const page = 'genesis/orchestrator/gate-worker/README.md';
  assert.ok(mayChangeGate(page, isSiblingGovernancePath) && !isSiblingGovernancePath(page), 'the two lists differ on this path');
  const log = gateChanged => `${MEASURED}${JSON.stringify({ execRootCommit: JOB.execRootCommit, gateChanged, material: material('tool') })}\n`;
  for (const [worker, supervisor] of [[true, false], [false, true], [true, true], [false, false]]) {
    const fixture = carry(t, { adapter: cluster({ log: log(worker) }).adapter });
    const answer = await fixture.run({ gateChange: () => supervisor });
    assert.equal(answer.state, 'returned', answer.why);
    assert.equal(fixture.record(answer.return).gateChanged, worker || supervisor);
    assert.equal(fixture.readCid(answer.return).state, worker || supervisor ? 'unusable' : 'green');
  }
});

test('a pod that is still being started when the claim ends is removed, and none is started after it', async () => {
  let arrive;
  const late = new Promise(ready => { arrive = ready; });
  const kube = cluster();
  const slow = podAdapter({ api: async (...call) => { if (call[0] === 'POST') await late; return kube.api(...call); }, everyMs: 1, offered: ['tool'] });
  const launched = slow.launch(JOB);
  const stopped = slow.stop({ claim: CLAIM, runId: null });
  arrive();
  await Promise.all([launched, stopped]);
  assert.equal(kube.pods.size, 0);
  await assert.rejects(slow.launch(JOB), /the claim is over/);
  assert.equal(kube.pods.size, 0);
});

test('the quota lets one pod run: a refusal is asked again, and a lasting one ends the run', async () => {
  const quota = parseAllDocuments(read('./gate-worker/supervisor.yaml')).map(part => part.toJS()).find(part => part.kind === 'ResourceQuota');
  assert.deepEqual([quota.metadata.namespace, quota.spec.hard], [NAMESPACE, { pods: '1' }]);
  let refusals = 2;
  const before = method => (method === 'POST' && refusals-- > 0 ? { status: 403, text: '' } : undefined);
  const kube = cluster({ before });
  await kube.adapter.launch(JOB);
  assert.equal(kube.pods.size, 1);
  refusals = Infinity;
  await assert.rejects(cluster({ before }).adapter.launch(JOB), /403/);
});

test('a few unanswered readings are borne; a pod that vanished or was replaced is no verdict', async () => {
  let down = 2;
  const flaky = cluster({ before: (method, path) => { if (method === 'GET' && down-- > 0) throw new Error('reset'); } });
  const { runId } = await flaky.adapter.launch(JOB);
  assert.equal((await flaky.adapter.outcome({ runId })).ended, 'exited');

  const silent = cluster({ before: method => { if (method === 'GET') throw new Error('reset'); } });
  await assert.rejects(silent.adapter.outcome(await silent.adapter.launch(JOB)), /reset/);

  const gone = cluster();
  const lost = await gone.adapter.launch(JOB);
  gone.pods.clear();
  await assert.rejects(gone.adapter.outcome(lost), /404/);

  const swapped = cluster();
  const first = await swapped.adapter.launch(JOB);
  swapped.pods.clear();
  await swapped.adapter.launch(JOB);
  await assert.rejects(swapped.adapter.outcome(first), /another pod/);
});

test('a run without a verdict leaves the worker\'s last words, as plain text', async () => {
  const words = '[gate-worker] not-started (NETWORK_OPEN)';
  const kube = cluster({ ends: { gate: ended(EXITS.none) }, log: `| candidate text\n${words}\u001b[2J\n` });
  await kube.adapter.outcome(await kube.adapter.launch(JOB));
  assert.deepEqual(kube.said.slice(1), [`  ${words}?[2J`]);
});

test('a stop removes both pods, tries again, and one refusal does not keep the other', async () => {
  let refused = 0;
  const kube = cluster({ before: (method, path) => (method === 'DELETE' && path.endsWith('-measure') && ++refused ? { status: 500, text: '' } : undefined) });
  await kube.adapter.launch(JOB);
  await kube.adapter.stop({ claim: CLAIM, runId: null });
  assert.deepEqual([kube.pods.size, refused], [0, 2]);
  assert.match(kube.said.join('\n'), /not removed: the cluster answered 500/);
});

test('one run at a time, and only a gate that is offered', async () => {
  const kube = cluster();
  assert.deepEqual(await kube.adapter.admit(JOB), { admitted: true });
  assert.equal((await kube.adapter.admit({ ...JOB, project: 'other' })).admitted, false);
  await kube.adapter.launch(JOB);
  assert.deepEqual(await kube.adapter.admit(JOB), { admitted: false, reason: 'another run is going' });
  for (const pod of kube.pods.values()) pod.status = ended(EXITS.none);
  assert.deepEqual(await kube.adapter.admit(JOB), { admitted: true }, 'a finished pod holds no room');
  assert.equal(kube.pods.size, 1, 'a younger pod may still be read by its supervisor');
  for (const pod of kube.pods.values()) Object.assign(pod, { status: { phase: 'Pending' } }).metadata.creationTimestamp = new Date(Date.now() - 4 * 3600_000).toISOString();
  assert.deepEqual(await kube.adapter.admit(JOB), { admitted: true }, 'and does not count as a run');
  assert.equal(kube.pods.size, 0, 'what a dead supervisor left is removed');
});

test('the cluster is asked with the token of the moment, and nowhere but inside a pod', async t => {
  const files = mkdtempSync(join(tmpdir(), 'gate-worker-pod-'));
  const seen = [];
  const server = createServer((call, reply) => { seen.push([call.method, call.url, call.headers.authorization]); reply.end('{}'); }).listen(0, '127.0.0.1');
  t.after(() => { server.close(); rmSync(files, { recursive: true, force: true }); });
  await new Promise(ready => server.once('listening', ready));
  writeFileSync(join(files, 'ca.crt'), '');
  const env = { KUBERNETES_SERVICE_HOST: '127.0.0.1', KUBERNETES_SERVICE_PORT_HTTPS: server.address().port };
  const ask = inCluster({ env, files, send: request });
  for (const token of ['one', 'two']) {
    writeFileSync(join(files, 'token'), `${token}\n`);
    assert.deepEqual(await ask('GET', '/x'), { status: 200, text: '{}' });
  }
  assert.deepEqual(seen, [['GET', '/x', 'Bearer one'], ['GET', '/x', 'Bearer two']]);
  await assert.rejects(inCluster({ env: {}, files })('GET', '/x'), /no pod/);
});
