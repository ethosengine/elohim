import { HttpClient, provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';

import { vi } from 'vitest';

import { SIGN_IN_KEEPER } from './sign-in-refused.interceptor';
import { signedWritesInterceptor } from './signed-writes.interceptor';

describe('signedWritesInterceptor', () => {
  const keeper = {
    signInNow: vi.fn<() => string | null>(),
    signInRefused: vi.fn<(token: string) => Promise<void>>(),
  };
  let client: HttpClient;
  let http: HttpTestingController;

  beforeEach(() => {
    keeper.signInNow.mockReset().mockReturnValue('susans-token');
    keeper.signInRefused.mockReset().mockResolvedValue();
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(withInterceptors([signedWritesInterceptor])),
        provideHttpClientTesting(),
        { provide: SIGN_IN_KEEPER, useValue: keeper },
      ],
    });
    client = TestBed.inject(HttpClient);
    http = TestBed.inject(HttpTestingController);
  });

  const sentWith = (method: string, url: string, headers: Record<string, string> = {}) => {
    client.request(method, url, { body: {}, headers }).subscribe();
    const { request } = http.expectOne(url);
    return request.headers.get('Authorization');
  };

  it.each([
    ['POST', '/api/v1/presences'],
    ['PUT', '/db/content/a'],
    ['PATCH', '/db/content/a'],
    ['DELETE', `${globalThis.location.origin}/db/content/a`],
  ])("sends a signed-in person's %s %s as theirs", (method, url) => {
    expect(sentWith(method, url)).toBe('Bearer susans-token');
  });

  it("leaves a visitor's write as it is", () => {
    keeper.signInNow.mockReturnValue(null);
    expect(sentWith('POST', '/api/v1/presences')).toBeNull();
  });

  it.each([
    ['a read', 'GET', '/db/content/a'],
    ['another origin', 'POST', 'https://elsewhere.example/api/v1/presences'],
    ['another origin without a scheme', 'POST', '//elsewhere.example/api/v1/presences'],
    ['signing in', 'POST', '/auth/login'],
    ['a path that only starts alike', 'POST', '/apiary/x'],
    ['a path that climbs out', 'POST', '/api/../auth/login'],
  ])('keeps the sign-in to itself: %s', (_what, method, url) => {
    expect(sentWith(method, url)).toBeNull();
    expect(keeper.signInNow).not.toHaveBeenCalled();
  });

  it('does not replace what a write already says', () => {
    const own = { Authorization: 'Bearer another' };
    expect(sentWith('POST', '/api/v1/presences', own)).toBe('Bearer another');
  });

  it('tells the keeper when the server refuses the sign-in it attached', async () => {
    const answered = new Promise<number>(resolve => {
      client.post('/api/v1/presences', {}).subscribe({ error: e => resolve(e.status) });
    });
    http.expectOne('/api/v1/presences').flush({}, { status: 401, statusText: 'Unauthorized' });
    await expect(answered).resolves.toBe(401);
    expect(keeper.signInRefused).toHaveBeenCalledWith('susans-token');
  });
});
