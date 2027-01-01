/**
 * What became of a read.
 *
 * A read ends in one of three ways, and a page says which: it was answered, it was refused
 * (401 or 403: asking again changes nothing), or it failed (asking again may help). No service
 * turns a refusal or a failure into an empty answer; "none" and "we could not look" are
 * different things to tell a person.
 */

import { computed, signal } from '@angular/core';

import { HttpErrorResponse } from '@angular/common/http';

/** The doorway said no: 401 the sign-in has ended, 403 this account may not. */
export interface Refused {
  kind: 'refused';
  status: 401 | 403;
}

/** The answer of one read. `status` is null when no answer came back at all. */
export type ReadResult<T> =
  | { kind: 'ok'; value: T }
  | Refused
  | { kind: 'failed'; status: number | null };

/** A value and when it was read. */
export interface Reading<T> {
  value: T;
  at: Date;
}

/** What a page shows. A failed re-read still carries the last good reading. */
export type ReadState<T> =
  | { kind: 'loading' }
  | ({ kind: 'ok' } & Reading<T>)
  | Refused
  | { kind: 'failed'; status: number | null; last: Reading<T> | null };

export interface ReadOptions {
  /** A person pressed a button for this. It is always sent, whatever failed before. */
  asked?: boolean;
  /**
   * The page's own clock did this. It waits for a request already on its way instead of taking
   * its place: with a doorway that hangs, no request would ever live long enough to fail.
   */
  timer?: boolean;
}

/** 401 or 403 when the error is a refusal, else null. */
export function refusalStatus(error: unknown): 401 | 403 | null {
  if (!(error instanceof HttpErrorResponse)) return null;
  return error.status === 401 || error.status === 403 ? error.status : null;
}

/** The HTTP status that came back, or null when none did (offline, timed out, not sent). */
export function answeredStatus(error: unknown): number | null {
  return error instanceof HttpErrorResponse && error.status > 0 ? error.status : null;
}

/**
 * Run a read that rejects on failure and say how it ended. Never rejects.
 *
 * `.then` with both handlers, not try/await: zone.js reports a rejection that a native await
 * is about to handle as an uncaught error in the console.
 */
export function settle<T>(ask: () => Promise<T>): Promise<ReadResult<T>> {
  return ask().then(
    (value): ReadResult<T> => ({ kind: 'ok', value }),
    (error: unknown): ReadResult<T> => {
      const refusal = refusalStatus(error);
      if (refusal) return { kind: 'refused', status: refusal };
      // The browser reports a failed request itself; an answer we could not read is our fault.
      if (error instanceof TypeError) console.error('[Read] The answer could not be read:', error);
      return { kind: 'failed', status: answeredStatus(error) };
    }
  );
}

/** The state after `result`, keeping the last good reading through a failure only. */
export function nextReadState<T>(
  previous: ReadState<T>,
  result: ReadResult<T>,
  at: Date
): ReadState<T> {
  switch (result.kind) {
    case 'ok':
      return { kind: 'ok', value: result.value, at };
    case 'refused':
      return result;
    case 'failed':
      return { kind: 'failed', status: result.status, last: lastReading(previous) };
  }
}

/** The newest good reading in `state`, if there is one. */
export function lastReading<T>(state: ReadState<T>): Reading<T> | null {
  if (state.kind === 'ok') return { value: state.value, at: state.at };
  return state.kind === 'failed' ? state.last : null;
}

/** Wait for several loads. True when the doorway answered at least one of them. */
export async function anyAnswered(loads: readonly Promise<boolean>[]): Promise<boolean> {
  return (await Promise.all(loads)).includes(true);
}

/**
 * One read a page keeps on screen.
 *
 * `value()` is the last good answer, so a page draws from it and lets <app-read-notice> say
 * what became of the newest attempt. An answer that arrives after a later one was asked for
 * is dropped.
 */
export class Read<T> {
  private readonly _state = signal<ReadState<T>>({ kind: 'loading' });
  private readonly _busy = signal(false);
  private turn = 0;

  readonly state = this._state.asReadonly();
  /** A request is on its way. The last good values stay on screen meanwhile. */
  readonly busy = this._busy.asReadonly();
  readonly reading = computed(() => lastReading(this._state()));
  readonly value = computed(() => this.reading()?.value ?? null);
  readonly refused = computed(() => this._state().kind === 'refused');

  constructor(private readonly source: (options: ReadOptions) => Promise<ReadResult<T>>) {}

  /**
   * Read again. After a refusal only a person's own press (`asked`) sends another request.
   * True when the doorway answered this one, with what was asked for or with a refusal.
   */
  async load(options: ReadOptions = {}): Promise<boolean> {
    if (this.refused() && !options.asked) return false;
    if (options.timer && this._busy()) return false;
    const turn = ++this.turn;
    this._busy.set(true);
    const result = await this.source(options);
    if (turn !== this.turn) return false;
    this._state.update(previous => nextReadState(previous, result, new Date()));
    this._busy.set(false);
    return result.kind !== 'failed';
  }

  /** Forget everything, when the next read is about something else. */
  forget(): void {
    this.turn++;
    this._busy.set(false);
    this._state.set({ kind: 'loading' });
  }
}
