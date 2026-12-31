import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { PersonalInfoPaneComponent } from './personal-info-pane.component';

describe('PersonalInfoPaneComponent', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [PersonalInfoPaneComponent],
      providers: [provideRouter([])],
    }).compileComponents();
  });

  it('should create', () => {
    const fixture = TestBed.createComponent(PersonalInfoPaneComponent);
    expect(fixture.componentInstance).toBeTruthy();
  });

  it('should render pane title with data-testid', () => {
    const fixture = TestBed.createComponent(PersonalInfoPaneComponent);
    fixture.detectChanges();
    const title = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="pane-title-personal-info"]'
    );
    expect(title).toBeTruthy();
    expect(title?.textContent?.trim()).toBe('Personal info');
  });

  it('says in plain words that it is not built, and where to go instead', () => {
    const fixture = TestBed.createComponent(PersonalInfoPaneComponent);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).not.toContain('scaffold');
    expect(el.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-built');
    expect(el.querySelector('a[slot="action"]')?.getAttribute('href')).toBe('/identity/profile');
  });
});
