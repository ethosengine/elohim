import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { environment } from '../../../../environments/environment';

import { MyClusterComponent } from './my-cluster.component';

const flushAsync = () => new Promise<void>(resolve => setTimeout(resolve, 0));

describe('MyClusterComponent', () => {
  let fixture: ComponentFixture<MyClusterComponent>;
  let http: HttpTestingController;

  beforeEach(async () => {
    // Pin REST transport — service-level specs cover GraphQL separately.
    environment.features = { useGraphqlTopology: false };
    await TestBed.configureTestingModule({
      imports: [MyClusterComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        {
          provide: SignedInPersonService,
          useValue: {
            humanId: () => 'agent_M',
            isSignedIn: () => true,
            require: () => ({ humanId: 'agent_M' }),
          },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(MyClusterComponent);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    fixture.destroy();
    http.verify();
    TestBed.resetTestingModule();
  });

  it('renders device tiles for each cluster device on load', async () => {
    fixture.detectChanges();
    const req = http.expectOne('/api/v1/cluster');
    req.flush({
      agentCid: 'agent_M',
      devices: [
        {
          peerId: 'P1',
          archetype: 'desktop',
          online: true,
          freshness: { state: 'live' },
          displayName: 'matthew',
          hostingCount: 1247,
        },
        {
          peerId: 'P2',
          archetype: 'node',
          online: true,
          freshness: { state: 'live' },
          displayName: 'home',
          hostingCount: 800,
        },
      ],
      totals: {
        storageUsedBytes: 25_000_000_000,
        storageTotalBytes: 298_000_000_000,
        externalCommittedBytes: 0,
        reciprocityNetBytes: 0,
      },
      freshness: { state: 'live' },
    });
    await flushAsync();
    fixture.detectChanges();
    const tiles = fixture.nativeElement.querySelectorAll('[data-testid="device-tile"]');
    expect(tiles.length).toBe(2);
  });

  const oneDevice = (storageUsedBytes: number, storageTotalBytes: number) => ({
    agentCid: 'agent_M',
    devices: [{ peerId: 'P1', archetype: 'node', online: true, freshness: { state: 'live' } }],
    totals: {
      storageUsedBytes,
      storageTotalBytes,
      externalCommittedBytes: 0,
      reciprocityNetBytes: 0,
    },
    freshness: { state: 'live' },
  });

  it('shows how full the devices are, in words and as a meter, without a click', async () => {
    fixture.detectChanges();
    // 25 GB used of 100 GB total.
    http.expectOne('/api/v1/cluster').flush(oneDevice(25_000_000_000, 100_000_000_000));
    await flushAsync();
    fixture.detectChanges();
    const bar = fixture.nativeElement.querySelector('[data-testid="my-cluster-capacity-bar"]');
    expect(bar.textContent).toContain('25 GB of 100 GB used');
    const meter = bar.querySelector('[role="meter"]') as HTMLElement;
    expect(meter.getAttribute('aria-valuenow')).toBe('25');
    expect(meter.getAttribute('aria-label')).toBe('Room on all your devices');
    expect((meter.firstElementChild as HTMLElement).style.width).toBe('25%');
  });

  it('draws no bar when the total is 0, because nobody measured it', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/cluster').flush(oneDevice(0, 0));
    await flushAsync();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="my-cluster-capacity-bar"]')).toBeNull();
    expect(el.querySelector('[data-testid="my-cluster-totals"]')?.textContent).toContain(
      'has not been measured yet'
    );
    expect(el.textContent).not.toMatch(/NaN|0 B/);
  });

  it('sums the page up in one line', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/cluster').flush(oneDevice(1, 2));
    await flushAsync();
    fixture.detectChanges();
    expect(
      fixture.nativeElement.querySelector('[data-testid="my-cluster-summary"]').textContent
    ).toContain('1 device, 1 online. Every device answered just now.');
  });

  it('does not say every device answered when one of them is off', async () => {
    fixture.detectChanges();
    const view = oneDevice(1, 2);
    view.devices.push({ ...view.devices[0], peerId: 'P2', online: false });
    http.expectOne('/api/v1/cluster').flush(view);
    await flushAsync();
    fixture.detectChanges();
    const summary = fixture.nativeElement.querySelector('[data-testid="my-cluster-summary"]');
    expect(summary.textContent).toContain('2 devices, 1 online.');
    expect(summary.textContent).not.toContain('Every device');
  });

  it('marks offline devices with the offline class', async () => {
    fixture.detectChanges();
    const req = http.expectOne('/api/v1/cluster');
    req.flush({
      agentCid: 'agent_M',
      devices: [
        {
          peerId: 'P1',
          archetype: 'mobile',
          online: false,
          freshness: { state: 'offline', staleSinceMs: 240000 },
          displayName: 'phone',
        },
      ],
      totals: {
        storageUsedBytes: 0,
        storageTotalBytes: 0,
        externalCommittedBytes: 0,
        reciprocityNetBytes: 0,
      },
      freshness: { state: 'live' },
    });
    await flushAsync();
    fixture.detectChanges();
    const tile = fixture.nativeElement.querySelector('[data-testid="device-tile"]');
    expect(tile?.classList.contains('offline')).toBe(true);
  });
});
