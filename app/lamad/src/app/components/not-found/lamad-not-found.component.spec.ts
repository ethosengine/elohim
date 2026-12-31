import { Location } from '@angular/common';
import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';
import { vi } from 'vitest';

import { SeoService } from '../../shared/services/seo.service';

import { LamadNotFoundComponent } from './lamad-not-found.component';

@Component({ template: '' })
class PathsStub {}

describe('LamadNotFoundComponent', () => {
  const seo = { updateSeo: vi.fn() };

  beforeEach(() => {
    vi.clearAllMocks();
    TestBed.configureTestingModule({
      providers: [
        provideRouter([
          { path: '', pathMatch: 'full', component: PathsStub },
          { path: '**', component: LamadNotFoundComponent },
        ]),
        { provide: SeoService, useValue: seo },
      ],
    });
  });

  const ways = (page: HTMLElement): (string | undefined)[] =>
    Array.from(page.querySelectorAll('[slot="action"]'), way => way.textContent?.trim());

  it('offers each way on once, and never shows the raw address', async () => {
    const harness = await RouterTestingHarness.create('/no-such-lesson-id');
    const page = harness.routeNativeElement!;
    expect(ways(page)).toEqual(['Learning Paths', 'Search', 'Knowledge Graph']);
    expect(page.textContent).not.toContain('no-such-lesson-id');
    expect(seo.updateSeo).toHaveBeenCalledWith(expect.objectContaining({ noIndex: true }));
  });

  it('offers the way back only to someone who came from a page here', async () => {
    const harness = await RouterTestingHarness.create('/');
    await harness.navigateByUrl('/no-such-page');
    const page = harness.routeNativeElement!;
    expect(ways(page)).toContain('Go back');

    const back = vi.spyOn(TestBed.inject(Location), 'back').mockImplementation(() => undefined);
    page.querySelector<HTMLElement>('[data-testid="not-found-go-back"]')!.click();
    expect(back).toHaveBeenCalled();
  });
});
