/**
 * EprFocalComponent — the renderer host extracted from content-delivery.
 * Pins: slug → load → nodeLoaded; null → notFound; error → failed; a registered
 * renderer is created with the node as input; no renderer → format fallback.
 */
import { Component, EventEmitter, Output, input } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { of, Subject, throwError } from 'rxjs';
import { describe, expect, it, vi, beforeEach } from 'vitest';

import { ContentService } from '@app/lamad/services/content.service';
import { RendererRegistryService } from '@app/lamad/renderers/renderer-registry.service';

import { ContentBackendService } from '../../services/content.service';
import { EprFocalComponent } from './epr-focal.component';

@Component({ selector: 'app-test-frame-renderer', template: '' })
class TestFrameRendererComponent {
  readonly node = input<unknown>();
  @Output() readonly leaveFocus = new EventEmitter<void>();
  @Output() readonly openRecord = new EventEmitter<{ id: string; section: string | null }>();
}

@Component({ selector: 'app-test-markdown-renderer', template: '<p class="rendered">rendered</p>' })
class TestMarkdownRendererComponent {
  readonly node = input<unknown>();
}

const mockNode = {
  id: 'manifesto',
  title: 'The Elohim Protocol Manifesto',
  description: 'Founding document',
  contentType: 'epic',
  contentFormat: 'plaintext',
  content: 'plain body',
  reach: 'commons',
  stewardedBy: [],
  tags: [],
  relatedNodeIds: [],
  metadata: {},
};

describe('EprFocalComponent', () => {
  let fixture: ComponentFixture<EprFocalComponent>;
  let contentServiceSpy: { getContentBySlug: ReturnType<typeof vi.fn> };
  let registrySpy: { getRenderer: ReturnType<typeof vi.fn>; register: ReturnType<typeof vi.fn> };

  beforeEach(async () => {
    contentServiceSpy = { getContentBySlug: vi.fn().mockReturnValue(of(mockNode)) };
    registrySpy = { getRenderer: vi.fn().mockReturnValue(null), register: vi.fn() };
    await TestBed.configureTestingModule({
      imports: [EprFocalComponent],
      providers: [
        { provide: ContentService, useValue: contentServiceSpy },
        {
          provide: ContentBackendService,
          useValue: {
            getContent: vi.fn().mockReturnValue(of(mockNode)),
            invalidateContent: vi.fn(),
          },
        },
        { provide: RendererRegistryService, useValue: registrySpy },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(EprFocalComponent);
  });

  function setSlug(slug: string): void {
    fixture.componentRef.setInput('slug', slug);
    fixture.detectChanges();
  }

  it('uses the explicit anonymous reader for body loading only when opted in', () => {
    fixture.componentRef.setInput('anonymousPublicRead', true);
    setSlug('manifesto');
    expect(TestBed.inject(ContentBackendService).getContent).toHaveBeenCalledWith(
      'manifesto',
      true
    );
    expect(contentServiceSpy.getContentBySlug).not.toHaveBeenCalled();
  });

  it('loads the node for the slug and emits nodeLoaded', () => {
    const loaded = vi.fn();
    fixture.componentInstance.nodeLoaded.subscribe(loaded);
    setSlug('manifesto');
    expect(contentServiceSpy.getContentBySlug).toHaveBeenCalledWith('manifesto');
    expect(loaded).toHaveBeenCalledWith(mockNode);
  });

  it('renders the plaintext fallback when no renderer is registered', () => {
    setSlug('manifesto');
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.plaintext-content')?.textContent).toContain(
      'plain body'
    );
  });

  it('emits notFound when the slug resolves to null', () => {
    contentServiceSpy.getContentBySlug.mockReturnValue(of(null));
    const notFound = vi.fn();
    fixture.componentInstance.notFound.subscribe(notFound);
    setSlug('missing');
    expect(notFound).toHaveBeenCalledWith('missing');
  });

  it('emits failed when the load errors', () => {
    contentServiceSpy.getContentBySlug.mockReturnValue(throwError(() => new Error('boom')));
    const failed = vi.fn();
    fixture.componentInstance.failed.subscribe(failed);
    setSlug('manifesto');
    expect(failed).toHaveBeenCalledWith('manifesto');
  });

  it.each([
    ['a stand-in record', { contentType: 'placeholder' }],
    [
      'the address of bytes it could not fetch',
      { content: 'bafkr4ig4ucntsmree5mo6gimag3ukr746uwxbys6mnjdfbvulatsmzlcfq' },
    ],
  ])('says the load failed when the answer is %s, and forgets it', (_what, answer) => {
    contentServiceSpy.getContentBySlug.mockReturnValue(of({ ...mockNode, ...answer }));
    const failed = vi.fn();
    fixture.componentInstance.failed.subscribe(failed);
    setSlug('manifesto');
    expect(failed).toHaveBeenCalledWith('manifesto');
    expect(fixture.componentInstance.node).toBeNull();
    expect(TestBed.inject(ContentBackendService).invalidateContent).toHaveBeenCalledWith(
      'manifesto'
    );
  });

  it('reloads when the slug input changes', () => {
    setSlug('manifesto');
    setSlug('succession');
    expect(contentServiceSpy.getContentBySlug).toHaveBeenNthCalledWith(2, 'succession');
  });

  it('creates a registered renderer as the node arrives and never shows the raw fallback', () => {
    // An /epr/<id> markdown page showed its raw text when the node arrived after the view was
    // initialized: the renderer was created only in a later ngAfterViewChecked, and until then
    // (or for good, when no further change detection came) the template's fallback was true.
    const arrives = new Subject<typeof mockNode>();
    contentServiceSpy.getContentBySlug.mockReturnValue(arrives);
    registrySpy.getRenderer.mockReturnValue(TestMarkdownRendererComponent);
    setSlug('letter');
    arrives.next({ ...mockNode, contentFormat: 'markdown', content: '## Who is writing' });
    expect(fixture.componentInstance.hasRegisteredRenderer).toBe(true);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.fallback-content')).toBeNull();
    expect(fixture.nativeElement.querySelector('.rendered')?.textContent).toBe('rendered');
  });

  it('passes on a framed app’s wish to leave Focus or open a record', () => {
    registrySpy.getRenderer.mockReturnValue(TestFrameRendererComponent);
    const left = vi.fn();
    fixture.componentInstance.leaveFocus.subscribe(left);
    setSlug('gallery');
    fixture.detectChanges();
    const renderer = fixture.debugElement.query(
      el => el.componentInstance instanceof TestFrameRendererComponent
    ).componentInstance as TestFrameRendererComponent;
    renderer.leaveFocus.emit();
    expect(left).toHaveBeenCalledTimes(1);
    const opened = vi.fn();
    fixture.componentInstance.openRecord.subscribe(opened);
    renderer.openRecord.emit({ id: 'manifesto', section: null });
    expect(opened).toHaveBeenCalledWith({ id: 'manifesto', section: null });
  });
});
