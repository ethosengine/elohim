/**
 * What signing in does to a person, with the real services joined together. Each
 * of these was broken while every service passed its own spec against mocks.
 */
import { HttpClient, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  ActivatedRoute,
  Router,
  provideRouter,
  type ActivatedRouteSnapshot,
  type RouterStateSnapshot,
  type UrlTree,
} from '@angular/router';

import { firstValueFrom, of } from 'rxjs';

import { vi } from 'vitest';

import { AgentService } from '@app/elohim/services/agent.service';
import { DataLoaderService } from '@app/elohim/services/data-loader.service';
import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import {
  SIGN_IN_KEEPER,
  signedWritesInterceptor,
  signInRefusedInterceptor,
} from '@elohim/identity';

import { LoginComponent } from '../components/login/login.component';
import { identityGuard } from '../guards/identity.guard';
import { IDENTITY_API } from '../interfaces/identity.interface';
import { VISITOR_MASTERY } from '../interfaces/visitor-mastery.interface';

import { AuthService } from './auth.service';
import { DoorwayRegistryService } from './doorway-registry.service';
import { IdentityApiService } from './identity-api.service';
import { SessionHumanService } from './session-human.service';
import { SessionMigrationService } from './session-migration.service';

const HOUR = 3600_000;
const ME = '/api/v1/identity/me';

