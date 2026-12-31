import { ApplicationRef, provideZonelessChangeDetection } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { BLOB_FETCHER, ELOHIM_CLIENT, ELOHIM_ENV } from '@elohim/service';
import { firstValueFrom } from 'rxjs';
import { vi } from 'vitest';

import { LAMAD_STORAGE_CLIENT } from '../interfaces/storage.interface';
import type { ContentSearchView } from '../../generated/content-search-view';
import { ContentHeldError } from '../models/content-node.model';
import { ContentBackendService } from './content-backend.service';
import { ProjectionAPIService } from './projection-api.service';

describe('ContentBackendService SSR stability', () => {
  it('hydrates a cached projection whose content body is a blob address', async () => {
    const manifesto = '# Manifesto\n\nExecutive Summary\n\nLove as Technology';
    const fetchVerified = vi.fn().mockResolvedValue(new TextEncoder().encode(manifesto));
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ELOHIM_CLIENT, useValue: {} },
        { provide: ELOHIM_ENV, useValue: { holochain: { authUrl: 'http://doorway.test' } } },
        { provide: BLOB_FETCHER, useValue: { fetchVerified } },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });

    const resultPromise = firstValueFrom(
      TestBed.inject(ProjectionAPIService).getContentNode('manifesto')
    );
    TestBed.inject(HttpTestingController)
      .expectOne('http://doorway.test/api/v1/cache/Content/manifesto')
      .flush({
        id: 'manifesto',
        contentType: 'epic',
        contentFormat: 'markdown',
        contentBody: 'bafkr4ifn4fixwexqhfpp2zcrpzisi5pdooettkasrdfoeh4ona6btf3wlq',
        blobCid: 'bafk-unused-when-content-body-addressed',
      });
    const result = await resultPromise;

    expect(fetchVerified).toHaveBeenCalledWith(
      'bafkr4ifn4fixwexqhfpp2zcrpzisi5pdooettkasrdfoeh4ona6btf3wlq'
    );
    expect(result?.content).toBe(manifesto);
  });

  it.each(['resolve', 'reject', 'unsubscribe'])(
    'holds Angular stability until query %s',
    async outcome => {
      let resolve!: (value: unknown[]) => void;
      let reject!: (reason: Error) => void;
      const pending = new Promise<unknown[]>((yes, no) => {
        resolve = yes;
        reject = no;
      });
      TestBed.configureTestingModule({
        providers: [
          provideZonelessChangeDetection(),
          provideHttpClient(),
          {
            provide: ELOHIM_CLIENT,
            useValue: { query: vi.fn().mockReturnValue(pending) },
          },
          { provide: BLOB_FETCHER, useValue: {} },
          { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
        ],
      });
      const app = TestBed.inject(ApplicationRef);
      const service = TestBed.inject(ContentBackendService);
      let stable = false;
      const observation = app.isStable.subscribe(value => {
        stable = value;
      });
      await app.whenStable();
      const subscription = service.queryContent({ limit: 1 }).subscribe();
      expect(stable).toBe(false);
      if (outcome === 'reject') reject(new Error('fixture unavailable'));
      else if (outcome === 'resolve') resolve([]);
      else {
        subscription.unsubscribe();
        resolve([]);
      }
      await app.whenStable();
      expect(stable).toBe(true);
      subscription.unsubscribe();
      observation.unsubscribe();
    }
  );
});

describe('ContentBackendService transformContent', () => {
  it('transformContent_maps_trust_label_to_trustScore', async () => {
    const rows = [
      { id: 'n', title: 'Notarized', trust: 'notarized', tags: ['a', 'b'] },
      { id: 'p', title: 'Published', trust: 'published' },
      { id: 'u', title: 'Unconfirmed', trust: 'unconfirmed' },
      { id: 'x', title: 'No label' },
      // A numeric trustScore on the row stays an override of the label.
      { id: 'o', title: 'Override', trust: 'notarized', trustScore: 0.25 },
    ];
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        { provide: ELOHIM_CLIENT, useValue: { query: vi.fn().mockResolvedValue(rows) } },
        { provide: BLOB_FETCHER, useValue: {} },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });

    const nodes = await firstValueFrom(
      TestBed.inject(ContentBackendService).queryContent({ limit: 10 })
    );
    const byId = new Map(nodes.map(n => [n.id, n]));

    expect(byId.get('n')?.trustScore).toBe(1);
    expect(byId.get('p')?.trustScore).toBe(0.5);
    expect(byId.get('u')?.trustScore).toBe(0);
    expect(byId.get('x')?.trustScore).toBeUndefined();
    expect(byId.get('o')?.trustScore).toBe(0.25);
    // Tags served by /db/content reach the node untouched.
    expect(byId.get('n')?.tags).toEqual(['a', 'b']);
  });
});

