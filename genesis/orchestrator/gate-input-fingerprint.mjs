#!/usr/bin/env node
// gate-input-fingerprint: station CD-no-fingerprint, SHADOW ONLY.
//
// A gate project that declares `inputs` and no manifest `steps` has no step fingerprint
// (gate-evidence.mjs `stepFingerprints` answers 'gate-only inputs, no step fingerprint'), so no
// reuse key exists and pool-policy.json `gate_reuse.withheld` holds it out. This module computes,
// for each such gate, a fingerprint over its DECLARED inputs only, with brit's own glob, gitlink and
// symlink rules, by handing `brit build fingerprint` a scratch manifest with one step per gate carrying
// that gate's `inputs`. The output of that call depends on the step's inputs and the committed content
// they match, not on the step's name or the manifest's path.
//
// It decides nothing and changes no behaviour: nothing imports it, no key is recorded, no verdict is
// reused, no policy is read for a decision. The printed key is a measurement. Turning reuse on for
// any of these gates is integrity-class and needs the steward's ruling.
//
// Scratch manifest: brit finds the repository from the manifest file's directory, so the file is
// written INSIDE the checkout, under a `local-dev/` directory (gitignored by `**/local-dev/`), with a
// unique name, and removed in a `finally`; the directories this call created are removed too.
//
//   node genesis/orchestrator/gate-input-fingerprint.mjs [--commit <rev>] [--root <dir>] [--json]

import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, rmdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { resolveBin } from './gate-evidence.mjs';

const SCRATCH_PARTS = ['genesis', 'local-dev', 'gate-input-fingerprint'];
const NO_FP_PREFIX = 'no step fingerprint';

function readPolicy(root) {
  try {
    return JSON.parse(readFileSync(resolve(root, 'genesis/agentic/pool-policy.json'), 'utf8'));
  } catch {
    return {};
  }
}

/** Classify one registry entry against the pool policy (whole pool-policy.json object). */
export function classifyGate(project, policy = {}) {
  const reuseCfg = policy?.gate_reuse || {};
  const steps = Array.isArray(project.steps) ? project.steps.length : 0;
  const sources = project.inputs?.sources?.length || 0;
  const buildProcess = project.inputs?.buildProcess?.length || 0;
  let cause;
  if (project.run?.kind === 'attested') cause = 'attested';
  else if (steps > 0) cause = 'steps';
  else if (sources + buildProcess > 0) cause = 'inputs-no-steps';
  else cause = 'no-inputs-no-steps';
  const text = reuseCfg.withheld?.[project.name];
  const reason = typeof text === 'string' && text.trim() ? text : null;
  let reuse = 'neither';
  if ((reuseCfg.projects || []).includes(project.name)) reuse = 'enrolled';
  else if (reason) reuse = 'withheld';
  return { name: project.name, steps, sources, buildProcess, cause, reuse, reason };
}

/** Fingerprint a gate's declared inputs at `commit`. Never leaves a file behind. */
export function inputFingerprint(project, commit, options) {
  const result = fingerprintBatch([project], commit, options);
  return result.error ? result : result.rows[0];
}

// A run that is killed cannot remove its own file. Judged by age, not by process id: a run in another
// PID namespace looks gone from here. No run keeps its file longer than brit's 60 s limit below.
const LEFTOVER_MS = 60 * 60 * 1000;
function sweepLeftovers(dir) {
  for (const name of readdirSync(dir).filter(n => /^\.fp-\d+-[0-9a-f]{12}\.json$/.test(n))) {
    try {
      if (Date.now() - statSync(join(dir, name)).mtimeMs > LEFTOVER_MS) rmSync(join(dir, name), { force: true });
    } catch { /* another run removed it first */ }
  }
}

