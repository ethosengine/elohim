// restart-forecast: on a push to dev, one line for each alpha workload (storage, doorways,
// conductors, website) saying whether this landing restarts it, and why. It only warns; the
// fleet-roll check decides whether a push may select an Edge build at all. On 2027-01-01 a landing
// was forecast as "doorways only" and every conductor restarted too, because coordinator code had
// changed; the day before, one line in a build manifest restarted every storage peer for a change
// to the doorway's pages. Habit `careless-reds-cost-seconds` (genesis/orchestrator/.epr-meta).
//
// WHAT IT COMPARES. The pushed commit with what alpha runs, not with the destination tip: the
// newest finished dev run of the Edge job that published `build.env` (only a run that builds and
// deploys does), read from Jenkins without credentials, two GETs, 4 s each. When that cannot be
// read it compares with the destination tip and says so.
//
// THE RULES IT FOLLOWS (elohim/holochain/Jenkinsfile, read 2027-01-02 at dev 084158c2b):
// - storage restarts when its image key moves (resolveStorageWorkloadImage), when the tip says
//   [storage-roll], or when its rendered template or config moves (podInputsFingerprint).
// - doorways restart when the key of the doorway image or of either sidecar (doorway-app, agent
//   SDK) moves, or their template does (deployDoorwayManifest).
// - conductors keep their image unless the conductor pin moves or the tip says [conductor-roll]
//   (resolveConductorWorkloadImage). They restart when the hApp's roll key moves
//   (scripts/ci/conductor-happ-stamp.sh). That key covers every byte of the hApp, coordinators
//   included, unless the coordinator hot-swap left nothing that a restart could heal: then only the
//   DNA set counts (scripts/ci/happ-roll-key.sh, verdicts SUCCESS and NO-CELL; NO-CELL means that
//   the only roles not swapped belong to apps that are not enabled). The swap runs after the push,
//   so changed DNA inputs are forecast as a restart, also when it turns out that none was needed.
// - website: deployAppToEnvironment restarts the site whenever CI runs the app pipeline on dev.
// The image keys are computed here from git objects by scripts/ci/closure-input-digest.sh's own
// source list, and restart-forecast.test.mjs holds them equal to that script's own output.
//
// LIMITS. A rebuilt hApp can come out byte-identical, and then no conductor restarts; the line says
// so. A template edit can render the same pod, and reads "may restart". A push whose own range
// selects neither an Edge deploy nor the app pipeline prints nothing, even when CI builds work owed
// from an earlier push in the same run. A change inside the deploy recipe moves
// the storage and doorway keys by itself, and reads "may restart" for the conductors. Not seen: a
// pod restarted by hand or by the cluster, a STEPS subset chosen in Jenkins, main and prod, and a
// DNA run that failed after the last Edge deploy. GATE_RESTART_FORECAST=off skips the check.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { objectAt, objectIndex, reviewedDigestSha256, sourceLister } from './gate-edge-image-keys.mjs';
import { MODULE_ROOT, buildTokens, catBlobs, loadTree, parseRefs, predict } from './fleet-roll-guard.mjs';
import { walkGraph } from './graph-walker.mjs';
import { gitEnv } from './suite-inventory.mjs';

export const CHECK = 'restart-forecast';
const EDGE_JOB = 'https://jenkins.ethosengine.com/job/elohim-edge/job/dev';
const DIGEST = 'scripts/ci/closure-input-digest.sh';
const EDGE_MANIFEST = 'elohim/holochain/build-manifest.json';
const EDGE_RECIPE = 'elohim/holochain/Jenkinsfile';
const CONDUCTOR_PIN = 'elohim/holochain-conductor';
const DNA = 'elohim-holochain';
const APP = 'elohim';
/** Each image's step in the key reader, and the name its key has in Edge's build.env. */
export const IMAGES = Object.freeze({
  'build-storage': 'STORAGE_CLOSURE', 'build-doorway': 'DOORWAY_CLOSURE',
  'build-doorway-app': 'DOORWAY_APP_CLOSURE', 'build-agent-sdk': 'AGENT_SDK_CLOSURE',
});
const HUMANS = 'genesis/orchestrator/manifests/humans/';
const shared = path => path === 'genesis/orchestrator/data/deployments.json';
const perHuman = path => shared(path) || path.startsWith('genesis/orchestrator/manifests/runtime/');
const TEMPLATES = Object.freeze({
  storage: path => perHuman(path) || (path.startsWith(HUMANS) && !/conductor|networkpolicy/.test(path)),
  conductors: path => perHuman(path) || path === EDGE_RECIPE || (path.startsWith(HUMANS) && /conductor/.test(path)),
  doorways: path => shared(path) || /^genesis\/orchestrator\/manifests\/doorway\/alpha[^/]*\.yaml$/.test(path),
});
const row = (level, why) => ({ check: CHECK, level, why, cure: '' });
const short = sha => String(sha).slice(0, 10);
const some = (paths, n = 3) => `${paths.slice(0, n).join(', ')}${paths.length > n ? ` and ${paths.length - n} more` : ''}`;

