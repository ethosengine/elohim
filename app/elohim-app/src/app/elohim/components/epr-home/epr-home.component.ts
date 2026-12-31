import { CommonModule, DOCUMENT } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  afterRenderEffect,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { takeUntilDestroyed, toObservable, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterModule } from '@angular/router';

import {
  Observable,
  Subject,
  catchError,
  combineLatest,
  distinctUntilChanged,
  forkJoin,
  from,
  map,
  merge,
  mergeMap,
  of,
  startWith,
  switchMap,
  take,
  tap,
} from 'rxjs';

import 'elohim-core/register';

import { AuthService } from '@app/imagodei/services/auth.service';

import { ObservationEmitterService, scrollDepthPct } from '@elohim/rea-runtime';
import { GovernanceApiService, eprToUniversalHref } from '@elohim/service';
import { DistributionService, ResilienceService } from '@elohim/service/public-api';

import { environment } from '../../../../environments/environment';
import { SeoService } from '../../../services/seo.service';
import { EprRelationship } from '../../models/epr-head.model';
import { AffinityTrackingService } from '../../services/affinity-tracking.service';
import { EprNavService } from '../../services/epr-nav.service';
import { EprResolverService } from '../../services/epr-resolver.service';
import { ResilienceDetailService } from '../../services/resilience-detail.service';
import { SessionNavStackService } from '../../services/session-nav-stack.service';
import { StorageApiService } from '../../services/storage-api.service';
import { StorageClientService } from '../../services/storage-client.service';
import { EprFocalComponent } from '../epr-focal/epr-focal.component';

import { editInBundle, openInBundle } from './bundle-lens';
import {
  SendConcern,
  CopiesSummary,
  EprHomeLegsComponent,
  FoldRequest,
  VerifyState,
  humanizeSlug,
} from './epr-home-legs.component';
import { SeeAlsoRow, mergeSeeAlso } from './epr-home-see-also';
import {
  challengeInput,
  concernSignal,
  landedSummary,
  reactionCounts,
  reactionSignal,
} from './epr-home-signals';
import {
  EprHomeAtom,
  FoldLeg,
  LegAnchor,
  OutlineLesson,
  OutlinePart,
  OutlineStep,
  StepRecord,
  StewardRow,
  anchorWords,
  discussionTitle,
  heldChip,
  holdingWords,
  legFromFragment,
  otherDoorways,
  plainTags,
  reachSubtitle,
  stepName,
  toAtom,
  toStepRecord,
} from './epr-home.model';
import { RecordAnswer, readRecord } from './read-record';

import type { AttestationView } from '@app/generated/attestation-view';
import type { ResilienceSnapshotView } from '@app/generated/resilience-snapshot-view';
import type {
  ChallengeView,
  ContentGraphView,
  ContentEngagementStatsView,
  ContributorPresenceView,
  DiscussionView,
  GovernanceStateView,
  SignalAggregateView,
} from '@elohim/storage-client/generated';
import type { ResilienceView } from '@elohim/storage-client/generated/ResilienceView';
import type { GateFeedbackType, ReactionSubmitEvent } from 'elohim-core';

type LoadState =
  | { status: 'loading'; id: string }
  | { status: 'loaded'; id: string; atom: EprHomeAtom }
  | { status: 'not-found' | 'held' | 'error'; id: string };

/** The panel each state of the page is drawn with; "held" is not a failure to load. */
const PANEL_STATE: Readonly<Record<LoadState['status'], string>> = {
  loading: 'loading',
  loaded: 'loading',
  'not-found': 'empty',
  held: 'not-permitted',
  error: 'could-not-load',
};

/** The tab's title while there is no record to name it. */
const ABSENCE_TITLES: Readonly<Partial<Record<LoadState['status'], string>>> = {
  'not-found': 'Out of reach',
  held: 'Not open to you yet',
  error: "Couldn't load this",
};

/** Steps are read a few at a time: a part can hold a dozen, and each is its own request. */
const STEPS_AT_ONCE = 4;

/** The global focused-view effect (navigation hidden, scroll locked) the shell styles own. */
const FOCUSED_VIEW_BODY_CLASS = 'focused-view-mode';

/** The mark a first view leaves (AffinityTrackingService.trackView). */
const SEEN_ONLY = 0.2;

/** What the person is told once a concern has been recorded. */
const CONCERN_RECORDED: Readonly<Record<GateFeedbackType, string>> = {
  challenge: 'Your challenge was filed. It is listed here.',
  flag: 'Your flag was recorded.',
  feedback: 'Your feedback was recorded.',
  report: 'Your report was recorded.',
};

/** The side column on a wide page; on a narrow one it comes after the whole content. */
const ABOUT_ID = 'about-this-record';

/** The frame's scroller when Focus is on (fixed, overflow:auto). */
const FOCUS_SCROLLER_CLASS = 'epr-home';

