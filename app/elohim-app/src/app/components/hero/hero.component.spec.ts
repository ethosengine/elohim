import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';

import {
  type SignedInPerson,
  SignedInPersonService,
} from '@app/elohim/services/signed-in-person.service';

import { HeroComponent } from './hero.component';

describe('HeroComponent', () => {
  let fixture: ComponentFixture<HeroComponent>;
  let root: HTMLElement;
  const person = signal<SignedInPerson | null>(null);

  const byId = (id: string) => root.querySelector<HTMLElement>(`[data-testid="${id}"]`);
  const press = async (id: string) => {
    byId(id)!.click();
    fixture.detectChanges();
    await fixture.whenStable();
  };

  beforeEach(async () => {
    person.set(null);
    await TestBed.configureTestingModule({
      imports: [HeroComponent],
      providers: [
        {
          provide: SignedInPersonService,
          useValue: { person, isSignedIn: () => person() !== null },
        },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(HeroComponent);
    root = fixture.nativeElement as HTMLElement;
    document.body.append(root);
    fixture.detectChanges();
  });

  afterEach(() => root.remove());

  it('has nothing from outside on the page, and no player out of sight, until it is asked for', () => {
    const outside = Array.from(root.querySelectorAll<HTMLElement>('*')).filter(el =>
      ['src', 'href', 'srcset'].some(attr => /^(https?:)?\/\//i.test(el.getAttribute(attr) ?? ''))
    );
    expect(outside).toEqual([]);
    expect(root.querySelector('app-external-embed')).toBeNull();
  });

  it('offers the conversation, then the summary, one at a time and before any frame loads', async () => {
    await press('hero-play-button');
    expect(root.querySelectorAll('app-external-embed').length).toBe(1);
    expect(root.textContent).toContain('51 minute conversation');

    await press('hero-summary');
    expect(root.querySelectorAll('app-external-embed').length).toBe(1);
    expect(root.textContent).toContain('Reimagining Digital Infrastructure');
    expect(root.querySelector('iframe')).toBeNull();
  });

  it('does not carry a started film over to the other one', async () => {
    await press('hero-play-button');
    await press('external-embed-load');
    expect(root.querySelector('iframe')).not.toBeNull();

    await press('hero-summary');
    expect(root.querySelector('iframe')).toBeNull();
  });

  it('moves focus to the film and back to the button that opened it', async () => {
    await press('hero-play-button');
    expect(byId('hero-video')!.contains(document.activeElement)).toBe(true);

    await press('hero-deep-dive-back');
    expect(document.activeElement).toBe(byId('hero-play-button'));
  });

  it('starts a stranger on the learning path and lets a member carry on', () => {
    expect(byId('landing-cta-start')!.textContent).toContain('Start the journey');
    expect(byId('landing-cta-start')!.getAttribute('href')).toBe('/lamad/path/elohim-protocol');
    expect(byId('landing-greeting')).toBeNull();

    person.set({ humanId: 'h1', agentPubKey: null, displayName: 'Adam' } as SignedInPerson);
    fixture.detectChanges();
    expect(byId('landing-greeting')!.textContent).toContain('Adam');
    expect(byId('landing-cta-start')!.textContent).toContain('Continue learning');
  });
});
