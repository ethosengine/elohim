// The Kubernetes half of a signed gate run: what ../scripts/jenkins-supervisor.mjs calls its `adapter`.
//
// It starts two pods for one miss, one after the other, both in the namespace `gate-signed`:
//   measure   runs `worker.mjs measure`: the closure key and its material, by dev's programs, over the candidate
//             as data. None of the candidate's own programs runs in it, so its log is the worker's.
//   gate      runs `worker.mjs verdict`: the same preparation again, then the gate as another user. The worker is the
//             container's first process, and the exit is read from the pod's status, which the candidate cannot write.
// Two pods, because the supervisor decides between them: it hashes the material itself and reads the grant again
// before any program of the candidate starts.
//
// A pass is exit 0 and a red is the worker's own code (worker.mjs EXITS). Every other way for a pod to end is no
// verdict: displaced, out of memory, out of time, a program that could not start.
//
// The namespace is not the Jenkins job's. Jenkins may enter the pods of `gate-worker`, and whoever enters a pod as its
// root can replace what the worker runs, so an exit read there would be Jenkins' word.
//
// It needs to create, read, list and delete pods and read their logs in that one namespace (supervisor.yaml).
// It never enters a pod. It is handed no signing key and holds none.
import { readFileSync } from 'node:fs';
import { request } from 'node:https';
import { setTimeout as sleep } from 'node:timers/promises';
import { EXITS, MEASURED } from './worker.mjs';

export const NAMESPACE = 'gate-signed';
const STALE_MS = 3 * 3600 * 1000; // longer than a claim lasts (jenkins-supervisor.mjs LIMIT_MS)
export const FORGE = 'https://github.com/ethosengine/elohim.git';
const NODE_IMAGE = 'docker.io/library/node:24.24.0-bookworm-slim@sha256:57701ab7c5e907b8a28c043c4ae5dad66156fc2016bc05602f07d688cf2c0202';
const GATE_IMAGE = 'docker.io/library/rust:1.100.0-bookworm@sha256:30a9c647e188457aac6e0bd3f9d73ae725dc3f36e57a2808ba3dde653c7c6db8';
const SEARCH_PATH = '/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin';
const CLOSED = ['kubernetes.default.svc.cluster.local:443', 'node:10250', 'node:16443', 'node:3478',
  'elohim-matthew-alpha.elohim-alpha.svc.cluster.local:8090', 'elohim-matthew-alpha-conductor.elohim-alpha.svc.cluster.local:4444'].join(',');

// The gate's size is the one measured for the Jenkins job (Jenkinsfile gateSize()); a test holds the two equal.
// Measuring compiles nothing. Its size is an estimate until a first run has been read.
const SHAPES = {
  measure: {
    command: 'measure', seconds: 1200, candidate: '6Gi',
    resources: { requests: { cpu: '500m', memory: '1Gi', 'ephemeral-storage': '5Gi' }, limits: { cpu: '2', memory: '2Gi', 'ephemeral-storage': '8Gi' } },
  },
  gate: {
    command: 'verdict', seconds: 4800, candidate: '18Gi',
    resources: { requests: { cpu: '500m', memory: '5Gi', 'ephemeral-storage': '10Gi' }, limits: { cpu: '4', memory: '8Gi', 'ephemeral-storage': '20Gi' } },
  },
};
const small = (memory, disk) => ({
  requests: { cpu: '100m', memory: '64Mi', 'ephemeral-storage': disk }, limits: { cpu: '1', memory, 'ephemeral-storage': disk },
});
const locked = (user, add) => ({
  runAsUser: user, privileged: false, allowPrivilegeEscalation: false,
  capabilities: { drop: ['ALL'], ...(add && { add }) }, seccompProfile: { type: 'RuntimeDefault' },
});
// The values arrive as variables, so no part of a request is ever part of a script's text.
const FETCH = 'set -eu; git init -q /programs/dev; cd /programs/dev; '
  + 'git fetch -q --depth 1 --no-tags --recurse-submodules=no "$FORGE" "$EXEC_ROOT"; git checkout -q --detach FETCH_HEAD; '
  + 'test "$(git rev-parse HEAD)" = "$EXEC_ROOT"';

