/**
 * Authentication Service Tests
 */

import { TestBed } from '@angular/core/testing';
import { AuthService } from './auth.service';
import { DoorwayRegistryService } from './doorway-registry.service';
import {
  type AuthProvider,
  type AuthCredentials,
  type AuthResult,
  type AuthProviderType,
  AUTH_TOKEN_KEY,
  AUTH_PROVIDER_KEY,
  AUTH_EXPIRY_KEY,
  AUTH_IDENTIFIER_KEY,
  AUTH_HUMAN_ID_KEY,
} from '../models/auth.model';
import { vi, Mock } from 'vitest';

describe('AuthService', () => {
  let service: AuthService;
  let mockDoorwayRegistry: any;
  let localStorageMock: { [key: string]: string };

  // Mock provider factory
  const createMockProvider = (
    type: 'password' | 'oauth' = 'password',
    overrides: Partial<AuthProvider> = {}
  ): AuthProvider => ({
    type,
    login: vi.fn().mockReturnValue(
      Promise.resolve({
        success: true,
        token: 'test-token-123',
        humanId: 'human-123',
        agentPubKey: 'agent-pub-key-123',
        expiresAt: Date.now() + 3600000, // 1 hour from now
        identifier: 'test@example.com',
      } as AuthResult)
    ),
    logout: vi.fn().mockReturnValue(Promise.resolve()),
    refreshToken: vi.fn().mockReturnValue(
      Promise.resolve({
        success: true,
        token: 'refreshed-token-789',
        humanId: 'human-123',
        agentPubKey: 'agent-pub-key-123',
        expiresAt: Date.now() + 3600000,
        identifier: 'test@example.com',
      } as AuthResult)
    ),
    ...overrides,
  });

  const signInAs = (name: string, token = `token-of-${name}`): void =>
    service.setAuthFromResult({
      success: true,
      token,
      humanId: `human-${name}`,
      agentPubKey: `key-${name}`,
      expiresAt: Date.now() + 3600_000,
      identifier: `${name}@localhost`,
    });

  beforeEach(() => {
    // Setup localStorage mock using Storage.prototype (works reliably in jsdom/vitest)
    localStorageMock = {};
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(
      (key: string) => localStorageMock[key] ?? null
    );
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation((key: string, value: string) => {
      localStorageMock[key] = value;
    });
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation((key: string) => {
      delete localStorageMock[key];
    });

    // Create mock doorway registry
    mockDoorwayRegistry = {
      selectDoorway: vi.fn(),
      clearSelection: vi.fn(),
      selected: vi.fn().mockReturnValue(null),
      selectedUrl: vi.fn().mockReturnValue(null),
      hasSelection: vi.fn().mockReturnValue(false),
    };

    TestBed.configureTestingModule({
      providers: [AuthService, { provide: DoorwayRegistryService, useValue: mockDoorwayRegistry }],
    });

    service = TestBed.inject(AuthService);
  });

  // ==========================================================================
  // Initial State Tests
  // ==========================================================================

  describe('initial state', () => {
    it('should start not authenticated', () => {
      expect(service.isAuthenticated()).toBe(false);
    });

    it('should start with null token', () => {
      expect(service.token()).toBeNull();
    });

    it('should start with null humanId', () => {
      expect(service.humanId()).toBeNull();
    });

    it('should start with null agentPubKey', () => {
      expect(service.agentPubKey()).toBeNull();
    });

    it('should start not loading', () => {
      expect(service.isLoading()).toBe(false);
    });

    it('should start without error', () => {
      expect(service.error()).toBeNull();
    });

    it('should expose doorway signals from registry', () => {
      expect(service.selectedDoorway).toBeDefined();
      expect(service.doorwayUrl).toBeDefined();
      expect(service.hasDoorway).toBeDefined();
    });
  });

  // ==========================================================================
  // Provider Management Tests
  // ==========================================================================

  describe('provider management', () => {
    it('should register a provider', () => {
      const provider = createMockProvider('password');

      service.registerProvider(provider);

      expect(service.hasProvider('password')).toBe(true);
    });

    it('should retrieve registered provider', () => {
      const provider = createMockProvider('password');

      service.registerProvider(provider);
      const retrieved = service.getProvider('password');

      expect(retrieved).toBe(provider);
    });

    it('should return undefined for unregistered provider', () => {
      const retrieved = service.getProvider('oauth');

      expect(retrieved).toBeUndefined();
    });

    it('should check if provider is registered', () => {
      expect(service.hasProvider('password')).toBe(false);

      const provider = createMockProvider('password');
      service.registerProvider(provider);

      expect(service.hasProvider('password')).toBe(true);
    });

    it('should allow multiple providers', () => {
      const passwordProvider = createMockProvider('password');
      const oauthProvider = createMockProvider('oauth');

      service.registerProvider(passwordProvider);
      service.registerProvider(oauthProvider);

      expect(service.hasProvider('password')).toBe(true);
      expect(service.hasProvider('oauth')).toBe(true);
    });
  });

  // ==========================================================================
  // Login Tests
  // ==========================================================================

  describe('login', () => {
    it('should return error when provider not registered', async () => {
      const credentials: AuthCredentials = {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      };

      const result = await service.login('password', credentials);

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('not registered');
        expect(result.code).toBe('NOT_ENABLED');
      }
    });

    it('should authenticate with valid credentials', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      const credentials: AuthCredentials = {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      };

      const result = await service.login('password', credentials);

      expect(result.success).toBe(true);
      expect(provider.login).toHaveBeenCalledWith(credentials);
      expect(service.isAuthenticated()).toBe(true);
      expect(service.token()).toBe('test-token-123');
      expect(service.humanId()).toBe('human-123');
      expect(service.agentPubKey()).toBe('agent-pub-key-123');
      expect(service.identifier()).toBe('test@example.com');
    });

    it('should set loading state during login', async () => {
      const provider = createMockProvider('password', {
        login: vi.fn().mockImplementation(() => {
          expect(service.isLoading()).toBe(true);
          return Promise.resolve({
            success: true,
            token: 'token',
            humanId: 'id',
            agentPubKey: 'key',
            expiresAt: Date.now() + 3600000,
            identifier: 'test@example.com',
          });
        }),
      });
      service.registerProvider(provider);

      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(service.isLoading()).toBe(false);
    });

    it('should handle login failure', async () => {
      const provider = createMockProvider('password', {
        login: vi
          .fn()
          .mockReturnValue(Promise.resolve({ success: false, error: 'Invalid credentials' })),
      });
      service.registerProvider(provider);

      const result = await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'wrong',
      });

      expect(result.success).toBe(false);
      expect(service.isAuthenticated()).toBe(false);
      expect(service.error()).toBe('Invalid credentials');
    });

    it('should handle login network error', async () => {
      const provider = createMockProvider('password', {
        login: vi.fn().mockReturnValue(Promise.reject(new Error('Network error'))),
      });
      service.registerProvider(provider);

      const result = await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toBe('Network error');
        expect(result.code).toBe('NETWORK_ERROR');
      }
      expect(service.error()).toBe('Network error');
    });

    it('should persist auth to localStorage on successful login', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(Storage.prototype.setItem).toHaveBeenCalledWith(AUTH_TOKEN_KEY, 'test-token-123');
      expect(Storage.prototype.setItem).toHaveBeenCalledWith(AUTH_PROVIDER_KEY, 'password');
      expect(Storage.prototype.setItem).toHaveBeenCalledWith(
        AUTH_IDENTIFIER_KEY,
        'test@example.com'
      );
    });
  });

  // AuthService has no `register`. Registration is the doorway portal's — the
  // app asks for it with OAuth prompt=create and only ever receives the session
  // that comes back — so there is no registration surface here to test.

  // ==========================================================================
  // Logout Tests
  // ==========================================================================

  describe('logout', () => {
    beforeEach(() => {
      vi.spyOn(globalThis, 'fetch').mockResolvedValue({
        ok: true,
        json: async () => ({ success: true }),
      } as Response);
    });

    afterEach(() => vi.restoreAllMocks());

    it('clears the doorway display projection with the current bearer before local reset', async () => {
      service.registerProvider(createMockProvider());
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'pw',
      });
      const fetchSpy = vi.mocked(globalThis.fetch);
      await service.logout();
      const [url, init] = fetchSpy.mock.calls[0] as [RequestInfo | URL, RequestInit];
      expect(String(url)).toBe('http://localhost:8888/auth/logout');
      expect(init.method).toBe('POST');
      expect((init.headers as Record<string, string>)['Authorization']).toBe(
        'Bearer test-token-123'
      );
      expect(service.isAuthenticated()).toBe(false);
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBeUndefined();
    });

    it('clears local session even when the doorway logout request fails', async () => {
      service.registerProvider(createMockProvider());
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'pw',
      });
      vi.mocked(globalThis.fetch).mockRejectedValue(new Error('doorway offline'));
      await expect(service.logout()).resolves.toBeUndefined();
      expect(service.isAuthenticated()).toBe(false);
      expect(service.token()).toBeNull();
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBeUndefined();
      expect(localStorageMock[AUTH_PROVIDER_KEY]).toBeUndefined();
    });

    it('forgets the sign-in on this device without waiting for the doorway', () => {
      vi.mocked(globalThis.fetch).mockReturnValue(new Promise(() => {}));
      signInAs('adam');

      void service.logout();

      expect(service.isAuthenticated()).toBe(false);
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBeUndefined();
      expect(globalThis.fetch).toHaveBeenCalledTimes(1);
    });

    it("signs the person out of the doorway's own pages at this address too", async () => {
      signInAs('adam');
      localStorageMock['doorway_auth_token'] = 'token-of-adam';

      await service.logout();

      expect(localStorageMock['doorway_auth_token']).toBeUndefined();
    });

    it('leaves the next sign-in alone when the doorway answers the sign-out late', async () => {
      let answer!: (value: Response) => void;
      vi.mocked(globalThis.fetch).mockReturnValue(new Promise(resolve => (answer = resolve)));
      signInAs('adam');
      await service.logout();
      signInAs('eve');

      answer({ ok: true, json: async () => ({ success: true }) } as Response);
      await new Promise(resolve => setTimeout(resolve));

      expect(localStorageMock[AUTH_TOKEN_KEY]).toBe('token-of-eve');
    });

    it('should clear authentication state', async () => {
      // First login
      const provider = createMockProvider('password');
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(service.isAuthenticated()).toBe(true);

      // Then logout
      await service.logout();

      expect(service.isAuthenticated()).toBe(false);
      expect(service.token()).toBeNull();
      expect(service.humanId()).toBeNull();
      expect(service.agentPubKey()).toBeNull();
      expect(service.identifier()).toBeNull();
    });

    it('should call provider logout', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      await service.logout();

      expect(provider.logout).toHaveBeenCalled();
    });

    it('should clear localStorage on logout', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      await service.logout();

      expect(Storage.prototype.removeItem).toHaveBeenCalledWith(AUTH_TOKEN_KEY);
      expect(Storage.prototype.removeItem).toHaveBeenCalledWith(AUTH_PROVIDER_KEY);
      expect(Storage.prototype.removeItem).toHaveBeenCalledWith(AUTH_EXPIRY_KEY);
      expect(Storage.prototype.removeItem).toHaveBeenCalledWith(AUTH_IDENTIFIER_KEY);
    });

    it('should handle provider logout error gracefully', async () => {
      const provider = createMockProvider('password', {
        logout: vi.fn().mockReturnValue(Promise.reject(new Error('Logout failed'))),
      });
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      // Should not throw, just warn
      await expect(service.logout()).resolves.toBeUndefined();
      expect(service.isAuthenticated()).toBe(false);
    });
  });

  // ==========================================================================
  // Token Refresh Tests
  // ==========================================================================

  describe('refreshToken', () => {
    // Refresh walking is delegated to @elohim/identity's DoorwaySessionClient
    // (POST /auth/refresh with the stored bearer), with or without a registered
    // provider. Restore spies so per-test fetch mocks don't leak.
    afterEach(() => {
      vi.restoreAllMocks();
    });

    const loginFirst = async (provider: AuthProvider) => {
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });
    };

    it('should return error when not authenticated', async () => {
      const result = await service.refreshToken();

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('No active session');
        expect(result.code).toBe('TOKEN_EXPIRED');
      }
    });

    it('should refresh the token through the doorway session client', async () => {
      const provider = createMockProvider('password');
      await loginFirst(provider);

      const wireExpiry = Math.floor(Date.now() / 1000) + 3600;
      const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
        ok: true,
        json: () =>
          Promise.resolve({
            token: 'refreshed-token-789',
            humanId: 'human-123',
            agentPubKey: 'agent-pub-key-123',
            identifier: 'test@example.com',
            expiresAt: wireExpiry,
          }),
      } as Response);

      const result = await service.refreshToken();

      expect(result.success).toBe(true);
      expect(service.token()).toBe('refreshed-token-789');
      // Walking is the client's job, never the provider's
      expect(provider.refreshToken).not.toHaveBeenCalled();

      // Wire contract: POST /auth/refresh with the stored bearer token
      const [url, init] = fetchSpy.mock.calls[0] as [RequestInfo | URL, RequestInit];
      expect(String(url)).toBe('http://localhost:8888/auth/refresh');
      expect(init.method).toBe('POST');
      expect((init.headers as Record<string, string>)['Authorization']).toBe(
        'Bearer test-token-123'
      );
    });

    it('should map doorway error envelopes onto the auth result contract', async () => {
      await loginFirst(createMockProvider('password'));

      vi.spyOn(globalThis, 'fetch').mockResolvedValue({
        ok: false,
        status: 401,
        text: () =>
          Promise.resolve(
            JSON.stringify({ error: 'Token expired or invalid', code: 'INVALID_CREDENTIALS' })
          ),
      } as Response);

      const result = await service.refreshToken();

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toBe('Token expired or invalid');
        expect(result.code).toBe('INVALID_CREDENTIALS');
      }
    });

    it('should handle refresh failure', async () => {
      await loginFirst(createMockProvider('password'));

      vi.spyOn(globalThis, 'fetch').mockRejectedValue(new Error('Refresh token expired'));

      const result = await service.refreshToken();

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toBe('Refresh token expired');
        expect(result.code).toBe('NETWORK_ERROR');
      }
    });
  });

  // ==========================================================================
  // The end of a sign-in
  // ==========================================================================

  describe('when a sign-in runs out', () => {
    const HOUR = 3600_000;
    let doorway: Mock;

    const signIn = (token = 'adams-token') =>
      service.setAuthFromResult({
        success: true,
        token,
        humanId: 'human-adam',
        agentPubKey: 'key-adam',
        expiresAt: Date.now() + HOUR,
        identifier: 'adam@localhost',
      });
    const refuses = { ok: false, status: 401, text: async () => '{"error":"Invalid token"}' };
    const renews = (token: string) => ({
      ok: true,
      json: async () => ({
        token,
        humanId: 'human-adam',
        agentPubKey: 'key-adam',
        identifier: 'adam@localhost',
        expiresAt: Math.floor((Date.now() + HOUR) / 1000),
      }),
    });

    beforeEach(() => {
      vi.useFakeTimers();
      doorway = vi.fn().mockResolvedValue(refuses);
      vi.spyOn(globalThis, 'fetch').mockImplementation(doorway);
    });

    afterEach(() => {
      vi.useRealTimers();
      vi.restoreAllMocks();
    });

    it('stays signed in for as long as the doorway renews it', async () => {
      doorway.mockImplementation(async () => renews(`renewed-at-${Date.now()}`));
      signIn();

      await vi.advanceTimersByTimeAsync(5 * HOUR);

      expect(service.isAuthenticated()).toBe(true);
      expect(service.token()).toMatch(/^renewed-at-/);
    });

    it('asks again when the doorway did not answer', async () => {
      doorway.mockRejectedValueOnce(new TypeError('offline')).mockImplementation(async () => {
        return renews('renewed');
      });
      signIn();

      await vi.advanceTimersByTimeAsync(HOUR);

      expect(service.token()).toBe('renewed');
    });

    it('ends by itself when the doorway did not renew it', async () => {
      signIn();

      await vi.advanceTimersByTimeAsync(HOUR);

      expect(service.isAuthenticated()).toBe(false);
      expect(service.token()).toBeNull();
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBeUndefined();
    });

    it('is over on waking, though no timer ran while the device slept', () => {
      signIn();
      vi.setSystemTime(Date.now() + 2 * HOUR);

      expect(service.stillSignedIn()).toBe(false);
      expect(service.isAuthenticated()).toBe(false);
    });

    it('takes up the newer sign-in another tab has stored', () => {
      signIn();
      vi.setSystemTime(Date.now() + 2 * HOUR);
      localStorageMock[AUTH_TOKEN_KEY] = 'from-another-tab';
      localStorageMock[AUTH_EXPIRY_KEY] = String(Date.now() + HOUR);

      expect(service.stillSignedIn()).toBe(true);
      expect(service.token()).toBe('from-another-tab');
    });

    it('ends when a server refuses it and the doorway will not renew it', async () => {
      signIn();

      await service.signInRefused('adams-token');

      expect(service.stillSignedIn()).toBe(false);
      expect(service.restoreSession()).toBe(false);
    });

    it('survives one server that does not know it, when the doorway renews it', async () => {
      doorway.mockResolvedValue(renews('renewed'));
      signIn();

      await service.signInRefused('adams-token');
      // A page that keeps being refused must not make the doorway renew for ever.
      await service.signInRefused('renewed');

      expect(service.token()).toBe('renewed');
      expect(doorway).toHaveBeenCalledTimes(1);
    });

    it('stays signed in when a server refuses it and the doorway does not answer', async () => {
      doorway.mockRejectedValue(new TypeError('offline'));
      signIn();

      await service.signInRefused('adams-token');

      expect(service.stillSignedIn()).toBe(true);
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBe('adams-token');
    });

    it('ignores a late refusal of a sign-in that is no longer the current one', async () => {
      signIn('current');

      await service.signInRefused('an-older-one');

      expect(service.token()).toBe('current');
      expect(doorway).not.toHaveBeenCalled();
    });

    it('does not sign a person back in who signed out while it was being renewed', async () => {
      signIn();
      let answer!: (value: unknown) => void;
      doorway.mockReturnValueOnce(new Promise(resolve => (answer = resolve)));
      const renewal = service.refreshToken();

      await service.logout();
      answer(renews('too-late'));
      await renewal;

      expect(service.isAuthenticated()).toBe(false);
      expect(localStorageMock[AUTH_TOKEN_KEY]).toBeUndefined();
    });
  });

  describe('when another tab changes who is signed in', () => {
    const tellTabs = (): boolean => globalThis.dispatchEvent(new StorageEvent('storage'));

    it('takes up the person who signed in there', () => {
      signInAs('adam');
      localStorageMock[AUTH_TOKEN_KEY] = 'token-of-eve';
      localStorageMock[AUTH_HUMAN_ID_KEY] = 'human-eve';

      tellTabs();

      expect(service.token()).toBe('token-of-eve');
      expect(service.humanId()).toBe('human-eve');
    });

    it('signs out here when they signed out there', () => {
      signInAs('adam');
      localStorageMock = {};

      tellTabs();

      expect(service.isAuthenticated()).toBe(false);
      expect(service.token()).toBeNull();
    });

    it('does not clear a sign-in the other tab is still writing', () => {
      localStorageMock[AUTH_TOKEN_KEY] = 'token-of-eve';

      tellTabs();

      expect(localStorageMock[AUTH_TOKEN_KEY]).toBe('token-of-eve');
      expect(service.isAuthenticated()).toBe(false);
    });
  });

  it('knows which doorway issued the sign-in, whichever one is selected', () => {
    const claims = btoa(JSON.stringify({ doorway_url: 'https://a.example' }));
    signInAs('adam', `head.${claims}.signature`);
    mockDoorwayRegistry.selectedUrl.mockReturnValue('https://b.example');

    expect(service.wasIssuedBy('https://a.example/')).toBe(true);
    expect(service.wasIssuedBy('https://b.example')).toBe(false);

    signInAs('adam', 'names-nobody');
    expect(service.wasIssuedBy('https://a.example')).toBe(false);
  });

  // ==========================================================================
  // Session Restoration Tests
  // ==========================================================================

  describe('restoreSession', () => {
    it('should return false when no stored session', () => {
      const result = service.restoreSession();

      expect(result).toBe(false);
      expect(service.isAuthenticated()).toBe(false);
    });

    it('should restore session from localStorage', () => {
      const futureExpiry = Date.now() + 3600000; // 1 hour from now
      localStorageMock[AUTH_TOKEN_KEY] = 'stored-token';
      localStorageMock[AUTH_PROVIDER_KEY] = 'password';
      localStorageMock[AUTH_EXPIRY_KEY] = String(futureExpiry);
      localStorageMock[AUTH_IDENTIFIER_KEY] = 'stored@example.com';

      const result = service.restoreSession();

      expect(result).toBe(true);
      expect(service.isAuthenticated()).toBe(true);
      expect(service.token()).toBe('stored-token');
      expect(service.identifier()).toBe('stored@example.com');
      expect(service.provider()).toBe('password');
    });

    it('should not restore expired session', () => {
      const pastExpiry = Date.now() - 3600000; // 1 hour ago
      localStorageMock[AUTH_TOKEN_KEY] = 'expired-token';
      localStorageMock[AUTH_PROVIDER_KEY] = 'password';
      localStorageMock[AUTH_EXPIRY_KEY] = String(pastExpiry);

      const result = service.restoreSession();

      expect(result).toBe(false);
      expect(service.isAuthenticated()).toBe(false);
      expect(Storage.prototype.removeItem).toHaveBeenCalledWith(AUTH_TOKEN_KEY);
    });

    it('should return false when token missing', () => {
      localStorageMock[AUTH_PROVIDER_KEY] = 'password';
      localStorageMock[AUTH_EXPIRY_KEY] = String(Date.now() + 3600000);

      const result = service.restoreSession();

      expect(result).toBe(false);
    });

    it('should return false when provider missing', () => {
      localStorageMock[AUTH_TOKEN_KEY] = 'stored-token';
      localStorageMock[AUTH_EXPIRY_KEY] = String(Date.now() + 3600000);

      const result = service.restoreSession();

      expect(result).toBe(false);
    });
  });

  // ==========================================================================
  // hasStoredSession Tests
  // ==========================================================================

  describe('hasStoredSession', () => {
    it('should return false when no session stored', () => {
      expect(service.hasStoredSession()).toBe(false);
    });

    it('should return true when token is stored', () => {
      localStorageMock[AUTH_TOKEN_KEY] = 'some-token';

      expect(service.hasStoredSession()).toBe(true);
    });
  });

  // ==========================================================================
  // setAuthFromResult Tests
  // ==========================================================================

  describe('setAuthFromResult', () => {
    it('should set auth state from successful result', () => {
      const result: AuthResult = {
        success: true,
        token: 'external-token',
        humanId: 'human-ext',
        agentPubKey: 'agent-ext',
        expiresAt: Date.now() + 3600000,
        identifier: 'external@example.com',
      };

      service.setAuthFromResult(result);

      expect(service.isAuthenticated()).toBe(true);
      expect(service.token()).toBe('external-token');
      expect(service.humanId()).toBe('human-ext');
      expect(service.provider()).toBe('oauth'); // default provider type
    });

    it('should set error from failed result', () => {
      const result: AuthResult = {
        success: false,
        error: 'OAuth callback failed',
      };

      service.setAuthFromResult(result);

      expect(service.isAuthenticated()).toBe(false);
      expect(service.error()).toBe('OAuth callback failed');
    });

    it('should use specified provider type', () => {
      const result: AuthResult = {
        success: true,
        token: 'external-token',
        humanId: 'human-ext',
        agentPubKey: 'agent-ext',
        expiresAt: Date.now() + 3600000,
        identifier: 'external@example.com',
      };

      service.setAuthFromResult(result, 'password');

      expect(service.provider()).toBe('password');
    });
  });

  // ==========================================================================
  // setTauriSession Tests
  // ==========================================================================

  describe('setTauriSession', () => {
    it('should set Tauri session without token', () => {
      service.setTauriSession({
        humanId: 'tauri-human',
        agentPubKey: 'tauri-agent',
        doorwayUrl: 'http://localhost:8888',
        identifier: 'tauri@local',
      });

      expect(service.isAuthenticated()).toBe(true);
      expect(service.humanId()).toBe('tauri-human');
      expect(service.agentPubKey()).toBe('tauri-agent');
      expect(service.identifier()).toBe('tauri@local');
      expect(service.token()).toBeNull(); // Tauri sessions don't use JWT
      expect(service.provider()).toBe('tauri');
    });
  });

  // ==========================================================================
  // clearError Tests
  // ==========================================================================

  describe('clearError', () => {
    it('should clear error state', async () => {
      // Create an error
      const provider = createMockProvider('password', {
        login: vi.fn().mockReturnValue(Promise.resolve({ success: false, error: 'Test error' })),
      });
      service.registerProvider(provider);
      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'wrong',
      });

      expect(service.error()).toBe('Test error');

      service.clearError();

      expect(service.error()).toBeNull();
    });
  });

  // ==========================================================================
  // Signal and Computed Property Tests
  // ==========================================================================

  describe('signals and computed properties', () => {
    it('should expose auth signal as readonly', () => {
      const authSignal = service.auth;
      expect(authSignal).toBeDefined();
      // Verify it's readable
      const authState = authSignal();
      expect(authState).toBeDefined();
      expect(authState.isAuthenticated).toBe(false);
    });

    it('should expose isAuthenticated computed signal', () => {
      expect(service.isAuthenticated()).toBe(false);
    });

    it('should expose token computed signal', () => {
      expect(service.token()).toBeNull();
    });

    it('should expose humanId computed signal', () => {
      expect(service.humanId()).toBeNull();
    });

    it('should expose agentPubKey computed signal', () => {
      expect(service.agentPubKey()).toBeNull();
    });

    it('should expose identifier computed signal', () => {
      expect(service.identifier()).toBeNull();
    });

    it('should expose provider computed signal', () => {
      expect(service.provider()).toBeNull();
    });

    it('should expose isLoading computed signal', () => {
      expect(service.isLoading()).toBe(false);
    });

    it('should expose error computed signal', () => {
      expect(service.error()).toBeNull();
    });

    it('should expose expiresAt computed signal', () => {
      expect(service.expiresAt()).toBeNull();
    });

    it('should expose doorway signals from registry', () => {
      expect(service.selectedDoorway).toBeDefined();
      expect(service.doorwayUrl).toBeDefined();
      expect(service.hasDoorway).toBeDefined();
    });
  });

  // ==========================================================================
  // Method Existence Tests
  // ==========================================================================

  describe('method existence', () => {
    it('should have registerProvider method', () => {
      expect(typeof service.registerProvider).toBe('function');
    });

    it('should have getProvider method', () => {
      expect(typeof service.getProvider).toBe('function');
    });

    it('should have hasProvider method', () => {
      expect(typeof service.hasProvider).toBe('function');
    });

    it('should have login method', () => {
      expect(typeof service.login).toBe('function');
    });

    it('should have NO register method — apps do not register humans', () => {
      expect((service as unknown as Record<string, unknown>)['register']).toBeUndefined();
    });

    it('should have logout method', () => {
      expect(typeof service.logout).toBe('function');
    });

    it('should have refreshToken method', () => {
      expect(typeof service.refreshToken).toBe('function');
    });

    it('should have restoreSession method', () => {
      expect(typeof service.restoreSession).toBe('function');
    });

    it('should have hasStoredSession method', () => {
      expect(typeof service.hasStoredSession).toBe('function');
    });

    it('should have clearError method', () => {
      expect(typeof service.clearError).toBe('function');
    });

    it('should have setAuthFromResult method', () => {
      expect(typeof service.setAuthFromResult).toBe('function');
    });

    it('should have setTauriSession method', () => {
      expect(typeof service.setTauriSession).toBe('function');
    });
  });

  // ==========================================================================
  // Observable/Signal Return Type Tests
  // ==========================================================================

  describe('return type verification', () => {
    it('login should return Promise<AuthResult>', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      const result = await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(result).toBeDefined();
      expect(typeof result === 'object').toBe(true);
      expect('success' in result).toBe(true);
    });

    it('logout should return Promise<void>', async () => {
      const logoutPromise = service.logout();
      expect(typeof logoutPromise.then).toBe('function');
      await logoutPromise;
    });

    it('refreshToken should return Promise<AuthResult>', async () => {
      const result = await service.refreshToken();
      expect(result).toBeDefined();
      expect(typeof result === 'object').toBe(true);
      expect('success' in result).toBe(true);
    });

    it('restoreSession should return boolean', () => {
      const result = service.restoreSession();
      expect(typeof result === 'boolean').toBe(true);
    });

    it('hasStoredSession should return boolean', () => {
      const result = service.hasStoredSession();
      expect(typeof result === 'boolean').toBe(true);
    });

    it('clearError should return undefined', () => {
      const result = service.clearError();
      expect(result).toBeUndefined();
    });

    it('setAuthFromResult should return undefined', () => {
      const result = service.setAuthFromResult({
        success: false,
        error: 'test',
      });
      expect(result).toBeUndefined();
    });

    it('setTauriSession should return undefined', () => {
      const result = service.setTauriSession({
        humanId: 'test',
        agentPubKey: 'test',
        doorwayUrl: 'http://test',
        identifier: 'test',
      });
      expect(result).toBeUndefined();
    });
  });

  // ==========================================================================
  // Input Parameter Tests
  // ==========================================================================

  describe('input parameter handling', () => {
    it('registerProvider should accept AuthProvider type', () => {
      const provider = createMockProvider('password');
      expect(() => service.registerProvider(provider)).not.toThrow();
    });

    it('getProvider should accept AuthProviderType', () => {
      expect(() => service.getProvider('password')).not.toThrow();
    });

    it('hasProvider should accept AuthProviderType', () => {
      expect(() => service.hasProvider('password')).not.toThrow();
    });

    it('login should accept provider type and credentials', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      const credentials: AuthCredentials = {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      };

      expect(() => service.login('password', credentials)).not.toThrow();
      await service.login('password', credentials);
    });

    it('setAuthFromResult should accept AuthResult with optional provider type', () => {
      const result: AuthResult = {
        success: true,
        token: 'test-token',
        humanId: 'test-human',
        agentPubKey: 'test-agent',
        expiresAt: Date.now() + 3600000,
        identifier: 'test@example.com',
      };

      expect(() => service.setAuthFromResult(result)).not.toThrow();
      expect(() => service.setAuthFromResult(result, 'password')).not.toThrow();
    });

    it('setTauriSession should accept session object with required fields', () => {
      const session = {
        humanId: 'tauri-human',
        agentPubKey: 'tauri-agent',
        doorwayUrl: 'http://localhost:8888',
        identifier: 'tauri@local',
      };

      expect(() => service.setTauriSession(session)).not.toThrow();
    });

    it('setTauriSession should accept session object with optional displayName', () => {
      const session = {
        humanId: 'tauri-human',
        agentPubKey: 'tauri-agent',
        doorwayUrl: 'http://localhost:8888',
        identifier: 'tauri@local',
        displayName: 'Tauri User',
      };

      expect(() => service.setTauriSession(session)).not.toThrow();
    });
  });

  // ==========================================================================
  // State Mutation Tests
  // ==========================================================================

  describe('state mutation and synchronization', () => {
    it('should update all auth signals when state changes', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      // All signals should reflect the new state
      expect(service.isAuthenticated()).toBe(true);
      expect(service.token()).toBeTruthy();
      expect(service.humanId()).toBeTruthy();
      expect(service.agentPubKey()).toBeTruthy();
      expect(service.identifier()).toBe('test@example.com');
      expect(service.provider()).toBe('password');
      expect(service.isLoading()).toBe(false);
      expect(service.error()).toBeNull();
    });

    it('should maintain consistency between individual signals and auth signal', async () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      await service.login('password', {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      const fullAuth = service.auth();
      expect(fullAuth.isAuthenticated).toBe(service.isAuthenticated());
      expect(fullAuth.token).toBe(service.token());
      expect(fullAuth.humanId).toBe(service.humanId());
      expect(fullAuth.agentPubKey).toBe(service.agentPubKey());
      expect(fullAuth.identifier).toBe(service.identifier());
      expect(fullAuth.provider).toBe(service.provider());
      expect(fullAuth.isLoading).toBe(service.isLoading());
      expect(fullAuth.error).toBe(service.error());
    });
  });

  // ==========================================================================
  // Edge Case Tests
  // ==========================================================================

  describe('edge cases and boundary conditions', () => {
    it('should handle provider not registered for all auth operations', async () => {
      const loginResult = await service.login('nonexistent' as AuthProviderType, {
        type: 'password',
        identifier: 'test@example.com',
        password: 'password123',
      });

      expect(loginResult.success).toBe(false);
      if (!loginResult.success) {
        expect(loginResult.code).toBe('NOT_ENABLED');
      }
    });

    it('should handle empty localStorage gracefully', () => {
      // localStorage should already be empty from setup
      const hasSession = service.hasStoredSession();
      expect(hasSession).toBe(false);
    });

    it('should preserve provider instance after registration', () => {
      const provider = createMockProvider('password');
      service.registerProvider(provider);

      const retrieved = service.getProvider('password');
      expect(retrieved).toBe(provider);
    });

    it('should not throw when clearing error with no prior error', () => {
      expect(() => service.clearError()).not.toThrow();
      expect(service.error()).toBeNull();
    });

    it('should accept null values in setAuthFromResult for failed results', () => {
      const result: AuthResult = {
        success: false,
        error: 'Auth failed',
      };

      expect(() => service.setAuthFromResult(result)).not.toThrow();
      expect(service.isAuthenticated()).toBe(false);
    });
  });

  // ==========================================================================
  // TODO: Async Flow Tests and Complex Mocking
  // ==========================================================================
  // TODO: Add async flow tests for token refresh scheduling and timeout management
  // TODO: Add comprehensive mocks for refresh timer behavior
  // TODO: Add business logic tests for expiration logic and refresh scheduling logic
});
