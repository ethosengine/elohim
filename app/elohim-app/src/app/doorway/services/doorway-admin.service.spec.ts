import { vi } from 'vitest';
import { TestBed, fakeAsync, tick } from '@angular/core/testing';
import { provideHttpClientTesting, HttpTestingController } from '@angular/common/http/testing';
import { provideHttpClient } from '@angular/common/http';

import { DoorwayAdminService, ConnectionState } from './doorway-admin.service';
import { NodeSnapshot, ClusterSnapshot } from '../models/doorway.model';

describe('DoorwayAdminService', () => {
  let service: DoorwayAdminService;
  let httpMock: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [provideHttpClient(), provideHttpClientTesting(), DoorwayAdminService],
    });

    service = TestBed.inject(DoorwayAdminService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    httpMock.verify();
    service.disconnect();
  });

  it('should be created', () => {
    expect(service).toBeTruthy();
  });

  describe('initial state', () => {
    it('should have disconnected connection state', () => {
      expect(service.connectionState()).toBe('disconnected');
    });

    it('should have isConnected as false', () => {
      expect(service.isConnected()).toBe(false);
    });

    it('should have empty nodes array', () => {
      expect(service.nodes()).toEqual([]);
    });

    it('should have null cluster', () => {
      expect(service.cluster()).toBeNull();
    });
  });

  describe('WebSocket: connection management', () => {
    it('should not reconnect if already connected', () => {
      // First connect
      service.connect();
      expect(service.connectionState()).toBe('connecting');

      // Try to connect again - should be no-op
      service.connect();
      expect(service.connectionState()).toBe('connecting');
    });

    it('should set state to disconnected on disconnect', () => {
      service.disconnect();
      expect(service.connectionState()).toBe('disconnected');
    });

    it('should handle disconnect when not connected', () => {
      expect(() => service.disconnect()).not.toThrow();
      expect(service.connectionState()).toBe('disconnected');
    });
  });

  describe('WebSocket: ping', () => {
    it('should not throw when ping called while disconnected', () => {
      expect(() => service.ping()).not.toThrow();
    });
  });

  describe('messages$ observable', () => {
    it('should return observable', () => {
      expect(service.messages$).toBeTruthy();
      expect(typeof service.messages$.subscribe).toBe('function');
    });
  });

  describe('handleMessage()', () => {
    // Access private method for testing - use unknown to allow test message shapes
    const callHandleMessage = (msg: unknown) => {
      (service as any).handleMessage(msg);
    };

    it('should handle initial_state message', () => {
      const mockNodes: NodeSnapshot[] = [
        {
          nodeId: 'node-1',
          status: 'online',
          combinedScore: 0.85,
          stewardTier: 'guardian',
          trustScore: 0.9,
          lastHeartbeatSecsAgo: 30,
        },
        {
          nodeId: 'node-2',
          status: 'degraded',
          combinedScore: 0.7,
          stewardTier: 'steward',
          trustScore: 0.8,
          lastHeartbeatSecsAgo: 45,
        },
      ];
      const mockCluster: ClusterSnapshot = {
        onlineNodes: 5,
        totalNodes: 6,
        healthRatio: 0.83,
        avgTrustScore: 0.9,
        avgImpactScore: 0.8,
      };

      callHandleMessage({
        type: 'initial_state',
        nodes: mockNodes,
        cluster: mockCluster,
      });

      expect(service.nodes()).toEqual(mockNodes);
      expect(service.cluster()).toEqual(mockCluster);
    });

    it('should handle node_update message - update existing node', () => {
      // Set initial state
      (service as any)._nodes.set([
        {
          nodeId: 'node-1',
          status: 'online',
          combinedScore: 0.85,
          stewardTier: 'guardian',
          trustScore: 0.9,
          lastHeartbeatSecsAgo: 30,
        },
        {
          nodeId: 'node-2',
          status: 'online',
          combinedScore: 0.9,
          stewardTier: 'steward',
          trustScore: 0.85,
          lastHeartbeatSecsAgo: 25,
        },
      ]);

      // Update node-1
      callHandleMessage({
        type: 'node_update',
        nodeId: 'node-1',
        status: 'degraded',
        combinedScore: 0.6,
      });

      const nodes = service.nodes();
      expect(nodes[0].status).toBe('degraded');
      expect(nodes[0].combinedScore).toBe(0.6);
      expect(nodes[1].status).toBe('online'); // Unchanged
    });

    it('should handle node_update message - node not found', () => {
      (service as any)._nodes.set([
        {
          nodeId: 'node-1',
          status: 'online',
          combinedScore: 0.85,
          stewardTier: 'guardian',
          trustScore: 0.9,
          lastHeartbeatSecsAgo: 30,
        },
      ]);

      // Try to update non-existent node
      callHandleMessage({
        type: 'node_update',
        nodeId: 'node-999',
        status: 'offline',
        combinedScore: 0,
      });

      // Should not throw, nodes unchanged
      expect(service.nodes().length).toBe(1);
      expect(service.nodes()[0].nodeId).toBe('node-1');
    });

    it('should handle cluster_update message', () => {
      callHandleMessage({
        type: 'cluster_update',
        onlineNodes: 10,
        totalNodes: 12,
        healthRatio: 0.833,
        avgTrustScore: 0.92,
        avgImpactScore: 0.78,
      });

      const cluster = service.cluster();
      expect(cluster?.onlineNodes).toBe(10);
      expect(cluster?.totalNodes).toBe(12);
      expect(cluster?.healthRatio).toBe(0.833);
      expect(cluster?.avgTrustScore).toBe(0.92);
      expect(cluster?.avgImpactScore).toBe(0.78);
    });

    it('should handle heartbeat message', () => {
      vi.spyOn(console, 'debug');

      callHandleMessage({ type: 'heartbeat' });

      expect(console.debug).toHaveBeenCalledWith('[DoorwayAdmin] Heartbeat received');
    });

    it('should handle pong message', () => {
      // Pong is a no-op, just ensure it doesn't throw
      expect(() => callHandleMessage({ type: 'pong' })).not.toThrow();
    });

    it('should handle error message', () => {
      vi.spyOn(console, 'error');

      callHandleMessage({
        type: 'error',
        message: 'Test error message',
      });

      expect(console.error).toHaveBeenCalledWith(
        '[DoorwayAdmin] Server error:',
        'Test error message'
      );
    });
  });

  describe('isDashboardMessage()', () => {
    const callIsDashboardMessage = (msg: unknown): boolean => {
      return (service as any).isDashboardMessage(msg);
    };

    it('should return true for valid dashboard message', () => {
      expect(callIsDashboardMessage({ type: 'heartbeat' })).toBe(true);
      expect(callIsDashboardMessage({ type: 'pong' })).toBe(true);
      expect(callIsDashboardMessage({ type: 'error', message: 'test' })).toBe(true);
    });

    it('should return false for null', () => {
      expect(callIsDashboardMessage(null)).toBe(false);
    });

    it('should return false for non-object', () => {
      expect(callIsDashboardMessage('string')).toBe(false);
      expect(callIsDashboardMessage(123)).toBe(false);
      expect(callIsDashboardMessage(undefined)).toBe(false);
    });

    it('should return false for object without type', () => {
      expect(callIsDashboardMessage({})).toBe(false);
      expect(callIsDashboardMessage({ data: 'test' })).toBe(false);
    });
  });
});

describe('DoorwayAdminService.getSelfHealing', () => {
  let service: DoorwayAdminService;
  let httpMock: HttpTestingController;

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [DoorwayAdminService, provideHttpClient(), provideHttpClientTesting()],
    });
    service = TestBed.inject(DoorwayAdminService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => httpMock.verify());

  it('GETs /admin/self-healing and returns the typed view', async () => {
    const { firstValueFrom } = await import('rxjs');
    const promise = firstValueFrom(service.getSelfHealing());
    const req = httpMock.expectOne(r => r.url.endsWith('/admin/self-healing'));
    expect(req.request.method).toBe('GET');
    req.flush({
      autoPreset: null,
      admission: null,
      upstreams: [],
      projector: { lagSeconds: 0, caughtUp: true, divergentAnchor: 0 },
      peers: [],
      render: { total: 0, degenerateRate: 0 },
      warmup: { inProgress: false, attempts: 0, completed: false, lastError: null },
      conductor: { connected: true, connectedWorkers: 1, totalWorkers: 1 },
    });
    const view = await promise;
    expect(view.projector.caughtUp).toBe(true);
    expect(view).toHaveProperty('peers');
  });
});
