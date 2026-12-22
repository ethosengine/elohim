// Static execution witnesses for the declared-read selector. Never run the recipe to discover it.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { basename, dirname, posix, resolve } from 'node:path';
import { RUSTUP_GUARD } from './gate-rustup-guard.mjs';

const hash = text => createHash('sha256').update(text).digest('hex');

// Complex shell is opaque. These two reviewed eprfs forms occur in the landing evidence.
// The historical inline program runs the workspace with default features and skips the live legs.
// The current script also enables blob-store. Drift in either program leaves only a candidate.
const inlineWorkspace = '57ca366faa31659da57ddc2a9acface548fc59ce347d1ac3c0ed69c6bee3be62';
const inlineBlobWorkspace = '52fa9d3ba1dd6611b4011b5a484099453bd7c03c9da4f8b8bc106b936a1762a9';
const workspaceScript = '9fb6aa213d0d00ccf0bd81d91187dac17dc90d17720d152c210faa299c2b1680';
const liveScript = '8f10507708987b47fa0a2b64808c9f5f14f7889f96e67a09a99d8a382aef72e9';

export function recipeBody(project, read) {
  const cwd = project.run.kind === 'just' ? project.dir : '.';
  const text = read(posix.join(cwd, 'justfile'));
  const lines = text.split('\n');
  const header = lines.indexOf(project.run.recipe + ':');
  if (header < 0) return '';
  const body = [];
  for (const line of lines.slice(header + 1)) {
    if (!/^\s+\S/.test(line)) break;
    body.push(line);
  }
  return body.join('\n');
}

