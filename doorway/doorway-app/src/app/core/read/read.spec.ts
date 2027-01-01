import { HttpErrorResponse } from '@angular/common/http';

import { Read, settle, type ReadOptions, type ReadResult } from './read';
import { parseWireDate } from './wire-date';
import { settleWrite, writeProblem } from './write';

const ok = <T>(value: T): ReadResult<T> => ({ kind: 'ok', value });

describe('Read', () => {
  it('keeps the last good answer, and says when it was read, through a failed re-read', async () => {
    const answers: ReadResult<string>[] = [ok('first'), { kind: 'failed', status: 503 }];
    const read = new Read(async () => answers.shift()!);
    await read.load();
    await read.load();
    expect(read.state()).toMatchObject({ kind: 'failed', status: 503, last: { value: 'first' } });
    expect(read.value()).toBe('first');
  });

  it('asks again after a refusal only when a person does', async () => {
    const source = vi.fn(
      async (_: ReadOptions): Promise<ReadResult<string>> => ({ kind: 'refused', status: 403 })
    );
    const read = new Read(source);
    await read.load();
    await read.load();
    expect(source).toHaveBeenCalledTimes(1);
    await read.load({ asked: true });
    expect(source).toHaveBeenCalledTimes(2);
  });

  it('drops an answer that arrives after a later one was asked for', async () => {
    const waiting: ((result: ReadResult<string>) => void)[] = [];
    const read = new Read<string>(() => new Promise(resolve => waiting.push(resolve)));
    const slow = read.load();
    const quick = read.load();
    waiting[1](ok('page 2'));
    await quick;
    waiting[0](ok('page 1'));
    await slow;
    expect(read.value()).toBe('page 2');
    expect(read.busy()).toBe(false);
  });

  it('lets a request live long enough to fail, whatever the page’s clock does', async () => {
    let fail = (_: ReadResult<string>): void => undefined;
    const read = new Read<string>(() => new Promise(resolve => (fail = resolve)));
    const first = read.load();
    expect(await read.load({ timer: true })).toBe(false);
    fail({ kind: 'failed', status: null });
    await first;
    expect(read.state().kind).toBe('failed');
  });

  it('tells a refusal from a failure', async () => {
    const answer = (status: number) =>
      settle(() => Promise.reject(new HttpErrorResponse({ status })));
    expect(await answer(403)).toEqual({ kind: 'refused', status: 403 });
    expect(await answer(503)).toEqual({ kind: 'failed', status: 503 });
    expect(await answer(0)).toEqual({ kind: 'failed', status: null });
  });
});

describe('settleWrite', () => {
  it('does not claim a change the doorway answered 200 to without making', async () => {
    const result = await settleWrite(
      async () => ({ success: false, message: 'Peer already configured' }),
      answer => answer.success
    );
    expect(result).toEqual({ kind: 'failed', status: 200, message: 'Peer already configured' });
  });

  it('says nobody knows when no answer came back, instead of that it failed', () => {
    const words = writeProblem({ kind: 'failed', status: null, message: null }, 'delete Ana');
    expect(words).toContain('no answer came back');
  });
});

describe('parseWireDate', () => {
  it('reads the spelling bson gives a date, which Date cannot', () => {
    expect(parseWireDate('2026-10-15 3:04:05.123 +00:00:00')?.toISOString()).toBe(
      '2026-10-15T03:04:05.123Z'
    );
    expect(parseWireDate('2026-10-15 3:04:05.0 +00:00:00')?.toISOString()).toBe(
      '2026-10-15T03:04:05.000Z'
    );
  });

  it('reads RFC 3339 with any offset and any number of decimals', () => {
    expect(parseWireDate('2026-09-04T23:10:20.123456789+02:00')?.toISOString()).toBe(
      '2026-09-04T21:10:20.123Z'
    );
  });

  it('gives null, never an invalid date, for anything else', () => {
    for (const value of [undefined, null, '', 'yesterday', '2026-13-45 1:00:00 +00:00:00']) {
      expect(parseWireDate(value)).toBeNull();
    }
  });
});