// ── What alpha runs ─────────────────────────────────────────────────────────

function curl(url, spawn = spawnSync) {
  const r = spawn('curl', ['-sSfg', '--proto', '=https', '--max-time', '4', url], { encoding: 'utf8', timeout: 5000, maxBuffer: 4 * 1024 * 1024 });
  if (r.error || r.status !== 0) throw new Error(`Jenkins did not answer (curl ${r.status ?? r.error?.code})`);
  return r.stdout;
}

export function parseBuildEnv(text) {
  const values = Object.fromEntries(String(text).split('\n').map(line => /^([A-Z_]+)=(.*)$/.exec(line.trim())).filter(Boolean).map(m => [m[1], m[2]]));
  if (!/^[0-9a-f]{40}$/.test(values.GIT_COMMIT_HASH ?? '')) throw new Error('its build.env names no commit');
  const keys = {};
  for (const [image, name] of Object.entries(IMAGES)) keys[image] = /^sha256:[0-9a-f]{64}$/.test(values[name] ?? '') ? values[name] : null;
  return { commit: values.GIT_COMMIT_HASH, keys };
}

/**
 * The newest finished Edge run on dev that deployed: { number, commit, keys, note }. A run that
 * only validates publishes no build.env. `note` names a later deploying run that is still going or
 * did not finish well, since it may have replaced part of what the record says.
 */
export function deployedRecord(read = curl) {
  const { builds } = JSON.parse(read(`${EDGE_JOB}/api/json?tree=builds[number,result,building,artifacts[fileName]]{0,24}`));
  const deploying = (Array.isArray(builds) ? builds : []).filter(b => b.artifacts?.some(a => a.fileName === 'build.env'));
  const last = deploying.find(b => !b.building && ['SUCCESS', 'UNSTABLE'].includes(b.result));
  if (!last) throw new Error('no recent Edge run on dev published what it deployed');
  const later = deploying.find(b => b.number > last.number);
  const note = later ? `; Edge #${later.number} ${later.building ? 'is running' : `ended ${later.result}`} since then and may have changed it` : '';
  return { number: last.number, note, ...parseBuildEnv(read(`${EDGE_JOB}/${last.number}/artifact/build.env`)) };
}

// ── Image keys from git objects ─────────────────────────────────────────────

/**
 * Each image's key and material list at `sha`, as closure-input-digest.sh makes them in a clean
 * checkout of it. Only that script's reviewed bytes are run, in a directory holding the files its
 * source list reads. Throws when the commit cannot be judged.
 */
