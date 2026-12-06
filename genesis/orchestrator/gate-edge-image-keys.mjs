// Compare the image builder's own canonical material at both ends of a push.
// The program and every file it opens belong to the endpoint being measured.
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const images = ['build-storage', 'build-doorway', 'build-doorway-app', 'build-agent-sdk'];
const program = 'scripts/ci/closure-input-digest.sh';
const warning = why => ({ check: 'edge-image-key', level: 'WARN', why, cure: '' });

function run(command, args, options) {
  const result = spawnSync(command, args, { encoding: 'utf8', timeout: 30_000, maxBuffer: 1024 * 1024, ...options });
  if (result.error || result.status !== 0) {
    throw new Error(result.error?.message || result.stderr.trim().split('\n').at(-1) || `${command} exited ${result.status}`);
  }
  return result.stdout;
}

function materials(view, objects, revision) {
  const env = { PATH: process.env.PATH, HOME: view, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_ALTERNATE_OBJECT_DIRECTORIES: objects, GIT_LFS_SKIP_SMUDGE: '1' };
  run('git', ['-c', 'core.hooksPath=/dev/null', 'reset', '--quiet', '--hard', revision], { cwd: view, env });

  // A pushed program must have neither the push credentials nor write access to the object store.
  const mounts = [];
  for (const dir of ['/usr', '/bin', '/lib', '/lib64', '/etc/alternatives', '/nix/store', '/run/current-system/sw']) {
    if (existsSync(dir)) mounts.push('--ro-bind', realpathSync(dir), dir);
  }
  const args = ['--unshare-all', '--die-with-parent', '--new-session', '--clearenv', ...mounts,
    '--ro-bind', process.execPath, '/tools/node', '--ro-bind', objects, '/objects', '--ro-bind', view, '/checkout',
    '--tmpfs', '/tmp', '--proc', '/proc', '--dev', '/dev', '--chdir', '/checkout',
    '--setenv', 'GIT_ALTERNATE_OBJECT_DIRECTORIES', '/objects', '--setenv', 'GIT_OPTIONAL_LOCKS', '0',
    '--setenv', 'PATH', '/tools:/usr/bin:/bin:/run/current-system/sw/bin', '--setenv', 'HOME', '/tmp'];
  return images.map(image => {
    try {
      const bytes = run('bwrap', [...args, 'bash', program, image, '--material'], { env: { PATH: process.env.PATH } });
      if (!bytes.trim()) throw new Error('empty material');
      return { bytes, key: createHash('sha256').update(bytes).digest('hex') };
    } catch (error) {
      return { error: `${revision.slice(0, 12)}: ${error.message}` };
    }
  });
}

export function imageKeyWarnings({ root, base, head, changed, target }) {
  let view;
  try {
    const objects = resolve(root, run('git', ['-C', root, 'rev-parse', '--git-path', 'objects'], {
      env: { PATH: process.env.PATH },
    }).trim());
    view = mkdtempSync(join(tmpdir(), 'edge-image-keys-'));
    run('git', ['init', '--quiet', '--template=', view], { env: { PATH: process.env.PATH } });
    const before = materials(view, objects, base);
    const after = materials(view, objects, head);
    return images.flatMap((image, i) => {
      const a = before[i], b = after[i];
      if (a.error || b.error) return [warning(`${image} on ${target}: image key unavailable (${[a.error, b.error].filter(Boolean).join(', ')})`)];
      if (a.key === b.key) return [];
      const oldLines = new Set(a.bytes.trimEnd().split('\n'));
      const newLines = new Set(b.bytes.trimEnd().split('\n'));
      const moved = [...new Set([...oldLines, ...newLines])].filter(line => !oldLines.has(line) || !newLines.has(line));
      const paths = changed.filter(path => moved.some(line => {
        const source = line.split(' ')[0];
        return source === path || path.startsWith(source + '/') || source.startsWith(path + '/');
      }));
      return [warning(`${image} key moved ${a.key.slice(0, 12)} → ${b.key.slice(0, 12)} on ${target} with no Edge build selected; ${paths.length ? 'changed inputs: ' + paths.join(', ') : 'changed material: ' + moved.join(', ')}`)];
    });
  } catch (error) {
    return [warning(`image keys unavailable for ${target}: ${error.message}`)];
  } finally {
    if (view) rmSync(view, { recursive: true, force: true });
  }
}
