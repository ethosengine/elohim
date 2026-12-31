import { Component, Input } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { EprHomeLegsComponent } from './epr-home-legs.component';
import type { EprRelationship } from '../../models/epr-head.model';
import { EprRelationshipsPanelComponent } from '../epr-relationships-panel/epr-relationships-panel.component';
import { toAtom } from './epr-home.model';

import type { ChallengeView } from '@elohim/storage-client/generated';

/**
 * Stubs the relationships panel — its own DI tree (ambient EPR resolution +
 * lamad's ResilienceService) is that component's concern, not this frame's.
 * Keeps this spec from pulling a lamad-typed service into the shell's
 * cross-workspace import ledger for a wrapper this test doesn't inspect.
 */
@Component({ selector: 'app-epr-relationships-panel', standalone: true, template: '' })
class EprRelationshipsPanelStub {
  @Input() relationships: EprRelationship[] = [];
}

const atom = toAtom({
  id: 'evolution-of-trust',
  title: 'The Evolution of Trust',
  contentType: 'collective',
  contentFormat: 'html5-app',
  reach: 'commons',
  trust: 'notarized',
  dhtAnchorHash: 'uhCkk_D-fLh9hgcSAk4ZE6375dJuKrzf4Y9CDEOoX4e9fKujiEm8f',
  dhtAnchorState: 'unverified',
  createdAt: '2026-05-27 20:46:37',
  updatedAt: '2026-08-05 18:40:53',
  metadata: {
    sourceUrl: 'https://github.com/ncase/trust',
    license: 'CC0 Public Domain',
    relatedNodeIds: ['concept-bidirectional-trust'],
  },
});

const snapshot = {
  contentId: 'evolution-of-trust',
  feltStatus: {
    headline: 'Held by only 1 household — invite another to help hold these',
    reassurance: 'needs-help',
    heldBy: [
      { id: 'household-dowell', kind: 'household', label: 'Dowell Household', intraHubPeers: 2 },
    ],
    floor: { tier: 'standard', tierDeclared: false, wantsHouseholds: 3, hasHouseholds: 1 },
    suggestedAction: 'Invite a household to help hold these',
  },
};

/** Fills every ChallengeView field with an inert default so tests only spell out what they assert. */
function makeChallenge(overrides: Partial<ChallengeView>): ChallengeView {
  return {
    id: 'chal-1',
    entityType: 'content',
    entityId: 'evolution-of-trust',
    challengerId: 'presence-someone',
    standingBasis: 'steward',
    groundsPrimary: 'factual_error',
    groundsSecondary: null,
    evidence: null,
    requestedOutcome: null,
    state: 'pending',
    responseOutcome: null,
    responseReasoning: null,
    responseActions: null,
    responseBy: null,
    setsPrecedent: false,
    filedAt: '2026-08-01 00:00:00',
    acknowledgedAt: null,
    responseDeadline: '2026-08-08 00:00:00',
    respondedAt: null,
    resolvedAt: null,
    createdAt: '2026-08-01 00:00:00',
    slaStatus: 'on_track',
    dhtAnchorHash: null,
    challengerName: null,
    challengerStanding: null,
    grounds: null,
    description: null,
    status: null,
    priority: null,
    slaDeadline: null,
    assignedElohim: null,
    resolution: null,
    updatedAt: null,
    metadata: null,
    ...overrides,
  };
}

function q(fixture: ComponentFixture<EprHomeLegsComponent>, id: string): Element | null {
  return fixture.nativeElement.querySelector(`[data-testid="${id}"]`);
}