describe('signing in', () => {
  let http: HttpTestingController;
  let nav: { navigate: ReturnType<typeof vi.fn> };

  const signIn = (humanId = 'human-adam') =>
    TestBed.inject(AuthService).setAuthFromResult({
      success: true,
      token: `token-of-${humanId}`,
      humanId,
      agentPubKey: `key-of-${humanId}`,
      expiresAt: Date.now() + HOUR,
      identifier: 'adam@localhost',
    });

  /** Time for queued promises and browser-cache requests to finish. */
  const settle = async () => new Promise(resolve => setTimeout(resolve, 20));

  const progress = (agentId: string, pathId: string, steps: number[], contentIds?: string[]) => ({
    agentId,
    pathId,
    currentStepIndex: steps.length,
    completedStepIndices: steps,
    startedAt: '2026-01-01T00:00:00Z',
    lastActivityAt: '2026-01-01T00:00:00Z',
    stepAffinity: {},
    stepNotes: {},
    reflectionResponses: {},
    attestationsEarned: [],
    completedContentIds: contentIds,
  });
  const keep = (record: ReturnType<typeof progress>) =>
    localStorage.setItem(
      `lamad-progress-${record.agentId}-${record.pathId}`,
      JSON.stringify(record)
    );
  const shown = async () =>
    Object.fromEntries(
      (await firstValueFrom(TestBed.inject(AgentService).getAgentProgress())).map(p => [
        p.pathId,
        p.completedStepIndices.length,
      ])
    );

  beforeEach(() => {
    localStorage.clear();
    vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: false,
      status: 401,
      text: async () => '{"error":"Invalid token"}',
    } as Response);
    nav = { navigate: vi.fn() };
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        provideHttpClient(withInterceptors([signInRefusedInterceptor, signedWritesInterceptor])),
        provideHttpClientTesting(),
        { provide: SIGN_IN_KEEPER, useExisting: AuthService },
        { provide: IDENTITY_API, useExisting: IdentityApiService },
        { provide: EprNavService, useValue: nav },
        { provide: ActivatedRoute, useValue: { queryParams: of({ returnUrl: '/account' }) } },
        {
          provide: HolochainClientService,
          useValue: {
            isConnected: signal(false),
            callZome: vi.fn(),
            getDisplayInfo: () => ({ appUrl: null }),
          },
        },
        {
          provide: DoorwayRegistryService,
          useValue: {
            selected: signal(null),
            selectedUrl: signal(null),
            hasSelection: signal(false),
          },
        },
        {
          provide: DataLoaderService,
          useValue: { getLocalProgress: () => null, getAgentProgress: () => of(null) },
        },
        {
          provide: VISITOR_MASTERY,
          useValue: { migrateToBackend: async () => ({ success: true, migrated: 0 }) },
        },
      ],
    });
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    localStorage.clear();
  });

  describe('and leaving the tab open until the sign-in has run out', () => {
    it('sends the person to sign in, and the sign-in page does not send them back', () => {
      vi.useFakeTimers();
      TestBed.inject(SessionMigrationService);
      signIn();
      TestBed.tick();
      vi.setSystemTime(Date.now() + 2 * HOUR);

      const answer = TestBed.runInInjectionContext(() =>
        identityGuard({} as ActivatedRouteSnapshot, { url: '/account' } as RouterStateSnapshot)
      );
      expect(TestBed.inject(Router).serializeUrl(answer as UrlTree)).toBe(
        '/identity/login?returnUrl=%2Faccount'
      );

      TestBed.createComponent(LoginComponent).detectChanges();
      expect(nav.navigate).not.toHaveBeenCalled();
    });

    it('has ended by the time a page hears that its request was refused', async () => {
      signIn();
      const auth = TestBed.inject(AuthService);
      const asked = firstValueFrom(
        TestBed.inject(HttpClient).get('/api/v1/account', {
          headers: { Authorization: `Bearer ${auth.token()}` },
        })
      ).catch((error: { status: number }) => [error.status, auth.isAuthenticated()]);

      http.expectOne('/api/v1/account').flush({}, { status: 401, statusText: 'Unauthorized' });

      await expect(asked).resolves.toEqual([401, false]);
    });
  });

  describe('and then changing something', () => {
    const sentAs = () => {
      TestBed.inject(HttpClient).post('/api/v1/presences', {}).subscribe();
      const { request } = http.expectOne('/api/v1/presences');
      return request.headers.get('Authorization');
    };

    it('sends the change as that person, and as nobody once they are signed out', () => {
      vi.useFakeTimers();
      expect(sentAs()).toBeNull();
      signIn('human-adam');
      expect(sentAs()).toBe('Bearer token-of-human-adam');
      signIn('human-susan');
      expect(sentAs()).toBe('Bearer token-of-human-susan');
      vi.setSystemTime(Date.now() + 2 * HOUR);
      expect(sentAs()).toBeNull();
    });
  });

  describe('after learning as a visitor', () => {
    it('keeps what was learned, as the signed-in person’s own', async () => {
      const visitor = TestBed.inject(SessionHumanService).getSessionId();
      keep(progress(visitor, 'new-path', [0, 1, 2, 3, 4]));
      keep(progress(visitor, 'known-path', [0]));
      keep(progress('human-adam', 'known-path', [0, 1, 2]));
      keep(progress(visitor, '__global__', [], ['lesson-1']));
      keep(progress('human-adam', '__global__', [], ['lesson-2']));
      const affinityKey = TestBed.inject(SessionHumanService).getAffinityStorageKey();
      localStorage.setItem(affinityKey, '{"affinity":{"lesson-1":0.8}}');
      signIn();

      const result = await TestBed.inject(SessionMigrationService).applySessionToProfile();

      expect(result.success).toBe(true);
      await expect(shown()).resolves.toMatchObject({ 'new-path': 5, 'known-path': 3 });
      const everywhere = localStorage.getItem('lamad-progress-human-adam-__global__') ?? '';
      expect(JSON.parse(everywhere).completedContentIds).toEqual(['lesson-2', 'lesson-1']);
      const sessions = TestBed.inject(SessionHumanService);
      expect(localStorage.getItem(sessions.getAffinityStorageKey())).toContain('lesson-1');
    });

    it('brings what only the browser cache holds, and leaves no copy for the next person', async () => {
      const visitor = TestBed.inject(SessionHumanService).getSessionId();
      const cache = await openCache();
      await done(
        cache
          .transaction('metadata', 'readwrite')
          .objectStore('metadata')
          .put(progress(visitor, 'cached-path', [0, 1]), `progress-${visitor}-cached-path`)
      );
      signIn();

      await TestBed.inject(SessionMigrationService).applySessionToProfile();

      await expect(shown()).resolves.toEqual({ 'cached-path': 2 });
      const left = await done(cache.transaction('metadata').objectStore('metadata').getAllKeys());
      cache.close();
      expect(left).toEqual([]);
    });

    it('loses nothing when the records cannot be written', async () => {
      const visitor = TestBed.inject(SessionHumanService).getSessionId();
      keep(progress(visitor, 'new-path', [0, 1, 2]));
      signIn();
      const write = Storage.prototype.setItem;
      vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, k, v) {
        if (k.startsWith('lamad-progress-')) throw new DOMException('full', 'QuotaExceededError');
        write.call(this, k, v);
      });

      const result = await TestBed.inject(SessionMigrationService).applySessionToProfile();

      expect(result.success).toBe(false);
      await expect(shown()).resolves.toEqual({ 'new-path': 3 });
    });
  });

  describe('with a bio written as a visitor', () => {
    const adam = (bio: string | null) => ({
      id: 'human-adam',
      displayName: 'adam',
      bio,
      affinities: [],
      profileReach: 'public',
      createdAt: '2026-01-01',
      updatedAt: '2026-01-01',
    });

    it.each([
      ['keeps the bio on the account, however late it arrives', 200, adam('a gardener'), []],
      ['changes nothing when the account cannot be read', 502, {}, []],
      ['fills in an account that has none', 200, adam(null), ['just browsing']],
    ])('%s', async (_what, status, body, sent) => {
      const sessions = TestBed.inject(SessionHumanService);
      sessions.setBio('just browsing');
      const carried = TestBed.inject(SessionMigrationService);
      signIn();
      TestBed.tick();
      const applying = carried.applySessionToProfile('adam@localhost');
      await settle();

      expect(http.match(r => r.method === 'PUT')).toEqual([]);
      http.match(ME).forEach(r => r.flush(body, { status, statusText: 'Answer' }));
      await settle();
      const puts = http.match(r => r.method === 'PUT');
      expect(puts.map(r => (r.request.body as { bio?: string }).bio)).toEqual(sent);
      puts.forEach(r => r.flush(adam('just browsing')));

      expect((await applying).success).toBe(status === 200);
      // Kept for another try only when it could not be placed.
      expect(sessions.getSession()?.bio).toBe(status === 200 ? undefined : 'just browsing');
    });
  });
});

async function done<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(new Error(String(request.error)));
  });
}

/** The cache as IndexedDBCacheService creates it. */
async function openCache(): Promise<IDBDatabase> {
  const request = indexedDB.open('elohim-cache', 1);
  request.onupgradeneeded = () => {
    for (const store of ['content', 'paths', 'metadata']) request.result.createObjectStore(store);
  };
  return done(request);
}
