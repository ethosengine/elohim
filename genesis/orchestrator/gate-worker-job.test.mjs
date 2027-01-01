// The gate worker's Jenkins adapter (gate-worker/Jenkinsfile): its pods as parsed YAML, and its methods
// under GroovyShell with mocked pipeline steps. A real pod, its security context, an abort and the job's
// own configuration are not proven here.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { parse, parseAllDocuments } from 'yaml';
import { OUTCOMES, readClosed } from './gate-worker/worker.mjs';

const read = name => readFileSync(new URL(name, import.meta.url), 'utf8');
const source = read('./gate-worker/Jenkinsfile');
const code = source.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');
const methods = source.slice(source.indexOf('\ndef gatePod('), source.indexOf('\npipeline {'));
const pod = name => parse(source.slice(source.indexOf(`def ${name}(`)).split("'''")[1]);
const containers = spec => [...(spec.initContainers ?? []), ...spec.containers];

test('no pod carries a token, a secret, the host, a privilege or an unpinned image, and every container is bounded', () => {
  for (const name of ['gatePod', 'recordPod']) {
    const { spec } = pod(name);
    assert.equal(spec.automountServiceAccountToken, false);
    assert.equal(spec.enableServiceLinks, false);
    assert.equal(spec.restartPolicy, 'Never');
    for (const key of ['serviceAccount', 'serviceAccountName', 'hostNetwork', 'hostPID', 'hostIPC', 'imagePullSecrets', 'shareProcessNamespace']) {
      assert.equal(spec[key], undefined, key);
    }
    for (const volume of spec.volumes ?? []) {
      assert.deepEqual(Object.keys(volume).sort(), ['emptyDir', 'name'], 'only empty volumes');
      assert.ok(volume.emptyDir.sizeLimit, volume.name);
    }
    for (const box of containers(spec)) {
      for (const size of ['cpu', 'memory', 'ephemeral-storage']) {
        assert.ok(box.resources.limits[size] && box.resources.requests[size], `${box.name} ${size}`);
      }
      // Jenkins runs commands by bare name as the gate container's root, so its search path is the pod's own.
      const path = '/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin';
      assert.deepEqual(box.env, box.name === 'gate' ? [{ name: 'PATH', value: path }] : undefined);
      assert.equal(box.envFrom, undefined);
      // The agent container's image and connection are the Kubernetes plugin's own.
      if (box.name === 'jnlp') continue;
      assert.match(box.image, /@sha256:[0-9a-f]{64}$/);
      assert.equal(box.securityContext.privileged, false);
      assert.equal(box.securityContext.allowPrivilegeEscalation, false);
      assert.deepEqual(box.securityContext.capabilities.drop, ['ALL']);
      assert.equal(box.securityContext.seccompProfile.type, 'RuntimeDefault');
      if (box.name !== 'gate') assert.deepEqual([box.securityContext.runAsUser > 0, box.securityContext.capabilities.add], [true, undefined], box.name);
    }
  }
  const gate = pod('gatePod').spec.containers.find(box => box.name === 'gate');
  assert.deepEqual(gate.securityContext.capabilities.add, ['SETUID', 'SETGID', 'KILL', 'DAC_OVERRIDE']);
  assert.deepEqual(gate.volumeMounts.find(mount => mount.name === 'node'), { name: 'node', mountPath: '/node', readOnly: true });
  const sharers = containers(pod('gatePod').spec).filter(box => box.volumeMounts?.some(mount => mount.name === 'candidate'));
  assert.deepEqual(sharers.map(box => box.name), ['gate'], 'no other container sees the candidate\'s volume');
});

test('the gate pod lives in a namespace that reaches the controller and public addresses only', () => {
  const [space, policy] = parseAllDocuments(read('./gate-worker/network.yaml')).map(part => part.toJS());
  assert.match(code, new RegExp(`namespace '${space.metadata.name}'\\s+yaml gatePod\\(\\)`));
  assert.equal(policy.metadata.namespace, space.metadata.name);
  assert.deepEqual([policy.spec.podSelector, policy.spec.policyTypes, policy.spec.ingress], [{}, ['Ingress', 'Egress'], []]);
  const blocks = policy.spec.egress.flatMap(rule => rule.to.filter(to => to.ipBlock));
  assert.equal(blocks.length, 1);
  for (const range of ['10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.0.0/16', '100.64.0.0/10']) {
    assert.ok(blocks[0].ipBlock.except.includes(range), range);
  }
  for (const rule of policy.spec.egress) assert.ok(rule.to.length && rule.ports.length, 'no rule is open to all');
  const spaces = policy.spec.egress.flatMap(rule => rule.to).flatMap(to => to.namespaceSelector?.matchLabels['kubernetes.io/metadata.name'] ?? []);
  assert.deepEqual(spaces, ['kube-system', 'jenkins']);
});

