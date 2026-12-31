import { vi } from 'vitest';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { NO_ERRORS_SCHEMA } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { provideRouter } from '@angular/router';
import * as maplibregl from 'maplibre-gl';
import { Subject, of, throwError } from 'rxjs';

import { SpatialMapComponent } from './spatial-map.component';
import { PlacesApiService } from '../../services/places-api.service';
import { SpatialDashboardApiService } from '../../services/spatial-dashboard-api.service';
import type { SpatialDashboardView, PlaceDashboardEntry } from '@elohim/storage-client';

// ---------------------------------------------------------------------------
// MapLibre GL mock — prevents real canvas/WebGL operations in jsdom
// ---------------------------------------------------------------------------
vi.mock('maplibre-gl', () => {
  const mockMap = {
    addControl: vi.fn(),
    on: vi.fn(),
    getCanvas: vi.fn(() => ({ style: {} })),
    loaded: vi.fn(() => true),
    addSource: vi.fn(),
    addLayer: vi.fn(),
    getSource: vi.fn(() => null),
    getLayer: vi.fn(() => null),
    removeLayer: vi.fn(),
    removeSource: vi.fn(),
    flyTo: vi.fn(),
    remove: vi.fn(),
  };
  // maplibre-gl 6 is ESM-only with named exports (no default export).
  return {
    Map: vi.fn(function () {
      return mockMap;
    }),
    NavigationControl: vi.fn(function () {
      return {};
    }),
  };
});

// ---------------------------------------------------------------------------
// Test data
// ---------------------------------------------------------------------------

function makeDashboardEntry(overrides: Partial<PlaceDashboardEntry> = {}): PlaceDashboardEntry {
  return {
    id: 'place-1',
    name: 'Test Place',
    placeType: 'city',
    constitutionalLayer: 'community',
    h3Index: '8928308280fffff',
    centroidLat: 45.0,
    centroidLng: -75.0,
    geometryJson: null,
    status: 'active',
    parentPlaceId: null,
    ...overrides,
  };
}

function makeDashboardView(entries: PlaceDashboardEntry[] = []): SpatialDashboardView {
  return {
    places: entries,
    summary: {
      totalPlaces: entries.length,
      placesByRiskTier: { low: 0, moderate: 0, elevated: 0, critical: 0, unknown: entries.length },
      totalActiveHazards: 0,
      totalActiveAlerts: 0,
      totalUnacknowledgedAlerts: 0,
      worstOverallRisk: 'unknown',
    },
    queriedAt: new Date().toISOString(),
  };
}

// ---------------------------------------------------------------------------
// Suite
// ---------------------------------------------------------------------------

