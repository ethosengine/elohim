import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { DoorwayDashboardComponent } from './doorway-dashboard.component';

/** Four of the eight tabs became places inside another one. Links to them are still about. */
describe('DoorwayDashboardComponent', () => {
  it.each([
    ['overview', 'overview'],
    ['resources', 'overview'],
    ['topology', 'nodes'],
    ['pipeline', 'users'],
    ['graduation', 'users'],
    ['nonsense', 'overview'],
  ])('opens the tab that holds ?tab=%s, at that place', async (asked, tab) => {
    Element.prototype.scrollIntoView = vi.fn();
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: '', component: DoorwayDashboardComponent }]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    });
    const page = await RouterTestingHarness.create(`/?tab=${asked}`);
    await page.fixture.whenRenderingDone();
    const open = page.routeNativeElement!.querySelector('[role="tab"][aria-selected="true"]');
    expect(open!.getAttribute('data-testid')).toBe(`dashboard-tab-${tab}`);

    const place = document.getElementById(`dashboard-${asked}`);
    expect(place?.contains(document.activeElement) ?? false).toBe(
      asked !== 'nonsense' && asked !== tab
    );
  });

  it('says that it could not load, and claims no check, when the doorway never answers', async () => {
    vi.useFakeTimers();
    onTestFinished(() => void vi.useRealTimers());
    TestBed.configureTestingModule({
      providers: [provideRouter([]), provideHttpClient(), provideHttpClientTesting()],
    });
    const fixture = TestBed.createComponent(DoorwayDashboardComponent);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(100_000);
    fixture.detectChanges();
    const page: string = fixture.nativeElement.textContent;
    expect(page).toContain("We couldn't load");
    expect(page).not.toContain('Checked at');
    fixture.destroy();
  });
});
