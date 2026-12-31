import { vi } from 'vitest';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import {
  ChangeDetectionStrategy,
  Component,
  SimpleChange,
  ViewChild,
  ViewContainerRef,
} from '@angular/core';

import { of } from 'rxjs';

import { MarkdownRendererComponent, TocEntry } from './markdown-renderer.component';
import { ReadingContentsService } from './reading-contents.service';
import { ContentNode } from '../../models/content-node.model';
import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';
import {
  LAMAD_EPR_RESOLVER,
  LAMAD_EPR_NAV,
  LAMAD_EPR_RESOLUTION_PROVIDER,
} from '../../interfaces/cross-pillar.interface';
import { PathService } from '../../services/path.service';
import { PathContextService } from '../../services/path-context.service';

/** The EPR focal slot's shape: an OnPush host that creates the renderer dynamically. */
@Component({
  standalone: true,
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: '<ng-container #host></ng-container>',
})
class OnPushFocalHostComponent {
  @ViewChild('host', { read: ViewContainerRef, static: true }) host!: ViewContainerRef;
}

describe('MarkdownRendererComponent', () => {
  let component: MarkdownRendererComponent;
  let fixture: ComponentFixture<MarkdownRendererComponent>;

  // Mock StorageClientService
  const mockStorageClientService = {
    getBlobUrl: (hash: string) => `https://test-doorway.example.com/blob/${hash}`,
  };

  const mockPathService = {
    findContentInPaths: vi.fn().mockReturnValue(of([])),
    listPaths: vi.fn().mockReturnValue(of({ paths: [] })),
    getPath: vi.fn(),
  };

  const mockPathContextService = {
    currentContext: null as { pathId: string } | null,
  };

  const createContentNode = (content: string): ContentNode => ({
    id: 'test-markdown',
    title: 'Test Markdown',
    description: 'Test markdown content',
    contentType: 'concept',
    contentFormat: 'markdown',
    content,
    tags: ['markdown'],
    relatedNodeIds: [],
    metadata: {},
  });

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [MarkdownRendererComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: LAMAD_STORAGE_CLIENT, useValue: mockStorageClientService },
        { provide: PathService, useValue: mockPathService },
        { provide: PathContextService, useValue: mockPathContextService },
        {
          provide: LAMAD_EPR_RESOLVER,
          useValue: {
            resolve: vi.fn().mockReturnValue(of(null)),
            resolveEprHead: vi.fn().mockReturnValue(of(null)),
            resolveUrl: vi
              .fn()
              .mockReturnValue({ ref: {}, url: '', route: null, href: '/epr/test' }),
            resolveInContext: vi
              .fn()
              .mockReturnValue({ route: null, href: '/epr/test', resolution: 'standalone' }),
            resolveBlobUrl: vi.fn().mockReturnValue(''),
          },
        },
        {
          provide: LAMAD_EPR_NAV,
          useValue: { navigate: vi.fn(), ownsPath: vi.fn(() => false), recordHandoff: vi.fn() },
        },
        {
          provide: LAMAD_EPR_RESOLUTION_PROVIDER,
          useValue: {
            resolveRoute: vi.fn().mockReturnValue({ route: null, href: '/epr/test' }),
            resolveHead: vi.fn().mockResolvedValue({ state: 'missing' }),
            resolveBody: vi.fn().mockResolvedValue({ state: 'missing' }),
          },
        },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(MarkdownRendererComponent);
    component = fixture.componentInstance;
  });

  afterEach(() => {
    // Clean up any scroll listeners
    if (component.ngOnDestroy) {
      component.ngOnDestroy();
    }
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('markdown rendering', () => {
    it('shows the parsed article inside an OnPush host that created it dynamically', async () => {
      const hostFixture = TestBed.createComponent(OnPushFocalHostComponent);
      hostFixture.autoDetectChanges();
      const ref = hostFixture.componentInstance.host.createComponent(MarkdownRendererComponent);
      ref.setInput('node', createContentNode('# Hello World\n\nThis is a test.'));
      await hostFixture.whenStable();
      await new Promise(resolve => setTimeout(resolve, 0));
      await hostFixture.whenStable();

      const article = (ref.location.nativeElement as HTMLElement).querySelector(
        '.markdown-content'
      );
      expect(article?.textContent).toContain('Hello World');
      ref.destroy();
    });

    it('should render basic markdown', async () => {
      component.node = createContentNode('# Hello World\n\nThis is a test.');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.renderedContent).toBeTruthy();
    });

    it('should render markdown with multiple headings', async () => {
      const markdown = `# Heading 1
## Heading 2
### Heading 3`;

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries.length).toBe(3);
    });

    it('should handle code blocks', async () => {
      const markdown = '```javascript\nconst x = 1;\n```';

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.renderedContent).toBeTruthy();
    });

    it('should warn for non-string content', async () => {
      vi.spyOn(console, 'warn');
      const node = createContentNode('');
      (node as any).content = { invalid: 'object' };
      component.node = node;
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(console.warn).toHaveBeenCalledWith('Markdown renderer expects string content');
    });
  });

  describe('table of contents', () => {
    it('should generate TOC from headings', async () => {
      const markdown = `# First
## Second
### Third`;

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries.length).toBe(3);
      expect(component.tocEntries[0].level).toBe(1);
      expect(component.tocEntries[1].level).toBe(2);
      expect(component.tocEntries[2].level).toBe(3);
    });

    it('should emit tocGenerated event', async () => {
      let emittedToc: TocEntry[] = [];
      component.tocGenerated.subscribe((toc: TocEntry[]) => {
        emittedToc = toc;
      });

      component.node = createContentNode('# Test');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(emittedToc.length).toBe(1);
    });

    it('should generate unique IDs for duplicate headings', async () => {
      const markdown = `# Test
# Test
# Test`;

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      const ids = component.tocEntries.map(e => e.id);
      const uniqueIds = new Set(ids);
      expect(uniqueIds.size).toBe(3);
    });

    it('should toggle TOC visibility', () => {
      expect(component.tocVisible).toBe(false);

      component.toggleToc();
      expect(component.tocVisible).toBe(true);

      component.toggleToc();
      expect(component.tocVisible).toBe(false);
    });
  });

  describe('scroll behavior', () => {
    it('should scroll to heading when link clicked', async () => {
      const markdown = '# Test Heading';
      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      // Create a mock element (jsdom doesn't implement scrollIntoView, so assign it first)
      const mockElement = document.createElement('div');
      mockElement.id = component.tocEntries[0].id;
      mockElement.scrollIntoView = vi.fn();
      document.body.appendChild(mockElement);
      vi.spyOn(mockElement, 'scrollIntoView');

      const event = new Event('click');
      vi.spyOn(event, 'preventDefault');

      component.scrollToHeading(event, component.tocEntries[0].id);

      expect(event.preventDefault).toHaveBeenCalled();
      expect(mockElement.scrollIntoView).toHaveBeenCalledWith({
        behavior: 'smooth',
        block: 'start',
      });
      expect(component.activeHeadingId).toBe(component.tocEntries[0].id);

      document.body.removeChild(mockElement);
    });

    it('should close TOC on mobile after clicking link', async () => {
      const markdown = '# Test';
      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      // Mock mobile viewport
      vi.spyOn(window, 'innerWidth', 'get').mockReturnValue(500);

      // Create mock element (jsdom doesn't implement scrollIntoView)
      const mockElement = document.createElement('div');
      mockElement.id = component.tocEntries[0].id;
      mockElement.scrollIntoView = vi.fn();
      document.body.appendChild(mockElement);

      component.toggleToc();
      const event = new Event('click');
      component.scrollToHeading(event, component.tocEntries[0].id);

      expect(component.tocVisible).toBe(false);

      document.body.removeChild(mockElement);
    });

    it('should scroll to top when scrollToTop called', () => {
      vi.spyOn(window, 'scrollTo');
      component.scrollToTop();
      expect(window.scrollTo).toHaveBeenCalled();
    });
  });

  describe('embedded mode', () => {
    it('should apply embedded class when embedded is true', async () => {
      // renderMarkdown() (triggered by ngOnChanges) is async and populates
      // tocEntries from the parsed markdown — a *ngIf="tocEntries.length > 0"
      // binding that starts false. Rendering BEFORE that promise resolves
      // commits 'false' as the checked value; a later detectChanges() that
      // then sees tocEntries populated trips NG0100 under
      // ChangeDetectionStrategy.Eager (Angular 22). Awaiting whenStable()
      // before the (single) detectChanges() call lets the async update land
      // first, so the binding is only ever checked in its final state.
      component.embedded = true;
      component.node = createContentNode('# Test');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      await fixture.whenStable();
      fixture.detectChanges();

      const wrapper = fixture.nativeElement.querySelector('.markdown-wrapper');
      expect(wrapper.classList.contains('embedded')).toBe(true);
    });
  });

  describe('lifecycle', () => {
    it('should set up scroll listener after view init', () => {
      vi.spyOn(window, 'addEventListener');
      component.ngAfterViewInit();
      expect(window.addEventListener).toHaveBeenCalledWith('scroll', expect.any(Function), {
        capture: true,
        passive: true,
      });
    });

    it('marks the place reached while scrolling, inside a page that looks only when told', async () => {
      @Component({
        imports: [MarkdownRendererComponent],
        changeDetection: ChangeDetectionStrategy.OnPush,
        template: '<app-markdown-renderer [node]="node" />',
      })
      class OnPushPage {
        node = createContentNode('## One\n\n## Two\n\n## Three');
      }
      const page = TestBed.createComponent(OnPushPage);
      document.body.append(page.nativeElement);
      page.autoDetectChanges();
      await page.whenStable();
      const headings = () => page.nativeElement.querySelectorAll('.markdown-content h2');
      await vi.waitFor(() => expect(headings().length).toBe(3));
      const [one, two, three] = headings();
      one.getBoundingClientRect = () => ({ top: -400 }) as DOMRect;
      two.getBoundingClientRect = () => ({ top: 10 }) as DOMRect;
      three.getBoundingClientRect = () => ({ top: 900 }) as DOMRect;
      await vi.waitFor(() => {
        window.dispatchEvent(new Event('scroll'));
        expect(page.nativeElement.querySelector('.toc-active')?.textContent.trim()).toBe('Two');
      });
      page.destroy();
    });

    it('should remove scroll listener on destroy', () => {
      vi.spyOn(window, 'removeEventListener');
      component.ngAfterViewInit();
      component.ngOnDestroy();
      expect(window.removeEventListener).toHaveBeenCalled();
    });
  });

  describe('inside a page', () => {
    async function show(text: string, inputs: Record<string, unknown> = {}): Promise<HTMLElement> {
      fixture.componentRef.setInput('node', createContentNode(text));
      for (const [name, value] of Object.entries(inputs)) {
        fixture.componentRef.setInput(name, value);
      }
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
      return fixture.nativeElement;
    }

    it('gives headings and record links addresses that work when copied', async () => {
      history.replaceState(null, '', '/epr/succession');
      const page = await show(
        '# Work\n\n[a](epr:manifesto) [**b**](./constitution.md#terms) [c](../../arch/x.md)'
      );
      expect(page.querySelector('h1 a')?.getAttribute('href')).toBe('/epr/succession#work');
      const links = [...page.querySelectorAll('p a')];
      expect(links.map(a => a.getAttribute('href'))).toEqual([
        '/epr/manifesto',
        '/epr/constitution#terms',
      ]);
      expect(links[1].innerHTML).toBe('<strong>b</strong>');
      expect(page.querySelector('p')?.textContent).toContain('c');
      history.replaceState(null, '', '/');
    });

    it('leaves the page its one h1 when the page shows the title', async () => {
      const page = await show('# Test Markdown\n\n# Another\n\n## Part', {
        titleShown: true,
      });
      const headings = [...page.querySelectorAll('.markdown-content :is(h1, h2, h3)')];
      expect(headings.map(h => h.tagName)).toEqual(['H2', 'H3']);
      expect(headings[0].textContent).toContain('Another');
    });

    it('lets the keyboard reach a wide table and code, and hides nothing it can focus', async () => {
      const page = await show('## A\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```');
      expect(page.querySelector('table')?.parentElement?.tabIndex).toBe(0);
      expect(page.querySelector('pre')?.tabIndex).toBe(0);
      expect(page.querySelector('[aria-hidden="true"] a, a[aria-hidden="true"]')).toBeNull();
    });

    it('opens Contents over a page that waits, and Escape from anywhere closes it', async () => {
      const outside = document.createElement('button');
      const page = await show('## 1\n\n## 2\n\n## 3', { embedded: true });
      document.body.append(outside, page);
      const contents = TestBed.inject(ReadingContentsService);
      contents.placed.set(true);
      fixture.detectChanges();
      expect(page.querySelector('.reading-tools')).toBeNull();

      contents.current()!.toggle(outside);
      fixture.detectChanges();
      await vi.waitFor(() => expect(document.activeElement?.className).toBe('toc-close'));
      const article = page.querySelector('.markdown-content')!;
      expect(article.hasAttribute('inert')).toBe(true);

      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(contents.current()!.open()).toBe(false);
      expect(article.hasAttribute('inert')).toBe(false);
      await vi.waitFor(() => expect(document.activeElement).toBe(outside));
      outside.remove();
      fixture.destroy();
      expect(contents.current()).toBeNull();
    });

    it('stays at the section of its address while the page grows, until the reader moves', async () => {
      let grown!: () => void;
      vi.stubGlobal(
        'ResizeObserver',
        class {
          constructor(changed: () => void) {
            grown = changed;
          }
          observe(): void {}
          disconnect(): void {}
        }
      );
      history.replaceState(null, '', '/epr/succession#two');
      const came = vi.fn();
      Element.prototype.scrollIntoView = came;
      const page = await show('## One\n\n## Two');
      document.body.append(page);
      await vi.waitFor(() => {
        grown();
        expect(came.mock.contexts.at(-1)).toHaveProperty('id', 'two');
      });
      const before = came.mock.calls.length;
      grown();
      expect(came.mock.calls.length).toBe(before + 1);
      window.dispatchEvent(new Event('wheel'));
      grown();
      expect(came.mock.calls.length).toBe(before + 1);
      history.replaceState(null, '', '/');
      vi.unstubAllGlobals();
    });

    it('offers Contents only for a text long enough to need it', async () => {
      expect((await show('## One\n\n## Two')).querySelector('.toc-sidebar')).toBeNull();
      expect((await show('## 1\n\n## 2\n\n## 3')).querySelector('.toc-sidebar')).not.toBeNull();
    });
  });

  describe('ID generation', () => {
    it('should generate lowercase IDs', async () => {
      const markdown = '# UPPERCASE HEADING';
      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries[0].id).toBe(component.tocEntries[0].id.toLowerCase());
    });

    it('should replace spaces with hyphens', async () => {
      const markdown = '# Test Heading Here';
      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries[0].id).toContain('-');
      expect(component.tocEntries[0].id).not.toContain(' ');
    });

    it('should remove special characters', async () => {
      const markdown = '# Test! @Heading#';
      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries[0].id).not.toContain('!');
      expect(component.tocEntries[0].id).not.toContain('@');
      expect(component.tocEntries[0].id).not.toContain('#');
    });

    it('should truncate long IDs', async () => {
      const longHeading = '# ' + 'A'.repeat(100);
      component.node = createContentNode(longHeading);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.tocEntries[0].id.length).toBeLessThanOrEqual(50);
    });
  });

  describe('GFM support', () => {
    it('should render task lists', async () => {
      const markdown = `- [ ] Task 1
- [x] Task 2`;

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.renderedContent).toBeTruthy();
    });

    it('should render tables', async () => {
      const markdown = `| Header 1 | Header 2 |
| --- | --- |
| Cell 1 | Cell 2 |`;

      component.node = createContentNode(markdown);
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      fixture.detectChanges();
      await fixture.whenStable();

      expect(component.renderedContent).toBeTruthy();
    });
  });

  describe('back to top button', () => {
    it('should initially hide back to top button', () => {
      expect(component.showBackToTop).toBe(false);
    });

    it('should show back to top button after scrolling', async () => {
      component.ngAfterViewInit();

      // Simulate scroll event
      Object.defineProperty(window, 'scrollY', { value: 400, writable: true });
      window.dispatchEvent(new Event('scroll'));
      await fixture.whenStable();

      expect(component.showBackToTop).toBe(true);
    });
  });
});

