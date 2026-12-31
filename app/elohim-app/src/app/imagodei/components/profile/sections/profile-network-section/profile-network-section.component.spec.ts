import { ComponentFixture, TestBed } from '@angular/core/testing';

import { type EdgeNodeDisplayInfo } from '@app/elohim/models/holochain-connection.model';
import { vi } from 'vitest';

import { type AgencyState, type ConnectionStatus } from '../../../../models/agency.model';

import { ProfileNetworkSectionComponent } from './profile-network-section.component';

const KEY = 'uhCAkTheWholeOfThePublicKeyAndNotAShortForm';

describe('ProfileNetworkSectionComponent', () => {
  let fixture: ComponentFixture<ProfileNetworkSectionComponent>;

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const button = (label: string): HTMLButtonElement | undefined =>
    Array.from<HTMLButtonElement>(fixture.nativeElement.querySelectorAll('button')).find(
      ({ textContent }) => textContent?.trim() === label
    );
  const connection = (state: ConnectionStatus['state'], description = ''): void =>
    fixture.componentRef.setInput('connectionStatus', { state, label: state, description });

  beforeEach(() => {
    fixture = TestBed.createComponent(ProfileNetworkSectionComponent);
    fixture.componentRef.setInput('agencyState', {
      dataResidency: [],
      keys: [],
    } as unknown as AgencyState);
    fixture.componentRef.setInput('edgeNodeInfo', {
      adminUrl: 'wss://doorway.example',
      agentPubKey: KEY,
      dnaHash: null,
      connectedAt: null,
    } as unknown as EdgeNodeDisplayInfo);
    connection('connected');
    fixture.detectChanges();
  });

  it('offers to connect again when the connection failed, without the developers’ reason', () => {
    const asked = vi.fn();
    fixture.componentInstance.reconnect.subscribe(asked);
    expect(button('Try to connect again')).toBeUndefined();

    connection('error', 'WebSocket closed: 1006');
    fixture.detectChanges();
    expect(words()).toContain('You are not connected right now');
    expect(words()).not.toContain('1006');

    button('Try to connect again')!.click();
    expect(asked).toHaveBeenCalledTimes(1);
  });

  it('offers no second try when the account is kept at another doorway', () => {
    connection('error');
    fixture.componentRef.setInput('notHostedHere', true);
    fixture.detectChanges();

    expect(words()).toContain('Your account is kept at another doorway');
    expect(button('Try to connect again')).toBeUndefined();
  });

  it('copies the whole public key, and says "Copied" only once it is', async () => {
    const writeText = vi
      .fn()
      .mockRejectedValueOnce(new Error('denied'))
      .mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const copy = async (): Promise<void> => {
      button('Copy your public key')!.click();
      await fixture.whenStable();
      await Promise.resolve();
      fixture.detectChanges();
    };

    try {
      await copy();
      expect(button('Copied')).toBeUndefined();

      await copy();
      expect(writeText).toHaveBeenLastCalledWith(KEY);
      expect(button('Copied')).toBeDefined();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
