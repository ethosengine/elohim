import { describe, expect, it } from 'vitest';
import type { AppInfo, CellId } from '@holochain/client';
import {
  judge,
  newPeerState,
  peersFromCsv,
  readCells,
  waitForPeers,
  type Limits,
  type Reading,
} from '../wait-for-cells.js';

const MIN = 60_000;
const limits: Limits = { limitMs: 40 * MIN, noAnswerMs: 5 * MIN, hostedStallMs: 5 * MIN };

const hash = (n: number): Uint8Array => new Uint8Array(39).fill(n);
const cell = (dna: number, agent: number): CellId => [hash(dna), hash(agent)];

const provisioned = (cellId: CellId) => ({ type: 'provisioned', value: { cell_id: cellId } });
const clone = (cellId: CellId, enabled: boolean) => ({
  type: 'cloned',
  value: { cell_id: cellId, enabled },
});

function app(id: string, cellInfo: Record<string, unknown[]>, status = 'enabled'): AppInfo {
  return { installed_app_id: id, cell_info: cellInfo, status: { type: status } } as unknown as AppInfo;
}

const own = app('elohim', { lamad: [provisioned(cell(1, 1))], imagodei: [provisioned(cell(2, 1))] });
const hosted = app('elohim-conductor-0-ab', { lamad: [provisioned(cell(1, 2))] });

describe('readCells', () => {
  it('reads a conductor that answers but has started nothing', () => {
    expect(readCells([hosted, own], [], 'elohim')).toEqual({
      ownAppEnabled: true,
      ownWaiting: ['lamad', 'imagodei'],
      hostedWaiting: ['elohim-conductor-0-ab'],
      running: 0,
    });
  });

  it('matches cells by DNA and agent, not by DNA alone', () => {
    const reading = readCells([own, hosted], [cell(1, 1), cell(2, 1)], 'elohim');
    expect(reading.ownWaiting).toEqual([]);
    expect(reading.hostedWaiting).toEqual(['elohim-conductor-0-ab']);
  });

  it('does not wait for an app that is installed and not enabled', () => {
    const dead = app('elohim-conductor-0-dead', { lamad: [provisioned(cell(1, 3))] }, 'disabled');
    const reading = readCells([own, dead], [cell(1, 1), cell(2, 1)], 'elohim');
    expect(reading.hostedWaiting).toEqual([]);
  });

  it('waits for an enabled clone and not for a disabled one', () => {
    const withClones = app('elohim', {
      lamad: [provisioned(cell(1, 1)), clone(cell(3, 1), true), clone(cell(4, 1), false)],
    });
    expect(readCells([withClones], [cell(1, 1)], 'elohim').ownWaiting).toEqual(['lamad']);
    expect(readCells([withClones], [cell(1, 1), cell(3, 1)], 'elohim').ownWaiting).toEqual([]);
  });

  it('never takes a hosted app for the peer’s own', () => {
    expect(readCells([hosted], [cell(1, 2)], 'elohim').ownAppEnabled).toBe(false);
    const ownDisabled = app('elohim', { lamad: [provisioned(cell(1, 1))] }, 'disabled');
    expect(readCells([ownDisabled, hosted], [cell(1, 2)], 'elohim').ownAppEnabled).toBe(false);
  });
});

