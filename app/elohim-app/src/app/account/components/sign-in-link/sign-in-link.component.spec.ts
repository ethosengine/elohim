import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { SignInLinkComponent } from './sign-in-link.component';

describe('SignInLinkComponent', () => {
  const show = async (returnUrl: string): Promise<HTMLElement> => {
    TestBed.configureTestingModule({
      providers: [provideRouter([{ path: 'link', component: SignInLinkComponent }])],
    });
    const harness = await RouterTestingHarness.create();
    await harness.navigateByUrl(`/link?returnUrl=${encodeURIComponent(returnUrl)}`);
    return harness.routeNativeElement!;
  };
  const wayOn = (page: HTMLElement) =>
    TestBed.inject(Router).parseUrl(page.querySelector('a[slot="action"]')!.getAttribute('href')!);

  it('says the link did not work, and offers the sign-in that leads to the page they wanted', async () => {
    const page = await show('/account/security');

    expect(page.textContent).toContain('That link could not sign you in');
    expect(wayOn(page).toString()).toBe('/identity/login?returnUrl=%2Faccount%2Fsecurity');
  });

  it('leads only to a page of this app afterwards', async () => {
    const page = await show('https://unknown.example/account');

    expect(wayOn(page).queryParams['returnUrl']).toBe('/account');
  });
});
