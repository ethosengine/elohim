// Finding 7: compare raw object IDs for the clean pushed head's image inputs.
// A removed optional input can disappear from the head list and go unreported.
// A manifest edit confined to run.kind/run.recipe can warn even when the
// builder projects those fields out of its image key.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { git, gitEnv } from './suite-inventory.mjs';

const program = 'scripts/ci/closure-input-digest.sh';
export const reviewedDigestSha256 = '2d7a789a138d059b1566fc697f9e21d26e0953a74d41c274230cd3bfc66636de';
const images = ['build-storage', 'build-doorway', 'build-doorway-app', 'build-agent-sdk'];
const here = fileURLToPath(import.meta.url);
const warning = why => ({ check: 'edge-image-key', level: 'WARN', why, cure: '' });
const skipped = (target, reason) => [warning(`Edge image keys not examined for ${target}: ${reason}`)];

export function objectIndex(revision, options) {
  const entries = git(['ls-tree', '-rtz', '--full-tree', revision], options);
  const index = new Map();
  for (const entry of entries.split('\0')) {
    if (!entry) continue;
    const tab = entry.indexOf('\t');
    const [, type, oid] = entry.slice(0, tab).split(' ');
    index.set(entry.slice(tab + 1), { type, oid });
  }
  return index;
}

export function objectAt(index, path) {
  if (index.has(path)) return index.get(path).oid;
  const parts = path.split('/');
  while (parts.length > 1) {
    parts.pop();
    const entry = index.get(parts.join('/'));
    if (entry?.type === 'commit') return entry.oid;
  }
  return null;
}

/**
 * The reviewed digest reader has no source-list CLI. This is its own closure_sources with its
 * normal argument setup, before the per-input OID and dirt checks; null when it has another shape.
 */
export function sourceLister(script) {
  const end = script.indexOf('\n# Object id of <path> in HEAD');
  return end < 0 ? null : script.slice(0, end) + '\nclosure_sources\n';
}

function materialPaths(image, script, options) {
  const result = spawnSync('bash', ['-s', '--', image, '--material'], { ...options, input: script, encoding: 'utf8' });
  if (result.status !== 0) throw new Error('material reader refused');
  const [salt, ...entries] = result.stdout.trimEnd().split('\n');
  if (!salt.startsWith('salt ') || !entries.length) throw new Error('unsupported material');
  return entries.map(line => {
    const parts = /^(.+) ([a-f\d]{40}|[a-f\d]{64})$/.exec(line);
    if (!parts) throw new Error('unsupported material');
    return parts[1];
  });
}

function compare({ root, base, head, target, changed }) {
  const options = { cwd: root, env: gitEnv() };
  if (git(['rev-parse', 'HEAD'], options).trim() !== head) return skipped(target, 'worktree HEAD differs from the pushed head');
  if (git(['status', '--porcelain=v1', '-z', '--untracked-files=normal', '--ignore-submodules=none'], options)) {
    return skipped(target, 'the pushed checkout has working tree or index changes');
  }
  const helper = join(root, program);
  const bytes = readFileSync(helper);
  if (createHash('sha256').update(bytes).digest('hex') !== reviewedDigestSha256) return skipped(target, 'unrecognized digest reader');
  const script = bytes.toString('utf8');
  const listSources = sourceLister(script);
  if (!listSources) return skipped(target, 'unrecognized digest reader');
  let before, after;
  const rows = [];
  for (const image of images) {
    const sources = spawnSync('bash', ['-s', '--', image], { ...options, encoding: 'utf8', input: listSources });
    if (sources.status !== 0 || !sources.stdout.trim()) throw new Error('source list unavailable');
    const matches = sources.stdout.trimEnd().split('\n').some(source => changed.some(path =>
      path === source || path.startsWith(source + '/') || source.startsWith(path + '/')));
    if (!matches) continue;
    before ??= objectIndex(base, options);
    after ??= objectIndex(head, options);
    const paths = materialPaths(image, script, options);
    const differing = paths.filter(path => objectAt(after, path) !== objectAt(before, path));
    if (differing.length) rows.push(warning(`${image} key moves on ${target} with no Edge build selected; changed material: ${differing.join(', ')}`));
  }
  return rows;
}

export function imageKeyWarnings(request) {
  try {
    // Only the worker writes to this pipe. Every subprocess it runs gets its
    // own stdio and stays in the worker's group for cleanup at the deadline.
    const result = spawnSync(process.execPath, [here, '--compare'], {
      env: gitEnv(), detached: true, input: JSON.stringify(request), encoding: 'utf8',
      stdio: ['pipe', 'pipe', 'ignore'], maxBuffer: 1024 * 1024, timeout: 30_000, killSignal: 'SIGKILL',
    });
    if (result.pid > 0) {
      try { process.kill(-result.pid, 'SIGKILL'); } catch (error) { if (error.code !== 'ESRCH') throw error; }
    }
    if (result.error?.code === 'ETIMEDOUT') return skipped(request.target, 'whole-check deadline exceeded');
    if (result.error || result.status !== 0) throw new Error('worker failed');
    const rows = JSON.parse(result.stdout);
    if (!Array.isArray(rows) || rows.length > images.length || rows.some(r => r.check !== 'edge-image-key' || r.level !== 'WARN' || typeof r.why !== 'string')) throw new Error('invalid worker output');
    return rows;
  } catch {
    return skipped(request.target, 'material or object read failed');
  }
}

if (process.argv[2] === '--compare' && resolve(process.argv[1]) === here) {
  try {
    process.stdout.write(JSON.stringify(compare(JSON.parse(readFileSync(0, 'utf8')))));
  } catch {
    process.exitCode = 1;
  }
}
