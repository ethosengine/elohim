/**
 * Doorway Registry Service Tests
 *
 * Tests gateway discovery, selection, and health checking.
 */

import { TestBed } from '@angular/core/testing';
import { provideHttpClientTesting, HttpTestingController } from '@angular/common/http/testing';
import { DoorwayRegistryService } from './doorway-registry.service';
import { HolochainClientService } from '../../elohim/services/holochain-client.service';
import { signal } from '@angular/core';
import { environment } from '../../../environments/environment';
import {
  BOOTSTRAP_DOORWAYS,
  sortDoorwaysByRelevance,
  type DoorwayInfo,
} from '../models/doorway.model';
import { vi, Mock } from 'vitest';
import { provideHttpClient } from '@angular/common/http';

describe('DoorwayRegistryService', () => {
  let service: DoorwayRegistryService;
  let httpMock: HttpTestingController;
  let mockHolochainClient: any;
  let localStorageMock: { [key: string]: string };

  const mockDoorway: DoorwayInfo = {
    id: 'doorway-1',
    name: 'Test Doorway',
    url: 'https://doorway.example.com',
    description: 'A test doorway',
    region: 'north-america',
    operator: 'Test Operator',
    features: ['premium-content', 'high-availability'],
    status: 'online',
    registrationOpen: true,
    vouchCount: 10,
  };

  const mockDoorway2: DoorwayInfo = {
    id: 'doorway-2',
    name: 'Secondary Doorway',
    url: 'https://doorway2.example.com',
    description: 'Another test doorway',
    region: 'europe',
    operator: 'EU Operator',
    features: ['premium-content'],
    status: 'online',
    registrationOpen: true,
    vouchCount: 5,
  };

  /** Load the list while every doorway that is asked stays unreachable. */
  const loadUnanswered = async (): Promise<DoorwayInfo[]> => {
    let loading = true;
    const load = service.loadDoorways().finally(() => (loading = false));
    while (loading) {
      httpMock.match(() => true).forEach(r => r.error(new ProgressEvent('error')));
      await new Promise(resolve => setTimeout(resolve, 0));
    }
    return load;
  };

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

    // Create mock Holochain client
    const isConnectedSignal = signal(false);
    mockHolochainClient = {
      callZome: vi.fn(),
      isConnected: vi.fn().mockImplementation(() => isConnectedSignal()),
    };
    mockHolochainClient.callZome.mockReturnValue(
      Promise.resolve({ success: false, error: 'Not connected' })
    );

    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        DoorwayRegistryService,
        { provide: HolochainClientService, useValue: mockHolochainClient },
      ],
    });

    service = TestBed.inject(DoorwayRegistryService);
    httpMock = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    // Cancel any pending requests left over from async service internals
    httpMock.match(() => true).forEach(r => r.error(new ProgressEvent('error')));
    httpMock.verify();
  });

  // ==========================================================================
  // Initial State Tests
  // ==========================================================================

  describe('initial state', () => {
    it('should be created', () => {
      expect(service).toBeTruthy();
    });

    it('should start with empty doorways list', () => {
      expect(service.doorways().length).toBe(0);
    });

    it('should start with no selection', () => {
      expect(service.selected()).toBeNull();
      expect(service.hasSelection()).toBe(false);
    });

    it('should start not loading', () => {
      expect(service.isLoading()).toBe(false);
    });

    it('should start without error', () => {
      expect(service.error()).toBeNull();
    });

    it('should expose computed signals', () => {
      expect(service.selectedUrl()).toBeNull();
      expect(service.doorwaysWithHealth()).toEqual([]);
    });
  });

  // ==========================================================================
  // Selection Tests
  // ==========================================================================

  describe('selectDoorway', () => {
    it('should set selected doorway', () => {
      service.selectDoorway(mockDoorway);

      expect(service.selected()).not.toBeNull();
      expect(service.selected()?.doorway).toEqual(mockDoorway);
      expect(service.hasSelection()).toBe(true);
    });

    it('should expose selected URL', () => {
      service.selectDoorway(mockDoorway);

      expect(service.selectedUrl()).toBe('https://doorway.example.com');
    });

    it('should persist selection to localStorage', () => {
      service.selectDoorway(mockDoorway);

      expect(Storage.prototype.setItem).toHaveBeenCalled();
    });

    it('should mark explicit selection', () => {
      service.selectDoorway(mockDoorway, true);

      expect(service.selected()?.isExplicit).toBe(true);
    });

    it('should mark implicit selection', () => {
      service.selectDoorway(mockDoorway, false);

      expect(service.selected()?.isExplicit).toBe(false);
    });

    it('should record selection timestamp', () => {
      const before = new Date().toISOString();
      service.selectDoorway(mockDoorway);
      const after = new Date().toISOString();

      const selection = service.selected();
      expect(selection?.selectedAt).toBeDefined();
      // Verify timestamp is between before and after
      expect(selection?.selectedAt! >= before).toBe(true);
      expect(selection?.selectedAt! <= after).toBe(true);
    });
  });

  describe('clearSelection', () => {
    it('should clear selected doorway', () => {
      service.selectDoorway(mockDoorway);
      expect(service.hasSelection()).toBe(true);

      service.clearSelection();

      expect(service.selected()).toBeNull();
      expect(service.hasSelection()).toBe(false);
      expect(service.selectedUrl()).toBeNull();
    });

    it('should remove from localStorage', () => {
      service.selectDoorway(mockDoorway);
      service.clearSelection();

      expect(Storage.prototype.removeItem).toHaveBeenCalled();
    });
  });

  // ==========================================================================
  // Select By URL Tests
  // ==========================================================================

  describe('selectDoorwayByUrl', () => {
    it('should select a known doorway by URL', async () => {
      // Load doorways first so there are known ones
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway] })
      );
      await service.loadDoorways();

      service.selectDoorwayByUrl('https://doorway.example.com');

      expect(service.hasSelection()).toBe(true);
      expect(service.selectedUrl()).toBe('https://doorway.example.com');
      expect(service.selected()?.isExplicit).toBe(false);
    });

    // This test previously asserted that ANY url became a selection ("create a
    // minimal entry for unknown URL"). That is the hole: `selectDoorwayByUrl` is
    // reachable from a typed identifier, and a selection becomes the origin a
    // plaintext password is POSTed to. Adopting an unknown host now requires a
    // probe, so the synchronous path refuses.
    it('refuses an unknown URL, and writes nothing', () => {
      const before = localStorage.getItem('elohim-doorway-url');

      service.selectDoorwayByUrl('https://unknown-doorway.example.com');

      expect(service.hasSelection()).toBe(false);
      expect(service.selectedUrl()).toBeNull();
      expect(localStorage.getItem('elohim-doorway-url')).toBe(before);
    });

    it('refuses an attacker host that merely contains a known one', () => {
      service.selectDoorwayByUrl('https://doorway.example.com.evil.tld');

      expect(service.hasSelection()).toBe(false);
      expect(service.selectedUrl()).toBeNull();
    });

    it('leaves an existing verified selection intact when an unknown URL is offered', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway] })
      );
      await service.loadDoorways();
      service.selectDoorwayByUrl('https://doorway.example.com');
      expect(service.selectedUrl()).toBe('https://doorway.example.com');

      service.selectDoorwayByUrl('https://unknown-doorway.example.com');

      // Not merely "no new selection" — the good one must survive.
      expect(service.selectedUrl()).toBe('https://doorway.example.com');
    });

    it('should not re-select if already selected', () => {
      service.selectDoorwayByUrl('https://doorway.example.com');
      const firstSelection = service.selected();

      service.selectDoorwayByUrl('https://doorway.example.com');
      const secondSelection = service.selected();

      // Should be same selection (not re-created)
      expect(firstSelection?.selectedAt).toBe(secondSelection?.selectedAt);
    });
  });

  // ==========================================================================
  // Lookup Tests
  // ==========================================================================

  describe('getDoorwayById', () => {
    it('should return doorway by ID', async () => {
      await loadUnanswered();

      // Bootstrap doorways should be available
      const doorways = service.doorways();
      if (doorways.length > 0) {
        const found = service.getDoorwayById(doorways[0].id);
        expect(found).toBeDefined();
      }
    });

    it('should return undefined for unknown ID', () => {
      const found = service.getDoorwayById('unknown-id');
      expect(found).toBeUndefined();
    });
  });

  describe('getDoorwayByUrl', () => {
    it('should return doorway by URL', async () => {
      await loadUnanswered();

      const doorways = service.doorways();
      if (doorways.length > 0) {
        const found = service.getDoorwayByUrl(doorways[0].url);
        expect(found).toBeDefined();
      }
    });

    it('should return undefined for unknown URL', () => {
      const found = service.getDoorwayByUrl('https://unknown.example.com');
      expect(found).toBeUndefined();
    });
  });

  // ==========================================================================
  // Load Doorways Tests
  // ==========================================================================

  describe('loadDoorways', () => {
    it('should set loading state while loading', async () => {
      await loadUnanswered();
      expect(service.isLoading()).toBe(false);
    });

    it('should try DHT first when Holochain connected', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway, mockDoorway2] })
      );

      const result = await service.loadDoorways();

      expect(mockHolochainClient.callZome).toHaveBeenCalledWith(
        expect.objectContaining({
          zomeName: 'infrastructure',
          fnName: 'get_doorways_by_region',
        })
      );
      expect(result.length).toBe(2);
    });

    it('should fall back to REST API when DHT fails', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: false, error: 'DHT error' })
      );

      const loadPromise = service.loadDoorways();

      // Wait for async operations to settle, then flush pending requests
      await new Promise(resolve => setTimeout(resolve, 0));

      // Flush all pending registry requests
      const requests = httpMock.match(req => req.url.includes('/registry/doorways'));
      requests.forEach(r => r.flush([mockDoorway]));

      // Flush any remaining requests
      const remaining = httpMock.match(() => true);
      remaining.forEach(r => r.error(new ProgressEvent('error')));

      const result = await loadPromise;
      expect(result.length).toBeGreaterThan(0);
    });

    it('should use bootstrap list as last resort', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(false);

      const result = await loadUnanswered();

      // Should get bootstrap doorways
      expect(result.length).toBeGreaterThan(0);
    });

    it('should cache results', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway] })
      );

      await service.loadDoorways();

      expect(Storage.prototype.setItem).toHaveBeenCalled();
    });

    it('should clear error on successful load', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway] })
      );

      await service.loadDoorways();

      expect(service.error()).toBeNull();
    });
  });

  it('says nothing about a doorway it knows but has not asked', async () => {
    service.selectDoorwayByUrl(environment.client!.doorwayUrl!);
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => ({ doorways: [{ id: 'heard-of', url: 'https://heard-of.example' }] }),
      })
    );

    await loadUnanswered();
    vi.unstubAllGlobals();

    const known = service.doorwaysWithHealth();
    expect(known.map(d => d.id)).toContain('heard-of');
    // The selected one, the built-in ones and the one heard of.
    expect(known).toHaveLength(BOOTSTRAP_DOORWAYS.length + 2);
    for (const { status, registrationOpen, isReachable, lastHealthCheck } of known) {
      expect({ status, registrationOpen, isReachable, lastHealthCheck }).toEqual({
        status: 'unknown',
        registrationOpen: undefined,
        isReachable: null,
        lastHealthCheck: null,
      });
    }
  });

  it('lists each doorway once, whatever name or id another doorway gives it', async () => {
    // Chosen before, and kept under the id the doorway has for itself.
    service.selectDoorway({ ...mockDoorway, id: 'apex', url: 'https://elohim.host' });
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue({
        ok: true,
        json: async () => ({
          doorways: [
            { id: 'apex-by-its-peer', url: 'https://elohim.host/' },
            { id: 'alpha-by-its-peer', url: 'https://alpha.elohim.host' },
          ],
        }),
      })
    );

    await loadUnanswered();
    vi.unstubAllGlobals();

    const listed = service.doorwaysWithHealth();
    expect(listed.map(d => d.url).sort()).toEqual([
      'https://doorway-alpha.elohim.host',
      'https://elohim.host',
    ]);
    // The page marks the doorway in use by its id.
    expect(listed.find(d => d.url === 'https://elohim.host')?.id).toBe('apex');
  });

  it('chooses no doorway for the person, and offers alpha first', async () => {
    expect(service.selectedUrl()).toBeNull();
    expect(sortDoorwaysByRelevance(BOOTSTRAP_DOORWAYS)[0].url).toBe(
      'https://doorway-alpha.elohim.host'
    );
  });

  // ==========================================================================
  // Health Check Tests
  // ==========================================================================

  describe('refreshHealth', () => {
    it('should do nothing if no doorways loaded', async () => {
      await service.refreshHealth();

      expect(service.doorwaysWithHealth().length).toBe(0);
    });

    it('should check health of all doorways', async () => {
      // Load doorways first
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway, mockDoorway2] })
      );

      await service.loadDoorways();

      // Refresh health
      const healthPromise = service.refreshHealth();

      // Respond to health checks
      const healthRequests = httpMock.match(req => req.url.includes('/health'));
      healthRequests.forEach(r => r.flush({ status: 'online', registrationOpen: true }));

      await healthPromise;

      const withHealth = service.doorwaysWithHealth();
      expect(withHealth.length).toBe(2);
    });
  });

  // ==========================================================================
  // Validation Tests
  // ==========================================================================

  describe('validateDoorway', () => {
    it('should validate a working doorway URL', async () => {
      const validatePromise = service.validateDoorway('https://new-doorway.example.com');

      const req = httpMock.expectOne('https://new-doorway.example.com/health');
      req.flush({ status: 'online', registrationOpen: true, userCount: 100 });

      const result = await validatePromise;

      expect(result.isValid).toBe(true);
      expect(result.doorway).toBeDefined();
      expect(result.doorway?.status).toBe('online');
    });

    it('should return error for unreachable doorway', async () => {
      const validatePromise = service.validateDoorway('https://bad-doorway.example.com');

      const req = httpMock.expectOne('https://bad-doorway.example.com/health');
      req.error(new ProgressEvent('error'));

      const result = await validatePromise;

      expect(result.isValid).toBe(false);
      expect(result.error).toBeDefined();
    });

    it('should normalize URL (remove trailing slash)', async () => {
      const validatePromise = service.validateDoorway('https://doorway.example.com/');

      const req = httpMock.expectOne('https://doorway.example.com/health');
      req.flush({ status: 'online' });

      const result = await validatePromise;
      expect(result.doorway?.url).toBe('https://doorway.example.com');
    });
  });

  // ==========================================================================
  // Session Restoration Tests
  // ==========================================================================

  describe('session restoration', () => {
    it('should restore selection from localStorage on init', () => {
      // Set up localStorage before creating service
      const storedSelection = JSON.stringify({
        doorway: mockDoorway,
        selectedAt: new Date().toISOString(),
        isExplicit: true,
      });
      localStorageMock['elohim_doorway_url'] = storedSelection;

      // Re-create service to trigger restoration
      service = TestBed.inject(DoorwayRegistryService);

      // Check localStorage.getItem was called
      expect(Storage.prototype.getItem).toHaveBeenCalled();
    });
  });

  // ==========================================================================
  // Computed Signals Tests
  // ==========================================================================

  describe('computed signals', () => {
    it('doorwaysWithHealth should include health info', async () => {
      (mockHolochainClient.isConnected as Mock).mockReturnValue(true);
      mockHolochainClient.callZome.mockReturnValue(
        Promise.resolve({ success: true, data: [mockDoorway] })
      );

      await service.loadDoorways();

      const withHealth = service.doorwaysWithHealth();
      expect(withHealth.length).toBe(1);
      expect(withHealth[0]).toEqual(
        expect.objectContaining({
          id: 'doorway-1',
          name: 'Test Doorway',
        })
      );
    });

    it('hasSelection should be true when selected', () => {
      expect(service.hasSelection()).toBe(false);

      service.selectDoorway(mockDoorway);

      expect(service.hasSelection()).toBe(true);
    });
  });
});
