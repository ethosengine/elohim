/**
 * What a page says when the doorway answers 401: it does not take the sign-in, or this account
 * may not see what was asked for. Only asking who is signed in tells the two apart, so a person
 * can ask, and everything on the page then says the same of what was found.
 */

import {
  Injectable,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';

import { AuthStateService } from '../../services/auth-state.service';

/** What asking found about one sign-in: that it is good, or that nobody could say just now. */
interface Finding {
  signIn: string;
  good: boolean;
}

/** The newest finding, shared by the whole page. */
@Injectable({ providedIn: 'root' })
class SignInCheck {
  private readonly auth = inject(AuthStateService);
  private readonly newest = signal<Finding | null>(null);

  /** Null when nobody has asked about the sign-in stored here now. */
  readonly finding = computed(() => {
    const newest = this.newest();
    return newest && this.stillAbout(newest) ? newest : null;
  });

  stillAbout(finding: Finding): boolean {
    return finding.signIn === this.auth.signIn();
  }

  /** Null when nobody is signed in, or nobody can say who it is. */
  async ask(): Promise<Finding | null> {
    const before = this.auth.account();
    await this.auth.refresh();
    const account = this.auth.account();
    const signIn = this.auth.signIn();
    // Another object is an account read just now; the same one is only remembered.
    this.newest.set(account && signIn ? { signIn, good: account !== before } : null);
    return this.newest();
  }

  /** A later refusal is a new question. */
  forget(): void {
    this.newest.set(null);
  }
}

/**
 * Why one thing is refused with 401. Create it where `inject` works.
 *
 * `refused` is true while it is, and `again` asks the doorway for it once more. That is done by
 * itself as soon as the sign-in is found good, whichever part of the page asked.
 */
export class RefusedSignIn {
  private readonly injector = inject(Injector);
  /** The good finding after which this was asked for again, and whether it was refused again. */
  private readonly retried = signal<{ after: Finding; refusedAgain: boolean } | null>(null);
  private retrying: { after: Finding; done: Promise<void> } | null = null;

  readonly why = computed<'ended' | 'unchecked' | 'asking' | 'not-allowed'>(() => {
    const retried = this.retried();
    if (retried?.refusedAgain && this.check.stillAbout(retried.after)) return 'not-allowed';
    const finding = this.check.finding();
    if (!finding) return 'ended';
    return finding.good ? 'asking' : 'unchecked';
  });

  constructor(
    private readonly refused: () => boolean,
    private readonly again: () => Promise<unknown>
  ) {
    effect(() => {
      const finding = this.refused() ? this.check.finding() : null;
      if (finding?.good) untracked(() => void this.retry(finding));
    });
  }

  /**
   * Ask who is signed in, then for what was refused. False when the person has to sign in: nobody
   * is signed in any more, or it cannot be said who.
   */
  async ask(): Promise<boolean> {
    const finding = await this.check.ask();
    if (finding) await (finding.good ? this.retry(finding) : this.again());
    return finding !== null;
  }

  // Looked up only for a refusal, so that a page can be used without a sign-in.
  private get check(): SignInCheck {
    return this.injector.get(SignInCheck);
  }

  private retry(after: Finding): Promise<void> {
    if (this.retrying?.after !== after) {
      const done = this.again().then(() => {
        const refusedAgain = this.refused();
        this.retried.set({ after, refusedAgain });
        if (!refusedAgain) this.check.forget();
      });
      this.retrying = { after, done };
    }
    return this.retrying.done;
  }
}

/**
 * Once the page is drawn, and `button` is gone with the focus it had, put the focus on what
 * `next` gives. A person who has gone somewhere else meanwhile is left there.
 */
export function keepPlace(
  button: EventTarget | null,
  next: () => HTMLElement | null | undefined,
  injector: Injector
): void {
  afterNextRender(
    () => {
      const gone = button instanceof Node && !button.isConnected;
      if (gone && document.activeElement === document.body) next()?.focus();
    },
    { injector }
  );
}
