// Advisory only. Commit identifiers locate evidence but do not select work.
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

// Match repository.rs::relevant plus the two checker workspaces, their
// fixtures, policy dependencies and the scripts which run the paid steps.
function relevant(path) {
  return /(?:\.rs|clippy\.toml|rustfmt\.toml|(?:^|\/)(?:Cargo\.(?:lock|toml)|rust-toolchain(?:\.toml)?|\.cargo\/config(?:\.toml)?|\.epr-meta(?:\/manifest\.md)?))$/.test(path) ||
    /^(?:\.epr-meta\/rust-style|\.claude\/epr-meta\/policies\.yaml$|genesis\/docs\/rust-style-guide\.md$|genesis\/orchestrator\/(?:rust-style|cargo-lint\.mjs$|gate-steps\.sh$|build-manifest\.json$|ci-stage-shadow\.mjs$|Jenkinsfile$))/.test(path);
}

export function snapshot(commit, run) {
  const entries = run('git', 'ls-tree', '-rz', '--full-tree', commit).split('\0').filter(Boolean);
  const policy = '.epr-meta/rust-style-policy.json';
  const required = new Set();
  if (entries.some(entry => entry.endsWith('\t' + policy))) {
    const { discipline } = JSON.parse(run('git', 'show', commit + ':' + policy));
    if (discipline) {
      for (const name of ['policy', 'guide', 'method']) required.add(discipline[name].path);
    }
  }
  const files = entries.filter(entry => {
    const row = /^([0-7]{6}) (blob|commit) ([a-f0-9]{40})\t(.+)$/s.exec(entry);
    if (!row || row[4].includes('\ufffd')) throw Error('invalid tree');
    if (!required.delete(row[4]) && !relevant(row[4])) return false;
    if (!['100644', '100755'].includes(row[1])) throw Error('unsupported source');
    return true;
  });
  if (required.size || !files.length) throw Error('incomplete closure');
  return files;
}

export function comparison(base, run, env = {}) {
  const head = run('git', 'rev-parse', '--verify', 'HEAD^{commit}');
  if (!oid.test(base) || !oid.test(head)) throw Error('missing comparison');
  // Cargo and lint read the checkout directly. Refuse to reuse evidence for
  // modified tracked inputs or a newly introduced local input.
  const paths = [run('git', 'diff', '--name-only', '--no-renames', '-z', head),
    run('git', 'ls-files', '--others', '--exclude-standard', '-z')];
  if (paths.some(list => list.split('\0').some(relevant))) throw Error('dirty inputs');
  const effective = run('git', 'merge-base', base, head);
  if (!oid.test(effective)) throw Error('missing merge base');
  const tools = [['rustc', '-vV'], ['cargo', '-V'], ['rustfmt', '-V'], ['cargo', 'clippy', '-V'], ['node', '-v'], ['git', '--version']]
    .map(args => run(...args));
  if (tools.some(tool => !tool.trim())) throw Error('missing tool');
  const settings = Object.fromEntries([
    'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_JOBS', 'CARGO_BUILD_TARGET',
    'RUSTUP_TOOLCHAIN', 'RUST_TEST_THREADS', 'RUSTC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER',
    'CARGO_BUILD_RUSTC', 'CARGO_BUILD_RUSTC_WRAPPER', 'CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER',
    'CARGO_NET_OFFLINE', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_BUILD_INCREMENTAL', 'CARGO_BUILD_RUSTDOCFLAGS',
    ...Object.keys(env).filter(name =>
      /^CARGO_(?:PROFILE_(?:DEV|TEST)_[A-Z0-9_]+|TARGET_[A-Z0-9_]+_(?:LINKER|RUNNER|RUSTFLAGS))$/.test(name)
      && !/(?:PASSWORD|TOKEN|SECRET|CREDENTIAL)/.test(name)).sort(),
    'RUSTDOCFLAGS', 'CARGO_INCREMENTAL', 'CC', 'CFLAGS', 'CXX', 'CXXFLAGS', 'AR',
  ].map(name => [name, env[name] ?? null]));
  settings.shadow = env.RUST_STYLE_SHADOW_V2 || '1';
  settings.fixtures = env.RUST_STYLE_SHADOW_FIXTURES || '1';
  const inputs = { baseline: snapshot(effective, run), head: snapshot(head, run), tools, settings };
  return { head, requested: env.GIT_PREVIOUS_SUCCESSFUL_COMMIT || base, base, effective,
    inputs, key: digest([2, inputs]) };
}

export function predict(env, current, prior) {
  const build = number.test(env.BUILD_NUMBER) && env.JOB_NAME;
  const source = current && current.head === env.GIT_COMMIT_FULL;
  const match = build && source && number.test(env.STAGE_PRIOR) &&
    Number(env.STAGE_PRIOR) < Number(env.BUILD_NUMBER) &&
    prior?.job === env.JOB_NAME && prior.build === env.STAGE_PRIOR &&
    prior.key === current.key && prior.result === 'SUCCESS' && prior.version === 2 &&
    oid.test(prior.head) && oid.test(prior.base) && oid.test(prior.effective) &&
    digest([2, prior.inputs]) === current.key;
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
  try { current = comparison(base, run, env); } catch { /* missing source or tool */ }
  try { prior = JSON.parse(read()); } catch { /* first build or unreadable archive */ }
  const lines = predict(env, current, prior);
  // Jenkins archives this file only after the paid stage succeeds. Only a
  // previous SUCCESS build of the same job can supply the next observation.
  if (current && current.head === env.GIT_COMMIT_FULL && env.JOB_NAME && number.test(env.BUILD_NUMBER)) {
    try {
      write(JSON.stringify({ version: 2, job: env.JOB_NAME, build: env.BUILD_NUMBER, predecessor: env.STAGE_PRIOR || null, ...current, result: 'SUCCESS' }));
    } catch { /* advisory */ }
  }
  return lines;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const run = (cmd, ...args) => execFileSync(cmd, args, {
    encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, timeout: 5000, stdio: ['ignore', 'pipe', 'ignore'],
    env: { ...process.env, GIT_NO_REPLACE_OBJECTS: '1' },
  }).trim();
  const dir = '.ci-stage-' + process.env.BUILD_NUMBER;
  for (const line of observe(process.env, process.argv[2], run,
    () => readFileSync(dir + '/prior/comparison.json', 'utf8'),
    data => writeFileSync(dir + '/comparison.json', data, { flag: 'wx' }))) console.log(line);
}
