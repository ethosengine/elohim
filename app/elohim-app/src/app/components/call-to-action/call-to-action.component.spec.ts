import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { IdentityService } from '@app/imagodei/services/identity.service';
import { provideQuietEprCards } from '@app/testing/mocks/epr-cards';

import { CallToActionComponent } from './call-to-action.component';

describe('CallToActionComponent', () => {
  let fixture: ComponentFixture<CallToActionComponent>;
  let root: HTMLElement;
  const isSignedIn = signal(false);
  const mode = signal('anonymous');

  beforeEach(async () => {
    isSignedIn.set(false);
    mode.set('anonymous');
    await TestBed.configureTestingModule({
      imports: [CallToActionComponent],
      providers: [
        provideRouter([]),
        { provide: SignedInPersonService, useValue: { isSignedIn } },
        { provide: IdentityService, useValue: { mode } },
        provideQuietEprCards(),
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(CallToActionComponent);
    root = fixture.nativeElement as HTMLElement;
    fixture.detectChanges();
  });

  const rungs = () =>
    Array.from(
      root.querySelectorAll('[data-testid="landing-stewardship-ladder"] [role="listitem"]')
    );
  const here = () =>
    rungs()
      .filter(rung => rung.textContent?.includes('You are here'))
      .map(rung => rung.querySelector('h3')?.textContent);

  it('should render the main heading', () => {
    expect(root.querySelector('h2')?.textContent).toBe('Love as Technology');
  });

  it('offers an account to a stranger, and names the code link for what it is', () => {
    const register = root.querySelector('[data-testid="landing-cta-register"]');
    expect(register?.getAttribute('href')).toBe('/identity/register');
    expect(root.querySelector('a[href^="https://github.com"]')?.textContent).toContain('GitHub');

    isSignedIn.set(true);
    fixture.detectChanges();
    expect(root.querySelector('[data-testid="landing-cta-register"]')).toBeNull();
  });

  it('should render quotes with authors', () => {
    const authors = root.querySelectorAll('.quote .quote-author');
    expect(authors.length).toBe(2);
    expect(authors[0].textContent).toContain('William Gibson');
    expect(authors[1].textContent).toContain('Arundhati Roy');
  });

  it('should render the progressive stewardship ladder with all four rungs', () => {
    expect(rungs().map(rung => rung.querySelector('h3')?.textContent)).toEqual([
      'Visitor',
      'Hosted',
      'App Steward',
      'Node Steward',
    ]);
  });

  it('marks the rung the person is on, from their session', () => {
    expect(here()).toEqual(['Visitor']);

    isSignedIn.set(true);
    mode.set('hosted');
    fixture.detectChanges();
    expect(here()).toEqual(['Hosted']);

    mode.set('steward');
    fixture.detectChanges();
    expect(here()).toEqual(['App Steward']);
  });

  it('should render the manifesto card', () => {
    const card = root.querySelector('[data-testid="landing-manifesto-card"]');
    expect(card).toBeTruthy();
    expect(fixture.componentInstance.manifesto.target).toBe('manifesto');
  });
});