export function imageKeys({ root, sha, spawn = spawnSync }) {
  const index = objectIndex(sha, { cwd: root, env: gitEnv() });
  const text = paths => {
    const held = paths.filter(path => index.get(path)?.type === 'blob');
    const blobs = catBlobs(spawn, root, held.map(path => index.get(path).oid));
    return new Map(held.map(path => [path, blobs.get(index.get(path).oid)]));
  };
  const first = text([DIGEST, EDGE_MANIFEST]);
  const digest = first.get(DIGEST);
  if (!digest || createHash('sha256').update(digest).digest('hex') !== reviewedDigestSha256) throw new Error(`${DIGEST} is not the reviewed version`);
  // The source list follows every shell file it meets: those of scripts/ci, and any other that the
  // manifest or a Dockerfile names.
  const wanted = [...index.keys()].filter(path => /(^|\/)(Dockerfile|\.dockerignore|Dockerfile\.dockerignore)$/.test(path) || /^scripts\/ci\/[^/]+\.sh$/.test(path));
  const files = text([...new Set([EDGE_MANIFEST, EDGE_RECIPE, ...wanted])]);
  const named = [...files.values()].flatMap(body => body.match(/[\w./-]+\.sh\b/g) ?? []).map(path => path.replace(/^\.\//, ''));
  for (const [path, body] of text([...new Set(named)].filter(path => !files.has(path)))) files.set(path, body);
  const dir = mkdtempSync(join(tmpdir(), 'restart-forecast-'));
  try {
    for (const [path, body] of files) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), body);
    }
    return Object.fromEntries(Object.keys(IMAGES).map(image => {
      const r = spawn('bash', ['-s', '--', image], { cwd: dir, env: gitEnv(), input: sourceLister(digest), encoding: 'utf8', timeout: 10_000 });
      if (r.status !== 0 || !r.stdout.trim()) throw new Error(`the inputs of ${image} could not be listed`);
      const material = new Map(r.stdout.trim().split('\n').map(path => [path, objectAt(index, path)]));
      const missing = [...material].find(([, oid]) => !oid);
      if (missing) throw new Error(`${missing[0]}, an input of ${image}, is not in the commit`);
      const lines = [`salt v2 step ${image}`, ...[...material].map(([path, oid]) => `${path} ${oid}`)];
      return [image, { key: `sha256:${createHash('sha256').update(`${lines.join('\n')}\n`).digest('hex')}`, material }];
    }));
  } finally { rmSync(dir, { recursive: true, force: true }); }
}

/** The inputs that differ between two material lists, by path. */
function movedInputs(before, after) {
  if (!before) return [];
  return [...new Set([...before.keys(), ...after.keys()])].filter(path => before.get(path) !== after.get(path));
}

// ── The forecast ────────────────────────────────────────────────────────────

/**
 * The four rows. Pure.
 * @param {{since: string, selection: object, tip: string, appRuns: boolean, images: object,
 *   dna: string[], changed: string[]}} facts `images[step]` is { moved, inputs }; `dna` the paths
 *   that rebuild the hApp; `changed` every path that differs from what alpha runs.
 */
export function forecast({ since, selection, tip = '', appRuns, images, dna, changed }) {
  const stays = (name, why) => row('ok', `${name}: no restart, ${why}`);
  const line = (name, restarts, may) => {
    if (restarts.length) return row('WARN', `${name}: restart, compared with ${since}: ${restarts.join('; ')}`);
    if (may.length) return row('WARN', `${name}: may restart, compared with ${since}: ${may.join('; ')}`);
    return stays(name, `nothing they are made from differs from ${since}`);
  };
  const site = appRuns ? row('WARN', 'website: restart: CI runs the app pipeline, which restarts the site') : stays('website', 'CI does not run the app pipeline');
  if (!selection.selects) return [...['storage', 'doorways', 'conductors'].map(name => stays(name, 'CI selects no Edge deploy')), site];
  const moved = (image, label) => {
    if (selection.deployAsk || !images[image].moved) return [];
    return [`the ${label} image key moved${images[image].inputs.length ? `: ${some(images[image].inputs)}` : ''}`];
  };
  const template = name => {
    const paths = changed.filter(TEMPLATES[name]);
    return paths.length ? [`what its pods are made from changed: ${some(paths)}`] : [];
  };
  const asked = tag => (tip.includes(tag) ? [`the tip says ${tag}`] : []);
  return [
    line('storage', [...asked('[storage-roll]'), ...moved('build-storage', 'storage')], template('storage')),
    line('doorways', [...moved('build-doorway', 'doorway'), ...moved('build-doorway-app', 'doorway-app'), ...moved('build-agent-sdk', 'agent SDK')], template('doorways')),
    line('conductors', [
      ...asked('[conductor-roll]'),
      ...(changed.includes(CONDUCTOR_PIN) ? ['the conductor pin moved'] : []),
      ...(dna.length && !selection.deployAsk ? [`the hApp is rebuilt: ${some(dna)}; they stay up only if its bytes come out the same`] : []),
    ], template('conductors')),
    site,
  ];
}

