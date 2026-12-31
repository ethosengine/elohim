import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { DataPrivacyPaneComponent } from './data-privacy-pane.component';

describe('DataPrivacyPaneComponent', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [DataPrivacyPaneComponent],
      providers: [provideRouter([])],
    }).compileComponents();
  });

  it('should create', () => {
    const fixture = TestBed.createComponent(DataPrivacyPaneComponent);
    expect(fixture.componentInstance).toBeTruthy();
  });

  it('should render pane title with data-testid', () => {
    const fixture = TestBed.createComponent(DataPrivacyPaneComponent);
    fixture.detectChanges();
    const title = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="pane-title-data-privacy"]'
    );
    expect(title).toBeTruthy();
    expect(title?.textContent?.trim()).toBe('Data & privacy');
  });

  it('says in plain words that it is not built, and where to go instead', () => {
    const fixture = TestBed.createComponent(DataPrivacyPaneComponent);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).not.toContain('scaffold');
    expect(el.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-built');
    expect(el.querySelector('a[slot="action"]')?.getAttribute('href')).toBe(
      '/identity/profile#data'
    );
  });
});
