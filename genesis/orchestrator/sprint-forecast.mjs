// Advisory projection. Only the runner decides admission, and only a folded
// request with local capacity can ask this agent to verify a sibling's work.
import { createHash } from 'node:crypto';
import picomatch from 'picomatch';
import { treeEntries } from './suite-inventory.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { stripFunctionSuffix } from './gate-inputs.mjs';
import { execFileSync } from 'node:child_process';
import { affected, localSeconds, mainCheckout } from './gate-impact.mjs';

export function inputs(root, moorings, run = execFileSync) {
  const unavailable = [];
  const paths = new Set();
  const brit = args => run('brit', args, { cwd: root, encoding: 'utf8', timeout: 10000, stdio: 'pipe' });
  function add(path) {
    if (!path) return;
    if (/[,\x00-\x1f]|^["/:]|(^|\/)\.\.(\/|$)/.test(path)) {
      unavailable.push('unsupported path');
    } else paths.add(path);
  }
  try { brit(['diff', '--name-only', 'origin/dev...HEAD']).split('\n').forEach(add); }
  catch { unavailable.push('integration range'); }
  try {
    const rows = brit(['status', '--no-write', '--porcelain=v1', '-z']).split('\0');
    for (let i = 0; i < rows.length; i++) {
      add(rows[i].slice(3));
      if (/^[RC]|^.[RC]/.test(rows[i])) add(rows[++i]);
    }
  } catch { unavailable.push('worktree changes'); }
  const main = mainCheckout(root);
  const prefix = main && root.slice(main.length + 1) + '/';
  for (const m of moorings ?? []) {
    for (let path of m.writes ?? []) {
      if (typeof path !== 'string') continue;
      if (prefix && path.startsWith(prefix)) path = path.slice(prefix.length);
      if (!path.startsWith('.worktrees/') && path !== '**' && path !== '**/*') add(path);
    }
  }
  return { paths: [...paths], unavailable: [...new Set(unavailable)] };
}

// Fingerprint declared inputs at HEAD for comparison only. A root recipe can
// read undeclared files, so the runner retains its conservative tree fallback.
export function declaredInputs(project, entries) {
  const required = [project.manifestPath.replace(/^\.\//, ''), 'justfile',
    'genesis/orchestrator/run-local-gate.sh', 'genesis/orchestrator/gate-runner.mjs'];
  const globs = [...project.inputs.sources, ...project.inputs.buildProcess.map(stripFunctionSuffix)];
  const matches = picomatch(globs, { dot: true });
  const rows = entries.filter(e => required.includes(e.path) || matches(e.path));
  if (required.some(path => !rows.some(e => e.path === path)) || !rows.some(e => !required.includes(e.path)) ||
      rows.some(e => e.mode === '120000')) return null;
  const digest = createHash('sha256').update(JSON.stringify([project.name, globs, rows])).digest('hex');
  return { digest, files: rows.length, scope: 'declared inputs at HEAD', reusable: false };
}

export function forecast({ projects, seconds, builds, delivery, unavailable = [] }) {
  const requests = builds.items.filter(b => !b.historical);
  const byName = new Map(projects.map(p => [p.name, p]));
  const rows = [...new Set([...byName.keys(), ...requests.map(b => b.project)])].map(project => {
    const predicted = byName.get(project);
    const pending = requests.filter(b => b.project === project);
    const running = delivery.gates?.running.filter(g => g.project === project);
    const history = delivery.gates?.executions?.filter(e => e.project === project) ?? [];
    const last = history[0];
    const afterFailureSeconds = history.filter(e => e.afterFailure).reduce((n,e) => n + e.seconds, 0);
    const evidence = builds.items.filter(b => b.project === project && b.historical && (b.use || b.verdicts?.length));
    const estimateSeconds = seconds[project] ?? last?.seconds ?? pending.find(b => b.estimateSeconds != null)?.estimateSeconds ?? null;
    const reasons = predicted?.reasons ?? [];
    const overlap = Boolean(predicted && (running?.length || pending.length));
    const summary = [project, estimateSeconds == null ? 'cost unknown' : '~' + estimateSeconds + 's',
      overlap ? 'possible duplicate' : null,
      evidence.length ? evidence.length + ' recent evidence records · admission unknown' : null,
      afterFailureSeconds ? afterFailureSeconds + 's started after a failure' : null, ...reasons.slice(0, 2),
      running?.length ? 'running locally' : null, last?.reason && 'last run: ' + last.reason,
      ...pending.map(b => b.summary)].filter(Boolean).join(' · ');
    return { kind: 'forecast', project, estimateSeconds, reasons, overlap, pending, last, summary, evidence, afterFailureSeconds,
      predicted: Boolean(predicted), actionable: pending.some(b => b.actionable) };
  }).sort((a,b) => Number(b.actionable) - Number(a.actionable) || (b.estimateSeconds ?? -1) - (a.estimateSeconds ?? -1));
  return { kind: 'forecast', items: rows, unavailable, devices: delivery.devices,
    summary: 'Advisory · ' + rows.length + ' projects · ' + delivery.devices.map(d =>
      (d.device?.slice(-10) ?? '?') + ' ' + d.exchange + ' cargo ' + d.cargo).join(', ') };
}

export function predict(root, view) {
  const { paths, unavailable } = inputs(root, view.delivery.moorings);
  const graph = affected(paths, { root });
  if (graph.fallback) unavailable.push('affected projects');
  if (graph.truncated) unavailable.push('path list truncated');
  if (graph.graph) unavailable.push('using main checkout graph');
  const seconds = localSeconds(mainCheckout(root) ?? root, graph.projects);
  const result = forecast({ ...view, projects: graph.projects, seconds, unavailable: [...view.unavailable, ...unavailable] });
  const targets = result.items.filter(row => ['agentic-tools', 'agentic-shift', 'memory-ceremony'].includes(row.project));
  if (targets.length) {
    try {
      const registry = loadGateRegistry(root);
      const entries = treeEntries(root, 'HEAD');
      for (const row of targets) {
        row.inputs = declaredInputs(registry.get(row.project), entries);
        if (!row.inputs) result.unavailable.push(row.project + ' inputs');
        else row.summary += ' · HEAD inputs ' + row.inputs.digest.slice(0, 12) + ' (shadow)';
      }
    } catch { result.unavailable.push('declared input fingerprints'); }
  }
  return result;
}

// Compare request identities, never estimates, timestamps or display text.
// A failed read cannot close a previously observed request.
export function completePrediction(view) {
  return !view.unavailable.some(reason => ['affected projects', 'integration range',
    'worktree changes', 'path list truncated', 'unsupported path', 'berth status', 'using main checkout graph'].includes(reason));
}

export function fresh(previous, current, baseline = previous) {
  const seen = new Set(previous?.items.flatMap(row => row.pending.filter(b => b.actionable).map(b => b.id)));
  const added = current.items.flatMap(row => row.pending.filter(b => b.actionable && !seen.has(b.id)));
  // Surface newly predicted long gates for coordination, never execution.
  // Use the gate's ten-minute soft threshold. A transient graph gap is not a change.
  if (baseline && completePrediction(baseline) && completePrediction(current)) {
    const prior = new Set(baseline.items.filter(row => row.predicted).map(row => row.project));
    for (const row of current.items) {
      if (row.predicted && !prior.has(row.project) && row.estimateSeconds >= 600 && !row.actionable) {
        added.push({ ...row, kind: 'coordinate', summary: row.summary + ' · coordinate before building' });
      }
    }
  }
  return added;
}
