// Finding 7: a gate-only edit can move an image key without dispatching its build.
// Read material paths from the clean pushed checkout and OIDs from each endpoint.
import { spawnSync } from 'node:child_process';
import { git, gitEnv } from './suite-inventory.mjs';

const program = 'scripts/ci/closure-input-digest.sh';
const images = ['build-storage', 'build-doorway', 'build-doorway-app', 'build-agent-sdk'];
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

function materialPaths(image, options) {
  const result = spawnSync('bash', [program, image, '--material'], { ...options, timeout: 30000, encoding: 'utf8' });
  if (result.status !== 0) throw new Error(image + ': ' + (result.error?.message || result.stderr.trim().split('\n').at(-1) || 'reader failed'));
  const [salt, ...entries] = result.stdout.trimEnd().split('\n');
  if (!salt.startsWith('salt ') || !entries.length) throw new Error(image + ': missing material');
  return entries.map(line => {
    const parts = /^(.+) ([a-f\d]{40}|[a-f\d]{64})$/.exec(line);
    if (!parts) throw new Error(image + ': unrecognized material entry ' + JSON.stringify(line));
    return parts[1];
  });
}

export function imageKeyWarnings({ root, base, head, target }) {
  const options = { cwd: root, env: gitEnv() };
  try {
    if (git(['rev-parse', 'HEAD'], options).trim() !== head) throw new Error('worktree HEAD differs from the pushed head');
    if (git(['status', '--porcelain=v1', '-z', '--untracked-files=normal', '--ignore-submodules=none'], options)) {
      throw new Error('the pushed checkout has working tree or index changes');
    }
    const before = objectIndex(base, options);
    const after = objectIndex(head, options);
    const rows = [];
    for (const image of images) {
      const differing = materialPaths(image, options).filter(path => {
        const current = objectAt(after, path);
        if (!current) throw new Error(image + ': no committed object for material ' + path);
        return current !== objectAt(before, path);
      });
      if (differing.length) rows.push(warning(`${image} key moves on ${target} with no Edge build selected; changed material: ${differing.join(', ')}`));
    }
    return rows;
  } catch (error) {
    return [warning(`Edge image keys not examined for ${target}: ${error.message}`)];
  }
}
