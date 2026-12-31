import type { ElohimGateFeedbackTrigger } from 'elohim-core';
import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Component, EventEmitter, Input, Output, signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, ParamMap, convertToParamMap, provideRouter } from '@angular/router';

import { BehaviorSubject, Observable, Subject, of, throwError } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ResilienceSnapshotView } from '@app/generated/resilience-snapshot-view';
import { ObservationEmitterService } from '@elohim/rea-runtime';
import { GovernanceApiService } from '@elohim/service';
import { DistributionService, ResilienceService } from '@elohim/service/public-api';

import { EprHomeComponent } from './epr-home.component';
import { EprFocalComponent } from '../epr-focal/epr-focal.component';
import { AuthService } from '../../../imagodei/services/auth.service';
import { SeoService } from '../../../services/seo.service';
import { AffinityTrackingService } from '../../services/affinity-tracking.service';
import { EprResolverService } from '../../services/epr-resolver.service';
import { ResilienceDetailService } from '../../services/resilience-detail.service';
import { SessionNavStackService } from '../../services/session-nav-stack.service';
import { StorageApiService } from '../../services/storage-api.service';
import { StorageClientService } from '../../services/storage-client.service';

import {
  anchorState,
  anchorWords,
  attentionLine,
  completionWords,
  daysRemainingWords,
  discussionTitle,
  focalShape,
  healthWords,
  heldChip,
  holdingWords,
  labelWords,
  legFromFragment,
  otherDoorways,
  plainTags,
  reachSubtitle,
  shortAnchor,
  toAtom,
  verifyLine,
} from './epr-home.model';

describe('epr-home.model', () => {
  it('shapes the focal slot by contentFormat', () => {
    expect(focalShape('html5-app')).toBe('immersive');
    expect(focalShape('markdown')).toBe('reading');
    expect(focalShape('')).toBe('reading');
  });

  it('says the anchor state in words', () => {
    expect(anchorWords('notarized', 'unverified')).toBe('anchor not yet verified here');
    expect(anchorWords('notarized', 'live')).toBe('anchor verified here');
    expect(anchorWords('notarized', 'dead')).toBe('anchor not found from here');
    // The chip already says "Not yet notarized"; nothing to add, unless a check failed.
    expect(anchorWords(null, 'unverified')).toBe('');
    expect(anchorWords('declared', 'dead')).toBe('anchor not found from here');
  });

  it("reads the wire's three anchor states, and anything else as not verified", () => {
    expect(anchorState('live')).toBe('live');
    expect(anchorState('dead')).toBe('dead');
    for (const other of ['unverified', 'verified', '', null, undefined]) {
      expect(anchorState(other)).toBe('unverified');
    }
  });

  it('keeps the tags that say something the page has not said', () => {
    const atom = toAtom({
      id: 'component-gallery',
      contentFormat: 'html5-app',
      reach: 'commons',
      tags: ['components', 'component-gallery', 'html5-app', 'commons', 'try-it'],
    });
    expect(plainTags(atom)).toEqual(['components', 'try-it']);
  });

  it('names another doorway only from what the app is configured with, never this one', () => {
    const alpha = {
      doorwayUrl: 'https://doorway.example',
      doorwayFallbacks: ['https://second.example'],
    };
    expect(otherDoorways(alpha, 'https://doorway.example')).toEqual(['https://second.example']);
    expect(otherDoorways(alpha, 'https://app.example')).toEqual(['https://second.example']);
    expect(otherDoorways(alpha, 'https://second.example')).toEqual(['https://doorway.example']);
    expect(otherDoorways({ doorwayUrl: '' }, 'http://localhost:4200')).toEqual([]);
    expect(otherDoorways(undefined, null)).toEqual([]);
  });

  it('projects the raw wire shape without reshaping identity', () => {
    const atom = toAtom({
      id: 'evolution-of-trust',
      title: 'The Evolution of Trust',
      contentType: 'collective',
      contentFormat: 'html5-app',
      reach: 'commons',
      trust: 'notarized',
      dhtAnchorHash: 'uhCkk_D-fLh9hgcSAk4ZE6375dJuKrzf4Y9CDEOoX4e9fKujiEm8f',
      dhtAnchorState: 'unverified',
      tags: ['game-theory', 'trust', ''],
      metadata: {
        author: 'Nicky Case',
        license: 'CC0 Public Domain',
        relatedNodeIds: ['a', 'b'],
        version: 3,
      },
    });
    expect(atom.shape).toBe('immersive');
    expect(atom.author).toBe('Nicky Case');
    expect(atom.relatedIds).toEqual(['a', 'b']);
    expect(atom.tags).toEqual(['game-theory', 'trust']);
    expect(atom.version).toBe('3');
    expect(reachSubtitle(atom.reach)).toBe('anyone can reach this');
    expect(shortAnchor(atom.dhtAnchorHash!)).toBe('uhCkk_D-fLh9…KujiEm8f');
  });

  it('renders the felt status as one verdict in household words', () => {
    const words = holdingWords({
      contentId: 'x',
      feltStatus: {
        headline: 'Held by only 1 household — invite another to help hold these',
        reassurance: 'needs-help',
        heldBy: [
          {
            id: 'household-dowell',
            kind: 'household',
            label: 'Dowell Household',
            intraHubPeers: 2,
          },
        ],
        floor: { tier: 'standard', tierDeclared: false, wantsHouseholds: 3, hasHouseholds: 1 },
        suggestedAction: 'Invite a household to help hold these',
      },
    } as never);
    expect(words.has).toBe(1);
    expect(words.warm).toBe(true);
    expect(words.state).toBe('known');
    expect(words.households).toEqual(['Dowell Household · 2 peers']);
    expect(heldChip(words)).toBe('Held by 1 of 3 households');
  });

  it('keeps "still asking", "could not read" and "nobody seen yet" apart', () => {
    const notYetAsked = holdingWords(undefined);
    expect(notYetAsked.state).toBe('unknown');
    expect(notYetAsked.headline).toBe('Checking who holds this…');
    expect(notYetAsked.has).toBe(0);
    expect(notYetAsked.action).toBe('');
    expect(heldChip(notYetAsked)).toBe('Checking who holds this…');

    const unreadable = holdingWords(null);
    expect(unreadable).toMatchObject({ state: 'unknown', warm: false, action: '' });
    expect(heldChip(unreadable)).toBe("Couldn't read who holds this from here.");

    const counted = { contentId: 'x', distributionState: 'measured' } as ResilienceSnapshotView;
    const askedNothingFound = holdingWords(counted);
    expect(askedNothingFound.state).toBe('known');
    expect(askedNothingFound.headline).toBe("We can't confirm this is backed up anywhere yet.");
    expect(heldChip(askedNothingFound)).toBe('Not yet held by any household');

    const neverCounted = holdingWords({ ...counted, distributionState: 'unmeasured' });
    expect(heldChip(neverCounted)).toBe('Who holds this is not confirmed yet');
  });

  it("opens the leg a fragment names, mapping the retired viewer's tabs", () => {
    expect(legFromFragment('network')).toBe('holds');
    expect(legFromFragment('governance')).toBe('governed');
    expect(legFromFragment('trust')).toBe('from');
    expect(legFromFragment('content')).toBeNull();
    for (const leg of ['holds', 'lives', 'governed', 'from', 'here']) {
      expect(legFromFragment(leg)).toBe(leg);
    }
    expect(legFromFragment('step/2')).toBeNull();
    expect(legFromFragment(null)).toBeNull();
    expect(legFromFragment('toString')).toBeNull();
  });

  it("says the storage peer's health in words first", () => {
    const view = (status: string, canSurviveFailures: number) =>
      ({ health: { status, canSurviveFailures, score: 1 } }) as never;
    expect(healthWords(view('healthy', 2))).toEqual({
      line: 'Healthy · can lose 2 peers and still be whole',
      warm: false,
    });
    expect(healthWords(view('at_risk', 0))).toEqual({
      line: 'At risk · losing one more peer could leave it incomplete',
      warm: true,
    });
    expect(healthWords(view('degraded', 1)).line).toBe(
      'Thinning · can lose 1 peer and still be whole'
    );
  });

  it('says the whole-check result in one line, carrying the error when there is one', () => {
    const base = {
      contentId: 'x',
      encoding: 'rs',
      shardsAvailable: 1,
      originalHash: '',
      reconstructedHash: '',
      hashMatch: true,
    };
    expect(
      verifyLine({
        ...base,
        verified: true,
        shardsNeeded: 1,
        shardsLocated: 1,
        shardsMissing: 0,
        reconstructionTimeMs: 12,
        error: null,
      } as never)
    ).toBe('Whole · 1 of 1 piece found · 12 ms');
    expect(
      verifyLine({
        ...base,
        verified: false,
        shardsNeeded: 4,
        shardsLocated: 2,
        shardsMissing: 2,
        reconstructionTimeMs: 0,
        error: 'peer unreachable',
      } as never)
    ).toBe('Not whole · 2 pieces missing · peer unreachable');
  });

  it('says who has been counted here in words, never a percentage', () => {
    expect(attentionLine(null)).toBe('No one has been counted here yet.');
    expect(attentionLine({ views: 0 } as never)).toBe('No one has been counted here yet.');
    const line = attentionLine({
      contentId: 'x',
      views: 9,
      uniqueViewers: 6,
      completions: 2,
      completionRate: 0.34,
      computedAt: '',
    } as never);
    expect(line).toBe(
      'Viewed 9 times by 6 people · 2 completions · about 1 in 3 who viewed it finished'
    );
    expect(line).not.toMatch(/%/);
    expect(completionWords(0)).toBeNull();
    expect(completionWords(0.97)).toBe('nearly everyone who viewed it finished');
  });

  it('reads governance labels and challenge deadlines in words', () => {
    expect(labelWords([{ labelType: 'needs_review', severity: 'low' }, 'disputed-source'])).toEqual(
      ['needs review', 'disputed source']
    );
    expect(labelWords(null)).toEqual([]);
    const now = new Date('2026-08-05T00:00:00').getTime();
    expect(
      daysRemainingWords(
        { responseDeadline: '2026-08-08 00:00:00', slaDeadline: null } as never,
        now
      )
    ).toBe('3 days left to respond');
    expect(daysRemainingWords({ responseDeadline: '2026-08-01 00:00:00' } as never, now)).toBe(
      'past its response time'
    );
    expect(
      daysRemainingWords({ responseDeadline: '', slaDeadline: null } as never, now)
    ).toBeNull();
  });

  it('titles a conversation by its title, else its first line', () => {
    expect(discussionTitle({ title: 'On trust', body: 'x' })).toBe('On trust');
    expect(discussionTitle({ title: null, body: '\nIs the payoff right?\nmore' })).toBe(
      'Is the payoff right?'
    );
  });
});

