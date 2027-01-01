/**
 * The page a signed-in person has about themselves: who they are at this doorway, what they may
 * use, how far along they are, and the two acts that change it, moving to their own node and
 * closing the account.
 */

import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  OnInit,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { Location } from '@angular/common';
import { HttpErrorResponse } from '@angular/common/http';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { firstValueFrom } from 'rxjs';

import { loginRedirect } from '../../core/guards/auth.guard';
import { NotificationService } from '../../core/notifications/notification.service';
import { Read, settle } from '../../core/read/read';
import {
  accountJourney,
  accountStanding,
  mayMoveToOwnNode,
  type Journey,
} from '../../models/account-standing';
import { AgencyStep, formatBytes } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { mainAppAddress, takeAccountReady } from './account-ready';
import { FigureComponent } from '../shared/figure.component';
import { AddressComponent } from '../shared/address.component';
import { ReadNoticeComponent } from '../shared/read-notice.component';
import { RecordedPipe } from '../shared/recorded.pipe';

const PENDING_CHALLENGE_KEY = 'elohim.node-key-bind.challengeId';

const STEPS: { key: AgencyStep; label: string; description: string }[] = [
  { key: 'hosted', label: 'Hosted', description: 'Your account lives at a doorway' },
  { key: 'key_export', label: 'Your own key', description: 'You hold the key to your account' },
  {
    key: 'install_app',
    label: 'Your own device',
    description: 'Elohim runs on a machine of yours',
  },
  { key: 'steward', label: 'Steward', description: 'You run your own node and help others' },
];

/** Places on this page a link may name. Both are the same card. */
const MOVE_FRAGMENTS = new Set<string | null>(['graduation', 'move-to-node']);

interface MoveProblem {
  text: string;
  field: 'address' | 'password' | null;
}

