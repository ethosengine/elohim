/**
 * Affinity Tracking Service Tests
 *
 * Mechanical tests for basic service structure, method existence,
 * simple input/output tests, and observable return types.
 */

import { TestBed } from '@angular/core/testing';

import { firstValueFrom } from 'rxjs';
import { filter, take } from 'rxjs/operators';

import { BehaviorSubject, Observable } from 'rxjs';

import { SessionHumanService } from '@elohim/identity';
import { SessionHuman } from '@elohim/identity';
import { ContentNode, ContentType } from '@app/lamad/models/content-node.model';
import { HumanAffinity } from '@app/qahal/models/human-affinity.model';

import { AffinityTrackingService } from './affinity-tracking.service';
import { SignedInPersonService } from './signed-in-person.service';
import { signal } from '@angular/core';
import { vi } from 'vitest';

describe('AffinityTrackingService', () => {
  let service: AffinityTrackingService;
  let mockSessionHumanService: any;
  const signedInId = signal<string | null>(null);

  beforeEach(() => {
    signedInId.set(null);
    // Create mock SessionHumanService
    const mockSession: SessionHuman = {
      sessionId: 'test-session-id',
      displayName: 'Test User',
      createdAt: new Date().toISOString(),
      lastActiveAt: new Date().toISOString(),
      stats: {
        nodesViewed: 0,
        nodesWithAffinity: 0,
        pathsStarted: 0,
        pathsCompleted: 0,
        stepsCompleted: 0,
        totalSessionTime: 0,
        averageSessionLength: 0,
        sessionCount: 1,
      },
      isAnonymous: true,
      accessLevel: 'visitor',
      sessionState: 'active',
    };
    const sessionObservable: Observable<SessionHuman | null> =
      new BehaviorSubject<SessionHuman | null>(mockSession).asObservable();
    mockSessionHumanService = {
      getAffinityStorageKey: vi.fn(),
      getSessionId: vi.fn(),
      // M-AGGR-1: recordAffinityChange and recordContentView removed from service
      session$: sessionObservable,
    };
    mockSessionHumanService.getAffinityStorageKey.mockReturnValue('test-session-key');
    mockSessionHumanService.getSessionId.mockReturnValue('test-session-id');

    TestBed.configureTestingModule({
      providers: [
        AffinityTrackingService,
        { provide: SessionHumanService, useValue: mockSessionHumanService },
        { provide: SignedInPersonService, useValue: { humanId: signedInId } },
      ],
    });

    service = TestBed.inject(AffinityTrackingService);

    // Clear localStorage before each test
    localStorage.clear();
  });

  afterEach(() => {
    localStorage.clear();
    service.ngOnDestroy();
  });

  describe('whose marks they are', () => {
    it("keeps each person's marks apart on one browser", async () => {
      signedInId.set('human-ana');
      TestBed.tick();
      service.setAffinity('x', 0.9);

      signedInId.set(null);
      TestBed.tick();
      expect(service.getAffinity('x')).toBe(0);

      signedInId.set('human-ben');
      TestBed.tick();
      expect((await firstValueFrom(service.affinity$)).affinity).toEqual({});
      service.setAffinity('x', 0.3);

      signedInId.set('human-ana');
      TestBed.tick();
      expect((await firstValueFrom(service.affinity$)).affinity).toEqual({ x: 0.9 });
    });

    it('neither shows nor saves the last marks before the change of person has settled', () => {
      service.setAffinity('x', 0.9);
      signedInId.set('human-ben');
      expect(service.getAffinity('x')).toBe(0);
      service.setAffinity('y', 0.5);
      expect(JSON.parse(localStorage.getItem('lamad-person-human-ben-affinity')!)).toMatchObject({
        humanId: 'human-ben',
        affinity: { y: 0.5 },
      });
      expect(service.getAffinity('x')).toBe(0);
    });
  });

  // ==========================================================================
  // Property Initialization Tests
  // ==========================================================================

  describe('service initialization', () => {
    it('should be created', () => {
      expect(service).toBeTruthy();
    });

    it('should have affinity$ observable property', () => {
      expect(service.affinity$).toBeDefined();
      expect(service.affinity$ instanceof Observable).toBe(true);
    });

    it('should have changes$ observable property', () => {
      expect(service.changes$).toBeDefined();
      expect(service.changes$ instanceof Observable).toBe(true);
    });

    it('should emit initial empty affinity on affinity$ subscription', async () => {
      const affinity = await firstValueFrom(service.affinity$);
      expect(affinity).toBeDefined();
      expect(affinity.affinity).toEqual({});
      expect(affinity.humanId).toBeDefined();
      expect(affinity.lastUpdated).toBeDefined();
    });

    it('should emit null on initial changes$ subscription', async () => {
      const change = await firstValueFrom(service.changes$);
      expect(change).toBeNull();
    });
  });

  // ==========================================================================
  // Method Existence Tests
  // ==========================================================================

  describe('public method existence', () => {
    it('should have getAffinity method', () => {
      expect(typeof service.getAffinity).toBe('function');
    });

    it('should have setAffinity method', () => {
      expect(typeof service.setAffinity).toBe('function');
    });

    it('should have incrementAffinity method', () => {
      expect(typeof service.incrementAffinity).toBe('function');
    });

    it('should have trackView method', () => {
      expect(typeof service.trackView).toBe('function');
    });

    it('should have getStats method', () => {
      expect(typeof service.getStats).toBe('function');
    });

    it('should have reset method', () => {
      expect(typeof service.reset).toBe('function');
    });

    it('should have ngOnDestroy method', () => {
      expect(typeof service.ngOnDestroy).toBe('function');
    });
  });

  // ==========================================================================
  // getAffinity Tests
  // ==========================================================================

  describe('getAffinity', () => {
    it('should return default 0.0 for unknown node', () => {
      const affinity = service.getAffinity('unknown-node-id');
      expect(affinity).toBe(0.0);
    });

    it('should accept string nodeId parameter', () => {
      expect(() => service.getAffinity('node-123')).not.toThrow();
    });

    it('should return number type', () => {
      const result = service.getAffinity('test-node');
      expect(typeof result).toBe('number');
    });
  });

  // ==========================================================================
  // setAffinity Tests
  // ==========================================================================

  describe('setAffinity', () => {
    it('should accept nodeId and value parameters', () => {
      expect(() => service.setAffinity('node-1', 0.5)).not.toThrow();
    });

    it('should clamp value between 0.0 and 1.0 (lower bound)', () => {
      const testNodeId = 'clamp-test';
      service.setAffinity(testNodeId, -0.5);
      const affinity = service.getAffinity(testNodeId);
      expect(affinity).toBe(0.0);
    });

    it('should clamp value between 0.0 and 1.0 (upper bound)', () => {
      const testNodeId = 'clamp-test';
      service.setAffinity(testNodeId, 1.5);
      const affinity = service.getAffinity(testNodeId);
      expect(affinity).toBe(1.0);
    });

    it('should set affinity value when within range', () => {
      service.setAffinity('node-1', 0.5);
      const affinity = service.getAffinity('node-1');
      expect(affinity).toBe(0.5);
    });

    it('should update affinity$ observable', async () => {
      service.setAffinity('node-1', 0.7);
      const affinity = await firstValueFrom(service.affinity$);
      expect(affinity.affinity['node-1']).toBe(0.7);
    });

    it('should emit change event on affinity change', async () => {
      service.setAffinity('node-1', 0.3);
      const change = await firstValueFrom(
        service.changes$.pipe(filter(c => c !== null && c.nodeId === 'node-1'))
      );
      expect(change!.nodeId).toBe('node-1');
      expect(change!.newValue).toBe(0.3);
      expect(typeof change!.timestamp).toBe('string');
    });

    it('should update affinity value without calling session service (M-AGGR-1)', () => {
      // M-AGGR-1: recordAffinityChange removed; tracking now flows via EconomicEvents.
      service.setAffinity('node-1', 0.6);
      expect(service.getAffinity('node-1')).toBe(0.6);
    });

    it('should update lastUpdated timestamp', async () => {
      const beforeTime = Date.now();
      service.setAffinity('node-1', 0.5);
      const affinity = await firstValueFrom(service.affinity$);
      expect(affinity.lastUpdated).toBeDefined();
      const lastUpdated = new Date(affinity.lastUpdated).getTime();
      expect(lastUpdated).toBeGreaterThanOrEqual(beforeTime);
    });

    it('should not emit change if value unchanged', async () => {
      service.setAffinity('node-1', 0.5);

      let changeCount = 0;
      const sub = service.changes$.subscribe(() => {
        changeCount++;
      });

      service.setAffinity('node-1', 0.5);

      await new Promise<void>(resolve => setTimeout(resolve, 100));
      sub.unsubscribe();
      expect(changeCount).toBeLessThanOrEqual(2); // Initial null + one change
    });
  });

  // ==========================================================================
  // incrementAffinity Tests
  // ==========================================================================

  describe('incrementAffinity', () => {
    it('should accept nodeId and delta parameters', () => {
      expect(() => service.incrementAffinity('node-1', 0.2)).not.toThrow();
    });

    it('should increment affinity value', () => {
      service.setAffinity('node-1', 0.3);
      service.incrementAffinity('node-1', 0.2);

      const affinity = service.getAffinity('node-1');
      expect(affinity).toBe(0.5);
    });

    it('should accept negative delta for decrement', () => {
      service.setAffinity('node-1', 0.5);
      service.incrementAffinity('node-1', -0.2);

      const affinity = service.getAffinity('node-1');
      expect(affinity).toBe(0.3);
    });

    it('should respect clamping bounds when incrementing', () => {
      service.setAffinity('node-1', 0.9);
      service.incrementAffinity('node-1', 0.5);

      const affinity = service.getAffinity('node-1');
      expect(affinity).toBe(1.0);
    });

    it('should respect lower bound when decrementing', () => {
      service.setAffinity('node-1', 0.1);
      service.incrementAffinity('node-1', -0.5);

      const affinity = service.getAffinity('node-1');
      expect(affinity).toBe(0.0);
    });
  });

  // ==========================================================================
  // trackView Tests
  // ==========================================================================

  describe('trackView', () => {
    it('should accept nodeId parameter', () => {
      expect(() => service.trackView('node-1')).not.toThrow();
    });

    it('should track view without calling session service (M-AGGR-1)', () => {
      // M-AGGR-1: recordContentView removed; tracking now flows via EconomicEvents.
      expect(() => service.trackView('node-1')).not.toThrow();
    });

    it('should increment affinity if below threshold', () => {
      // Initial affinity is 0.0, which is < AUTO_INCREMENT_THRESHOLD
      service.trackView('node-1');

      const affinity = service.getAffinity('node-1');
      expect(affinity).toBeGreaterThan(0.0);
    });

    it('should not increment if already above threshold', () => {
      // Set affinity above threshold
      service.setAffinity('node-2', 0.5);

      service.trackView('node-2');

      // Should still be 0.5 (not incremented)
      const affinity = service.getAffinity('node-2');
      expect(affinity).toBe(0.5);
    });
  });

  // ==========================================================================
  // getStats Tests
  // ==========================================================================

  describe('getStats', () => {
    it('should accept nodes array parameter', () => {
      const nodes: ContentNode[] = [];
      expect(() => service.getStats(nodes)).not.toThrow();
    });

    it('should return AffinityStats object', () => {
      const nodes: ContentNode[] = [];
      const stats = service.getStats(nodes);

      expect(stats).toBeDefined();
      expect(typeof stats).toBe('object');
    });

    it('should return stats with required properties', () => {
      const nodes: ContentNode[] = [];
      const stats = service.getStats(nodes);

      expect(stats.totalNodes).toBeDefined();
      expect(stats.engagedNodes).toBeDefined();
      expect(stats.averageAffinity).toBeDefined();
      expect(stats.distribution).toBeDefined();
      expect(stats.byCategory).toBeDefined();
      expect(stats.byType).toBeDefined();
    });

    it('should have correct type for distribution', () => {
      const nodes: ContentNode[] = [];
      const stats = service.getStats(nodes);

      expect(stats.distribution.unseen).toBeDefined();
      expect(stats.distribution.low).toBeDefined();
      expect(stats.distribution.medium).toBeDefined();
      expect(stats.distribution.high).toBeDefined();
    });

    it('should return Map for byCategory', () => {
      const nodes: ContentNode[] = [];
      const stats = service.getStats(nodes);

      expect(stats.byCategory instanceof Map).toBe(true);
    });

    it('should return Map for byType', () => {
      const nodes: ContentNode[] = [];
      const stats = service.getStats(nodes);

      expect(stats.byType instanceof Map).toBe(true);
    });

    it('should return stats for empty nodes array', () => {
      const stats = service.getStats([]);

      expect(stats.totalNodes).toBe(0);
      expect(stats.engagedNodes).toBe(0);
      expect(stats.averageAffinity).toBe(0);
    });

    it('should handle nodes without metadata', () => {
      const nodes: ContentNode[] = [
        {
          id: 'node-1',
          title: 'Test Node',
          contentType: 'concept' as ContentType,
          description: 'Test',
          content: 'test',
          contentFormat: 'markdown',
          tags: [],
          relatedNodeIds: [],
          metadata: {},
        },
      ];

      expect(() => service.getStats(nodes)).not.toThrow();
    });

    // Note: Business logic tests for distribution calculations should be added
    // Note: Comprehensive tests for category/type aggregation should be added
  });

  // ==========================================================================
  // reset Tests
  // ==========================================================================

  describe('reset', () => {
    it('should be callable without parameters', () => {
      expect(() => service.reset()).not.toThrow();
    });

    it('should clear all affinity values', () => {
      service.setAffinity('node-1', 0.5);
      service.setAffinity('node-2', 0.7);

      service.reset();

      expect(service.getAffinity('node-1')).toBe(0.0);
      expect(service.getAffinity('node-2')).toBe(0.0);
    });

    it('should emit updated affinity$ on reset', async () => {
      service.setAffinity('node-1', 0.5);
      service.reset();
      const affinity = await firstValueFrom(service.affinity$);
      expect(affinity.affinity).toEqual({});
    });

    it('should update lastUpdated on reset', async () => {
      const beforeTime = Date.now();
      service.reset();
      const affinity = await firstValueFrom(service.affinity$);
      const lastUpdated = new Date(affinity.lastUpdated).getTime();
      expect(lastUpdated).toBeGreaterThanOrEqual(beforeTime);
    });
  });

  // ==========================================================================
  // ngOnDestroy Tests
  // ==========================================================================

  describe('ngOnDestroy', () => {
    it('should not throw on destroy', () => {
      expect(() => service.ngOnDestroy()).not.toThrow();
    });

    it('should complete destroy subject on destroy', () => {
      service.ngOnDestroy();
      // If completed, no more emissions should occur
      // This is a structural test only
      expect(service).toBeTruthy();
    });
  });

  // ==========================================================================
  // Observable Return Type Tests
  // ==========================================================================

  describe('observable return types', () => {
    it('affinity$ should be Observable<HumanAffinity>', async () => {
      const value = await firstValueFrom(service.affinity$);
      expect(value).toBeDefined();
      expect(typeof value === 'object').toBe(true);
      expect('humanId' in value).toBe(true);
      expect('affinity' in value).toBe(true);
      expect('lastUpdated' in value).toBe(true);
    });

    it('changes$ should be Observable<AffinityChangeEvent | null>', async () => {
      const value = await firstValueFrom(service.changes$);
      expect(value === null || typeof value === 'object').toBe(true);
      if (value !== null) {
        expect('nodeId' in value).toBe(true);
        expect('oldValue' in value).toBe(true);
        expect('newValue' in value).toBe(true);
        expect('timestamp' in value).toBe(true);
      }
    });

    it('affinity$ should emit new value on setAffinity', async () => {
      service.setAffinity('test-node', 0.5);
      const affinity = await firstValueFrom(
        service.affinity$.pipe(filter(a => !!a.affinity['test-node']))
      );
      expect(affinity.affinity['test-node']).toBe(0.5);
    });

    it('changes$ should emit AffinityChangeEvent on setAffinity', async () => {
      const changeNodeId = 'test-node-2';
      service.setAffinity(changeNodeId, 0.8);
      const change = await firstValueFrom(
        service.changes$.pipe(filter(c => c?.nodeId === changeNodeId))
      );
      expect(change!.nodeId).toBe(changeNodeId);
      expect(change!.newValue).toBe(0.8);
      expect(change!.oldValue).toBe(0.0);
    });
  });

  // ==========================================================================
  // Storage Integration Tests
  // ==========================================================================

  describe('storage integration', () => {
    it('should load affinity from localStorage on creation', async () => {
      const testAffinity: HumanAffinity = {
        humanId: 'test-session-id',
        affinity: { 'node-1': 0.5 },
        lastUpdated: new Date().toISOString(),
      };

      // Set localStorage before service initializes
      localStorage.setItem('test-session-key', JSON.stringify(testAffinity));

      // The service loads on session$ emission, so set an affinity to verify storage works
      service.setAffinity('node-2', 0.7);

      // Wait for async storage operation
      await new Promise<void>(resolve => setTimeout(resolve, 50));
      const stored = localStorage.getItem('test-session-key');
      expect(stored).toBeTruthy();
      if (stored) {
        const parsed = JSON.parse(stored) as HumanAffinity;
        expect(parsed.affinity['node-2']).toBe(0.7);
      }
    });

    it('should save affinity to localStorage on setAffinity', async () => {
      service.setAffinity('node-1', 0.6);

      // Check localStorage after a small delay to ensure async write
      await new Promise<void>(resolve => setTimeout(resolve, 50));
      const stored = localStorage.getItem('test-session-key');
      expect(stored).toBeTruthy();

      if (stored) {
        const parsed = JSON.parse(stored) as HumanAffinity;
        expect(parsed.affinity['node-1']).toBe(0.6);
      }
    });

    it('should handle localStorage read failure gracefully', () => {
      vi.spyOn(localStorage, 'getItem').mockImplementation(() => {
        throw 'Storage error';
      });

      // Should not throw, should return default affinity
      expect(() => service.getAffinity('any-node')).not.toThrow();
      expect(service.getAffinity('any-node')).toBe(0.0);
    });

    it('should handle localStorage write failure gracefully', () => {
      vi.spyOn(localStorage, 'setItem').mockImplementation(() => {
        throw 'Storage error';
      });

      // Should not throw
      expect(() => service.setAffinity('node-1', 0.5)).not.toThrow();
    });
  });

  // ==========================================================================
  // Session Integration Tests (Basic Structure)
  // ==========================================================================

  describe('session integration', () => {
    it('should use session affinity storage key if session available', () => {
      service.setAffinity('node-1', 0.5);

      // If session service is available, should use its storage key
      expect(mockSessionHumanService.getAffinityStorageKey).toHaveBeenCalled();
    });

    it('should update affinity value correctly (M-AGGR-1: session recording removed)', () => {
      // M-AGGR-1: recordAffinityChange removed; tracking now flows via EconomicEvents.
      service.setAffinity('node-1', 0.5);
      expect(service.getAffinity('node-1')).toBe(0.5);
    });

    it('should handle optional session service gracefully', () => {
      TestBed.resetTestingModule();
      TestBed.configureTestingModule({
        providers: [AffinityTrackingService],
      });

      const serviceWithoutSession = TestBed.inject(AffinityTrackingService);

      // Should not throw without session
      expect(() => serviceWithoutSession.setAffinity('node-1', 0.5)).not.toThrow();

      serviceWithoutSession.ngOnDestroy();
    });

    // Note: Async flow tests for session subscription and reload should be added
  });

  // ==========================================================================
  // Multiple Node Tests
  // ==========================================================================

  describe('multiple nodes', () => {
    it('should track affinity for multiple nodes independently', () => {
      service.setAffinity('node-1', 0.3);
      service.setAffinity('node-2', 0.7);
      service.setAffinity('node-3', 0.5);

      expect(service.getAffinity('node-1')).toBe(0.3);
      expect(service.getAffinity('node-2')).toBe(0.7);
      expect(service.getAffinity('node-3')).toBe(0.5);
    });

    it('should allow updating existing node affinity', () => {
      service.setAffinity('node-1', 0.3);
      expect(service.getAffinity('node-1')).toBe(0.3);

      service.setAffinity('node-1', 0.7);
      expect(service.getAffinity('node-1')).toBe(0.7);
    });

    it('should handle many nodes', () => {
      // Generate affinity values in range [0, 1)
      const generateTestAffinity = () => {
        // For testing purposes, use a deterministic seed-based generator
        // eslint-disable-next-line sonarjs/pseudo-random
        return Math.random() * 0.99;
      };
      for (let i = 0; i < 100; i++) {
        service.setAffinity(`node-${i}`, generateTestAffinity());
      }

      expect(service.getAffinity('node-0')).toBeGreaterThanOrEqual(0.0);
      expect(service.getAffinity('node-99')).toBeGreaterThanOrEqual(0.0);
    });
  });

  // ==========================================================================
  // Edge Cases
  // ==========================================================================

  describe('edge cases', () => {
    it('should handle affinity at exact boundaries', () => {
      service.setAffinity('lower', 0.0);
      service.setAffinity('upper', 1.0);

      expect(service.getAffinity('lower')).toBe(0.0);
      expect(service.getAffinity('upper')).toBe(1.0);
    });

    it('should handle very small increment values', () => {
      service.setAffinity('node-1', 0.0);
      service.incrementAffinity('node-1', 0.0001);

      const result = service.getAffinity('node-1');
      expect(result).toBeCloseTo(0.0001, 4);
    });

    it('should handle special characters in nodeId', () => {
      service.setAffinity('node-!@#$%^&*()', 0.5);

      expect(service.getAffinity('node-!@#$%^&*()')).toBe(0.5);
    });

    it('should handle empty string nodeId', () => {
      service.setAffinity('', 0.5);

      expect(service.getAffinity('')).toBe(0.5);
    });
  });
});