@Component({
  selector: 'app-epr-focal',
  standalone: true,
  template: '<div class="focal-stub"></div>',
})
class EprFocalStub {
  @Input() anonymousPublicRead = false;
  @Input() slug = '';
  @Output() nodeLoaded = new EventEmitter<unknown>();
  @Output() notFound = new EventEmitter<string>();
  @Output() failed = new EventEmitter<string>();
  @Output() leaveFocus = new EventEmitter<void>();
  @Output() openRecord = new EventEmitter<{ id: string; section: string | null }>();
}

const rawSimulation = {
  id: 'evolution-of-trust',
  title: 'The Evolution of Trust',
  description: 'An interactive guide to the game theory of trust.',
  contentType: 'collective',
  contentFormat: 'html5-app',
  reach: 'commons',
  trust: 'notarized',
  dhtAnchorHash: 'uhCkk_D-fLh9hgcSAk4ZE6375dJuKrzf4Y9CDEOoX4e9fKujiEm8f',
  dhtAnchorState: 'unverified',
  blobCid: 'bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y',
  createdAt: '2026-05-27 20:46:37',
  updatedAt: '2026-08-05 18:40:53',
  tags: ['game-theory', 'trust'],
  metadata: {
    author: 'Nicky Case',
    license: 'CC0 Public Domain',
    estimatedTime: '30 minutes',
    version: '2',
  },
};

const resilienceView = {
  contentId: 'evolution-of-trust',
  encoding: { strategy: 'reed-solomon', dataShards: 2, parityShards: 1 },
  distribution: {
    totalShards: 3,
    shardsWithLocations: 2,
    distinctPeers: 3,
    shards: [
      { hash: 's1', shardType: 'data', peerIds: ['p1', 'p2'], status: 'ok' },
      { hash: 's2', shardType: 'data', peerIds: ['p3'], status: 'ok' },
      { hash: 's3', shardType: 'parity', peerIds: [], status: 'missing' },
    ],
  },
  stewardship: { stewardCount: 1, allocations: [] },
  commitments: { activePeers: 1, totalCommittedBytes: 0, totalUsedBytes: 0 },
  health: { score: 0.67, canSurviveFailures: 1, status: 'degraded' },
};

function q(fixture: ComponentFixture<EprHomeComponent>, id: string): HTMLElement | null {
  return fixture.nativeElement.querySelector(`[data-testid="${id}"]`);
}

