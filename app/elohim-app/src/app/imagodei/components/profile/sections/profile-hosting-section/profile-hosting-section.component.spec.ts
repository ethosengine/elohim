import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';

import { type HostingAccount } from '../../../../models/hosting-account.model';

import { ProfileHostingSectionComponent } from './profile-hosting-section.component';

/** What a doorway answers today: the limits, and zeros nobody wrote. */
const ACCOUNT: HostingAccount = {
  humanId: 'h',
  identifier: 'ada',
  permissionLevel: 'AUTHENTICATED',
  storageBytes: 0,
  storageLimit: 100 * 1024 * 1024,
  storagePercent: 0,
  projectionQueries: 0,
  dailyQueryLimit: 1000,
  queriesPercent: 0,
  bandwidthBytes: 0,
  dailyBandwidthLimit: 0,
  bandwidthPercent: 0,
  conductorId: null,
  isSteward: false,
  stewardshipAt: null,
  keyExported: false,
  createdAt: '2026-12-01T00:00:00Z',
  lastLoginAt: null,
};

describe('What you use at your doorway', () => {
  function render(account: HostingAccount): HTMLElement {
    TestBed.configureTestingModule({ imports: [ProfileHostingSectionComponent] });
    const fixture = TestBed.createComponent(ProfileHostingSectionComponent);
    fixture.componentRef.setInput('account', account);
    fixture.detectChanges();
    return fixture.nativeElement as HTMLElement;
  }

  it('says use is not measured, never that none of it is used, and what is allowed', () => {
    const page = render(ACCOUNT);
    expect(page.textContent?.match(/Not measured/g)).toHaveLength(3);
    expect(page.textContent).not.toMatch(/\b0( B)? of /);
    expect(page.textContent).toContain('Allowed: 100.0 MB');
    expect(page.textContent).toContain('Allowed: 1,000 a day');
    expect(page.querySelector('meter')).toBeNull();
  });

  it('shows the share used once a doorway does measure it', () => {
    const page = render({ ...ACCOUNT, projectionQueries: 750 });
    expect(page.textContent).toContain('750 of 1,000');
    expect(page.querySelectorAll('meter')).toHaveLength(1);
    expect(page.textContent).toContain('Most of this is used.');
    expect(page.textContent).not.toContain('does not measure');
  });
});
