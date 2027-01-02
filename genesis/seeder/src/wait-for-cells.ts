/**
 * Wait for cells: hold the seed until every peer's conductor runs its cells.
 *
 * A restarted conductor opens its admin port within seconds and only then
 * starts its apps, one app after another. On alpha that took between 3 and 37
 * minutes per peer (2027-01-01). Until it is done a zome call answers
 * CellDisabled, and installing an app for a new hosted person times out.
 * Genesis #1876 seeded in that window: four people were refused, and two
 * sign-up steps timed out because the conductor that hosts new people had not
 * finished. Neither a TCP connect nor the total of running cells shows this.
 *
 * Each peer is asked two things over its admin port: which cells its enabled
 * apps have (`listApps`), and which cells run (`listCellIds`). It is ready when
 * every cell of every enabled app runs. An app that is installed and not
 * enabled is not waited for: the conductor never starts it.
 *
 * Usage: tsx src/wait-for-cells.ts <conductor app URLs, comma-separated> [not-ready file]
 *   URLs take the forms CONDUCTOR_URLS takes (see seed-conductor-identities.ts).
 *   The not-ready file receives one line naming each peer that is not ready.
 *
 * Environment:
 *   INSTALLED_APP_ID      the peer's own app id (default: elohim)
 *   CELLS_LIMIT_S         longest wait for any peer (default: 2400)
 *   CELLS_NO_ANSWER_S     longest wait for an admin port that does not answer (default: 300)
 *   CELLS_HOSTED_STALL_S  once the peer's own app runs, longest wait without one
 *                         more hosted cell starting (default: 300)
 *   CELLS_POLL_S          time between two questions to one peer (default: 10)
 *
 * Exit codes: 0 every peer is ready; 2 at least one is not, named; 1 bad usage.
 */

import { writeFileSync } from 'node:fs';
import { AdminWebsocket, encodeHashToBase64, type AppInfo, type CellId } from '@holochain/client';
import { parseNamedCsv } from './peer-id.js';
import { selectStewardApp, toAdminUrl, withTimeout } from './seed-conductor-identities.js';

export interface PeerCells {
  /** The peer's own app is installed and enabled. */
  ownAppEnabled: boolean;
  /** Roles of the peer's own app whose cell does not run yet. */
  ownWaiting: string[];
  /** Apps of hosted people with at least one cell that does not run yet. */
  hostedWaiting: string[];
  running: number;
}

export type Reading = PeerCells | { noAnswer: string };

export interface Limits {
  limitMs: number;
  noAnswerMs: number;
  hostedStallMs: number;
}

export interface PeerState {
  startedAt: number;
  lastAnswerAt: number;
  /** Last time the peer ran more cells than ever before in this wait. */
  lastProgressAt: number;
  mostRunning: number;
}

export interface Verdict {
  state: 'ready' | 'waiting' | 'not-ready';
  detail: string;
}

const cellKey = ([dna, agent]: CellId): string =>
  `${encodeHashToBase64(dna)}/${encodeHashToBase64(agent)}`;

/** The cells an enabled app has: provisioned ones and enabled clones, by role. */
function startedCells(app: AppInfo): { role: string; cellId: CellId }[] {
  return Object.entries(app.cell_info).flatMap(([role, cells]) =>
    cells.flatMap(cell => {
      const value = cell.value as { cell_id?: CellId; enabled?: boolean };
      if (!value.cell_id) return [];
      if ((cell.type as string) === 'cloned' && value.enabled !== true) return [];
      return [{ role, cellId: value.cell_id }];
    }),
  );
}

export function readCells(
  apps: readonly AppInfo[],
  runningCells: readonly CellId[],
  appId: string,
): PeerCells {
  const running = new Set(runningCells.map(cellKey));
  const enabled = apps.filter(app => app.status.type === 'enabled');
  const own = selectStewardApp(enabled, appId);
  const waitingRoles = (app: AppInfo): string[] =>
    startedCells(app)
      .filter(({ cellId }) => !running.has(cellKey(cellId)))
      .map(({ role }) => role);
  return {
    ownAppEnabled: own !== undefined && startedCells(own).length > 0,
    ownWaiting: own ? waitingRoles(own) : [],
    hostedWaiting: enabled
      .filter(app => app !== own && waitingRoles(app).length > 0)
      .map(app => app.installed_app_id),
    running: running.size,
  };
}

export function newPeerState(now: number): PeerState {
  return { startedAt: now, lastAnswerAt: now, lastProgressAt: now, mostRunning: 0 };
}

/** Decide one peer from its newest reading. Updates `state`. */
export function judge(state: PeerState, reading: Reading, now: number, limits: Limits): Verdict {
  const overLimit = now - state.startedAt >= limits.limitMs;

  if ('noAnswer' in reading) {
    const gaveUp = overLimit || now - state.lastAnswerAt >= limits.noAnswerMs;
    return {
      state: gaveUp ? 'not-ready' : 'waiting',
      detail: `its conductor does not answer (${reading.noAnswer})`,
    };
  }

  state.lastAnswerAt = now;
  if (reading.running > state.mostRunning) {
    state.mostRunning = reading.running;
    state.lastProgressAt = now;
  }

  const ownRuns = reading.ownAppEnabled && reading.ownWaiting.length === 0;
  if (ownRuns && reading.hostedWaiting.length === 0) {
    return { state: 'ready', detail: `${reading.running} cells run` };
  }
  if (!reading.ownAppEnabled) {
    return {
      state: overLimit ? 'not-ready' : 'waiting',
      detail: 'its own app is not installed and enabled',
    };
  }
  if (!ownRuns) {
    return {
      state: overLimit ? 'not-ready' : 'waiting',
      detail: `its own app still starts ${reading.ownWaiting.join(', ')} (${reading.running} cells run)`,
    };
  }

  const stalled = now - state.lastProgressAt >= limits.hostedStallMs;
  return {
    state: overLimit || stalled ? 'not-ready' : 'waiting',
    detail:
      `its own app runs, ${reading.hostedWaiting.length} hosted apps do not ` +
      `(${reading.running} cells run; first waiting: ${reading.hostedWaiting[0]})`,
  };
}

