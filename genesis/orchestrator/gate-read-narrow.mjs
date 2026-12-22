#!/usr/bin/env node
// gate-read-narrow.mjs: station Attest-narrow-cargo-reads as a SHADOW. Beside the real key of a cargo
// gate that declares elohim/eprfs/device-runtime whole, it says what that gate's key would be if the
// crate were narrowed to `src/**` and `Cargo.toml` in BOTH rows that name it: the audited `reads` row and
// the step-input row. No manifest is edited, no decision, key or record reads the answer, and there is no
// `on`: turning a narrowed key on is integrity-class and waits for the steward's ruling.
//
// What the narrowed key keeps: every other row, and every other read, byte for byte as the real key has
// them. It excludes no dependency test (the read-shadow's fix 1 did, and was found unsound).
//
// What it may leave out: a file of the crate the gate's own recipe reads. `cargo fmt --all` formats every
// local path dependency, its tests/** included, so for a recipe that runs it the narrowed read omits
// files the gate judges. `omits` names them and the line says so; such a narrowed key must not be used.
//
// CLI (read-only, for a replay over two commits):
//   node gate-read-narrow.mjs [--root <checkout>] <base> <head> [gate...]
// The manifests brit reads are the checkout's, so replay from a checkout at <head>.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { posix, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { gateKeyMaterials } from './gate-evidence.mjs';
import { RECIPE_PROGRAMS } from './gate-governance-paths.mjs';
import {
  NARROW_CRATE, formatsPathDependencies, narrowApplies, narrowKeep, readCovers,
} from './gate-input-audit.mjs';
import { recipeBody } from './gate-read-recipe.mjs';
import { ciGlobMatch } from './graph-walker.mjs';

/** `GATE_READ_NARROW=off|shadow`, default shadow. There is no `on`: any other value reads as shadow. */
export function narrowMode(env = process.env) {
  return env?.GATE_READ_NARROW === 'off' ? 'off' : 'shadow';
}

/** Whether the shadow has anything to say about this gate: its steps declare the crate whole. */
export function narrowProject(project, { root, readFile = readFileSync, crate = NARROW_CRATE }) {
  if (!project.run?.cargo || !project.steps?.length) return false;
  try {
    const manifest = JSON.parse(readFile(resolve(root, project.manifestPath), 'utf8'));
    return narrowApplies(project, project.steps.flatMap(step => manifest.steps[step].inputs?.sources || []), crate);
  } catch {
    return false;
  }
}

/**
 * The files of the crate this gate's recipe reads and the narrowed read leaves out, at `commit`:
 * `[{ path, by }]`. Only the one reader found is looked for, `cargo fmt --all` in the recipe or in a
 * program it names; an empty answer is not a proof that no other step reads the crate.
 */
