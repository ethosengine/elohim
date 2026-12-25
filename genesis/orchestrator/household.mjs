// The name of a household in a record, and the one way to ask whether a household is running.
// A name is what its peers answered: {"peers":{"<peer name>":"<transport id>"}}. It holds no URL,
// path or agent key, because it crosses between devices in a signed result (epr's gate_produce.rs
// checks the same shape).
import { spawnSync } from 'node:child_process';
import { isAbsolute } from 'node:path';
import { fileURLToPath } from 'node:url';

export const PEER_NAME = /^[a-z][a-z0-9-]{0,31}$/;
export const PEER_ID = /^[A-Za-z0-9]{20,128}$/;
/**
 * What a decline may say was missing: the same closed list `epr flow intend --declined capacity --missing`
 * takes. A check answers with the file, a peer, or that the processes which serve the peers cannot be read.
 * The others are a carrier's: the household changed during the run, somebody else holds it, or a session
 * here asked for it back.
 */
export const MISSING = /^(?:household-(?:fixture|changed|unreadable|peer-[a-z][a-z0-9-]{0,31})|mesh-(?:held|wanted))$/;
/** In a carried run's result directory: {why, missing?}, why the run lost its household, so that its end is no red. */
export const HOUSEHOLD_LOST = 'household-lost';
const CHECK = fileURLToPath(new URL('../agentic/compute/household-check.mjs', import.meta.url));

const isObject = value => value !== null && typeof value === 'object' && !Array.isArray(value);

/** `value` as a household name with its peers in order, or null when it is anything else. */
export function householdOf(value) {
  if (!isObject(value) || Object.keys(value).join() !== 'peers' || !isObject(value.peers)) return null;
  const peers = Object.entries(value.peers).sort(([a], [b]) => (a < b ? -1 : 1));
  if (peers.length < 2 || peers.length > 16) return null;
  if (peers.some(([name, id]) => !PEER_NAME.test(name) || typeof id !== 'string' || !PEER_ID.test(id))) return null;
  if (new Set(peers.map(([, id]) => id)).size !== peers.length) return null;
  return { peers: Object.fromEntries(peers) };
}

/**
 * Ask the household in `dir`: `{ household, addresses, processes }` when every peer it names answers
 * (`processes`: which processes serve each, for a comparison on this device alone), else `{ missing }`, the tokens
 * of what does not, or `{ why }` when the check itself gave no answer.
 */
export function askHousehold(dir, { spawn = spawnSync } = {}) {
  if (typeof dir !== 'string' || !isAbsolute(dir)) return { missing: ['household-fixture'] };
  const run = spawn(process.execPath, [CHECK, '--household', dir, '--addresses'],
    { encoding: 'utf8', timeout: 15_000, env: { PATH: '/usr/bin:/bin' }, stdio: ['ignore', 'pipe', 'pipe'] });
  let answer;
  try { answer = JSON.parse(run.stdout); } catch { /* no answer */ }
  const household = run.status === 0 && answer?.ok === true ? householdOf(answer.household) : null;
  if (household && Object.keys(household.peers).every(name => [answer.addresses, answer.processes].every(told => typeof told?.[name] === 'string'))) {
    return { household, addresses: answer.addresses, processes: answer.processes };
  }
  const missing = run.status === 1 && answer?.ok === false && Array.isArray(answer.missing) ? answer.missing : [];
  if (missing.length && missing.every(token => MISSING.test(token))) return { missing };
  return { why: 'unknown, its check gave no answer: '
    + String(run.error?.message || run.stderr || `exit ${run.status}`).trim().split('\n')[0] };
}

/** One line for a person: what is missing, or null for a household that runs. */
export function householdProblem({ household, missing, why }) {
  if (missing?.[0] === 'household-unreadable') return 'not usable here, the processes that serve it cannot be read';
  return household ? null : missing ? `not running here, missing ${missing.join(', ')}` : why;
}

/** Peer names with the end of each id, for one line of text. */
export const householdLine = ({ peers }) => Object.entries(peers).map(([name, id]) => `${name} …${id.slice(-8)}`).join(', ');
