import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { CommunityInterventionComponent } from './community-intervention.component';

describe('CommunityInterventionComponent', () => {
  it('says that nothing can be sent, and offers no form that would pretend to', () => {
    TestBed.configureTestingModule({ providers: [provideRouter([])] });
    const fixture = TestBed.createComponent(CommunityInterventionComponent);
    fixture.detectChanges();
    const page = fixture.nativeElement as HTMLElement;

    expect(page.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-built');
    expect(page.querySelector('form, input, textarea, button')).toBeNull();
    expect(page.textContent).toContain('Nothing can be sent');
    expect(page.textContent).not.toMatch(/initiated|recorded/i);
  });
});