test('the tools unpack for a root that may not change owners', () => {
  // Found in a container of this shape: tar as root restores an archive's owner and fails without CHOWN.
  const unpacks = read('./scripts/gate-tools.sh').match(/^\s*tar .*$/gm);
  assert.equal(unpacks.length, 2);
  for (const line of unpacks) assert.match(line, / --no-same-owner /);
});

test('the images are the versions the repository pins', () => {
  const image = name => containers(pod('gatePod').spec).find(box => box.name === name).image;
  assert.match(image('node'), new RegExp(`/node:${read('../../.nvmrc').trim().replaceAll('.', '\\.')}-`));
  assert.equal(containers(pod('recordPod').spec).find(box => box.name === 'node').image, image('node'));
  const observed = /^FROM (rust:\S+)/m.exec(read('./scripts/doorway-gate-observation.Dockerfile'))[1];
  assert.equal(image('gate'), 'docker.io/library/' + observed);
});

test('the definition asks for no credential, starts from nothing but a person, and puts no request in a script', () => {
  assert.doesNotMatch(code, /credentials|withVault|sshagent|docker\.sock|hostPath|secret|triggers|cron|pollSCM|<<|httpRequest|build job|load /i);
  assert.match(code, /disableConcurrentBuilds\(\)/);
  const scripts = [...code.matchAll(/\bsh\b[^\n]*/g)].map(m => m[0]);
  assert.deepEqual(scripts, [
    "sh '/node/node genesis/orchestrator/gate-worker/worker.mjs run'",
    `sh 'node genesis/orchestrator/gate-worker/worker.mjs record "$WORKER_LOST_AS"'`,
  ]);
  // The checkout is the job's own. No parameter names a branch, a commit or a script to load.
  assert.equal((code.match(/checkout /g) ?? []).length, (code.match(/checkout scm\n/g) ?? []).length);
  const named = [...code.matchAll(/params\.(\w+)/g)].map(m => m[1]);
  assert.deepEqual(named, ['PROJECT', 'COMMIT', 'CLOSURE', 'GIT_REF', 'EVENT']);
  for (const name of named) assert.match(code, new RegExp(`string\\(name: '${name}', defaultValue: ''`));
});

test('no build manifest names the job, so the orchestrator cannot start it', () => {
  for (const name of ['./build-manifest.json', './pipeline-list.json']) assert.doesNotMatch(read(name), /gate-worker/);
});

test('each limit ends before the one outside it, so only the worker ever says timed-out', () => {
  const minutes = [...code.matchAll(/timeout\(time: (\d+), unit: 'MINUTES'\)/g)].map(m => Number(m[1]));
  const [lost, whole, stage] = minutes;
  assert.equal(minutes.length, 3);
  const beforeGate = Number(/\ball: (\d+) \}/.exec(read('./gate-worker/worker.mjs'))[1]) / 60;
  const gates = Object.values(JSON.parse(read('./gate-worker/gates.json')).gates).map(gate => gate.limitMinutes);
  assert.ok(beforeGate + Math.max(...gates) + 5 < stage, 'room for the pod to start');
  assert.ok(stage < pod('gatePod').spec.activeDeadlineSeconds / 60);
  assert.ok(stage + lost < whole);
  assert.ok(pod('recordPod').spec.activeDeadlineSeconds / 60 < lost);
});