describe('judge', () => {
  const reading = (over: Partial<Exclude<Reading, { noAnswer: string }>> = {}): Reading => ({
    ownAppEnabled: true,
    ownWaiting: [],
    hostedWaiting: [],
    running: 5,
    ...over,
  });

  it('is ready only when own and hosted cells run', () => {
    expect(judge(newPeerState(0), reading(), 0, limits).state).toBe('ready');
    expect(judge(newPeerState(0), reading({ ownWaiting: ['lamad'] }), 0, limits).state).toBe('waiting');
    expect(judge(newPeerState(0), reading({ hostedWaiting: ['h'] }), 0, limits).state).toBe('waiting');
  });

  it('waits out the slowest start seen on alpha, without progress, and stops at the limit', () => {
    const state = newPeerState(0);
    const starting = reading({ ownWaiting: ['lamad'], hostedWaiting: ['h'], running: 0 });
    expect(judge(state, starting, 37 * MIN, limits).state).toBe('waiting');
    const verdict = judge(state, starting, 40 * MIN, limits);
    expect(verdict.state).toBe('not-ready');
    expect(verdict.detail).toContain('lamad');
  });

  it('gives up early on a conductor that does not answer, counted from its last answer', () => {
    const silent: Reading = { noAnswer: 'ECONNREFUSED' };
    const state = newPeerState(0);
    expect(judge(state, silent, 4 * MIN, limits).state).toBe('waiting');
    judge(state, reading({ ownWaiting: ['lamad'] }), 4.5 * MIN, limits);
    expect(judge(state, silent, 9 * MIN, limits).state).toBe('waiting');
    expect(judge(state, silent, 9.5 * MIN, limits).state).toBe('not-ready');
  });

  it('waits for hosted apps while one more cell keeps starting, then names the stuck one', () => {
    const state = newPeerState(0);
    const at = (minute: number, running: number) =>
      judge(state, reading({ hostedWaiting: ['stuck'], running }), minute * MIN, limits);
    expect(at(0, 5).state).toBe('waiting');
    expect(at(4, 20).state).toBe('waiting');
    expect(at(8, 30).state).toBe('waiting');
    expect(at(12, 30).state).toBe('waiting');
    const verdict = at(13, 30);
    expect(verdict.state).toBe('not-ready');
    expect(verdict.detail).toContain('stuck');
  });

  it('does not accept a peer whose own app is absent', () => {
    expect(judge(newPeerState(0), reading({ ownAppEnabled: false }), 0, limits).state).toBe('waiting');
  });
});

describe('peersFromCsv', () => {
  it('names a peer from its service host, its entry or its address', () => {
    expect(
      peersFromCsv(
        'ws://elohim-adam-alpha-conductor.elohim-alpha.svc.cluster.local:4445, eve=ws://localhost:4455,ws://localhost:4465',
      ).map(p => p.name),
    ).toEqual(['adam', 'eve', 'localhost:4465']);
  });
});

describe('waitForPeers', () => {
  /** Runs with a clock that only sleeping moves. */
  async function run(script: Record<string, (minute: number) => Reading>) {
    const log: string[] = [];
    const clocks = new Map<string, number>();
    const results = await Promise.all(
      Object.entries(script).map(async ([name, answer]) => {
        let clock = 0;
        const lines = await waitForPeers([{ name, url: name }], limits, 10_000, {
          ask: async () => answer(clock / MIN),
          now: () => clock,
          sleep: async ms => {
            clock += ms;
          },
          log: line => log.push(line),
        });
        clocks.set(name, clock / MIN);
        return lines;
      }),
    );
    return { notReady: results.flat(), log, clocks };
  }

  const runs: Reading = { ownAppEnabled: true, ownWaiting: [], hostedWaiting: [], running: 5 };
  const starts: Reading = { ownAppEnabled: true, ownWaiting: ['lamad'], hostedWaiting: [], running: 0 };

  it('replays genesis #1876: adam is waited for until his apps run', async () => {
    const { notReady, clocks } = await run({
      james: () => runs,
      matthew: minute => (minute < 4 ? starts : runs),
      adam: minute => (minute < 26 ? starts : runs),
    });
    expect(notReady).toEqual([]);
    expect(clocks.get('james')).toBe(0);
    expect(clocks.get('adam')).toBeCloseTo(26, 0);
  });

  it('names the peer that never gets ready and keeps the others', async () => {
    const { notReady, log } = await run({ james: () => runs, eve: () => starts });
    expect(notReady).toHaveLength(1);
    expect(notReady[0]).toMatch(/^eve: not ready after 2400s, .*lamad/);
    expect(log.some(line => line.startsWith('[cells] james: ready'))).toBe(true);
  });

  it('asks several peers at once', async () => {
    let open = 0;
    let most = 0;
    await waitForPeers(
      ['a', 'b', 'c'].map(name => ({ name, url: name })),
      limits,
      1,
      {
        ask: async () => {
          most = Math.max(most, ++open);
          await Promise.resolve();
          open--;
          return runs;
        },
        now: () => 0,
        sleep: async () => undefined,
        log: () => undefined,
      },
    );
    expect(most).toBe(3);
  });
});
