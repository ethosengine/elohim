// Run this file outside the pinned checkout. Its cwd is the checkout being measured.
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const root = process.cwd();
const moduleAt = name => import(pathToFileURL(resolve(root, 'genesis/orchestrator', name)));
const { gateKeyMaterial, resolveBin } = await moduleAt('gate-evidence.mjs');
const { gateChildEnv } = await moduleAt('gate-runner.mjs');
const { loadGateRegistry } = await moduleAt('pipeline-registry.mjs');
const { resolveGateInputs } = await moduleAt('gate-inputs.mjs');
const [name, commit] = process.argv.slice(2);
if (!['doorway', 'orchestrator', 'eprfs'].includes(name) || !/^[0-9a-f]{40}$/.test(commit ?? '')) {
  throw new Error('usage: node read-material.mjs <doorway|orchestrator|eprfs> <full checked-out commit>');
}
const project = loadGateRegistry(root).get(name);
const env = gateChildEnv(project, process.env, root);
// The runner drops a caller's selection before it computes a key (gate-runner.mjs).
delete env.GATE_CARGO_PACKAGES;
const britBin = resolveBin('brit', ['BRIT_BIN'], env);
const inputs = resolveGateInputs({ env, britBin });
const cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}');
const result = gateKeyMaterial(project, { root, commit, env, inputs, cargoEnv, britBin });
if (!result.key || !result.material) throw new Error(result.line || 'closure unavailable');
process.stderr.write(name + ' ' + result.key + '\n');
process.stdout.write(result.material);
