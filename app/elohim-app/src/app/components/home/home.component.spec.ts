import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { of } from 'rxjs';

import { AnalyticsService } from '../../services/analytics.service';
import { ConfigService } from '../../services/config.service';
import { LAMAD_STORAGE_CLIENT } from '@app/lamad/interfaces/storage.interface';
import { provideQuietEprCards } from '@app/testing/mocks/epr-cards';

import { HomeComponent } from './home.component';
import { vi } from 'vitest';

describe('HomeComponent', () => {
  let component: HomeComponent;
  let fixture: ComponentFixture<HomeComponent>;
  let mockConfigService: any;
  let mockAnalyticsService: any;

  beforeEach(async () => {
    mockConfigService = {
      getConfig: vi.fn(),
    };
    mockAnalyticsService = {
      trackEvent: vi.fn(),
    };

    mockConfigService.getConfig.mockReturnValue(
      of({
        logLevel: 'info' as const,
        environment: 'test',
      })
    );

    await TestBed.configureTestingModule({
      imports: [HomeComponent],
      providers: [
        { provide: ConfigService, useValue: mockConfigService },
        { provide: AnalyticsService, useValue: mockAnalyticsService },
        provideRouter([]),
        provideHttpClient(),
        // Capture (don't fire) HTTP from rendered children.
        // With a real backend these hit localhost:8090 and, under parallel load, leak a
        // status-0 rejection that vitest reports as an unhandled error (exit 1 → CI FAILURE).
        // The testing backend captures them; unflushed requests are dropped on teardown.
        provideHttpClientTesting(),
        provideQuietEprCards(),
        // Duplicate-identity guard (fixes elohim/dev CI intermittently). Under the
        // full suite's fork-worker grouping, resilience.service.ts can load as two
        // module instances, so the mock ResilienceService above binds ONE class
        // identity while the rendered epr-relationship-card tree (app-vision /
        // app-learning-success / app-path-forward) injects the OTHER. Angular then
        // falls through to construct the real lamad ResilienceService, which needs
        // LAMAD_STORAGE_CLIENT (resilience.service.ts:66). Provide the token from the
        // SAME path the failing identity resolves (mirrors app.config.ts) so the
        // fallback construction stays network-free regardless of which identity wins.
        { provide: LAMAD_STORAGE_CLIENT, useValue: { getStorageBaseUrl: () => '' } },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(HomeComponent);
    component = fixture.componentInstance;
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should render all main sections', () => {
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;

    expect(compiled.querySelector('app-hero')).toBeTruthy();
    expect(compiled.querySelector('app-crisis')).toBeTruthy();
    expect(compiled.querySelector('app-vision')).toBeTruthy();
    expect(compiled.querySelector('app-elohim-host')).toBeTruthy();
    expect(compiled.querySelector('app-design-principles')).toBeTruthy();
    expect(compiled.querySelector('app-learning-success')).toBeTruthy();
    expect(compiled.querySelector('app-path-forward')).toBeTruthy();
    expect(compiled.querySelector('app-call-to-action')).toBeTruthy();
    expect(compiled.querySelector('app-footer')).toBeTruthy();
  });

  it('leaves no space before a comma or a period, nor inside a bracket', () => {
    fixture.detectChanges();
    const stray: string[] = [];
    const prose = (fixture.nativeElement as HTMLElement).querySelectorAll(
      'p, li, dt, dd, blockquote, figcaption'
    );
    for (const block of Array.from(prose)) {
      const text = (block.textContent ?? '').replace(/\s+/g, ' ');
      const found = /.{0,20}(\s[.,;:!?)]|[(]\s).{0,10}/.exec(text);
      if (found) stray.push(found[0]);
    }
    expect(prose.length).toBeGreaterThan(20);
    expect(stray).toEqual([]);
  });
});
