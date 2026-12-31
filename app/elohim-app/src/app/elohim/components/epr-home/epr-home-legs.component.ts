import { CommonModule, DOCUMENT } from '@angular/common';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { RouterModule } from '@angular/router';

import 'elohim-core/register';
import 'elohim-imagodei/register';

import { eprToUniversalHref } from '@elohim/service';

import { EprRelationship } from '../../models/epr-head.model';
import { EprRelationshipsPanelComponent } from '../epr-relationships-panel/epr-relationships-panel.component';

import {
  EprHomeAtom,
  FoldLeg,
  LegAnchor,
  StewardRow,
  attentionLine,
  daysRemainingWords,
  dayWords,
  healthWords,
  holdingWords,
  labelWords,
  peerCount,
  shortAnchor,
  sizeWords,
  verifyLine,
} from './epr-home.model';

import type { SeeAlsoRow } from './epr-home-see-also';
import type { AttestationView } from '@app/generated/attestation-view';
import type { ResilienceSnapshotView } from '@app/generated/resilience-snapshot-view';
import type {
  ChallengeView,
  ContentEngagementStatsView,
  ContributorPresenceView,
  GovernanceStateView,
  VerificationResultView,
} from '@elohim/storage-client/generated';
import type { ResilienceView } from '@elohim/storage-client/generated/ResilienceView';
import type {
  ElohimGateFeedbackTrigger as GateTrigger,
  GateFeedbackMenuItem,
  GateFeedbackType,
} from 'elohim-core';

/** "concept-bidirectional-trust" → "Bidirectional trust" (label absent → humanized slug). */
export function humanizeSlug(slug: string): string {
  const words = slug
    .replace(/^(concept|fct-module-\d+)-/, '')
    .split(/[-_]+/)
    .filter(Boolean);
  return words.map((w, i) => (i === 0 ? w.charAt(0).toUpperCase() + w.slice(1) : w)).join(' ');
}

/** How long an arrival at a leg follows it while the page above is still settling. */
const ARRIVAL_SETTLES_MS = 5000;
/** What a person does first when they mean to move the page themselves. */
const READER_MOVES = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;

/** A request to open one leg's fold (a new object each time, so a repeat re-opens). */
export interface FoldRequest {
  leg: LegAnchor;
}

/** The "is it still whole" check, as the frame tracks it. */
export type VerifyState =
  | { state: 'idle' }
  | { state: 'checking' }
  | { state: 'done'; result: VerificationResultView }
  | { state: 'failed' };

/** Copies of the bytes, as the distribution summary states them. */
export interface CopiesSummary {
  has: number;
  wants: number;
  health: string;
  /** False when no copy has ever been checked, so `has` counts nothing yet. */
  checked: boolean;
}

/** The title of a record named beside this one; null when this doorway answered 404 for it. */
export type NeighbourTitles = ReadonlyMap<string, string | null>;

/** What the node does with a flag, feedback or a report: all three are kept the same way. */
const KEPT =
  'Your words are saved with your account, and they are not private. Nobody is told about them, and no page shows them yet.';

/** Every kind of concern, each with what becomes of it, said before the person writes. */
const CONCERN_KINDS: GateFeedbackMenuItem[] = [
  { type: 'flag', label: 'Flag', note: KEPT },
  {
    type: 'challenge',
    label: 'Challenge',
    note: 'Your challenge is saved with your account, and anyone can read it. It is listed on this page, but nobody is sent a message about it.',
  },
  { type: 'feedback', label: 'Feedback', note: KEPT },
  { type: 'report', label: 'Report Issue', note: KEPT },
];

/** Sends a concern raised through the gate trigger; it rejects when that did not arrive. */
export type SendConcern = (type: GateFeedbackType, text: string) => Promise<void>;

