import { ComponentFixture, TestBed } from '@angular/core/testing';
import { describe, it, expect, beforeEach } from 'vitest';

import type { PeerHouseholdEdge } from '@app/generated/peer-household-edge';

import { PeerHouseholdCardComponent } from './peer-household-card.component';

function mk(p: Partial<PeerHouseholdEdge> = {}): PeerHouseholdEdge {
  return {
    householdId: 'adam',
    online: true,
    myCidsHostedByThem: 0,
    theirCidsHostedByMe: 0,
    netDiff: 0,
    ...p,
  };
}

describe('PeerHouseholdCardComponent', () => {
  let fixture: ComponentFixture<PeerHouseholdCardComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [PeerHouseholdCardComponent],
    }).compileComponents();
    fixture = TestBed.createComponent(PeerHouseholdCardComponent);
  });

  it('says who keeps more for whom', () => {
    fixture.componentInstance.edge = mk({
      myCidsHostedByThem: 7,
      theirCidsHostedByMe: 12,
      netDiff: 5,
    });
    fixture.detectChanges();
    const diff = fixture.nativeElement.querySelector('[data-testid="peer-card-net-diff"]');
    expect(diff?.textContent).toContain('You keep 5 more pieces for them than they keep for you.');
  });

  it('flags critical-for-me when set', () => {
    fixture.componentInstance.edge = mk({ isCriticalForMe: true });
    fixture.detectChanges();
    expect(
      fixture.nativeElement.querySelector('[data-testid="peer-card-critical-for-me"]')
    ).toBeTruthy();
  });

  it('marks card dark when peer is offline', () => {
    fixture.componentInstance.edge = mk({ online: false });
    fixture.detectChanges();
    const card = fixture.nativeElement.querySelector('[data-testid="peer-household-card"]');
    expect(card?.classList.contains('dark')).toBe(true);
    expect(card?.textContent).toContain('Offline');
  });

  it('never shows the household id as its name', () => {
    fixture.componentInstance.edge = mk({ householdId: 'household-adam' });
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('A household');
    expect(fixture.nativeElement.textContent).not.toContain('household-adam');
  });

  it('does not report the zeros of a household nobody has looked at as measurements', () => {
    fixture.componentInstance.edge = mk({ online: false, netDiff: undefined });
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('We cannot tell if it is online');
    expect(text).toContain('not measured yet');
    expect(text).not.toContain('0 pieces');
  });

  it('opens its details from a real button', () => {
    fixture.componentInstance.edge = mk({ isCriticalForMe: true, lastSyncSec: 7200 });
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const button = el.querySelector<HTMLButtonElement>(
      'button[data-testid="peer-household-expand"]'
    )!;
    const panel = () => el.querySelector('[data-testid="peer-household-detail-panel"]');
    expect(button.getAttribute('aria-expanded')).toBe('false');
    expect(panel()).toBeNull();

    button.click();
    fixture.detectChanges();
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(panel()!.textContent).toContain('2 hours ago');
    expect(el.querySelector('[data-testid="peer-detail-critical-for-me"]')?.textContent).toBe(
      'yes'
    );
    expect(el.querySelector('[data-testid="peer-detail-critical-for-them"]')?.textContent).toBe(
      'not known yet'
    );

    button.click();
    fixture.detectChanges();
    expect(panel()).toBeNull();
  });
});