/** The name both pods of a claim begin with. A claim is a CID: lower-case base32, so its end is a valid name. */
export function podName(claim, kind) {
  if (!/^[a-z2-7]{20,}$/.test(claim ?? '')) throw new Error('the claim is no CID');
  return `gate-${claim.slice(-24)}-${kind}`;
}

export function podOf(job, kind) {
  const shape = SHAPES[kind];
  const name = podName(job.claim, kind);
  const env = values => Object.entries(values).map(([key, value]) => ({ name: key, value }));
  const empty = (volume, sizeLimit) => ({ name: volume, emptyDir: { sizeLimit } });
  const mount = (volume, readOnly) => ({ name: volume, mountPath: `/${volume}`, ...(readOnly && { readOnly }) });
  return {
    apiVersion: 'v1', kind: 'Pod',
    metadata: { name, namespace: NAMESPACE, labels: { 'gate-worker/claim': job.claim.slice(-24), 'gate-worker/kind': kind } },
    spec: {
      automountServiceAccountToken: false, enableServiceLinks: false, restartPolicy: 'Never',
      activeDeadlineSeconds: shape.seconds, terminationGracePeriodSeconds: 5,
      priorityClassName: 'gate-worker', nodeSelector: { 'node-type': 'operations' },
      initContainers: [
        { name: 'node', image: NODE_IMAGE, command: ['cp', '/usr/local/bin/node', '/node/node'], securityContext: locked(1000),
          resources: small('256Mi', '256Mi'), volumeMounts: [mount('node')] },
        // dev's programs at the pinned commit. The worker checks again that they are that commit, and on dev.
        { name: 'programs', image: GATE_IMAGE, command: ['sh', '-c', FETCH], securityContext: locked(0),
          env: env({ PATH: SEARCH_PATH, HOME: '/tmp', GIT_TERMINAL_PROMPT: '0', GIT_CONFIG_NOSYSTEM: '1', FORGE, EXEC_ROOT: job.execRootCommit }),
          resources: small('1Gi', '2Gi'), volumeMounts: [mount('programs')] },
      ],
      containers: [{
        name: 'gate', image: GATE_IMAGE, workingDir: '/programs/dev',
        command: ['/node/node', 'genesis/orchestrator/gate-worker/worker.mjs', shape.command],
        env: [
          ...env({ PATH: SEARCH_PATH, WORKER_PROJECT: job.project, WORKER_COMMIT: job.commit, WORKER_CLOSURE: job.closure,
            WORKER_GIT_REF: job.sourceRef, WORKER_PROVIDER: 'kubernetes', WORKER_SPONSOR: 'supervisor:signed-return', WORKER_RUN_ID: name,
            WORKER_SOURCE_REF: 'refs/heads/dev', WORKER_DEFINITION: job.execRootCommit, WORKER_CLOSED: CLOSED, WORKER_OUT: '/record/out' }),
          { name: 'WORKER_NODE', valueFrom: { fieldRef: { fieldPath: 'status.hostIP' } } },
        ],
        securityContext: locked(0, ['SETUID', 'SETGID', 'KILL', 'DAC_OVERRIDE']), resources: shape.resources,
        volumeMounts: [mount('node', true), mount('programs'), mount('record'), mount('candidate')],
      }],
      volumes: [empty('node', '256Mi'), empty('programs', '2Gi'), empty('record', '64Mi'), empty('candidate', shape.candidate)],
    },
  };
}