function cargoLegs(project, read) {
  const body = recipeBody(project, read);
  let cwd = project.run.kind === 'just' ? project.dir : '.';
  if (project.run.kind === 'root-just' && project.run.cargo.workspace === 'elohim/eprfs') {
    const historical = hash(body) === inlineWorkspace;
    const script = body.trim().match(/^bash (genesis\/orchestrator\/gate-eprfs(?:-live-corpus)?\.sh)$/);
    const program = script ? read(script[1]) : '';
    if (historical || hash(body) === inlineBlobWorkspace || hash(program) === workspaceScript) {
      return [parseLeg('elohim/eprfs', '--workspace' + (historical ? '' : ' --features elohim-epr-cli/blob-store') + ' -- --skip live_corpus_')];
    }
    if (hash(program) === liveScript) {
      const targets = program.match(/^for target in ([\w ]+); do$/m)[1].split(' ');
      return targets.map(target => parseLeg('elohim/eprfs', '--workspace --features elohim-epr-cli/blob-store --test ' + target + ' -- live_corpus_'));
    }
  }
  let command = body.trim().replace(/\\\n\s*/g, ' ');
  const cd = command.match(/^cd ([\w./-]+) && /);
  if (cd) { cwd = posix.join(cwd, cd[1]); command = command.slice(cd[0].length); }
  if (posix.isAbsolute(cwd) || cwd === '..' || cwd.startsWith('../') || /[\n;$|&`<>]/.test(command)) return [];
  const direct = command.match(/^cargo test(?: (.*))?$/);
  if (direct) return [parseLeg(cwd, direct[1] || '')].filter(Boolean);
  const steps = command.split(/\s+:::\s+/);
  if (!/^bash (?:"{{justfile_directory\(\)}}\/genesis\/orchestrator\/gate-steps\.sh"|(?:\.\.\/)+genesis\/orchestrator\/gate-steps\.sh) /.test(steps[0])) return [];
  return steps.flatMap(step => {
    const args = step.match(/^test -- (?:env CARGO_BUILD_JOBS=\d+ )?cargo test(?: (.*))?$/);
    return args ? [parseLeg(cwd, args[1] || '')].filter(Boolean) : [];
  });
}

function parseLeg(cwd, args) {
  const leg = { cwd, packages: [], features: [], defaults: true };
  const words = args.split(/\s+/).filter(Boolean);
  while (words.length) {
    const flag = words.shift();
    if (flag === '--') {
      if (words.length === 2 && words[0] === '--skip') leg.skip = words[1];
      else if (words.length === 1 && /^\w+(?:::\w+)*(?:::)?$/.test(words[0])) leg.filter = words[0];
      else return null;
      break;
    }
    if (['--locked', '--no-fail-fast', '--all-targets'].includes(flag)) continue;
    if (flag === '--workspace') leg.workspace = true;
    else if (flag === '--all-features') leg.allFeatures = true;
    else if (flag === '--no-default-features') leg.defaults = false;
    else if (flag === '--lib') leg.kind = 'lib';
    else if (['--test', '--bin', '-p', '--features'].includes(flag) && /^[\w/,.-]+$/.test(words[0] || '')) {
      const value = words.shift();
      if (flag === '-p') leg.packages.push(value);
      else if (flag === '--features') leg.features.push(...value.split(','));
      else { leg.kind = flag.slice(2); leg.target = value; }
    } else return null;
  }
  return leg;
}

export function recipeReader(root, read, hasModule) {
  const workspaces = new Map();
  const recipes = new Map();
  function metadata(cwd) {
    if (!workspaces.has(cwd)) {
      // About 0.03 s on a quiet device; 5 s ran out on a loaded one. The hook bounds the whole
      // selector at 60 s, so one stuck cargo still leaves time to report what is missing.
      const result = spawnSync('cargo', ['metadata', '--offline', '--no-deps', '--format-version', '1'], {
        cwd: resolve(root, cwd), env: { ...process.env, ...RUSTUP_GUARD }, encoding: 'utf8', timeout: 30_000, maxBuffer: 8 * 1024 * 1024,
      });
      workspaces.set(cwd, result.status === 0 ? { graph: JSON.parse(result.stdout) }
        : { cause: result.error?.code || 'exit ' + (result.status ?? result.signal) });
    }
    const { graph, cause } = workspaces.get(cwd);
    if (!graph) throw new Error('Cargo target inventory unavailable for ' + cwd + ' (' + cause + ')');
    return graph;
  }
  return (project, crate, file, testWitness) => {
    if (!recipes.has(project.name)) recipes.set(project.name, cargoLegs(project, read));
    for (const leg of recipes.get(project.name)) {
      const graph = metadata(leg.cwd);
      const pkg = graph.packages.find(p => dirname(p.manifest_path) === crate);
      if (!pkg || !graph.workspace_members.includes(pkg.id)) continue;
      if (leg.packages.length ? !leg.packages.includes(pkg.name) :
        !leg.workspace && !graph.workspace_default_members.includes(pkg.id)) continue;
      const enabled = new Set(leg.allFeatures ? Object.keys(pkg.features) : []);
      if (leg.defaults && pkg.features.default) enabled.add('default');
      for (const f of leg.features) {
        if (!f.includes('/')) enabled.add(f);
        else if (f.startsWith(pkg.name + '/')) enabled.add(f.split('/')[1]);
      }
      for (const feature of enabled) for (const child of pkg.features[feature] || []) enabled.add(child);
      for (const target of pkg.targets) {
        if (!target.test || (leg.kind && !target.kind.includes(leg.kind)) || (leg.target && leg.target !== target.name) ||
            (target['required-features'] || []).some(f => !enabled.has(f))) continue;
        // libtest matches a filter or --skip against the test's path inside its target:
        // a sibling module's tests are named <module>::…, the target root's carry no prefix.
        let modulePath = [];
        if (target.src_path !== resolve(root, file)) {
          // A literal sibling module of an executed crate root. Attributes/path overrides,
          // nested modules and ambiguous imports need a fuller Rust resolver.
          if (!['bin', 'lib'].includes(target.kind[0]) || dirname(target.src_path) !== dirname(resolve(root, file))) continue;
          const entry = read(posix.relative(root, target.src_path));
          const name = basename(file, '.rs');
          if (!hasModule(entry, name)) continue;
          modulePath = [name];
        }
        const test = testWitness(leg, enabled, modulePath);
        if (test) return project.run.recipe + ' in ' + leg.cwd + ' / ' + pkg.name + ' / ' + target.kind[0] + ' ' + target.name + ' / ' + test;
      }
    }
    return null;
  };
}
