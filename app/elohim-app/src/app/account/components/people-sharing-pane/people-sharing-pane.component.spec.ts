import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { PeopleSharingPaneComponent } from './people-sharing-pane.component';

describe('PeopleSharingPaneComponent', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [PeopleSharingPaneComponent],
      providers: [provideRouter([])],
    }).compileComponents();
  });

  it('should create', () => {
    const fixture = TestBed.createComponent(PeopleSharingPaneComponent);
    expect(fixture.componentInstance).toBeTruthy();
  });

  it('should render pane title with data-testid', () => {
    const fixture = TestBed.createComponent(PeopleSharingPaneComponent);
    fixture.detectChanges();
    const title = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="pane-title-people-sharing"]'
    );
    expect(title).toBeTruthy();
    expect(title?.textContent?.trim()).toBe('People & sharing');
  });

  it('says in plain words that it is not built, and where to go instead', () => {
    const fixture = TestBed.createComponent(PeopleSharingPaneComponent);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).not.toContain('scaffold');
    expect(el.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('not-built');
    expect(el.querySelector('a[slot="action"]')?.getAttribute('href')).toBe('/account/security');
  });
});
