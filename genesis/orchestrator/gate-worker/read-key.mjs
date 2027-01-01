// Print the closure key of one gate at one commit, and on a second line the closure material, whose SHA-256
// is that key: `node <this file> <project> <commit>`, run in the candidate's checkout. The program is the one beside this file, from dev. The candidate is data: its
// own copies of these modules are never loaded, so it cannot choose the key that is reported.
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gateEvidence } from '../gate-evidence.mjs';
import { gateChildEnv } from '../gate-runner.mjs';
import { loadGateRegistry } from '../pipeline-registry.mjs';

const trusted = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const candidate = process.cwd();
const [name, commit] = process.argv.slice(2);
const project = loadGateRegistry(candidate).get(name);
const known = loadGateRegistry(trusted).get(name);
if (!project || !known) throw new Error(`no gate project ${name} ${known ? 'at the commit' : 'on dev'}`);
// The candidate's manifest is key material. The environment that evaluates it comes from dev.
const quiet = { warn: () => {} };
const env = gateChildEnv(known, process.env, trusted, quiet);
delete env.GATE_EVIDENCE;
delete env.GATE_CARGO_PACKAGES;
const evidence = gateEvidence(project, {
  env, root: candidate, commit, cargoEnv: JSON.parse(env.GATE_CARGO_ENV || '{}'), ...quiet,
});
if (!evidence.key) throw new Error(evidence.line || 'closure unavailable');
// A key made without the pinned compiler is well formed and equals no device's key.
if (JSON.parse(evidence.material).rustc === null) throw new Error('toolchain unavailable');
if (evidence.dirty !== false) throw new Error('the checkout is not the commit');
// The material is JSON without whitespace, so it is one line whatever the candidate's manifest holds.
process.stdout.write(`${evidence.key}\n${evidence.material}\n`);
