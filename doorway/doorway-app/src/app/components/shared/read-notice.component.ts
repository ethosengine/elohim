import { DatePipe } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  computed,
  inject,
  input,
  signal,
} from '@angular/core';
import { Router } from '@angular/router';

import { loginRedirect } from '../../core/guards/auth.guard';
import type { Read } from '../../core/read/read';
import { AuthStateService } from '../../services/auth-state.service';
import { RefusedSignIn, keepPlace } from './refused-sign-in';

/**
 * Says what became of a read: on its way, refused, failed, or answered with nothing. It draws
 * nothing when there is an answer to show, so it can stand above any table or set of figures.
 *
 *   <app-read-notice [read]="nodes" what="the nodes" [empty]="none()" emptyText="No nodes yet." />
 */
@Component({
  selector: 'app-read-notice',
  imports: [DatePipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { role: 'status', tabindex: '-1' },
  template: `
    @let state = read().state();
    @switch (state.kind) {
      @case ('loading') {
        <p class="notice notice--quiet">
          <span class="spinner" aria-hidden="true"></span>
          Loading {{ what() }}…
        </p>
      }
      @case ('refused') {
        @let why = refusedBecause();
        <div class="notice">
          <p>
            @switch (why) {
              @case ('unchecked') {
                We couldn't check your sign-in just now, so we can't show {{ what() }}.
              }
              @case ('ended') {
                Your sign-in has ended. Sign in again to see {{ what() }}.
              }
              @case ('asking') {
                Loading {{ what() }}…
              }
              @case ('not-allowed') {
                Only this doorway's administrators can see {{ what() }}.
                @if (signedInAs(); as name) {
                  You are signed in as {{ name }}.
                }
                Asking again will not change that.
              }
            }
          </p>
          @if (why !== 'not-allowed') {
            <button
              type="button"
              [attr.aria-disabled]="why === 'asking' || signingIn() || null"
              (click)="signInAgain($event)"
            >
              @if (why === 'ended') {
                Sign in
              } @else {
                {{ why === 'asking' || signingIn() ? 'Trying…' : 'Try again' }}
              }
            </button>
          }
        </div>
      }
      @case ('failed') {
        <div class="notice notice--problem">
          <p>
            We couldn't load {{ what() }}.
            @if (state.last; as last) {
              What you see is from {{ last.at | date: 'shortTime' }}.
            }
          </p>
          <button
            type="button"
            [attr.aria-disabled]="read().busy()"
            [attr.data-testid]="retryTestid() || null"
            (click)="tryAgain($event)"
          >
            {{ read().busy() ? 'Trying…' : 'Try again' }}
          </button>
        </div>
      }
      @case ('ok') {
        @if (empty()) {
          <p class="notice notice--quiet">{{ emptyText() }}</p>
        }
      }
    }
  `,
  styles: `
    :host {
      display: block;
    }

    .notice {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--el-space-xs) var(--el-space-sm);
      margin: 0 0 var(--el-space-sm);
      padding: var(--el-space-sm);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      color: var(--el-text);
      line-height: 1.5;
    }

    .notice p {
      flex: 1 1 16rem;
      margin: 0;
    }

    .notice--quiet {
      border-color: transparent;
      background: none;
      color: var(--el-text-muted);
    }

    .notice--problem {
      border-color: var(--el-caution-line);
      background: var(--el-caution-soft);
      color: var(--el-text-strong);
    }

    button {
      min-height: 44px;
      padding: 0 var(--el-space-sm);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      color: var(--el-text-strong);
      font: inherit;
      font-size: 1rem;
      font-weight: 600;
      cursor: pointer;
    }

    button:hover {
      background: var(--el-surface-hover);
    }

    .spinner {
      flex: none;
      width: 16px;
      height: 16px;
      border: 2px solid var(--el-border-control);
      border-top-color: var(--el-action);
      border-radius: 50%;
      animation: spin 0.8s linear infinite;
    }

    @keyframes spin {
      to {
        transform: rotate(360deg);
      }
    }
  `,
})
export class ReadNoticeComponent {
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;

  readonly read = input.required<Read<unknown>>();
  /** What was asked for, as it reads inside a sentence: "the nodes", "this account". */
  readonly what = input.required<string>();
  /** The answer arrived and holds nothing. */
  readonly empty = input(false);
  readonly emptyText = input('');
  /** data-testid for the "Try again" button, where a story reads one. */
  readonly retryTestid = input('');

  // Looked up only when a refusal is shown, so that a page can use this without a sign-in.
  protected readonly signedInAs = computed(
    () => this.injector.get(AuthStateService).account()?.identifier
  );

  protected readonly signingIn = signal(false);
  private readonly unauthorized = computed(() => {
    const state = this.read().state();
    return state.kind === 'refused' && state.status === 401;
  });
  private readonly refusal = new RefusedSignIn(this.unauthorized, () =>
    this.read().load({ asked: true })
  );
  protected readonly refusedBecause = computed(() =>
    this.unauthorized() ? this.refusal.why() : 'not-allowed'
  );

  protected async tryAgain(event: Event): Promise<void> {
    if (this.read().busy()) return;
    const button = event.currentTarget;
    await this.read().load({ asked: true });
    this.keepPlace(button);
  }

  /**
   * Asks first: someone may have signed in again in another tab since this was refused. When the
   * account cannot be read just now, the page stays and says so.
   */
  protected async signInAgain(event: Event): Promise<void> {
    if (this.signingIn() || this.refusedBecause() === 'asking') return;
    const button = event.currentTarget;
    this.signingIn.set(true);
    const known = await this.refusal.ask();
    this.signingIn.set(false);

    if (this.destroyRef.destroyed) return;
    if (known) return this.keepPlace(button);
    const router = this.injector.get(Router);
    void router.navigateByUrl(loginRedirect(router, router.url));
  }

  /** The next button if there is one, or else the message, which is all this holds then. */
  private keepPlace(button: EventTarget | null): void {
    if (this.destroyRef.destroyed) return;
    keepPlace(button, () => this.host.querySelector('button') ?? this.host, this.injector);
  }
}
