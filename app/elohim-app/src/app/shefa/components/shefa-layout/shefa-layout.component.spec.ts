import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { Component } from '@angular/core';
import { provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { EprNavService } from '@app/elohim/services/epr-nav.service';

import { ShefaLayoutComponent } from './shefa-layout.component';

@Component({ template: 'the page' })
class PageComponent {}

describe('ShefaLayoutComponent', () => {
  async function at(url: string): Promise<HTMLElement> {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([
          {
            path: 'shefa',
            component: ShefaLayoutComponent,
            children: [{ path: '**', component: PageComponent }],
          },
        ]),
      ],
    });
    TestBed.inject(EprNavService); // the app root holds it before the first navigation
    const harness = await RouterTestingHarness.create(url);
    harness.fixture.detectChanges();
    await harness.fixture.whenStable();
    return harness.routeNativeElement!;
  }

  it('has one main landmark, holding the page and not the navigation', async () => {
    const host = await at('/shefa/peers');
    const mains = host.querySelectorAll('main');
    expect(mains).toHaveLength(1);
    expect(mains[0].textContent).toContain('the page');
    expect(mains[0].querySelector('elohim-subnav')).toBeNull();
  });

  it('marks the page the person is on, and only that one', async () => {
    const host = await at('/shefa/peers');
    const current = Array.from(host.querySelectorAll('elohim-subnav [aria-current="page"]'));
    expect(current.map(link => link.getAttribute('data-testid'))).toEqual(['shefa-nav-peers']);
  });
});
