// One leg of gate-machinery-coverage.test.mjs per process. Each inventory is a chain of blocking
// subprocess calls, so independent gates only run side by side in processes of their own (worker
// threads serialise on the one address space every spawn must copy: 188 s against 247 s one by one,
// for twice the CPU). A leg starts with empty module caches and is handed the environment its calls
// read. It returns what the calls answered; the test makes every assertion.
import { fork } from 'node:child_process';
import { fileURLToPath } from 'node:url';

import { execRootExpectation } from './gate-evidence.mjs';
import { gateMachineryInventoryAt, recipeProgramInventoryAt } from './gate-recipe-key.mjs';
import { inLanes } from './test-lanes.mjs';

const HERE = fileURLToPath(import.meta.url);
const LEG_ARG = 'machinery-leg';
const machineryOf = ({ digest, unavailable, unresolved, programs }) =>
  ({ digest, unavailable, unresolved, programs: { digest: programs.digest } });

const LEGS = {
  /** The recipe's own inventory and, when it resolves, the gate's whole machinery. */
  registered({ root, commit, recipe, options }) {
    const { digest, unresolved } = recipeProgramInventoryAt(root, commit, recipe, options);
    return { inventory: { digest, unresolved },
      machinery: digest ? machineryOf(gateMachineryInventoryAt(root, commit, recipe, options)) : null };
  },
  /** A fresh machinery inventory and the execution-root expectation, in one environment. */
  floor({ root, commit, recipe, options, name }) {
    const machinery = machineryOf(gateMachineryInventoryAt(root, commit, recipe, { ...options, fresh: true }));
    const { ok, why } = execRootExpectation({ root, execRoot: commit, commit, project: name, env: options.env });
    return { machinery, expectation: { ok, why } };
  },
};

/** The answers of `legs` ({ kind, ...arguments }), in order, `width` at a time. */
export const runLegs = (legs, width) => inLanes(legs, width, leg => new Promise((resolve, reject) => {
  // The test runner's own options (--test) are not the leg's.
  const child = fork(HERE, [LEG_ARG], { execArgv: [] });
  let answer;
  child.once('message', message => { answer = message; });
  child.once('error', reject);
  child.once('close', (code, signal) => {
    if (code === 0 && answer) resolve(answer);
    else reject(new Error(`${leg.kind} leg ${leg.name} ended ${signal || code} without an answer`));
  });
  child.send(leg);
}));

if (process.argv[1] === HERE && process.argv[2] === LEG_ARG) {
  process.once('message', ({ kind, ...leg }) => {
    process.send(LEGS[kind](leg), () => process.disconnect());
  });
}
