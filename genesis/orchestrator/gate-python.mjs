// A tree gate must run the same Python suites it inventoried. Enumerate
// committed paths on carry, and include local edits only on a developer run.
import { spawnSync } from 'node:child_process';
import { chmodSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { namedEnv, runTop } from './suite-env.mjs';
import { copyWorkingTree, git, gitEnv, linksOutside, treeEntries, writeBlobs } from './suite-inventory.mjs';
import { checkTsAncestors } from './gate-typescript.mjs';

export const pyLauncher = 'genesis/orchestrator/gate-python.mjs';
const lib = '.claude/scripts/_lib/';
const tests = lib + '__tests__/';
const berth = 'genesis/agentic/berth_test.py';
const harvestName = /^ci_harvest_[A-Za-z0-9_]+_test\.py$/;
const lintScript = 'genesis/orchestrator/scripts/lint-jenkinsfiles-fast.sh';
const fixtures = {
  lint: [lintScript, '.claude/hooks/jenkinsfile-method-size.py'],
  berth: [berth, 'genesis/orchestrator/device-epr.mjs', 'genesis/agentic/bin/berth', 'genesis/agentic/bin/held-tool-watch',
    'genesis/agentic/pool-policy.json', 'justfile', '.claude/hooks/berth-session.py',
    '.claude/hooks/cargo-disk-guard.py', '.claude/hooks/_observation.py',
    ...['session', 'deadline', 'epr_client'].map(name => lib + name + '.py')],
  harvest: ['.claude/scripts/ci-harvest.py', lib + 'concern_routes.py', 'genesis/scripts/quiesce-timeline.py',
    '.claude/data/failure-taxonomy.json', 'genesis/manifests/habits.yaml', '.claude/epr-meta/measures.yaml',
    'genesis/orchestrator/scripts/brit-attest.mjs', 'genesis/orchestrator/delivery-series.mjs'],
};

export function pythonMatcher(side) {
  if (!Object.hasOwn(fixtures, side)) throw new Error('unknown Python gate');
  const files = new Set([...fixtures[side], lib + '__init__.py']);
  const has = path => {
    if (files.has(path)) return true;
    if (side === 'lint') return path.includes('Jenkinsfile') && !/(^|\/)(node_modules|\.git|target)\//.test(path);
    if (side !== 'harvest') return false;
    if (path.startsWith(tests) && /^ci_harvest_[^/]*_test\.py$/s.test(path.slice(tests.length))) {
      if (!harvestName.test(path.slice(tests.length))) throw new Error('unsupported harvest filename: ' + path);
      return true;
    }
    // delivery-series loads the gate reader and its bootstrap declaration.
    return /^genesis\/orchestrator\/(?:[\w-]+\.mjs|gate-bootstrap-inventory\.json)$/.test(path);
  };
  return { has, inside: () => false, files };
}

export function pythonEntries(side, entries) {
  const matcher = pythonMatcher(side);
  const rows = entries.filter(row => matcher.has(row.path));
  for (const { path, mode } of rows) {
    if (!['100644', '100755'].includes(mode)) throw new Error('non-regular Python gate input ' + path);
    matcher.files.delete(path);
  }
  if (matcher.files.size) throw new Error('missing Python gate input ' + [...matcher.files][0]);
  if (side === 'lint' && rows.length <= fixtures.lint.length + 1) throw new Error('empty Jenkinsfile set');
  if (side === 'harvest' && !rows.some(row => row.path.startsWith(tests))) throw new Error('empty harvest suite');
  return rows;
}

function run(root, side, scratch) {
  checkTsAncestors(scratch);
  const view = join(scratch, 'view');
  const commit = process.env.GATE_PYTHON_COMMIT;
  if (process.env.GATE_PYTHON_CARRIED === '1' && !commit) throw new Error('missing Python gate commit');
  let pipelines;
  if (commit !== undefined) {
    if (!/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(commit)) throw new Error('invalid Python gate commit');
    const entries = pythonEntries(side, treeEntries(root, commit, gitEnv()));
    if (side === 'lint') pipelines = entries.filter(row => row.path.includes('Jenkinsfile')).map(row => join(view, row.path));
    writeBlobs(root, entries, view);
  } else if (side === 'lint') {
    const child = spawnSync('bash', [lintScript], { cwd: root, stdio: 'inherit' });
    if (child.status !== 0) throw child.error || new Error('Jenkinsfile lint failed');
    return;
  } else {
    copyWorkingTree(pythonMatcher(side), view, { root });
  }
  if (linksOutside(view).length) throw new Error('external Python fixture link');
  if (side === 'lint') {
    // The tree envelope has no remote endpoint. Supply exactly the committed
    // Jenkinsfiles as operands so an empty index cannot turn the check green.
    const child = spawnSync('bash', [lintScript, ...pipelines], {
      cwd: view, env: { ...namedEnv(scratch), PYTHONSAFEPATH: '1', PYTHONNOUSERSITE: '1' }, stdio: 'inherit',
    });
    if (child.status !== 0) throw child.error || new Error('Jenkinsfile lint failed');
    return;
  }
  if (side === 'berth') git(['init', '--quiet', '--template='], { cwd: view });
  const suites = side === 'berth' ? [berth] :
    readdirSync(join(view, tests)).filter(name => harvestName.test(name)).sort().map(name => tests + name);
  if (!suites.length) throw new Error('empty harvest suite');
  const env = { ...namedEnv(scratch), PATH: process.env.PATH, PYTHONSAFEPATH: '1',
    PYTHONDONTWRITEBYTECODE: '1', PYTHONNOUSERSITE: '1' };
  for (const file of suites) {
    if (!lstatSync(join(view, file)).isFile()) throw new Error('missing Python test ' + file);
    const args = side === 'berth'
      ? ['-m', 'unittest', 'discover', '-s', 'genesis/agentic', '-p', 'berth_test.py'] : [file];
    const child = spawnSync('python3', ['-I', '-B', '-S', ...args], { cwd: view, env, stdio: 'inherit' });
    if (child.error) throw child.error;
    if (child.status !== 0) throw new Error(file + ' failed: ' + (child.signal || child.status));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const scratch = mkdtempSync(join(runTop(), 'python-'));
  try {
    for (const dir of ['tmp', 'home']) mkdirSync(join(scratch, dir));
    // Guest-UID fixtures need traversal to their own world-readable scratch checkout.
    chmodSync(scratch, 0o711);
    chmodSync(join(scratch, 'tmp'), 0o1777);
    run(resolve(import.meta.dirname, '../..'), process.argv[2], scratch);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
