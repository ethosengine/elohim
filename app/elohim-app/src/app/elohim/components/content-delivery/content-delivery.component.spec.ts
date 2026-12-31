import { Component, EventEmitter, Input, Output } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { vi } from 'vitest';

import { ContentDeliveryComponent } from './content-delivery.component';
import { EprFocalComponent } from '../epr-focal/epr-focal.component';
import { SeoService } from '../../../services/seo.service';

@Component({ selector: 'app-epr-focal', standalone: true, template: '' })
class EprFocalStub {
  @Input() slug = '';
  @Output() nodeLoaded = new EventEmitter<unknown>();
  @Output() notFound = new EventEmitter<string>();
  @Output() failed = new EventEmitter<string>();
}

describe('ContentDeliveryComponent', () => {
  let component: ContentDeliveryComponent;
  let fixture: ComponentFixture<ContentDeliveryComponent>;
  let seoServiceSpy: {
    updateForContent: ReturnType<typeof vi.fn>;
    updateSeo: ReturnType<typeof vi.fn>;
  };

  const mockNode = {
    id: 'manifesto',
    title: 'The Elohim Protocol Manifesto',
    description: 'Founding document',
    contentType: 'epic',
    contentFormat: 'markdown',
    content: '# The Manifesto',
    reach: 'commons',
    stewardedBy: [{ humanId: 'genesis', role: 'steward', affinity: 0.8 }],
    tags: [],
    relatedNodeIds: [],
    metadata: {},
  };

  beforeEach(async () => {
    seoServiceSpy = { updateForContent: vi.fn(), updateSeo: vi.fn() };
    await TestBed.configureTestingModule({
      imports: [ContentDeliveryComponent],
      providers: [
        provideRouter([]),
        { provide: SeoService, useValue: seoServiceSpy },
        { provide: ActivatedRoute, useValue: { params: of({ slug: 'manifesto' }) } },
      ],
    })
      .overrideComponent(ContentDeliveryComponent, {
        remove: { imports: [EprFocalComponent] },
        add: { imports: [EprFocalStub] },
      })
      .compileComponents();
    fixture = TestBed.createComponent(ContentDeliveryComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('creates', () => {
    expect(component).toBeTruthy();
  });

  it('hands the route slug to the focal slot', () => {
    expect(component.slug).toBe('manifesto');
    expect(fixture.nativeElement.querySelector('app-epr-focal')).not.toBeNull();
  });

  it('sets toolbar content address from the loaded node', () => {
    component.onNodeLoaded(mockNode as never);
    expect(component.contentAddress).toBe('manifesto');
  });

  it('extracts steward data for toolbar', () => {
    component.onNodeLoaded(mockNode as never);
    expect(component.omnibarStewards).toEqual([
      { humanId: 'genesis', displayName: 'genesis', ratio: 0.8 },
    ]);
  });

  it('sets reach for toolbar', () => {
    component.onNodeLoaded(mockNode as never);
    expect(component.reach).toBe('commons');
  });

  it('gives every record a way home and one title', () => {
    const page = fixture.nativeElement as HTMLElement;
    const shown = (change: object) => {
      component.onNodeLoaded({ ...mockNode, ...change } as never);
      fixture.detectChanges();
      return [...page.querySelectorAll('h1, [slot="purpose"]')].map(each => each.textContent);
    };
    expect(page.querySelector('[data-testid="delivery-home"]')?.getAttribute('href')).toBe('/');

    // A quiz or a framed app has no heading of its own.
    expect(
      shown({
        title: 'Find your path',
        description: 'A brief quiz. See [the site](https://example.org).',
        contentFormat: 'sophia-quiz-json',
      })
    ).toEqual(['Find your path', 'A brief quiz. See the site.']);
    // Many records only repeat their title as their description.
    expect(shown({ description: mockNode.title })).toEqual([mockNode.title]);
    // A path's list of contents opens with its own title.
    expect(shown({ contentFormat: 'epr-composite' })).toEqual([]);
  });

  it('updates SEO metadata', () => {
    component.onNodeLoaded(mockNode as never);
    expect(seoServiceSpy.updateForContent).toHaveBeenCalledWith(
      expect.objectContaining({ id: 'manifesto', title: 'The Elohim Protocol Manifesto' })
    );
  });

  it('says there is nothing at the address, with a way on and without its id', () => {
    component.onNotFound();
    fixture.detectChanges();
    const error = fixture.nativeElement.querySelector('[data-testid="delivery-error"]');
    expect(error.querySelector('h1').textContent).toBe('Nothing here');
    expect(error.textContent).not.toContain('manifesto');
    expect(error.querySelector('[data-testid="delivery-home-link"]').getAttribute('href')).toBe(
      '/'
    );
    expect(error.querySelector('a[href="/lamad/search"]')).not.toBeNull();
  });

  it('can try again after a failure', () => {
    component.onFailed();
    fixture.detectChanges();
    const panel = fixture.nativeElement.querySelector('elohim-state-panel');
    expect(panel.getAttribute('state')).toBe('could-not-load');

    panel.dispatchEvent(new CustomEvent('retry'));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('app-epr-focal')).not.toBeNull();
  });
});
