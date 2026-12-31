import { NgTemplateOutlet } from '@angular/common';
import {
  Component,
  ChangeDetectionStrategy,
  ElementRef,
  ViewChild,
  OnDestroy,
  afterNextRender,
  signal,
  computed,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import 'elohim-core/register';
import * as maplibregl from 'maplibre-gl';
import { Subject, Subscription, map as mapAnswer, takeUntil } from 'rxjs';

import { PlacesApiService } from '../../services/places-api.service';
import { SpatialDashboardApiService } from '../../services/spatial-dashboard-api.service';
import { type FailureKind, failureKind, readList } from '../../utils';

import type { PlaceView, SpatialDashboardView, PlaceDashboardEntry } from '@elohim/storage-client';
import type * as GeoJSON from 'geojson';

type RiskTier = keyof SpatialDashboardView['summary']['placesByRiskTier'];

/**
 * How much risk, most pressing first, and the token each is painted with. A canvas cannot
 * read a custom property, so the map and its key both take the colour resolved from here.
 */
const RISK_TIERS: readonly { id: RiskTier; name: string; token: string }[] = [
  { id: 'critical', name: 'Critical', token: '--el-error' },
  { id: 'elevated', name: 'Elevated', token: '--el-caution' },
  { id: 'moderate', name: 'Moderate', token: '--el-accent' },
  { id: 'low', name: 'Low', token: '--el-success' },
  { id: 'unknown', name: 'Not assessed', token: '--el-border-control' },
];

const NOT_ASSESSED = RISK_TIERS[4];
/** What everything on the map is outlined or haloed with. */
const SURFACE = '--el-surface';

/** Where a tier falls in the list; anything not assessed comes last. */
function riskRank(entry: PlaceDashboardEntry): number {
  const at = RISK_TIERS.findIndex(tier => tier.id === entry.vulnerability?.riskTier);
  return at === -1 ? RISK_TIERS.length : at;
}

// MapLibre layer and source ids. These are matched by string at runtime, so a
// typo does not fail -- the layer simply never renders and no error is raised.
const PLACE_FILLS = 'place-fills';
const PLACE_BORDERS = 'place-borders';
const PLACE_LABELS = 'place-labels';
const HAZARD_MARKERS = 'hazard-markers';
const USER_LOCATION = 'user-location';

@Component({
  selector: 'app-spatial-map',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [NgTemplateOutlet, RouterLink],
  templateUrl: './spatial-map.component.html',
  styleUrl: './spatial-map.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SpatialMapComponent implements OnDestroy {
  @ViewChild('mapContainer', { static: true }) mapContainer!: ElementRef<HTMLDivElement>;

  private readonly placesApi = inject(PlacesApiService);
  private readonly dashboardApi = inject(SpatialDashboardApiService);
  private readonly destroy$ = new Subject<void>();
  private map?: maplibregl.Map;
  private mapReady = false;
  /** What to draw once the map can be drawn on. Only the latest request matters. */
  private pendingDraw?: () => void;
  /** The list or risk request on its way, and the open place's. A newer one replaces it. */
  private listRequest?: Subscription;
  private placeRequest?: Subscription;

  selectedPlace = signal<PlaceView | null>(null);
  dashboardMode = signal(false);
  dashboardData = signal<SpatialDashboardView | null>(null);
  /** Constitutional layer filter — empty string means all layers */
  selectedLayer = signal<string>('');
  loading = signal(false);
  dashboardFailure = signal<FailureKind | null>(null);

  places = signal<PlaceView[]>([]);
  placesState = signal<'loading' | 'empty' | 'ready' | FailureKind>('loading');
  /** The place that was asked for and did not arrive. */
  placeFailed = signal<string | null>(null);

  /** Said when no map can be drawn here. The list beside it carries on without one. */
  mapError = signal<string | null>(null);
  /** Said when the browser would not tell us where the person is. */
  locationNote = signal<string | null>(null);

  readonly riskTiers = RISK_TIERS;

  /** Places sorted by risk tier (critical first), for dashboard list */
  sortedPlaces = computed(() =>
    [...(this.dashboardData()?.places ?? [])].sort((a, b) => riskRank(a) - riskRank(b))
  );

  constructor() {
    afterNextRender(() => {
      this.initMap();
      this.loadPlaces();
    });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
    this.map?.remove();
  }

  toggleDashboardMode(): void {
    this.showAllPlaces();
    this.dashboardMode.update(v => !v);
    if (this.dashboardMode()) {
      this.loadDashboard();
    } else {
      this.clearDashboardLayers();
      this.loadPlaces();
    }
  }

  onLayerChange(event: Event): void {
    this.selectedLayer.set((event.target as HTMLSelectElement).value);
    if (this.dashboardMode()) {
      this.loadDashboard();
    }
  }

  flyToPlace(place: Pick<PlaceView, 'centroidLng' | 'centroidLat'>): void {
    this.map?.flyTo({ center: [place.centroidLng, place.centroidLat], zoom: 10 });
  }

  openPlace(id: string): void {
    this.placeRequest?.unsubscribe();
    this.placeFailed.set(null);
    this.placeRequest = this.placesApi
      .getById(id)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: place => this.selectedPlace.set(place),
        error: () => {
          this.selectedPlace.set(null);
          this.placeFailed.set(id);
        },
      });
  }

  /** Show a place already in hand. */
  showPlace(place: PlaceView): void {
    this.placeRequest?.unsubscribe();
    this.selectedPlace.set(place);
  }

  /** Back to the list, from a place that opened or one that did not. */
  showAllPlaces(): void {
    this.placeRequest?.unsubscribe();
    this.selectedPlace.set(null);
    this.placeFailed.set(null);
  }

  retryPlace(): void {
    const id = this.placeFailed();
    if (id) this.openPlace(id);
  }

  readonly retryPlaces = (): void => this.loadPlaces();
  readonly retryDashboard = (): void => this.loadDashboard();

  /** A stored word such as `nation-state` or `water_supply`, as a person writes it. */
  words(value: string): string {
    const text = value === 'nation-state' ? value : value.replace(/[-_]/g, ' ');
    return text.charAt(0).toUpperCase() + text.slice(1);
  }

  /** The colour a tier has on the map, so the key beside it cannot disagree. */
  tierColor(tier: string | undefined): string {
    return this.resolve((RISK_TIERS.find(each => each.id === tier) ?? NOT_ASSESSED).token);
  }

  howItIsDoing({ vulnerability, hazards, alerts }: PlaceDashboardEntry): string {
    const tier = RISK_TIERS.find(each => each.id === vulnerability?.riskTier);
    const said = [tier && tier.id !== 'unknown' ? `${tier.name} risk` : 'Not assessed'];
    const count = (n: number, one: string): string => `${n} ${one}${n === 1 ? '' : 's'}`;
    if (hazards?.activeCount) said.push(count(hazards.activeCount, 'hazard'));
    if (alerts?.unacknowledgedCount) said.push(count(alerts.unacknowledgedCount, 'alert'));
    return said.join(', ');
  }

  // Geolocation review: requested only from an explicit "locate me" control on a map
  // the person is already looking at. Nothing reads position on load, and the result is
  // used solely to pan the local view -- never stored, transmitted, or attached to any
  // record.
  geolocate(): void {
    const unknown = "Your browser didn't share where you are.";
    this.locationNote.set(null);
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only (click)="geolocate()" handler, never invoked during SSR render (no DOM events fire server-side)
    if (!navigator.geolocation) {
      this.locationNote.set(unknown);
      return;
    }

    // eslint-disable-next-line no-restricted-syntax, sonarjs/no-intrusive-permissions -- SSR-safe: browser-only (click) handler; permission reviewed, see note above
    navigator.geolocation.getCurrentPosition(
      ({ coords }) => this.showLocation([coords.longitude, coords.latitude]),
      () => this.locationNote.set(unknown),
      { enableHighAccuracy: true }
    );
  }

  /** Helper to safely cast carrying capacity JSON to array */
  asArray(val: unknown): { resourceCategory: string; currentUtilization: number }[] {
    return Array.isArray(val) ? val : [];
  }

  // ---------------------------------------------------------------------------
  // Private helpers
  // ---------------------------------------------------------------------------

  /** The colour a token has on the map, which is always drawn for a light page. */
  private resolve(token: string): string {
    const probe = this.mapContainer.nativeElement;
    probe.style.color = `var(${token})`;
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: the map only exists after afterNextRender
    const color = globalThis.getComputedStyle?.(probe).color;
    probe.style.color = '';
    return color || 'gray';
  }

  /** Drop the older list request, and whatever it was waiting to draw. */
  private dropListRequest(): void {
    this.listRequest?.unsubscribe();
    this.pendingDraw = undefined;
  }

  /** Run now if the map can be drawn on, or as soon as it can. */
  private whenReady(draw: () => void): void {
    if (this.mapReady) draw();
    else this.pendingDraw = draw;
  }

  private showLocation(coordinates: [number, number]): void {
    const map = this.map;
    if (!map) return;
    map.flyTo({ center: coordinates, zoom: 14 });
    if (!this.mapReady) return;

    const point: GeoJSON.Point = { type: 'Point', coordinates };
    if (map.getLayer(USER_LOCATION)) map.removeLayer(USER_LOCATION);
    if (map.getSource(USER_LOCATION)) map.removeSource(USER_LOCATION);
    map.addSource(USER_LOCATION, { type: 'geojson', data: point });
    map.addLayer({
      id: USER_LOCATION,
      type: 'circle',
      source: USER_LOCATION,
      paint: {
        'circle-radius': 8,
        'circle-color': this.resolve('--el-info'),
        'circle-stroke-width': 3,
        'circle-stroke-color': this.resolve(SURFACE),
      },
    });
  }

  private initMap(): void {
    let map: maplibregl.Map;
    try {
      map = new maplibregl.Map({
        container: this.mapContainer.nativeElement,
        style: {
          version: 8,
          sources: {
            'osm-tiles': {
              type: 'raster',
              tiles: ['https://tile.openstreetmap.org/{z}/{x}/{y}.png'],
              tileSize: 256,
              attribution:
                '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>',
            },
          },
          layers: [
            {
              id: 'osm-tiles',
              type: 'raster',
              source: 'osm-tiles',
              minzoom: 0,
              maxzoom: 19,
            },
          ],
        },
        center: [0, 20],
        zoom: 2,
      });
    } catch (err) {
      // MapLibre throws from its constructor when it cannot get a WebGL context. The
      // places themselves need no map, so the page goes on with the list.
      this.mapError.set("This browser can't draw the map, so places are listed here.");
      console.warn('[SpatialMapComponent] WebGL/map initialization failed:', err);
      return;
    }

    this.map = map;
    map.on('load', () => {
      this.mapReady = true;
      this.pendingDraw?.();
      this.pendingDraw = undefined;
    });
    map.addControl(new maplibregl.NavigationControl(), 'top-right');

    // Click handler for place boundaries — works in both normal and dashboard mode
    map.on('click', PLACE_FILLS, (e: maplibregl.MapLayerMouseEvent) => {
      const id = e.features?.[0]?.properties?.['id'] as string | undefined;
      if (id) this.openPlace(id);
    });

    // Cursor change on hover
    map.on('mouseenter', PLACE_FILLS, () => {
      map.getCanvas().style.cursor = 'pointer';
    });
    map.on('mouseleave', PLACE_FILLS, () => {
      map.getCanvas().style.cursor = '';
    });
  }

  private loadPlaces(): void {
    this.dropListRequest();
    this.placesState.set('loading');
    this.listRequest = this.placesApi
      .list({ status: 'active' })
      .pipe(
        mapAnswer(answer => readList<PlaceView>(answer)),
        takeUntil(this.destroy$)
      )
      .subscribe({
        next: places => {
          this.places.set(places);
          this.placesState.set(places.length ? 'ready' : 'empty');
          this.whenReady(() => this.drawPlaces(places));
        },
        error: err => {
          console.warn('[SpatialMapComponent] Places load failed:', err);
          this.placesState.set(failureKind(err));
        },
      });
  }

  /** Draw every place that has a boundary, coloured by risk when a risk is given. */
  private drawPlaces(places: (PlaceView | PlaceDashboardEntry)[], byRisk = false): void {
    const map = this.map;
    if (!map) return;
    this.removePlaceLayers();

    const plain = this.resolve('--el-action');
    const features = places
      .filter(p => p.geometryJson)
      .map(p => ({
        type: 'Feature' as const,
        properties: {
          id: p.id,
          name: p.name,
          color: byRisk
            ? this.tierColor((p as PlaceDashboardEntry).vulnerability?.riskTier)
            : plain,
        },
        geometry: p.geometryJson,
      }));

    map.addSource('places', {
      type: 'geojson',
      data: { type: 'FeatureCollection', features } as unknown as GeoJSON.FeatureCollection,
    });
    map.addLayer({
      id: PLACE_FILLS,
      type: 'fill',
      source: 'places',
      paint: { 'fill-color': ['get', 'color'], 'fill-opacity': 0.25 },
    });
    map.addLayer({
      id: PLACE_BORDERS,
      type: 'line',
      source: 'places',
      paint: { 'line-color': ['get', 'color'], 'line-width': 2 },
    });
    map.addLayer({
      id: PLACE_LABELS,
      type: 'symbol',
      source: 'places',
      layout: { 'text-field': ['get', 'name'], 'text-size': 14, 'text-anchor': 'center' },
      paint: {
        'text-color': this.resolve('--el-text-strong'),
        'text-halo-color': this.resolve(SURFACE),
        'text-halo-width': 1,
      },
    });
  }

  loadDashboard(): void {
    this.dropListRequest();
    this.loading.set(true);
    this.dashboardFailure.set(null);
    const layer = this.selectedLayer();
    const query = layer ? { constitutionalLayer: layer } : undefined;

    this.listRequest = this.dashboardApi
      .getDashboard(query)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: data => {
          this.dashboardData.set(data);
          this.addDashboardLayers(data);
          this.loading.set(false);
        },
        error: err => {
          console.warn('[SpatialMapComponent] Dashboard load failed:', err);
          this.dashboardFailure.set(failureKind(err));
          this.loading.set(false);
        },
      });
  }

  private addDashboardLayers(data: SpatialDashboardView): void {
    this.whenReady(() => {
      const map = this.map;
      if (!map) return;
      this.clearDashboardLayers();
      this.drawPlaces(data.places, true);

      const features = data.places
        .filter(p => (p.hazards?.activeCount ?? 0) > 0)
        .map(p => ({
          type: 'Feature' as const,
          properties: { id: p.id, activeCount: p.hazards!.activeCount },
          geometry: { type: 'Point' as const, coordinates: [p.centroidLng, p.centroidLat] },
        }));
      if (features.length === 0) return;

      map.addSource(HAZARD_MARKERS, {
        type: 'geojson',
        data: { type: 'FeatureCollection', features },
      });
      map.addLayer({
        id: HAZARD_MARKERS,
        type: 'circle',
        source: HAZARD_MARKERS,
        paint: {
          // Radius scales from 8 to 14 based on active count, capped at 20
          'circle-radius': [
            'interpolate',
            ['linear'],
            ['min', ['get', 'activeCount'], 20],
            1,
            8,
            20,
            14,
          ],
          'circle-color': this.resolve('--el-warm'),
          'circle-stroke-width': 2,
          'circle-stroke-color': this.resolve(SURFACE),
        },
      });
    });
  }

  private clearDashboardLayers(): void {
    if (this.map?.getLayer(HAZARD_MARKERS)) this.map.removeLayer(HAZARD_MARKERS);
    if (this.map?.getSource(HAZARD_MARKERS)) this.map.removeSource(HAZARD_MARKERS);
    this.removePlaceLayers();
  }

  /** Remove the three place layers and their shared source */
  private removePlaceLayers(): void {
    for (const layer of [PLACE_LABELS, PLACE_BORDERS, PLACE_FILLS]) {
      if (this.map?.getLayer(layer)) this.map.removeLayer(layer);
    }
    if (this.map?.getSource('places')) this.map.removeSource('places');
  }
}
