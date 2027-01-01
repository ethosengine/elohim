/** @vitest-environment jsdom */

import '@analogjs/vitest-angular/setup-zone';
import '@angular/compiler';

import { getTestBed, TestBed } from '@angular/core/testing';
import { BrowserTestingModule, platformBrowserTesting } from '@angular/platform-browser/testing';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import { AppComponent } from './app.component.js';

const settle = () => new Promise<void>(resolve => setTimeout(resolve, 20));

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });

type AddressField = HTMLElement & {
  resolveIdentifier?: (typed: string) => Promise<{ ok: boolean; reason?: string }>;
};

/** The sign-in used when the host does not answer for itself: an address, then a password. */
describe('AppComponent — signing in by address and password', () => {
  let login: () => Promise<Response>;

  beforeAll(() => {
    getTestBed().initTestEnvironment(BrowserTestingModule, platformBrowserTesting());
  });

  beforeEach(() => {
    window.history.replaceState(null, '', '/auth/portal/');
    login = async () => json(200, {});
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes('/auth/login')) return login();
      if (url.includes('/healthz')) {
        if (url.includes('nowhere')) throw new TypeError('Failed to fetch');
        return new Response('ok');
      }
      await settle();
      return new Response('not found', { status: 404 });
    }) as unknown as typeof fetch;
  });

  afterEach(() => TestBed.resetTestingModule());

  /** As in a browser: the page is drawn again while the host is still being asked. */
  async function render() {
    TestBed.configureTestingModule({ imports: [AppComponent] });
    const fixture = TestBed.createComponent(AppComponent);
    fixture.detectChanges();
    await vi.waitUntil(() => fixture.componentInstance.identityPending(), {
      interval: 0,
    });
    fixture.detectChanges();
    await vi.waitUntil(() => !fixture.componentInstance.identityPending(), {
      interval: 0,
    });
    fixture.detectChanges();
    const root = fixture.nativeElement as HTMLElement;
    return { fixture, root, page: fixture.componentInstance };
  }

  /** On to the password card, with what the page told the card kept in `said`. */
  async function atPassword() {
    const { fixture, root, page } = await render();
    root.querySelector('elohim-imagodei-federated-resolver')!.dispatchEvent(
      new CustomEvent('resolved', {
        detail: {
          identifier: 'ada@alpha.elohim.host',
          doorwayUrl: 'https://alpha.elohim.host',
        },
      })
    );
    fixture.detectChanges();
    const said: (string | null)[] = [];
    const card = root.querySelector('elohim-imagodei-login-card')!;
    Object.assign(card, {
      setError: (words: string | null) => said.push(words),
    });
    const submit = async () => {
      await page
        .onPasswordSubmit(
          new CustomEvent('password-submit', {
            detail: {
              identifier: 'ada@alpha.elohim.host',
              password: 'pw',
              remember: false,
            },
          })
        )
        .catch(() => undefined);
      fixture.detectChanges();
    };
    return { root, said, submit };
  }

  it('Continue looks the address up, though the field appears only after the host was asked', async () => {
    const { root } = await render();
    const field = root.querySelector<AddressField>('elohim-imagodei-federated-resolver')!;
    expect(await field.resolveIdentifier?.('ada@alpha.elohim.host')).toMatchObject({ ok: true });
  });

  it('says in words why an address was not found, and keeps the field for another try', async () => {
    const { fixture, root } = await render();
    const field = root.querySelector<AddressField>('elohim-imagodei-federated-resolver')!;

    const unreachable = await field.resolveIdentifier?.('ada@nowhere.host');
    expect(unreachable?.reason).toContain('We could not find a doorway at nowhere.host');
    expect((await field.resolveIdentifier?.('ada'))?.reason).toContain('like name@');

    field.dispatchEvent(new CustomEvent('resolve-error', { detail: unreachable }));
    fixture.detectChanges();
    // Anything in the shell's error region takes the place of the form.
    expect(root.querySelector('[slot="error-region"]')).toBeNull();
  });

  it('a refused password keeps the card, with the page’s own words on it', async () => {
    login = async () => json(401, { error: 'Invalid credentials' });
    const { root, said, submit } = await atPassword();
    await submit();

    expect(root.querySelector('[slot="error-region"]')).toBeNull();
    expect(root.querySelector('elohim-imagodei-login-card')).not.toBeNull();
    expect(said).toEqual(['That address and password don’t match. Check both and try again.']);
  });

  it('says a slowed sign-in is a wait, and for how long', async () => {
    login = async () => json(429, { error: 'rate_limited', retryAfter: 30 });
    const { said, submit } = await atPassword();
    await submit();
    expect(said.at(-1)).toContain('try again in 30 seconds');
  });

  it('a dropped connection frees the card and says nothing was checked', async () => {
    login = async () => {
      throw new TypeError('Failed to fetch');
    };
    const { said, submit } = await atPassword();
    await submit();
    expect(said).toHaveLength(1);
    expect(said[0]).toContain('nothing was checked');
  });

  it('a sign-in that leads nowhere else also frees the card', async () => {
    const { said, submit } = await atPassword();
    await submit();
    expect(said).toEqual([null]);
  });
});
