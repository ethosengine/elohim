/**
 * The recovery page promises nothing the servers cannot do, and always leaves
 * the person with someone to ask.
 */
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { DoorwayRegistryService } from '../../services/doorway-registry.service';

import { RecoveryRequestComponent } from './recovery-request.component';

describe('RecoveryRequestComponent', () => {
  const show = (doorway: unknown): HTMLElement => {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        {
          provide: DoorwayRegistryService,
          useValue: { selected: signal(doorway ? { doorway } : null) },
        },
      ],
    });
    const fixture = TestBed.createComponent(RecoveryRequestComponent);
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  };

  it('names the doorway that can help, and offers no form that nothing answers', () => {
    const page = show({ url: 'https://doorway.neighbors.example', operator: 'Ruth' });

    expect(page.textContent).toContain('doorway.neighbors.example, run by Ruth.');
    expect(page.querySelector('form, input, button')).toBeNull();
    expect(page.querySelector('a[href="/identity/login"]')).not.toBeNull();
  });

  it('says how to find the doorway when the app does not know it', () => {
    expect(show(null).textContent).toContain('after the @');
  });
});
