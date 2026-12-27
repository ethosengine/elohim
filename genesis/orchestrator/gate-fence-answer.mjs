// What a gate may believe of the native fence check (`epr flow gate-fence`), and nothing else.
// The hook asks before any gate (gate-fence-ask.mjs) and hands every gate one file. The file is only
// as good as its binding: a gate reads it for its own commit, destination, reader release and table,
// or not at all. Whatever is missing or differs is a `why`, never a weaker answer.

import { createHash } from 'node:crypto';
import { closeSync, constants, fstatSync, openSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { DEVICE_EPR_READS_ENV, deviceHead } from './device-epr.mjs';
import { FENCE_SCOPE_TABLE, NO_NATIVE_ANSWER } from './gate-fence-scope.mjs';

export const FENCE_ANSWER_SCHEMA = 'gate-fence@1';
export const FENCE_FILE_SCHEMA = 'gate-fence-file@1';

const WHOLE_STEPS = ['destination', 'table', 'shared-judge', 'verifier', 'grant', 'checkout', 'reader'];
// A step that is decided by paths names them.
const STEP_LIST = { 'shared-judge': 'judge', verifier: 'verifier', grant: 'grant', checkout: 'checkout' };
const LISTS = ['judge', 'verifier', 'grant', 'substrate', 'checkout'];
const KEYS = ['schema', 'candidate', 'destination', 'ref', 'base', 'table', 'reader', 'answer', 'step', 'why', ...LISTS];

const isId = value => typeof value === 'string' && /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(value) && !/^0+$/.test(value);
const absent = value => value === null || value === '';
const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const exactly = (value, keys) => isObject(value) && Object.keys(value).sort().join() === [...keys].sort().join();

/** The first field of the verb's object that is not what gate-fence@1 says, or null when all are. */
export function malformedAnswer(value) {
  if (!isObject(value) || value.schema !== FENCE_ANSWER_SCHEMA) return 'schema';
  const missing = KEYS.find(key => !Object.hasOwn(value, key));
  if (missing) return missing;
  if (Object.keys(value).some(key => !KEYS.includes(key))) return 'field this reader does not know';
  if (!isId(value.candidate)) return 'candidate';
  if (!isId(value.destination)) return 'destination';
  if (typeof value.ref !== 'string' || !/^refs\/heads\/\S+$/.test(value.ref)) return 'ref';
  const whole = value.answer === 'whole-push';
  if (!whole && value.answer !== 'judge-unchanged') return 'answer';
  if (whole ? !WHOLE_STEPS.includes(value.step) : value.step !== 'none') return 'step';
  if (typeof value.why !== 'string' || /[\r\n]/.test(value.why) || (value.why === '') === whole) return 'why';
  // Only a refusal about the destination or its table may leave out what it could not read there.
  const early = value.step === 'destination' || value.step === 'table';
  if (!isId(value.base) && !(value.step === 'destination' && absent(value.base))) return 'base';
  const { table, reader } = value;
  if (!exactly(table, ['path', 'blob', 'version']) || table.path !== FENCE_SCOPE_TABLE) return 'table.path';
  if (!isId(table.blob) && !(early && absent(table.blob))) return 'table.blob';
  if (table.version !== 2 && !early) return 'table.version';
  if (!exactly(reader, ['cid', 'commit', 'onDestination']) || typeof reader.cid !== 'string' || !reader.cid) return 'reader.cid';
  if (!isId(reader.commit)) return 'reader.commit';
  if (typeof reader.onDestination !== 'boolean' || (!whole && !reader.onDestination)) return 'reader.onDestination';
  for (const list of LISTS) {
    const paths = value[list];
    if (!Array.isArray(paths) || paths.some(path => typeof path !== 'string' || !path)) return list;
    // An unchanged judge names nothing that would have changed it.
    if (!whole && list !== 'substrate' && paths.length) return list;
  }
  const deciding = STEP_LIST[value.step];
  return deciding && !value[deciding].length ? deciding : null;
}

/** The first thing the answer is not about, or null when it is about exactly this push. */
export function unboundAnswer(answer, { head, ref, tip, reader }) {
  if (answer.candidate !== head) return 'candidate';
  if (answer.destination !== tip) return 'destination';
  if (answer.ref !== ref) return 'ref';
  if (!reader || answer.reader.cid !== reader.cid) return 'reader.cid';
  return answer.reader.commit === reader.commit ? null : 'reader.commit';
}

/**
 * A file's bytes, read only when it is a regular one. A pipe that nobody writes to would hold its reader for
 * ever, and no limit on a started program reaches that, so the open does not wait and the open file is judged.
 */
export function readRegular(path) {
  const file = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK);
  try {
    if (!fstatSync(file).isFile()) throw new Error(`${path} is not a regular file`);
    return readFileSync(file);
  } finally { closeSync(file); }
}

/**
 * What the hook's file says, before anyone asks what it is about: `{ answer }` when it holds a well-formed
 * one, or `{ why }`. `told` marks a cause the hook has printed itself, so nobody says it again.
 */
export function readFenceFile(env, readFile = readRegular) {
  const { GATE_FENCE_ANSWER: file, GATE_FENCE_ANSWER_SHA256: digest } = env;
  if (!file && !digest) return { why: NO_NATIVE_ANSWER };
  if (!file || !digest) return { why: 'half of the hand-over is missing' };
  let bytes;
  try { bytes = readFile(file); } catch { return { why: 'file unreadable' }; }
  if (createHash('sha256').update(bytes).digest('hex') !== digest) return { why: 'digest differs' };
  let value;
  try { value = JSON.parse(bytes.toString('utf8')); } catch { return { why: 'file is not JSON' }; }
  if (!isObject(value) || value.schema !== FENCE_FILE_SCHEMA) return { why: 'file schema' };
  if (exactly(value, ['schema', 'why']) && typeof value.why === 'string' && value.why) return { why: value.why, told: true };
  if (!exactly(value, ['schema', 'answer'])) return { why: 'file holds neither an answer nor a cause' };
  const malformed = malformedAnswer(value.answer);
  return malformed ? { why: `malformed ${malformed}` } : { answer: value.answer };
}

/**
 * The hook's answer for this gate: `{ answer }`, or `{ why }` that names the field which differs.
 * `head` is this gate's commit; `ref` and `tip` are the one branch of GATE_FENCE_REFS; `reader` is the
 * installed release the sibling read used; `tableBlob` is the table's blob at the tip, null for none.
 */
export function readFenceAnswer({ env, head, ref, tip, reader, tableBlob, readFile = readRegular }) {
  const said = readFenceFile(env, readFile);
  if (!said.answer) return said;
  const other = unboundAnswer(said.answer, { head, ref, tip, reader });
  if (other) return { why: `${other} differs` };
  if ((said.answer.table.blob || null) !== tableBlob) return { why: 'table.blob differs' };
  return said;
}

/**
 * The installed epr with the release record that says what it was built from: `{ path, cid, commit }`,
 * or null when the record does not vouch for a clean epr build. Throws when it cannot be read. The hook's
 * ask and the gate's sibling read both take the release from here, so they name it alike. Only measurements
 * ask, so the read is not added to the record by which an enclosing runner may turn its gate red.
 */
export function installedRelease({ [DEVICE_EPR_READS_ENV]: _record, ...env }) {
  const installed = deviceHead({ env });
  const release = JSON.parse(readRegular(join(dirname(installed.path), 'record.json')).toString('utf8'));
  return release.cid === installed.cid && release.treeClean === true && release.tool === 'epr'
    ? { path: installed.path, cid: installed.cid, commit: release.sourceCommit } : null;
}