describe('EprHomeLegsComponent', () => {
  let fixture: ComponentFixture<EprHomeLegsComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [EprHomeLegsComponent],
      providers: [provideRouter([])],
    })
      .overrideComponent(EprHomeLegsComponent, {
        remove: { imports: [EprRelationshipsPanelComponent] },
        add: { imports: [EprRelationshipsPanelStub] },
      })
      .compileComponents();
    fixture = TestBed.createComponent(EprHomeLegsComponent);
    fixture.componentRef.setInput('atom', atom);
  });

  it('Who holds it: the felt headline, the floor, the households, and no action that nothing would carry out', () => {
    fixture.componentRef.setInput('snapshot', snapshot);
    fixture.componentRef.setInput('peersHolding', 5);
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-holds')!;
    expect(leg.textContent).toContain('Held by only 1 household');
    // The headline says the count once; the squares are only its picture.
    expect(leg.querySelector('.pips')?.getAttribute('aria-hidden')).toBe('true');
    expect(leg.querySelector('.pips')?.textContent?.trim()).toBe('');
    expect(leg.textContent).toContain('Dowell Household');
    expect(leg.textContent).toContain('5 peers keep a copy');
    expect(leg.textContent).not.toContain('Invite a household');
    expect(leg.textContent).not.toMatch(/\d+%/);
  });

  it('Who holds it: shows the checking line and no pips before a snapshot has been asked for', () => {
    // snapshot input left at its default (undefined) — not yet asked.
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-holds')!;
    expect(leg.textContent).toContain('Checking who holds this…');
    expect(leg.querySelectorAll('.pip').length).toBe(0);
    expect(q(fixture, 'epr-home-invite-household')).toBeNull();
  });

  it('Who holds it: a failed reading claims nothing and asks for nothing', () => {
    fixture.componentRef.setInput('snapshot', null);
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-holds')!;
    expect(leg.textContent).toContain("Couldn't read who holds this from here.");
    expect(leg.querySelectorAll('.pip').length).toBe(0);
    expect(q(fixture, 'epr-home-invite-household')).toBeNull();
  });

  it('Who holds it: collapses to one line when asked and nothing is found', () => {
    fixture.componentRef.setInput('snapshot', { contentId: 'x', distributionState: 'measured' });
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-holds')!;
    expect(leg.textContent).toContain("We can't confirm this is backed up anywhere yet.");
    expect(leg.querySelectorAll('.pip').length).toBe(3);

    // A node that has not counted has no "0 of 3" to draw.
    fixture.componentRef.setInput('snapshot', { contentId: 'x', distributionState: 'unmeasured' });
    fixture.detectChanges();
    expect(leg.querySelectorAll('.pip').length).toBe(0);
  });

  it('Where this lives: names related records by title, marking one it could not find', () => {
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-lives')!;
    expect(leg.textContent).toContain('Bidirectional trust');
    expect(leg.querySelector('.pill')).toBeNull();

    fixture.componentRef.setInput(
      'titles',
      new Map([['concept-bidirectional-trust', 'Trust, Both Ways']])
    );
    fixture.detectChanges();
    expect(leg.textContent).toContain('Trust, Both Ways');

    fixture.componentRef.setInput('titles', new Map([['concept-bidirectional-trust', null]]));
    fixture.detectChanges();
    expect(leg.textContent).toContain('Bidirectional trust');
    expect(leg.textContent).toContain('not found from here');
    expect(leg.querySelector('a[href="/epr/concept-bidirectional-trust"]')).not.toBeNull();
  });

  it('Where this lives: names that open come first, and none is shown as stored', () => {
    fixture.componentRef.setInput('atom', {
      ...atom,
      relatedIds: ['value_scanner', 'manifesto'],
    });
    fixture.componentRef.setInput(
      'titles',
      new Map<string, string | null>([
        ['value_scanner', null],
        ['manifesto', 'Manifesto'],
      ])
    );
    fixture.detectChanges();
    const rows = [
      ...fixture.nativeElement.querySelectorAll('[data-related-id] > span:first-child'),
    ];
    expect(rows.map((r: Element) => r.textContent)).toEqual(['Manifesto', 'Value scanner']);
  });

  it('Where this lives: a name its graph leaves out may not be reachable, until one answer or the other', () => {
    fixture.componentRef.setInput('unlistedNames', new Set(['concept-bidirectional-trust']));
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-lives')!;
    expect(leg.querySelector('.pill')?.textContent).toBe('may not be reachable from here');

    fixture.componentRef.setInput('titles', new Map([['concept-bidirectional-trust', null]]));
    fixture.detectChanges();
    expect(leg.querySelector('.pill')?.textContent).toBe('not found from here');

    fixture.componentRef.setInput('titles', new Map([['concept-bidirectional-trust', 'Found']]));
    fixture.detectChanges();
    expect(leg.querySelector('.pill')).toBeNull();
  });

  it('Where this lives: keeps the relationships panel wrapper test id', () => {
    fixture.componentRef.setInput('relationships', [
      { type: 'REFERENCES', target: 'governance-epic' },
    ]);
    fixture.detectChanges();
    expect(q(fixture, 'viewer-relationships-panel')).not.toBeNull();
  });

  it.each([
    [undefined, 'Checking…'],
    [null, "Couldn't read the challenges from here."],
    [[], 'No challenges recorded here.'],
  ])("How it's governed: challenges read as %s say so, and labels go unmentioned", (rows, line) => {
    fixture.componentRef.setInput('challenges', rows);
    fixture.detectChanges();
    const said = q(fixture, 'epr-home-leg-governed')?.textContent;
    expect(said).toContain(line);
    expect(said).not.toMatch(/label|in question/i);
    if (rows?.length !== 0) expect(said).not.toContain('No challenges');

    (q(fixture, 'epr-home-fold-toggle-governed') as HTMLElement).click();
    fixture.detectChanges();
    const fold = q(fixture, 'epr-home-fold-governed')?.textContent ?? '';
    expect(fold.includes("There may be some we can't show you.")).toBe(rows === null);
    expect(fold.includes('Each challenge is listed here with its reasons.')).toBe(!!rows);
  });

  it.each([
    ['live', 'verified on this doorway'],
    ['dead', 'not found from this doorway'],
    ['unverified', 'not yet verified on this doorway'],
  ] as const)('Where it came from: a %s anchor reads as %s', (state, words) => {
    fixture.componentRef.setInput('atom', { ...atom, dhtAnchorState: state });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-from')?.textContent).toContain(words);
    if (state === 'live') {
      expect(q(fixture, 'epr-home-leg-from')?.textContent).not.toContain('not yet verified');
    }
  });

  it('Where it came from: says when no steward is recorded, and when it could not tell', () => {
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-from')!;
    expect(leg.textContent).not.toContain('No steward is recorded yet.');
    fixture.componentRef.setInput('stewards', []);
    fixture.detectChanges();
    expect(leg.textContent).toContain('No steward is recorded yet.');
    fixture.componentRef.setInput('stewards', null);
    fixture.detectChanges();
    expect(leg.textContent).not.toContain('No steward is recorded yet.');
    expect(leg.textContent).toContain("Couldn't read who looks after this from here.");
  });

  it('Where it came from: this version has a short address that copies whole', async () => {
    const cid = 'bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y';
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-version')).toBeNull();
    fixture.componentRef.setInput('atom', { ...atom, blobCid: cid });
    fixture.detectChanges();
    const row = q(fixture, 'epr-home-version')!;
    expect(row.textContent).toContain('This version');
    expect(row.textContent).toContain('bafkr4idez22');
    expect(row.textContent).not.toContain(cid);

    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    await fixture.componentInstance.copyVersion();
    fixture.detectChanges();
    expect(writeText).toHaveBeenCalledWith(cid);
    expect(row.querySelector('[role="status"]')?.textContent).toContain('Copied');

    // Refused or absent: show the whole address, so it can still be selected.
    writeText.mockRejectedValue(new Error('denied'));
    await fixture.componentInstance.copyVersion();
    fixture.detectChanges();
    expect(row.textContent).toContain("Couldn't copy from here");
    expect(row.textContent).toContain(cid);
    vi.unstubAllGlobals();
  });

  it('Where it came from: an attestation says whether it is about this version or the page', () => {
    const blobCid = 'bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y';
    const row = { issuerCid: 'x', proofClass: 'witness', createdAt: '2026-08-01', revokedAt: null };
    fixture.componentRef.setInput('atom', { ...atom, blobCid });
    fixture.componentRef.setInput('openFold', { leg: 'from' });
    fixture.componentRef.setInput('attestations', [
      { ...row, id: 'a', title: 'Bytes', subjectCid: blobCid },
      { ...row, id: 'b', title: 'Record', subjectCid: atom.id },
      { ...row, id: 'c', title: 'Other', subjectCid: 'something-else' },
    ]);
    fixture.detectChanges();
    const rows = fixture.nativeElement.querySelectorAll('[data-testid="epr-home-attestation"]');
    expect(rows[0].textContent).toContain('about this version');
    expect(rows[1].textContent).toContain('about the page');
    expect(rows[2].textContent).not.toContain('about');
  });

  it('Where it came from: steward, source, anchor in words, dates, raw link', () => {
    fixture.componentRef.setInput('stewards', [
      {
        stewardPresenceId: 'matthew-dowell',
        contributionType: 'original_creator',
        effectiveFrom: '2026-06-04 02:19:10',
        allocationRatio: 1,
        recognitionAccumulated: 4,
      },
    ]);
    fixture.detectChanges();
    const leg = q(fixture, 'epr-home-leg-from')!;
    // An allocation without a name says so; the stored id is not a name.
    expect(leg.textContent).toContain('name not recorded here');
    expect(leg.textContent).not.toContain('matthew-dowell');
    expect(leg.textContent).toContain('original creator');
    expect(leg.textContent).toContain('github.com/ncase/trust');
    expect(leg.textContent).toContain('uhCkk_D-fLh9…KujiEm8f');
    expect(leg.textContent).toContain('not yet verified on this doorway');
    expect(leg.textContent).toContain('May 27, 2026');
    expect(leg.querySelector('a[href="/epr/evolution-of-trust/raw"]')).not.toBeNull();
  });

  it("How it's governed: a responded challenge is not open — backend never writes state:'resolved'", () => {
    fixture.componentRef.setInput('challenges', [
      makeChallenge({
        id: 'chal-responded',
        state: 'responded',
        respondedAt: '2026-08-05 00:00:00',
      }),
    ]);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-governed')?.textContent).toContain('No open challenges.');
  });

  it("How it's governed: a pending challenge renders its grounds", () => {
    fixture.componentRef.setInput('challenges', [
      makeChallenge({
        id: 'chal-pending',
        state: 'pending',
        groundsPrimary: 'outdated_information',
      }),
    ]);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-governed')?.textContent).toContain('outdated information');
  });

  it("How it's governed: Raise a concern is the gate trigger on the page, all four kinds", () => {
    fixture.componentRef.setInput('canWrite', true);
    fixture.detectChanges();
    const raise = q(fixture, 'epr-home-raise-concern') as HTMLElement & {
      menuItems: { type: string; note?: string }[];
    };
    expect(raise.tagName.toLowerCase()).toBe('elohim-gate-feedback-trigger');
    expect(raise.getAttribute('label')).toBe('Raise a concern');
    expect(raise.menuItems.map(m => m.type)).toEqual(['flag', 'challenge', 'feedback', 'report']);
    // The node keeps each with the writer's account and hands it to anyone who asks.
    expect(raise.menuItems.every(m => m.note?.includes('with your account'))).toBe(true);
    expect(fixture.nativeElement.innerHTML).not.toContain('/resource/');
  });

  it("How it's governed: signed out, one line instead of the trigger", () => {
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-raise-concern')).toBeNull();
    expect(q(fixture, 'epr-home-raise-concern-signed-out')?.textContent).toContain(
      'Sign in to raise a concern.'
    );
    expect(q(fixture, 'epr-home-sign-in')?.getAttribute('href')).toBe(
      '/identity/login?returnUrl=%2Fepr%2Fevolution-of-trust'
    );
  });

  it("How it's governed: labels as warm pills, and the fold carries each challenge's detail", () => {
    fixture.componentRef.setInput('governanceState', {
      labels: [{ labelType: 'needs_review', severity: 'low' }],
      lastUpdated: '2026-08-02 00:00:00',
    });
    fixture.componentRef.setInput('challenges', [
      makeChallenge({ id: 'chal-1', evidence: 'The 2017 figures were revised.' }),
    ]);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-labels')?.textContent).toContain('needs review');
    expect(q(fixture, 'epr-home-challenge')).toBeNull();

    (q(fixture, 'epr-home-fold-toggle-governed') as HTMLElement).click();
    fixture.detectChanges();
    const row = q(fixture, 'epr-home-challenge')!;
    expect(row.textContent).toContain('factual error');
    expect(row.textContent).toContain('The 2017 figures were revised.');
    expect(row.textContent).toContain('filed Aug 1, 2026');
    expect(q(fixture, 'epr-home-fold-governed')?.textContent).toContain(
      'Labels last reviewed Aug 2, 2026'
    );
  });

  it('resets manually opened folds when the atom changes, retaining the requested fragment', () => {
    fixture.componentRef.setInput('openFold', { leg: 'from' });
    fixture.detectChanges();
    fixture.componentInstance.toggle('lives');
    fixture.componentRef.setInput('atom', { ...atom, id: 'next-atom' });
    fixture.detectChanges();
    expect(fixture.componentInstance.isOpen('lives')).toBe(false);
    expect(fixture.componentInstance.isOpen('from')).toBe(true);
  });

  it.each([
    [undefined, 'Checking…'],
    [null, "Couldn't read this from here."],
    [[], 'No one has attested to this yet.'],
  ])('keeps the attestation wrapper for %s', (rows, line) => {
    fixture.componentRef.setInput('openFold', { leg: 'from' });
    fixture.componentRef.setInput('attestations', rows);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-attestations')?.textContent).toContain(line);
  });

  it('folds are closed by default and open by their toggle, with aria-expanded', () => {
    fixture.detectChanges();
    for (const leg of ['holds', 'lives', 'governed', 'from']) {
      const toggle = q(fixture, `epr-home-fold-toggle-${leg}`)!;
      expect(toggle.getAttribute('aria-expanded')).toBe('false');
      expect(q(fixture, `epr-home-fold-${leg}`)).toBeNull();
    }
    const opened: string[] = [];
    fixture.componentInstance.foldOpened.subscribe(l => opened.push(l));
    (q(fixture, 'epr-home-fold-toggle-lives') as HTMLElement).click();
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-toggle-lives')?.getAttribute('aria-expanded')).toBe('true');
    expect(q(fixture, 'epr-home-fold-lives')).not.toBeNull();
    expect(opened).toEqual(['lives']);

    (q(fixture, 'epr-home-fold-toggle-lives') as HTMLElement).click();
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-lives')).toBeNull();
  });

  it('a fold request opens the named leg, and a repeat re-opens it after closing', () => {
    fixture.componentRef.setInput('openFold', { leg: 'holds' });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-holds')).not.toBeNull();

    (q(fixture, 'epr-home-fold-toggle-holds') as HTMLElement).click();
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-holds')).toBeNull();

    fixture.componentRef.setInput('openFold', { leg: 'holds' });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-holds')).not.toBeNull();
  });

  it('arriving at a leg follows it while the page settles, until the reader moves', () => {
    const watching = new Set<() => void>();
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(private readonly changed: () => void) {}
        observe(): void {
          watching.add(this.changed);
        }
        disconnect(): void {
          watching.delete(this.changed);
        }
      }
    );
    const scroll = vi.fn();
    const before = HTMLElement.prototype.scrollIntoView;
    HTMLElement.prototype.scrollIntoView = scroll;
    try {
      fixture.componentRef.setInput('openFold', { leg: 'holds' });
      fixture.detectChanges();
      TestBed.tick();
      expect(scroll).toHaveBeenCalledTimes(1);
      watching.forEach(changed => changed());
      expect(scroll).toHaveBeenCalledTimes(2);

      window.dispatchEvent(new Event('wheel'));
      expect(watching.size).toBe(0);
    } finally {
      HTMLElement.prototype.scrollIntoView = before;
      vi.unstubAllGlobals();
    }
  });

  it('Network detail: checking, then could-not-read, each one line', () => {
    fixture.componentRef.setInput('openFold', { leg: 'holds' });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-holds')?.textContent).toContain('Checking…');
    fixture.componentRef.setInput('resilience', null);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-holds')?.textContent).toContain(
      "Couldn't read this from here."
    );
  });

  it('Network detail: health in words, facts, one cell per piece with its peer count', () => {
    fixture.componentRef.setInput('openFold', { leg: 'holds' });
    fixture.componentRef.setInput('resilience', {
      contentId: 'evolution-of-trust',
      encoding: { strategy: 'reed-solomon', dataShards: 2, parityShards: 1 },
      distribution: {
        totalShards: 3,
        shardsWithLocations: 2,
        distinctPeers: 3,
        shards: [
          { hash: 's1', shardType: 'data', peerIds: ['a', 'b'], status: 'ok' },
          { hash: 's2', shardType: 'parity', peerIds: ['c'], status: 'ok' },
          { hash: 's3', shardType: 'data', peerIds: [], status: 'missing' },
        ],
      },
      stewardship: { stewardCount: 1, allocations: [] },
      commitments: { activePeers: 1, totalCommittedBytes: 2147483648, totalUsedBytes: 0 },
      health: { score: 1, canSurviveFailures: 1, status: 'healthy' },
    });
    fixture.componentRef.setInput('verification', {
      state: 'done',
      result: {
        verified: false,
        shardsNeeded: 2,
        shardsLocated: 1,
        shardsMissing: 1,
        reconstructionTimeMs: 0,
        error: null,
      },
    });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-health')?.textContent).toContain(
      'Healthy · can lose 1 peer and still be whole'
    );
    const fold = q(fixture, 'epr-home-fold-holds')!;
    expect(fold.textContent).toContain('2 of 3');
    expect(fold.textContent).toContain('2 GB');
    const cells = Array.from(q(fixture, 'epr-home-pieces')!.querySelectorAll('li'));
    expect(cells.map(c => c.textContent?.trim())).toEqual(['2', '1', '?']);
    expect(cells[1].classList.contains('piece--parity')).toBe(true);
    expect(cells[2].classList.contains('piece--missing')).toBe(true);
    expect(q(fixture, 'epr-home-verify-result')?.textContent).toContain(
      'Not whole · 1 piece missing'
    );
    expect(fold.textContent).not.toMatch(/\d+%/);
  });

  it("Who's here: the attention line, and one line when nobody is counted", () => {
    fixture.componentRef.setInput('engagement', {
      contentId: 'x',
      views: 0,
      uniqueViewers: 0,
      completions: 0,
      completionRate: 0,
      computedAt: '',
    });
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-attention')?.textContent).toContain(
      'No one has been counted here yet.'
    );
  });

  it('Where this lives: See also rows are minted links, discovered ones tagged', () => {
    fixture.componentRef.setInput('openFold', { leg: 'lives' });
    fixture.componentRef.setInput('seeAlso', [
      {
        id: 'rel-1',
        targetId: 'iterated-games',
        target: { title: 'Iterated games' },
        relationshipType: 'RELATES_TO',
        inferenceSource: 'explicit',
      },
      {
        id: 'rel-2',
        targetId: 'concept-reciprocity',
        target: null,
        relationshipType: 'SIMILAR_TO',
        inferenceSource: 'embedding',
      },
    ]);
    fixture.detectChanges();
    const cards = Array.from(
      fixture.nativeElement.querySelectorAll(
        '[data-testid="epr-home-see-also-card"]'
      ) as NodeListOf<HTMLElement>
    );
    // First the record's own name for a neighbour, then the graph's.
    expect(cards.map(c => c.getAttribute('data-inference'))).toEqual([
      'explicit',
      'explicit',
      'discovered',
    ]);
    expect(cards[0].getAttribute('href')).toBe('/epr/concept-bidirectional-trust');
    expect(cards[1].getAttribute('href')).toBe('/epr/iterated-games');
    expect(cards[2].textContent).toContain('Reciprocity');
    expect(cards[2].textContent).toContain('discovered');
    expect(cards[1].textContent).not.toContain('discovered');
  });

  it('Where this lives: a neighbour the record already names is listed once', () => {
    fixture.componentRef.setInput('openFold', { leg: 'lives' });
    fixture.componentRef.setInput('seeAlso', [
      {
        id: 'rel-1',
        targetId: 'concept-bidirectional-trust',
        target: null,
        relationshipType: 'RELATES_TO',
        inferenceSource: 'explicit',
      },
    ]);
    fixture.detectChanges();
    const links = fixture.nativeElement.querySelectorAll(
      '[data-testid="epr-home-see-also"] a[href="/epr/concept-bidirectional-trust"]'
    );
    expect(links.length).toBe(1);
  });

  it('Where this lives: See also collapses to one line when empty', () => {
    fixture.componentRef.setInput('openFold', { leg: 'lives' });
    fixture.componentRef.setInput('seeAlso', []);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-lives')?.textContent).toContain(
      'Nothing else is named alongside this yet.'
    );
  });

  it('Where it came from: attestation rows, revoked ones struck with the reason', () => {
    fixture.componentRef.setInput('openFold', { leg: 'from' });
    fixture.componentRef.setInput('attestations', [
      {
        id: 'att-1',
        title: 'Reviewed for accuracy',
        issuerCid: 'uhCAkIssuerAgentKeyLongEnoughToShorten1234',
        proofClass: 'witness',
        createdAt: '2026-08-01 00:00:00',
        revokedAt: null,
      },
      {
        id: 'att-2',
        title: 'Age-appropriate',
        issuerCid: 'uhCAkOther',
        proofClass: 'self-attest',
        createdAt: '2026-08-02 00:00:00',
        revokedAt: '2026-08-03 00:00:00',
        revocationReason: 'issued in error',
      },
    ]);
    fixture.detectChanges();
    const rows = fixture.nativeElement.querySelectorAll('[data-testid="epr-home-attestation"]');
    expect(rows.length).toBe(2);
    expect(rows[0].textContent).toContain('Reviewed for accuracy');
    expect(rows[0].textContent).toContain('witness');
    expect(rows[1].classList.contains('leg__row--revoked')).toBe(true);
    expect(rows[1].textContent).toContain('Revoked: issued in error');
    expect(q(fixture, 'epr-home-attestations')?.textContent).not.toMatch(/\d+%/);
  });

  it('Where it came from: no attestations is one line', () => {
    fixture.componentRef.setInput('openFold', { leg: 'from' });
    fixture.componentRef.setInput('attestations', []);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-from')?.textContent).toContain(
      'No one has attested to this yet.'
    );
  });

  it('Where it came from: contributors stay visible in the leg body with the fold closed', () => {
    const nicky = { id: 'presence-nicky', displayName: 'Nicky Case', presenceState: 'unclaimed' };
    fixture.componentRef.setInput('contributors', [nicky]);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-fold-from')).toBeNull();
    expect(q(fixture, 'viewer-contributors-section')).not.toBeNull();
    expect(q(fixture, 'viewer-contributors-list')).not.toBeNull();
    const card = q(fixture, 'viewer-contributor-card-presence-nicky') as HTMLElement & {
      presence: unknown;
    };
    expect(card.tagName.toLowerCase()).toBe('elohim-contributor-card');
    expect(card.presence).toEqual(nicky);
  });

  it('Where it came from: the download link only when there is a blob', () => {
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-download')).toBeNull();
    fixture.componentRef.setInput(
      'downloadHref',
      'https://doorway.test/blob/bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y'
    );
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-download')?.getAttribute('href')).toBe(
      'https://doorway.test/blob/bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y'
    );
  });

  it('Who holds it: the peers row is absent when nothing is measured (0 or null)', () => {
    fixture.componentRef.setInput('peersHolding', 0);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-holds')?.textContent).not.toContain('peers keep a copy');

    fixture.componentRef.setInput('peersHolding', 1);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-holds')?.textContent).toContain('1 peer keeps a copy');

    fixture.componentRef.setInput('peersHolding', null);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-leg-holds')?.textContent).not.toContain('peers keep a copy');
  });

  it('Where it came from: says so when the stored bytes are the cover, not the content', () => {
    const cid = 'bafkr4idez22xnaj2qzvh3cqw6r2zy4xx2bc47s3w6rbdfgafr7565p2n4y';
    fixture.componentRef.setInput('atom', { ...atom, blobCid: cid, bytesAreCover: true });
    fixture.componentRef.setInput('downloadHref', `/blob/${cid}`);
    fixture.detectChanges();
    expect(q(fixture, 'epr-home-download')?.textContent?.trim()).toBe('Download cover image');
    expect(q(fixture, 'epr-home-version')).toBeNull();
  });
});
