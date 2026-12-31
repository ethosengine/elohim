import { Location } from '@angular/common';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { SeoService } from '../../services/seo.service';

import { NotFoundComponent } from './not-found.component';
import { vi } from 'vitest';

describe('NotFoundComponent', () => {
  let component: NotFoundComponent;
  let fixture: ComponentFixture<NotFoundComponent>;
  let seoServiceSpy: any;
  let router: Router;

  beforeEach(async () => {
    seoServiceSpy = {
      updateSeo: vi.fn(),
    };

    await TestBed.configureTestingModule({
      imports: [NotFoundComponent],
      providers: [provideRouter([]), { provide: SeoService, useValue: seoServiceSpy }],
    }).compileComponents();

    router = TestBed.inject(Router);
    // Mock the url property
    Object.defineProperty(router, 'url', { value: '/some/invalid/path', writable: true });

    fixture = TestBed.createComponent(NotFoundComponent);
    component = fixture.componentInstance;
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should set attempted URL on init', () => {
    fixture.detectChanges();
    expect(component.attemptedUrl).toBe('/some/invalid/path');
  });

  it('should update SEO with noIndex on init', () => {
    fixture.detectChanges();

    expect(seoServiceSpy.updateSeo).toHaveBeenCalledWith(
      expect.objectContaining({
        title: 'Page not found',
        noIndex: true,
      })
    );
  });

  it('offers home, Lamad and search as links', () => {
    fixture.detectChanges();
    const hrefs = ['not-found-go-home', 'not-found-go-lamad', 'not-found-search'].map(id =>
      fixture.nativeElement.querySelector(`[data-testid="${id}"]`)?.getAttribute('href')
    );
    expect(hrefs).toEqual(['/', '/lamad', '/lamad/search']);
  });

  it('offers a way back only when there is a page of ours to go back to', () => {
    const back = () => fixture.nativeElement.querySelector('[data-testid="not-found-go-back"]');
    fixture.detectChanges();
    expect(back()).toBeNull();

    Object.defineProperty(router, 'currentNavigation', {
      value: () => ({ previousNavigation: {} }),
    });
    fixture = TestBed.createComponent(NotFoundComponent);
    fixture.detectChanges();
    const goBack = vi.spyOn(TestBed.inject(Location), 'back');
    back().click();
    expect(goBack).toHaveBeenCalled();
  });
});
