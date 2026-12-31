import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { HolochainClientService } from '@app/elohim/services/holochain-client.service';

import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { IdentityService } from '../../services/identity.service';
import { TauriAuthService } from '../../services/tauri-auth.service';

import { ConnectionIndicatorComponent } from './connection-indicator.component';

interface Situation {
  mode?: string;
  state?: string;
  doorway?: string;
  graduation?: string;
}

function render({ mode = 'hosted', state = 'connected', doorway, graduation = 'idle' }: Situation) {
  TestBed.configureTestingModule({
    imports: [ConnectionIndicatorComponent],
    providers: [
      { provide: IdentityService, useValue: { mode: signal(mode) } },
      { provide: HolochainClientService, useValue: { state: signal(state) } },
      {
        provide: DoorwayRegistryService,
        useValue: { selected: signal(doorway ? { doorway: { name: doorway } } : null) },
      },
      { provide: TauriAuthService, useValue: { graduationStatus: signal(graduation) } },
    ],
  });
  const fixture = TestBed.createComponent(ConnectionIndicatorComponent);
  fixture.detectChanges();
  const host = fixture.nativeElement as HTMLElement;
  return { fixture, host, text: () => host.textContent?.trim() ?? '' };
}

describe('ConnectionIndicatorComponent', () => {
  it.each<Situation>([
    { mode: 'hosted', state: 'connected', doorway: 'Alpha' },
    { mode: 'steward', state: 'connected' },
    { mode: 'hosted', state: 'connecting' },
    { mode: 'hosted', state: 'authenticating' },
    { mode: 'hosted', state: 'disconnected' },
    { mode: 'session', state: 'error' },
    { mode: 'anonymous', state: 'error' },
  ])('says nothing when there is nothing to know: $mode, $state', situation => {
    expect(render(situation).text()).toBe('');
  });

  it('says so when the connection is being made again', () => {
    expect(render({ state: 'reconnecting' }).text()).toBe('Reconnecting');
  });

  it('says so while an account moves to the person’s own device, whatever else holds', () => {
    expect(render({ graduation: 'confirming', mode: 'session' }).text()).toBe(
      'Moving to your device'
    );
  });

  it('explains a failed connection on request, naming the host when it is known', () => {
    const { fixture, host, text } = render({ state: 'error', doorway: 'Alpha' });
    expect(text()).toBe('Limited connection');

    const button = host.querySelector('button')!;
    button.click();
    fixture.detectChanges();
    expect(button.getAttribute('aria-expanded')).toBe('true');
    expect(text()).toContain('Alpha could not connect you');

    button.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    fixture.detectChanges();
    expect(text()).toBe('Limited connection');
  });
});
