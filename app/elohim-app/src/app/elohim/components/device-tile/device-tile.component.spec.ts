import { ComponentFixture, TestBed } from '@angular/core/testing';
import { describe, it, expect, beforeEach } from 'vitest';

import { DeviceTileComponent, DeviceSummary } from './device-tile.component';
import type { ComputeTriptychGql } from '@elohim/storage-client/graphql';

function mk(p: Partial<DeviceSummary> = {}): DeviceSummary {
  return {
    peerId: 'P',
    archetype: 'node',
    online: true,
    freshness: { state: 'live' },
    ...p,
  } as DeviceSummary;
}

describe('DeviceTileComponent', () => {
  let fixture: ComponentFixture<DeviceTileComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({ imports: [DeviceTileComponent] }).compileComponents();
    fixture = TestBed.createComponent(DeviceTileComponent);
  });

  it('renders the Home server label for the node archetype', () => {
    fixture.componentInstance.device = mk({ archetype: 'node', displayName: 'matthew' });
    fixture.detectChanges();
    const label = fixture.nativeElement.querySelector(
      '[data-testid="device-tile-archetype-label"]'
    );
    expect(label?.textContent).toMatch(/home server/i);
  });

  it('renders the Laptop label for the desktop archetype', () => {
    fixture.componentInstance.device = mk({ archetype: 'desktop', displayName: 'jessica' });
    fixture.detectChanges();
    const label = fixture.nativeElement.querySelector(
      '[data-testid="device-tile-archetype-label"]'
    );
    expect(label?.textContent).toMatch(/laptop/i);
  });

  it('shows asleep state for offline devices', () => {
    fixture.componentInstance.device = mk({
      online: false,
      freshness: { state: 'offline', staleSinceMs: 240000 },
    });
    fixture.detectChanges();
    const status = fixture.nativeElement.querySelector('[data-testid="device-tile-status"]');
    expect(status?.textContent).toMatch(/asleep/i);
  });

  it('marks the tile offline when not online', () => {
    fixture.componentInstance.device = mk({
      online: false,
      freshness: { state: 'offline', staleSinceMs: 60000 },
    });
    fixture.detectChanges();
    const tile = fixture.nativeElement.querySelector('[data-testid="device-tile"]');
    expect(tile?.classList.contains('offline')).toBe(true);
  });

  it('renders the compute triptych when compute is present', () => {
    const compute: ComputeTriptychGql = {
      free: '9500000',
      used: '500000',
      stewarded: '250000',
    };
    fixture.componentInstance.device = mk({ compute } as any);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="compute-free-bytes"]')?.textContent?.trim()).toContain(
      '9.5'
    );
    expect(el.querySelector('[data-testid="compute-used-bytes"]')?.textContent?.trim()).toContain(
      '500'
    );
    expect(
      el.querySelector('[data-testid="compute-stewarded-bytes"]')?.textContent?.trim()
    ).toContain('250');
  });

  it('hides the compute triptych when compute is null', () => {
    fixture.componentInstance.device = mk({ compute: null } as any);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.compute-triptych')).toBeNull();
  });

  it('does not call an unmeasured size zero, and says what the dash means', () => {
    fixture.componentInstance.device = mk({ compute: { free: null, used: 0, stewarded: null } });
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const cell = (id: string) => el.querySelector(`[data-testid="${id}"]`)?.textContent?.trim();
    expect(cell('compute-free-bytes')).toBe('—');
    expect(cell('compute-used-bytes')).toBe('0 B');
    expect(el.textContent).toContain('A dash means it has not been measured yet.');
  });

  it('says it cannot tell, rather than off, when nothing could be checked', () => {
    fixture.componentInstance.device = mk({ online: false, freshness: { state: 'unverifiable' } });
    fixture.detectChanges();
    const status = fixture.nativeElement.querySelector('[data-testid="device-tile-status"]');
    expect(status?.textContent).toContain('We cannot tell if it is on');
  });

  it('still shows a device of a kind it does not know', () => {
    fixture.componentInstance.device = mk({ archetype: 'fridge' as DeviceSummary['archetype'] });
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="device-tile-archetype-label"]')?.textContent).toContain(
      'Device'
    );
    expect(el.querySelector('[data-testid="device-tile-details-toggle"]')).not.toBeNull();
  });

  it('opens and closes its details from a real button', () => {
    fixture.componentInstance.device = mk({
      peerId: 'peer-xyz',
      hostingCount: 12,
      projectingCount: 3,
    });
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    const button = el.querySelector<HTMLButtonElement>(
      'button[data-testid="device-tile-details-toggle"]'
    )!;
    const panel = () => el.querySelector('[data-testid="device-tile-detail-panel"]');
    expect(button.getAttribute('aria-expanded')).toBe('false');
    expect(panel()).toBeNull();
    // The network address is not shown until it is asked for.
    expect(el.textContent).not.toContain('peer-xyz');

    button.click();
    fixture.detectChanges();
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(button.getAttribute('aria-controls')).toBe(panel()!.id);
    expect(el.querySelector('[data-testid="device-tile-detail-peer-id"]')?.textContent).toContain(
      'peer-xyz'
    );
    expect(el.querySelector('[data-testid="device-tile-detail-hosting"]')?.textContent).toContain(
      '12'
    );

    button.click();
    fixture.detectChanges();
    expect(panel()).toBeNull();
  });
});