/**
 * The legs of the atom, in household words (spec §2.2), each with its fold
 * (§11.1) — closed by default, opened by its toggle or by `openFold` naming
 * the leg. Presentational: everything arrives as inputs; the frame owns
 * loading and every write.
 *
 * `undefined` on a loadable input = still checking; `null` = could not read it.
 */
@Component({
  selector: 'app-epr-home-legs',
  standalone: true,
  imports: [CommonModule, RouterModule, EprRelationshipsPanelComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './epr-home-legs.component.html',
  styleUrl: './epr-home-legs.component.css',
})
export class EprHomeLegsComponent {
  protected readonly peerCount = peerCount;
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private readonly document = inject(DOCUMENT);
  private readonly raise = viewChild<ElementRef<GateTrigger>>('raise');

  readonly atom = input.required<EprHomeAtom>();
  /** `undefined` = not yet asked; `null` = asked, nothing found (spec F5). */
  readonly snapshot = input<ResilienceSnapshotView | null | undefined>(undefined);
  readonly stewards = input<StewardRow[] | null | undefined>(undefined);
  readonly relationships = input<EprRelationship[]>([]);
  readonly challenges = input<ChallengeView[] | null | undefined>(undefined);
  readonly peersHolding = input<number | null>(null);
  readonly copies = input<CopiesSummary | null>(null);
  readonly resilience = input<ResilienceView | null | undefined>(undefined);
  readonly verification = input<VerifyState>({ state: 'idle' });
  readonly attestations = input<AttestationView[] | null | undefined>(undefined);
  readonly governanceState = input<GovernanceStateView | null>(null);
  readonly seeAlso = input<SeeAlsoRow[] | null | undefined>(undefined);
  /** Titles looked up so far; a record not in it is shown by a name made from its id. */
  readonly titles = input<NeighbourTitles>(new Map());
  /** Names this record gives that its graph leaves out: they may not be reachable from here. */
  readonly unlistedNames = input<ReadonlySet<string>>(new Set());
  readonly contributors = input<ContributorPresenceView[]>([]);
  readonly engagement = input<ContentEngagementStatsView | null | undefined>(undefined);
  /** True when a write can be made as the signed-in person (a session with a human id). */
  readonly canWrite = input(false);
  readonly concernNote = input<string | null>(null);
  readonly sendConcern = input<SendConcern | null>(null);
  readonly downloadHref = input<string | null>(null);
  readonly openFold = input<FoldRequest | null>(null);

  readonly foldOpened = output<FoldLeg>();
  readonly verify = output<void>();

  /** Which folds are open. A new request adds its leg; toggles flip one leg. */
  readonly open = linkedSignal<{ id: string; req: FoldRequest | null }, ReadonlySet<string>>({
    source: () => ({ id: this.atom().id, req: this.openFold() }),
    computation: ({ id, req }, previous) => {
      const next = new Set(previous?.source.id === id ? previous.value : []);
      if (req && req.leg !== 'here') next.add(req.leg);
      return next;
    },
  });

  readonly holding = computed(() => holdingWords(this.snapshot()));
  readonly pips = computed(() =>
    Array.from({ length: this.holding().wants }, (_, i) => i < this.holding().has)
  );
  readonly related = computed(() =>
    this.atom()
      .relatedIds.map(id => ({
        id,
        label: this.titles().get(id) ?? humanizeSlug(id),
        outOfReach: this.titles().get(id) === null,
        unlisted: this.unlistedNames().has(id) && !this.titles().get(id),
        href: eprToUniversalHref({ id, tier: 'head' }),
      }))
      // The ones that open come first; the rest keep the order the record gives them.
      .sort((a, b) => Number(a.outOfReach || a.unlisted) - Number(b.outOfReach || b.unlisted))
  );
  readonly openChallenges = computed(() =>
    (this.challenges() ?? []).filter(
      c => c.state !== 'responded' && !c.respondedAt && !c.resolvedAt
    )
  );
  readonly labels = computed(() => labelWords(this.governanceState()?.labels));
  readonly labelsReviewed = computed(() => {
    const at = this.governanceState()?.lastUpdated ?? this.governanceState()?.updatedAt;
    return at ? dayWords(at) : null;
  });
  readonly anchorShort = computed(() => {
    const h = this.atom().dhtAnchorHash;
    return h ? shortAnchor(h) : null;
  });
  readonly anchorLine = computed(
    () =>
      ({
        live: 'verified on this doorway',
        dead: 'not found from this doorway',
        unverified: 'not yet verified on this doorway',
      })[this.atom().dhtAnchorState]
  );
  /** The address of the bytes themselves: it names this version and no other. */
  readonly versionShort = computed(() => {
    const { blobCid, bytesAreCover } = this.atom();
    return blobCid && !bytesAreCover ? shortAnchor(blobCid) : null;
  });
  private readonly copyOutcome = signal<{ cid: string; ok: boolean } | null>(null);
  readonly copied = computed(() => {
    const { cid, ok } = this.copyOutcome() ?? { cid: '', ok: null };
    return cid === this.atom().blobCid ? ok : null;
  });
  readonly downloadLabel = computed(() => {
    const { bytesAreCover, contentFormat } = this.atom();
    if (bytesAreCover) return 'Download cover image';
    if (contentFormat === 'html5-app') return 'Download the files (zip)';
    return contentFormat === 'markdown' ? 'Download the text' : 'Download the content';
  });
  readonly signInReturn = computed(() => ({
    returnUrl: eprToUniversalHref({ id: this.atom().id, tier: 'head' }),
  }));
  readonly addedOn = computed(() => dayWords(this.atom().createdAt));
  readonly updatedOn = computed(() => dayWords(this.atom().updatedAt));
  readonly rawHref = computed(() =>
    eprToUniversalHref({ id: this.atom().id, tier: 'head', subview: 'raw' })
  );
  readonly sourceLabel = computed(() => {
    const s = this.atom().sourceUrl ?? this.atom().canonicalUrl;
    return s ? s.replace(/^https?:\/\//, '').replace(/\/$/, '') : null;
  });

  readonly health = computed(() => {
    const r = this.resilience();
    return r ? healthWords(r) : null;
  });
  readonly storageCommitted = computed(() => {
    const r = this.resilience();
    return r && Number(r.commitments.totalCommittedBytes) > 0
      ? sizeWords(r.commitments.totalCommittedBytes)
      : null;
  });
  readonly verifyWords = computed(() => {
    const v = this.verification();
    if (v.state === 'done') return verifyLine(v.result);
    if (v.state === 'failed') return "Couldn't run the check from here.";
    return null;
  });
  readonly attention = computed(() => attentionLine(this.engagement()));
  /** Neighbours beyond the ones this record names itself, which are already listed above. */
  readonly seeAlsoRows = computed(() => {
    const listed = new Set([...this.atom().relatedIds, ...this.relationships().map(r => r.target)]);
    return (this.seeAlso() ?? [])
      .filter(r => !listed.has(r.targetId))
      .map(r => ({
        id: r.id,
        targetId: r.targetId,
        title: r.target?.title ?? this.titles().get(r.targetId) ?? humanizeSlug(r.targetId),
        kind: r.relationshipType.replace(/_/g, ' ').toLowerCase(),
        inference: r.inferenceSource === 'explicit' ? 'explicit' : 'discovered',
        href: eprToUniversalHref({ id: r.targetId, tier: 'head' }),
      }));
  });

  constructor() {
    // Angular binds no property whose name begins with "on".
    effect(() => {
      const trigger = this.raise()?.nativeElement;
      if (trigger) trigger.onFeedbackSubmit = this.onConcern;
    });
    // Arriving with a leg's fragment (or the footer's Network detail) brings
    // that leg into view; the router does no anchor scrolling here.
    effect(onCleanup => {
      const req = this.openFold();
      if (!req) return;
      let stop: (() => void) | undefined;
      const pending = afterNextRender(
        () => {
          const el = this.host.nativeElement.querySelector<HTMLElement>(`#${req.leg}`);
          if (el && typeof el.scrollIntoView === 'function') stop = this.arriveAt(el);
        },
        { injector: this.injector }
      );
      onCleanup(() => {
        pending.destroy();
        stop?.();
      });
    });
  }

  /**
   * Bring a leg to the top and keep it there while late answers change the page
   * above it (the held-by chip can drop from two lines to one on a phone).
   * The reader's first move ends it.
   */
  private arriveAt(el: HTMLElement): () => void {
    const bring = (): void => el.scrollIntoView({ block: 'start' });
    bring();
    const win = this.document.defaultView;
    if (!win?.ResizeObserver) return () => undefined;
    const watcher = new win.ResizeObserver(bring);
    const stop = (): void => {
      watcher.disconnect();
      win.clearTimeout(timer);
      for (const move of READER_MOVES) win.removeEventListener(move, stop, true);
    };
    const timer = win.setTimeout(stop, ARRIVAL_SETTLES_MS);
    for (const move of READER_MOVES) {
      win.addEventListener(move, stop, { capture: true, passive: true });
    }
    watcher.observe(this.host.nativeElement.closest('.epr-home') ?? this.host.nativeElement);
    return stop;
  }

  isOpen(leg: FoldLeg): boolean {
    return this.open().has(leg);
  }

  toggle(leg: FoldLeg): void {
    const next = new Set(this.open());
    if (next.has(leg)) {
      next.delete(leg);
    } else {
      next.add(leg);
      this.foldOpened.emit(leg);
    }
    this.open.set(next);
  }

  protected readonly concernKinds = CONCERN_KINDS;

  /** The dialog waits for this: it keeps the words, and says so, when they did not arrive. */
  private readonly onConcern: GateTrigger['onFeedbackSubmit'] = (type, _contentId, text) =>
    this.sendConcern()?.(type, text) ?? Promise.reject(new Error('Nothing here sends a concern'));

  contribution(row: StewardRow): string {
    return row.contributionType.replace(/_/g, ' ');
  }

  since(row: StewardRow): string {
    return dayWords(row.effectiveFrom);
  }

  /** "60% share" — a share of stewardship, stated by the allocation. */
  share(row: StewardRow): string | null {
    return row.allocationRatio === undefined
      ? null
      : `${Math.round(row.allocationRatio * 100)}% share`;
  }

  recognition(row: StewardRow): string | null {
    return row.recognitionAccumulated === undefined
      ? null
      : `${row.recognitionAccumulated} recognition`;
  }

  challengeDays(c: ChallengeView): string | null {
    return daysRemainingWords(c);
  }

  filedOn(c: ChallengeView): string {
    return dayWords(c.filedAt);
  }

  grounds(c: ChallengeView): string {
    return c.groundsPrimary.replace(/_/g, ' ');
  }

  attestedOn(a: AttestationView): string {
    return dayWords(a.createdAt);
  }

  proofWords(a: AttestationView): string {
    return a.proofClass.replace(/-/g, ' ');
  }

  /** Which of the two addresses an attestation speaks about: the bytes, or the page. */
  about(a: AttestationView): string | null {
    if (a.subjectCid === this.atom().blobCid) return 'about this version';
    return a.subjectCid === this.atom().id ? 'about the page' : null;
  }

  async copyVersion(): Promise<void> {
    const cid = this.atom().blobCid;
    if (!cid) return;
    try {
      const clipboard = this.document.defaultView?.navigator.clipboard;
      if (!clipboard) throw new Error('no clipboard here');
      await clipboard.writeText(cid);
      this.copyOutcome.set({ cid, ok: true });
    } catch {
      this.copyOutcome.set({ cid, ok: false });
    }
  }

  replicaHealthWords(health: string): string {
    return health.replace(/_/g, ' ');
  }
}