/** The cluster's API from inside a pod. The token is read each time, because the cluster replaces it. */
export function inCluster({ env = process.env, files = '/var/run/secrets/kubernetes.io/serviceaccount', send = request } = {}) {
  return (method, path, body) => new Promise((done, failed) => {
    if (!env.KUBERNETES_SERVICE_HOST) throw new Error('this is no pod of the cluster');
    const call = send({
      host: env.KUBERNETES_SERVICE_HOST, port: env.KUBERNETES_SERVICE_PORT_HTTPS ?? 443, method, path, timeout: 20_000,
      ca: readFileSync(`${files}/ca.crt`),
      headers: { authorization: `Bearer ${readFileSync(`${files}/token`, 'utf8').trim()}`, ...(body && { 'content-type': 'application/json' }) },
    }, answer => {
      const parts = [];
      let size = 0;
      answer.on('data', part => {
        size += part.length;
        if (size > 4 * 1024 * 1024) call.destroy(new Error('the answer is too large'));
        else parts.push(part);
      });
      answer.on('end', () => done({ status: answer.statusCode, text: Buffer.concat(parts).toString() }));
      answer.on('error', failed);
    });
    call.on('timeout', () => call.destroy(new Error('the cluster did not answer')));
    call.on('error', failed);
    call.end(body && JSON.stringify(body));
  });
}

const digestOf = image => /(?:^|@)(sha256:[0-9a-f]{64})$/.exec(image ?? '')?.[1] ?? null;

/**
 * How the gate container of a finished pod ended, from the pod's status alone, or null while it has not.
 * `ended` is `exited` only for the worker's own two verdicts.
 */
export function endOf(pod) {
  const box = pod.status?.containerStatuses?.find(one => one.name === 'gate');
  const over = box?.state?.terminated;
  const finished = ['Succeeded', 'Failed'].includes(pod.status?.phase);
  if (!over) return finished ? { ended: pod.status.reason ?? 'never-started', exitCode: null, environment: null } : null;
  // A pod that is being taken away may still show an exit. What stopped it may also have stopped the gate.
  const taken = pod.status.reason ?? (pod.metadata.deletionTimestamp ? 'Deleted' : null)
    ?? pod.status.conditions?.find(one => one.type === 'DisruptionTarget' && one.status === 'True')?.reason;
  const own = !taken && !over.signal && box.restartCount === 0 && [EXITS.passed, EXITS.failed].includes(over.exitCode)
    && over.reason !== 'OOMKilled';
  return { ended: own ? 'exited' : taken ?? over.reason ?? 'no-verdict', exitCode: over.exitCode, environment: digestOf(box.imageID) };
}