/** `name=url` keeps its name; `elohim-<name>-<env>…` gives one; else the host and port. */
export function peersFromCsv(csv: string): { name: string; url: string }[] {
  return parseNamedCsv(csv).map(({ name, value }) => {
    const { hostname, host } = new URL(value);
    return { name: name ?? /^elohim-([a-z0-9]+)-/.exec(hostname)?.[1] ?? host, url: value };
  });
}

const ANSWER_TIMEOUT_MS = 10_000;

async function askPeer(appUrl: string, appId: string): Promise<Reading> {
  let admin: AdminWebsocket | undefined;
  try {
    admin = await withTimeout(
      AdminWebsocket.connect({
        url: new URL(toAdminUrl(appUrl)),
        wsClientOptions: { origin: 'http://localhost' },
      }),
      ANSWER_TIMEOUT_MS,
      'connect',
    );
    const apps = await withTimeout(admin.listApps({}), ANSWER_TIMEOUT_MS, 'listApps');
    const running = await withTimeout(admin.listCellIds(), ANSWER_TIMEOUT_MS, 'listCellIds');
    return readCells(apps, running, appId);
  } catch (err) {
    return { noAnswer: err instanceof Error ? err.message : String(err) };
  } finally {
    admin?.client.close().catch(() => undefined);
  }
}

export interface WaitDeps {
  ask: (url: string) => Promise<Reading>;
  now: () => number;
  sleep: (ms: number) => Promise<void>;
  log: (line: string) => void;
}

const REPEAT_LINE_MS = 120_000;

/** Wait for every peer at once. Returns one line for each peer that is not ready. */
export async function waitForPeers(
  peers: readonly { name: string; url: string }[],
  limits: Limits,
  pollMs: number,
  deps: WaitDeps,
): Promise<string[]> {
  const notReady = await Promise.all(
    peers.map(async ({ name, url }) => {
      const state = newPeerState(deps.now());
      let saidAt = Number.NEGATIVE_INFINITY;
      for (;;) {
        const verdict = judge(state, await deps.ask(url), deps.now(), limits);
        const waited = Math.round((deps.now() - state.startedAt) / 1000);
        if (verdict.state === 'ready') {
          deps.log(`[cells] ${name}: ready after ${waited}s, ${verdict.detail}`);
          return undefined;
        }
        if (verdict.state === 'not-ready') {
          const line = `${name}: not ready after ${waited}s, ${verdict.detail}`;
          deps.log(`[cells] ${line}`);
          return line;
        }
        if (deps.now() - saidAt >= REPEAT_LINE_MS) {
          deps.log(`[cells] ${name}: waiting, ${waited}s, ${verdict.detail}`);
          saidAt = deps.now();
        }
        await deps.sleep(pollMs);
      }
    }),
  );
  return notReady.filter((line): line is string => line !== undefined);
}

function secondsFromEnv(name: string, fallback: number): number {
  const raw = process.env[name];
  if (raw === undefined || raw === '') return fallback * 1000;
  const value = Number(raw);
  if (!Number.isFinite(value) || value <= 0) {
    throw new Error(`${name} must be a number of seconds above 0, got '${raw}'`);
  }
  return value * 1000;
}

async function main(): Promise<number> {
  const [csv, notReadyFile] = process.argv.slice(2);
  const peers = peersFromCsv(csv ?? '');
  if (peers.length === 0) throw new Error('no conductor URLs given');
  const limits: Limits = {
    limitMs: secondsFromEnv('CELLS_LIMIT_S', 2400),
    noAnswerMs: secondsFromEnv('CELLS_NO_ANSWER_S', 300),
    hostedStallMs: secondsFromEnv('CELLS_HOSTED_STALL_S', 300),
  };
  const appId = process.env.INSTALLED_APP_ID || 'elohim';
  console.log(`[cells] waiting for ${peers.map(p => p.name).join(', ')}, at most ${limits.limitMs / 1000}s`);
  const notReady = await waitForPeers(peers, limits, secondsFromEnv('CELLS_POLL_S', 10), {
    ask: url => askPeer(url, appId),
    now: () => performance.now(),
    sleep: ms => new Promise(done => setTimeout(done, ms)),
    log: line => console.log(line),
  });
  if (notReady.length === 0) {
    console.log(`[cells] all ${peers.length} peers run their cells`);
    return 0;
  }
  if (notReadyFile) {
    writeFileSync(
      notReadyFile,
      `${notReady.length} of ${peers.length} peers do not run all their cells. ${notReady.join('; ')}\n`,
    );
  }
  return 2;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().then(
    code => process.exit(code),
    (err: unknown) => {
      console.error(`[cells] ${err instanceof Error ? err.message : String(err)}`);
      process.exit(1);
    },
  );
}