describe('SpatialMapComponent', () => {
  let component: SpatialMapComponent;
  let fixture: ComponentFixture<SpatialMapComponent>;
  let placesApiMock: { list: ReturnType<typeof vi.fn>; getById: ReturnType<typeof vi.fn> };
  let dashboardApiMock: { getDashboard: ReturnType<typeof vi.fn> };

  beforeEach(async () => {
    placesApiMock = {
      list: vi.fn(() => of([])),
      getById: vi.fn(() => of(null)),
    };

    dashboardApiMock = {
      getDashboard: vi.fn(() => of(makeDashboardView())),
    };

    await TestBed.configureTestingModule({
      imports: [SpatialMapComponent],
      providers: [
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: PlacesApiService, useValue: placesApiMock },
        { provide: SpatialDashboardApiService, useValue: dashboardApiMock },
      ],
      schemas: [NO_ERRORS_SCHEMA],
    }).compileComponents();

    fixture = TestBed.createComponent(SpatialMapComponent);
    component = fixture.componentInstance;
  });

  // -------------------------------------------------------------------------
  // Creation
  // -------------------------------------------------------------------------

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  // -------------------------------------------------------------------------
  // Initial signal state
  // -------------------------------------------------------------------------

  it('starts with dashboardMode off', () => {
    expect(component.dashboardMode()).toBe(false);
  });

  it('starts with no dashboardData', () => {
    expect(component.dashboardData()).toBeNull();
  });

  it('starts with empty selectedLayer', () => {
    expect(component.selectedLayer()).toBe('');
  });

  it('starts with loading false', () => {
    expect(component.loading()).toBe(false);
  });

  it('starts with no selectedPlace', () => {
    expect(component.selectedPlace()).toBeNull();
  });

  // -------------------------------------------------------------------------
  // sortedPlaces computed
  // -------------------------------------------------------------------------

  it('sortedPlaces returns empty array when dashboardData is null', () => {
    expect(component.sortedPlaces()).toEqual([]);
  });

  it('sortedPlaces orders critical before low', () => {
    const critical = makeDashboardEntry({
      id: 'c',
      name: 'Critical Place',
      vulnerability: { overallScore: 0.9, riskTier: 'critical', preparationStatus: 'unprepared' },
    });
    const low = makeDashboardEntry({
      id: 'l',
      name: 'Low Place',
      vulnerability: { overallScore: 0.1, riskTier: 'low', preparationStatus: 'prepared' },
    });
    component.dashboardData.set(makeDashboardView([low, critical]));

    const sorted = component.sortedPlaces();
    expect(sorted[0].id).toBe('c');
    expect(sorted[1].id).toBe('l');
  });

  it('sortedPlaces puts entries with no vulnerability at the end', () => {
    const withRisk = makeDashboardEntry({
      id: 'r',
      vulnerability: { overallScore: 0.5, riskTier: 'moderate', preparationStatus: 'partial' },
    });
    const noRisk = makeDashboardEntry({ id: 'n' });
    component.dashboardData.set(makeDashboardView([noRisk, withRisk]));

    const sorted = component.sortedPlaces();
    expect(sorted[0].id).toBe('r');
    expect(sorted[1].id).toBe('n');
  });

  it('sortedPlaces does not mutate the original places array', () => {
    const entry1 = makeDashboardEntry({ id: 'a' });
    const entry2 = makeDashboardEntry({ id: 'b' });
    const data = makeDashboardView([entry1, entry2]);
    component.dashboardData.set(data);
    component.sortedPlaces();

    // Original order should be unchanged
    expect(data.places[0].id).toBe('a');
    expect(data.places[1].id).toBe('b');
  });

  // -------------------------------------------------------------------------
  // toggleDashboardMode
  // -------------------------------------------------------------------------

  it('toggleDashboardMode flips dashboardMode from false to true', () => {
    // Prevent map operations by stubbing the private methods
    vi.spyOn(component as any, 'loadDashboard').mockImplementation(() => {});
    component.toggleDashboardMode();
    expect(component.dashboardMode()).toBe(true);
  });

  it('toggleDashboardMode calls loadDashboard when turning on', () => {
    const spy = vi.spyOn(component as any, 'loadDashboard').mockImplementation(() => {});
    component.toggleDashboardMode();
    expect(spy).toHaveBeenCalledOnce();
  });

  it('toggleDashboardMode calls clearDashboardLayers and loadPlaces when turning off', () => {
    component.dashboardMode.set(true);
    const clearSpy = vi
      .spyOn(component as any, 'clearDashboardLayers')
      .mockImplementation(() => {});
    const loadSpy = vi.spyOn(component as any, 'loadPlaces').mockImplementation(() => {});
    component.toggleDashboardMode();
    expect(component.dashboardMode()).toBe(false);
    expect(clearSpy).toHaveBeenCalledOnce();
    expect(loadSpy).toHaveBeenCalledOnce();
  });

  // -------------------------------------------------------------------------
  // onLayerChange
  // -------------------------------------------------------------------------

  it('onLayerChange updates selectedLayer signal', () => {
    vi.spyOn(component as any, 'loadDashboard').mockImplementation(() => {});
    const event = { target: { value: 'bioregional' } } as unknown as Event;
    component.onLayerChange(event);
    expect(component.selectedLayer()).toBe('bioregional');
  });

  it('onLayerChange triggers loadDashboard when dashboardMode is on', () => {
    component.dashboardMode.set(true);
    const spy = vi.spyOn(component as any, 'loadDashboard').mockImplementation(() => {});
    const event = { target: { value: 'global' } } as unknown as Event;
    component.onLayerChange(event);
    expect(spy).toHaveBeenCalledOnce();
  });

  it('onLayerChange does not trigger loadDashboard when dashboardMode is off', () => {
    component.dashboardMode.set(false);
    const spy = vi.spyOn(component as any, 'loadDashboard').mockImplementation(() => {});
    const event = { target: { value: 'global' } } as unknown as Event;
    component.onLayerChange(event);
    expect(spy).not.toHaveBeenCalled();
  });

  // -------------------------------------------------------------------------
  // loadDashboard
  // -------------------------------------------------------------------------

  it('loadDashboard passes constitutionalLayer when selectedLayer is set', () => {
    component.selectedLayer.set('bioregional');
    vi.spyOn(component as any, 'addDashboardLayers').mockImplementation(() => {});
    component.loadDashboard();
    expect(dashboardApiMock.getDashboard).toHaveBeenCalledWith({
      constitutionalLayer: 'bioregional',
    });
  });

  it('loadDashboard passes undefined query when selectedLayer is empty', () => {
    component.selectedLayer.set('');
    vi.spyOn(component as any, 'addDashboardLayers').mockImplementation(() => {});
    component.loadDashboard();
    expect(dashboardApiMock.getDashboard).toHaveBeenCalledWith(undefined);
  });

  it('loadDashboard sets dashboardData on success', () => {
    const data = makeDashboardView([makeDashboardEntry()]);
    dashboardApiMock.getDashboard.mockReturnValue(of(data));
    vi.spyOn(component as any, 'addDashboardLayers').mockImplementation(() => {});

    component.loadDashboard();

    expect(component.dashboardData()).toEqual(data);
    expect(component.loading()).toBe(false);
  });

  it('loadDashboard clears loading on API error', () => {
    dashboardApiMock.getDashboard.mockReturnValue(throwError(() => new Error('network error')));

    component.loadDashboard();

    expect(component.loading()).toBe(false);
    expect(component.dashboardData()).toBeNull();
  });

  // -------------------------------------------------------------------------
  // asArray helper
  // -------------------------------------------------------------------------

  it('asArray returns the value when it is an array', () => {
    const arr = [{ resourceCategory: 'water', currentUtilization: 0.5 }];
    expect(component.asArray(arr)).toBe(arr);
  });

  it('asArray returns empty array for non-array values', () => {
    expect(component.asArray(null)).toEqual([]);
    expect(component.asArray(undefined)).toEqual([]);
    expect(component.asArray({ foo: 'bar' })).toEqual([]);
  });

  // -------------------------------------------------------------------------
  // What the page shows
  // -------------------------------------------------------------------------

  describe('on the page', () => {
    const river = {
      id: 'p1',
      name: 'River meadow',
      placeType: 'watershed',
      constitutionalLayer: 'community',
      status: 'active',
    };
    const byId = (id: string) =>
      (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(`[data-testid="${id}"]`);
    const show = async () => {
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
    };
    const panel = () =>
      (fixture.nativeElement as HTMLElement)
        .querySelector('elohim-state-panel')
        ?.getAttribute('state');

    it('lists the places when the map cannot be drawn, and offers nothing that needs it', async () => {
      vi.spyOn(console, 'warn').mockImplementation(() => {});
      vi.mocked(maplibregl.Map).mockImplementationOnce(function () {
        throw new Error('no WebGL');
      } as never);
      placesApiMock.list.mockReturnValue(of([river]));
      await show();

      expect(byId('map-error')).not.toBeNull();
      expect(byId('geolocate-btn')).toBeNull();
      expect(byId('place-list-item')?.textContent).toContain('River meadow');

      byId('place-list-item')!.click();
      await show();
      expect(fixture.nativeElement.querySelector('h2').textContent).toBe('River meadow');
    });

    it('draws the places once the map is ready, and again after risk and alerts', async () => {
      const mapMock = new maplibregl.Map({} as never) as unknown as Record<
        'on' | 'addSource' | 'getSource',
        ReturnType<typeof vi.fn>
      >;
      mapMock.on.mockClear();
      mapMock.addSource.mockClear();
      const drawn = () =>
        mapMock.addSource.mock.calls.map(([, source]) =>
          source.data.features.map((f: { properties: { name: string } }) => f.properties.name)
        );
      const shape = { type: 'Polygon', coordinates: [] };
      placesApiMock.list.mockReturnValue(of([{ ...river, geometryJson: shape }]));
      dashboardApiMock.getDashboard.mockReturnValue(
        of(makeDashboardView([makeDashboardEntry({ name: 'Upper field', geometryJson: shape })]))
      );

      await show();
      expect(drawn()).toEqual([]);
      mapMock.on.mock.calls.find(([event]) => event === 'load')![1]();
      expect(drawn()).toEqual([['River meadow']]);

      component.toggleDashboardMode();
      component.toggleDashboardMode();
      expect(drawn()).toEqual([['River meadow'], ['Upper field'], ['River meadow']]);
    });

    it('does not say there are no places when they could not be loaded', async () => {
      vi.spyOn(console, 'warn').mockImplementation(() => {});
      await show();
      expect(panel()).toBe('empty');

      placesApiMock.list.mockReturnValue(throwError(() => ({ status: 503 })));
      component.retryPlaces();
      await show();
      expect(panel()).toBe('could-not-load');
    });

    it('keeps to the scale chosen last when an older answer arrives late', async () => {
      const older = new Subject<SpatialDashboardView>();
      const newer = new Subject<SpatialDashboardView>();
      dashboardApiMock.getDashboard.mockReturnValueOnce(older).mockReturnValueOnce(newer);
      await show();
      component.toggleDashboardMode();
      component.onLayerChange({ target: { value: 'community' } } as unknown as Event);

      newer.next(makeDashboardView([makeDashboardEntry({ name: 'Upper field' })]));
      older.next(makeDashboardView([makeDashboardEntry({ name: 'Whole world' })]));
      expect(component.sortedPlaces().map(({ name }) => name)).toEqual(['Upper field']);
    });

    it('draws no risk over the places when risk and alerts is off before it answers', async () => {
      const late = new Subject<SpatialDashboardView>();
      dashboardApiMock.getDashboard.mockReturnValue(late);
      await show();
      component.toggleDashboardMode();
      component.toggleDashboardMode();

      late.next(makeDashboardView([makeDashboardEntry()]));
      expect(component.dashboardData()).toBeNull();
    });

    it('opens the place asked for last, and none once the person went back', async () => {
      const [a, b, c] = [new Subject(), new Subject(), new Subject()];
      placesApiMock.getById.mockReturnValueOnce(a).mockReturnValueOnce(b).mockReturnValueOnce(c);
      await show();
      component.openPlace('a');
      component.openPlace('b');
      b.next({ ...river, name: 'B' });
      a.next({ ...river, name: 'A' });
      expect(component.selectedPlace()?.name).toBe('B');

      component.openPlace('c');
      component.showAllPlaces();
      c.next({ ...river, name: 'C' });
      expect(component.selectedPlace()).toBeNull();
    });

    it('leads back to the list from a place that did not load', async () => {
      placesApiMock.list.mockReturnValue(of([river]));
      placesApiMock.getById.mockReturnValue(throwError(() => ({ status: 503 })));
      await show();
      component.openPlace('p9');
      await show();
      expect(panel()).toBe('could-not-load');

      byId('leave-failed-place')!.click();
      await show();
      expect(byId('place-list-item')?.textContent).toContain('River meadow');
    });

    it('says so when risk and alerts do not arrive', async () => {
      vi.spyOn(console, 'warn').mockImplementation(() => {});
      dashboardApiMock.getDashboard.mockReturnValue(throwError(() => ({ status: 500 })));
      await show();
      byId('dashboard-toggle')!.click();
      await show();
      expect(panel()).toBe('could-not-load');
      expect(fixture.nativeElement.textContent).toContain("We couldn't load risk and alerts");
    });

    it('offers the places, and no second try, on a doorway that keeps no risk and alerts', async () => {
      vi.spyOn(console, 'warn').mockImplementation(() => {});
      placesApiMock.list.mockReturnValue(of([river]));
      dashboardApiMock.getDashboard.mockReturnValue(throwError(() => ({ status: 404 })));
      await show();
      byId('dashboard-toggle')!.click();
      await show();
      expect(panel()).toBe('not-built');
      expect(byId('layer-select')).toBeNull();

      byId('dashboard-not-offered')!.querySelector('button')!.click();
      await show();
      expect(byId('place-list-item')?.textContent).toContain('River meadow');
    });
  });
});
