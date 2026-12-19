// Advisory only. Match a repeat of the entire comparison, including history
// (the checker walks intervening commits) and all tracked policy and tool inputs.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export const stages = [
  'Deduplication Guard', 'Checkout', 'Rust Style Gate',
  'Post-flight Health Check', 'P2P Validation (Advisory)',
];
const digest = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');
const oid = /^[0-9a-f]{40}$/;
const number = /^[1-9][0-9]*$/;

export function comparison(base, run) {
  const head = run('git', 'rev-parse', '--verify', 'HEAD^{commit}');
  if (!oid.test(base) || !oid.test(head)) throw Error('missing comparison');
  const trees = [base, head].map(commit => run('git', 'rev-parse', '--verify', commit + '^{tree}'));
  const tools = [['rustc', '-vV'], ['cargo', '-V'], ['rustfmt', '-V'], ['cargo', 'clippy', '-V'], ['node', '-v']]
    .map(args => run(...args));
  if (!trees.every(tree => oid.test(tree)) || tools.some(tool => !tool.trim())) throw Error('incomplete inputs');
  return { head, key: digest([1, base, head, trees, tools]) };
}

export function predict(env, current, prior) {
  const build = number.test(env.BUILD_NUMBER) && env.JOB_NAME;
  const source = current && current.head === env.GIT_COMMIT_FULL;
  const match = build && source && number.test(env.STAGE_PRIOR) &&
    Number(env.STAGE_PRIOR) < Number(env.BUILD_NUMBER) &&
    prior?.job === env.JOB_NAME && prior.build === env.STAGE_PRIOR &&
    prior.key === current.key && prior.result === 'SUCCESS' && prior.version === 1;
  const reasons = [
    build ? 'fresh-milestone' : 'unknown-trigger',
    source ? 'materialize-source' : 'unverified-source',
    match ? 'paid-comparison' : source ? 'no-matching-success' : 'incomplete-comparison',
    'fresh-health', 'fresh-peer-state',
  ];
  const trigger = build ? digest([env.JOB_NAME, env.BUILD_NUMBER]) : '-';
  const evidence = [trigger, source ? current.head : '-', current?.key ?? '-', trigger, trigger];
  return stages.map((stage, i) =>
    'ci-stage-shadow stage=' + JSON.stringify(stage) + ' ' + (i === 2 && match ? 'would-skip' : 'would-run') +
    ' reason=' + reasons[i] + ' evidence=' + evidence[i] + (i === 2 && match ? ' paid=' + prior.build : ''));
}

export function observe(env, base, run, read, write) {
  if (env.CI_STAGE_SHADOW === 'off') return [];
  let current, prior;
  try { current = comparison(base, run); } catch { /* missing source or tool */ }
  try { prior = JSON.parse(read()); } catch { /* first build or unreadable archive */ }
  const lines = predict(env, current, prior);
  // Jenkins archives this file only after the paid stage succeeds. Only a
  // previous SUCCESS build of the same job can supply the next observation.
  if (current && current.head === env.GIT_COMMIT_FULL && env.JOB_NAME && number.test(env.BUILD_NUMBER)) {
    try {
      write(JSON.stringify({ version: 1, job: env.JOB_NAME, build: env.BUILD_NUMBER, key: current.key, result: 'SUCCESS' }));
    } catch { /* advisory */ }
  }
  return lines;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const run = (cmd, ...args) => execFileSync(cmd, args, {
    encoding: 'utf8', timeout: 5000, stdio: ['ignore', 'pipe', 'ignore'],
    env: { ...process.env, GIT_NO_REPLACE_OBJECTS: '1' },
  }).trim();
  const dir = '.ci-stage-' + process.env.BUILD_NUMBER;
  for (const line of observe(process.env, process.argv[2], run,
    () => readFileSync(dir + '/prior/comparison.json', 'utf8'),
    data => writeFileSync(dir + '/comparison.json', data, { flag: 'wx' }))) console.log(line);
}
