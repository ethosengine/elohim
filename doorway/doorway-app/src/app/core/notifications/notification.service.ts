/**
 * Notification Service
 *
 * Short messages about something a person just did, shown by NotificationToastComponent.
 * A success or a piece of information goes away by itself, unless the person is on it or it was
 * said to stay. A problem stays until it is dismissed, or until the same act is tried again and ends some other
 * way. The same message twice is one message, counted.
 */

import { Injectable, signal } from '@angular/core';

import { writeProblem, type WriteResult } from '../read/write';

export type NotificationType = 'success' | 'error' | 'warning' | 'info';

export interface Notification {
  id: number;
  type: NotificationType;
  message: string;
  /** How many times it was said. */
  times: number;
  /** The act it reports on, if it tells how one ended. */
  act?: string;
  /** It does not go away by itself. */
  stays?: boolean;
}

export type NoticeOptions = Pick<Notification, 'act' | 'stays'>;

const SHOWN_FOR_MS = 6000;

@Injectable({ providedIn: 'root' })
export class NotificationService {
  private nextId = 0;
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();
  private readonly _notifications = signal<Notification[]>([]);
  readonly notifications = this._notifications.asReadonly();

  success(message: string): void {
    this.add('success', message);
  }

  error(message: string): void {
    this.add('error', message);
  }

  /** Hands back the message's id, for `dismiss`. */
  warning(message: string, options?: NoticeOptions): number {
    return this.add('warning', message, options);
  }

  /** Hands back the message's id, for `dismiss`. */
  info(message: string, options?: NoticeOptions): number {
    return this.add('info', message, options);
  }

  /**
   * Say how a change ended, and hand back whether it was made. `act` finishes "We couldn't …";
   * `done` is the sentence for success.
   */
  outcome(result: WriteResult, act: string, done: string): boolean {
    // What was said of the last try is no longer so.
    this._notifications().forEach(n => n.act === act && this.dismiss(n.id));
    if (result.kind === 'done') this.add('success', done, { act });
    else this.add('error', writeProblem(result, act), { act });
    return result.kind === 'done';
  }

  dismiss(id: number): void {
    this.hold(id);
    this._notifications.update(list => list.filter(n => n.id !== id));
  }

  /** Keep it on screen while the person's pointer or focus is on it. */
  hold(id: number): void {
    clearTimeout(this.timers.get(id));
    this.timers.delete(id);
  }

  /** Let it go away by itself again, if it is of the kind that does. */
  release(id: number): void {
    this.hold(id);
    const said = this._notifications().find(n => n.id === id);
    if (said && !said.stays && (said.type === 'success' || said.type === 'info')) {
      this.timers.set(
        id,
        setTimeout(() => this.dismiss(id), SHOWN_FOR_MS)
      );
    }
  }

  private add(type: NotificationType, message: string, options?: NoticeOptions): number {
    const same = this._notifications().find(n => n.type === type && n.message === message);
    const id = same?.id ?? this.nextId++;
    this._notifications.update(list =>
      same
        ? list.map(n => (n.id === id ? { ...n, times: n.times + 1 } : n))
        : [...list, { id, type, message, times: 1, ...options }]
    );
    this.release(id);
    return id;
  }
}