export function omittedReads(project, { root, commit, spawn = spawnSync, crate = NARROW_CRATE }) {
  const git = args => {
    const r = spawn('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 });
    if (r?.status !== 0) throw new Error(`git ${args[0]} failed while reading the recipe`);
    return r.stdout;
  };
  const show = path => git(['show', `${commit}:${path}`]);
  const programs = project.run.kind === 'root-just' ? RECIPE_PROGRAMS[project.run.recipe] || [] : [];
  const text = [recipeBody(project, show), ...programs.map(show)].join('\n');
  if (!formatsPathDependencies(text)) return [];
  const keep = narrowKeep(crate);
  return git(['ls-tree', '-r', '--name-only', '-z', commit, '--', crate]).split('\0')
    .filter(path => path.endsWith('.rs') && !keep.some(glob => ciGlobMatch(path, glob)))
    // Rustfmt follows the crate's targets; a fixture tree below tests/ is not a target.
    .filter(path => /^tests\/[^/]+\.rs$|^(benches|examples)\/|^build\.rs$/.test(path.slice(crate.length + 1)))
    .map(path => ({ path, by: 'cargo fmt --all' }));
}

/** Top-level rows of the closure material that differ. */
function rowsMoved(before, after) {
  const a = JSON.parse(before);
  const b = JSON.parse(after);
  return [...new Set([...Object.keys(a), ...Object.keys(b)])]
    .filter(key => JSON.stringify(a[key]) !== JSON.stringify(b[key])).sort();
}

/** Which of `changed` the narrowed key reads: its reads row, its step-input row, or the gate's own files. */
export function readBy(changed, narrow, project) {
  return changed.filter(file => narrow.paths.some(path => readCovers(path, file))
    || narrow.globs.some(glob => ciGlobMatch(file, glob))
    || file === project.manifestPath || file.startsWith(`${project.dir}/`));
}

/**
 * The real and the narrowed key of one gate at `commit` and, with a `base`, whether each moved since it:
 * `{ real, narrowed, narrow, omits, moved }`, or `{ why }` when there is no narrowed key. `expect` is the
 * real key the caller already decided on: a reading beside any other key would describe another closure.
 */
export function narrowReading(project, {
  root, commit, base = null, changed = [], env, cargoEnv, spawn = spawnSync, inputs = null, britBin, crate = NARROW_CRATE, expect = null,
}) {
  const shared = {};
  const at = rev => {
    const { results } = gateKeyMaterials(project, {
      root, env, cargoEnv, spawn, inputs, commit: rev, shared, ...(britBin ? { britBin } : {}),
      variants: [{ name: 'real', variant: {} }, { name: 'narrow', variant: { narrowCrate: crate } }],
    });
    const [real, narrowed] = results.map(result => result.closure);
    const missing = [real, narrowed].find(closure => !closure.key);
    return missing ? { why: missing.line } : { real, narrowed };
  };
  const head = at(commit);
  if (head.why) return head;
  if (expect && head.real.key !== expect) return { why: 'the real key was not reproduced; the tree moved under the gate' };
  const out = {
    real: head.real.key, narrowed: head.narrowed.key, narrow: head.narrowed.narrow,
    omits: omittedReads(project, { root, commit, spawn, crate }), moved: null,
  };
  if (!base) return out;
  const before = at(base);
  if (before.why) return { ...out, baseWhy: before.why };
  const side = (a, b) => (a.key === b.key ? { held: true, rows: [] } : { held: false, rows: rowsMoved(a.material, b.material) });
  return {
    ...out,
    moved: {
      base, real: side(before.real, head.real), narrowed: side(before.narrowed, head.narrowed),
      files: readBy(changed, head.narrowed.narrow, project),
    },
  };
}

const some = (list, n = 3) => `${list.slice(0, n).join(', ')}${list.length > n ? ` and ${list.length - n} more` : ''}`;
const firstLine = text => String(text).split('\n')[0];

/** The one line. */
export function narrowLine(name, reading, crate = NARROW_CRATE) {
  const head = `[gate] ${name} read-narrow (shadow):`;
  if (reading.why) return `${head} no reading (${firstLine(reading.why)})`;
  const parts = [`real key ${reading.real.slice(0, 12)}, narrowed key ${reading.narrowed.slice(0, 12)} with ${crate} read as src/** and Cargo.toml in the reads and step-input rows`];
  if (reading.moved) {
    const { base, real, narrowed, files } = reading.moved;
    const say = side => (side.held ? 'held' : `moved [${side.rows.join(' ')}]`);
    const on = files.length ? ` on ${some(files)}` : ' on no changed file it reads';
    parts.push(`since ${base.slice(0, 9)}: real ${say(real)}, narrowed ${say(narrowed)}${narrowed.held ? '' : on}`);
  } else if (reading.baseWhy) {
    parts.push(`no movement read (${firstLine(reading.baseWhy)})`);
  }
  const { blockers, outside } = reading.narrow;
  if (blockers.length) parts.push(`NOT NARROWED: ${some(blockers.map(row => `${row.file}:${row.line} reads ${row.path}`))}`);
  if (outside.length) parts.push(`still keyed outside it: ${some(outside)}`);
  if (reading.omits.length) {
    const files = some(reading.omits.map(row => posix.relative(crate, row.path)), 2);
    parts.push(`OMITS ${reading.omits.length} files this gate reads (${files}; ${reading.omits[0].by}), so this narrowed key is unsound for it`);
  }
  return `${head} ${parts.join('; ')} | decides nothing`;
}

async function main(argv) {
  let root = resolve(fileURLToPath(new URL('../..', import.meta.url)));
  if (argv[0] === '--root') { root = resolve(argv[1]); argv = argv.slice(2); }
  const [from, to, ...only] = argv;
  if (!from || !to) throw new Error('usage: node gate-read-narrow.mjs [--root <checkout>] <base> <head> [gate...]');
  const { loadGateRegistry } = await import('./pipeline-registry.mjs');
  const { gateChildEnv } = await import('./gate-runner.mjs');
  const git = args => {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 });
    if (r.status !== 0) throw new Error(`git ${args.join(' ')}: ${r.stderr.trim()}`);
    return r.stdout;
  };
  const [base, commit] = [from, to].map(rev => git(['rev-parse', '--verify', `${rev}^{commit}`]).trim());
  const changed = git(['diff', '--name-only', '--no-renames', '-z', base, commit]).split('\0').filter(Boolean);
  const registry = loadGateRegistry(root);
  const names = only.length ? only
    : [...registry.values()].filter(project => narrowProject(project, { root })).map(project => project.name);
  console.log(`base ${base}\nhead ${commit}\nchanged ${changed.length} files`);
  let failed = 0;
  for (const name of names) {
    const project = registry.get(name);
    if (!project) throw new Error(`unknown gate ${name}`);
    const env = gateChildEnv(project, process.env, root, { warn: () => {} });
    const started = Date.now();
    const reading = narrowReading(project, { root, commit, base, changed, env, cargoEnv: JSON.parse(env.GATE_CARGO_ENV || '{}') });
    console.log(`${narrowLine(name, reading)} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
    if (reading.why || !reading.moved) { failed = 1; continue; }
    if (!reading.moved.narrowed.held) {
      for (const file of reading.moved.files) console.log(`  ${name} reads moved file ${file}`);
    }
    for (const row of reading.omits) console.log(`  ${name} OMITTED read ${row.path} (${row.by})`);
  }
  return failed;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    code => { process.exitCode = code; },
    error => { console.error(error.message); process.exitCode = 1; },
  );
}
