// bridges/jenkins consumes archives. This one-shot wait only reads build metadata while
// its caller is waiting. Keep the same anonymous endpoint as the bridge and CI harvest.
import { setTimeout as sleep } from 'node:timers/promises';
import { classifyResult } from './pipeline-results.mjs';

const origin = 'https://jenkins.ethosengine.com';
const positive = n => Number.isSafeInteger(n) && n > 0;
const sizeLimit = 8192;

function jobPath(job) {
  // A multibranch job can contain a literal %2F in its Jenkins item name.
  // Encode each item independently, including any literal percent signs.
  const items = typeof job === 'string' && job.length <= 512 ? job.split('/') : [];
  if (!items.length || items.some(item => !/^[a-zA-Z0-9_.-]+(?:%2[Ff][a-zA-Z0-9_.-]+)*$/.test(item)
    || item === '.' || item === '..')) {
    throw new Error('Expected a slash-delimited Jenkins job name');
  }
  return origin + items.map(item => '/job/' + encodeURIComponent(item)).join('');
}

async function metadata(url, signal, request, awaitingStart) {
  signal.throwIfAborted();
  let response;
  try {
    response = await request(url, {
      signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
      method: 'GET', redirect: 'manual', credentials: 'omit', cache: 'no-store',
    });
  } catch {
    signal.throwIfAborted();
    throw new Error('Jenkins metadata request failed');
  }
  if (response.status !== 200) {
    await response.body?.cancel().catch(() => {});
    if (awaitingStart && response.status === 404) return null;
    throw new Error(`Jenkins metadata unavailable (HTTP ${response.status})`);
  }
  // Do not render a login page, proxy error, or arbitrary response text to the caller.
  try {
    const chunks = [];
    let bytes = 0;
    for await (const chunk of response.body) {
      bytes += chunk.length;
      if (bytes > sizeLimit) throw new Error();
      chunks.push(chunk);
    }
    const data = JSON.parse(Buffer.concat(chunks).toString('utf8'));
    if (data === null || typeof data !== 'object') throw new Error();
    return data;
  } catch {
    signal.throwIfAborted();
    throw new Error('Invalid Jenkins metadata response');
  }
}

/** Observe one pinned build. A terminal FAILURE is an observation, just like SUCCESS.
 * A missing job, failed read, invalid response or cancelled wait rejects the promise.
 */
export async function waitJenkins({ job, build, signal = AbortSignal.timeout(4 * 60 * 60 * 1000) },
  { request = fetch, pause = sleep } = {}) {
  const path = jobPath(job);
  let number = build;
  let awaitingStart = build === 'next';
  if (awaitingStart || build === 'latest') {
    const field = awaitingStart ? 'nextBuildNumber' : 'lastBuild[number]';
    const info = await metadata(`${path}/api/json?tree=${field}`, signal, request, false);
    number = awaitingStart ? info?.nextBuildNumber : info?.lastBuild?.number;
    if (!positive(number)) throw new Error('Jenkins job has no matching build number');
  }
  if (!positive(number)) throw new Error('Expected a positive Jenkins build number, latest or next');

  const url = `${path}/${number}/api/json?tree=number,building,result`;
  for (let delay = 5000; ; delay = Math.min(60_000, delay * 2)) {
    const info = await metadata(url, signal, request, awaitingStart);
    signal.throwIfAborted();
    if (info !== null) {
      awaitingStart = false;
      if (info.number !== number || typeof info.building !== 'boolean'
          || (info.result !== null && classifyResult(info.result) === 'pending')) {
        throw new Error('Jenkins returned unexpected build metadata');
      }
      if (!info.building && info.result !== null) {
        return { kind: 'jenkins', job, build: number, result: info.result,
          summary: `${job} #${number} · ${info.result}` };
      }
    }
    await pause(delay, undefined, { signal });
  }
}

// A successful build alone is not a recovery receipt. Read its bounded summary.
export async function recovery(signal, request = fetch) {
  const path = jobPath('elohim-edge/dev');
  const info = await metadata(path + '/lastCompletedBuild/api/json?tree=number,result', signal, request, false);
  if (!positive(info.number)) throw new Error('Missing edge build');
  if (info.result !== 'SUCCESS') return null;
  const artifact = path + '/' + info.number + '/artifact/rollout-evidence/recovery-' + info.number + '/summary.json';
  const row = await metadata(artifact, signal, request, true);
  return row && positive(row.changed) && row.changed === row.measured
    ? { build: info.number, changed: row.changed, artifact } : null;
}