// Stable synthetic names keep project names out of Brit's step namespace.
// Match by step, since Brit may reorder the results.
function fingerprintBatch(projects, commit, { britBin, root, spawn = spawnSync }) {
  if (!britBin) return { error: 'brit not found' };
  const dir = join(root, ...SCRATCH_PARTS);
  const created = [];
  // Remember which directories we create, deepest-last, so only those are removed.
  let probe = root;
  for (const part of SCRATCH_PARTS) {
    probe = join(probe, part);
    if (!existsSync(probe)) created.push(probe);
  }
  const file = join(dir, `.fp-${process.pid}-${randomBytes(6).toString('hex')}.json`);
  try {
    mkdirSync(dir, { recursive: true });
    sweepLeftovers(dir);
    const manifest = {
      manifestVersion: '1.0',
      pipeline: 'gate-input-fingerprint',
      description: 'scratch manifest for a gate-only input fingerprint (shadow)',
      steps: Object.fromEntries(projects.map(({ inputs }, index) => {
        const step = index === 0 ? 'inputs' : 'inputs-' + index;
        return [step, {
          description: 'declared inputs of one gate project',
          depends: [],
          executor: { stage: step, function: null },
          outputs: { artifacts: [], verify: 'true' },
          inputs: {
            sources: [...(inputs?.sources || [])],
            buildProcess: [...(inputs?.buildProcess || [])],
          },
        }];
      })),
    };
    writeFileSync(file, `${JSON.stringify(manifest)}\n`);
    const r = spawn(britBin, ['build', 'fingerprint', file, '--commit', commit], {
      cwd: root,
      encoding: 'utf8',
      timeout: 60_000,
    });
    if (r.error) return { error: `brit did not run: ${r.error.message}` };
    if (r.status !== 0) {
      return { error: `fingerprint failed: ${(r.stderr || '').trim().split('\n').pop() || `exit ${r.status}`}` };
    }
    let parsed;
    try {
      parsed = JSON.parse(r.stdout);
    } catch {
      return { error: 'fingerprint: not JSON' };
    }
    const byStep = new Map();
    for (const row of parsed?.fingerprints ?? []) {
      if (byStep.has(row.step)) return { error: 'fingerprint: duplicate step' };
      byStep.set(row.step, row);
    }
    const rows = [];
    for (const step of Object.keys(manifest.steps)) {
      const row = byStep.get(step);
      if (!row?.fingerprint) return { error: 'fingerprint: absent from output' };
      rows.push({ fingerprint: row.fingerprint, inputCount: row.input_count ?? 0 });
    }
    return { rows };
  } catch (e) {
    return { error: `scratch manifest: ${e.message}` };
  } finally {
    rmSync(file, { force: true });
    for (const d of created.reverse()) {
      try {
        rmdirSync(d); // only succeeds when empty
      } catch {
        // another call's file lives there; leave the directory
      }
    }
  }
}

/** One row per gate project, sorted by name. */
export function report({ root, commit = 'HEAD', env = process.env, spawn = spawnSync }) {
  const policy = readPolicy(root);
  const britBin = resolveBin('brit', ['BRIT_BIN'], env);
  const registry = loadGateRegistry(root);
  const projects = [...registry.values()];
  const rows = projects.map(project => classifyGate(project, policy));
  const gated = rows.filter(row => row.cause === 'inputs-no-steps');
  if (gated.length) {
    const options = { britBin, root, spawn };
    const selected = gated.map(row => registry.get(row.name));
    const batch = fingerprintBatch(selected, commit, options);
    // Retry singly on a failed batch so one malformed gate cannot hide healthy readings.
    gated.forEach((row, index) => {
      if (batch.rows) Object.assign(row, batch.rows[index]);
      else if (gated.length === 1) Object.assign(row, batch);
      else Object.assign(row, inputFingerprint(selected[index], commit, options));
    });
  }
  return rows.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

function reuseText(row) {
  if (row.reuse === 'withheld') return `withheld — ${row.reason}`;
  if (row.reuse === 'enrolled') return 'enrolled, no key today';
  return 'not enrolled';
}

export function formatLines(rows) {
  const lines = [];
  for (const row of rows.filter(r => r.cause === 'inputs-no-steps')) {
    const fp = row.fingerprint
      ? `${row.fingerprint} over ${row.inputCount} inputs`
      : `unavailable (${row.error})`;
    lines.push(`[gate] input-fingerprint (shadow): ${row.name} ${fp}; reuse stays ${reuseText(row)}`);
  }
  const counts = {};
  for (const r of rows) counts[r.cause] = (counts[r.cause] || 0) + 1;
  lines.push(
    `[gate] input-fingerprint (shadow): causes ${Object.keys(counts).sort().map(k => `${k}=${counts[k]}`).join(' ')}`
  );
  const mismatch = rows
    .filter(r => r.reason && r.reason.startsWith(NO_FP_PREFIX) && r.cause !== 'inputs-no-steps')
    .map(r => r.name);
  lines.push(`[gate] input-fingerprint (shadow): withheld for "${NO_FP_PREFIX}" but not inputs-no-steps: ${mismatch.join(', ') || 'none'}`);
  const never = rows.filter(r => r.reuse === 'enrolled' && r.steps === 0).map(r => r.name);
  lines.push(`[gate] input-fingerprint (shadow): enrolled for reuse with no steps (cannot reuse today): ${never.join(', ') || 'none'}`);
  return lines;
}

function parseArgs(argv) {
  const out = { commit: 'HEAD', root: resolve(fileURLToPath(import.meta.url), '../../..'), json: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--json') out.json = true;
    else if (a === '--commit' && argv[i + 1]) out.commit = argv[++i];
    else if (a === '--root' && argv[i + 1]) out.root = resolve(argv[++i]);
    else return { error: `unknown or incomplete argument: ${a}` };
  }
  return out;
}

function main() {
  const args = parseArgs(process.argv.slice(2));
  if (args.error) {
    console.error(`${args.error}\nusage: gate-input-fingerprint.mjs [--commit <rev>] [--root <dir>] [--json]`);
    process.exit(2);
  }
  const rows = report({ root: args.root, commit: args.commit });
  if (args.json) console.log(JSON.stringify(rows, null, 2));
  else console.log(formatLines(rows).join('\n'));
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) main();