test('one archive and one result, whether the gate passed, failed, was aborted or its pod was lost', t => {
  const cwd = mkdtempSync(join(tmpdir(), 'gate-worker-job-'));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  writeFileSync(join(cwd, 'methods.groovy'), methods);
  writeFileSync(join(cwd, 'outcomes'), Object.keys(OUTCOMES).join('\n'));
  writeFileSync(join(cwd, 'mock.groovy'), `
    // written: what the worker leaves in the gate pod. fails: what its step throws. lostPod: no pod at all.
    def run = { Map how ->
      def seen = [archived: [], pods: 0, env: [], scripts: []]
      def files = [:]
      def build = new Expando(result: null, description: null)
      def env = new Expando(JOB_NAME: 'gate-worker', BUILD_NUMBER: '7', WORKSPACE: '/ws', WORKER_ACCEPTED: how.accepted == false ? null : 'true')
      def binding = new Binding([env: env, currentBuild: build, POD_LABEL: 'x',
        params: how.params == null ? [PROJECT: 'doorway', COMMIT: 'c' * 300, CLOSURE: 'k', GIT_REF: '\$(touch x)', EVENT: 'e' * 300] : how.params,
        scm: 'dev', checkout: { from -> assert from == 'dev'; [GIT_COMMIT: 'd' * 40] },
        withEnv: { values, body -> seen.env = values*.toString(); body() },
        container: { name, body -> body() }, timeout: { Map m, body -> body() },
        podTemplate: { Map m, body -> seen.pods++; files.clear(); if (how.noSecondPod) throw new IOException('no node'); body() },
        node: { label, body -> body() }, echo: { },
        fileExists: { files.containsKey(it) },
        readJSON: { Map m -> [outcome: files[m.file]] },
        archiveArtifacts: { Map m -> seen.archived << [m.artifacts, files['gate-worker/result.json']]; assert m.followSymlinks == false },
        sh: { script ->
          seen.scripts << script
          if (script.contains(' record ')) {
            files['gate-worker/result.json'] = seen.env.find { it.startsWith('WORKER_LOST_AS=') }.substring(15)
            return
          }
          if (how.written) files['gate-worker/result.json'] = how.written
          if (how.fails) throw how.fails
        }])
      def shell = new GroovyShell(binding).evaluate(new File('methods.groovy').text + '\\nreturn this')
      seen.thrown = null
      if (!how.lostPod) try { shell.runGate() } catch (Exception e) { seen.thrown = e }
      shell.recordLostRun()
      seen.result = build.result
      seen.said = build.description
      seen
    }
    def kept = 'gate-worker/result.json,gate-worker/index.html,gate-worker/material.json'
    def results = [passed: 'SUCCESS', failed: 'FAILURE', 'closure-differs': 'NOT_BUILT', 'not-started': 'NOT_BUILT',
                   'timed-out': 'ABORTED', interrupted: 'ABORTED']
    assert results.keySet() == new File('outcomes').readLines().toSet()
    results.each { outcome, result ->
      def seen = run(written: outcome)
      assert [seen.archived, seen.pods, seen.result, seen.said] == [[[kept, outcome]], 0, result, outcome]
    }
    // An aborted step, or a lost agent, still archives what the worker left, and stays an abort.
    def abort = new Exception('FlowInterruptedException')
    def seen = run(written: 'interrupted', fails: abort)
    assert seen.thrown.is(abort) && seen.archived == [[kept, 'interrupted']] && seen.pods == 0 && seen.result == 'ABORTED'
    // The pod went away with its record, or never came: the other pod writes the one record.
    seen = run(fails: new IOException('pod deleted'))
    assert [seen.archived, seen.pods, seen.result] == [[[kept, 'interrupted']], 1, 'ABORTED']
    seen = run(lostPod: true)
    assert [seen.archived, seen.pods, seen.result] == [[[kept, 'not-started']], 1, 'NOT_BUILT']
    // Nothing could write one: a fixed word, no archive, and no green.
    seen = run(lostPod: true, noSecondPod: true)
    assert [seen.archived, seen.result, seen.said] == [[], 'NOT_BUILT', 'not-started']
    // A word the worker does not have is never shown, and a refused definition asks for no pod.
    seen = run(written: '<b>passed</b>')
    assert [seen.result, seen.said] == ['ABORTED', 'no usable record']
    seen = run(accepted: false, lostPod: true)
    assert [seen.archived, seen.pods] == [[], 0]
    // The request travels as bounded variables. The sponsor and the provider are the job's own words.
    seen = run(written: 'passed')
    assert seen.env.contains('WORKER_COMMIT=' + 'c' * 200) && seen.env.contains('WORKER_GIT_REF=\$(touch x)')
    assert seen.env.contains('WORKER_EVENT=' + 'e' * 200)
    assert seen.env.containsAll(['WORKER_PROVIDER=jenkins', 'WORKER_SPONSOR=human:matthew', 'WORKER_RUN_ID=gate-worker#7',
      'WORKER_SOURCE_REF=refs/heads/dev', 'WORKER_DEFINITION=' + 'd' * 40, 'WORKER_OUT=/ws/gate-worker'])
    assert seen.scripts.every { !it.contains('touch') }
    println 'closed ' + seen.env.find { it.startsWith('WORKER_CLOSED=') }.substring(14)
    // The first build of a new job has no parameters yet.
    assert run(written: 'not-started', params: [:]).env.containsAll(['WORKER_PROJECT=', 'WORKER_EVENT='])
  `);
  const groovy = fileURLToPath(new URL('./node_modules/npm-groovy-lint/lib/java/groovy/lib/*', import.meta.url));
  const java = spawnSync('java', ['-cp', groovy, 'groovy.ui.GroovyMain', 'mock.groovy'], { cwd, encoding: 'utf8' });
  assert.equal(java.status, 0, java.stderr + java.error);
  const closed = readClosed(/^closed (.*)$/m.exec(java.stdout)[1]);
  assert.ok(closed.includes('kubernetes.default.svc.cluster.local:443') && closed.some(one => one.includes('.elohim-alpha.')), java.stdout);
});

test('a multibranch run, whose definition could be the candidate\'s, is refused before any pod', () => {
  const stages = code.slice(code.indexOf('stages {'));
  const refusal = stages.slice(0, stages.indexOf("stage('Gate')"));
  assert.match(refusal, /if \(env\.BRANCH_NAME \|\| env\.CHANGE_ID\) \{\s+currentBuild\.result = 'NOT_BUILT'\s+error\(/);
  assert.match(code, /pipeline \{\s+agent none/);
});
