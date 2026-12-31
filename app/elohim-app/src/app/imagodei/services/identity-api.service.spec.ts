/**
 * IdentityApiService — the credential contract for `/api/v1/identity/me`.
 *
 * `/api/v1/identity/*` is identity-scoped: the doorway resolves the caller from
 * the bearer's claims and tells storage who is asking (`X-Agent-Cid`). A
 * credential-less request is anonymous by construction and storage answers 401
 * — which the browser logs as a console error on every page load. These tests
 * pin both halves:
 * a signed-in human's request CARRIES the bearer, and an anonymous one is never
 * sent at all.
 */
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { AuthService } from './auth.service';
import { IdentityApiService } from './identity-api.service';

const IDENTITY_ME = '/api/v1/identity/me';

describe('IdentityApiService', () => {
  let service: IdentityApiService;
  let httpMock: HttpTestingController;

  const configure = (token: string | null): void => {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        IdentityApiService,
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: AuthService, useValue: { token: signal(token) } },
      ],
    });
    service = TestBed.inject(IdentityApiService);
    httpMock = TestBed.inject(HttpTestingController);
  };

  afterEach(() => {
    httpMock.verify();
  });

  it('presents the session bearer when a human is signed in', async () => {
    configure('jwt-abc');

    const pending = service.getMyHuman();
    const req = httpMock.expectOne(IDENTITY_ME);

    expect(req.request.headers.get('Authorization')).toBe('Bearer jwt-abc');

    req.flush({
      id: 'human-matthew-manager',
      agentPubKey: 'uhCAkIaML',
      displayName: 'Matthew',
      bio: null,
      affinities: [],
      profileReach: 'commons',
      location: null,
      hAppId: 'elohim',
      createdAt: '2026-09-13T00:00:00Z',
      updatedAt: '2026-09-13T00:00:00Z',
    });

    const result = await pending;
    expect(result?.human.id).toBe('human-matthew-manager');
  });

  it('asks as the person this page holds, not one another tab has stored', async () => {
    localStorage.setItem('elohim-auth-token', 'token-of-eve');
    configure('token-of-adam');

    const pending = service.updateHuman({ bio: 'I am Adam' });
    const req = httpMock.expectOne(IDENTITY_ME);
    expect(req.request.headers.get('Authorization')).toBe('Bearer token-of-adam');

    req.flush({ id: 'human-adam', displayName: 'Adam' });
    await pending;
    localStorage.removeItem('elohim-auth-token');
  });

  it('asks nobody "who am I" without a session — no request, no guaranteed 401', async () => {
    configure(null);

    await expect(service.getMyHuman()).resolves.toBeNull();

    httpMock.expectNone(IDENTITY_ME);
  });

  it('tells "you have no profile yet" apart from "we could not ask"', async () => {
    configure('jwt-abc');

    const absent = service.getMyHuman();
    httpMock.expectOne(IDENTITY_ME).flush({}, { status: 404, statusText: 'Not Found' });
    await expect(absent).resolves.toBeNull();

    const failed = service.getMyHuman();
    httpMock.expectOne(IDENTITY_ME).flush({}, { status: 502, statusText: 'Bad Gateway' });
    await expect(failed).rejects.toMatchObject({ status: 502 });
  });
});
