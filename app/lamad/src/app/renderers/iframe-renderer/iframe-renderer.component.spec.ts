import { type Mock, vi } from 'vitest';
import { ComponentFixture, TestBed, fakeAsync, tick } from '@angular/core/testing';
import { SimpleChange, ChangeDetectorRef, SecurityContext } from '@angular/core';
import { IframeRendererComponent, Html5AppContent } from './iframe-renderer.component';
import { ContentNode } from '../../models/content-node.model';
import { DomSanitizer } from '@angular/platform-browser';

describe('IframeRendererComponent', () => {
  let component: IframeRendererComponent;
  let fixture: ComponentFixture<IframeRendererComponent>;

  const createContentNode = (url: string, metadata: Record<string, unknown> = {}): ContentNode => ({
    id: 'test-iframe',
    title: 'Test Iframe',
    description: 'Test iframe content',
    contentType: 'video',
    contentFormat: 'video-embed',
    content: url,
    tags: ['iframe'],
    relatedNodeIds: [],
    metadata,
  });

  const createHtml5AppNode = (
    content: Html5AppContent,
    metadata: Record<string, unknown> = {}
  ): ContentNode => ({
    id: 'test-html5-app',
    title: 'Test HTML5 App',
    description: 'Test HTML5 app content',
    contentType: 'simulation',
    contentFormat: 'html5-app',
    content,
    tags: ['html5-app', 'interactive'],
    relatedNodeIds: [],
    metadata,
  });

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [IframeRendererComponent],
    }).compileComponents();

    fixture = TestBed.createComponent(IframeRendererComponent);
    component = fixture.componentInstance;
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('URL handling', () => {
    it('should set safe URL from content', () => {
      component.node = createContentNode('https://example.com/embed');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.safeUrl).toBeTruthy();
    });

    it('should handle empty URL with error message', () => {
      component.node = createContentNode('');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      // Empty URL results in error, not a safeUrl
      expect(component.safeUrl).toBeNull();
      expect(component.errorMessage).toBe('Its record does not say where the app is.');
      expect(component.loading).toBe(false);
    });

    it('should handle non-string content with error message', () => {
      const node = createContentNode('');
      (node as any).content = { invalid: 'object' };
      component.node = node;
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      // Invalid content (not Html5AppContent or URL string) results in error
      expect(component.safeUrl).toBeNull();
      expect(component.errorMessage).toBe('Its record does not say where the app is.');
    });
  });

  describe('sandbox attribute', () => {
    it('should have static sandbox attribute on iframe', fakeAsync(() => {
      // Set up component with a valid URL
      const sanitizer = TestBed.inject(DomSanitizer);
      component.safeUrl = sanitizer.bypassSecurityTrustResourceUrl('about:blank');
      component.loading = false;
      fixture.detectChanges();
      tick();

      const iframe = fixture.nativeElement.querySelector('iframe');
      // Static sandbox policy for security (Angular doesn't allow dynamic sandbox)
      expect(iframe.getAttribute('sandbox')).toBe(
        'allow-scripts allow-same-origin allow-forms allow-popups'
      );
    }));
  });

  describe('template rendering', () => {
    let sanitizer: DomSanitizer;

    beforeEach(() => {
      sanitizer = TestBed.inject(DomSanitizer);
      // Set component to stable rendering state
      component.loading = false;
      component.safeUrl = sanitizer.bypassSecurityTrustResourceUrl('about:blank');
    });

    it('should render iframe element', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      const iframe = fixture.nativeElement.querySelector('iframe');
      expect(iframe).toBeTruthy();
    }));

    it('should have iframe-container class', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      const container = fixture.nativeElement.querySelector('.iframe-container');
      expect(container).toBeTruthy();
    }));

    it('should have iframe-content class on iframe', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      const iframe = fixture.nativeElement.querySelector('iframe.iframe-content');
      expect(iframe).toBeTruthy();
    }));

    it('should have allowfullscreen attribute', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      const iframe = fixture.nativeElement.querySelector('iframe');
      expect(iframe.hasAttribute('allowfullscreen')).toBe(true);
    }));
  });

  describe('ngOnChanges', () => {
    it('should not configure if node is not changed', () => {
      component.node = createContentNode('https://example.com');
      component.ngOnChanges({});

      // safeUrl should remain null if ngOnChanges wasn't properly triggered
      expect(component.safeUrl).toBeNull();
    });

    it('should reconfigure when node changes', () => {
      component.node = createContentNode('https://first.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      const firstUrl = component.safeUrl;

      component.node = createContentNode('https://second.com');
      component.ngOnChanges({
        node: new SimpleChange(createContentNode('https://first.com'), component.node, false),
      });

      expect(component.safeUrl).not.toBe(firstUrl);
    });
  });

  describe('YouTube embed URLs', () => {
    it('should handle YouTube embed URLs', () => {
      component.node = createContentNode('https://www.youtube.com/embed/dQw4w9WgXcQ');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.safeUrl).toBeTruthy();
    });
  });

  describe('Vimeo embed URLs', () => {
    it('should handle Vimeo embed URLs', () => {
      component.node = createContentNode('https://player.vimeo.com/video/123456789');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.safeUrl).toBeTruthy();
    });
  });

  describe('security', () => {
    it('should bypass security for trusted URLs', () => {
      component.node = createContentNode('https://trusted-domain.com/embed');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      // The safeUrl should be a SafeResourceUrl type, not a plain string
      expect(component.safeUrl).toBeTruthy();
      expect(typeof component.safeUrl).not.toBe('string');
    });
  });

  describe('HTML5 App mode', () => {
    it('should handle Html5AppContent structure', () => {
      component.node = createHtml5AppNode({
        slug: 'evolution-of-trust',
        entryPoint: 'index.html',
      });
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.safeUrl).toBeTruthy();
    });

    it('should set fallback URL when provided', () => {
      component.node = createHtml5AppNode({
        slug: 'evolution-of-trust',
        entryPoint: 'index.html',
        fallbackUrl: 'https://ncase.me/trust/',
      });
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.fallbackUrl).toBe('https://ncase.me/trust/');
    });

    it('frames the doorway-served bundle even when a fallback URL is present', () => {
      component.node = createHtml5AppNode({
        slug: 'letter-to-dtpr',
        entryPoint: 'index.html',
        fallbackUrl: 'https://claude.ai/artifact/example',
      });
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      const framed = TestBed.inject(DomSanitizer).sanitize(
        SecurityContext.RESOURCE_URL,
        component.safeUrl
      );
      expect(framed).toBe('/apps/letter-to-dtpr/index.html');
      expect(component.fallbackUrl).toBe('https://claude.ai/artifact/example');
    });

    it('should use static sandbox policy (Angular security restriction)', fakeAsync(() => {
      // Note: Angular doesn't allow dynamic sandbox bindings, so we use a static policy
      // that's permissive enough for HTML5 apps
      // Set component to stable state to test DOM structure
      const sanitizer = TestBed.inject(DomSanitizer);
      component.loading = false;
      component.safeUrl = sanitizer.bypassSecurityTrustResourceUrl('about:blank');
      fixture.detectChanges();
      tick();

      const iframe = fixture.nativeElement.querySelector('iframe');
      expect(iframe.getAttribute('sandbox')).toBe(
        'allow-scripts allow-same-origin allow-forms allow-popups'
      );
    }));
  });

  describe('the frame a record asks for', () => {
    const OPEN = 'allow-scripts allow-same-origin allow-forms allow-popups';
    const app = { slug: 'component-gallery', entryPoint: 'index.html' };

    function draw(content: Html5AppContent, metadata: Record<string, unknown>): HTMLIFrameElement {
      fixture.componentRef.setInput('node', createHtml5AppNode(content, metadata));
      fixture.detectChanges();
      const frames = fixture.nativeElement.querySelectorAll('iframe');
      expect(frames.length).toBe(1);
      return frames[0];
    }

    it('keeps the open frame when the record declares no policy', () => {
      expect(draw(app, {}).getAttribute('sandbox')).toBe(OPEN);
    });

    it('keeps the open frame when the record declares allow-same-origin', () => {
      const frame = draw(
        { ...app, capabilities: ['popups'] },
        { securityPolicy: { sandbox: ['allow-scripts', 'allow-same-origin'] } }
      );
      expect(frame.getAttribute('sandbox')).toBe(OPEN);
    });

    it('seals the frame when the declared sandbox leaves out allow-same-origin', () => {
      const frame = draw(app, {
        securityPolicy: { sandbox: ['allow-scripts', 'allow-popups', 'allow-forms'] },
      });
      expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    });

    it('gives a sealed app popups only when it asks, and never a way out of the seal', () => {
      const content = JSON.stringify({ ...app, capabilities: ['popups'] });
      const frame = draw(content as unknown as Html5AppContent, {
        securityPolicy: { sandbox: ['allow-scripts', 'allow-popups-to-escape-sandbox'] },
      });
      expect(frame.getAttribute('sandbox')).toBe('allow-scripts allow-popups');
    });

    it('names the frame after the record, with a plain fallback', () => {
      expect(draw(app, {}).title).toBe('Test HTML5 App');
      fixture.componentRef.setInput('node', { ...createHtml5AppNode(app), title: '' });
      fixture.detectChanges();
      expect(fixture.nativeElement.querySelector('iframe').title).toBe('Interactive content');
    });
  });

  describe('messages with a framed app', () => {
    let frame: HTMLIFrameElement;
    let post: Mock<(message: unknown) => void>;

    beforeEach(() => {
      fixture.componentRef.setInput(
        'node',
        createHtml5AppNode({ slug: 'component-gallery', entryPoint: 'index.html' })
      );
      fixture.detectChanges();
      frame = fixture.nativeElement.querySelector('iframe');
      post = vi.fn<(message: unknown) => void>();
      vi.spyOn(frame.contentWindow!, 'postMessage').mockImplementation(post);
    });

    afterEach(() => document.documentElement.removeAttribute('data-theme'));

    it('sends the page theme when the frame loads', () => {
      document.documentElement.setAttribute('data-theme', 'dark');
      component.onIframeLoad();
      expect(post).toHaveBeenLastCalledWith({ type: 'elohim:theme', theme: 'dark' }, '*');
    });

    it('sends the new theme when the page changes it, and light or dark for "device"', () => {
      window.dispatchEvent(new CustomEvent('elohim-theme-changed', { detail: { theme: 'light' } }));
      expect(post).toHaveBeenLastCalledWith({ type: 'elohim:theme', theme: 'light' }, '*');
      post.mockClear();
      window.dispatchEvent(
        new CustomEvent('elohim-theme-changed', { detail: { theme: 'device' } })
      );
      expect(['light', 'dark']).toContain((post.mock.lastCall?.[0] as { theme: string }).theme);
    });

    it('sends nothing to a page that is not a hosted app', () => {
      fixture.componentRef.setInput('node', createContentNode('https://example.com/embed'));
      fixture.detectChanges();
      post.mockClear();
      component.onIframeLoad();
      expect(post).not.toHaveBeenCalled();
    });

    it('leaves Focus on Escape from its own frame only, and hears nothing else', () => {
      const left = vi.fn();
      component.leaveFocus.subscribe(left);
      const app = frame.contentWindow;
      const say = (source: Window | null, data: unknown): boolean =>
        window.dispatchEvent(new MessageEvent('message', { source, data }));

      say(window, { type: 'elohim:escape' });
      say(null, { type: 'elohim:escape' });
      say(app, { type: 'elohim:height', height: 9000 });
      say(app, null);
      say(app, 'elohim:escape');
      expect(left).not.toHaveBeenCalled();

      say(app, { type: 'elohim:escape' });
      expect(left).toHaveBeenCalledTimes(1);

      fixture.destroy();
      say(app, { type: 'elohim:escape' });
      expect(left).toHaveBeenCalledTimes(1);
    });

    it('passes on a record its own app names, only just after the reader acted', () => {
      const opened = vi.fn();
      component.openRecord.subscribe(opened);
      const app = frame.contentWindow;
      const say = (source: Window | null, data: unknown): boolean =>
        window.dispatchEvent(new MessageEvent('message', { source, data }));
      const acted = (isActive: boolean): unknown =>
        Object.defineProperty(navigator, 'userActivation', {
          value: { isActive },
          configurable: true,
        });

      acted(false);
      say(app, { type: 'elohim:open', id: 'manifesto' });
      acted(true);
      say(window, { type: 'elohim:open', id: 'manifesto' });
      for (const id of ['https://example.com', '../apps/x', 'a/b', '', 7, undefined]) {
        say(app, { type: 'elohim:open', id });
      }
      expect(opened).not.toHaveBeenCalled();

      say(app, { type: 'elohim:open', id: 'manifesto', section: 'holds' });
      say(app, { type: 'elohim:open', id: 'manifesto', section: 4 });
      expect(opened.mock.calls).toEqual([
        [{ id: 'manifesto', section: 'holds' }],
        [{ id: 'manifesto', section: null }],
      ]);
      Reflect.deleteProperty(navigator, 'userActivation');
    });
  });

  describe('loading state', () => {
    it('should start in loading state', () => {
      component.node = createContentNode('https://example.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      expect(component.loading).toBe(true);
    });

    it('should exit loading state on iframe load', () => {
      component.node = createContentNode('https://example.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      component.onIframeLoad();

      expect(component.loading).toBe(false);
    });

    it('should reset loading state when node changes', () => {
      component.node = createContentNode('https://first.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      component.onIframeLoad();
      expect(component.loading).toBe(false);

      component.node = createContentNode('https://second.com');
      component.ngOnChanges({
        node: new SimpleChange(createContentNode('https://first.com'), component.node, false),
      });

      expect(component.loading).toBe(true);
    });
  });

  describe('error state', () => {
    it('should set error message on iframe error', () => {
      component.node = createContentNode('https://example.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });

      component.onIframeError();

      expect(component.errorMessage).toContain('could not reach it');
      expect(component.loading).toBe(false);
    });

    it('should clear error message when node changes', () => {
      component.node = createContentNode('https://first.com');
      component.ngOnChanges({
        node: new SimpleChange(null, component.node, true),
      });
      component.onIframeError();
      expect(component.errorMessage).toBeTruthy();

      component.node = createContentNode('https://second.com');
      component.ngOnChanges({
        node: new SimpleChange(createContentNode('https://first.com'), component.node, false),
      });

      expect(component.errorMessage).toBeNull();
    });
  });

  describe('an app that is slow or not there', () => {
    const app = { slug: 'evolution-of-trust', entryPoint: 'index.html' };
    const panel = (): HTMLElement | null =>
      fixture.nativeElement.querySelector('elohim-state-panel');
    const ways = (): string[] =>
      [...fixture.nativeElement.querySelectorAll('elohim-state-panel [slot="action"]')].map(
        (el: Element) => `${el.textContent?.trim()} ${el.getAttribute('href') ?? ''}`.trim()
      );

    afterEach(() => {
      vi.useRealTimers();
      vi.restoreAllMocks();
    });

    it('offers a way out after ten seconds, and nothing of the kind before', () => {
      vi.useFakeTimers();
      fixture.componentRef.setInput(
        'node',
        createHtml5AppNode({ ...app, fallbackUrl: 'https://ncase.me/trust/' })
      );
      fixture.detectChanges();
      expect(panel()?.getAttribute('state')).toBe('loading');
      expect(ways()).toEqual([]);

      vi.advanceTimersByTime(10_000);
      fixture.detectChanges();
      expect(panel()?.textContent).toContain('This is taking a while');
      expect(ways()).toEqual(['Try again', 'Open it in a new tab https://ncase.me/trust/']);
    });

    it('never offers a sealed app at our own address', () => {
      vi.useFakeTimers();
      fixture.componentRef.setInput(
        'node',
        createHtml5AppNode(app, { securityPolicy: { sandbox: ['allow-scripts'] } })
      );
      fixture.detectChanges();
      vi.advanceTimersByTime(10_000);
      fixture.detectChanges();
      expect(ways()).toEqual(['Try again']);
    });

    it('says so when the frame loaded an error page instead of the app', async () => {
      vi.spyOn(globalThis, 'fetch').mockResolvedValue(new Response('{}', { status: 404 }));
      fixture.componentRef.setInput('node', createHtml5AppNode(app));
      fixture.detectChanges();
      component.onIframeLoad();
      await vi.waitFor(() => expect(component.loading).toBe(false));
      fixture.detectChanges();
      expect(panel()?.getAttribute('state')).toBe('could-not-load');
      expect(panel()?.textContent).toContain('does not hold its files');
    });
  });
});