@Component({
  selector: 'app-doorway-account',
  imports: [
    AddressComponent,
    RouterLink,
    FormsModule,
    FigureComponent,
    ReadNoticeComponent,
    RecordedPipe,
  ],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './doorway-account.component.html',
  styleUrl: './doorway-account.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DoorwayAccountComponent implements OnInit {
  private readonly adminService = inject(DoorwayAdminService);
  private readonly authState = inject(AuthStateService);
  private readonly notify = inject(NotificationService);
  private readonly router = inject(Router);
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);

  /** The sign-in each read was made with. What the page shows is that person's and no one else's. */
  private accountReadWith: string | null = null;
  private nodeReadWith: string | null = null;

  readonly accountRead = new Read(async () => {
    this.accountReadWith = this.authState.storedToken();
    const result = await settle(() => firstValueFrom(this.adminService.getAccount()));
    // The account may be gone. Whether that is so, and what follows, is decided in one place.
    if (result.kind === 'failed' && result.status === 404) await this.authState.refresh();
    return result;
  });
  readonly account = this.accountRead.value;
  readonly portalHost = new Read(() => {
    this.nodeReadWith = this.authState.storedToken();
    return settle(() => this.adminService.getPortalHostUrl());
  });

  readonly steps = STEPS;
  readonly standing = computed(() => {
    const account = this.account();
    return account ? accountStanding(account) : 'unknown';
  });
  readonly journey = computed<Journey>(() => {
    const account = this.account();
    return account ? accountJourney(account) : { done: new Set(), current: null };
  });

  /** Straight after registering, from the page that did it; gone once the page is loaded again. */
  readonly justMade = signal(takeAccountReady(inject(Location)));
  readonly mainApp = computed(() => mainAppAddress(this.account()?.identifier));
  readonly profileInApp = computed(() =>
    mainAppAddress(this.account()?.identifier, '/identity/profile')
  );

  /** doorway-alpha.elohim.host keeps its accounts at alpha.elohim.host. */
  readonly gatewayDomain = window.location.hostname.replace(/^doorway-/, '');

  /**
   * What is allowed, and what was used when that is known. The doorway does not count use yet,
   * so a zero is not a measurement. While every one is zero, the figure shown is the allowance.
   * The doorway takes 0 as no limit.
   */
  readonly usage = computed(() => {
    const account = this.account();
    if (!account) return [];
    const measured = this.usageMeasured();
    const count = (value: number) => value.toLocaleString();
    const row = (
      label: string,
      used: number,
      limit: number,
      words: (n: number) => string,
      per = ''
    ) => {
      const allowed = limit > 0 ? `Up to ${words(limit)}${per}` : 'No limit';
      if (!measured) return { label, value: allowed, note: '' };
      return { label, value: used > 0 ? words(used) : null, note: allowed };
    };
    return [
      row('Storage', account.storageBytes, account.storageLimit, formatBytes),
      row('Requests', account.projectionQueries, account.dailyQueryLimit, count, ' a day'),
      row(
        'Data sent to you',
        account.bandwidthBytes,
        account.dailyBandwidthLimit,
        formatBytes,
        ' a day'
      ),
    ];
  });
  readonly usageMeasured = computed(() => {
    const account = this.account();
    if (!account) return false;
    return account.storageBytes + account.projectionQueries + account.bandwidthBytes > 0;
  });

  readonly canMoveToNode = computed(() => {
    const account = this.account();
    return !!account && mayMoveToOwnNode(account);
  });
  private readonly fragment = toSignal(inject(ActivatedRoute).fragment, { initialValue: null });
  readonly moveOpen = computed(() => MOVE_FRAGMENTS.has(this.fragment()));
  readonly moving = signal(false);
  /** Why the form was not sent on. */
  readonly moveError = signal<MoveProblem | null>(null);
  /** Why a move the person's node answered did not go through. */
  readonly moveReturnError = signal<string | null>(null);
  readonly moved = signal<{ now: string } | null>(null);
  nodeAddress = '';
  nodePassword = '';

  readonly opening = signal(false);
  readonly openError = signal(false);

  /** Closing takes two steps: begin, then type the username back. */
  readonly closeRequested = signal(false);
  readonly confirmIdentifier = signal('');
  readonly closing = signal(false);
  readonly closeError = signal<string | null>(null);

  private readonly ready = viewChild<ElementRef<HTMLElement>>('ready');
  private readonly graduation = viewChild<ElementRef<HTMLElement>>('graduation');
  private readonly closeInput = viewChild<ElementRef<HTMLInputElement>>('closeInput');
  private readonly closeBegin = viewChild<ElementRef<HTMLButtonElement>>('closeBegin');

  constructor() {
    if (this.justMade()) this.focusNext(this.ready);
    // Another tab signed out, or signed someone else in: what is here is not theirs to see. The
    // sign-in is compared, not the person: the doorway may not be able to say yet who it is now.
    effect(() => {
      const signIn = this.authState.signIn() && this.authState.storedToken();
      if (this.authState.isLoading()) return;
      const ended = this.authState.sessionEnded();
      if ((this.account() || ended) && !this.authState.isAuthenticated()) {
        untracked(() => {
          const next = ended ? loginRedirect(this.router, this.router.url) : '/';
          void this.router.navigateByUrl(next);
        });
      } else if (signIn && this.accountReadWith && signIn !== this.accountReadWith) {
        untracked(() => this.startOver());
      }
    });
    // The card is drawn only once the account is read, later than the router looks for it.
    effect(() => {
      if (this.moveOpen()) this.graduation()?.nativeElement.scrollIntoView();
    });
    // The doorway answers again, so the header can say who is signed in.
    effect(() => {
      if (this.account() && this.authState.accountUnread()) {
        untracked(() => void this.authState.refresh());
      }
    });
  }

  ngOnInit(): void {
    // A finished move changes both the sign-in and the node, so it comes first.
    void this.handleNodeKeyReturn().then(() => {
      if (!this.destroyRef.destroyed) this.readBoth();
    });
  }

  private readBoth(): void {
    void this.accountRead.load();
    void this.portalHost.load();
  }

  /** The page is now about someone else. */
  private startOver(): void {
    this.justMade.set(false);
    this.cancelClose();
    this.moveError.set(null);
    this.moveReturnError.set(null);
    this.moved.set(null);
    this.nodeAddress = '';
    this.nodePassword = '';
    this.openError.set(false);
    this.accountRead.forget();
    this.portalHost.forget();
    this.readBoth();
  }

  /** A step before where the person is, with nothing on record, is not one still to come. */
  stepState(key: AgencyStep): string {
    const { done, current } = this.journey();
    if (key === current) return 'You are here';
    if (done.has(key)) return 'Done';
    const order = STEPS.map(step => step.key);
    return current && order.indexOf(key) < order.indexOf(current) ? 'Not recorded' : 'Not yet';
  }

  async moveToNode(): Promise<void> {
    if (this.moving() || !this.canMoveToNode()) return;
    this.moveError.set(null);
    const origin = nodeOrigin(this.nodeAddress);
    if (!origin) {
      this.moveFailed(
        "Enter your node's address on its own, for example https://my-node.example.",
        'address'
      );
      return;
    }
    if (!this.nodePassword) {
      this.moveFailed('Enter your password for this doorway.', 'password');
      return;
    }
    this.moving.set(true);
    const password = this.nodePassword;
    this.nodePassword = '';
    await this.adminService.challengeNodeKey(password).then(
      response => {
        try {
          sessionStorage.setItem(PENDING_CHALLENGE_KEY, response.challengeId);
        } catch {
          /* Storage may be disabled. */
        }
        const challenge = btoa(String.fromCharCode(...new TextEncoder().encode(response.challenge)))
          .replaceAll('+', '-')
          .replaceAll('/', '_')
          .replace(/=+$/, '');
        const returnUrl = window.location.href.split('#')[0];
        window.location.assign(
          `${origin}/consent/account-bind?challenge=${challenge}&return=${encodeURIComponent(returnUrl)}`
        );
      },
      (error: unknown) => {
        const code = refusalCode(error);
        this.moveFailed(nodeKeyRefusal(code), code === 'WRONG_PASSWORD' ? 'password' : null);
      }
    );
    this.moving.set(false);
  }

  private moveFailed(text: string, field: MoveProblem['field']): void {
    this.moveError.set({ text, field });
    if (field) document.getElementById(`node-${field}`)?.focus();
  }

  private async handleNodeKeyReturn(): Promise<void> {
    const fragment = new URLSearchParams((window.location.hash ?? '').replace(/^#/, ''));
    const ceremonyKeys = ['refused', 'challengeId', 'agentPubKey', 'signature'];
    if (!ceremonyKeys.some(key => fragment.has(key))) return;

    // Every return is terminal: the fragment and the pending challenge are cleared before
    // anything is judged, so a reload never replays a spent or refused answer.
    let pending: string | null = null;
    try {
      pending = sessionStorage.getItem(PENDING_CHALLENGE_KEY);
      sessionStorage.removeItem(PENDING_CHALLENGE_KEY);
    } catch {
      /* Storage may be disabled; with no pending challenge the return is refused below. */
    }
    history.replaceState(history.state, '', window.location.href.split('#')[0]);

    if (fragment.has('refused')) {
      this.moveReturnError.set(nodeKeyRefusal(fragment.get('refused')));
      return;
    }
    const challengeId = fragment.get('challengeId');
    const agentPubKey = fragment.get('agentPubKey');
    const signature = fragment.get('signature');
    if (!challengeId || !agentPubKey || !signature) {
      this.moveReturnError.set(nodeKeyRefusal('NOT_A_BIND_CHALLENGE'));
      return;
    }
    // Only an answer to a move started from this browser is sent on; a link carrying someone
    // else's challenge is dropped here rather than spent at the doorway.
    if (pending !== challengeId) {
      this.moveReturnError.set(nodeKeyRefusal('NOT_STARTED_HERE'));
      return;
    }
    this.moving.set(true);
    const signIn = this.authState.storedToken();
    const base64 = signature.replaceAll('-', '+').replaceAll('_', '/');
    await this.adminService
      .bindNodeKey({
        challengeId,
        agentPubKey,
        signature: base64.padEnd(Math.ceil(base64.length / 4) * 4, '='),
      })
      .then(
        response => {
          // They signed out while the doorway was answering, or someone else signed in: the new
          // sign-in is for a person who is no longer here.
          if (this.authState.storedToken() !== signIn) return;
          this.authState.storeToken(response.token);
          this.moved.set({ now: response.agentPubKey });
          // The header says where the person stands, and that has just changed.
          void this.authState.refresh();
        },
        (error: unknown) => this.moveReturnError.set(nodeKeyRefusal(refusalCode(error)))
      );
    this.moving.set(false);
  }

  /**
   * Open the person's own node, carrying a code it can use once instead of this sign-in. It is
   * made with the very sign-in that this node's address was read with, or not at all.
   */
  async openOwnNode(hostUrl: string): Promise<void> {
    if (this.opening()) return;
    const signIn = this.nodeReadWith;
    if (!signIn || signIn !== this.authState.storedToken()) return this.startOver();
    this.opening.set(true);
    this.openError.set(false);
    const minted = await settle(() => this.adminService.mintSessionToken(signIn));
    this.opening.set(false);
    if (signIn !== this.authState.storedToken()) return;
    if (minted.kind === 'ok') {
      const target = new URL(hostUrl);
      target.searchParams.set('session_token', minted.value.sessionToken);
      // The node asks the doorway that made the code whose it is.
      target.searchParams.set('doorway_url', window.location.origin);
      window.location.href = target.toString();
    } else {
      this.openError.set(true);
    }
  }

  beginClose(): void {
    this.closeRequested.set(true);
    this.closeError.set(null);
    this.focusNext(this.closeInput);
  }

  cancelClose(): void {
    this.closeRequested.set(false);
    this.confirmIdentifier.set('');
    this.closeError.set(null);
    this.focusNext(this.closeBegin);
  }

  /**
   * Ask the doorway to close the account.
   *
   * Whether the typed name matches is the DOORWAY's judgement: it answers 400
   * `CONFIRMATION_MISMATCH`, which hosted-human/05-leaving.feature checks. Comparing here would
   * let a page with a stale name refuse a person their own way out.
   *
   * `.then` with both handlers, not try/await: see `settle` in core/read/read.ts.
   */
  confirmClose(): void {
    if (this.closing()) return;
    this.closing.set(true);
    this.closeError.set(null);

    this.adminService.closeAccount(this.confirmIdentifier()).then(
      answer => {
        this.closing.set(false);
        if (!answer.closed) {
          this.closeFailed(null);
          return;
        }
        // The doorway has already ended the sign-in, so there is nothing to tell it.
        this.authState.clearLocalSession();
        if (answer.warnings?.length) {
          this.notify.warning(
            'Your account is closed, but this doorway could not clear everything it kept for you.'
          );
        } else {
          this.notify.success('Your account is closed.');
        }
        void this.router.navigate(['/']);
      },
      (refusal: unknown) => {
        this.closing.set(false);
        this.closeFailed(refusal);
      }
    );
  }

  private closeFailed(refusal: unknown): void {
    this.closeError.set(closeRefusal(refusal));
    this.closeInput()?.nativeElement.focus();
  }

  /** Move focus to what the change just made draws. */
  private focusNext(target: () => ElementRef<HTMLElement> | undefined): void {
    afterNextRender(() => target()?.nativeElement.focus(), { injector: this.injector });
  }
}

/** The address of a node and nothing more, or null. */
function nodeOrigin(address: string): string | null {
  const url = URL.canParse(address.trim()) ? new URL(address.trim()) : null;
  if (!url || !['https:', 'http:'].includes(url.protocol)) return null;
  const bare = url.pathname === '/' && !url.username && !url.password && !url.search && !url.hash;
  return bare ? url.origin : null;
}

/** The doorway's code for a refusal. */
function refusalCode(error: unknown): string | undefined {
  if (!(error instanceof HttpErrorResponse)) return undefined;
  return (error.error as { code?: string } | null)?.code;
}

/** Closing can stop part-way, so nothing here says that nothing changed. */
function closeRefusal(refusal: unknown): string {
  if (refusalCode(refusal) === 'CONFIRMATION_MISMATCH') {
    return 'That is not your username. Type it exactly as it is shown above.';
  }
  if (refusal instanceof HttpErrorResponse && refusal.status === 401) {
    return 'Your sign-in has ended. Sign in again to close your account.';
  }
  return "We couldn't close your account. Try again.";
}

function nodeKeyRefusal(code: string | null | undefined): string {
  const messages: Record<string, string> = {
    DECLINED: 'You declined on your node. Nothing changed.',
    NO_TOKEN: 'Sign in to this doorway to move your account.',
    INVALID_TOKEN: 'Your sign-in here has ended; sign in again.',
    WRONG_PASSWORD: 'That password did not match your doorway account.',
    NOT_HOSTED: 'This account is no longer hosted by this doorway.',
    NO_SESSION: 'Sign in on your node before approving the move.',
    SESSION_NOT_BOUND: 'Sign in on your node again, using this browser.',
    PROOF_REFUSED: 'Your node could not check your sign-in; sign in there again.',
    NOT_A_BIND_CHALLENGE: 'Your node did not recognize this request; start the move again.',
    CHALLENGE_EXPIRED: 'This request has expired; start the move again.',
    NO_CONDUCTOR: 'Your node is not fully started; try again in a few minutes.',
    CHALLENGE_UNKNOWN: 'This request has expired or was already used; start the move again.',
    CHALLENGE_NOT_YOURS:
      'This request belongs to another doorway account; sign in to the account that started it.',
    SAME_KEY: 'This account already answers to that node.',
    SIGNATURE_INVALID: 'The doorway could not confirm your node’s answer; start the move again.',
    KEY_MOVED: 'This account changed during the move; reload this page.',
    NOT_STARTED_HERE:
      'This answer is not for a move started from this browser. Nothing changed; start the move here.',
  };
  return (
    messages[code ?? ''] ?? 'The move could not be completed; reload your account and try again.'
  );
}