describe('MarkdownRendererComponent — cross-path prefetch', () => {
  let component: MarkdownRendererComponent;
  let fixture: ComponentFixture<MarkdownRendererComponent>;
  let pathServiceSpy: { findContentInPaths: ReturnType<typeof vi.fn> };
  let pathContextSpy: { currentContext: { pathId: string } | null };

  const createContentNode = (content: string): ContentNode => ({
    id: 'test-markdown',
    title: 'Test',
    description: '',
    contentType: 'concept',
    contentFormat: 'markdown',
    content,
    tags: [],
    relatedNodeIds: [],
    metadata: {},
  });

  beforeEach(async () => {
    pathServiceSpy = {
      findContentInPaths: vi.fn().mockReturnValue(of([])),
    };
    pathContextSpy = {
      currentContext: { pathId: 'elohim-protocol' },
    };

    await TestBed.configureTestingModule({
      imports: [MarkdownRendererComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        {
          provide: LAMAD_STORAGE_CLIENT,
          useValue: { getBlobUrl: (h: string) => `https://test/blob/${h}` },
        },
        { provide: PathService, useValue: pathServiceSpy },
        { provide: PathContextService, useValue: pathContextSpy },
        {
          provide: LAMAD_EPR_RESOLVER,
          useValue: {
            resolve: vi.fn().mockReturnValue(of(null)),
            resolveEprHead: vi.fn().mockReturnValue(of(null)),
            resolveUrl: vi
              .fn()
              .mockReturnValue({ ref: {}, url: '', route: null, href: '/epr/test' }),
            resolveInContext: vi
              .fn()
              .mockReturnValue({ route: null, href: '/epr/test', resolution: 'standalone' }),
            resolveBlobUrl: vi.fn().mockReturnValue(''),
          },
        },
        {
          provide: LAMAD_EPR_NAV,
          useValue: { navigate: vi.fn(), ownsPath: vi.fn(() => false), recordHandoff: vi.fn() },
        },
        {
          provide: LAMAD_EPR_RESOLUTION_PROVIDER,
          useValue: {
            resolveRoute: vi.fn().mockReturnValue({ route: null, href: '/epr/test' }),
            resolveHead: vi.fn().mockResolvedValue({ state: 'missing' }),
            resolveBody: vi.fn().mockResolvedValue({ state: 'missing' }),
          },
        },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(MarkdownRendererComponent);
    component = fixture.componentInstance;
  });

  afterEach(() => {
    component?.ngOnDestroy();
  });

  it('should prefetch cross-path data for EPR links in markdown', async () => {
    const markdown = 'Read about [REA](epr:rea-foundations) and [trust](epr:web-of-trust).';

    component.node = createContentNode(markdown);
    component.ngOnChanges({
      node: new SimpleChange(null, component.node, true),
    });
    fixture.detectChanges();
    await fixture.whenStable();

    // Should call findContentInPaths for each unique EPR content ID
    expect(pathServiceSpy.findContentInPaths).toHaveBeenCalledWith(
      'rea-foundations',
      'elohim-protocol'
    );
    expect(pathServiceSpy.findContentInPaths).toHaveBeenCalledWith(
      'web-of-trust',
      'elohim-protocol'
    );
  });

  it('should not prefetch when no path context', async () => {
    pathContextSpy.currentContext = null;
    const markdown = 'Link to [REA](epr:rea-foundations).';

    component.node = createContentNode(markdown);
    component.ngOnChanges({
      node: new SimpleChange(null, component.node, true),
    });
    fixture.detectChanges();
    await fixture.whenStable();

    expect(pathServiceSpy.findContentInPaths).not.toHaveBeenCalled();
  });

  it('should deduplicate EPR content IDs before prefetching', async () => {
    const markdown =
      'First [link](epr:manifesto) and second [link](epr:manifesto) to same content.';

    component.node = createContentNode(markdown);
    component.ngOnChanges({
      node: new SimpleChange(null, component.node, true),
    });
    fixture.detectChanges();
    await fixture.whenStable();

    // Should only call once for the deduplicated ID
    const calls = pathServiceSpy.findContentInPaths.mock.calls.filter(
      (c: string[]) => c[0] === 'manifesto'
    );
    expect(calls.length).toBe(1);
  });
});
