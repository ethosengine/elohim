// Read the same canonical material as the device. Preserve its bytes in a separate artifact.
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { runKeyReader, runReaderCommand } from './run-key-reader.mjs';

// A busy device may give its own reading longer than the stage does: a third argument, in seconds.
const [commit, directory, budget = '52'] = process.argv.slice(2);
// The one list of gates read here. The Jenkins stage names its artifacts from the same file.
const projects = JSON.parse(readFileSync(new URL('./runner-gate-projects.json', import.meta.url), 'utf8'));
if (!/^[a-f0-9]{40}$/.test(commit) || !directory || !/^[1-9]\d{0,3}$/.test(budget)) {
  throw Error('expected a full checkout SHA, an output directory and at most a number of seconds');
}
const reader = 'genesis/docs/superpowers/specs/evidence/2026-12-05-jenkins-carrier/read-material.mjs';
// Leave eight seconds to publish results: by default, inside the collector's own 60-second bound.
const deadline = performance.now() + budget * 1000;
const watchdog = setTimeout(() => process.exit(124), budget * 1000 + 8000);
async function version(command, args) {
  const result = await runReaderCommand(command, args, performance.now() + 2000);
  return result.reason ? null : result.stdout.toString().trim();
}
const [rustc, brit, head] = await Promise.all([
  version('rustc', ['-vV']), version('brit', ['--version']), version('git', ['rev-parse', 'HEAD']),
]);
const report = {
  commit, runner: process.env.EDGE_RUNNER_NODE || null, agent: process.env.NODE_NAME || null,
  imageDigest: process.env.BUILDER_IMAGE_DIGEST || null,
  tools: { node: process.version, rustc, brit },
  projects: {},
};
mkdirSync(directory, { recursive: true });
function saveReport() {
  const path = join(directory, 'reading.json');
  writeFileSync(path + '.tmp', JSON.stringify(report, null, 2) + '\n');
  renameSync(path + '.tmp', path);
}
// A key made without the pinned compiler is well formed and equals no device's key.
function withoutCompiler(material) {
  try {
    return JSON.parse(material).rustc === null;
  } catch { return false; }
}
// The reader's own words can hold environment values, so only a fixed name for them is archived.
function cause(stderr, failure) {
  if (failure !== 'READER_EXIT (Error)') return failure;
  if (/Cannot find (package|module)|\bmodule \S+ is not installed/.test(stderr)) return 'PACKAGE_MISSING (Error)';
  if (/native evaluator/.test(stderr)) return 'EVALUATOR_UNAVAILABLE (Error)';
  // The evaluator ran, but the workspace's crates are not in this container's Cargo cache.
  if (/offline native resolution/.test(stderr)) return 'CRATES_UNAVAILABLE (Error)';
  if (/submodule|gitlink/i.test(stderr)) return 'SUBMODULE_UNAVAILABLE (Error)';
  if (/toolchain|rustc/i.test(stderr)) return 'TOOLCHAIN_UNAVAILABLE (Error)';
  if (/brit/i.test(stderr)) return 'BRIT_UNAVAILABLE (Error)';
  return failure;
}
async function collect(project) {
  const started = performance.now();
  const seconds = () => Math.round((performance.now() - started) / 100) / 10;
  let reason = 'CHECKOUT_MISMATCH (Error)';
  if (head === commit) {
    const { reason: failure, stdout, stderr } = await runKeyReader(reader, project, commit, deadline);
    const key = createHash('sha256').update(stdout).digest('hex');
    const verified = !failure && stdout.length && stderr.toString().trimEnd().endsWith(project + ' ' + key);
    if (verified && !withoutCompiler(stdout)) {
      const file = project + '.json';
      writeFileSync(join(directory, file), stdout);
      report.projects[project] = { key, file, seconds: seconds() };
      saveReport();
      return;
    }
    if (verified) reason = 'TOOLCHAIN_UNAVAILABLE (Error)';
    else reason = failure ? cause(stderr.toString(), failure) : 'MATERIAL_UNVERIFIED (Error)';
  }
  report.projects[project] = { unavailable: reason, seconds: seconds() };
  writeFileSync(join(directory, project + '-error.txt'), reason + '\n');
  saveReport();
}
saveReport();
// The container has one CPU, so readers that run together only slow each other. One at a time, in
// list order, a late deadline costs the last readings and not all of them. The last two projects
// take the longest. In two builds of three, one of them goes first and has the whole budget.
const order = [...projects];
const lead = Number(process.env.BUILD_NUMBER) % 3;
if (lead) order.unshift(...order.splice(-lead, 1));
for (const project of order) await collect(project);
clearTimeout(watchdog);
