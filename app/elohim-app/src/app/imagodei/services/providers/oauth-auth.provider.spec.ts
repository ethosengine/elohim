/**
 * OAuthAuthProvider Tests
 *
 * Tests OAuth 2.0 Authorization Code flow for doorway authentication.
 */

import { TestBed } from '@angular/core/testing';
import { provideHttpClientTesting, HttpTestingController } from '@angular/common/http/testing';

import { OAuthAuthProvider } from './oauth-auth.provider';
import { DoorwayRegistryService } from '../doorway-registry.service';
import type { OAuthCredentials } from '../../models/auth.model';
import { vi, Mock } from 'vitest';
import { provideHttpClient } from '@angular/common/http';

describe('OAuthAuthProvider', () => {
  let provider: OAuthAuthProvider;
  let httpMock: HttpTestingController;
  let mockDoorwayRegistry: any;

  const OAUTH_STATE_KEY = 'elohim-oauth-state';

  beforeEach(() => {
    // Clear sessionStorage
    sessionStorage.clear();

    // Create mock doorway registry
    mockDoorwayRegistry = {
      selectedUrl: vi.fn().mockReturnValue('https://doorway.example.com'),
      // The callback adopts the doorway it just redeemed a code against; the
      // real one probes /.well-known/elohim-auth before selecting.
      selectProbedDoorwayUrl: vi.fn().mockResolvedValue(true),
    };

    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        OAuthAuthProvider,
        { provide: DoorwayRegistryService, useValue: mockDoorwayRegistry },
      ],
    });

    provider = TestBed.inject(OAuthAuthProvider);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
    sessionStorage.clear();
  });

  // ==========================================================================
  // Provider Type
  // ==========================================================================

  describe('provider type', () => {
    it('should have oauth type', () => {
      expect(provider.type).toBe('oauth');
    });
  });

  // ==========================================================================
  // Initiate Login
  // ==========================================================================

  // Skipped: These tests set window.location.href which causes Karma to navigate/hang
  describe.skip('initiateLogin', () => {
    let mockLocation: Partial<Location>;

    beforeEach(() => {
      mockLocation = { href: '', origin: 'http://localhost:4200' };
      Object.defineProperty(window, 'location', {
        value: mockLocation,
        writable: true,
        configurable: true,
      });
    });

    afterEach(() => {
      // No need to restore - each test gets a fresh window object
    });

    it('should redirect to doorway authorize endpoint', () => {
      const doorwayUrl = 'https://doorway.example.com';

      provider.initiateLogin(doorwayUrl);

      expect(window.location.href).toContain(`${doorwayUrl}/auth/authorize`);
      expect(window.location.href).toContain('client_id=elohim-app');
      expect(window.location.href).toContain('response_type=code');
      expect(window.location.href).toContain('state=');
    });

    it('should store OAuth state in sessionStorage', () => {
      const doorwayUrl = 'https://doorway.example.com';

      provider.initiateLogin(doorwayUrl);

      const storedState = sessionStorage.getItem(OAUTH_STATE_KEY);
      expect(storedState).toBeTruthy();

      const state = JSON.parse(storedState!);
      expect(state.doorwayUrl).toBe(doorwayUrl);
      expect(state.state).toBeTruthy();
      expect(state.timestamp).toBeTruthy();
    });

    it('should use custom return URL if provided', () => {
      const doorwayUrl = 'https://doorway.example.com';
      const returnUrl = 'http://localhost:4200/custom/callback';

      provider.initiateLogin(doorwayUrl, returnUrl);

      expect(window.location.href).toContain(`redirect_uri=${encodeURIComponent(returnUrl)}`);

      const storedState = sessionStorage.getItem(OAUTH_STATE_KEY);
      const state = JSON.parse(storedState!);
      expect(state.redirectUri).toBe(returnUrl);
    });

    it('should set flow in progress flag', () => {
      expect(provider.isFlowInProgress()).toBe(false);

      provider.initiateLogin('https://doorway.example.com');

      expect(provider.isFlowInProgress()).toBe(true);
    });
  });

  // ==========================================================================
  // Initiate Registration — prompt=create is what makes the app a relying
  // party instead of a portal: the human creates their account AT the doorway.
  // ==========================================================================

  describe('initiateRegistration', () => {
    let originalLocation: Location;

    const authorizeUrl = (): string => globalThis.location.href;

    beforeEach(() => {
      originalLocation = globalThis.location;
      Object.defineProperty(globalThis, 'location', {
        value: { href: '', origin: 'http://localhost:4200' },
        writable: true,
        configurable: true,
      });
    });

    afterEach(() => {
      Object.defineProperty(globalThis, 'location', {
        value: originalLocation,
        writable: true,
        configurable: true,
      });
    });

    it('asks the doorway for the registration entry with prompt=create', () => {
      provider.initiateRegistration('https://doorway.example.com');

      expect(authorizeUrl()).toContain('https://doorway.example.com/auth/authorize');
      expect(authorizeUrl()).toContain('prompt=create');
      expect(authorizeUrl()).toContain('client_id=elohim-app');
      expect(authorizeUrl()).toContain('response_type=code');
    });

    it('carries the callback and the identifier hint through registration', () => {
      provider.initiateRegistration(
        'https://doorway.example.com',
        'http://localhost:4200/auth/callback',
        'ruth@doorway.example.com'
      );

      expect(authorizeUrl()).toContain(
        `redirect_uri=${encodeURIComponent('http://localhost:4200/auth/callback')}`
      );
      expect(authorizeUrl()).toContain(
        `login_hint=${encodeURIComponent('ruth@doorway.example.com')}`
      );
    });

    it('remembers the same CSRF state a login would, so the callback verifies', () => {
      provider.initiateRegistration('https://doorway.example.com');

      const stored = sessionStorage.getItem(OAUTH_STATE_KEY);
      expect(stored).toBeTruthy();
      const state = JSON.parse(stored!);
      expect(state.doorwayUrl).toBe('https://doorway.example.com');
      expect(authorizeUrl()).toContain(`state=${state.state}`);
      expect(provider.isFlowInProgress()).toBe(true);
    });

    it('leaves prompt off a plain login, so nobody lands on registration by accident', () => {
      provider.initiateLogin('https://doorway.example.com');

      expect(authorizeUrl()).not.toContain('prompt=');
    });
  });

  // ==========================================================================
  // Handle Callback
  // ==========================================================================

  describe('handleCallback', () => {
    const mockTokenResponse = {
      access_token: 'access-token-123',
      token_type: 'Bearer',
      expires_in: 3600,
      human_id: 'human-123',
      agent_pub_key: 'agent-pub-key-123',
      identifier: 'user@example.com',
    };

    beforeEach(() => {
      // Set up valid OAuth state
      const state = {
        state: 'test-state-123',
        doorwayUrl: 'https://doorway.example.com',
        redirectUri: 'http://localhost:4200/auth/callback',
        timestamp: Date.now(),
      };
      sessionStorage.setItem(OAUTH_STATE_KEY, JSON.stringify(state));
    });

    it('should successfully exchange code for token', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      expect(req.request.method).toBe('POST');
      expect(req.request.body.code).toBe('auth-code-123');
      expect(req.request.body.grant_type).toBe('authorization_code');

      req.flush(mockTokenResponse);

      const authResult = await result;
      expect(authResult.success).toBe(true);
      if (authResult.success) {
        expect(authResult.token).toBe('access-token-123');
        expect(authResult.humanId).toBe('human-123');
        expect(authResult.agentPubKey).toBe('agent-pub-key-123');
        expect(authResult.identifier).toBe('user@example.com');
      }
    });

    it('adopts the doorway it authenticated against, so doorway-scoped reads have a base', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      httpMock.expectOne('https://doorway.example.com/auth/token').flush(mockTokenResponse);
      await result;

      // Without this the app is signed in with no selected doorway, and every
      // doorway-scoped read (GET /auth/account → the agency badge's isSteward)
      // silently no-ops.
      expect(mockDoorwayRegistry.selectProbedDoorwayUrl).toHaveBeenCalledWith(
        'https://doorway.example.com'
      );
    });

    it('adopts no doorway when the code exchange fails', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      httpMock
        .expectOne('https://doorway.example.com/auth/token')
        .flush({ error: 'invalid_grant' }, { status: 400, statusText: 'Bad Request' });
      await result;

      expect(mockDoorwayRegistry.selectProbedDoorwayUrl).not.toHaveBeenCalled();
    });

    it('should clear stored state on success', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      req.flush(mockTokenResponse);

      await result;

      expect(sessionStorage.getItem(OAUTH_STATE_KEY)).toBeNull();
      expect(provider.isFlowInProgress()).toBe(false);
    });

    it('should fail when no stored state exists', async () => {
      sessionStorage.removeItem(OAUTH_STATE_KEY);

      const result = await provider.handleCallback('auth-code-123', 'test-state-123');

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('OAuth session not found');
        expect(result.code).toBe('VALIDATION_ERROR');
      }
    });

    it('should fail when stored state is invalid JSON', async () => {
      sessionStorage.setItem(OAUTH_STATE_KEY, 'invalid-json');

      const result = await provider.handleCallback('auth-code-123', 'test-state-123');

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('Invalid OAuth session');
        expect(result.code).toBe('VALIDATION_ERROR');
      }
      expect(sessionStorage.getItem(OAUTH_STATE_KEY)).toBeNull();
    });

    it('should fail when state mismatch (CSRF protection)', async () => {
      const result = await provider.handleCallback('auth-code-123', 'wrong-state');

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('state mismatch');
        expect(result.code).toBe('VALIDATION_ERROR');
      }
      expect(sessionStorage.getItem(OAUTH_STATE_KEY)).toBeNull();
    });

    it('should fail when state is expired', async () => {
      const expiredState = {
        state: 'test-state-123',
        doorwayUrl: 'https://doorway.example.com',
        redirectUri: 'http://localhost:4200/auth/callback',
        timestamp: Date.now() - 11 * 60 * 1000, // 11 minutes ago
      };
      sessionStorage.setItem(OAUTH_STATE_KEY, JSON.stringify(expiredState));

      const result = await provider.handleCallback('auth-code-123', 'test-state-123');

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('expired');
        expect(result.code).toBe('TOKEN_EXPIRED');
      }
    });

    it('should handle network errors', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      req.error(new ProgressEvent('Network error'));

      const authResult = await result;
      expect(authResult.success).toBe(false);
      if (!authResult.success) {
        expect(authResult.code).toBe('NETWORK_ERROR');
      }
    });

    it('should handle 401 unauthorized', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      req.flush({ error: 'invalid_grant' }, { status: 401, statusText: 'Unauthorized' });

      const authResult = await result;
      expect(authResult.success).toBe(false);
      if (!authResult.success) {
        expect(authResult.code).toBe('INVALID_CREDENTIALS');
      }
    });

    it('should handle OAuth-specific errors', async () => {
      const result = provider.handleCallback('auth-code-123', 'test-state-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      req.flush(
        {
          error: 'invalid_grant',
          errorDescription: 'The authorization code is invalid or expired',
        },
        { status: 400, statusText: 'Bad Request' }
      );

      const authResult = await result;
      expect(authResult.success).toBe(false);
      if (!authResult.success) {
        expect(authResult.error).toContain('invalid or expired');
      }
    });
  });

  // ==========================================================================
  // Direct Login (via credentials)
  // ==========================================================================

  describe('login', () => {
    it('should reject non-oauth credentials', async () => {
      const credentials = {
        type: 'password',
        identifier: 'user@example.com',
        password: 'password123',
      } as const;

      const result = await provider.login(credentials);

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('Invalid credentials type');
      }
    });

    it('should exchange code when called with oauth credentials', async () => {
      const credentials: OAuthCredentials = {
        type: 'oauth',
        provider: 'https://doorway.example.com',
        token: 'auth-code-123', // authorization code
      };

      const mockTokenResponse = {
        access_token: 'access-token-123',
        token_type: 'Bearer',
        expires_in: 3600,
        human_id: 'human-123',
        agent_pub_key: 'agent-pub-key-123',
        identifier: 'user@example.com',
      };

      const resultPromise = provider.login(credentials);

      const req = httpMock.expectOne('https://doorway.example.com/auth/token');
      req.flush(mockTokenResponse);

      const result = await resultPromise;
      expect(result.success).toBe(true);
      if (result.success) {
        expect(result.token).toBe('access-token-123');
      }
    });
  });

  // ==========================================================================
  // Return URL Storage
  // ==========================================================================

  describe('storeReturnUrl / consumeReturnUrl', () => {
    const RETURN_URL_KEY = 'elohim-oauth-return-url';

    it('should store and consume a return URL', () => {
      provider.storeReturnUrl('/community/governance');

      expect(sessionStorage.getItem(RETURN_URL_KEY)).toBe('/community/governance');

      const url = provider.consumeReturnUrl();
      expect(url).toBe('/community/governance');
      expect(sessionStorage.getItem(RETURN_URL_KEY)).toBeNull();
    });

    it('should return null when no return URL is stored', () => {
      expect(provider.consumeReturnUrl()).toBeNull();
    });

    it('should not store empty string', () => {
      provider.storeReturnUrl('');
      expect(sessionStorage.getItem(RETURN_URL_KEY)).toBeNull();
    });

    it('should not store root path', () => {
      provider.storeReturnUrl('/');
      expect(sessionStorage.getItem(RETURN_URL_KEY)).toBeNull();
    });

    it('forgets an older address when the next sign-in has none', () => {
      provider.storeReturnUrl('/account/security');
      provider.storeReturnUrl('/');

      expect(provider.consumeReturnUrl()).toBeNull();
    });

    it('hands back only a page of this origin, whoever wrote the stored value', () => {
      provider.storeReturnUrl('//evil.example/account');
      expect(provider.consumeReturnUrl()).toBeNull();

      sessionStorage.setItem('elohim-oauth-return-url', 'https://evil.example/');
      expect(provider.consumeReturnUrl()).toBeNull();
    });

    it('should remove URL on consume (one-time read)', () => {
      provider.storeReturnUrl('/lamad/path/123');

      const first = provider.consumeReturnUrl();
      const second = provider.consumeReturnUrl();

      expect(first).toBe('/lamad/path/123');
      expect(second).toBeNull();
    });
  });

  // ==========================================================================
  // Logout
  // ==========================================================================

  describe('logout', () => {
    it('should clear OAuth state and return URL from sessionStorage', async () => {
      sessionStorage.setItem(OAUTH_STATE_KEY, JSON.stringify({ state: 'test' }));
      sessionStorage.setItem('elohim-oauth-return-url', '/some/page');
      provider.isFlowInProgress.set(true);

      await provider.logout();

      expect(sessionStorage.getItem(OAUTH_STATE_KEY)).toBeNull();
      expect(sessionStorage.getItem('elohim-oauth-return-url')).toBeNull();
      expect(provider.isFlowInProgress()).toBe(false);
    });
  });

  // ==========================================================================
  // Refresh Token
  // ==========================================================================

  describe('refreshToken', () => {
    it('should call doorway refresh endpoint', async () => {
      const mockRefreshResponse = {
        access_token: 'refreshed-token-456',
        token_type: 'Bearer',
        expires_in: 3600,
        human_id: 'human-123',
        agent_pub_key: 'agent-pub-key-123',
        identifier: 'user@example.com',
      };

      const resultPromise = provider.refreshToken('old-token-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/refresh');
      expect(req.request.method).toBe('POST');
      expect(req.request.headers.get('Authorization')).toBe('Bearer old-token-123');

      req.flush(mockRefreshResponse);

      const result = await resultPromise;
      expect(result.success).toBe(true);
      if (result.success) {
        expect(result.token).toBe('refreshed-token-456');
      }
    });

    it('should fail when no doorway selected', async () => {
      (mockDoorwayRegistry.selectedUrl as Mock).mockReturnValue(null);

      const result = await provider.refreshToken('old-token-123');

      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.error).toContain('No doorway selected');
      }
    });

    it('should handle refresh errors', async () => {
      const resultPromise = provider.refreshToken('old-token-123');

      const req = httpMock.expectOne('https://doorway.example.com/auth/refresh');
      req.flush({ error: 'invalid_token' }, { status: 401, statusText: 'Unauthorized' });

      const result = await resultPromise;
      expect(result.success).toBe(false);
      if (!result.success) {
        expect(result.code).toBe('TOKEN_EXPIRED');
      }
    });
  });

  // ==========================================================================
  // Callback Detection
  // ==========================================================================

  // Skipped: These tests manipulate window.location which causes Karma to hang
  describe.skip('callback detection', () => {
    let originalLocation: Location;

    beforeEach(() => {
      originalLocation = window.location;
      sessionStorage.setItem(
        OAUTH_STATE_KEY,
        JSON.stringify({ state: 'test-state', doorwayUrl: 'https://doorway.example.com' })
      );
    });

    afterEach(() => {
      window.location = originalLocation;
    });

    it('should detect pending callback from URL params', () => {
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?code=abc123&state=test-state',
      } as Location;

      expect(provider.hasPendingCallback()).toBe(true);
    });

    it('should not detect callback without code param', () => {
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?state=test-state',
      } as Location;

      expect(provider.hasPendingCallback()).toBe(false);
    });

    it('should not detect callback without state param', () => {
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?code=abc123',
      } as Location;

      expect(provider.hasPendingCallback()).toBe(false);
    });

    it('should not detect callback without stored state', () => {
      sessionStorage.removeItem(OAUTH_STATE_KEY);
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?code=abc123&state=test-state',
      } as Location;

      expect(provider.hasPendingCallback()).toBe(false);
    });

    it('should extract callback params from URL', () => {
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?code=abc123&state=test-state',
      } as Location;

      const params = provider.getCallbackParams();
      expect(params).toEqual({ code: 'abc123', state: 'test-state' });
    });

    it('should return null when error param present', () => {
      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?error=access_denied',
      } as Location;

      const params = provider.getCallbackParams();
      expect(params).toBeNull();
    });

    it('should clear callback params from URL', () => {
      const mockReplaceState = vi.fn();
      window.history.replaceState = mockReplaceState;

      delete (window as { location?: Location }).location;
      window.location = {
        href: 'http://localhost:4200/auth/callback?code=abc123&state=test-state',
      } as Location;

      provider.clearCallbackParams();

      expect(mockReplaceState).toHaveBeenCalled();
      const newUrl = mockReplaceState.mock.lastCall[2];
      expect(newUrl).not.toContain('code=');
      expect(newUrl).not.toContain('state=');
    });
  });

  // ==========================================================================
  // State Generation
  // ==========================================================================

  // Skipped: Calls initiateLogin() which sets window.location.href, causing Karma to navigate
  describe.skip('state generation', () => {
    it('should generate unique state values', () => {
      const doorwayUrl = 'https://doorway.example.com';

      provider.initiateLogin(doorwayUrl);
      const state1Json = sessionStorage.getItem(OAUTH_STATE_KEY);
      const state1 = JSON.parse(state1Json!);

      sessionStorage.clear();

      provider.initiateLogin(doorwayUrl);
      const state2Json = sessionStorage.getItem(OAUTH_STATE_KEY);
      const state2 = JSON.parse(state2Json!);

      expect(state1.state).not.toBe(state2.state);
    });
  });
});