/**
 * EprHomeComponent — the shell-owned universal address (/epr/{id}).
 *
 * One frame for every atom: arrival · identity · focal render shaped by format
 * · the legs, each with its fold · the commons · the address line. Reads the
 * RAW ContentView for the frame and hands only the slug to <app-epr-focal>;
 * imports nothing from the lamad bundle. An unreachable atom renders the
 * designed gate (spec §2.5) — never a wall, never the controls of a thing that
 * cannot be seen. Since spec §11 the home also carries every concern the
 * legacy resource viewer did; `/resource/{id}` redirects here.
 *
 * Writes go through existing coordinator-backed routes only, and every write
 * field comes from the session or a declared vocabulary (epr-home-signals.ts).
 */
@Component({
  selector: 'app-epr-home',
  standalone: true,
  imports: [CommonModule, RouterModule, EprFocalComponent, EprHomeLegsComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './epr-home.component.html',
  styleUrl: './epr-home.component.css',
  host: {
    '[class.epr-home--focused]': 'focused()',
    '(document:keydown.escape)': 'exitFocus()',
  },
})
export class EprHomeComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly http = inject(HttpClient);
  private readonly storage = inject(StorageClientService);
  private readonly resilience = inject(ResilienceService);
  private readonly resilienceDetail = inject(ResilienceDetailService);
  private readonly distribution = inject(DistributionService);
  private readonly storageApi = inject(StorageApiService);
  private readonly eprResolver = inject(EprResolverService);
  private readonly governance = inject(GovernanceApiService);
  private readonly navStack = inject(SessionNavStackService);
  private readonly eprNav = inject(EprNavService);
  private readonly auth = inject(AuthService);
  private readonly affinityService = inject(AffinityTrackingService);
  private readonly seoService = inject(SeoService);
  /** Witnesses dwell + scroll depth as a `lamad:content-viewed` observation (R-A1/R-A3). */
  private readonly observationEmitter = inject(ObservationEmitterService);
  private readonly document = inject(DOCUMENT);
  private readonly elRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);

  /** True when the browser's Back or Forward brought us here, not a link. */
  private readonly viaHistory = signal(false);

  private readonly retries = new Subject<void>();

  private readonly state = toSignal(
    this.route.paramMap.pipe(
      map(p => p.get('resourceId') ?? ''),
      distinctUntilChanged(),
      tap(() => this.viaHistory.set(this.cameThroughHistory())),
      switchMap(id =>
        id
          ? this.retries.pipe(
              startWith(undefined),
              switchMap(() => this.load(id))
            )
          : of<LoadState>({ status: 'not-found', id })
      )
    ),
    { initialValue: { status: 'loading', id: '' } as LoadState }
  );

  readonly resourceId = computed(() => this.state().id);
  readonly stateTestId = computed(
    () => `epr-home-${this.status() === 'not-found' ? 'gate' : this.status()}`
  );
  readonly panelState = computed(() => PANEL_STATE[this.status()]);
  /** The record is here and its content is not: said in the content's place. */
  readonly contentMissing = signal(false);
  readonly status = computed(() => this.state().status);
  readonly atom = computed<EprHomeAtom | null>(() => {
    const s = this.state();
    return s.status === 'loaded' ? s.atom : null;
  });

  /** The loaded atom's id as a stream — every leg loader keys off it. */
  private readonly atomId$ = toObservable(this.atom).pipe(
    map(a => a?.id ?? null),
    distinctUntilChanged()
  );

  // ── Folds: a route fragment or an in-page click opens a leg's fold ─────────

  private readonly legClicks = new Subject<LegAnchor>();
  private readonly fragment$ = this.route.fragment ?? of(null);

  /** A new object per request, so arriving at the same leg twice re-opens it. */
  readonly openFold = toSignal<FoldRequest | null>(
    merge(
      combineLatest([this.route.paramMap, this.fragment$]).pipe(map(([, f]) => legFromFragment(f))),
      this.legClicks
    ).pipe(map(leg => (leg ? { leg } : null))),
    { initialValue: null }
  );

  /** The atom whose network detail has been asked for (lazy: holds fold or #holds). */
  private readonly resilienceWantedFor = signal<string | null>(null);

  /**
   * `undefined` until the snapshot of the current atom arrives, `null` when it
   * could not be read. Neither says that nobody holds it (spec F5).
   */
  readonly snapshot = toSignal<ResilienceSnapshotView | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.resilience.getSnapshot(id).pipe(
              catchError(() => of(null)),
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  private readonly distributionSummary = toSignal<CopiesSummary | null>(
    toObservable(this.atom).pipe(
      map(a => a?.blobCid ?? null),
      distinctUntilChanged(),
      switchMap(hash =>
        hash
          ? from(this.distribution.getDetails(hash)).pipe(
              map(
                (d): CopiesSummary => ({
                  has: d.summary.replicaCount,
                  wants: d.summary.replicaTarget,
                  health: d.summary.replicaHealth,
                  checked: d.summary.lastVerifiedSeconds > 0,
                })
              ),
              catchError(() => of(null))
            )
          : of(null)
      )
    ),
    { initialValue: null }
  );

  readonly peersHolding = computed(() => this.distributionSummary()?.has ?? null);

  readonly resilienceDetailView = toSignal<ResilienceView | null | undefined>(
    combineLatest([this.atomId$, toObservable(this.resilienceWantedFor)]).pipe(
      map(([id, wanted]) => (id && id === wanted ? id : null)),
      distinctUntilChanged(),
      switchMap(id =>
        id
          ? this.resilienceDetail.getResilience(id).pipe(
              catchError(() => of(null)),
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  /**
   * Copies, unless the count is a blank reading: none found, none ever checked,
   * while other readings on this page already name who holds it.
   */
  readonly copies = computed(() => {
    const c = this.distributionSummary();
    if (!c || c.wants <= 0) return null;
    const holdersKnown =
      holdingWords(this.snapshot()).has > 0 ||
      (this.resilienceDetailView()?.distribution.distinctPeers ?? 0) > 0;
    return c.has === 0 && !c.checked && holdersKnown ? null : c;
  });

  private readonly verifyState = signal<{ id: string; state: VerifyState } | null>(null);
  readonly verification = computed<VerifyState>(() => {
    const v = this.verifyState();
    return v && v.id === this.atom()?.id ? v.state : { state: 'idle' };
  });

  /** `undefined` while reading, `null` when it could not be read. */
  readonly stewards = toSignal<StewardRow[] | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.storageApi.getContentStewardship(id).pipe(
              map(view =>
                view.allocations.map(
                  (r): StewardRow => ({
                    stewardPresenceId: r.stewardPresenceId,
                    displayName: r.steward?.displayName ?? null,
                    contributionType: r.contributionType,
                    effectiveFrom: r.effectiveFrom,
                    allocationRatio: r.allocationRatio,
                    recognitionAccumulated: r.recognitionAccumulated,
                    disputed: !!r.disputeId || !!r.disputedAt,
                    disputeReason: r.disputeReason,
                  })
                )
              ),
              catchError(() => of(null)),
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  readonly relationships = toSignal(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.eprResolver.resolveEprHead(id).pipe(
              map((head): EprRelationship[] => head?.relationships ?? []),
              catchError(() => of<EprRelationship[]>([]))
            )
          : of<EprRelationship[]>([])
      )
    ),
    { initialValue: [] as EprRelationship[] }
  );

  private readonly challengesRefresh = signal(0);
  private readonly challengesRefresh$ = toObservable(this.challengesRefresh);
  /**
   * `undefined` while reading, `null` when it could not be read. A re-read after
   * filing keeps the list on the page until the new one arrives.
   */
  readonly challenges = toSignal<ChallengeView[] | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.challengesRefresh$.pipe(
              switchMap(() =>
                this.readGovernanceRows<ChallengeView>('challenges', {
                  entityType: 'content',
                  entityId: id,
                })
              ),
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  /**
   * Not read yet (spec §8). GET /api/v1/governance/state answers 404 for every
   * atom that has no governance record, and the browser logs each 404 as a
   * console error on a page that has nothing wrong with it. The legs keep
   * their labels input; wire the read back when the route answers "no state"
   * without an error status.
   */
  readonly governanceState = signal<GovernanceStateView | null>(null).asReadonly();

  /**
   * Attestations name the content by its CID (subject_cid); the slug is asked
   * too because no content-quality minter has fixed the key yet (see lamad
   * data-loader "KEYING CAVEAT"). Rows are de-duplicated by attestation id.
   */
  readonly attestations = toSignal<AttestationView[] | null | undefined>(
    toObservable(this.atom).pipe(
      map(a => (a ? { id: a.id, cid: a.blobCid } : null)),
      distinctUntilChanged((x, y) => x?.id === y?.id && x?.cid === y?.cid),
      switchMap(keys => {
        if (!keys) return of(undefined);
        const subjects = [keys.id, ...(keys.cid && keys.cid !== keys.id ? [keys.cid] : [])];
        return forkJoin(
          subjects.map(subjectCid =>
            this.http.get<AttestationView[]>('/api/v1/attestations/unified', {
              params: { subjectCid },
            })
          )
        ).pipe(
          map(lists => {
            const seen = new Set<string>();
            return lists.flat().filter(a => !seen.has(a.id) && !!seen.add(a.id));
          }),
          catchError(() => of(null)),
          startWith(undefined)
        );
      })
    ),
    { initialValue: undefined }
  );

  readonly seeAlso = toSignal<SeeAlsoRow[] | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? // The computed graph carries both kinds: authored edges arrive marked
            // `explicit`, discovered ones by how they were found (`tag`, …). The
            // persisted /db/relationships list is not read here: on the live
            // doorway it ignores `sourceId` and answers a paged envelope.
            this.http
              .get<ContentGraphView>(
                `${this.storage.getStorageBaseUrl()}/db/relationships/graph/${encodeURIComponent(id)}?computed=true`
              )
              .pipe(
                map(graph => mergeSeeAlso([], graph)),
                catchError(() => of(null)),
                startWith(undefined)
              )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  /**
   * Titles of the records named beside this one, read from their ~1 KB heads.
   * The graph lists only neighbours this doorway holds, so once it carries this
   * record's own names (`explicit`), a name missing from it is not asked for:
   * the answer would be a 404, which the browser logs as an error on a page
   * that has nothing wrong with it; its row says it may not be reachable.
   * Discovered neighbours wait for the fold. `null` is a record that is not here.
   */
  readonly neighbourTitles = signal<ReadonlyMap<string, string | null>>(new Map());
  private readonly titlesAsked = new Set<string>();
  /** Counts the times "See also" was opened: each is another try at a title that failed. */
  private readonly titlesRetry = signal(0);
  private readonly seeAlsoWantedFor = signal<string | null>(null);
  /** This record's own names that the graph, though it carries such names, leaves out. */
  readonly unlistedNames = computed<ReadonlySet<string>>(() => {
    const near = this.seeAlso() ?? [];
    if (!near.some(r => r.inferenceSource === 'explicit')) return new Set();
    const held = new Set(near.map(r => r.targetId));
    return new Set((this.atom()?.relatedIds ?? []).filter(id => !held.has(id)));
  });
  private readonly titlesWanted = computed<string[]>(() => {
    const a = this.atom();
    const near = this.seeAlso();
    if (!a || near === undefined) return [];
    const unlisted = this.unlistedNames();
    const named = a.relatedIds.filter(id => !unlisted.has(id));
    return this.seeAlsoWantedFor() === a.id
      ? [...named, ...(near ?? []).map(r => r.targetId)]
      : named;
  });

  readonly contributors = toSignal(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.storageApi
              .getPresenceForContent(id)
              .pipe(catchError(() => of<ContributorPresenceView[]>([])))
          : of<ContributorPresenceView[]>([])
      )
    ),
    { initialValue: [] as ContributorPresenceView[] }
  );

  readonly engagement = toSignal<ContentEngagementStatsView | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.storage.getContentEngagement(id).pipe(
              catchError(() => of(null)),
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );

  private readonly signalsRefresh = signal(0);
  /** `undefined` while reading, `null` when it could not be read. */
  readonly signalAggregate = toSignal<SignalAggregateView | null | undefined>(
    combineLatest([this.atomId$, toObservable(this.signalsRefresh)]).pipe(
      switchMap(([id]) =>
        id
          ? // Read here because the shared client answers a failed read with zeros.
            this.http
              .get<SignalAggregateView>('/api/v1/governance/signals/aggregate', {
                params: { entityType: 'content', entityId: id },
              })
              .pipe(catchError(() => of(null)))
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );
  readonly reactionCounts = computed(() => reactionCounts(this.signalAggregate()));
  readonly landedLine = computed(() => {
    const aggregate = this.signalAggregate();
    if (aggregate === undefined) return 'Checking…';
    if (aggregate === null) return "Couldn't read this from here.";
    return landedSummary(aggregate) ?? 'No one has reacted here yet.';
  });

  private readonly discussionsRaw = toSignal<DiscussionView[] | null | undefined>(
    this.atomId$.pipe(
      switchMap(id =>
        id
          ? this.readGovernanceRows<DiscussionView>('discussions', { contentId: id }).pipe(
              startWith(undefined)
            )
          : of(undefined)
      )
    ),
    { initialValue: undefined }
  );
  /** Whether the conversations are still being read, could not be read, or are here. */
  readonly discussionsState = computed(() => {
    const raw = this.discussionsRaw();
    if (raw === undefined) return 'reading';
    return raw === null ? 'unread' : 'read';
  });

  /** Top-level conversations, newest first, each with its row title in words. */
  readonly discussions = computed(() =>
    (this.discussionsRaw() ?? [])
      .filter(d => !d.parentId)
      .map(d => ({
        id: d.id,
        title: discussionTitle(d),
        category: d.category,
        status: d.status,
        messages: d.messageCount ?? 0,
        at: d.lastActivityAt ?? d.updatedAt ?? d.createdAt,
      }))
      .sort((a, b) => (a.at < b.at ? 1 : -1))
  );

  readonly heldChipLabel = computed(() => heldChip(holdingWords(this.snapshot())));
  readonly heldWarm = computed(() => holdingWords(this.snapshot()).warm);

  readonly reachLabel = computed(() => {
    const r = this.atom()?.reach ?? 'commons';
    return r.charAt(0).toUpperCase() + r.slice(1);
  });
  readonly reachSub = computed(() => reachSubtitle(this.atom()?.reach ?? 'commons'));
  readonly notarizedLabel = computed(() => {
    const a = this.atom();
    if (a?.trust === 'notarized') return 'Notarized';
    return a?.dhtAnchorState === 'dead' ? 'Not confirmed' : 'Not yet notarized';
  });
  readonly anchorSub = computed(() => {
    const a = this.atom();
    return a ? anchorWords(a.trust, a.dhtAnchorState) : '';
  });
  readonly eyebrow = computed<string[]>(() => {
    const a = this.atom();
    if (!a) return [];
    return [
      humanizeSlug(a.category ?? a.contentType),
      a.version ? `v${a.version}` : null,
      a.estimatedTime,
      a.author ? `by ${a.author}` : null,
      a.license,
    ].filter((x): x is string => !!x);
  });
  readonly tags = computed(() => {
    const a = this.atom();
    return a ? plainTags(a) : [];
  });
  /** A long description starts folded, so the record itself starts sooner. */
  readonly ledeOpen = signal(false);
  private readonly lede = viewChild<ElementRef<HTMLElement>>('lede');
  /** Measured: the fold does not hold the whole description, so there is more to show. */
  readonly ledeClipped = signal(false);
  readonly address = computed(() => eprToUniversalHref({ id: this.resourceId(), tier: 'head' }));
  /** This same address on the other doorways the app is configured with. */
  readonly elsewhere = computed(() =>
    otherDoorways(environment.client, this.document.defaultView?.location.origin ?? null).map(
      origin => ({ href: `${origin}${this.address()}`, host: new URL(origin).host })
    )
  );
  readonly searchHref = '/lamad/search'; // route-literal-ok: cross-bundle mount link, not a minted content link
  readonly aboutHref = computed(() => `${this.address()}#${ABOUT_ID}`);
  /** The in-page address of "Who holds it" with its network detail open. */
  readonly holdsHref = computed(() => `${this.address()}#holds`);

  /** The cross-bundle "Open in <Bundle>" lens — minted from the generated all-bundle claims. */
  readonly lens = computed(() => {
    const a = this.atom();
    return a ? openInBundle(a.contentType, a.id) : null;
  });

  readonly signedIn = this.auth.isAuthenticated;
  /** Writes are made AS the signed-in human; no human id → no write affordance. */
  private readonly humanId = computed(() =>
    this.auth.isAuthenticated() ? (this.auth.humanId() ?? null) : null
  );
  readonly canWrite = computed(() => !!this.humanId());

  /** "Edit in <Bundle>" — signed in only, never for a generated path-step id. */
  readonly editLens = computed(() => {
    const a = this.atom();
    return a && this.signedIn() ? editInBundle(a.id) : null;
  });

  readonly downloadHref = computed(() => {
    const hash = this.atom()?.blobCid;
    // getBlobUrl resolves the base URL through the connection strategy, which
    // logs; the logger keeps its recent lines in a signal, and a signal write
    // inside a computed throws NG0600 (seen signed in, where debug logging is
    // on). Build the URL outside the reactive context.
    return hash ? untracked(() => this.storage.getBlobUrl(hash)) : null;
  });

  readonly concernNote = signal<string | null>(null);
  /** Said when a reaction was not saved. */
  readonly reactionNote = signal<string | null>(null);

  readonly focused = signal(false);

  /**
   * Where you actually came from — the previous stop on the session nav
   * stack, or nothing. A loaded atom records ITSELF on load, so its own
   * entry is now the top of the stack and `previous()` (second-to-last)
   * correctly names the prior stop. The gate never records itself (an
   * unreachable id isn't a place to come back to — spec §12.2), so nothing
   * pushed a "self" entry for it to skip past: the top of the stack IS the
   * prior stop, read directly.
   */
  readonly arrival = computed(() => {
    const gate = this.status() !== 'loaded';
    // Back or Forward onto a gate: the top of the stack is where you were
    // headed, not where you came from, and nothing here knows the difference.
    if (gate && this.viaHistory()) return null;
    const prev = gate ? (this.navStack.entries().at(-1) ?? null) : this.navStack.previous();
    // An atom that was viewed, recorded, then became unreachable (or whose
    // anchor changed between two views) would otherwise have the entry point
    // right back at this same address. A page never names itself as its own
    // arrival.
    if (!prev || prev.url === this.address()) return null;
    // An app's old address for this record only hands over to this page.
    if (prev.url.endsWith(`/resource/${this.resourceId()}`)) return null; // route-literal-ok: recognises the retired address
    const label = (prev.label ?? prev.url).replace(/ \| Elohim Protocol$/, '').trim();
    return { href: prev.url, label: label || prev.url };
  });

  private readonly affinityTick = toSignal(this.affinityService.affinity$, { initialValue: null });
  readonly affinity = computed(() => {
    this.affinityTick();
    const a = this.atom();
    return a ? this.affinityService.getAffinity(a.id) : 0;
  });
  /** Opening a page records 0.2 for it, which says that it was seen and nothing more. */
  readonly affinityWord = computed(() => {
    const v = this.affinity();
    if (v === 0) return 'Not seen yet';
    if (v > 0.9) return 'Got it';
    return v > SEEN_ONLY ? 'Practicing' : 'Seen';
  });

  /**
   * The reaction bar's `reaction-submit` event, recorded as the signed-in
   * human. (Angular refuses a binding to an `on*` property, so the element's
   * event is the seam rather than its `onReactionSubmit` callback.)
   */
  onReaction(event: Event): void {
    const detail = (event as CustomEvent<ReactionSubmitEvent>).detail;
    const humanId = this.humanId();
    if (!humanId || !detail?.type) return;
    const id = this.resourceId();
    this.reactionNote.set(null);
    this.governance
      .recordSignal(reactionSignal(detail, humanId))
      .then(() => this.signalsRefresh.update(n => n + 1))
      .catch(() => {
        if (this.resourceId() === id) {
          this.reactionNote.set('That was not saved. Please try again.');
        }
      });
  }

  // ── The steps of a path ────────────────────────────────────────────────────

  private readonly stepRecords = signal<ReadonlyMap<string, StepRecord>>(new Map());
  private readonly stepsAsked = new Set<string>();

  /** A step's name and whether it opens are on its record, read when its part is opened. */
  readSteps(part: OutlinePart, event: Event): void {
    if (!(event.target as HTMLDetailsElement).open) return;
    const ids = part.lessons
      .flatMap(lesson => lesson.steps.map(step => step.id))
      .filter(id => !this.stepsAsked.has(id));
    for (const id of ids) this.stepsAsked.add(id);
    from(ids)
      .pipe(
        mergeMap(
          id => this.read(id).pipe(map(answer => [id, toStepRecord(answer)] as const)),
          STEPS_AT_ONCE
        ),
        takeUntilDestroyed(this.destroyRef)
      )
      .subscribe(([id, record]) => {
        // A failure may pass: opening the part again asks again.
        if (record.standing === 'not-read') this.stepsAsked.delete(id);
        this.stepRecords.update(known => new Map(known).set(id, record));
      });
  }

  nameOf(step: OutlineStep, lesson: OutlineLesson): string {
    return stepName(step, lesson, this.stepRecords().get(step.id));
  }

  /** Why a step will not open, said before anyone tries it. */
  stepNote(step: OutlineStep): string | null {
    switch (this.stepRecords().get(step.id)?.standing) {
      case 'held':
        return 'Not open to you yet';
      case 'not-here':
        return 'Not found from here';
      case 'not-read':
        return 'Could not be read';
      default:
        return null;
    }
  }

  /** The atom whose witnessed view is open, so leaving it closes the right one. */
  private witnessed: string | null = null;

  constructor() {
    // A legacy viewer fragment (#network, #governance, #trust) can arrive here
    // without passing the client-side redirect: the server answers
    // /resource/{id} with a 302 to /epr/{id}, and the browser carries the old
    // fragment across it. Rename it in place to the leg it opens.
    this.fragment$.pipe(takeUntilDestroyed(this.destroyRef)).subscribe(fragment => {
      const leg = legFromFragment(fragment);
      if (fragment && leg && leg !== fragment) {
        void this.router.navigate([], {
          relativeTo: this.route,
          fragment: leg,
          queryParamsHandling: 'preserve',
          replaceUrl: true,
        });
      }
    });

    effect(() => {
      this.resourceId();
      untracked(() => {
        this.concernNote.set(null);
        this.reactionNote.set(null);
        this.contentMissing.set(false);
        this.verifyState.set(null);
        this.resilienceWantedFor.set(null);
        this.seeAlsoWantedFor.set(null);
        this.ledeOpen.set(false);
        this.ledeClipped.set(false);
        // Another atom took this one's place: nothing to scroll back to.
        if (this.focused()) this.setFocus(false, false);
      });
    });

    effect(() => {
      const a = this.atom();
      if (a) this.affinityService.trackView(a.id);
    });

    // The tab title and the session nav stack are both keyed off the load
    // state: a loaded atom names itself (SEO + this doorway's own history —
    // §12.2, so the arrival chip / gate referrer downstream have a prior
    // stop to name), a page with no record says which state it is in and records
    // nothing (an unreachable id isn't a place to come back to).
    effect(() => {
      const s = this.state();
      if (s.status === 'loaded') {
        this.seoService.updateForContent({
          id: s.atom.id,
          title: s.atom.title,
          summary: s.atom.description,
          contentType: s.atom.contentType,
          createdAt: s.atom.createdAt,
          updatedAt: s.atom.updatedAt,
        });
        this.recordStop(this.address(), s.atom);
      } else {
        const title = ABSENCE_TITLES[s.status];
        if (title) this.seoService.setTitle(title);
      }
    });

    // Network detail is read only when someone asks for it: the holds fold
    // opened by its toggle, or an arrival on #holds.
    effect(() => {
      const req = this.openFold();
      const id = this.atom()?.id;
      if (req?.leg === 'holds' && id) this.resilienceWantedFor.set(id);
      if (req?.leg === 'lives' && id) this.seeAlsoWantedFor.set(id);
    });

    effect(() => {
      this.titlesRetry();
      for (const id of this.titlesWanted()) {
        if (!this.titlesAsked.has(id)) this.askTitle(id);
      }
    });

    // Whether the fold holds the description depends on its words, the width
    // and the font, so it is measured, and only while it is folded.
    afterRenderEffect({
      read: onCleanup => {
        const el = this.lede()?.nativeElement;
        if (!el || this.ledeOpen()) return;
        const measure = (): void => {
          // Focus hides the description; a hidden one says nothing about its length.
          if (el.clientHeight > 0) this.ledeClipped.set(el.scrollHeight > el.clientHeight + 1);
        };
        measure();
        const Observer = this.document.defaultView?.ResizeObserver;
        if (!Observer) return;
        const watcher = new Observer(measure);
        watcher.observe(el);
        onCleanup(() => watcher.disconnect());
      },
    });

    // The witnessed view (dwell + scroll depth, posted on leave): one open
    // view per loaded atom; moving to another atom or leaving closes it.
    effect(() => {
      const id = this.atom()?.id ?? null;
      if (id === this.witnessed) return;
      if (this.witnessed) this.observationEmitter.end(this.witnessed);
      this.witnessed = id;
      if (id) {
        this.observationEmitter.begin(id);
        // A claimed atom renders no focal renderer, so nothing announces the
        // content is in the DOM; measure once after this render instead.
        if (this.lens()) this.probeDepthAfterRender();
      }
    });

    afterNextRender(() => {
      // Window scroll is the reading depth; passive, it never blocks scrolling.
      const win = this.document.defaultView;
      win?.addEventListener('scroll', this.onWindowScroll, { passive: true });
      // With Focus on, the frame itself is the scroller (fixed, overflow:auto)
      // and a scroll event does not bubble, so listen in the capture phase.
      const host = this.elRef.nativeElement;
      host.addEventListener('scroll', this.onContainerScroll, { capture: true, passive: true });
      this.destroyRef.onDestroy(() => {
        win?.removeEventListener('scroll', this.onWindowScroll);
        host.removeEventListener('scroll', this.onContainerScroll, { capture: true });
      });
    });

    this.destroyRef.onDestroy(() => {
      if (this.witnessed) this.observationEmitter.end(this.witnessed);
      this.witnessed = null;
      this.document.body?.classList.remove(FOCUSED_VIEW_BODY_CLASS);
    });
  }

  retry(): void {
    this.retries.next();
  }

  /** The focal slot is made again, and asks again. */
  retryContent(): void {
    this.contentMissing.set(false);
  }

  /** On a narrow page the record's details come after all of its text; this goes to them. */
  toAbout(event: Event): void {
    event.preventDefault();
    const about = this.elRef.nativeElement.querySelector<HTMLElement>(`#${ABOUT_ID}`);
    about?.scrollIntoView({ block: 'start' });
    about?.focus({ preventScroll: true });
  }

  onArrival(event: Event, href: string): void {
    event.preventDefault();
    this.eprNav.navigate(href);
  }

  /** Open a leg's fold in place (the href carries the same #leg for a new tab or a share). */
  openLeg(event: Event, leg: LegAnchor): void {
    event.preventDefault();
    this.legClicks.next(leg);
  }

  onFoldOpened(leg: FoldLeg): void {
    const id = this.atom()?.id;
    if (leg === 'holds' && id) this.resilienceWantedFor.set(id);
    if (leg === 'lives' && id) {
      this.seeAlsoWantedFor.set(id);
      this.titlesRetry.update(n => n + 1);
    }
  }

  onVerify(): void {
    const id = this.atom()?.id;
    if (!id) return;
    this.verifyState.set({ id, state: { state: 'checking' } });
    this.resilienceDetail
      .verifyResilience(id)
      .pipe(take(1), takeUntilDestroyed(this.destroyRef))
      .subscribe({
        next: result => {
          if (this.resourceId() === id)
            this.verifyState.set({ id, state: { state: 'done', result } });
        },
        error: () => {
          if (this.resourceId() === id) this.verifyState.set({ id, state: { state: 'failed' } });
        },
      });
  }

  /**
   * A concern raised through the gate: a challenge is filed; every other kind is a signal.
   * It rejects when the node did not take it, and the dialog keeps the words.
   */
  readonly sendConcern: SendConcern = async (type, text) => {
    const id = this.atom()?.id;
    const humanId = this.humanId();
    if (!id || !humanId) throw new Error('A concern needs a record and a signed-in person');
    this.concernNote.set(null);
    if (type === 'challenge') {
      await this.governance.fileChallenge(challengeInput(id, text, humanId));
    } else {
      await this.governance.recordSignal(concernSignal(type, id, text, humanId));
    }
    if (this.resourceId() !== id) return;
    this.concernNote.set(CONCERN_RECORDED[type]);
    if (type === 'challenge') this.challengesRefresh.update(n => n + 1);
    else this.signalsRefresh.update(n => n + 1);
  };

  onFocalLoaded(): void {
    this.probeDepthAfterRender();
  }

  toggleFocus(): void {
    this.setFocus(!this.focused());
  }

  exitFocus(): void {
    if (this.focused()) this.setFocus(false);
  }

  /**
   * A framed app named a record the reader chose. The app gives a name, never an
   * address; an ordinary tab opens, with no way back to this one.
   */
  openRecord({ id, section }: { id: string; section: string | null }): void {
    const part = section && legFromFragment(section) ? `#${section}` : '';
    const href = eprToUniversalHref({ id, tier: 'head' }) + part;
    this.document.defaultView?.open(href, '_blank', 'noopener');
  }

  markPracticing(): void {
    const a = this.atom();
    if (a) this.affinityService.setAffinity(a.id, 0.5);
  }

  markGotIt(): void {
    const a = this.atom();
    if (a) this.affinityService.setAffinity(a.id, 1);
  }

  /**
   * Only a 404 says a record is not here. A gated head or a busy doorway says
   * nothing of the kind, so the row keeps the name made from its id; a failure
   * that may pass is asked again.
   */
  private askTitle(id: string): void {
    this.titlesAsked.add(id);
    this.eprResolver
      .resolvePreview(id)
      .pipe(take(1), takeUntilDestroyed(this.destroyRef))
      .subscribe(outcome => {
        if (outcome.state === 'error') {
          this.titlesAsked.delete(id);
        } else if (outcome.state === 'missing') {
          this.neighbourTitles.update(known => new Map(known).set(id, null));
        } else if (outcome.state === 'resolved') {
          // A head without a title answers with the id itself.
          const { title } = outcome.preview;
          const words = title && title !== id ? title : humanizeSlug(id);
          this.neighbourTitles.update(known => new Map(known).set(id, words));
        }
      });
  }

  private load(id: string): Observable<LoadState> {
    return this.read(id).pipe(
      map(
        (answer): LoadState =>
          answer.status === 'loaded'
            ? { status: 'loaded', id, atom: toAtom(answer.raw) }
            : { status: answer.status, id }
      ),
      startWith<LoadState>({ status: 'loading', id })
    );
  }

  private read(id: string): Observable<RecordAnswer> {
    return readRecord(
      this.http,
      this.storage.getStorageBaseUrl(),
      id,
      !this.auth.isAuthenticated()
    );
  }

  /**
   * One governance list, or `null` when it could not be read. Read here because
   * GovernanceApiService answers a failure with an empty list, which this page
   * would then state as "none".
   */
  private readGovernanceRows<T>(
    list: 'challenges' | 'discussions',
    params: Record<string, string>
  ): Observable<T[] | null> {
    return this.http.get<T[]>(`/api/v1/governance/${list}`, { params }).pipe(
      map(rows => (Array.isArray(rows) ? rows : null)),
      catchError(() => of(null))
    );
  }

  /** Where the page was when Focus opened; Focus collapses the page behind it. */
  private scrollBeforeFocus = 0;

  /**
   * The button that opens Focus and the one that leaves it are never on the
   * page together, so whichever takes over also takes the keyboard. Leaving
   * puts the reader back where they were.
   */
  private setFocus(on: boolean, returnToPlace = true): void {
    const win = this.document.defaultView;
    if (on) this.scrollBeforeFocus = win?.scrollY ?? 0;
    this.focused.set(on);
    this.document.body?.classList.toggle(FOCUSED_VIEW_BODY_CLASS, on);
    if (on || returnToPlace) {
      afterNextRender(
        () => {
          this.elRef.nativeElement
            .querySelector<HTMLElement>(on ? '.epr-home__focus-exit' : '.epr-home__focus-enter')
            ?.focus({ preventScroll: true });
          if (!on) win?.scrollTo({ top: this.scrollBeforeFocus, behavior: 'instant' });
        },
        { injector: this.injector }
      );
    }
    this.probeDepthAfterRender();
  }

  /** Whether Back or Forward brought us here, within the running app or by a page load. */
  private cameThroughHistory(): boolean {
    if (this.router.navigated) {
      return untracked(this.router.currentNavigation)?.trigger === 'popstate';
    }
    const [load] = this.document.defaultView?.performance?.getEntriesByType?.('navigation') ?? [];
    return (load as PerformanceNavigationTiming | undefined)?.type === 'back_forward';
  }

  /**
   * Add this atom to the session's stops. Going Back to a stop already on the
   * stack drops the later ones instead, so the arrival link keeps naming the
   * stop before it and never the page you just left.
   */
  private recordStop(url: string, atom: EprHomeAtom): void {
    untracked(() => {
      if (this.viaHistory() && this.navStack.entries().some(e => e.url === url)) {
        while (this.navStack.entries().at(-1)?.url !== url) this.navStack.pop();
      }
      this.navStack.record({ url, cid: atom.dhtAnchorHash ?? '', label: atom.title });
    });
  }

  private readonly onWindowScroll = (): void => {
    this.reportWindowDepth();
  };

  private readonly onContainerScroll = (event: Event): void => {
    const target = event.target;
    if (target instanceof HTMLElement && target.classList.contains(FOCUS_SCROLLER_CLASS)) {
      this.reportElementDepth(target);
    }
  };

  /**
   * Measure depth where the person is reading now — the frame when Focus makes
   * it the scroller, else the window — once the view has rendered, so a page
   * shorter than its viewport reports 100 without any scroll (R-A11).
   */
  private probeDepthAfterRender(): void {
    afterNextRender(
      () => {
        const scroller = this.focused()
          ? this.elRef.nativeElement.querySelector<HTMLElement>(`.${FOCUS_SCROLLER_CLASS}`)
          : null;
        if (scroller) {
          this.reportElementDepth(scroller);
        } else {
          this.reportWindowDepth();
        }
      },
      { injector: this.injector }
    );
  }

  private reportWindowDepth(): void {
    const win = this.document.defaultView;
    if (!win) return;
    const root = this.document.documentElement;
    this.observationEmitter.noteScroll(
      scrollDepthPct(win.scrollY || root.scrollTop, win.innerHeight, root.scrollHeight)
    );
  }

  private reportElementDepth(el: HTMLElement): void {
    this.observationEmitter.noteScroll(
      scrollDepthPct(el.scrollTop, el.clientHeight, el.scrollHeight)
    );
  }
}
