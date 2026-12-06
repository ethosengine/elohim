// Read the same canonical material as the device. Preserve its bytes in a separate artifact.
import { execFile, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [commit, directory] = process.argv.slice(2);
if (!/^[a-f0-9]{40}$/.test(commit) || !directory) throw Error('expected a full checkout SHA and output directory');
const reader = 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs';
// Reserve time inside Jenkins' 60-second collection window to publish both results.
const deadline = performance.now() + 52_000;
const version = (cmd, args) => {
  const result = spawnSync(cmd, args, { timeout: 2000, killSignal: 'SIGKILL' });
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
function saveReport() {
  const path = join(directory, 'reading.json');
  writeFileSync(path + '.tmp', JSON.stringify(report, null, 2) + '\n');
  renameSync(path + '.tmp', path);
}
async function collect(project) {
  let reason = 'CHECKOUT_MISMATCH (Error)';
  if (head === commit) {
    const options = { timeout: Math.max(1, Math.floor(deadline - performance.now())),
      killSignal: 'SIGKILL', encoding: 'buffer', maxBuffer: 8 * 1024 * 1024 };
    const { error, stdout, stderr } = await new Promise(resolve => {
      execFile(process.execPath, [reader, project, commit], options,
        (error, stdout, stderr) => resolve({ error, stdout, stderr }));
    });
    const key = createHash('sha256').update(stdout).digest('hex');
    if (!error && stdout.length && stderr.toString().trimEnd().endsWith(project + ' ' + key)) {
      const file = project + '.json';
      writeFileSync(join(directory, file), stdout);
      report.projects[project] = { key, file };
      saveReport();
      return;
    }
    reason = 'MATERIAL_UNVERIFIED (Error)';
    if (error?.killed) reason = 'READER_INTERRUPTED (Error)';
    else if (error?.code === 'ENOENT') reason = 'READER_SPAWN_FAILED (Error)';
    else if (error) reason = 'READER_EXIT (Error)';
  }
  report.projects[project] = { unavailable: reason };
  writeFileSync(join(directory, project + '-error.txt'), reason + '\n');
  saveReport();
}
saveReport();
await Promise.all(['eprfs', 'orchestrator'].map(collect));
