// Finding 7: raw object changes are a conservative proxy for image key changes.
// Once the builder excludes gate run.kind and run.recipe, edits confined to those
// fields can still warn because the manifest's raw object ID moved.
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { git, gitEnv } from './suite-inventory.mjs';

const program = 'scripts/ci/closure-input-digest.sh';
// Repository programs this reader executes. Its inline Node reads the other
// shell scripts as text. fleet-roll-guard.test pins the reader reviewed here.
const readerPrograms = [program];
const images = ['build-storage', 'build-doorway', 'build-doorway-app', 'build-agent-sdk'];
const here = fileURLToPath(import.meta.url);
const warning = why => ({ check: 'edge-image-key', level: 'WARN', why, cure: '' });

function objectIndex(revision, options) {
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

function objectAt(index, path) {
  if (index.has(path)) return index.get(path).oid;
  const parts = path.split('/');
  while (parts.length > 1) {
    parts.pop();
    const entry = index.get(parts.join('/'));
    if (entry?.type === 'commit') return entry.oid;
  }
  return null;
}

function materialPaths(image, helper, options) {
  const result = spawnSync('bash', [helper, image, '--material'], { ...options, encoding: 'utf8' });
  if (result.status !== 0) throw new Error('material reader refused');
  const [salt, ...entries] = result.stdout.trimEnd().split('\n');
  if (!salt.startsWith('salt ') || !entries.length) throw new Error('unsupported material');
  return entries.map(line => {
    const parts = /^(.+) ([a-f\d]{40}|[a-f\d]{64})$/.exec(line);
    if (!parts) throw new Error('unsupported material');
    return parts[1];
  });
}

function compare({ root, base, head, target, scratch }) {
  const tip = { cwd: root, env: { ...gitEnv(), TMPDIR: scratch } };
  const skipped = reason => [warning(`Edge image keys not examined for ${target}: ${reason}`)];
  try {
    if (git(['rev-parse', 'HEAD'], tip).trim() !== head) return skipped('worktree HEAD differs from the pushed head');
    if (git(['status', '--porcelain=v1', '-z', '--untracked-files=normal', '--ignore-submodules=none'], tip)) {
      return skipped('the pushed checkout has working tree or index changes');
    }
    const before = objectIndex(base, tip);
    const after = objectIndex(head, tip);
    if (readerPrograms.some(path => !after.has(path) || objectAt(before, path) !== objectAt(after, path))) {
      return skipped('a matching base material reader is unavailable');
    }
    // A private index and worktree at base, backed by the same local objects.
    // No attached worktree, user Git configuration, checkout hook or network fetch.
    const original = { cwd: join(scratch, 'base'), env: { ...tip.env, GIT_ALTERNATE_OBJECT_DIRECTORIES:
      resolve(root, git(['rev-parse', '--git-path', 'objects'], tip).trim()) } };
    mkdirSync(original.cwd);
    git(['init', '--quiet', '--template='], original);
    git(['-c', 'core.hooksPath=/dev/null', 'reset', '--hard', '--quiet', base], original);
    const rows = [];
    const helper = join(root, program);
    for (const image of images) {
      const paths = new Set([...materialPaths(image, helper, tip), ...materialPaths(image, helper, original)]);
      const differing = [...paths].filter(path => objectAt(after, path) !== objectAt(before, path));
      if (differing.length) rows.push(warning(`${image} key moves on ${target} with no Edge build selected; changed material: ${differing.join(', ')}`));
    }
    return rows;
  } catch {
    return skipped('material or object read failed');
  }
}

export function imageKeyWarnings({ root, base, head, target }) {
  const skipped = reason => [warning(`Edge image keys not examined for ${target}: ${reason}`)];
  let scratch;
  try {
    scratch = mkdtempSync(join(tmpdir(), 'edge-image-keys-'));
    const request = JSON.stringify({ root, base, head, target, scratch });
    // The worker leads its process group. It writes a result file; descendants
    // cannot hold a pipe to this process open after the worker is killed.
    const result = spawnSync(process.execPath, [here, '--compare', request], {
      env: gitEnv(), detached: true, stdio: 'ignore', timeout: 30_000, killSignal: 'SIGKILL',
    });
    if (result.pid > 0) {
      try { process.kill(-result.pid, 'SIGKILL'); } catch (error) { if (error.code !== 'ESRCH') throw error; }
    }
    if (result.error?.code === 'ETIMEDOUT') return skipped('whole-check deadline exceeded');
    if (result.status !== 0) return skipped('material or object read failed');
    return JSON.parse(readFileSync(join(scratch, 'result.json'), 'utf8'));
  } catch {
    return skipped('material or object read failed');
  } finally {
    if (scratch) rmSync(scratch, { recursive: true, force: true });
  }
}

if (process.argv[2] === '--compare' && resolve(process.argv[1]) === here) {
  const request = JSON.parse(process.argv[3]);
  writeFileSync(join(request.scratch, 'result.json'), JSON.stringify(compare(request)));
}
