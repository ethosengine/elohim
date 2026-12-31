import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router } from '@angular/router';
import { vi } from 'vitest';

import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import { AgencyService } from '@app/imagodei/services/agency.service';

import { AGENCY_STAGES } from '../../models/agency.model';

import { AgencyBadgeComponent } from './agency-badge.component';

describe('AgencyBadgeComponent', () => {
  const connectionStatus = signal({ state: 'connected', label: 'Connected', description: '' });
  const notHostedHere = signal(false);
  const canUpgrade = signal(false);
  const router = { navigate: vi.fn() };
  let fixture: ComponentFixture<AgencyBadgeComponent>;

  const words = (): string => fixture.nativeElement.textContent;
  const press = (label: string): void => {
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('button')
    );
    buttons.find(button => button.textContent?.trim() === label)!.click();
  };

  beforeEach(() => {
    connectionStatus.set({ state: 'connected', label: 'Connected', description: '' });
    notHostedHere.set(false);
    canUpgrade.set(false);
    router.navigate.mockReset();
    TestBed.configureTestingModule({
      imports: [AgencyBadgeComponent],
      providers: [
        { provide: Router, useValue: router },
        {
          provide: AgencyService,
          useValue: { stageInfo: signal(AGENCY_STAGES.hosted), connectionStatus, canUpgrade },
        },
        { provide: HolochainClientService, useValue: { notHostedHere } },
      ],
    });
    fixture = TestBed.createComponent(AgencyBadgeComponent);
    fixture.detectChanges();
  });

  it('says where the account lives', () => {
    const text = (id: string): string =>
      fixture.nativeElement.querySelector(`[data-testid="${id}"]`).textContent.trim();

    expect(text('agency-stage-badge')).toBe('Hosted Visitor');
    expect(text('agency-stage-tagline')).toBe('A doorway holds your keys');
    expect(words()).toContain('Connected');
  });

  it('never shows the reason a connection failed as the developers wrote it', () => {
    connectionStatus.set({
      state: 'error',
      label: 'Connection Error',
      description: 'WebSocket closed: 1006',
    });
    fixture.detectChanges();

    expect(words()).toContain('Not connected right now');
    expect(words()).not.toContain('1006');
  });

  it('says it is connecting while the connection is on its way', () => {
    connectionStatus.set({ state: 'connecting', label: 'Connecting', description: '' });
    fixture.detectChanges();

    expect(words()).toContain('Connecting');
    expect(words()).not.toContain('Not connected');
  });

  it('says when the account is kept at another doorway', () => {
    connectionStatus.set({ state: 'error', label: 'Connection Error', description: '' });
    notHostedHere.set(true);
    fixture.detectChanges();

    expect(words()).toContain('Your account is kept at another doorway');
  });

  it('leads to the profile page', () => {
    press('Where your account lives');
    expect(router.navigate).toHaveBeenCalledWith(['/identity/profile'], { fragment: 'network' });
  });

  it('offers the next step only when there is one', () => {
    expect(words()).not.toContain('What comes next');

    canUpgrade.set(true);
    fixture.detectChanges();
    press('What comes next');

    expect(router.navigate).toHaveBeenCalledWith(['/identity/profile'], { fragment: 'upgrade' });
  });
});