describe('EprHomeComponent', () => {
  let fixture: ComponentFixture<EprHomeComponent>;
  let storage: {
    getContentEngagement: ReturnType<typeof vi.fn>;
    getStorageBaseUrl: ReturnType<typeof vi.fn>;
    getBlobUrl: ReturnType<typeof vi.fn>;
  };
  let storageApi: {
    getContentStewardship: ReturnType<typeof vi.fn>;
    getPresenceForContent: ReturnType<typeof vi.fn>;
    getRelatedContent: ReturnType<typeof vi.fn>;
  };
  let governance: Record<string, ReturnType<typeof vi.fn>>;
  let resilienceDetail: {
    getResilience: ReturnType<typeof vi.fn>;
    verifyResilience: ReturnType<typeof vi.fn>;
  };
  let observations: {
    begin: ReturnType<typeof vi.fn>;
    end: ReturnType<typeof vi.fn>;
    noteScroll: ReturnType<typeof vi.fn>;
  };
  let navStack: {
    previous: ReturnType<typeof vi.fn>;
    record: ReturnType<typeof vi.fn>;
    entries: ReturnType<typeof vi.fn>;
    pop: ReturnType<typeof vi.fn>;
  };
  let resolver: {
    resolveEprHead: ReturnType<typeof vi.fn>;
    resolvePreview: ReturnType<typeof vi.fn>;
  };
  let distribution: { getDetails: ReturnType<typeof vi.fn> };
  let http: { get: ReturnType<typeof vi.fn> };
  let graph: Observable<unknown>;
  /** What the doorway answers for a record, by id. */
  let record: ReturnType<typeof vi.fn>;
  let challengeRows: Observable<unknown>;
  let discussionRows: Observable<unknown>;
  let attestationRows: Observable<unknown>;
  let aggregate: Observable<unknown>;
  let auth: {
    isAuthenticated: ReturnType<typeof signal<boolean>>;
    humanId: ReturnType<typeof signal<string | null>>;
  };
  let affinity: {
    getAffinity: ReturnType<typeof vi.fn>;
    setAffinity: ReturnType<typeof vi.fn>;
    trackView: ReturnType<typeof vi.fn>;
    affinity$: ReturnType<typeof of>;
  };
  let seo: { updateForContent: ReturnType<typeof vi.fn>; setTitle: ReturnType<typeof vi.fn> };

  async function configure(
    paramMap: Observable<ParamMap>,
    opts: { fragment?: Observable<string | null>; snapshot?: Observable<unknown> } = {}
  ): Promise<void> {
    await TestBed.configureTestingModule({
      imports: [EprHomeComponent],
      providers: [
        provideRouter([]),
        { provide: HttpClient, useValue: http },
        { provide: StorageClientService, useValue: storage },
        {
          provide: ActivatedRoute,
          useValue: { paramMap, fragment: opts.fragment ?? of(null) },
        },
        {
          provide: ResilienceService,
          useValue: { getSnapshot: vi.fn().mockReturnValue(opts.snapshot ?? of(null)) },
        },
        { provide: DistributionService, useValue: distribution },
        { provide: StorageApiService, useValue: storageApi },
        { provide: EprResolverService, useValue: resolver },
        { provide: GovernanceApiService, useValue: governance },
        { provide: ResilienceDetailService, useValue: resilienceDetail },
        { provide: ObservationEmitterService, useValue: observations },
        { provide: SessionNavStackService, useValue: navStack },
        { provide: AuthService, useValue: auth },
        { provide: AffinityTrackingService, useValue: affinity },
        { provide: SeoService, useValue: seo },
      ],
    })
      .overrideComponent(EprHomeComponent, {
        remove: { imports: [EprFocalComponent] },
        add: { imports: [EprFocalStub] },
      })
      .compileComponents();
    fixture = TestBed.createComponent(EprHomeComponent);
    await settle();
  }

  afterEach(() => vi.restoreAllMocks());

  function challengeReads(): unknown[] {
    return http.get.mock.calls
      .filter(([url]) => url === '/api/v1/governance/challenges')
      .map(([, options]) => options);
  }

  /** jsdom lays nothing out, so a test says how tall the words and their box are. */
  function layOut(words: number, box: number): void {
    vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(words);
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(box);
  }

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  async function mount(
    resourceId: string,
    opts: { fragment?: Observable<string | null>; snapshot?: Observable<unknown> } = {}
  ): Promise<void> {
    await configure(of(convertToParamMap({ resourceId })), opts);
  }

  beforeEach(() => {
    storage = {
      getStorageBaseUrl: vi.fn().mockReturnValue('https://doorway.test'),
      getContentEngagement: vi
        .fn()
        .mockReturnValue(
          of({ contentId: 'x', views: 9, uniqueViewers: 6, completions: 2, completionRate: 0.34 })
        ),
      getBlobUrl: vi.fn((hash: string) => `https://doorway.test/blob/${hash}`),
    };
    storageApi = {
      getContentStewardship: vi.fn().mockReturnValue(of({ allocations: [] })),
      getPresenceForContent: vi.fn().mockReturnValue(of([])),
      getRelatedContent: vi.fn().mockReturnValue(of([])),
    };
    governance = {
      getGovernanceState: vi.fn().mockResolvedValue(null),
      recordSignal: vi.fn().mockResolvedValue({}),
      fileChallenge: vi.fn().mockResolvedValue({}),
    };
    resilienceDetail = {
      getResilience: vi.fn().mockReturnValue(of(resilienceView)),
      verifyResilience: vi.fn().mockReturnValue(
        of({
          contentId: 'evolution-of-trust',
          verified: true,
          encoding: 'reed-solomon',
          shardsAvailable: 2,
          shardsNeeded: 2,
          shardsLocated: 2,
          shardsMissing: 0,
          reconstructionTimeMs: 12,
          originalHash: '',
          reconstructedHash: '',
          hashMatch: true,
          error: null,
        })
      ),
    };
    observations = { begin: vi.fn(), end: vi.fn(), noteScroll: vi.fn() };
    navStack = {
      previous: vi.fn().mockReturnValue(null),
      record: vi.fn(),
      entries: vi.fn().mockReturnValue([]),
      pop: vi.fn(),
    };
    resolver = {
      resolveEprHead: vi.fn().mockReturnValue(of(null)),
      resolvePreview: vi.fn().mockReturnValue(of({ state: 'missing' })),
    };
    distribution = {
      getDetails: vi.fn().mockResolvedValue({
        summary: {
          replicaCount: 5,
          replicaTarget: 7,
          replicaHealth: 'at_risk',
          lastVerifiedSeconds: 60,
        },
      }),
    };
    record = vi.fn().mockReturnValue(of(rawSimulation));
    graph = of({ related: [] });
    challengeRows = of([]);
    discussionRows = of([]);
    attestationRows = of([]);
    aggregate = of({
      entityType: 'content',
      entityId: 'evolution-of-trust',
      totalSignals: 3,
      byType: { reaction: 3 },
      byValue: { moved: 2, hopeful: 1 },
      uniqueParticipants: 2,
      consensusStrength: 0.8,
    });
    http = {
      get: vi.fn((url: string) => {
        if (url.endsWith('/governance/challenges')) return challengeRows;
        if (url.endsWith('/governance/discussions')) return discussionRows;
        if (url.endsWith('/attestations/unified')) return attestationRows;
        if (url.endsWith('/signals/aggregate')) return aggregate;
        const asked = /\/db\/content\/([^/?]+)$/.exec(url);
        return asked ? record(decodeURIComponent(asked[1])) : graph;
      }),
    };
    auth = { isAuthenticated: signal(false), humanId: signal<string | null>(null) };
    affinity = {
      getAffinity: vi.fn().mockReturnValue(0.2),
      setAffinity: vi.fn(),
      trackView: vi.fn(),
      affinity$: of({}),
    };
    seo = { updateForContent: vi.fn(), setTitle: vi.fn() };
  });

  it('renders the frame with identity and chips for a reachable atom', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home')).not.toBeNull();
    expect(q(fixture, 'epr-home-title')?.textContent).toContain('The Evolution of Trust');
    expect(q(fixture, 'epr-home-chip-reach')?.textContent).toContain('Commons');
    expect(q(fixture, 'epr-home-chip-notarized')?.textContent).toContain(
      'anchor not yet verified here'
    );
    expect(fixture.nativeElement.textContent).not.toContain('Back to Lamad');
  });

  it('builds the download link even when resolving the blob URL writes a signal (NG0600)', async () => {
    // The connection strategy logs while resolving the base URL, and the logger
    // keeps recent lines in a signal: that write must not land inside a computed.
    const recentLogs = signal<string[]>([]);
    storage.getBlobUrl.mockImplementation((hash: string) => {
      recentLogs.update(lines => [...lines, `resolve ${hash}`]);
      return `https://doorway.test/blob/${hash}`;
    });
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-download')?.getAttribute('href')).toBe(
      'https://doorway.test/blob/bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y'
    );
    expect(recentLogs()).toEqual([
      'resolve bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y',
    ]);
  });

  it('shows the tags as plain words below the content, and the version in the eyebrow', async () => {
    record.mockReturnValue(
      of({ ...rawSimulation, tags: ['evolution-of-trust', 'html5-app', 'game-theory', 'trust'] })
    );
    await mount('evolution-of-trust');
    expect(
      q(fixture, 'epr-home-focal')!.compareDocumentPosition(q(fixture, 'epr-home-tags')!) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
    const tags = fixture.nativeElement.querySelectorAll('[data-testid="epr-home-tag"]');
    expect(Array.from(tags as NodeListOf<Element>).map(t => t.textContent?.trim())).toEqual([
      'game-theory',
      'trust',
    ]);
    expect(fixture.nativeElement.querySelector('.epr-home__eyebrow')?.textContent).toContain('v2');
  });

  it('hands the slug to the focal slot in the immersive shape', async () => {
    await mount('evolution-of-trust');
    const focal = q(fixture, 'epr-home-focal');
    expect(focal?.classList.contains('epr-home__focal--immersive')).toBe(true);
    expect(focal?.querySelector('.focal-stub')).not.toBeNull();
  });

  it('uses the reading shape for markdown', async () => {
    record.mockReturnValue(of({ ...rawSimulation, contentFormat: 'markdown' }));
    await mount('succession');
    expect(q(fixture, 'epr-home-focal')?.classList.contains('epr-home__focal--reading')).toBe(true);
  });

  it('renders the out-of-reach gate for a null atom, with no chrome', async () => {
    record.mockReturnValue(of(null));
    await mount('concept-bidirectional-trust');
    expect(q(fixture, 'epr-home-gate')?.textContent).toContain("We can't reach this one from here");
    expect(q(fixture, 'epr-home-gate')?.textContent).toContain('concept-bidirectional-trust');
    expect(q(fixture, 'epr-home-your-mark')).toBeNull();
    expect(q(fixture, 'epr-home-focal')).toBeNull();
    expect(q(fixture, 'epr-home-edit')).toBeNull();
    expect(observations.begin).not.toHaveBeenCalled();
  });

  it('renders the error state when the load fails', async () => {
    record.mockReturnValue(throwError(() => new Error('boom')));
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-error')).not.toBeNull();
    expect(seo.setTitle).toHaveBeenCalledWith("Couldn't load this");

    record.mockReturnValue(of(rawSimulation));
    q(fixture, 'epr-home-error')!
      .querySelector('elohim-state-panel')!
      .dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(q(fixture, 'epr-home-title')?.textContent).toContain('The Evolution of Trust');
  });

  it('says a held record is not open yet, and offers signing in, never trying again', async () => {
    record.mockReturnValue(throwError(() => new HttpErrorResponse({ status: 403 })));
    await mount('elohim-lamad');
    const held = q(fixture, 'epr-home-held')!;
    expect(held.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-permitted');
    expect(held.textContent).toContain('This is not open to you yet');
    expect(q(fixture, 'epr-home-held-sign-in')?.getAttribute('href')).toBe(
      '/identity/login?returnUrl=%2Fepr%2Felohim-lamad'
    );
    auth.isAuthenticated.set(true);
    await settle();
    expect(q(fixture, 'epr-home-held-sign-in')).toBeNull();
  });

  it('says when only the content could not be loaded, and tries again', async () => {
    await mount('evolution-of-trust');
    fixture.debugElement
      .query(el => el.componentInstance instanceof EprFocalStub)
      .componentInstance.failed.emit('evolution-of-trust');
    await settle();
    const problem = q(fixture, 'epr-home-focal-problem')!;
    expect(problem.getAttribute('state')).toBe('could-not-load');
    expect(fixture.nativeElement.querySelector('.focal-stub')).toBeNull();
    problem.dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(fixture.nativeElement.querySelector('.focal-stub')).not.toBeNull();
  });

  it('asks for nothing when the address names nothing', async () => {
    await mount('');
    expect(record).not.toHaveBeenCalled();
    expect(q(fixture, 'epr-home-gate')?.textContent).toContain('There is no address here to open');
  });

  it('lists what a path is made of, each step a link to its record', async () => {
    const step = (ref: string, title: string) => ({ ref, role: 'step', title });
    record.mockReturnValue(
      of({
        ...rawSimulation,
        contentType: 'path',
        contentFormat: 'epr-composite',
        description: 'Read [the manifesto](./manifesto.md) first.',
        contentBody: JSON.stringify({
          sections: [
            {
              title: 'The Vision',
              sections: [
                {
                  title: 'Foundations',
                  items: [step('manifesto', 'Manifesto'), step('elohim-lamad', 'Elohim Lamad')],
                },
                { title: 'Economics', items: [step('shefa', 'Shefa')] },
              ],
            },
          ],
        }),
      })
    );
    await mount('elohim-protocol');
    const outline = q(fixture, 'epr-home-focal-claimed')!;
    expect(outline.textContent).toContain('The Vision');
    const steps = [...outline.querySelectorAll('li a')];
    expect(steps.map(a => a.getAttribute('href'))).toEqual([
      '/epr/manifesto',
      '/epr/elohim-lamad',
      '/epr/shefa',
    ]);

    record.mockImplementation((id: string) => {
      if (id === 'manifesto') return of({ id, title: 'A Manifesto for Care' });
      return throwError(() => new HttpErrorResponse({ status: 403 }));
    });
    const part = outline.querySelector('details')!;
    part.open = true;
    part.dispatchEvent(new Event('toggle'));
    await settle();
    expect([...outline.querySelectorAll('li')].map(li => li.textContent!.trim())).toEqual([
      'A Manifesto for Care',
      expect.stringMatching(/^Step 2\s+Not open to you yet$/),
      expect.stringMatching(/^Economics\s+Not open to you yet$/),
    ]);
    expect(fixture.nativeElement.querySelector('.epr-home__lede').textContent.trim()).toBe(
      'Read the manifesto first.'
    );
  });

  it('says once that a page is not notarized, and adds a failed anchor check', async () => {
    record.mockReturnValue(of({ ...rawSimulation, trust: 'declared' }));
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-chip-notarized')?.textContent?.trim()).toBe('Not yet notarized');
  });

  it('folds a long description, and opens it in place', async () => {
    layOut(91, 61);
    await mount('evolution-of-trust');
    const more = q(fixture, 'epr-home-more')!;
    expect(more.textContent).toContain('More');
    expect(more.getAttribute('aria-expanded')).toBe('false');
    more.click();
    await settle();
    expect(more.textContent).toContain('Less');
    expect(more.getAttribute('aria-expanded')).toBe('true');
    expect(fixture.nativeElement.querySelector('.epr-home__lede--folded')).toBeNull();
  });

  it('offers More only when something is hidden, above a reading too', async () => {
    layOut(61, 61);
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-more')).toBeNull();
    TestBed.resetTestingModule();
    layOut(300, 91);
    record.mockReturnValue(
      of({ ...rawSimulation, contentFormat: 'markdown', description: 'word '.repeat(60) })
    );
    await mount('succession');
    expect(q(fixture, 'epr-home-more')).not.toBeNull();
  });

  it('carries the universal address line, and one way each to the detail and the raw node', async () => {
    await mount('evolution-of-trust');
    const address = q(fixture, 'epr-home-address')!;
    expect(address.textContent).toContain('/epr/evolution-of-trust');
    expect(address.querySelector('a')).toBeNull();
    expect(q(fixture, 'epr-home-network-detail')?.textContent?.trim()).toBe('Network detail');
    expect(
      fixture.nativeElement.querySelectorAll('a[href="/epr/evolution-of-trust/raw"]').length
    ).toBe(1);
    expect(fixture.nativeElement.innerHTML).not.toContain('/resource/');
  });

  it('opens the holds fold from Network detail and only then reads the network detail', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-fold-holds')).toBeNull();
    expect(resilienceDetail.getResilience).not.toHaveBeenCalled();

    q(fixture, 'epr-home-network-detail')!.click();
    await settle();

    expect(q(fixture, 'epr-home-fold-holds')).not.toBeNull();
    expect(resilienceDetail.getResilience).toHaveBeenCalledWith('evolution-of-trust');
    expect(q(fixture, 'epr-home-health')?.textContent).toContain(
      'Thinning · can lose 1 peer and still be whole'
    );
    expect(q(fixture, 'epr-home-fold-holds')?.textContent).toContain('5 of 7 wanted · at risk');
  });

  it('leaves out a blank copy count when other readings name who holds it', async () => {
    const blank = { replicaTarget: 7, replicaHealth: 'critical' };
    distribution.getDetails.mockResolvedValue({
      summary: { ...blank, replicaCount: 0, lastVerifiedSeconds: 0 },
    });
    await mount('evolution-of-trust', { fragment: of('holds') });
    expect(q(fixture, 'epr-home-health')).not.toBeNull();
    expect(q(fixture, 'epr-home-fold-holds')?.textContent).not.toContain('Copies');
  });

  it('keeps a copy count of none that has been checked', async () => {
    distribution.getDetails.mockResolvedValue({
      summary: {
        replicaCount: 0,
        replicaTarget: 7,
        replicaHealth: 'critical',
        lastVerifiedSeconds: 60,
      },
    });
    await mount('evolution-of-trust', { fragment: of('holds') });
    expect(q(fixture, 'epr-home-fold-holds')?.textContent).toContain('0 of 7 wanted');
  });

  it('arriving with the legacy #network fragment opens the holds fold', async () => {
    await mount('evolution-of-trust', { fragment: of('network') });
    expect(q(fixture, 'epr-home-fold-holds')).not.toBeNull();
    expect(q(fixture, 'epr-home-fold-toggle-holds')?.getAttribute('aria-expanded')).toBe('true');
    expect(resilienceDetail.getResilience).toHaveBeenCalledTimes(1);
    expect(q(fixture, 'epr-home-pieces')?.querySelectorAll('li').length).toBe(3);
  });

  it('arriving with #governance opens the governed fold', async () => {
    await mount('evolution-of-trust', { fragment: of('governance') });
    expect(q(fixture, 'epr-home-fold-governed')).not.toBeNull();
    expect(q(fixture, 'epr-home-fold-holds')).toBeNull();
  });

  it("checks it's still whole and says the result in one line", async () => {
    await mount('evolution-of-trust', { fragment: of('holds') });
    q(fixture, 'epr-home-verify')!.click();
    await settle();
    expect(resilienceDetail.verifyResilience).toHaveBeenCalledWith('evolution-of-trust');
    expect(q(fixture, 'epr-home-verify-result')?.textContent).toContain(
      'Whole · 2 of 2 pieces found · 12 ms'
    );
  });

  it("says the check couldn't run when the peer refuses it", async () => {
    resilienceDetail.verifyResilience.mockReturnValue(throwError(() => new Error('503')));
    await mount('evolution-of-trust', { fragment: of('holds') });
    q(fixture, 'epr-home-verify')!.click();
    await settle();
    expect(q(fixture, 'epr-home-verify-result')?.textContent).toContain(
      "Couldn't run the check from here."
    );
  });

  it("names who has been counted here in the Who's here leg", async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-leg-here')).not.toBeNull();
    expect(q(fixture, 'epr-home-attention')?.textContent).toContain(
      'Viewed 9 times by 6 people · 2 completions'
    );
  });

  it('shows the held-by chip from the snapshot and renders every leg', async () => {
    await mount('evolution-of-trust', {
      snapshot: of({ contentId: 'evolution-of-trust', distributionState: 'measured' }),
    });
    expect(q(fixture, 'epr-home-chip-held')?.textContent).toContain(
      'Not yet held by any household'
    );
    for (const leg of ['holds', 'here', 'lives', 'governed', 'from']) {
      expect(q(fixture, `epr-home-leg-${leg}`)).not.toBeNull();
    }
  });

  it('shows the checking line before the resilience snapshot resolves, then the held chip after', async () => {
    const snapshot$ = new Subject<unknown>();
    await mount('evolution-of-trust', { snapshot: snapshot$ });

    expect(q(fixture, 'epr-home-chip-held')?.textContent).toContain('Checking who holds this…');

    snapshot$.next({
      contentId: 'evolution-of-trust',
      feltStatus: {
        headline: 'Held by only 1 household — invite another to help hold these',
        reassurance: 'needs-help',
        heldBy: [{ id: 'household-dowell', kind: 'household', label: 'Dowell Household' }],
        floor: { tier: 'standard', tierDeclared: false, wantsHouseholds: 3, hasHouseholds: 1 },
        suggestedAction: 'Invite a household to help hold these',
      },
    });
    await settle();

    expect(q(fixture, 'epr-home-chip-held')?.textContent).toContain('Held by 1 of 3 households');
  });

  it('resets to loading between two atoms on the same component instance', async () => {
    const paramMap$ = new BehaviorSubject(convertToParamMap({ resourceId: 'evolution-of-trust' }));
    const second$ = new Subject<unknown>();
    record = vi.fn().mockReturnValueOnce(of(rawSimulation)).mockReturnValueOnce(second$);

    await configure(paramMap$);

    expect(q(fixture, 'epr-home-title')?.textContent).toContain('The Evolution of Trust');

    paramMap$.next(convertToParamMap({ resourceId: 'succession' }));
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-loading')).not.toBeNull();

    second$.next({ ...rawSimulation, id: 'succession', title: 'Succession' });
    second$.complete();
    await settle();
    expect(q(fixture, 'epr-home-title')?.textContent).toContain('Succession');
  });

  it('opens one witnessed view per atom and closes the previous one on leaving it', async () => {
    const paramMap$ = new BehaviorSubject(convertToParamMap({ resourceId: 'evolution-of-trust' }));
    record = vi
      .fn()
      .mockReturnValueOnce(of(rawSimulation))
      .mockReturnValueOnce(of({ ...rawSimulation, id: 'succession', title: 'Succession' }));
    await configure(paramMap$);
    expect(observations.begin).toHaveBeenCalledWith('evolution-of-trust');

    paramMap$.next(convertToParamMap({ resourceId: 'succession' }));
    await settle();
    expect(observations.end).toHaveBeenCalledWith('evolution-of-trust');
    expect(observations.begin).toHaveBeenCalledWith('succession');

    fixture.destroy();
    expect(observations.end).toHaveBeenCalledWith('succession');
  });

  it.each(['challenge', 'feedback'] as const)(
    'ignores a late %s after navigation and clears focus and notes',
    async type => {
      auth.isAuthenticated.set(true);
      auth.humanId.set('human-jessica');
      let resolve!: (value: unknown) => void;
      const pending = new Promise(done => {
        resolve = done;
      });
      governance[type === 'challenge' ? 'fileChallenge' : 'recordSignal'].mockReturnValue(pending);
      const params = new BehaviorSubject(convertToParamMap({ resourceId: 'evolution-of-trust' }));
      record.mockImplementation((id: string) => of({ ...rawSimulation, id }));
      await configure(params);
      void fixture.componentInstance.sendConcern(type, 'Please check');
      fixture.componentInstance.concernNote.set('Earlier note');
      fixture.componentInstance.toggleFocus();
      await settle();
      const exit = q(fixture, 'epr-home-focus-exit')!;
      expect(exit.textContent).toContain('Leave focus');
      expect(fixture.nativeElement.querySelector('button')).toBe(exit);
      params.next(convertToParamMap({ resourceId: 'next-atom' }));
      await settle();
      expect(fixture.componentInstance.concernNote()).toBeNull();
      expect(fixture.componentInstance.focused()).toBe(false);
      expect(document.body.classList.contains('focused-view-mode')).toBe(false);
      const reads = (): number =>
        type === 'challenge'
          ? challengeReads().length
          : http.get.mock.calls.filter(([url]) => url.endsWith('/signals/aggregate')).length;
      const calls = reads();
      resolve({});
      await settle();
      expect(fixture.componentInstance.concernNote()).toBeNull();
      expect(reads()).toBe(calls);
    }
  );

  it('leaves focus through the button outside the focal frame', async () => {
    await mount('evolution-of-trust');
    fixture.componentInstance.toggleFocus();
    await settle();
    q(fixture, 'epr-home-focus-exit')!.click();
    await settle();
    expect(fixture.componentInstance.focused()).toBe(false);
  });

  it('reports scroll depth from the window while the atom is open', async () => {
    await mount('evolution-of-trust');
    observations.noteScroll.mockClear();
    window.dispatchEvent(new Event('scroll'));
    expect(observations.noteScroll).toHaveBeenCalled();
  });

  it('Focus shows the focal alone and Escape leaves it', async () => {
    await mount('evolution-of-trust');
    const host = fixture.nativeElement as HTMLElement;
    q(fixture, 'epr-home-focus')!.click();
    await settle();
    expect(host.classList.contains('epr-home--focused')).toBe(true);
    // One control at a time: the way in gives its place, and the keyboard, to the way out.
    expect(q(fixture, 'epr-home-focus')).toBeNull();
    expect(document.activeElement).toBe(q(fixture, 'epr-home-focus-exit'));
    expect(document.body.classList.contains('focused-view-mode')).toBe(true);

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await settle();
    expect(host.classList.contains('epr-home--focused')).toBe(false);
    expect(document.body.classList.contains('focused-view-mode')).toBe(false);
    expect(q(fixture, 'epr-home-focus-exit')).toBeNull();
  });

  it('opens a record a framed app names, in a tab of its own', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue(null);
    await mount('evolution-of-trust');
    const app = fixture.debugElement.query(el => el.componentInstance instanceof EprFocalStub)
      .componentInstance as EprFocalStub;
    app.openRecord.emit({ id: 'manifesto', section: 'holds' });
    app.openRecord.emit({ id: 'manifesto', section: '/../apps/x' });
    expect(open.mock.calls).toEqual([
      ['/epr/manifesto#holds', '_blank', 'noopener'],
      ['/epr/manifesto', '_blank', 'noopener'],
    ]);
    open.mockRestore();
  });

  it('Focus keeps the app running, and leaving returns the reader to where they were', async () => {
    const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
    const scrollY = vi.spyOn(window, 'scrollY', 'get').mockReturnValue(420);
    await mount('evolution-of-trust');
    const app = fixture.nativeElement.querySelector('app-epr-focal');
    q(fixture, 'epr-home-focus')!.click();
    await settle();
    expect(fixture.nativeElement.querySelector('app-epr-focal')).toBe(app);
    scrollY.mockReturnValue(0);

    fixture.debugElement
      .query(el => el.componentInstance instanceof EprFocalStub)
      .componentInstance.leaveFocus.emit();
    await settle();
    expect(fixture.componentInstance.focused()).toBe(false);
    expect(fixture.nativeElement.querySelector('app-epr-focal')).toBe(app);
    expect(scrollTo).toHaveBeenCalledExactlyOnceWith({ top: 420, behavior: 'instant' });
    expect(document.activeElement).toBe(q(fixture, 'epr-home-focus'));
    vi.restoreAllMocks();
  });

  it('Escape does nothing to the page when Focus is not open', async () => {
    const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
    await mount('evolution-of-trust');
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await settle();
    expect(scrollTo).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });

  it('puts Focus among the actions of the page header and draws no bar of its own', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-focus')!.closest('elohim-page-header')).not.toBeNull();
    expect(q(fixture, 'epr-home-focal')!.querySelector('button')).toBeNull();
  });

  it('names the previous stop in the arrival chip when the nav stack has one', async () => {
    navStack.previous.mockReturnValue({
      url: '/epr/succession',
      cid: '',
      label: 'Succession Without Conquest | Elohim Protocol',
      ts: 1,
    });
    await mount('evolution-of-trust');
    const chip = q(fixture, 'epr-home-arrival')!;
    expect(chip.textContent).toContain('Succession Without Conquest');
    expect(chip.textContent).not.toContain('| Elohim Protocol');
    expect(chip.getAttribute('href')).toBe('/epr/succession');
  });

  it('never names the page itself as the stop before it', async () => {
    navStack.previous.mockReturnValue({
      url: '/epr/evolution-of-trust',
      cid: 'older',
      label: 'The Evolution of Trust',
      ts: 1,
    });
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-arrival')).toBeNull();
  });

  it('does not offer a way back to the old address that only handed over to it', async () => {
    navStack.previous.mockReturnValue({
      url: '/lamad/resource/evolution-of-trust',
      cid: '',
      label: 'Lamad: Opening a record',
      ts: 1,
    });
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-arrival')).toBeNull();
  });

  it('coming Back to a stop drops the later ones, so the arrival link stays true', async () => {
    const stops = ['/epr/manifesto', '/epr/evolution-of-trust', '/epr/succession'].map(url => ({
      url,
      cid: '',
      label: url,
      ts: 1,
    }));
    navStack.entries.mockImplementation(() => stops);
    navStack.pop.mockImplementation(() => stops.pop());
    vi.spyOn(performance, 'getEntriesByType').mockReturnValue([
      { type: 'back_forward' } as unknown as PerformanceEntry,
    ]);
    await mount('evolution-of-trust');
    expect(navStack.pop).toHaveBeenCalledTimes(1);
    expect(navStack.record).toHaveBeenCalledTimes(1);
    vi.restoreAllMocks();
  });

  it('the gate claims no arrival when Back or Forward led to it', async () => {
    record.mockReturnValue(of(null));
    navStack.entries.mockReturnValue([{ url: '/epr/succession', cid: '', label: 'S', ts: 1 }]);
    vi.spyOn(performance, 'getEntriesByType').mockReturnValue([
      { type: 'back_forward' } as unknown as PerformanceEntry,
    ]);
    await mount('concept-bidirectional-trust');
    expect(q(fixture, 'epr-home-gate-back')).toBeNull();
    vi.restoreAllMocks();
  });

  it('the gate always offers Home and Search, and blames nobody', async () => {
    record.mockReturnValue(of(null));
    await mount('no-such-page');
    expect(q(fixture, 'epr-home-gate')?.textContent).toContain('It may be mistyped');
    expect(q(fixture, 'epr-home-gate-home')?.getAttribute('href')).toBe('/');
    expect(q(fixture, 'epr-home-gate-search')?.getAttribute('href')).toBe('/lamad/search');
  });

  it('shows real titles for named records, and marks only the one it could not reach', async () => {
    record.mockReturnValue(
      of({
        ...rawSimulation,
        metadata: { ...rawSimulation.metadata, relatedNodeIds: ['governance-epic', 'gone'] },
      })
    );
    resolver.resolvePreview.mockImplementation((id: string) =>
      of(
        id === 'gone'
          ? { state: 'missing' }
          : { state: 'resolved', preview: { id, title: 'The Elohim Governance Story' } }
      )
    );
    await mount('evolution-of-trust');
    const row = (id: string): string =>
      fixture.nativeElement.querySelector(`a[data-related-id="${id}"]`).textContent;
    expect(row('governance-epic')).toContain('The Elohim Governance Story');
    expect(row('governance-epic')).not.toContain('not found from here');
    expect(row('gone')).toContain('not found from here');
  });

  it('says nothing is missing when a title lookup failed or was refused, and tries again', async () => {
    record.mockReturnValue(
      of({
        ...rawSimulation,
        metadata: { ...rawSimulation.metadata, relatedNodeIds: ['governance-epic', 'gated'] },
      })
    );
    resolver.resolvePreview.mockImplementation((id: string) =>
      of({ state: id === 'gated' ? 'forbidden' : 'error' })
    );
    await mount('evolution-of-trust');
    const row = (id: string): string =>
      fixture.nativeElement.querySelector(`a[data-related-id="${id}"]`).textContent;
    expect(row('governance-epic').trim()).toBe('Governance epic');
    expect(row('gated').trim()).toBe('Gated');

    resolver.resolvePreview.mockImplementation((id: string) =>
      of({ state: 'resolved', preview: { id, title: 'The Elohim Governance Story' } })
    );
    q(fixture, 'epr-home-fold-toggle-lives')!.click();
    await settle();
    expect(row('governance-epic')).toContain('The Elohim Governance Story');
    const asked = resolver.resolvePreview.mock.calls.map(([id]) => id);
    expect(asked.filter(id => id === 'gated')).toHaveLength(1);
  });

  it('names a record by its id in words when its head carries no title', async () => {
    record.mockReturnValue(
      of({
        ...rawSimulation,
        metadata: { ...rawSimulation.metadata, relatedNodeIds: ['governance-epic'] },
      })
    );
    resolver.resolvePreview.mockImplementation((id: string) =>
      of({ state: 'resolved', preview: { id, title: id } })
    );
    await mount('evolution-of-trust');
    expect(
      fixture.nativeElement.querySelector('a[data-related-id="governance-epic"]').textContent.trim()
    ).toBe('Governance epic');
  });

  it('asks no title for a name the graph shows this doorway does not hold', async () => {
    record.mockReturnValue(
      of({
        ...rawSimulation,
        metadata: { ...rawSimulation.metadata, relatedNodeIds: ['governance-epic', 'gone'] },
      })
    );
    const edge = { relationshipType: 'RELATES_TO', confidence: 1, depth: 1, children: [] };
    graph = of({
      rootId: 'evolution-of-trust',
      related: [
        { ...edge, contentId: 'governance-epic', inferenceSource: 'explicit' },
        { ...edge, contentId: 'nearby', inferenceSource: 'tag' },
      ],
    });
    await mount('evolution-of-trust');
    const asked = (): string[] => resolver.resolvePreview.mock.calls.map(([id]) => id);
    expect(asked()).toContain('governance-epic');
    expect(asked()).not.toContain('gone');
    expect(asked()).not.toContain('nearby');
    const row = (id: string): string =>
      fixture.nativeElement.querySelector(`a[data-related-id="${id}"]`).textContent;
    expect(row('gone')).toContain('may not be reachable from here');
    expect(row('governance-epic')).not.toContain('may not be reachable');

    q(fixture, 'epr-home-fold-toggle-lives')!.click();
    await settle();
    expect(asked()).toContain('nearby');
    expect(asked().filter(id => id === 'nearby')).toHaveLength(1);
  });

  it('renders no arrival chip on a cold link', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-arrival')).toBeNull();
  });

  it('the gate names the referring resource when there is one', async () => {
    // The gate never records itself (spec §12.2 — unreachable isn't a place
    // to come back to), so it reads the top of the stack directly, not
    // previous() — the entry the atom you came FROM recorded for itself.
    record.mockReturnValue(of(null));
    navStack.entries.mockReturnValue([
      {
        url: '/epr/evolution-of-trust',
        cid: '',
        label: 'The Evolution of Trust | Elohim Protocol',
        ts: 1,
      },
    ]);
    await mount('concept-bidirectional-trust');
    expect(q(fixture, 'epr-home-gate')?.textContent).toContain('The Evolution of Trust');
    expect(q(fixture, 'epr-home-gate-back')?.getAttribute('href')).toBe('/epr/evolution-of-trust');
  });

  it('the gate never names itself when the top of the stack is its own address', async () => {
    // An atom viewed, recorded, then found unreachable on a later load: the
    // top of the nav stack is now the gate's own address. The gate must not
    // read that back as "what we do know" / "Back to <itself>".
    record.mockReturnValue(of(null));
    navStack.entries.mockReturnValue([
      {
        url: '/epr/concept-bidirectional-trust',
        cid: '',
        label: 'Bidirectional trust | Elohim Protocol',
        ts: 1,
      },
    ]);
    await mount('concept-bidirectional-trust');
    expect(q(fixture, 'epr-home-arrival')).toBeNull();
    expect(q(fixture, 'epr-home-gate-back')).toBeNull();
  });

  it('shows Your mark only when signed in, as one row without a percentage badge', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-your-mark')).toBeNull();
    auth.isAuthenticated.set(true);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-your-mark')?.textContent).toContain('Seen');
    expect(q(fixture, 'epr-home-your-mark')?.textContent).not.toMatch(/Practicing|%/);
  });

  it('says how it landed in words and records a reaction as the signed-in human', async () => {
    auth.isAuthenticated.set(true);
    auth.humanId.set('human-jessica');
    await mount('evolution-of-trust');
    const landed = q(fixture, 'epr-home-reactions')!;
    expect(landed.textContent).toContain('3 reactions from 2 people · consensus strong');
    expect(landed.textContent).not.toMatch(/\d+%/);
    const bar = landed.querySelector('elohim-reaction-bar') as HTMLElement & { counts: unknown };
    expect(bar.counts).toEqual([
      { type: 'moved', count: 2 },
      { type: 'hopeful', count: 1 },
    ]);
    bar.dispatchEvent(
      new CustomEvent('reaction-submit', {
        detail: { type: 'moved', entityType: 'content', entityId: 'evolution-of-trust' },
      })
    );
    expect(governance['recordSignal']).toHaveBeenCalledWith(
      expect.objectContaining({
        humanId: 'human-jessica',
        signalType: 'reaction',
        signalValue: 'moved',
      })
    );

    governance['recordSignal'].mockRejectedValue(new Error('offline'));
    bar.dispatchEvent(
      new CustomEvent('reaction-submit', {
        detail: { type: 'hopeful', entityType: 'content', entityId: 'evolution-of-trust' },
      })
    );
    await settle();
    expect(landed.querySelector('[role="status"]')?.textContent).toContain('not saved');
  });

  it('offers no reaction bar when the session carries no human id', async () => {
    auth.isAuthenticated.set(true);
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-reactions')?.querySelector('elohim-reaction-bar')).toBeNull();
    expect(q(fixture, 'epr-home-raise-concern')).toBeNull();
    expect(q(fixture, 'epr-home-raise-concern-signed-out')?.textContent).toContain(
      'Sign in to raise a concern.'
    );
  });

  it('files a challenge raised through the gate, then reads the challenges again', async () => {
    auth.isAuthenticated.set(true);
    auth.humanId.set('human-jessica');
    await mount('evolution-of-trust');
    const trigger = q(fixture, 'epr-home-raise-concern') as ElohimGateFeedbackTrigger;
    expect(trigger.tagName.toLowerCase()).toBe('elohim-gate-feedback-trigger');
    expect(challengeReads()).toEqual([
      { params: { entityType: 'content', entityId: 'evolution-of-trust' } },
    ]);

    await trigger.onFeedbackSubmit!('challenge', 'evolution-of-trust', 'The date is wrong');
    await settle();

    expect(governance['fileChallenge']).toHaveBeenCalledWith({
      entityType: 'content',
      entityId: 'evolution-of-trust',
      challengerId: 'human-jessica',
      standingBasis: 'commons-member',
      groundsPrimary: 'other',
      groundsSecondary: null,
      evidence: 'The date is wrong',
      requestedOutcome: null,
    });
    expect(challengeReads()).toHaveLength(2);
    expect(q(fixture, 'epr-home-leg-governed')?.textContent).toContain('Your challenge was filed.');
  });

  it('records gate feedback as a context-menu signal', async () => {
    auth.isAuthenticated.set(true);
    auth.humanId.set('human-jessica');
    await mount('evolution-of-trust');
    const trigger = q(fixture, 'epr-home-raise-concern') as ElohimGateFeedbackTrigger;
    await trigger.onFeedbackSubmit!('feedback', 'evolution-of-trust', 'Lovely.');
    expect(governance['recordSignal']).toHaveBeenCalledWith(
      expect.objectContaining({ signalType: 'feedback', signalValue: 'Lovely.', mechanismLevel: 0 })
    );

    // The dialog keeps the words only when it hears that they did not arrive.
    governance['recordSignal'].mockRejectedValue(new Error('offline'));
    await expect(
      trigger.onFeedbackSubmit!('feedback', 'evolution-of-trust', 'Lovely.')
    ).rejects.toThrow('offline');
  });

  it('does not offer Edit, signed in or not, while no editor can store a change', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-edit')).toBeNull();
    auth.isAuthenticated.set(true);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-edit')).toBeNull();
  });

  it('never offers Edit for a generated path-step id', async () => {
    auth.isAuthenticated.set(true);
    record.mockReturnValue(of({ ...rawSimulation, id: 'path-foundations-step-3' }));
    await mount('path-foundations-step-3');
    expect(q(fixture, 'epr-home-edit')).toBeNull();
  });

  it('lists conversations newest first, and one line when there are none', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-conversation')?.textContent).toContain(
      'No one has spoken about this here yet.'
    );
    expect(q(fixture, 'epr-home-start-conversation')).toBeNull();
  });

  it('says it is checking, and says when conversations and challenges could not be read', async () => {
    discussionRows = new Subject();
    challengeRows = new Subject();
    await mount('evolution-of-trust');
    const said = (id: string): string => q(fixture, id)?.textContent ?? '';
    expect(said('epr-home-conversation')).toContain('Checking…');
    expect(said('epr-home-leg-governed')).toContain('Checking…');

    (discussionRows as Subject<unknown>).error(new Error('503'));
    (challengeRows as Subject<unknown>).error(new Error('503'));
    await settle();
    expect(said('epr-home-conversation')).toContain("Couldn't read this from here.");
    expect(said('epr-home-conversation')).not.toContain('No one has spoken');
    expect(said('epr-home-leg-governed')).toContain("Couldn't read the challenges from here.");
    expect(said('epr-home-leg-governed')).not.toContain('No challenges');
  });

  it('says when reactions and attestations could not be read, and never that there are none', async () => {
    attestationRows = throwError(() => new Error('503'));
    aggregate = throwError(() => new Error('503'));
    await mount('evolution-of-trust');
    expect(fixture.componentInstance.attestations()).toBeNull();
    expect(fixture.componentInstance.landedLine()).toBe("Couldn't read this from here.");
  });

  it('says there are none only when the peer answers that there are none', async () => {
    aggregate = of({ totalSignals: 0, byType: {}, byValue: {}, uniqueParticipants: 0 });
    await mount('evolution-of-trust');
    expect(fixture.componentInstance.attestations()).toEqual([]);
    expect(fixture.componentInstance.landedLine()).toBe('No one has reacted here yet.');
  });

  it('renders conversation rows from discussions', async () => {
    discussionRows = of([
      {
        id: 'd1',
        contentId: 'evolution-of-trust',
        authorPresenceId: 'p',
        body: 'Older thread',
        parentId: null,
        createdAt: '2026-08-01 00:00:00',
        updatedAt: '2026-08-01 00:00:00',
        title: null,
        category: 'question',
        status: 'open',
        messageCount: 2,
        lastActivityAt: null,
      },
      {
        id: 'd2',
        contentId: 'evolution-of-trust',
        authorPresenceId: 'p',
        body: 'b',
        parentId: null,
        createdAt: '2026-08-03 00:00:00',
        updatedAt: '2026-08-03 00:00:00',
        title: 'On the payoff matrix',
        category: null,
        status: null,
        messageCount: 1,
        lastActivityAt: null,
      },
      { id: 'r1', parentId: 'd1', body: 'a reply', createdAt: '2026-08-04 00:00:00', title: null },
    ]);
    await mount('evolution-of-trust');
    const rows = Array.from(
      fixture.nativeElement.querySelectorAll(
        '[data-testid="epr-home-discussion"]'
      ) as NodeListOf<Element>
    ).map(r => r.textContent?.replace(/\s+/g, ' ').trim());
    expect(rows).toEqual([
      'On the payoff matrix 1 message',
      'Older thread 2 messages · open · question',
    ]);
  });

  it('reads stewardship from the content-stewardship view, with share, recognition and dispute', async () => {
    storageApi.getContentStewardship.mockReturnValue(
      of({
        contentId: 'evolution-of-trust',
        allocations: [
          {
            steward: { displayName: 'Matthew Dowell' },
            stewardPresenceId: 'presence-matthew',
            allocationRatio: 0.6,
            contributionType: 'original_creator',
            effectiveFrom: '2026-06-04 02:19:10',
            recognitionAccumulated: 12,
            disputeId: 'dispute-1',
            disputedAt: '2026-08-01 00:00:00',
            disputeReason: 'Co-authored',
            governanceState: 'disputed',
          },
        ],
        totalAllocation: 0.6,
        hasDisputes: true,
        primarySteward: null,
      })
    );
    await mount('evolution-of-trust');
    const steward = q(fixture, 'epr-home-steward')!;
    expect(steward.textContent).toContain('Matthew Dowell');
    expect(steward.textContent).toContain('60% share');
    expect(steward.textContent).toContain('12 recognition');
    expect(steward.textContent).toContain('Disputed: Co-authored');
  });

  it('links the download to the blob', async () => {
    await mount('evolution-of-trust');
    const dl = q(fixture, 'epr-home-download')!;
    expect(dl.getAttribute('href')).toBe(
      'https://doorway.test/blob/bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y'
    );
    expect(dl.hasAttribute('download')).toBe(true);
    expect(dl.textContent).toContain('Download the files (zip)');
  });

  it('offers "Open in Lamad" for a claimed contentType', async () => {
    record.mockReturnValue(
      of({ ...rawSimulation, id: 'foundations-christian-technology', contentType: 'path' })
    );
    await mount('foundations-christian-technology');
    const openInBundle = q(fixture, 'epr-home-open-in-bundle');
    expect(openInBundle?.textContent).toContain('Open in Lamad');
    expect(openInBundle?.getAttribute('href')).toBe('/lamad/path/foundations-christian-technology');
  });

  it('offers no "Open in <bundle>" lens for an unclaimed contentType', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-open-in-bundle')).toBeNull();
  });

  it('records the loaded atom on the session nav stack so a walk inside the shell has a prior stop', async () => {
    await mount('evolution-of-trust');
    expect(navStack.record).toHaveBeenCalledWith({
      url: '/epr/evolution-of-trust',
      cid: 'uhCkk_D-fLh9hgcSAk4ZE6375dJuKrzf4Y9CDEOoX4e9fKujiEm8f',
      label: 'The Evolution of Trust',
    });
  });

  it('does not record the gate on the nav stack — an unreachable id is not a place to come back to', async () => {
    record.mockReturnValue(of(null));
    await mount('concept-bidirectional-trust');
    expect(navStack.record).not.toHaveBeenCalled();
  });

  it('sets the tab title from the loaded atom', async () => {
    await mount('evolution-of-trust');
    expect(seo.updateForContent).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'evolution-of-trust', title: 'The Evolution of Trust' })
    );
  });

  it('sets the tab title to "Out of reach" on the gate', async () => {
    record.mockReturnValue(of(null));
    await mount('concept-bidirectional-trust');
    expect(seo.setTitle).toHaveBeenCalledWith('Out of reach');
  });

  it('renders a claimed card instead of the focal renderer for a claimed contentType', async () => {
    record.mockReturnValue(
      of({ ...rawSimulation, id: 'foundations-christian-technology', contentType: 'path' })
    );
    await mount('foundations-christian-technology');
    expect(q(fixture, 'epr-home-focal-claimed')?.textContent).toContain('Lamad opens it');
    expect(fixture.nativeElement.querySelectorAll('a[href^="/lamad/path/"]').length).toBe(1);
    expect(q(fixture, 'epr-home-focal-claimed')?.querySelector('.focal-stub')).toBeNull();
    expect(fixture.nativeElement.querySelector('.focal-stub')).toBeNull();
    expect(q(fixture, 'epr-home-focus')).toBeNull();
  });

  it('renders the focal stub and no claimed card for an unclaimed contentType', async () => {
    await mount('evolution-of-trust');
    expect(q(fixture, 'epr-home-focal-claimed')).toBeNull();
    expect(fixture.nativeElement.querySelector('.focal-stub')).not.toBeNull();
  });
});
