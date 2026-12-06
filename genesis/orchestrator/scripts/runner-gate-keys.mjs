// Read the same canonical material as the device. Preserve its bytes in a separate artifact.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [commit, directory] = process.argv.slice(2);
if (!/^[a-f0-9]{40}$/.test(commit) || !directory) throw Error('expected a full checkout SHA and output directory');
const reader = 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs';
const run = (cmd, args, timeout = 5000) => spawnSync(cmd, args, {
  timeout, killSignal: 'SIGKILL', maxBuffer: 8 * 1024 * 1024,
});
const version = (cmd, args) => {
  const result = run(cmd, args);
  return result.status === 0 ? result.stdout.toString().trim() : null;
};
const report = {
  commit, runner: process.env.EDGE_RUNNER_NODE || null, agent: process.env.NODE_NAME || null,
  imageDigest: process.env.BUILDER_IMAGE_DIGEST || null,
  tools: { node: process.version, rustc: version('rustc', ['-vV']), brit: version('brit', ['--version']) },
  projects: {},
};
const head = version('git', ['rev-parse', 'HEAD']);
mkdirSync(directory, { recursive: true });
for (const project of ['eprfs', 'orchestrator']) {
  const result = head === commit ? run(process.execPath, [reader, project, commit], 90000) : null;
  const diagnostic = result?.stderr?.toString() || '';
  if (result?.status === 0 && result.stdout.length) {
    const key = createHash('sha256').update(result.stdout).digest('hex');
    if (diagnostic.trimEnd().endsWith(project + ' ' + key)) {
      const file = project + '.json';
      writeFileSync(join(directory, file), result.stdout);
      report.projects[project] = { key, file };
      continue;
    }
  }
  let reason = 'MATERIAL_UNVERIFIED (Error)';
  if (!result) reason = 'CHECKOUT_MISMATCH (Error)';
  else if (result.error?.code === 'ETIMEDOUT') reason = 'READER_TIMEOUT (Error)';
  else if (result.error) reason = 'READER_SPAWN_FAILED (Error)';
  else if (result.status !== 0) reason = 'READER_EXIT (Error)';
  report.projects[project] = { unavailable: reason };
  writeFileSync(join(directory, project + '-error.txt'), reason + '\n');
}
writeFileSync(join(directory, 'reading.json'), JSON.stringify(report, null, 2) + '\n');
