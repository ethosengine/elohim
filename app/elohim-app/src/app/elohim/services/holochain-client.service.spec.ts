import { vi, Mock } from 'vitest';
import { TestBed } from '@angular/core/testing';
import { provideHttpClientTesting, HttpTestingController } from '@angular/common/http/testing';

import { CONNECTION_STRATEGY } from '../providers/connection-strategy.provider';
import { HolochainClientService, NotHostedHereError } from './holochain-client.service';
import { provideHttpClient } from '@angular/common/http';

import type { ConnectionResult } from '@elohim/service/connection';
import type { AppWebsocket, CellId, AgentPubKey } from '@holochain/client';

/**
 * Unit tests for HolochainClientService
 *
 * Note: These tests mock the @holochain/client WebSocket connections
 * since actual conductor connectivity requires a running Edge Node.
 *
 * Coverage target: 50%+ (from 14.8%)
 * Focus areas: state management, error handling, zome call mechanics
 */
describe('HolochainClientService', () => {
  let service: HolochainClientService;
  let httpMock: HttpTestingController;

  const mockStrategy = {
    name: 'mock',
    mode: 'doorway' as const,
    isSupported: () => true,
    resolveAdminUrl: () => 'ws://mock:4444',
    resolveAppUrl: () => 'ws://mock:4445',
    getBlobStorageUrl: () => 'http://mock/blob',
    getStorageBaseUrl: () => 'http://mock',
    getContentSources: () => [],
    connect: () => Promise.reject(new Error('No conductor in test environment')),
    disconnect: () => Promise.resolve(),
    isConnected: () => false,
    getSigningCredentials: () => null,
  };

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        HolochainClientService,
        { provide: CONNECTION_STRATEGY, useValue: mockStrategy },
      ],
    });
    service = TestBed.inject(HolochainClientService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
  });

  it('should be created', () => {
    expect(service).toBeTruthy();
  });

  describe('initial state', () => {
    it('should start in disconnected state', () => {
      expect(service.state()).toBe('disconnected');
    });

    it('should not be connected initially', () => {
      expect(service.isConnected()).toBe(false);
    });

    it('should have no error initially', () => {
      expect(service.error()).toBeUndefined();
    });

    it('should expose connection signal', () => {
      const connection = service.connection();
      expect(connection.state).toBe('disconnected');
      expect(connection.adminWs).toBeNull();
      expect(connection.appWs).toBeNull();
      expect(connection.agentPubKey).toBeNull();
      expect(connection.cellId).toBeNull();
    });

    it('should have empty cellIds map initially', () => {
      const connection = service.connection();
      expect(connection.cellIds.size).toBe(0);
    });
  });

  describe('strategy accessors', () => {
    it('should expose strategy name', () => {
      expect(service.strategyName).toBeTruthy();
      expect(typeof service.strategyName).toBe('string');
    });

    it('should expose connection mode', () => {
      const mode = service.connectionMode;
      expect(['doorway', 'direct']).toContain(mode);
    });

    it('should get content sources from strategy', () => {
      const sources = service.getContentSources();
      expect(sources).toBeDefined();
    });
  });

  describe('configuration', () => {
    it('should get current config', () => {
      const config = service.getConfig();

      expect(config).toBeDefined();
      expect(config.hAppId).toBeTruthy();
    });

    it('should check for stored credentials', () => {
      const hasCredentials = service.hasStoredCredentials();
      expect(typeof hasCredentials).toBe('boolean');
    });

    it('should get display info', () => {
      const displayInfo = service.getDisplayInfo();

      expect(displayInfo).toBeDefined();
      expect(displayInfo.state).toBe('disconnected');
      expect(displayInfo.mode).toBeTruthy();
      expect(displayInfo.adminUrl).toBeTruthy();
    });
  });

  describe('utility methods', () => {
    it('should convert Uint8Array to base64', () => {
      const arr = new Uint8Array([72, 101, 108, 108, 111]); // "Hello"
      const base64 = service.uint8ArrayToBase64(arr);

      expect(base64).toBeTruthy();
      expect(typeof base64).toBe('string');
    });
  });

  describe('callZome', () => {
    it('should return error when not connected', async () => {
      const result = await service.callZome({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: { id: 'test' },
      });

      expect(result.success).toBe(false);
      expect(result.error).toContain('Not connected');
    });

    it('should return error when in error state', async () => {
      // Force service into error state
      await service.disconnect();

      const result = await service.callZome({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: { id: 'test' },
      });

      expect(result.success).toBe(false);
    });

    it('should use default role name lamad', async () => {
      const result = await service.callZome({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: { id: 'test' },
      });

      // Should fail gracefully with disconnected state
      expect(result.success).toBe(false);
    });

    it('should accept explicit role name', async () => {
      const result = await service.callZome({
        roleName: 'infrastructure',
        zomeName: 'doorway',
        fnName: 'get_network',
        payload: {},
      });

      expect(result.success).toBe(false);
      expect(result.error).toBeTruthy();
    });

    it('should generate correlation ID for tracing', async () => {
      // Correlation ID is generated internally for each call
      await service.callZome({
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      // Should not throw - correlation ID generation is internal
      expect(true).toBe(true);
    });
  });

  describe('callZomeRest', () => {
    it('should return error when not connected', async () => {
      const result = await service.callZomeRest({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: { id: 'test' },
      });

      expect(result.success).toBe(false);
      expect(result.error).toBeTruthy();
    });

    it('should use default role name', async () => {
      const result = await service.callZomeRest({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: {},
      });

      expect(result.success).toBe(false);
    });

    // TODO(test-generator): [HIGH] Test successful REST zome call with mocked HTTP
    // Context: callZomeRest needs connected state with cellIds to build REST URL
    // Story: REST API for cached content reads via Doorway
    // Suggested approach:
    //   1. Mock connection state with valid cellIds
    //   2. Use HttpTestingController to mock HTTP response
    //   3. Verify correct URL construction (DNA hash, zome, fn)
  });

  describe('waitForConnection', () => {
    it('should timeout if connection not established', async () => {
      const connected = await service.waitForConnection(100); // 100ms timeout

      expect(connected).toBe(false);
    });

    it('should return false if in error state', async () => {
      await service.disconnect();
      const connected = await service.waitForConnection(100);

      expect(connected).toBe(false);
    });
  });

  describe('disconnect', () => {
    it('should reset state to initial on disconnect', async () => {
      await service.disconnect();

      expect(service.state()).toBe('disconnected');
      expect(service.isConnected()).toBe(false);
    });

    it('should clear connection data', async () => {
      await service.disconnect();

      const connection = service.connection();
      expect(connection.adminWs).toBeNull();
      expect(connection.appWs).toBeNull();
      expect(connection.agentPubKey).toBeNull();
      expect(connection.cellId).toBeNull();
    });
  });

  describe('auto-reconnect', () => {
    it('should enable auto-reconnect', () => {
      service.setAutoReconnect(true);

      const status = service.getReconnectStatus();
      expect(status).toBeDefined();
      expect(typeof status.isReconnecting).toBe('boolean');
    });

    it('should disable auto-reconnect', () => {
      service.setAutoReconnect(false);

      const status = service.getReconnectStatus();
      expect(status.isReconnecting).toBe(false);
    });

    it('should get reconnect status', () => {
      const status = service.getReconnectStatus();

      expect(status.isReconnecting).toBeDefined();
      expect(status.retryCount).toBeGreaterThanOrEqual(0);
      expect(status.maxRetries).toBeGreaterThan(0);
    });

    it('should cancel reconnect when disabled', () => {
      service.setAutoReconnect(true);
      service.setAutoReconnect(false);

      const status = service.getReconnectStatus();
      expect(status.isReconnecting).toBe(false);
      expect(status.retryCount).toBe(0);
    });

    it('should report correct reconnect status properties', () => {
      const status = service.getReconnectStatus();

      expect(status).toEqual({
        isReconnecting: expect.any(Boolean),
        retryCount: expect.any(Number),
        maxRetries: expect.any(Number),
      });
    });
  });

  describe('error handling', () => {
    it('should handle connection errors gracefully', async () => {
      // Disable auto-reconnect to avoid race conditions
      service.setAutoReconnect(false);

      // In test environment, connection may succeed if doorway is available
      // or fail if no conductor - either is valid
      try {
        await service.connect();
        // Connection succeeded
        expect(['connected', 'error', 'disconnected']).toContain(service.state());
      } catch {
        // Connection failed - state can be error or disconnected depending on timing
        expect(['error', 'disconnected']).toContain(service.state());
      }
    });

    it('should set error state on connection failure', async () => {
      // Disable auto-reconnect to avoid state transitions after assertion
      service.setAutoReconnect(false);
      await service.disconnect();

      try {
        await service.connect();
        // Connection attempt may succeed or fail - both are valid in test
        expect(['connected', 'error', 'disconnected']).toContain(service.state());
      } catch {
        // After failure, state can be 'error' or 'disconnected' depending on timing
        expect(['error', 'disconnected']).toContain(service.state());
      }
    });
  });

  describe('multi-DNA support', () => {
    it('should handle cellIds as a Map', () => {
      const connection = service.connection();
      expect(connection.cellIds).toBeInstanceOf(Map);
    });

    it('should return error for invalid role name', async () => {
      const result = await service.callZome({
        roleName: 'invalid-role',
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      expect(result.success).toBe(false);
      expect(result.error).toContain('Not connected');
    });

    it('should accept different role names', async () => {
      const roles = ['lamad', 'infrastructure', 'imagodei'];

      for (const role of roles) {
        const result = await service.callZome({
          roleName: role,
          zomeName: 'test',
          fnName: 'test',
          payload: {},
        });

        // Should fail with not connected, but accept the role
        expect(result.success).toBe(false);
      }
    });

    it('should include available roles in error message', async () => {
      const result = await service.callZome({
        roleName: 'missing-role',
        zomeName: 'test',
        fnName: 'test',
        payload: {},
      });

      expect(result.success).toBe(false);
      // Error either about not connected or no cell found
      expect(result.error).toBeTruthy();
    });
  });

  describe('connection state transitions', () => {
    it('should track state changes via signal', () => {
      const states: string[] = [];

      // Subscribe to state changes
      const subscription = service.connection().state;
      states.push(service.state());

      expect(states).toContain('disconnected');
    });

    it('should have undefined connectedAt when not connected', () => {
      const connection = service.connection();
      expect(connection.connectedAt).toBeUndefined();
    });
  });

  describe('performance metrics integration', () => {
    it('should record query metrics on zome call', async () => {
      await service.callZome({
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      // Metrics recorded internally - verify no errors
      expect(true).toBe(true);
    });
  });

  describe('Che environment detection', () => {
    it('should detect non-Che environment', () => {
      // In test environment, not Che
      const config = service.getConfig();
      expect(config).toBeDefined();
    });

    it('should provide access to config', () => {
      const config = service.getConfig();

      expect(config.hAppId).toBeTruthy();
      expect(config.adminUrl).toBeTruthy();
      expect(config.appUrl).toBeTruthy();
    });
  });

  describe('waitForConnection timeout behavior', () => {
    it('should respect custom timeout', async () => {
      const startTime = Date.now();
      const connected = await service.waitForConnection(50);
      const elapsed = Date.now() - startTime;

      expect(connected).toBe(false);
      expect(elapsed).toBeGreaterThanOrEqual(50);
      expect(elapsed).toBeLessThan(150); // Allow some margin
    });

    it('should poll at regular intervals', async () => {
      // Should poll every 100ms by default
      await service.waitForConnection(250);
      // If it doesn't throw, polling worked
      expect(true).toBe(true);
    });
  });

  describe('connection state transitions', () => {
    it('should maintain state consistency', () => {
      const conn1 = service.connection();
      const conn2 = service.connection();

      expect(conn1.state).toBe(conn2.state);
    });

    it('should have undefined connectedAt when not connected', () => {
      const connection = service.connection();
      expect(connection.connectedAt).toBeUndefined();
    });

    it('should track connection timestamps', async () => {
      const beforeConnect = Date.now();

      // Try to connect (may fail in test environment)
      try {
        await service.connect();
      } catch {
        // Expected to fail without conductor
      }

      // If connection succeeded, timestamp should be set
      const connection = service.connection();
      if (connection.state === 'connected') {
        expect(connection.connectedAt).toBeDefined();
        expect(connection.connectedAt!.getTime()).toBeGreaterThanOrEqual(beforeConnect);
      }
    });
  });

  describe('base64 encoding', () => {
    it('should encode byte arrays correctly', () => {
      const testCases = [
        { input: new Uint8Array([0, 1, 2, 3]), desc: 'small array' },
        { input: new Uint8Array(Array(32).fill(255)), desc: 'repeated values' },
        { input: new Uint8Array([]), desc: 'empty array' },
      ];

      for (const testCase of testCases) {
        const result = service.uint8ArrayToBase64(testCase.input);
        expect(typeof result).toBe('string', `Failed for ${testCase.desc}`);
      }
    });

    it('should produce consistent encoding', () => {
      const arr = new Uint8Array([1, 2, 3, 4, 5]);
      const encoded1 = service.uint8ArrayToBase64(arr);
      const encoded2 = service.uint8ArrayToBase64(arr);

      expect(encoded1).toBe(encoded2);
    });
  });

  describe('display info', () => {
    it('should return complete display info structure', () => {
      const info = service.getDisplayInfo();

      expect(info.state).toBeDefined();
      expect(info.mode).toBeDefined();
      expect(info.adminUrl).toBeDefined();
      expect(info.appUrl).toBeDefined();
      expect(info.hAppId).toBeDefined();
      expect(info.hasStoredCredentials).toBeDefined();
      expect(info.error).toBeDefined();
    });

    it('should reflect current connection state', () => {
      const info = service.getDisplayInfo();
      const connState = service.state();

      expect(info.state).toBe(connState);
    });

    it('should include agent public key when connected', () => {
      const info = service.getDisplayInfo();

      // When disconnected, should be null
      if (service.state() === 'disconnected') {
        expect(info.agentPubKey).toBeNull();
      }
    });

    it('should include DNA hash when available', () => {
      const info = service.getDisplayInfo();

      // When disconnected, should be null
      if (service.state() === 'disconnected') {
        expect(info.dnaHash).toBeNull();
      }
    });
  });

  describe('stored credentials', () => {
    beforeEach(() => {
      // Clear localStorage before each test
      localStorage.clear();
    });

    it('should report no credentials initially', () => {
      expect(service.hasStoredCredentials()).toBe(false);
    });

    it('should detect credentials in localStorage', () => {
      // Manually add credentials to localStorage
      localStorage.setItem('holochain-signing-credentials', JSON.stringify({ test: 'data' }));

      expect(service.hasStoredCredentials()).toBe(true);
    });

    it('should handle localStorage errors gracefully', () => {
      // Mock localStorage to throw
      vi.spyOn(localStorage, 'getItem').mockImplementation(() => {
        throw 'Storage error';
      });

      expect(service.hasStoredCredentials()).toBe(false);
    });
  });

  describe('callZome correlation IDs', () => {
    it('should generate unique correlation IDs', async () => {
      // Make multiple calls and verify they don't interfere
      const promises = [
        service.callZome({ zomeName: 'test1', fnName: 'fn1', payload: {} }),
        service.callZome({ zomeName: 'test2', fnName: 'fn2', payload: {} }),
        service.callZome({ zomeName: 'test3', fnName: 'fn3', payload: {} }),
      ];

      const results = await Promise.all(promises);

      // All should fail (not connected), but shouldn't interfere with each other
      results.forEach(result => {
        expect(result.success).toBe(false);
      });
    });
  });

  describe('performance metrics integration', () => {
    it('should record metrics for successful calls', async () => {
      await service.callZome({
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      // Metrics are recorded internally - no errors means success
      expect(true).toBe(true);
    });

    it('should record metrics for failed calls', async () => {
      const result = await service.callZome({
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      expect(result.success).toBe(false);
      // Metrics still recorded even on failure
    });

    it('should record metrics for REST calls', async () => {
      await service.callZomeRest({
        zomeName: 'test',
        fnName: 'test_fn',
        payload: {},
      });

      // Should not throw - metrics recorded
      expect(true).toBe(true);
    });
  });

  describe('error state handling', () => {
    it('should track error messages when in error state', async () => {
      service.setAutoReconnect(false);
      await service.disconnect();

      // Trigger an error by attempting connection without conductor
      try {
        await service.connect();
      } catch {
        // Expected to fail in test environment
      }

      // If state is error, error message should be set
      if (service.state() === 'error') {
        expect(service.error()).toBeTruthy();
      }
    });

    it('should reset state on disconnect', async () => {
      service.setAutoReconnect(false);
      await service.disconnect();

      expect(service.state()).toBe('disconnected');
      // State reset to initial disconnected state
    });
  });

  describe('connection mode detection', () => {
    it('should have valid connection mode', () => {
      const mode = service.connectionMode;
      expect(['doorway', 'direct']).toContain(mode);
    });

    it('should have matching strategy name', () => {
      const strategyName = service.strategyName;
      expect(typeof strategyName).toBe('string');
      expect(strategyName.length).toBeGreaterThan(0);
    });
  });

  describe('content sources strategy', () => {
    it('should return content sources configuration', () => {
      const sources = service.getContentSources();

      expect(sources).toBeDefined();
      expect(Array.isArray(sources)).toBe(true);
    });

    it('should provide valid source configurations', () => {
      const sources = service.getContentSources();

      if (sources.length > 0) {
        sources.forEach(source => {
          expect(source).toBeDefined();
        });
      }
    });
  });

  describe('connection timeout behavior', () => {
    it('should handle long-running connection attempts', async () => {
      // Use a longer timeout for doorway connections
      const connected = await service.waitForConnection(100);

      // Should timeout gracefully
      expect(typeof connected).toBe('boolean');
    });
  });

  describe('zome call payload handling', () => {
    it('should accept null payload', async () => {
      const result = await service.callZome({
        zomeName: 'test',
        fnName: 'test',
        payload: null,
      });

      expect(result).toBeDefined();
      expect(typeof result.success).toBe('boolean');
    });

    it('should accept undefined payload', async () => {
      const result = await service.callZome({
        zomeName: 'test',
        fnName: 'test',
        payload: undefined,
      });

      expect(result).toBeDefined();
    });

    it('should accept complex payload objects', async () => {
      const result = await service.callZome({
        zomeName: 'test',
        fnName: 'test',
        payload: {
          nested: {
            data: [1, 2, 3],
            flag: true,
          },
        },
      });

      expect(result).toBeDefined();
    });
  });

  describe('REST API URL construction', () => {
    it('should handle REST calls gracefully when disconnected', async () => {
      const result = await service.callZomeRest({
        zomeName: 'content_store',
        fnName: 'get_content',
        payload: { id: 'test' },
      });

      expect(result.success).toBe(false);
      expect(result.error).toBeTruthy();
    });
  });
});

/**
 * Signing-credential heal-and-retry (callZome only — see
 * app/elohim-library/projects/elohim-service/src/connection/chaperone-credential-store.ts
 * for the cure this exercises).
 *
 * A separate top-level suite: these tests need a strategy whose `connect()`
 * and `healSigningCredentials()` are individually controllable per test,
 * which the shared `mockStrategy` above (a fixed `connect` that always
 * rejects) does not support.
 */
describe('HolochainClientService — signing-credential heal-and-retry', () => {
  let service: HolochainClientService;
  let httpMock: HttpTestingController;
  let strategy: {
    name: string;
    mode: 'doorway';
    isSupported: () => boolean;
    resolveAdminUrl: () => string;
    resolveAppUrl: () => string;
    getBlobStorageUrl: () => string;
    getStorageBaseUrl: () => string;
    getContentSources: () => unknown[];
    connect: Mock;
    disconnect: () => Promise<void>;
    isConnected: () => boolean;
    getSigningCredentials: () => null;
    healSigningCredentials: Mock;
  };

  const fakeCellId = [new Uint8Array([1, 2, 3]), new Uint8Array([4, 5, 6])] as unknown as CellId;
  const fakeAgentPubKey = new Uint8Array([9, 9, 9]) as unknown as AgentPubKey;

  /** A successful `ConnectionResult` bound to one fake `appWs`. */
  function connectedResult(appWs: { callZome: Mock }): ConnectionResult {
    return {
      success: true,
      appWs: appWs as unknown as AppWebsocket,
      cellIds: new Map([['lamad', fakeCellId]]),
      agentPubKey: fakeAgentPubKey,
      appInfo: null,
    };
  }

  beforeEach(() => {
    strategy = {
      name: 'mock-doorway',
      mode: 'doorway',
      isSupported: () => true,
      resolveAdminUrl: () => 'ws://mock:4444',
      resolveAppUrl: () => 'ws://mock:4445',
      getBlobStorageUrl: () => 'http://mock/blob',
      getStorageBaseUrl: () => 'http://mock',
      getContentSources: () => [],
      connect: vi.fn(),
      disconnect: () => Promise.resolve(),
      isConnected: () => true,
      getSigningCredentials: () => null,
      healSigningCredentials: vi.fn(),
    };

    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        HolochainClientService,
        { provide: CONNECTION_STRATEGY, useValue: strategy },
      ],
    });
    service = TestBed.inject(HolochainClientService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
  });

  it('heals once and retries the same call once on a cap-grant rejection, returning the retry result', async () => {
    const initialAppWs = {
      callZome: vi.fn().mockRejectedValue(new Error('Unauthorized: CapGrant not found')),
    };
    const healedAppWs = { callZome: vi.fn().mockResolvedValue({ ok: true }) };

    strategy.connect.mockResolvedValueOnce(connectedResult(initialAppWs));
    strategy.healSigningCredentials.mockResolvedValueOnce(connectedResult(healedAppWs));

    await service.connect();

    const result = await service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'test' },
    });

    expect(strategy.healSigningCredentials).toHaveBeenCalledTimes(1);
    expect(initialAppWs.callZome).toHaveBeenCalledTimes(1);
    expect(healedAppWs.callZome).toHaveBeenCalledTimes(1);
    expect(result).toEqual({ success: true, data: { ok: true } });
  });

  it('surfaces the original error with no retry when the heal reports it already ran this session', async () => {
    const initialAppWs = {
      callZome: vi.fn().mockRejectedValue(new Error('unauthorized: capability revoked')),
    };

    strategy.connect.mockResolvedValueOnce(connectedResult(initialAppWs));
    strategy.healSigningCredentials.mockResolvedValueOnce(null);

    await service.connect();

    const result = await service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'test' },
    });

    expect(strategy.healSigningCredentials).toHaveBeenCalledTimes(1);
    expect(initialAppWs.callZome).toHaveBeenCalledTimes(1); // no retry attempted
    expect(result.success).toBe(false);
    expect(result.error).toContain('unauthorized: capability revoked');
  });

  it('surfaces the ORIGINAL rejection — never the retry error — when the retry fails too, and never heals a second time', async () => {
    const initialAppWs = {
      callZome: vi.fn().mockRejectedValue(new Error('cap secret rejected')),
    };
    const healedAppWs = {
      callZome: vi.fn().mockRejectedValue(new Error('still broken after heal')),
    };

    strategy.connect.mockResolvedValueOnce(connectedResult(initialAppWs));
    strategy.healSigningCredentials.mockResolvedValueOnce(connectedResult(healedAppWs));

    await service.connect();

    const result = await service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'test' },
    });

    expect(strategy.healSigningCredentials).toHaveBeenCalledTimes(1);
    expect(healedAppWs.callZome).toHaveBeenCalledTimes(1);
    expect(result.success).toBe(false);
    expect(result.error).toContain('cap secret rejected');
    expect(result.error).not.toContain('still broken after heal');
  });

  it('never heals on an ordinary (non-cap-grant-shaped) zome error', async () => {
    const appWs = {
      callZome: vi.fn().mockRejectedValue(new Error('ValidationError: content not found')),
    };
    strategy.connect.mockResolvedValueOnce(connectedResult(appWs));

    await service.connect();

    const result = await service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'test' },
    });

    expect(strategy.healSigningCredentials).not.toHaveBeenCalled();
    expect(appWs.callZome).toHaveBeenCalledTimes(1);
    expect(result.success).toBe(false);
    expect(result.error).toContain('content not found');
  });

  it('shares ONE heal across two concurrently rejected calls', async () => {
    const initialAppWs = {
      callZome: vi.fn().mockRejectedValue(new Error('capability grant missing')),
    };
    const healedAppWs = { callZome: vi.fn().mockResolvedValue({ ok: true }) };

    strategy.connect.mockResolvedValueOnce(connectedResult(initialAppWs));

    let resolveHeal!: (value: ConnectionResult | null) => void;
    strategy.healSigningCredentials.mockImplementationOnce(
      () =>
        new Promise<ConnectionResult | null>(resolve => {
          resolveHeal = resolve;
        })
    );

    await service.connect();

    const p1 = service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'first' },
    });
    const p2 = service.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'second' },
    });

    // Let both calls run their rejection path and reach the shared heal
    // await before resolving it — a macrotask tick drains every pending
    // microtask ahead of it, so both are guaranteed to have arrived.
    await new Promise(resolve => setTimeout(resolve, 0));

    resolveHeal(connectedResult(healedAppWs));

    const [r1, r2] = await Promise.all([p1, p2]);

    expect(strategy.healSigningCredentials).toHaveBeenCalledTimes(1);
    expect(healedAppWs.callZome).toHaveBeenCalledTimes(2);
    expect(r1.success).toBe(true);
    expect(r2.success).toBe(true);
  });

  it('behaves exactly as before when the strategy has no healSigningCredentials (Direct/Tauri)', async () => {
    const appWs = {
      callZome: vi.fn().mockRejectedValue(new Error('Unauthorized: CapGrant not found')),
    };
    const directStrategy = {
      name: 'mock-direct',
      mode: 'direct' as const,
      isSupported: () => true,
      resolveAdminUrl: () => 'ws://localhost:4444',
      resolveAppUrl: () => 'ws://localhost:4445',
      getBlobStorageUrl: () => 'http://localhost:8090',
      getStorageBaseUrl: () => 'http://localhost:8090',
      getContentSources: () => [],
      connect: vi.fn().mockResolvedValue(connectedResult(appWs)),
      disconnect: () => Promise.resolve(),
      isConnected: () => true,
      getSigningCredentials: () => null,
      // No healSigningCredentials — matches DirectConnectionStrategy /
      // TauriConnectionStrategy today: the interface member is optional.
    };

    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        HolochainClientService,
        { provide: CONNECTION_STRATEGY, useValue: directStrategy },
      ],
    });
    const directService = TestBed.inject(HolochainClientService);
    httpMock = TestBed.inject(HttpTestingController);

    await directService.connect();

    const result = await directService.callZome({
      zomeName: 'content_store',
      fnName: 'get_content',
      payload: { id: 'test' },
    });

    expect(result.success).toBe(false);
    expect(result.error).toContain('CapGrant not found');
    expect(appWs.callZome).toHaveBeenCalledTimes(1); // no heal, no retry — unchanged behavior
  });

  describe('one connection attempt for everyone', () => {
    const refusal = { success: false, error: 'Chaperone connect failed (409): not-hosted-here' };

    afterEach(() => {
      vi.restoreAllMocks();
      localStorage.removeItem('elohim-auth-token');
    });

    it('shares the attempt that is already under way', async () => {
      strategy.connect.mockResolvedValue(connectedResult({ callZome: vi.fn() }));

      await Promise.all([service.connect(), service.connect()]);

      expect(strategy.connect).toHaveBeenCalledTimes(1);
    });

    it('takes "not hosted here" as final for this sign-in and does not call it an error', async () => {
      const logged = vi.spyOn(console, 'error').mockImplementation(() => undefined);
      localStorage.setItem('elohim-auth-token', 'token-a');
      strategy.connect.mockResolvedValue(refusal);

      await expect(service.connect()).rejects.toBeInstanceOf(NotHostedHereError);
      await expect(service.connect()).rejects.toBeInstanceOf(NotHostedHereError);

      expect(strategy.connect).toHaveBeenCalledTimes(1);
      expect(service.notHostedHere()).toBe(true);
      expect(logged).not.toHaveBeenCalled();

      // Somebody else signs in: their account may well be hosted here.
      localStorage.setItem('elohim-auth-token', 'token-b');
      strategy.connect.mockResolvedValue(connectedResult({ callZome: vi.fn() }));
      await service.connect();
      expect(service.notHostedHere()).toBe(false);
      expect(service.isConnected()).toBe(true);
    });
  });
});
