import { signal } from '@angular/core';
import { TestBed, type ComponentFixture } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import type { ReadResult } from '../../core/read/read';
import type { DoorwayHealth, DoorwayStatus } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { DoorwayFederationService } from '../../services/doorway-federation.service';
import { doorwayCondition } from './doorway-condition';
import { DoorwayLandingComponent } from './doorway-landing.component';

const ONLINE: DoorwayHealth = { status: 'online', registrationOpen: true };
const STATUS = {
  conductor: { connectedWorkers: 4, totalWorkers: 4 },
  storage: { configured: true, reachable: true },
  federation: { peers: [] },
  humansServed: 0,
  contentAvailable: null,
} as unknown as DoorwayStatus;

const ok = <T>(value: T): ReadResult<T> => ({ kind: 'ok', value });
const failed = { kind: 'failed', status: 503 } as const;

describe('DoorwayLandingComponent', () => {
  const isLoading = signal(false);
  const isAuthenticated = signal(false);
  const justLeft = signal(false);
  const account = signal({ identifier: 'ada' });
  const admin = { getHealth: vi.fn(), getStatus: vi.fn() };
  const federation = { loadDoorways: vi.fn() };
  let fixture: ComponentFixture<DoorwayLandingComponent>;

  const text = () => (fixture.nativeElement as HTMLElement).textContent ?? '';
  const part = (testid: string) =>
    (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(`[data-testid="${testid}"]`);

  async function open(): Promise<void> {
    fixture = TestBed.createComponent(DoorwayLandingComponent);
    await fixture.whenStable();
  }

  beforeEach(() => {
    isLoading.set(false);
    isAuthenticated.set(false);
    admin.getHealth.mockReset().mockResolvedValue(ok(ONLINE));
    admin.getStatus.mockReset().mockResolvedValue(ok(STATUS));
    federation.loadDoorways.mockReset().mockResolvedValue({ doorways: [], self_id: null });
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        { provide: AuthStateService, useValue: { isLoading, isAuthenticated, justLeft, account } },
        { provide: DoorwayAdminService, useValue: admin },
        { provide: DoorwayFederationService, useValue: federation },
      ],
    });
  });

  it('offers sign-in only once it is known that nobody is signed in', async () => {
    isLoading.set(true);
    await open();
    expect(part('landing-sign-in')).toBeNull();

    isAuthenticated.set(true);
    isLoading.set(false);
    await fixture.whenStable();
    expect(part('landing-sign-in')).toBeNull();
    expect(part('landing-create-account')).toBeNull();
    expect(part('landing-account')?.getAttribute('href')).toBe('/account');
    expect(part('landing-go-in')?.getAttribute('href')).toBe(
      '/identity/login?doorway=here&login_hint=ada'
    );
  });

  it('does not offer an account when the doorway takes no new ones', async () => {
    admin.getHealth.mockResolvedValue(ok({ ...ONLINE, registrationOpen: false }));
    await open();
    expect(part('landing-sign-in')).not.toBeNull();
    expect(part('landing-create-account')).toBeNull();
  });

  it('says that the doorway cannot be reached when nothing answers, and asks again', async () => {
    admin.getHealth.mockResolvedValue(failed);
    admin.getStatus.mockResolvedValue(failed);
    federation.loadDoorways.mockRejectedValue(new Error('503'));
    await open();
    expect(text()).toContain("We couldn't reach this doorway");
    expect(part('landing-humans-served')).toBeNull();

    admin.getStatus.mockResolvedValue(ok(STATUS));
    part('landing-retry')?.click();
    await fixture.whenStable();
    expect(text()).not.toContain("We couldn't reach this doorway");
    // Zero people was counted; the records were not.
    expect(part('landing-humans-served')?.textContent?.trim()).toBe('0');
    expect(text()).toContain('Not measured');
    expect(text()).toContain("We couldn't load the other doorways");
  });
});

describe('doorwayCondition', () => {
  it('does not call a doorway well while nothing behind it answers', () => {
    expect(doorwayCondition(ONLINE, STATUS).tone).toBe('good');
    const alone = { ...STATUS, conductor: { connectedWorkers: 0, totalWorkers: 4 } };
    expect(doorwayCondition(ONLINE, alone).tone).toBe('notice');
    expect(doorwayCondition(null, STATUS).tone).toBe('unknown');
  });
});