describe('ContentBackendService lists', () => {
  it('tells a failed read from an empty answer only where it is asked to', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        {
          provide: ELOHIM_CLIENT,
          useValue: { query: vi.fn().mockRejectedValue(new Error('offline')) },
        },
        { provide: BLOB_FETCHER, useValue: {} },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });
    const service = TestBed.inject(ContentBackendService);
    await expect(firstValueFrom(service.listContent({}))).rejects.toThrow('offline');
    await expect(firstValueFrom(service.queryContent({}))).resolves.toEqual([]);
  });
});

describe('ContentBackendService getContent — held by reach', () => {
  it('raises ContentHeldError on a 403 instead of answering null', async () => {
    // The shape ElohimClient throws (ElohimHttpError: status + raw body); duck-typed here so
    // the spec does not depend on the library's built dist being current.
    const get = vi.fn().mockRejectedValue(
      Object.assign(new Error('HTTP 403'), {
        status: 403,
        body: '{"error":"Authentication required","requiredReach":"private"}',
      })
    );
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        { provide: ELOHIM_CLIENT, useValue: { get } },
        { provide: BLOB_FETCHER, useValue: {} },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });

    const answer = firstValueFrom(
      TestBed.inject(ContentBackendService).getContent('fct-module-01-church-dilemma')
    );
    await expect(answer).rejects.toBeInstanceOf(ContentHeldError);
    await expect(answer).rejects.toMatchObject({
      resourceId: 'fct-module-01-church-dilemma',
      requiredReach: 'private',
    });
  });

  it('still answers null for an outage, so a missing page stays a placeholder', async () => {
    const get = vi
      .fn()
      .mockRejectedValue(
        Object.assign(new Error('HTTP 502'), { status: 502, body: 'bad gateway' })
      );
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        { provide: ELOHIM_CLIENT, useValue: { get } },
        { provide: BLOB_FETCHER, useValue: {} },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });

    const backend = TestBed.inject(ContentBackendService);
    expect(await firstValueFrom(backend.getContent('x'))).toBeNull();

    // The failure is not kept: once the peer is back, asking again finds the record.
    get.mockResolvedValue({ id: 'x', title: 'X', contentType: 'concept', contentBody: 'Text' });
    expect((await firstValueFrom(backend.getContent('x')))?.id).toBe('x');
  });
});

describe('ContentBackendService searchContentView', () => {
  it('searchContentView_returns_the_view_untransformed', async () => {
    // The peer's whole answer: ranking, facets, totals, provenance. A service that mapped it to
    // nodes would drop exactly what the reader is owed — which recipe ranked this, at which lens,
    // over a fold in which state, and what the reach gate withheld.
    const view: ContentSearchView = {
      query: 'watershed',
      rankingKnown: true,
      recipe: {
        name: 'rrf-v2',
        cid: 'bafyreirecipe',
        k: 60,
        orderOnly: true,
        producers: [{ id: 'lexical', method: 'bafyreimeasure' }],
      },
      lens: { level: 'standard', choiceCount: 20, cid: 'bafyreilens', provenance: 'defaulted' },
      selection: '1 of 1 admitted candidates',
      fold: {
        state: 'present',
        value: {
          measure: 'bafyreimeasure',
          state: 'complete',
          attestationCid: 'bafyreiattestation',
          at: 1790000000,
        },
      },
      foldLag: { state: 'present', value: { behind: 0, limit: 200, unit: 'units', within: true } },
      candidates: [
        {
          contentId: 'watershed-keeping',
          title: 'Watershed keeping',
          contentType: 'concept',
          reach: 'commons',
          trust: 'notarized',
          tags: ['water'],
          score: 0.0164,
          producer: 'lexical',
          method: 'bafyreimeasure',
          bestSection: { title: 'head', snippet: 'Swales slow the rain.' },
        },
      ],
      facets: { contentType: [{ value: 'concept', count: 1 }], reach: [], tags: [] },
      omissions: ['1 ranked candidate withheld by the reach gate for an anonymous reader'],
      unresolved: [],
      totalCount: 1,
    };
    const searchContent = vi.fn().mockResolvedValue(view);
    TestBed.configureTestingModule({
      providers: [
        provideZonelessChangeDetection(),
        provideHttpClient(),
        { provide: ELOHIM_CLIENT, useValue: { searchContent } },
        { provide: BLOB_FETCHER, useValue: {} },
        { provide: LAMAD_STORAGE_CLIENT, useValue: {} },
      ],
    });

    const query = { q: 'watershed', lens: 'standard', tags: ['water'] };
    const answer = await firstValueFrom(
      TestBed.inject(ContentBackendService).searchContentView(query)
    );

    expect(searchContent).toHaveBeenCalledWith(query);
    expect(answer).toBe(view);
    // `searchContent` (the node-returning method) is untouched and still its own thing.
    expect(TestBed.inject(ContentBackendService).searchContent).toBeInstanceOf(Function);
  });
});