export function podAdapter({ api = inCluster(), everyMs = 5000, offered = offeredGates(), misses = 60, tries = 6, say = line => console.error(`pod-adapter: ${line}`) } = {}) {
  const pods = `/api/v1/namespaces/${NAMESPACE}/pods`;
  const ask = async (method, path, body) => {
    const { status, text } = await api(method, path, body);
    if (status < 200 || status > 299) throw Object.assign(new Error(`the cluster answered ${status} to ${method}`), { status });
    return text;
  };
  const list = async (query = '') => JSON.parse(await ask('GET', `${pods}${query}`)).items;
  const starting = new Map(); // claim -> the start that has no answer yet
  const over = new Set(); // claims that were stopped: nothing may start for them any more
  // The quota counts a pod that has just ended for a moment longer, so a refusal (403) is asked again a few times.
  const create = async (job, kind) => {
    for (let refused = 0; ; await sleep(everyMs)) {
      if (over.has(job.claim)) throw new Error('the claim is over');
      try {
        return JSON.parse(await ask('POST', pods, podOf(job, kind))).metadata;
      } catch (error) {
        if (error.status !== 403 || ++refused >= tries) throw error;
      }
    }
  };
  const start = (job, kind) => {
    const answer = create(job, kind).finally(() => starting.delete(job.claim));
    starting.set(job.claim, answer);
    return answer;
  };
  const remove = async name => {
    try { await ask('DELETE', `${pods}/${name}`); } catch (error) { if (error.status !== 404) throw error; }
  };
  // Why a run gave no verdict, in the worker's last words. Only for a person: nothing is decided by this text.
  const tell = async name => {
    try {
      const log = await ask('GET', `${pods}/${name}/log?container=gate&tailLines=200`);
      const own = log.split('\n').filter(line => line.startsWith('[gate-worker] ')).slice(-5);
      for (const line of own) say(`  ${line.replace(/[^\x20-\x7e]/g, '?').slice(0, 300)}`);
    } catch { /* a pod that never began has no log */ }
  };
  // The same pod until it ends: a name can be used again, a uid cannot. Unanswered reads are borne for
  // some minutes, because a cluster that is being updated does not answer and the pod runs on.
  const finished = async (name, uid) => {
    for (let failed = 0; ; await sleep(everyMs)) {
      let pod;
      try {
        pod = JSON.parse(await ask('GET', `${pods}/${name}`));
        failed = 0;
      } catch (error) {
        if (error.status === 404 || ++failed >= misses) throw error;
        continue;
      }
      if (pod.metadata.uid !== uid) throw new Error('another pod has this name');
      const end = endOf(pod);
      if (end) {
        // The pod is removed soon after, so this line is what is left to look at.
        say(`${name} ${end.ended}, exit ${end.exitCode}`);
        if (end.ended !== 'exited') await tell(name);
        return end;
      }
    }
  };

  return {
    /** One run at a time: a second pod of this size would only wait beside the first. Two supervisors can both be
     * admitted here at once. The namespace's quota then refuses the second pod (supervisor.yaml). */
    async admit({ project }) {
      if (!offered.includes(project)) return { admitted: false, reason: 'the gate is not offered' };
      const found = await list();
      // What a supervisor that died left behind. Its claim is over, so nobody reads these pods any more.
      const stale = ({ metadata }) => Date.parse(metadata.creationTimestamp) < Date.now() - STALE_MS;
      for (const { metadata } of found.filter(stale)) await remove(metadata.name);
      const busy = found.some(pod => !stale(pod) && !['Succeeded', 'Failed'].includes(pod.status?.phase));
      return busy ? { admitted: false, reason: 'another run is going' } : { admitted: true };
    },
    async measure(job) {
      const { name, uid } = await start(job, 'measure');
      const end = await finished(name, uid);
      if (end.ended !== 'exited' || end.exitCode !== EXITS.passed) throw new Error(`the closure was not measured (${end.ended})`);
      const lines = (await ask('GET', `${pods}/${name}/log?container=gate`)).split('\n').filter(line => line.startsWith(MEASURED));
      if (lines.length !== 1) throw new Error('the measuring pod printed no single answer');
      const { material, execRootCommit, gateChanged } = JSON.parse(lines[0].slice(MEASURED.length));
      if (!end.environment) throw new Error('the pod does not say which image it ran');
      await remove(name);
      return { material, execRootCommit, gateChanged, environment: end.environment };
    },
    async launch(job) {
      const { name, uid } = await start(job, 'gate');
      return { runId: `${name}:${uid}` };
    },
    async outcome({ runId }) {
      const [name, uid] = runId.split(':');
      const end = await finished(name, uid);
      await remove(name).catch(() => {}); // admit takes what is left
      return { runId, environment: end.environment, observedBy: 'container-runtime', ended: end.ended, exitCode: end.exitCode };
    },
    async stop({ claim }) {
      // A start that is still on its way would leave its pod behind the removal.
      over.add(claim);
      await starting.get(claim)?.catch(() => {});
      // Each on its own, and a second time: a pod that stays would run until its deadline.
      const ends = await Promise.allSettled(Object.keys(SHAPES).map(async kind => {
        const name = podName(claim, kind);
        try { await remove(name); } catch { await sleep(everyMs); await remove(name); }
      }));
      for (const { reason } of ends) if (reason) say(`a pod was not removed: ${reason.message}`);
    },
  };
}

function offeredGates() {
  return Object.keys(JSON.parse(readFileSync(new URL('./gates.json', import.meta.url), 'utf8')).gates);
}

// The supervisor imports this name. Nothing is asked of the cluster before its first verb.
export const adapter = podAdapter();
