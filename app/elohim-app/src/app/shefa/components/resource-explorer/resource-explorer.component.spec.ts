import { Location } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { Observable, of, throwError } from 'rxjs';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';
import { RequestFailure } from '@app/elohim/utils/request-failure';
import { HouseholdResilienceService } from '@app/lamad/services/household-resilience.service';

import { SHEFA_ROUTES } from '../../shefa.routes';

const COMMONS = [
  { id: 'manifesto', title: 'The Manifesto', description: 'Why', contentType: 'epic' },
  { id: 'enough', title: 'What is enough', description: '', contentType: 'concept' },
  { id: 'know-thyself', title: 'Know Thyself', description: '', contentType: 'path' },
];

describe('Resources', () => {
  const getContents = vi.fn();
  const get = vi.fn();
  const person = signal<object | null>(null);
  let harness: RouterTestingHarness;
  let page: HTMLElement;

  const heading = () => page.querySelector('h1')?.textContent?.trim();
  const folders = () =>
    [...page.querySelectorAll('[data-testid="explorer-folder"] h2')].map(h => h.textContent);
  const items = () => [
    ...page.querySelectorAll<HTMLAnchorElement>('[data-testid="explorer-item"]'),
  ];
  const panel = () => page.querySelector('elohim-state-panel');
  const settle = async () => {
    await harness.fixture.whenStable();
    harness.detectChanges();
  };
  const open = async (address: string) => {
    await harness.navigateByUrl(address);
    await settle();
  };

  beforeEach(async () => {
    getContents.mockReset().mockReturnValue(of(COMMONS));
    get.mockReset();
    person.set(null);
    TestBed.configureTestingModule({
      providers: [
        // The real pages, without the frame around them.
        provideRouter([{ path: 'shefa', children: SHEFA_ROUTES[0].children }]),
        { provide: HttpClient, useValue: { get } },
        { provide: StorageApiService, useValue: { getContents } },
        {
          provide: SignedInPersonService,
          useValue: {
            person,
            humanId: () => (person() ? 'human-ada' : null),
            isSignedIn: () => person() !== null,
          },
        },
        {
          provide: HouseholdResilienceService,
          useValue: {
            get: (id: string) =>
              id === 'manifesto'
                ? of({ protectionStatus: 'at-risk', householdsStewarding: 1 })
                : throwError(() => new RequestFailure('down', 503)),
          },
        },
      ],
    });
    TestBed.inject(Router).setUpLocationChangeListener();
    harness = await RouterTestingHarness.create();
    page = harness.fixture.nativeElement as HTMLElement;
  });

  it('opens a folder, shows what is in it, and Back returns to the folders', async () => {
    await open('/shefa/resources');
    expect(heading()).toBe('Resources');
    expect(folders()).toEqual(['Articles', 'Courses']);

    page.querySelector<HTMLAnchorElement>('[data-testid="explorer-folder"]')?.click();
    await settle();
    expect(heading()).toBe('Articles');
    expect(items().map(a => a.querySelector('h2')?.textContent)).toEqual([
      'The Manifesto',
      'What is enough',
    ]);
    expect(items()[0].getAttribute('href')).toBe('/epr/manifesto');

    // The address a person shares or reloads leads to the same folder.
    const shared = TestBed.inject(Router).url;
    await open('/shefa/resources');
    await open(shared);
    expect(heading()).toBe('Articles');

    TestBed.inject(Location).back();
    await vi.waitFor(async () => {
      await settle();
      expect(folders()).toEqual(['Articles', 'Courses']);
    });
  });

  it('says the commons could not be loaded, never that it is empty, and loads on a new try', async () => {
    getContents.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await open('/shefa/resources');
    expect(panel()?.getAttribute('state')).toBe('could-not-load');

    getContents.mockReturnValue(of(COMMONS));
    panel()?.dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(folders()).toEqual(['Articles', 'Courses']);
  });

  it.each([
    ['/shefa/resources/folders/category:compute', 'not-built'],
    ['/shefa/resources/folders/type:nothing-like-this', 'empty'],
  ])('answers %s with a way back to all resources', async (address, state) => {
    await open(address);
    expect(panel()?.getAttribute('state')).toBe(state);
    expect(panel()?.querySelector('a')?.getAttribute('href')).toBe('/shefa/resources');
  });

  describe('in your household’s care', () => {
    /** What the node answers for the reader's households, and for what the first one holds. */
    const openCare = async (households: string[], held: Observable<object[]> = of([])) => {
      get.mockImplementation((path: string) =>
        path.endsWith('/collectives')
          ? of({ items: households.map(collectiveId => ({ collectiveId })) })
          : held
      );
      await open('/shefa/resources');
      await open('/shefa/resources/stewarded');
    };

    it('asks a visitor to sign in, and reads nothing', async () => {
      await open('/shefa/resources');
      expect(page.querySelector('[data-testid="stewarded-tab"]')).toBeNull();
      await openCare(['household-ada']);
      expect(panel()?.getAttribute('state')).toBe('not-permitted');
      expect(panel()?.querySelector('a')?.getAttribute('href')).toBe(
        '/identity/login?returnUrl=%2Fshefa%2Fresources%2Fstewarded'
      );
      expect(get).not.toHaveBeenCalled();
    });

    it('lists what is held by title, with how safe it is in plain words', async () => {
      person.set({});
      await openCare(
        ['household-ada'],
        of([
          { contentId: 'manifesto', allocationRatio: 0.8 },
          { contentId: 'content-abc', allocationRatio: 1 },
        ])
      );
      const cards = [...page.querySelectorAll('[data-testid="stewarded-content-list"] a')];
      expect(cards.map(c => c.getAttribute('href'))).toEqual([
        '/epr/manifesto',
        '/epr/content-abc',
      ]);
      expect(cards[0].textContent).toContain('The Manifesto');
      expect(cards[0].textContent).toContain('80%');
      expect(cards[0].textContent).toContain('At risk of being lost, kept by 1 household');
      expect(cards[1].textContent).not.toContain('content-abc');
      expect(cards[1].textContent).toContain('not known');
    });

    it('tells no household, nothing held and a failed read apart', async () => {
      person.set({});
      const empty = () => page.querySelector('[data-testid="stewarded-empty"]')?.textContent;
      await openCare([]);
      expect(empty()).toContain('not in a household');

      await openCare(['household-ada']);
      expect(empty()).toContain('nothing here yet');

      await openCare(
        ['household-ada'],
        throwError(() => new RequestFailure('down', 503))
      );
      expect(panel()?.getAttribute('state')).toBe('could-not-load');
    });
  });
});