function git(spawn, root, args) {
  const r = spawn('git', ['-C', root, ...args], { encoding: 'utf8', env: gitEnv(), maxBuffer: 64 * 1024 * 1024 });
  if (r.error || r.status !== 0) throw new Error(`git ${args[0]} exited ${r.status ?? r.error?.code}`);
  return r.stdout;
}
const diff = (spawn, root, from, to) => git(spawn, root, ['diff', '--name-only', '-z', '--no-renames', '--ignore-submodules=none', '--no-relative', '--no-ext-diff', from, to]).split('\0').filter(Boolean);

/** The rows for one pushed dev tip; none when it selects neither an Edge deploy nor the app. */
export function forecastPush({ root = MODULE_ROOT, sha, base, spawn = spawnSync, read = curl }) {
  const tree = loadTree(spawn, root, sha);
  const walk = paths => walkGraph(tree.manifests, paths, { ci: true, readFile: tree.readFile });
  const tip = git(spawn, root, ['log', '-1', '--no-show-signature', '--format=%B', sha]);
  const walked = walk(diff(spawn, root, base, sha));
  if (tree.errors.length || walked.errors?.length) return []; // fleet-roll has already said so
  const selection = predict(walked, tip);
  const quiet = selection.skipTag || selection.validateOnly;
  const appRuns = !quiet && (buildTokens(tip).includes('app')
    || (!selection.deployOnly && !selection.runTag && walked.pipelines.some(p => p.name === APP && ['deploy', 'build'].includes(p.runClass))));
  if (!selection.selects && !appRuns) return [];
  if (!selection.selects) return forecast({ selection, appRuns });

  let record = null;
  let since = `dev's tip ${short(base)}`;
  const notes = [];
  try {
    record = deployedRecord(read);
    since = `Edge #${record.number} (${short(record.commit)})${record.note}`;
  } catch (error) { notes.push(`what alpha runs could not be read: ${String(error.message).split('\n')[0]}`); }
  let from = record?.commit ?? base;
  if (spawn('git', ['-C', root, 'cat-file', '-e', `${from}^{commit}`], { env: gitEnv() }).status !== 0) {
    notes.push(`commit ${short(from)} of ${since} is not in this clone, so the hApp and the templates are compared with dev's tip ${short(base)}`);
    from = base;
  }
  const now = imageKeys({ root, sha, spawn });
  let then = null;
  try { then = imageKeys({ root, sha: from, spawn }); } catch (error) { if (!record) throw error; }
  const images = Object.fromEntries(Object.keys(IMAGES).map(image => {
    const was = record ? record.keys[image] : then[image].key;
    return [image, { moved: was !== now[image].key, inputs: then && then[image].key === was ? movedInputs(then[image].material, now[image].material) : [] }];
  }));
  const changed = diff(spawn, root, from, sha);
  const dna = [...new Set((walk(changed).pipelines.find(p => p.name === DNA)?.steps ?? [])
    .filter(s => s.name === 'build-dna-wasm' || s.name === 'build-happ').map(s => s.cause).filter(Boolean))];
  return [...notes.map(why => row('WARN', why)), ...forecast({ since, selection, tip, appRuns, images, dna, changed })];
}

/** The preflight entry: each pushed dev ref. Never red, and never throws. */
export function checkRestarts({ env = process.env, root = MODULE_ROOT, spawn = spawnSync, read = curl } = {}) {
  if (String(env.GATE_RESTART_FORECAST ?? '').trim() === 'off') return [];
  return parseRefs(env.GATE_PUSH_REFS).filter(ref => ref.branch === 'dev' && !/^0+$/.test(ref.remote ?? '')).flatMap(ref => {
    try { return forecastPush({ root, sha: ref.local, base: ref.remote, spawn, read }); }
    catch (error) { return [row('WARN', `which alpha workloads restart could not be worked out: ${String(error?.message || error).split('\n')[0]}`)]; }
  });
}

// By hand: GATE_PUSH_REFS='refs/heads/dev <tip> <base>' node restart-forecast.mjs
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  for (const r of checkRestarts()) process.stdout.write(`${r.level === 'ok' ? 'ok' : r.level} ${r.why}\n`);
}
