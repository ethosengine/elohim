/**
 * EprResolveRedirectComponent spec — protocol-handler redirect.
 *
 * Verifies the component strips the web+epr: prefix, resolves via
 * BUNDLE_ROUTE_CONTEXT, and navigates to the correct Angular route.
 */
import { vi } from 'vitest';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, RouterModule } from '@angular/router';

import { BUNDLE_ROUTE_CONTEXT } from '@elohim/service';

import { EprResolveRedirectComponent } from './epr-resolve-redirect.component';

describe('EprResolveRedirectComponent', () => {
  let fixture: ComponentFixture<EprResolveRedirectComponent>;
  let routerNavSpy: ReturnType<typeof vi.spyOn>;

  function makeRoute(uri: string): Partial<ActivatedRoute> {
    return {
      snapshot: {
        queryParamMap: {
          get: (key: string) => (key === 'uri' ? uri : null),
        },
      } as any,
    };
  }

  async function setupWith(uri: string): Promise<void> {
    await TestBed.configureTestingModule({
      imports: [EprResolveRedirectComponent, RouterModule.forRoot([])],
      providers: [
        { provide: ActivatedRoute, useValue: makeRoute(uri) },
        {
          provide: BUNDLE_ROUTE_CONTEXT,
          useValue: { claims: [], ownsUniversalRoute: true },
        },
      ],
    }).compileComponents();

    routerNavSpy = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true as any);

    fixture = TestBed.createComponent(EprResolveRedirectComponent);
    fixture.detectChanges(); // triggers ngOnInit
  }

  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('should create', async () => {
    await setupWith('epr:manifesto-foundations');
    expect(fixture.componentInstance).toBeTruthy();
  });

  it.each([
    'epr:manifesto',
    'web+epr:manifesto',
    'web+epr://manifesto',
    'web+epr:epr:manifesto',
    'web+epr://epr:manifesto',
  ])('opens the record that %s names, in place of this page', async uri => {
    await setupWith(uri);
    expect(routerNavSpy).toHaveBeenCalledWith(['/epr', 'manifesto'], { replaceUrl: true });
  });

  it.each(['', 'web+epr:', 'web+epr://'])(
    'says the link is incomplete, and goes nowhere, when all it holds is "%s"',
    async uri => {
      await setupWith(uri);
      fixture.detectChanges();
      expect(routerNavSpy).not.toHaveBeenCalled();
      const root = fixture.nativeElement as HTMLElement;
      expect(root.querySelector('h1')?.textContent).toContain("doesn't say where it goes");
      expect(root.querySelector('a[href="/"]')).not.toBeNull();
    }
  );

  it('handles a bare epr: URI with a fragment', async () => {
    await setupWith('epr:elohim-protocol#step/2');
    // step fragment implies path contentType; shell has no path claim → /epr/{id}
    expect(routerNavSpy).toHaveBeenCalledWith(['/epr', 'elohim-protocol'], { replaceUrl: true });
  });
});
